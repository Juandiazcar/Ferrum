//! Settings → Shells & profiles (`FR-SESS-004`, `FR-SESS-005`, `docs/09` §8).
//!
//! Only user-defined profiles are stored; auto-detected shells come from `ferrum-platform` at run
//! time and are not persisted.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;

use crate::fields::read_fields;

/// A user-defined shell profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Profile {
    /// Display name; also the key other settings refer to.
    pub name: String,
    /// Program to run.
    pub command: String,
    /// Arguments, passed as an argv array (never through a shell string).
    pub args: Vec<String>,
    /// Extra environment variables.
    pub env: BTreeMap<String, String>,
    /// Start directory; `None` uses the project root.
    pub cwd: Option<PathBuf>,
    /// Glyph shown next to the profile name.
    pub icon: Option<String>,
    /// Inject shell integration (OSC 7 / OSC 133) for supported shells (`FR-SESS-005`: opt-out,
    /// so it is on unless the file turns it off).
    pub shell_integration: bool,
}

read_fields!(Profile { name, command, args, env, cwd, icon, shell_integration });

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            command: String::new(),
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
            icon: None,
            shell_integration: true,
        }
    }
}

impl Profile {
    /// A profile running `command` with no arguments and shell integration on.
    pub fn new(name: impl Into<String>, command: impl Into<String>) -> Self {
        Self { name: name.into(), command: command.into(), ..Self::default() }
    }
}

/// Shells & profiles section.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[non_exhaustive]
pub struct Shells {
    /// Name of the default profile; `None` uses the detected login shell (`FR-SESS-004`).
    pub default_profile: Option<String>,
    /// User-defined profiles.
    pub profiles: Vec<Profile>,
}

read_fields!(Shells { default_profile, profiles });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_integration_is_on_when_the_key_is_missing() {
        let shells: Shells =
            toml::from_str("[[profiles]]\nname = \"zsh\"\ncommand = \"/bin/zsh\"\n").unwrap();
        assert!(shells.profiles.iter().all(|p| p.shell_integration));
        assert!(Profile::new("fish", "fish").shell_integration);
        let off: Profile = toml::from_str("shell_integration = false").unwrap();
        assert!(!off.shell_integration);
    }
}
