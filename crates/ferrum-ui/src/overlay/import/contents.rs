//! What the import dialog says of an archive: what it holds, what of it can run something or
//! loosen a protection (`docs/10` §1, §3), and what a finished import did.

use std::path::PathBuf;

use ferrum_project::transfer::{Concern, ConcernKind, Concerns, Part, Preview};

use crate::strings::{self, transfer as text};

/// What the archive holds, a line each.
pub(super) fn contents(preview: &Preview) -> Vec<String> {
    let has = |part| preview.parts.contains(&part);
    let mut lines = vec![text::ARCHIVE_HOLDS.to_owned()];
    if has(Part::Settings) {
        lines.push(text::SETTINGS_AND_KEYS.to_owned());
    }
    if has(Part::Themes) {
        lines.push(count(text::THEME_COUNT, preview.themes));
    }
    if has(Part::Projects) {
        let projects = &preview.projects;
        let names: Vec<&str> = projects.iter().map(|project| project.name.as_str()).collect();
        lines.push(text::PROJECT_NAMES.replace(strings::NAME, &names.join(", ")));
        let sessions = projects.iter().fold(0, |sum: u32, p| sum.saturating_add(p.sessions));
        lines.push(count(text::SESSIONS_START, sessions));
    }
    if has(Part::Scrollback) {
        lines.push(text::TERMINAL_HISTORY.to_owned());
    }
    lines
}

/// The concerns, a line each below how many there are; none when there is none.
pub(super) fn concerns(concerns: &Concerns) -> Vec<String> {
    let listed = u32::try_from(concerns.listed.len()).unwrap_or(u32::MAX);
    if listed == 0 {
        return Vec::new();
    }
    let mut lines = vec![count(text::CONCERNS, listed.saturating_add(concerns.more))];
    lines.extend(concerns.listed.iter().map(concern));
    if concerns.more > 0 {
        lines.push(count(text::MORE_CONCERNS, concerns.more));
    }
    lines
}

fn concern(concern: &Concern) -> String {
    let what = match concern.kind {
        ConcernKind::Profile => text::PROFILE_RUNS,
        ConcernKind::ProfileEnv => text::PROFILE_SETS,
        ConcernKind::ProfileDir => text::PROFILE_STARTS,
        ConcernKind::DefaultProfile => text::DEFAULT_PROFILE,
        ConcernKind::EditorCommand => text::FILES_OPEN_WITH,
        ConcernKind::PasteConfirmation => text::PASTE_ASKS,
        ConcernKind::BracketedPaste => text::PASTE_MARKED,
        ConcernKind::Osc52 => text::CLIPBOARD_POLICY,
        ConcernKind::UrlSchemes => text::LINKS_THAT_OPEN,
        ConcernKind::ClipsDir => text::IMAGES_SAVED_IN,
        ConcernKind::UpdateCheck => text::UPDATES_CHECKED,
        ConcernKind::UpdateChannel => text::UPDATES_FROM,
        ConcernKind::StartupCommand => text::RECIPE_TYPES,
    };
    // The value is added last and never looked at for placeholders: it is the archive's.
    let line = format!("{}: {}", what.replace(strings::NAME, &concern.of), concern.value);
    if concern.cut == 0 { line } else { format!("{line} {}", count(text::CUT, concern.cut)) }
}

/// The result, the shortcuts left out, and the directories that keep what was replaced.
pub(super) fn done(parts: &[Part], skipped_shortcuts: u32, backups: &[PathBuf]) -> Vec<String> {
    let mut lines = vec![text::imported(parts)];
    if skipped_shortcuts > 0 {
        lines.push(count(text::SHORTCUTS_SKIPPED, skipped_shortcuts));
    }
    if !backups.is_empty() {
        lines.push(text::BACKUPS.to_owned());
    }
    lines.extend(backups.iter().map(|dir| dir.to_string_lossy().into_owned()));
    lines
}

pub(super) fn count(template: &str, count: impl std::fmt::Display) -> String {
    let mut line = String::new();
    strings::fill(template, count, &mut line);
    line
}
