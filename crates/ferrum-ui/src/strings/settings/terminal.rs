//! Settings → Terminal.

use super::Kind::{Choice, Fixed, OptionalText, Text, Toggle, Words};
use super::{Group, Kind, Section, set, whole};

pub(super) const SCROLLING: Group = Group {
    section: Section::Terminal,
    title: "Scrolling",
    settings: &[
        set(
            "terminal.scrollback_lines",
            "Scrollback lines",
            "Lines each new session keeps above the screen.",
            whole!(ScrollbackLines, 1_000),
        ),
        set(
            "terminal.scroll_speed",
            "Scroll speed",
            "Lines per step of the mouse wheel.",
            whole!(ScrollSpeed, 1),
        ),
        set(
            "terminal.auto_scroll_ms",
            "Drag scroll time",
            "Milliseconds per line while a selection is dragged past the edge.",
            whole!(AutoScrollMs, 10),
        ),
        set(
            "terminal.search_refresh_ms",
            "Search refresh",
            "Milliseconds between two searches of new output while the search bar is open.",
            whole!(SearchRefreshMs, 50),
        ),
    ],
};

pub(super) const CLIPBOARD: Group = Group {
    section: Section::Terminal,
    title: "Copy and paste",
    settings: &[
        set(
            "terminal.copy_on_select",
            "Copy on select",
            "Copies text as soon as it is selected.",
            Toggle,
        ),
        set(
            "terminal.smart_copy",
            "Smart copy",
            "Ctrl+C copies when text is selected, and interrupts the program otherwise.",
            Toggle,
        ),
        set(
            "terminal.paste_confirmation",
            "Paste confirmation",
            "Asks before pasting several lines into a program that would run each one.",
            Toggle,
        ),
        set(
            "terminal.paste_limit_mb",
            "Paste limit",
            "Largest paste sent, in MB.",
            whole!(PasteLimitMb, 1),
        ),
        set(
            "terminal.bracketed_paste",
            "Bracketed paste",
            "Tells programs that ask for it which text was pasted.",
            Toggle,
        ),
        set(
            "terminal.word_characters",
            "Word characters",
            "Signs a double-click takes as part of a word, besides letters and digits.",
            Text,
        ),
        set(
            "terminal.right_click",
            "Right-click (Windows)",
            "What a right-click on a terminal does.",
            Choice(&[("copy_or_paste", "Copy or paste"), ("report", "Send to program")]),
        ),
        set(
            "terminal.osc52",
            "Clipboard access (OSC 52)",
            "Whether programs may use the clipboard. Reading always asks you.",
            Choice(&[("deny", "Deny"), ("write_only", "Write only"), ("ask", "Ask to read")]),
        ),
    ],
};

pub(super) const PROGRAMS: Group = Group {
    section: Section::Terminal,
    title: "Programs",
    settings: &[
        set(
            "terminal.bell",
            "Bell",
            "What a program's bell does.",
            Choice(&[("visual", "Visual"), ("audible", "Audible"), ("off", "Off")]),
        ),
        set(
            "terminal.bell_urgency_hint",
            "Bell attention",
            "A bell asks for attention in the taskbar or Dock while the window is in the background.",
            Toggle,
        ),
        set(
            "terminal.use_program_title",
            "Program titles",
            "Names a session after the title its program sets, until you rename it.",
            Toggle,
        ),
        set(
            "terminal.option_as_alt",
            "Option as Alt (macOS)",
            "Which Option key works as Alt instead of typing special characters.",
            Choice(&[("none", "None"), ("left", "Left"), ("right", "Right"), ("both", "Both")]),
        ),
        set(
            "terminal.kitty_keyboard",
            "Kitty keyboard protocol",
            "Lets programs that ask for it tell more keys apart.",
            Toggle,
        ),
        set(
            "terminal.title_reporting",
            "Title reporting",
            "Programs cannot read the window title: it could be used to type commands for you.",
            Fixed("Off"),
        ),
    ],
};

pub(super) const LINKS: Group = Group {
    section: Section::Terminal,
    title: "Links",
    settings: &[
        set(
            "terminal.url_schemes",
            "URL schemes",
            "Links that open on a click, such as https mailto.",
            Words,
        ),
        set(
            "terminal.editor_command",
            "Editor command",
            "Runs when a file path is clicked: {editor} is $EDITOR, {file}, {line} and {col} the place.",
            Words,
        ),
        set(
            "terminal.link_characters.delimiters",
            "Link delimiters",
            "Signs that end a link.",
            Text,
        ),
        set(
            "terminal.link_characters.leading",
            "Signs before a link",
            "Left out at the start of a link.",
            Text,
        ),
        set(
            "terminal.link_characters.trailing",
            "Signs after a link",
            "Left out at the end of a link.",
            Text,
        ),
    ],
};

pub(super) const IMAGES: Group = Group {
    section: Section::Terminal,
    title: "Images",
    settings: &[
        set("terminal.images", "Images", "Shows the images programs send.", Toggle),
        set(
            "performance.image_cache_mib",
            "Image cache",
            "MB of images kept.",
            whole!(ImageCacheMib, 1),
        ),
        set(
            "terminal.paste_images",
            "Paste images",
            "Saves an image from the clipboard and pastes the path of its file.",
            Toggle,
        ),
        set(
            "terminal.clips_dir",
            "Pasted images folder",
            "Where those files are saved. Empty uses a private folder that is cleaned up.",
            OptionalText,
        ),
    ],
};
