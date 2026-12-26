//! The pass-through mode (`docs/09` §7): every key goes to the program. While it is on, the status
//! bar starts with an item that says so, whatever else the bar shows, and a click there ends the
//! mode: its shortcut may be the system's (macOS keeps `Cmd+Opt+Esc`).

use ferrum_render::Rect;

use super::{PassThrough, WindowView};
use crate::action::{Action, CursorIcon};
use crate::draw::TextSize;
use crate::geometry::{Point, split_left};
use crate::strings;
use crate::tokens;
use crate::widgets::form::Pointer;

impl WindowView {
    pub(super) fn toggle_pass_through(&mut self) {
        self.pass_through = match self.pass_through {
            PassThrough::On => PassThrough::Off,
            PassThrough::Off => PassThrough::On,
        };
    }

    /// The status bar's parts: the item of the mode (empty while it is off), and the rest.
    pub(super) fn status_parts(&self) -> (Rect, Rect) {
        let strip = self.layout.status;
        if self.pass_through == PassThrough::Off {
            return split_left(strip, 0);
        }
        let padding = self.spec.scale.px(tokens::SPACING * 3).saturating_mul(2);
        let width = self.text.width(strings::PASS_THROUGH_ON, TextSize::Small);
        split_left(strip, width.saturating_add(padding).min(strip.width))
    }

    /// Where the pointer is for the item.
    pub(super) fn pass_through_pointer(&self) -> Pointer {
        let item = self.status_parts().0;
        let is_over = self.pointer.is_some_and(|point| point.is_in(item));
        if is_over { Pointer::Over } else { Pointer::Away }
    }

    /// The pointer moved to `point`, or left the window: the item shows whether it is there.
    pub(super) fn move_pointer(&mut self, point: Option<Point>, out: &mut Vec<Action>) {
        let before = self.pass_through_pointer();
        self.pointer = point;
        let now = self.pass_through_pointer();
        if now != before {
            let is_over = now == Pointer::Over;
            let cursor = if is_over { CursorIcon::Pointer } else { CursorIcon::Default };
            out.extend([Action::SetCursor(cursor), Action::Redraw]);
        }
    }

    /// A left press at `point`; `true` when it was on the item, which ends the mode.
    pub(super) fn press_pass_through(&mut self, point: Point, out: &mut Vec<Action>) -> bool {
        let is_on_item = point.is_in(self.status_parts().0);
        if is_on_item {
            self.toggle_pass_through();
            out.extend([Action::SetCursor(CursorIcon::Default), Action::Redraw]);
        }
        is_on_item
    }
}

#[cfg(test)]
#[path = "pass_through_tests.rs"]
mod tests;
