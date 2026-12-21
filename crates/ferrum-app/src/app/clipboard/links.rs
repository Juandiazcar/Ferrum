//! Opening a Ctrl/Cmd+clicked link (`FR-TERM-016`, `docs/10` §3 items 6 and 7): a URL opens only
//! when its scheme is in `terminal.url_schemes`, and a `file:` URL only when its host is this
//! machine; a `path:line[:col]` opens with `terminal.editor_command`, filled and run as an argv
//! array, never through a shell. A path relative to nothing known is not opened.

use std::ffi::OsString;
use std::path::Path;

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
    /// Opens `link`, clicked in `session`, when the settings allow it.
    pub(in super::super) fn open_link(&mut self, session: SessionId, link: &Link) {
        match link {
            Link::Url(url) => {
                match allowed(url, self.settings.terminal.url_schemes.get(), &self.host) {
                    Ok(()) => self.ipc.desk(DeskChore::Open(url.clone())),
                    Err(scheme) => self.notify(&Notice::LinkRefused(scheme)),
                }
            }
            Link::File { path, line, col } => {
                let path = Path::new(path);
                let full = if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    let Some(cwd) = self.state.cwd_of(session) else {
                        return tracing::debug!("a relative path with no known directory");
                    };
                    cwd.join(path)
                };
                let editor = std::env::var_os("EDITOR");
                let at = (*line, col.unwrap_or(FIRST_COLUMN));
                let template = &self.settings.terminal.editor_command;
                if let Some(argv) = editor_argv(template, &full, at, editor) {
                    self.ipc.desk(DeskChore::Run(argv));
                } else {
                    tracing::warn!("the editor command needs $EDITOR, which is not set");
                }
            }
        }
    }
}

/// `Ok` when `url` may open: its scheme is one of `schemes` (any case) and, for `file:`, its
/// host is this machine (`host`, `localhost` or none); else the scheme refused.
pub(crate) fn allowed(url: &str, schemes: &[String], host: &str) -> Result<(), String> {
    let scheme = url.split_once(':').map_or("", |(scheme, _)| scheme).to_ascii_lowercase();
    if !schemes.iter().any(|allowed| allowed.eq_ignore_ascii_case(&scheme)) {
        return Err(scheme);
    }
    if scheme == "file" {
        let rest = url.get(scheme.len() + 1..).unwrap_or_default();
        let authority = rest.strip_prefix("//").map_or("", |r| r.split('/').next().unwrap_or(""));
        let local = LOCAL_HOSTS.iter().any(|local| local.eq_ignore_ascii_case(authority))
            || authority.eq_ignore_ascii_case(host);
        if !local {
            return Err(scheme);
        }
    }
    Ok(())
}

/// The editor command template with its placeholders filled: `{file}` the path, `{line}` and
/// `{col}`, `{editor}` the words of `$EDITOR` (an argument that is only `{editor}` becomes one
/// argument per word); `None` when the template needs `$EDITOR` and it is unset.
pub(crate) fn editor_argv(
    template: &EditorCommand,
    file: &Path,
    (line, col): (u32, u32),
    editor: Option<OsString>,
) -> Option<Vec<OsString>> {
    let editor = editor.map(|e| e.to_string_lossy().into_owned());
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
        assert_eq!(allowed("ssh://host", &schemes, "box"), Err("ssh".into()), "off by default");
        assert_eq!(allowed("javascript:alert(1)", &schemes, "box"), Err("javascript".into()));
        assert_eq!(allowed("file:///etc/hosts", &schemes, "box"), Ok(()));
        assert_eq!(allowed("file://localhost/etc/hosts", &schemes, "box"), Ok(()));
        assert_eq!(allowed("file://BOX/etc/hosts", &schemes, "box"), Ok(()));
        assert_eq!(allowed("file://other/etc/hosts", &schemes, "box"), Err("file".into()));
        assert_eq!(allowed("no scheme", &schemes, "box"), Err(String::new()));
    }

    /// `AC-SEC-01` (`docs/10` §3 item 7): an argv array, the path one argument whatever it holds.
    #[test]
    fn the_editor_template_is_filled_into_an_argv_array() {
        let file = std::path::PathBuf::from("/src/a b;$(rm -rf ~).rs");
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
}
