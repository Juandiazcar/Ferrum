//! Mouse reports (`FR-TERM-005`): X10 (9), normal (1000), button-event (1002) and any-event
//! (1003) tracking, in the legacy `CSI M Cb Cx Cy` bytes or the SGR (1006) `CSI < b ; x ; y M/m`
//! form. xterm ctlseqs: "Mouse Tracking".

use ferrum_proto::{Modes, TerminalModes};

use super::key::Modifiers;
use super::{CSI, write_number};

/// A mouse button, wheel steps included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// Left (button 1).
    Left,
    /// Middle (button 2).
    Middle,
    /// Right (button 3).
    Right,
    /// One wheel step up (button 4).
    WheelUp,
    /// One wheel step down (button 5).
    WheelDown,
    /// One wheel step left (button 6).
    WheelLeft,
    /// One wheel step right (button 7).
    WheelRight,
}

impl MouseButton {
    /// The button number in a report, before modifiers.
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Middle => 1,
            Self::Right => 2,
            Self::WheelUp => 64,
            Self::WheelDown => 65,
            Self::WheelLeft => 66,
            Self::WheelRight => 67,
        }
    }

    /// Whether this is a wheel step (pressed only, never released).
    pub const fn is_wheel(self) -> bool {
        matches!(self, Self::WheelUp | Self::WheelDown | Self::WheelLeft | Self::WheelRight)
    }
}

/// What the mouse did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseAction {
    /// A button went down (or one wheel step).
    Press(MouseButton),
    /// A button went up.
    Release(MouseButton),
    /// The pointer moved to another cell, with this button held (if any).
    Motion(Option<MouseButton>),
}

/// One mouse event on the cell grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MouseEvent {
    /// What happened.
    pub action: MouseAction,
    /// Column, from 0.
    pub col: u16,
    /// Row, from 0.
    pub row: u16,
    /// Modifiers held.
    pub modifiers: Modifiers,
}

/// The tracking mode in force, the most inclusive one set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Tracking {
    X10,
    Normal,
    Button,
    Any,
}

/// The tracking mode the program asked for, if any.
pub(crate) fn tracking(modes: Modes) -> Option<Tracking> {
    [
        (Modes::MOUSE_ANY, Tracking::Any),
        (Modes::MOUSE_BUTTON, Tracking::Button),
        (Modes::MOUSE_NORMAL, Tracking::Normal),
        (Modes::MOUSE_X10, Tracking::X10),
    ]
    .into_iter()
    .find_map(|(mode, tracking)| modes.contains(mode).then_some(tracking))
}

/// Legacy reports add 32 to each byte; a coordinate past 223 cannot be sent.
const LEGACY_OFFSET: u32 = 32;
/// Modifier weights of a report's button code (xterm ctlseqs: shift 4, meta 8, control 16).
const MOUSE_SHIFT: u8 = 4;
const MOUSE_META: u8 = 8;
const MOUSE_CTRL: u8 = 16;
/// The two low bits of a button code hold the button.
const BUTTON_BITS: u8 = 0b11;
/// Motion adds 32 to the button code.
const MOTION: u8 = 32;
/// The button code of "no button" (motion) and of a legacy release.
const NO_BUTTON: u8 = 3;

/// Appends the report of `event` to `out` when the program tracks it; `false` when it does not
/// (the UI handles the event itself: selection, scrolling).
pub fn encode_mouse(event: &MouseEvent, modes: TerminalModes, out: &mut Vec<u8>) -> bool {
    let Some(tracking) = tracking(modes.modes) else { return false };
    let reported = match event.action {
        MouseAction::Press(_) => true,
        MouseAction::Release(button) => tracking >= Tracking::Normal && !button.is_wheel(),
        MouseAction::Motion(Some(_)) => tracking >= Tracking::Button,
        MouseAction::Motion(None) => tracking == Tracking::Any,
    };
    if !reported {
        // Tracked but not reported (a release in X10 mode): still not the UI's event.
        return true;
    }
    let mut code = match event.action {
        MouseAction::Press(button) | MouseAction::Release(button) => button.code(),
        MouseAction::Motion(held) => held.map_or(NO_BUTTON, MouseButton::code) + MOTION,
    };
    if tracking != Tracking::X10 {
        // shift 4, alt (meta) 8, ctrl 16.
        let held = event.modifiers;
        code += u8::from(held.contains(Modifiers::SHIFT)) * MOUSE_SHIFT
            + u8::from(held.contains(Modifiers::ALT)) * MOUSE_META
            + u8::from(held.contains(Modifiers::CTRL)) * MOUSE_CTRL;
    }
    let release = matches!(event.action, MouseAction::Release(_));
    if modes.modes.contains(Modes::MOUSE_SGR) {
        out.extend_from_slice(CSI);
        out.push(b'<');
        write_number(out, u32::from(code));
        out.push(b';');
        write_number(out, u32::from(event.col) + 1);
        out.push(b';');
        write_number(out, u32::from(event.row) + 1);
        out.push(if release { b'm' } else { b'M' });
        return true;
    }
    let code = if release { (code & !BUTTON_BITS) | NO_BUTTON } else { code };
    let byte = |value: u32| u8::try_from(value + LEGACY_OFFSET).ok();
    let (Some(cb), Some(cx), Some(cy)) =
        (byte(u32::from(code)), byte(u32::from(event.col) + 1), byte(u32::from(event.row) + 1))
    else {
        return true;
    };
    out.extend_from_slice(CSI);
    out.extend_from_slice(&[b'M', cb, cx, cy]);
    true
}

/// Appends the focus report (`CSI I` / `CSI O`, mode 1004) when the program asked for it.
pub fn encode_focus(focused: Focus, modes: TerminalModes, out: &mut Vec<u8>) {
    if modes.modes.contains(Modes::FOCUS_REPORTING) {
        out.extend_from_slice(CSI);
        out.push(match focused {
            Focus::Gained => b'I',
            Focus::Lost => b'O',
        });
    }
}

/// Window focus changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Focus {
    /// The window became focused.
    Gained,
    /// The window lost focus.
    Lost,
}
