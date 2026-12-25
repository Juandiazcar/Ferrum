//! What of an archive can run a program or loosen a protection (`docs/10` §1, §3 items 4 and 6),
//! for the review before an import: the profiles and the default one, the editor command, the
//! protections of pastes, the clipboard policy, the links that open, where images go, the
//! updates, and the startup commands of projects. Only what an import would change here, for each
//! way to import. An archive is untrusted, so a value is cut to one line, which says how much is
//! missing, and characters that hide or reorder others are written as escapes.

use std::fmt::Write as _;
use std::path::Path;

use ferrum_config::archive::Section;
use ferrum_config::store::{parse, read_capped};
use ferrum_config::{
    Channel, Osc52Policy, Profile, SETTINGS_FILE, SETTINGS_SCHEMA, Settings, Shells, Terminal,
    incoming_settings,
};
use ferrum_platform::Dirs;
use ferrum_project::transfer::{Concern, ConcernKind, Concerns, ImportMode, MAX_CONCERNS};
use ferrum_project::{PROJECT_SCHEMA, PROJECTS_DIR, ProjectParts, RecipeSession};

use super::{Step, config_failure};

/// Most characters shown of a value or name; the rest is an ellipsis and counted. Reason: about
/// four lines of the dialog, more than any command a person wrote.
const MAX_SHOWN_CHARS: usize = 240;

/// The concerns of importing what `staging` holds, `projects` among it.
pub(super) fn concerns(
    dirs: &Dirs,
    (staging, projects): (&Path, &[ProjectParts]),
    mode: ImportMode,
) -> Step<Concerns> {
    let archive = staging.join(Section::Config.dir_name()).join(SETTINGS_FILE);
    let archive = read_capped(&archive).map_err(|error| config_failure(&error))?;
    let mut listed = Vec::new();
    if let Some(archive) = archive {
        let here = read_capped(&dirs.config.join(SETTINGS_FILE)).ok().flatten();
        let before = here.as_deref().and_then(|text| parse(text, &SETTINGS_SCHEMA).ok());
        let before: Settings = before.map(|(settings, _)| settings).unwrap_or_default();
        let replaced = || incoming_settings(&archive, None);
        let after = match (mode, &here) {
            // A file here that cannot be merged fails later; the archive's says enough now.
            (ImportMode::Merge, Some(here)) => {
                incoming_settings(&archive, Some(here)).or_else(|_| replaced())
            }
            _ => replaced(),
        };
        let after = after.and_then(|text| parse(&text, &SETTINGS_SCHEMA));
        let (after, _) = after.map_err(|error| config_failure(&error))?;
        of_settings(&before, &after, &mut listed);
    }
    for project in projects {
        of_project(dirs, project, mode, &mut listed);
    }
    let unlisted = listed.len().saturating_sub(MAX_CONCERNS);
    listed.truncate(MAX_CONCERNS);
    Ok(Concerns { more: u32::try_from(unlisted).unwrap_or(u32::MAX), listed })
}

fn concern(kind: ConcernKind, of: &str, value: &str) -> Concern {
    let ((of, cut_of), (value, cut)) = (one_line(of), one_line(value));
    Concern { kind, of, value, cut: u32::try_from(cut_of + cut).unwrap_or(u32::MAX) }
}

/// What differs from `before` in `after`.
fn of_settings(before: &Settings, after: &Settings, out: &mut Vec<Concern>) {
    for profile in &after.shells.profiles {
        let known = before.shells.profiles.iter().find(|known| known.name == profile.name);
        let runs = |profile: &Profile| (profile.command.clone(), profile.args.clone());
        if known.map(runs) != Some(runs(profile)) {
            let words = std::iter::once(&profile.command).chain(&profile.args);
            out.push(concern(ConcernKind::Profile, &profile.name, &command_line(words)));
        }
        if !profile.env.is_empty() && known.map(|known| &known.env) != Some(&profile.env) {
            let pairs: Vec<String> =
                profile.env.iter().map(|(name, value)| format!("{name}={value}")).collect();
            out.push(concern(ConcernKind::ProfileEnv, &profile.name, &command_line(&pairs)));
        }
        let dir = profile.cwd.as_ref();
        if let Some(dir) = dir.filter(|_| known.and_then(|known| known.cwd.as_ref()) != dir) {
            out.push(concern(ConcernKind::ProfileDir, &profile.name, &dir.to_string_lossy()));
        }
    }
    let default = default_profile(&after.shells);
    if let Some(name) = default.filter(|_| default != default_profile(&before.shells)) {
        out.push(concern(ConcernKind::DefaultProfile, "", name));
    }
    of_terminal(&before.terminal, &after.terminal, out);
    let (old, new) = (before.updates, after.updates);
    if new.check_automatically != old.check_automatically {
        out.push(concern(ConcernKind::UpdateCheck, "", on_off(new.check_automatically)));
    }
    if new.channel != old.channel {
        out.push(concern(ConcernKind::UpdateChannel, "", channel(new.channel)));
    }
}

fn of_terminal(old: &Terminal, new: &Terminal, out: &mut Vec<Concern>) {
    if new.editor_command != old.editor_command {
        let line = command_line(new.editor_command.args());
        out.push(concern(ConcernKind::EditorCommand, "", &line));
    }
    if old.paste_confirmation && !new.paste_confirmation {
        out.push(concern(ConcernKind::PasteConfirmation, "", on_off(false)));
    }
    if old.bracketed_paste && !new.bracketed_paste {
        out.push(concern(ConcernKind::BracketedPaste, "", on_off(false)));
    }
    if new.osc52 != old.osc52 {
        out.push(concern(ConcernKind::Osc52, "", policy(new.osc52)));
    }
    if new.url_schemes != old.url_schemes {
        out.push(concern(ConcernKind::UrlSchemes, "", &new.url_schemes.get().join(", ")));
    }
    if let Some(dir) = new.clips_dir.as_ref().filter(|_| new.clips_dir != old.clips_dir) {
        out.push(concern(ConcernKind::ClipsDir, "", &dir.to_string_lossy()));
    }
}

fn on_off(is_on: bool) -> &'static str {
    if is_on { "on" } else { "off" }
}

/// The channel as `settings.toml` names it.
fn channel(channel: Channel) -> &'static str {
    match channel {
        Channel::Stable => "stable",
        Channel::Beta => "beta",
        _ => "unknown", // one this version does not have cannot be loaded
    }
}

/// The profile of a session that names none, as the daemon chooses it.
fn default_profile(shells: &Shells) -> Option<&str> {
    let first = shells.profiles.first().map(|profile| profile.name.as_str());
    shells.default_profile.as_deref().or(first)
}

/// The startup commands of `project` that the project here, if any, does not have.
fn of_project(dirs: &Dirs, project: &ProjectParts, mode: ImportMode, out: &mut Vec<Concern>) {
    let here = dirs.data.join(PROJECTS_DIR).join(project.id.file_name());
    let here = read_capped(&here).ok().flatten();
    if here.is_some() && mode == ImportMode::Merge {
        return; // the one here stays
    }
    let here = here.and_then(|text| Some(parse::<ProjectParts>(&text, &PROJECT_SCHEMA).ok()?.0));
    let known = here.as_ref().map(sessions).unwrap_or_default();
    for session in sessions(project) {
        let is_known = known.iter().any(|known| known.command == session.command);
        if let Some(command) = session.command.as_deref().filter(|_| !is_known) {
            let of = format!("{} / {}", project.name, session.name);
            out.push(concern(ConcernKind::StartupCommand, &of, command));
        }
    }
}

fn sessions(project: &ProjectParts) -> &[RecipeSession] {
    project.recipe.as_ref().map(|recipe| recipe.sessions.as_slice()).unwrap_or_default()
}

/// The policy as `settings.toml` names it.
fn policy(policy: Osc52Policy) -> &'static str {
    match policy {
        Osc52Policy::Deny => "deny",
        Osc52Policy::WriteOnly => "write_only",
        Osc52Policy::Ask => "ask",
        _ => "unknown", // one this version does not have cannot be loaded
    }
}

/// `words` separated by spaces, quoted where a word would read as several or as none.
fn command_line<'a>(words: impl IntoIterator<Item = &'a String>) -> String {
    let quoted = |word: &String| {
        let is_plain =
            !word.is_empty() && !word.contains(|ch: char| ch.is_whitespace() || ch == '"');
        if is_plain { word.clone() } else { format!("\"{}\"", word.replace('"', "\\\"")) }
    };
    words.into_iter().map(quoted).collect::<Vec<_>>().join(" ")
}

/// `text` on one line of at most [`MAX_SHOWN_CHARS`], with escapes for the characters that are
/// not seen or change how others are, and how many characters of it are missing.
fn one_line(text: &str) -> (String, usize) {
    let mut line = String::new();
    let mut used = 0;
    for (index, ch) in text.chars().enumerate() {
        let escaped = is_hidden(ch).then(|| ch.escape_unicode());
        let length = escaped.as_ref().map_or(1, ExactSizeIterator::len);
        if used + length > MAX_SHOWN_CHARS {
            line.push('…');
            return (line, text.chars().count() - index);
        }
        used += length;
        match escaped {
            // Writing to a `String` never fails.
            Some(escaped) => drop(write!(line, "{escaped}")),
            None => line.push(ch),
        }
    }
    (line, 0)
}

/// Controls, line breaks, and the invisible and direction-changing characters of Unicode
/// (general category Cf, the fillers, and the variation selectors).
fn is_hidden(ch: char) -> bool {
    ch.is_control()
        || matches!(ch,
            '\u{ad}' | '\u{34f}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}'
            | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}')
}

#[cfg(test)]
mod tests;
