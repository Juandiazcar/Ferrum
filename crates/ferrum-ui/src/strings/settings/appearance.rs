//! Settings → Appearance.

use super::Kind::{Choice, Color, Font, Ligatures, Theme, Toggle};
use super::{Group, Kind, Section, decimal, set, whole};

pub(super) const THEME: Group = Group {
    section: Section::Appearance,
    title: "Theme",
    settings: &[
        set("appearance.theme", "Theme", "Colors of the terminal and the window.", Theme),
        set(
            "appearance.project_tint",
            "Project color tint",
            "Tints the terminal background slightly with the color of its project.",
            Toggle,
        ),
        set(
            "appearance.minimum_contrast",
            "Minimum contrast",
            "Moves text toward white or black until it is this readable (1 leaves colors alone, 4.5 suits most text).",
            decimal!(MinimumContrast, 0.5),
        ),
    ],
};

pub(super) const TEXT: Group = Group {
    section: Section::Appearance,
    title: "Text",
    settings: &[
        set(
            "appearance.font_family",
            "Font",
            "The monospaced font of the terminal and the window. While it is the default, a theme can bring its own.",
            Font,
        ),
        set(
            "appearance.font_size",
            "Font size",
            "Size of the terminal text in points. While it is the default, a theme can bring its own.",
            decimal!(FontSize, 1.0),
        ),
        set(
            "appearance.line_height",
            "Line height",
            "Height of a line, as a multiple of the font's own.",
            decimal!(LineHeight, 0.05),
        ),
        set(
            "appearance.letter_spacing",
            "Letter spacing",
            "Pixels added between characters.",
            decimal!(LetterSpacing, 0.5),
        ),
        set(
            "appearance.bold_is_bright",
            "Bold as bright",
            "Shows bold text in the bright version of its color.",
            Toggle,
        ),
        set(
            "appearance.dim_text",
            "Dim text",
            "How strong faint text and ended sessions are, in percent of their color.",
            whole!(DimText, 5),
        ),
        set(
            "appearance.ligature_fonts",
            "Ligatures",
            "Joins characters such as -> into one sign in {a}. Not with letter spacing.",
            Ligatures,
        ),
        set(
            "appearance.lcd_text",
            "Subpixel text",
            "Sharper text on low-resolution LCD screens, with slight color fringes.",
            Toggle,
        ),
    ],
};

pub(super) const CURSOR: Group = Group {
    section: Section::Appearance,
    title: "Cursor",
    settings: &[
        set(
            "appearance.cursor_style",
            "Cursor style",
            "Shape of the cursor until a program asks for another.",
            Choice(&[("block", "Block"), ("underline", "Underline"), ("bar", "Bar")]),
        ),
        set(
            "appearance.cursor_blink",
            "Cursor blink",
            "Lets the cursor blink while the window has the keyboard.",
            Toggle,
        ),
        set(
            "appearance.cursor_blink_ms",
            "Blink time",
            "Milliseconds the cursor stays shown or hidden.",
            whole!(CursorBlinkMs, 50),
        ),
        set(
            "appearance.cursor_color",
            "Cursor color",
            "A color such as #e8590c. Empty uses the theme's.",
            Color,
        ),
    ],
};

pub(super) const LAYOUT: Group = Group {
    section: Section::Appearance,
    title: "Layout",
    settings: &[
        set(
            "appearance.padding_x",
            "Side padding",
            "Pixels between the terminal text and the sides of its pane.",
            whole!(PaddingX, 1),
        ),
        set(
            "appearance.padding_y",
            "Top padding",
            "Pixels between the terminal text and the top and bottom of its pane.",
            whole!(PaddingY, 1),
        ),
        set(
            "appearance.sidebar_width",
            "Sidebar width",
            "Pixels. Dragging the sidebar's edge changes it for this window only.",
            whole!(SidebarWidth, 8),
        ),
        set(
            "appearance.sidebar_density",
            "Sidebar density",
            "Height of the sidebar's rows.",
            Choice(&[("comfortable", "Comfortable"), ("compact", "Compact")]),
        ),
        set(
            "appearance.ui_scale",
            "UI scale",
            "Size of the window's own text and buttons, in percent. The terminal text keeps its size.",
            whole!(UiScale, 5),
        ),
    ],
};

pub(super) const MOTION: Group = Group {
    section: Section::Appearance,
    title: "Motion",
    settings: &[
        set(
            "appearance.animations",
            "Animations",
            "Short transitions, never longer than 120 ms.",
            Toggle,
        ),
        set(
            "appearance.reduced_motion",
            "Reduced motion",
            "Nothing moves, whatever the setting above says.",
            Toggle,
        ),
    ],
};

pub(super) const CHROME: Group = Group {
    section: Section::Appearance,
    title: "Sizes and tints",
    settings: &[
        set(
            "appearance.chrome.status_bar_height",
            "Status bar height",
            "Pixels.",
            whole!(StatusBarHeight, 1),
        ),
        set(
            "appearance.chrome.button_height",
            "Bar button height",
            "Pixels, for buttons inside a bar.",
            whole!(ButtonHeight, 1),
        ),
        set(
            "appearance.chrome.row_height",
            "Row height",
            "Pixels of a sidebar row with comfortable density.",
            whole!(RowHeight, 1),
        ),
        set(
            "appearance.chrome.row_height_compact",
            "Compact row height",
            "Pixels of a sidebar row with compact density.",
            whole!(RowHeightCompact, 1),
        ),
        set(
            "appearance.chrome.item_indent",
            "Session indent",
            "Pixels a session sits to the right of its project.",
            whole!(ItemIndent, 4),
        ),
        set(
            "appearance.chrome.dot_size",
            "Dot size",
            "Pixels of the status dots and project colors.",
            whole!(DotSize, 1),
        ),
        set(
            "appearance.chrome.focus_border",
            "Focused pane border",
            "Pixels of the border around the pane with the keyboard.",
            whole!(FocusBorder, 1),
        ),
        set(
            "appearance.chrome.focus_ring",
            "Focus ring",
            "Pixels of the ring around the control with the keyboard.",
            whole!(FocusRing, 1),
        ),
        set(
            "appearance.chrome.control_glyph",
            "Window button glyphs",
            "Pixels of the signs on the window's buttons.",
            whole!(ControlGlyph, 1),
        ),
        set(
            "appearance.chrome.disclosure_arrow",
            "Project arrow",
            "Pixels of the arrow that folds a project.",
            whole!(DisclosureArrow, 1),
        ),
        set(
            "appearance.chrome.ruler_tick",
            "Memory ruler tick",
            "Pixels of a tick in the status bar's memory ruler.",
            whole!(RulerTick, 1),
        ),
        set(
            "appearance.chrome.sidebar_grip",
            "Sidebar grip",
            "Pixels at the sidebar's edge that start a resize.",
            whole!(SidebarGrip, 1),
        ),
        set(
            "appearance.chrome.scrollbar_width",
            "Scrollbar width",
            "Pixels.",
            whole!(ScrollbarWidth, 1),
        ),
        set(
            "appearance.chrome.scrollbar_linger_ms",
            "Scrollbar time",
            "Milliseconds the scrollbar stays after a scroll.",
            whole!(ScrollbarLingerMs, 100),
        ),
        set("appearance.chrome.dialog_width", "Dialog width", "Pixels.", whole!(DialogWidth, 20)),
        set(
            "appearance.chrome.search_width",
            "Search bar width",
            "Pixels.",
            whole!(SearchWidth, 20),
        ),
        set(
            "appearance.chrome.hover_tint",
            "Hover tint",
            "Percent of the text color on a button under the pointer.",
            whole!(HoverTint, 1),
        ),
        set(
            "appearance.chrome.row_hover_tint",
            "Row hover tint",
            "Percent of the text color on a sidebar row under the pointer.",
            whole!(RowHoverTint, 1),
        ),
        set(
            "appearance.chrome.selected_tint",
            "Selection tint",
            "Percent of the accent color on what is selected.",
            whole!(SelectedTint, 1),
        ),
        set(
            "appearance.chrome.match_tint",
            "Search match tint",
            "Percent of the theme's yellow on search matches.",
            whole!(MatchTint, 5),
        ),
        set(
            "appearance.chrome.project_tint",
            "Project tint strength",
            "Percent of the project's color on the terminal background, with the project tint on.",
            whole!(ProjectTint, 1),
        ),
        set(
            "appearance.chrome.shake_offset",
            "Shake distance",
            "Pixels a pane moves when it is too small to split.",
            whole!(ShakeOffset, 1),
        ),
        set(
            "appearance.chrome.shake_ms",
            "Shake time",
            "Milliseconds that movement lasts.",
            whole!(ShakeMs, 10),
        ),
    ],
};
