//! Design tokens the spec fixes, in logical pixels, each citing its clause (`docs/09` §1, §1.1,
//! §9, `docs/spec/docs/design/brand.md`). Sizes and tints the spec does not fix are settings
//! (`appearance.chrome`, maintainer decision Q-30); platform metrics are internal constants with
//! their reason.

/// The spacing step (`docs/09` §9: spacing scale 4 px).
pub const SPACING: u32 = 4;
/// Corner radius (`docs/09` §9: 6 px).
pub const RADIUS: u32 = 6;
/// Titlebar height on Linux and Windows (`docs/09` §1.1: 36 px).
pub const TITLEBAR_HEIGHT: u32 = 36;
/// Titlebar height on macOS (`docs/09` §1.1: 38 px), where the traffic lights sit in it.
pub const TITLEBAR_HEIGHT_MAC: u32 = 38;
/// Width of a window control's hit area (`docs/09` §1.1: 46×36 px).
pub const CONTROL_WIDTH: u32 = 46;
/// Edge and corner resize hit areas (`docs/09` §1.1: 6 px).
pub const RESIZE_EDGE: u32 = 6;
/// The window's border (`docs/09` §1.1: "1 px border in the theme's border color").
pub const WINDOW_BORDER: u32 = 1;
/// The collapsed sidebar, an icon rail (`docs/09` §1: 48 px).
pub const SIDEBAR_RAIL: u32 = 48;
/// The sidebar's width bounds (`docs/09` §1: resizable 160–420 px).
pub const SIDEBAR_MIN: u32 = 160;
/// The sidebar's largest width (`docs/09` §1).
pub const SIDEBAR_MAX: u32 = 420;
/// Ticks of the status bar memory ruler, one per MB of the 50 MB budget
/// (`docs/spec/docs/design/brand.md`, signature element; `NFR-MEM-01`).
pub const RULER_TICKS: u32 = 50;

/// `AppKit`'s standard window buttons: 12 px wide each (internal platform metric).
const TRAFFIC_LIGHT: u32 = 12;
/// The gap between two traffic lights (internal platform metric).
const TRAFFIC_LIGHT_GAP: u32 = 8;
/// The first traffic light's distance from the window edge (internal platform metric).
const TRAFFIC_LIGHT_INSET: u32 = 12;
/// The traffic lights: close, minimize, zoom.
const TRAFFIC_LIGHTS: u32 = 3;
/// Room the macOS traffic lights take at the titlebar's left (`docs/09` §1.1: the mark and
/// project name follow them): the inset, three 12 px buttons and the two 8 px gaps between them,
/// 12 + 36 + 16 = 64 px.
pub const TRAFFIC_LIGHTS_WIDTH: u32 =
    TRAFFIC_LIGHT_INSET + TRAFFIC_LIGHTS * TRAFFIC_LIGHT + (TRAFFIC_LIGHTS - 1) * TRAFFIC_LIGHT_GAP;
/// The space before the titlebar's mark, from the window edge or after the traffic lights: three
/// spacing steps (`docs/09` §9 spacing scale), 12 px.
pub const TITLE_INSET: u32 = 3 * SPACING;

/// Type scale (`docs/09` §9: 11/12/13/15/18 px at 1× UI scale).
pub const TYPE_CAPTION: u32 = 11;
/// Small text: status bar, chips (`docs/09` §9).
pub const TYPE_SMALL: u32 = 12;
/// Body text: sidebar items (`docs/09` §9).
pub const TYPE_BODY: u32 = 13;
/// Titles (`docs/09` §9).
pub const TYPE_TITLE: u32 = 15;
/// Headings (`docs/09` §9).
pub const TYPE_HEADING: u32 = 18;

/// Weight steps (`docs/09` §9): body and terminal text.
pub const WEIGHT_BODY: u16 = 400;
/// Session names (`docs/09` §9).
pub const WEIGHT_SESSION: u16 = 500;
/// Labels and secondary headings (`docs/09` §9).
pub const WEIGHT_LABEL: u16 = 600;
/// Project names and titles (`docs/09` §9).
pub const WEIGHT_PROJECT: u16 = 700;
/// Emphasis: the brand wordmark, primary buttons (`docs/09` §9).
pub const WEIGHT_EMPHASIS: u16 = 800;
/// The drop indicator of a sidebar drag, in logical pixels (`docs/09` §2: "drop indicator is a
/// 2 px accent line").
pub const DROP_LINE: u32 = 2;
