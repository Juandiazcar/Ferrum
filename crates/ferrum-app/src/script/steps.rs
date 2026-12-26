//! The steps of a test script, parsed from its lines.

use std::path::PathBuf;

/// One step (see the module docs of `script`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// Wait until the pane shows the text.
    WaitText(String),
    /// Wait until the window's title is the text.
    WaitTitle(String),
    /// Type the text.
    Type(String),
    /// Press one key by name.
    Key(String),
    /// Press a shortcut through the keymap.
    Chord(String),
    /// Write the next frame as a BMP.
    Snapshot(PathBuf),
    /// Time keystrokes.
    Latency {
        /// How many.
        count: usize,
        /// Where the times go.
        path: PathBuf,
    },
    /// Time wheel notches up through the history.
    Scroll {
        /// How many.
        count: usize,
        /// Where the times go.
        path: PathBuf,
    },
    /// Time the next frames presented.
    Frames {
        /// How many.
        count: usize,
        /// Where the times go.
        path: PathBuf,
    },
    /// Time the app's first frame and the first one that shows the text.
    Shown {
        /// Where the times go.
        path: PathBuf,
        /// The text.
        text: String,
    },
    /// Signal the test.
    Ready(PathBuf),
    /// Write the memory report.
    Report(PathBuf),
    /// Write what the system has of the window and of the menu bar.
    Desktop(PathBuf),
    /// Resize the window (logical pixels).
    Resize(u32, u32),
    /// Minimize the window and sample the memory once it is hidden.
    Minimize,
    /// Restore the window and sample the memory once it is painted again.
    Restore,
    /// Wait until a character the embedded font lacks is drawn with the system fonts.
    WaitFonts,
    /// The steps after it are for this window (1: the first one opened), once it is there.
    Window(u32),
    /// Wait until this many windows are open.
    Windows(usize),
    /// Close the window, as its button does.
    CloseWindow,
    /// End the app.
    Quit,
    /// Start a quick terminal (the empty state's button, `docs/09` §2), once the daemon's state
    /// arrived.
    QuickTerminal,
}

impl Step {
    /// The step of `line`; `None` for a blank, a `#` comment or an unknown step (logged).
    pub(crate) fn parse(line: &str) -> Option<Self> {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
        let step = match name {
            "wait-text" => Self::WaitText(rest.to_owned()),
            "wait-title" => Self::WaitTitle(rest.to_owned()),
            "type" => Self::Type(rest.to_owned()),
            "key" => Self::Key(rest.to_owned()),
            "chord" => Self::Chord(rest.to_owned()),
            "snapshot" => Self::Snapshot(PathBuf::from(rest)),
            "latency" => {
                let (count, path) = rest.split_once(' ')?;
                Self::Latency { count: count.parse().ok()?, path: PathBuf::from(path) }
            }
            "scroll" => {
                let (count, path) = rest.split_once(' ')?;
                Self::Scroll { count: count.parse().ok()?, path: PathBuf::from(path) }
            }
            "pane-frames" => {
                let (count, path) = rest.split_once(' ')?;
                Self::Frames { count: count.parse().ok()?, path: PathBuf::from(path) }
            }
            "shown" => {
                let (path, text) = rest.split_once(' ')?;
                Self::Shown { path: PathBuf::from(path), text: text.to_owned() }
            }
            "ready" => Self::Ready(PathBuf::from(rest)),
            "report" => Self::Report(PathBuf::from(rest)),
            "desktop" => Self::Desktop(PathBuf::from(rest)),
            "resize" => {
                let (width, height) = rest.split_once(' ')?;
                Self::Resize(width.parse().ok()?, height.parse().ok()?)
            }
            "minimize" => Self::Minimize,
            "restore" => Self::Restore,
            "wait-fonts" => Self::WaitFonts,
            "window" => Self::Window(rest.parse().ok()?),
            "windows" => Self::Windows(rest.parse().ok()?),
            "close-window" => Self::CloseWindow,
            "quit" => Self::Quit,
            "quick-terminal" => Self::QuickTerminal,
            _ => {
                tracing::error!("a test script step is unknown");
                return None;
            }
        };
        Some(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_become_steps() {
        assert_eq!(Step::parse("wait-text $ "), Some(Step::WaitText("$".into())));
        assert_eq!(Step::parse("wait-title a b"), Some(Step::WaitTitle("a b".into())));
        assert_eq!(Step::parse("type vim x"), Some(Step::Type("vim x".into())));
        assert_eq!(Step::parse("resize 800 600"), Some(Step::Resize(800, 600)));
        let latency = Step::parse("latency 30 /tmp/l");
        assert_eq!(latency, Some(Step::Latency { count: 30, path: "/tmp/l".into() }));
        let scroll = Step::parse("scroll 9 /tmp/w");
        assert_eq!(scroll, Some(Step::Scroll { count: 9, path: "/tmp/w".into() }));
        let frames = Step::parse("pane-frames 2 /tmp/f");
        assert_eq!(frames, Some(Step::Frames { count: 2, path: "/tmp/f".into() }));
        let shown = Step::parse("shown /tmp/s a b");
        assert_eq!(shown, Some(Step::Shown { path: "/tmp/s".into(), text: "a b".into() }));
        assert_eq!(Step::parse("# note"), None);
        assert_eq!(Step::parse("dance"), None);
        assert_eq!(Step::parse("minimize"), Some(Step::Minimize));
        assert_eq!(Step::parse("restore"), Some(Step::Restore));
        assert_eq!(Step::parse("window 2"), Some(Step::Window(2)));
        assert_eq!(Step::parse("desktop /tmp/d"), Some(Step::Desktop("/tmp/d".into())));
        assert_eq!(Step::parse("windows 1"), Some(Step::Windows(1)));
        assert_eq!(Step::parse("close-window"), Some(Step::CloseWindow));
        assert_eq!(Step::parse("quit"), Some(Step::Quit));
        assert_eq!(Step::parse("wait-fonts"), Some(Step::WaitFonts));
        assert_eq!(Step::parse("quick-terminal"), Some(Step::QuickTerminal));
    }
}
