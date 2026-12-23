//! The mouse on a terminal pane: Ctrl/Cmd+click opens the link under it (`FR-TERM-016`), any
//! other click is reported to a program that tracks the mouse (unless Shift is held,
//! `FR-TERM-005`), else it selects (`FR-TERM-014`, auto-scrolling past the pane's edges only
//! while the drag lasts); it shows the hovered link in the status bar and underlines it while
//! Ctrl/Cmd is held (`docs/09` §5), and pastes or copies with the platform's clipboard buttons
//! (`docs/11` §5).

use ferrum_proto::SessionId;

use super::WindowView;
use crate::action::Action;
use crate::geometry::Point;
use crate::input::{Modifiers, MouseAction, MouseButton};
use crate::layout::Platform;
use crate::terminal::{LinkModifier, TerminalView};
use crate::widgets::{Click, PointerButton};

/// Where the pressed button's events go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum PressedFor {
    /// To the program (mouse reporting).
    Program,
    /// To the window: selecting, a link, the clipboard buttons.
    #[default]
    Window,
}

/// Whether an auto-scroll wake-up is pending.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum AutoScroll {
    /// One is asked for.
    Armed,
    /// None.
    #[default]
    Idle,
}

impl WindowView {
    /// A button went down on the pane of `session`.
    pub(super) fn terminal_press(
        &mut self,
        session: SessionId,
        click: Click,
        out: &mut Vec<Action>,
    ) {
        let modifiers = self.modifiers;
        let link_held = self.link_held();
        let double_click = self.settings.double_click;
        let Some(view) = self.panes.view_mut(session) else { return };
        if click.button == PointerButton::Left
            && link_held
            && let Some(link) = view.link_under(click.point)
        {
            self.pressed_for = PressedFor::Window;
            return out.push(Action::OpenLink { session, link });
        }
        if view.reports_mouse(modifiers) {
            self.pressed_for = PressedFor::Program;
            let button = mouse_button(click.button);
            return self.pane_mouse(session, MouseAction::Press(button), click.point, out);
        }
        self.pressed_for = PressedFor::Window;
        match click.button {
            PointerButton::Left if link_held => {} // a missed link: no selection starts
            PointerButton::Left => {
                view.select_press((click.point, click.at), modifiers, double_click, out);
            }
            other => {
                let _used = self.clipboard_click(session, other, out);
            }
        }
    }

    /// Whether another button than the left one goes down or up during a selection drag: it
    /// neither ends the drag nor acts.
    pub(super) fn is_apart_from_drag(&self, button: PointerButton) -> bool {
        let Some(super::Capture::Terminal(session)) = self.capture else { return false };
        button != PointerButton::Left
            && self.panes.view(session).is_some_and(TerminalView::is_selecting)
    }

    /// The pointer moved with a button held on the pane of `session`.
    pub(super) fn terminal_drag(
        &mut self,
        session: SessionId,
        point: Point,
        out: &mut Vec<Action>,
    ) {
        let Some(view) = self.panes.view_mut(session) else { return };
        if !view.is_selecting() {
            return self.pane_mouse(session, MouseAction::Motion(None), point, out);
        }
        let past_edge = view.select_drag(point, out).is_some();
        if past_edge && self.auto_scroll == AutoScroll::Idle {
            self.auto_scroll = AutoScroll::Armed;
            out.push(Action::AutoScroll(self.settings.auto_scroll));
        }
    }

    /// The button went up after a press on the pane of `session`.
    pub(super) fn terminal_release(
        &mut self,
        session: SessionId,
        click: Click,
        out: &mut Vec<Action>,
    ) {
        let Some(view) = self.panes.view_mut(session) else { return };
        if view.is_selecting() {
            if view.select_release(out) {
                self.selection_made(session, out);
            }
        } else if self.pressed_for == PressedFor::Program {
            let button = mouse_button(click.button);
            self.pane_mouse(session, MouseAction::Release(button), click.point, out);
        }
        self.pressed_for = PressedFor::Window;
    }

    /// The auto-scroll wake-up ([`Action::AutoScroll`]): the dragging pane scrolls one line and
    /// asks for the next step while the drag is still past its edge; no step after the drag.
    pub fn auto_scroll(&mut self, out: &mut Vec<Action>) {
        self.auto_scroll = AutoScroll::Idle;
        let Some(super::Capture::Terminal(session)) = self.capture else { return };
        let Some(view) = self.panes.view_mut(session) else { return };
        if view.auto_scroll(out).is_some() {
            self.auto_scroll = AutoScroll::Armed;
            out.push(Action::AutoScroll(self.settings.auto_scroll));
            out.push(Action::Redraw);
        }
    }

    /// The pointer moved over the pane of `session` with no button held: the link under it.
    pub(super) fn terminal_hover(
        &mut self,
        session: SessionId,
        point: Point,
        out: &mut Vec<Action>,
    ) {
        self.unhover_others(Some(session), out);
        let key = if self.link_held() { LinkModifier::Held } else { LinkModifier::Up };
        let Some(view) = self.panes.view_mut(session) else { return };
        // The key may have changed while the pointer was over another pane.
        if view.set_link_modifier(key) | view.hover(point) {
            out.push(Action::Redraw);
        }
    }

    /// The pointer left the panes other than `keep`: their links are no longer hovered, and the
    /// status bar and the underline go back.
    pub(super) fn unhover_others(&mut self, keep: Option<SessionId>, out: &mut Vec<Action>) {
        for (_, view) in self.panes.views_mut().filter(|(session, _)| Some(*session) != keep) {
            if view.unhover() {
                out.push(Action::Redraw);
            }
        }
    }

    /// The held modifiers changed: the hovered link is underlined while Ctrl (Cmd) is held.
    pub(super) fn link_modifiers_changed(&mut self, out: &mut Vec<Action>) {
        let key = if self.link_held() { LinkModifier::Held } else { LinkModifier::Up };
        let Some(session) = self.pointer.and_then(|point| self.pane_at(point)) else { return };
        if self.panes.view_mut(session).is_some_and(|view| view.set_link_modifier(key)) {
            out.push(Action::Redraw);
        }
    }

    /// Whether the link modifier is held: Cmd on macOS, Ctrl elsewhere (`docs/10` §3 item 6).
    fn link_held(&self) -> bool {
        let key = match self.platform {
            Platform::Mac => Modifiers::SUPER,
            Platform::Other => Modifiers::CTRL,
        };
        self.modifiers.contains(key)
    }
}

pub(super) fn mouse_button(button: PointerButton) -> MouseButton {
    match button {
        PointerButton::Left => MouseButton::Left,
        PointerButton::Middle => MouseButton::Middle,
        PointerButton::Right => MouseButton::Right,
    }
}
