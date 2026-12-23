//! Shell quoting of dropped and pasted paths (`FR-UI-010`, `FR-UI-011`, `docs/09` §5,
//! `docs/10` §3 item 5): control characters are percent-escaped first, then each path is quoted
//! for the session's shell so no character of it is interpreted: POSIX single quotes, PowerShell
//! single quotes with escaping, cmd double quotes. cmd expands `%VAR%` (and `!VAR!` with delayed
//! expansion) even inside double quotes, so its `%` and `!` are written outside them,
//! caret-escaped (`"a"^%"PATH"^%".txt"`), and backslashes before a quote are doubled: the program
//! that gets the line reads `\"` as a quote of the text and `\\"` as a backslash and the closing
//! quote (Microsoft, "Parsing C command-line arguments"). fish reads backslashes inside single quotes
//! (`\\` and `\'`), so its paths are single-quoted with those two escaped; POSIX quoting would let
//! a crafted name close the quote there.

use std::fmt::Write as _;

/// How a shell reads a quoted word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellKind {
    /// `sh`, `bash`, `zsh`, `dash`, `ksh` and the other POSIX shells.
    Posix,
    /// `fish`.
    Fish,
    /// `pwsh` and Windows PowerShell.
    PowerShell,
    /// `cmd.exe`.
    Cmd,
}

impl ShellKind {
    /// The kind of the shell `program` (a path or a bare name, with or without `.exe`).
    pub fn of_program(program: &str) -> Self {
        let name = program.rsplit(['/', '\\']).next().unwrap_or(program).to_ascii_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        match name {
            "fish" => Self::Fish,
            "pwsh" | "powershell" => Self::PowerShell,
            "cmd" => Self::Cmd,
            _ => Self::Posix,
        }
    }
}

/// PowerShell's single quotes: `'` and the typographic ones it also accepts (U+2018 to U+201B).
const POWERSHELL_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'];

/// `paths`, each quoted for `shell`, separated by spaces (`docs/09` §5).
pub fn quote_paths<'a>(shell: ShellKind, paths: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for path in paths {
        if !out.is_empty() {
            out.push(' ');
        }
        quote(shell, path, &mut out);
    }
    out
}

/// Appends `path` quoted for `shell` to `out`.
pub fn quote(shell: ShellKind, path: &str, out: &mut String) {
    let path = percent_escape_controls(path, shell);
    match shell {
        ShellKind::Posix => {
            out.push('\'');
            out.push_str(&path.replace('\'', r"'\''"));
            out.push('\'');
        }
        ShellKind::Fish => {
            out.push('\'');
            out.push_str(&path.replace('\\', r"\\").replace('\'', r"\'"));
            out.push('\'');
        }
        ShellKind::PowerShell => {
            out.push('\'');
            for ch in path.chars() {
                out.push(ch);
                if POWERSHELL_QUOTES.contains(&ch) {
                    out.push(ch); // doubled: a literal quote
                }
            }
            out.push('\'');
        }
        ShellKind::Cmd => {
            // shortcut: the caret form is for the default, delayed expansion off. With `cmd /v:on`
            // no variable is expanded either (`!"x"!` names none) but the name loses its `!`:
            // no form reads the same in both, and the shell's mode is not known.
            out.push('"');
            let mut backslashes = 0; // since the last other character
            for ch in path.chars() {
                if matches!(ch, '%' | '!') {
                    close_cmd_quote(backslashes, out); // `^` escapes it out there
                    out.push('^');
                    out.push(ch);
                    out.push('"');
                } else {
                    out.push(ch);
                }
                backslashes = if ch == '\\' { backslashes + 1 } else { 0 };
            }
            close_cmd_quote(backslashes, out);
        }
    }
}

/// Ends a double-quoted part whose text ends in `backslashes` backslashes, doubling them.
fn close_cmd_quote(backslashes: usize, out: &mut String) {
    out.extend(std::iter::repeat_n('\\', backslashes));
    out.push('"');
}

/// `path` with each control character (and, for cmd, `"`, which it cannot quote) written as
/// `%XX` per UTF-8 byte (`docs/10` §3 item 5).
fn percent_escape_controls(path: &str, shell: ShellKind) -> String {
    let mut out = String::with_capacity(path.len());
    for ch in path.chars() {
        if ch.is_control() || (shell == ShellKind::Cmd && ch == '"') {
            let mut buffer = [0; 4];
            for byte in ch.encode_utf8(&mut buffer).bytes() {
                let _ = write!(out, "%{byte:02X}"); // writing to a String never fails
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quoted(shell: ShellKind, path: &str) -> String {
        quote_paths(shell, [path])
    }

    /// `AC-UI-02` (quoting per shell) and `AC-SEC-01` (`docs/10` §3 item 5).
    #[test]
    fn each_shell_gets_its_own_quoting() {
        let path = "/tmp/it's a $(file) `x`.txt";
        assert_eq!(quoted(ShellKind::Posix, path), r"'/tmp/it'\''s a $(file) `x`.txt'");
        assert_eq!(quoted(ShellKind::Fish, path), r"'/tmp/it\'s a $(file) `x`.txt'");
        let windows = r"C:\Users\me\it's ‘q’ $env:X.txt";
        assert_eq!(quoted(ShellKind::PowerShell, windows), r"'C:\Users\me\it''s ‘‘q’’ $env:X.txt'");
        assert_eq!(quoted(ShellKind::Cmd, r"C:\a b&c|d.txt"), r#""C:\a b&c|d.txt""#);
    }

    #[test]
    fn a_crafted_name_cannot_leave_the_quotes() {
        // fish: under POSIX quoting `\'` would close nothing and the rest would run.
        assert_eq!(quoted(ShellKind::Fish, r"x\'; rm -rf ~ #"), r"'x\\\'; rm -rf ~ #'");
        assert_eq!(quoted(ShellKind::Cmd, "a\"&calc"), r#""a"^%"22&calc""#);
    }

    /// cmd expands `%VAR%` and `!VAR!` inside double quotes: they go outside, caret-escaped.
    #[test]
    fn cmd_variables_in_a_crafted_name_are_not_expanded() {
        assert_eq!(quoted(ShellKind::Cmd, "%PATH%.txt"), r#"""^%"PATH"^%".txt""#);
        assert_eq!(quoted(ShellKind::Cmd, r"C:\a !x! b"), r#""C:\a "^!"x"^!" b""#);
        assert_eq!(quoted(ShellKind::Cmd, "%USERPROFILE%"), r#"""^%"USERPROFILE"^%"""#);
    }

    #[test]
    fn control_characters_are_percent_escaped() {
        assert_eq!(quoted(ShellKind::Posix, "a\nb\x1b[31m\u{85}c"), "'a%0Ab%1B[31m%C2%85c'");
    }

    #[test]
    fn paths_are_separated_by_spaces_and_shells_are_known_by_name() {
        let both = quote_paths(ShellKind::Posix, ["/a b", "/c"]);
        assert_eq!(both, "'/a b' '/c'");
        assert_eq!(ShellKind::of_program("/usr/bin/fish"), ShellKind::Fish);
        assert_eq!(
            ShellKind::of_program(r"C:\Program Files\PowerShell\7\PWSH.EXE"),
            ShellKind::PowerShell
        );
        assert_eq!(ShellKind::of_program("powershell.exe"), ShellKind::PowerShell);
        assert_eq!(ShellKind::of_program(r"C:\Windows\system32\cmd.exe"), ShellKind::Cmd);
        assert_eq!(ShellKind::of_program("/bin/zsh"), ShellKind::Posix);
        assert_eq!(ShellKind::of_program("bash"), ShellKind::Posix);
    }

    /// A backslash before the closing quote would escape it and join the next path.
    #[test]
    fn cmd_backslashes_before_a_quote_are_doubled() {
        assert_eq!(quote_paths(ShellKind::Cmd, [r"C:\a b\", "x"]), r#""C:\a b\\" "x""#);
        assert_eq!(quoted(ShellKind::Cmd, r"C:\%x%\\"), r#""C:\\"^%"x"^%"\\\\""#);
        assert_eq!(quoted(ShellKind::Cmd, r"C:\a\b"), r#""C:\a\b""#, "the others stay");
    }

    /// Set for the process [`a_real_cmd_passes_the_names_unchanged`] starts.
    #[cfg(windows)]
    const CHILD: &str = "FERRUM_QUOTE_CHILD";

    /// Not a test by itself: run by the next one through `cmd`, it prints its last argument.
    #[cfg(windows)]
    #[test]
    fn prints_its_last_argument() {
        if std::env::var_os(CHILD).is_some() {
            let last = std::env::args().next_back().unwrap();
            std::io::Write::write_all(&mut std::io::stdout(), format!("<{last}>\n").as_bytes())
                .unwrap();
        }
    }

    /// What a program started by a real `cmd /C` gets for `path` quoted.
    #[cfg(windows)]
    fn through_cmd(delayed_expansion: &str, path: &str) -> String {
        use std::os::windows::process::CommandExt as _;
        let exe = std::env::current_exe().unwrap();
        let child = "--exact --nocapture quote::tests::prints_its_last_argument";
        let line = format!("\"{}\" {child} {}", exe.display(), quoted(ShellKind::Cmd, path));
        let output = std::process::Command::new("cmd")
            .raw_arg(format!("/D /S {delayed_expansion} /C \"{line}\""))
            .env(CHILD, "1")
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// Finding 28: names come through a real `cmd` as they are.
    #[cfg(windows)]
    #[test]
    fn a_real_cmd_passes_the_names_unchanged() {
        let names = [
            r"C:\a b\c.txt",
            r"C:\a b\",
            r"C:\dir\\",
            "%PATH%",
            r"C:\%PATH%\",
            "100%.txt",
            "!PATH!",
            r"C:\!x\",
            "a^b&c|d(e)f,g;h=i.txt",
            "it's \u{e9}.txt",
        ];
        for name in names {
            let output = through_cmd("/V:OFF", name);
            assert!(output.contains(&format!("<{name}>")), "{name}: {output}");
        }
        let output = through_cmd("/V:ON", "!PATH!");
        assert!(!output.contains(&std::env::var("PATH").unwrap()), "nothing expands: {output}");
    }
}
