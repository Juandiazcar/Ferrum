//! Settings → Shells & profiles.

use super::Kind::{DefaultProfile, OptionalText, Pairs, Profiles, Text, Toggle, Words};
use super::{Group, Section, Setting, set};

pub(super) const DEFAULT: Group = Group {
    section: Section::Shells,
    title: "New sessions",
    settings: &[set(
        "shells.default_profile",
        "Default profile",
        "What a new session runs.",
        DefaultProfile,
    )],
};

pub(super) const PROFILES: Group = Group {
    section: Section::Shells,
    title: "Profiles",
    settings: &[set(
        "shells.profiles",
        "Your profiles",
        "Programs you can start in a session. Changes apply to new sessions.",
        Profiles,
    )],
};

pub(super) const PROFILE_SETTINGS: &[Setting] = &[
    set("name", "Name", "Shown in lists; sessions refer to the profile by it.", Text),
    set("command", "Command", "The program, by name or full path.", Text),
    set("args", "Arguments", "Separated by spaces; put quotes around one that has spaces.", Words),
    set(
        "env",
        "Environment",
        "NAME=value, separated by spaces; put quotes around a value that has spaces.",
        Pairs,
    ),
    set(
        "cwd",
        "Start folder",
        "A full path, used when the project's folder does not exist.",
        OptionalText,
    ),
    set("icon", "Icon", "A character shown next to the name.", OptionalText),
    set(
        "shell_integration",
        "Shell integration",
        "Lets bash, zsh, fish and PowerShell tell Ferrum the current folder and where prompts are.",
        Toggle,
    ),
];
