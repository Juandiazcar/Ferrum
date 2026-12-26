//! The fonts and shells of this computer, for the settings (`docs/09` §8): `ferrum
//! --list-installed <token>`, started by the UI's IPC thread like the picker, finds them, prints
//! them and exits. `wsl.exe` may take seconds to answer and a font scan reads hundreds of files:
//! neither can hold the thread that carries the terminals (`NFR-PERF-01`), and what a scan
//! needs in memory goes with the process.

use std::io::Write as _;

use anyhow::Context as _;
use ferrum_config::{ConfigError, Schema, store};
use ferrum_render::font::SystemFonts;
use ferrum_ui::edit::settings::{Installed, ShellChoice};
use serde::{Deserialize, Serialize};

/// Version of the text between the two processes, which are one program.
const PIPE_SCHEMA: Schema = Schema { name: "installed", current: 1, migrations: &[] };

/// The two lists. A font is its name; a shell its name, its program and its arguments.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Printed {
    fonts: Vec<Vec<String>>,
    shells: Vec<Vec<String>>,
}

/// Runs the helper.
///
/// # Errors
/// The output could not be written.
pub(crate) fn run() -> anyhow::Result<()> {
    let text = encode(found()).context("the fonts and shells could not be printed")?;
    let mut out = std::io::stdout().lock();
    out.write_all(text.as_bytes()).context("the fonts and shells could not be printed")?;
    out.flush().context("the fonts and shells could not be printed")
}

fn found() -> Installed {
    let system = SystemFonts::scan();
    let fonts = system.monospace_families().into_iter().map(str::to_owned).collect();
    let shell = |shell: ferrum_platform::InstalledShell| {
        // `docs/11` §4: a path that is no text is left out, never changed.
        let command = shell.program.to_str()?.to_owned();
        Some(ShellChoice { name: shell.name, command, args: shell.args })
    };
    let shells = ferrum_platform::installed_shells().into_iter().filter_map(shell).collect();
    Installed { fonts, shells }
}

fn encode(installed: Installed) -> Result<String, ConfigError> {
    let shell = |shell: ShellChoice| [vec![shell.name, shell.command], shell.args].concat();
    let printed = Printed {
        fonts: installed.fonts.into_iter().map(|name| vec![name]).collect(),
        shells: installed.shells.into_iter().map(shell).collect(),
    };
    store::to_toml_string(&printed, &PIPE_SCHEMA)
}

/// What the helper printed.
///
/// # Errors
/// [`ConfigError`] when it is something else.
pub(crate) fn decode(text: &str) -> Result<Installed, ConfigError> {
    let (printed, _) = store::parse::<Printed>(text, &PIPE_SCHEMA)?;
    let shell = |words: Vec<String>| {
        let mut words = words.into_iter();
        Some(ShellChoice { name: words.next()?, command: words.next()?, args: words.collect() })
    };
    let shells = printed.shells.into_iter().filter_map(shell).collect();
    Ok(Installed { fonts: printed.fonts.into_iter().flatten().collect(), shells })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_found_comes_back_as_it_was() {
        let installed = found();
        assert_ne!(installed.shells, [], "a computer has a shell");
        assert_eq!(decode(&encode(installed.clone()).unwrap()).unwrap(), installed);
        let args = vec!["-d".to_owned(), "Ubuntu \"x\"\n".to_owned()];
        let shell = ShellChoice { name: "Ubuntu".into(), command: r"C:\w s\wsl.exe".into(), args };
        let one = Installed { fonts: vec!["A \u{e9}".into()], shells: vec![shell] };
        assert_eq!(decode(&encode(one.clone()).unwrap()).unwrap(), one);
        assert!(decode("not [").is_err());
    }
}
