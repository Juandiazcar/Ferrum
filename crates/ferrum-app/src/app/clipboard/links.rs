//! Opening a Ctrl/Cmd+clicked link (`FR-TERM-016`, `docs/10` §3 items 6 and 7): a URL opens only
//! when its scheme is in `terminal.url_schemes`, and a `file:` URL only when it names a file of
//! this machine; a `path:line[:col]` opens with `terminal.editor_command`, filled and run as an
//! argv array, never through a shell. What does not open says why in a notice.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ferrum_config::{
    COLUMN_PLACEHOLDER, EDITOR_PLACEHOLDER, EditorCommand, FILE_PLACEHOLDER, LINE_PLACEHOLDER,
};
use ferrum_proto::SessionId;
use ferrum_ui::Notice;
use ferrum_ui::terminal::Link;

use super::super::App;
use crate::ipc::DeskChore;

/// The column given to the editor when the link names none.
const FIRST_COLUMN: u32 = 1;
/// The host names of this machine in a `file:` URL besides its own name.
const LOCAL_HOSTS: [&str; 2] = ["", "localhost"];

impl App {
    /// Opens `link`, clicked or picked in `session`, when the settings allow it.
    pub(in super::super) fn open_link(&mut self, session: SessionId, link: &Link) {
        match self.opener(session, link) {
            Ok(chore) => {
                if !self.ipc.desk(chore) {
                    self.launch_failed();
                }
            }
            Err(notice) => self.notify(&notice),
        }
    }

    /// What opens `link`, or why nothing does.
    pub(in super::super) fn opener(
        &self,
        session: SessionId,
        link: &Link,
    ) -> Result<DeskChore, Notice> {
        let terminal = &self.settings.terminal;
        match link {
            Link::Url(url) => allowed(url, terminal.url_schemes.get(), &self.host)
                .map(|()| DeskChore::Open(url.clone())),
            Link::File { path, line, col } => {
                let home = std::env::home_dir();
                let full = full_path(path, self.state.cwd_of(session), home.as_deref())?;
                let editor = std::env::var_os("EDITOR");
                let at = (*line, col.unwrap_or(FIRST_COLUMN));
                editor_argv(&terminal.editor_command, &full, at, editor)
                    .map(DeskChore::Run)
                    .ok_or(Notice::EditorUnset)
            }
        }
    }
}

/// The path written as `path`: itself when absolute, in `home` when it starts with `~`, else in
/// `cwd`. One that starts with two separators is another computer's on Windows, and refused on
/// every platform as a `file:` URL is.
fn full_path(path: &str, cwd: Option<&Path>, home: Option<&Path>) -> Result<PathBuf, Notice> {
    let is_separator = |ch: char| matches!(ch, '/' | '\\');
    if path.starts_with(is_separator) && path.chars().nth(1).is_some_and(is_separator) {
        return Err(Notice::FileElsewhere);
    }
    let path = Path::new(path);
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let (base, rest) = path.strip_prefix("~").map_or((cwd, path), |rest| (home, rest));
    base.map(|base| base.join(rest)).ok_or(Notice::DirectoryUnknown)
}

/// `Ok` when `url` may open: its scheme is one of `schemes` (any case) and a `file:` URL is of
/// this machine (`host`); else the notice that says why not.
pub(crate) fn allowed(url: &str, schemes: &[String], host: &str) -> Result<(), Notice> {
    let (scheme, rest) = url.split_once(':').unwrap_or_default();
    let scheme = scheme.to_ascii_lowercase();
    if !schemes.iter().any(|allowed| allowed.eq_ignore_ascii_case(&scheme)) {
        return Err(Notice::LinkRefused(scheme));
    }
    if scheme == "file" && !is_local(rest, host) {
        return Err(Notice::FileElsewhere);
    }
    Ok(())
}

/// Whether the `file:` URL with `rest` after its scheme names a file of this machine: its host is
/// `host`, `localhost` or none, and its path cannot be read as a Windows path of another computer
/// (`//server/share`, `/??/UNC/…`), percent-encoded or behind `.` and `..` included. Backslashes
/// and control characters, which openers read as slashes or skip, are refused anywhere.
fn is_local(rest: &str, host: &str) -> bool {
    let (authority, path) = match rest.strip_prefix("//") {
        Some(rest) => rest.split_at(rest.find('/').unwrap_or(rest.len())),
        None => ("", rest),
    };
    let is_here = |name: &str| authority.eq_ignore_ascii_case(name);
    let path = percent_decoded(path);
    if !(LOCAL_HOSTS.into_iter().any(is_here) || is_here(host))
        || path.iter().any(|byte| *byte == b'\\' || byte.is_ascii_control())
    {
        return false;
    }
    let path = path.strip_prefix(b"/").unwrap_or(&path);
    let mut depth = 0_usize;
    let mut segments = path.split(|byte| *byte == b'/').peekable();
    while let Some(segment) = segments.next() {
        match segment {
            b"." => {}
            b".." => depth = depth.saturating_sub(1),
            b"" | [b'?', ..] if depth == 0 && segments.peek().is_some() => return false,
            _ => depth = depth.saturating_add(1),
        }
    }
    true
}

/// `text` with its `%xx` escapes decoded; a `%` that starts none stays.
fn percent_decoded(text: &str) -> Vec<u8> {
    let digit =
        |byte: Option<&u8>| char::from(*byte?).to_digit(16).and_then(|d| u8::try_from(d).ok());
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.as_bytes();
    while let Some((&first, rest)) = bytes.split_first() {
        let escaped = digit(rest.first()).zip(digit(rest.get(1))).filter(|_| first == b'%');
        let (byte, left) = match escaped {
            Some((high, low)) => (high * 16 + low, rest.get(2..).unwrap_or_default()),
            None => (first, rest),
        };
        out.push(byte);
        bytes = left;
    }
    out
}

/// The editor command template with its placeholders filled: `{file}` the path, `{line}` and
/// `{col}`, `{editor}` the words of `$EDITOR` (an argument that is only `{editor}` becomes one
/// argument per word); `None` when the template needs `$EDITOR` and it is unset or blank (the file
/// must not become the program).
pub(crate) fn editor_argv(
    template: &EditorCommand,
    file: &Path,
    (line, col): (u32, u32),
    editor: Option<OsString>,
) -> Option<Vec<OsString>> {
    let editor =
        editor.map(|e| e.to_string_lossy().into_owned()).filter(|editor| !editor.trim().is_empty());
    let mut argv = Vec::new();
    for arg in template.args() {
        if arg == EDITOR_PLACEHOLDER {
            argv.extend(editor.as_deref()?.split_whitespace().map(OsString::from));
            continue;
        }
        if arg.contains(EDITOR_PLACEHOLDER) && editor.is_none() {
            return None;
        }
        let filled = arg
            .replace(EDITOR_PLACEHOLDER, editor.as_deref().unwrap_or_default())
            .replace(LINE_PLACEHOLDER, &line.to_string())
            .replace(COLUMN_PLACEHOLDER, &col.to_string());
        argv.push(fill_file(&filled, file));
    }
    (!argv.is_empty()).then_some(argv)
}

/// `arg` with `{file}` replaced by `file`, kept as an OS string (a path need not be UTF-8).
fn fill_file(arg: &str, file: &Path) -> OsString {
    let mut out = OsString::new();
    let mut parts = arg.split(FILE_PLACEHOLDER);
    out.push(parts.next().unwrap_or_default());
    for part in parts {
        out.push(file.as_os_str());
        out.push(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schemes() -> Vec<String> {
        ferrum_config::DEFAULT_URL_SCHEMES.map(str::to_owned).to_vec()
    }

    /// `AC-SEC-01` (`docs/10` §3 item 6).
    #[test]
    fn only_allowed_schemes_and_local_files_open() {
        let schemes = schemes();
        assert_eq!(allowed("https://example.test/a", &schemes, "box"), Ok(()));
        assert_eq!(allowed("HTTP://example.test", &schemes, "box"), Ok(()));
        assert_eq!(allowed("mailto:me@example.test", &schemes, "box"), Ok(()));
        assert_eq!(
            allowed("ssh://host", &schemes, "box"),
            Err(Notice::LinkRefused("ssh".into())),
            "off by default"
        );
        let script = Err(Notice::LinkRefused("javascript".into()));
        assert_eq!(allowed("javascript:alert(1)", &schemes, "box"), script);
        assert_eq!(allowed("file:///etc/hosts", &schemes, "box"), Ok(()));
        assert_eq!(allowed("file://localhost/etc/hosts", &schemes, "box"), Ok(()));
        assert_eq!(allowed("file://BOX/etc/hosts", &schemes, "box"), Ok(()));
        let elsewhere = Err(Notice::FileElsewhere);
        assert_eq!(allowed("file://other/etc/hosts", &schemes, "box"), elsewhere, "not the scheme");
        assert_eq!(allowed("no scheme", &schemes, "box"), Err(Notice::LinkRefused(String::new())));
    }

    /// `AC-SEC-01` (`docs/10` §3 item 7): an argv array, the path one argument whatever it holds.
    #[test]
    fn the_editor_template_is_filled_into_an_argv_array() {
        let file = PathBuf::from("/src/a b;$(rm -rf ~).rs");
        let default = EditorCommand::default();
        let argv = editor_argv(&default, &file, (12, 5), Some("code -w".into())).unwrap();
        assert_eq!(argv, ["code", "-w", "/src/a b;$(rm -rf ~).rs"].map(OsString::from));
        assert_eq!(editor_argv(&default, &file, (1, 1), None), None, "$EDITOR unset");
        let goto: EditorCommand =
            vec!["code".to_owned(), "--goto".to_owned(), "{file}:{line}:{col}".to_owned()]
                .try_into()
                .unwrap();
        let argv = editor_argv(&goto, &file, (12, 5), None).unwrap();
        assert_eq!(argv, ["code", "--goto", "/src/a b;$(rm -rf ~).rs:12:5"].map(OsString::from));
    }

    /// Finding 1 (`docs/10` §3 item 6): on Windows a path that starts with two separators is
    /// another computer's, however it is written.
    #[test]
    fn a_file_url_never_reaches_another_computer() {
        let refused = [
            "file:////evil/share/x",
            "file://///evil/share",
            "file://localhost//evil/share",
            r"file:\\evil\share",
            r"file:/\evil/share",
            r"file:///\evil/share",
            "file:%2F%2fevil/share",
            "file:///%2fevil/share",
            "file:/%5cevil/share",
            "file:///%5C%5Cevil/share",
            "file:///.//evil/share",
            "file:///%2e//evil/share",
            "file:///a/..//evil/share",
            "file:///??/UNC/evil/share",
            "file:/\t/evil/share",
        ];
        for url in refused {
            assert!(allowed(url, &schemes(), "box").is_err(), "{url:?}");
        }
        let local = ["file:///a//b", "file:///", "file:/etc/hosts", "file:///C:/a%20b/../c.txt"];
        for url in local {
            assert!(allowed(url, &schemes(), "box").is_ok(), "{url}");
        }
    }

    /// An empty `$EDITOR` is no editor: the clicked file must not run as the program.
    #[test]
    fn a_blank_editor_counts_as_unset() {
        let file = Path::new("/src/a.sh");
        for blank in ["", "  "] {
            let argv = editor_argv(&EditorCommand::default(), file, (1, 1), Some(blank.into()));
            assert_eq!(argv, None);
        }
    }

    /// Findings 17 and 18: `~` is the home directory, and an unknown directory says so.
    #[test]
    fn a_clicked_path_starts_at_the_home_or_the_session_directory() {
        let (cwd, home) = (Path::new("/w"), Path::new("/home/u"));
        let full = |path| full_path(path, Some(cwd), Some(home));
        assert_eq!(full("~/x.rs"), Ok(home.join("x.rs")));
        assert_eq!(full("src/x.rs"), Ok(cwd.join("src/x.rs")));
        assert_eq!(full("~x.rs"), Ok(cwd.join("~x.rs")), "a name, not the home");
        #[cfg(unix)]
        assert_eq!(full("/etc/hosts"), Ok(PathBuf::from("/etc/hosts")));
        assert_eq!(full_path("x.rs", None, Some(home)), Err(Notice::DirectoryUnknown));
        assert_eq!(full_path("~/x.rs", Some(cwd), None), Err(Notice::DirectoryUnknown));
        for elsewhere in [r"\\evil\share\x", "//evil/share/x", r"\/evil/x"] {
            assert_eq!(full(elsewhere), Err(Notice::FileElsewhere));
        }
    }
}
