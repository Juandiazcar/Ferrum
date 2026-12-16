//! Settings → Appearance → chrome metrics: the sizes and tints of the window chrome that
//! `docs/09` does not fix (it fixes the titlebar height, control hit areas, resize edges, rail
//! width, spacing step, radius and type scale, which stay constants in `ferrum-ui`). Each value is
//! user-visible, so it is a setting (maintainer decision Q-30) with the chosen default explained
//! and hard bounds.

use serde::{Deserialize, Serialize};

use crate::value::bounded;

bounded!(
    /// Status bar height in logical pixels. Default 24: one 12 px line (16 px tall) with a 4 px
    /// spacing step above and below (`docs/09` §9 spacing scale). Bounds: 16 px holds one 12 px
    /// line; 64 px is more than two lines of the largest type step.
    StatusBarHeight(u16),
    min = 16,
    max = 64,
    default = 24
);
bounded!(
    /// Height of a button inside a bar (the titlebar's palette button) in logical pixels. Default
    /// 24: one 12 px line plus a step above and below. Bounds: 16 px holds the line; 36 px is the
    /// titlebar height (`docs/09` §1.1).
    ButtonHeight(u16),
    min = 16,
    max = 36,
    default = 24
);
bounded!(
    /// Sidebar row height, comfortable density, in logical pixels. Default 28: one 13 px line
    /// (17 px tall) with about a step and a half above and below, on the 4 px scale. Bounds: 20 px
    /// holds the line; 48 px is the rail width (`docs/09` §1).
    RowHeight(u16),
    min = 20,
    max = 48,
    default = 28
);
bounded!(
    /// Sidebar row height, compact density, in logical pixels. Default 24: one step less than
    /// comfortable. Bounds: as [`RowHeight`], from 18 px.
    RowHeightCompact(u16),
    min = 18,
    max = 48,
    default = 24
);
bounded!(
    /// Indent of a session item under its project in logical pixels. Default 24: past the 12 px
    /// padding and the 12 px disclosure arrow. Bounds: 0 to 64 px (16 steps).
    ItemIndent(u16),
    min = 0,
    max = 64,
    default = 24
);
bounded!(
    /// Diameter of status dots and the project color chip in logical pixels. Default 8: two
    /// spacing steps. Bounds: 4 px stays visible; 16 px fills a compact row's text height.
    DotSize(u16),
    min = 4,
    max = 16,
    default = 8
);
bounded!(
    /// Width of the focused pane's accent border in logical pixels (`docs/09` §1: 1–2 px).
    /// Default 1: the thinner end, so the terminal loses the least room.
    FocusBorder(u16),
    min = 1,
    max = 2,
    default = 1
);
bounded!(
    /// Side of the window control glyphs in logical pixels. Default 10: the caption glyph size of
    /// Windows 11 and GNOME. Bounds: 6 px stays legible; 20 px fits the 36 px controls with room.
    ControlGlyph(u16),
    min = 6,
    max = 20,
    default = 10
);
bounded!(
    /// Side of the sidebar's disclosure arrow in logical pixels. Default 8: the body text's
    /// x-height. Bounds: 4 to 16 px.
    DisclosureArrow(u16),
    min = 4,
    max = 16,
    default = 8
);
bounded!(
    /// Width of one memory-ruler tick (and the gap after it) in logical pixels. Default 2: the 50
    /// ticks of the brand's ruler (`docs/spec/docs/design/brand.md`) take 200 px. Bounds: 1 to 4 px.
    RulerTick(u16),
    min = 1,
    max = 4,
    default = 2
);
bounded!(
    /// Width of the sidebar's resize grip, centered on its edge, in logical pixels. Default 4:
    /// the split divider's hit area (`docs/09` §4), so both edges between regions grab alike.
    /// Bounds: 2 px is still a target at 1× scale; 16 px (four spacing steps) stays far inside
    /// the 160 px narrowest sidebar.
    SidebarGrip(u16),
    min = 2,
    max = 16,
    default = 4
);
bounded!(
    /// Width of the keyboard focus ring in logical pixels (`docs/09` §10: "focus ring visible
    /// for keyboard navigation"), drawn in the accent (`docs/spec/docs/design/brand.md`: rust is
    /// the focus color). Default 2: thicker than the 1 px hairlines, so a focused control does not
    /// read as a border. Bounds: 1 to 4 px (one spacing step).
    FocusRing(u16),
    min = 1,
    max = 4,
    default = 2
);
bounded!(
    /// Hover tint of window controls and buttons: percent of the text color over the chrome.
    /// Default 12: visible on the dark chrome without competing with the accent. Bounds: 0 (no
    /// tint) to 50.
    HoverTint(u8),
    min = 0,
    max = 50,
    default = 12
);
bounded!(
    /// Hover tint of sidebar rows, percent of the text color. Default 8: lighter than the control
    /// hover so the selected row stays the strongest. Bounds: as [`HoverTint`].
    RowHoverTint(u8),
    min = 0,
    max = 50,
    default = 8
);
bounded!(
    /// Tint of the selected session and pressed elements, percent of the accent. Default 16.
    /// Bounds: 0 to 60.
    SelectedTint(u8),
    min = 0,
    max = 60,
    default = 16
);

bounded!(
    /// Width of the dialogs and the quick switch in logical pixels (`docs/09` §3, §6). Default
    /// 520: the new-project dialog's widest row (a directory path, its branch and three buttons)
    /// at the 13 px body size, on the 4 px scale. Bounds: 360 px keeps a session row of the
    /// recipe readable; 960 px is past the widest path a person reads at once.
    DialogWidth(u16),
    min = 360,
    max = 960,
    default = 520
);

bounded!(
    /// How far the focused pane's border moves to each side in the shake that answers a refused
    /// split (`docs/09` §4: "the split refuses with a subtle shake feedback"), in logical pixels.
    /// Default 4: one spacing step (`docs/09` §9), visible without moving the text. Bounds: 1 px
    /// to 16 px (four steps; past it the shake is no longer subtle).
    ShakeOffset(u16),
    min = 1,
    max = 16,
    default = 4
);

bounded!(
    /// How long the refused-split shake lasts, in milliseconds (`docs/09` §4 "subtle shake
    /// feedback"). Default 120: the longest a transition may take (`docs/09` §10: "All transitions
    /// ≤ 120 ms"), so the three steps of the shake read as motion. Bounds: 30 ms (10 ms a step,
    /// under one 60 Hz frame below it) to the 120 ms limit.
    ShakeMs(u16),
    min = 30,
    max = 120,
    default = 120
);

/// The chrome metrics (`appearance.chrome`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Chrome {
    /// Status bar height.
    pub status_bar_height: StatusBarHeight,
    /// Button height in bars.
    pub button_height: ButtonHeight,
    /// Sidebar row height (comfortable).
    pub row_height: RowHeight,
    /// Sidebar row height (compact).
    pub row_height_compact: RowHeightCompact,
    /// Session item indent.
    pub item_indent: ItemIndent,
    /// Status dot and chip diameter.
    pub dot_size: DotSize,
    /// Focused-pane border width.
    pub focus_border: FocusBorder,
    /// Window control glyph size.
    pub control_glyph: ControlGlyph,
    /// Disclosure arrow size.
    pub disclosure_arrow: DisclosureArrow,
    /// Memory ruler tick width.
    pub ruler_tick: RulerTick,
    /// Sidebar resize grip width.
    pub sidebar_grip: SidebarGrip,
    /// Keyboard focus ring width.
    pub focus_ring: FocusRing,
    /// Control hover tint.
    pub hover_tint: HoverTint,
    /// Row hover tint.
    pub row_hover_tint: RowHoverTint,
    /// Selected and pressed tint.
    pub selected_tint: SelectedTint,
    /// Dialog and quick-switch width.
    pub dialog_width: DialogWidth,
    /// Refused-split shake distance.
    pub shake_offset: ShakeOffset,
    /// Refused-split shake duration.
    pub shake_ms: ShakeMs,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_load_and_bounds_are_enforced() {
        let chrome: Chrome = toml::from_str("").unwrap();
        assert_eq!(chrome, Chrome::default());
        assert_eq!(chrome.focus_border.get(), 1);
        assert!(toml::from_str::<Chrome>("focus_border = 3").is_err(), "docs/09 §1: 1–2 px");
        assert!(toml::from_str::<Chrome>("status_bar_height = 8").is_err());
        assert!(toml::from_str::<Chrome>("hover_tint = 51").is_err());
        assert_eq!((chrome.sidebar_grip.get(), chrome.focus_ring.get()), (4, 2));
        assert!(toml::from_str::<Chrome>("sidebar_grip = 1").is_err());
        assert!(toml::from_str::<Chrome>("sidebar_grip = 17").is_err());
        assert!(toml::from_str::<Chrome>("focus_ring = 0").is_err());
        assert!(toml::from_str::<Chrome>("focus_ring = 5").is_err());
        assert_eq!(chrome.dialog_width.get(), 520);
        assert!(toml::from_str::<Chrome>("dialog_width = 200").is_err());
        assert_eq!(chrome.shake_offset.get(), 4);
        assert!(toml::from_str::<Chrome>("shake_offset = 0").is_err());
        assert!(toml::from_str::<Chrome>("shake_offset = 17").is_err());
        assert_eq!(chrome.shake_ms.get(), 120);
        assert!(toml::from_str::<Chrome>("shake_ms = 29").is_err());
        assert!(toml::from_str::<Chrome>("shake_ms = 121").is_err(), "docs/09 §10: ≤ 120 ms");
    }
}
