//! Painting the terminal area (`docs/09` §1, §4): each pane's rows, the panes' borders (the
//! focused one's accent) and the 1 px dividers.

use ferrum_render::{Glyphs, Target};

use super::WindowView;

impl WindowView {
    /// Paints the shown panes, or the empty terminal area when there is none.
    pub(super) fn paint_panes(&mut self, glyphs: &mut Glyphs, target: &mut Target<'_>, age: u8) {
        if self.panes.geometry.frames.is_empty() {
            let area = self.layout.terminal;
            target.fill(area, self.theme.terminal.background);
            self.damage.push(area);
            return;
        }
        self.panes.paint(glyphs, target, age, &mut self.damage);
    }

    /// Paints every pane's border (the accent on the focused one, `docs/09` §1: "One pane has
    /// focus (accent border, 1–2 px)") and the dividers in the theme's border color.
    pub(super) fn paint_pane_borders(&mut self, target: &mut Target<'_>) {
        let line = self.spec.scale.line(u32::from(self.settings.chrome.focus_border.get()));
        let chrome = self.theme.chrome;
        let background = self.theme.terminal.background;
        for frame in &self.panes.geometry.frames {
            let focused = self.model.focused == Some(frame.session);
            let color = if focused { chrome.accent } else { background };
            crate::icons::outline(target, frame.rect, line, color);
            self.damage.push(frame.rect);
        }
        for divider in &self.panes.geometry.dividers {
            target.fill(divider.line, chrome.border);
            self.damage.push(divider.line);
        }
    }
}
