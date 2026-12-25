//! Settings → Import / Export, Updates and About.

use super::Kind::{Button, Choice, File, Fixed, Toggle};
use super::{Group, Kind, Section, act, set, whole};
use crate::edit::settings::Act;

pub(super) const TRANSFER: Group = Group {
    section: Section::Transfer,
    title: "Your data",
    settings: &[
        act(
            "Export",
            "Writes settings, themes and projects to one file. You choose what it holds.",
            Button(Act::Export),
        ),
        act(
            "Import",
            "Reads such a file. You choose between merging and replacing.",
            Button(Act::Import),
        ),
        act(
            "Import theme",
            "A theme of Alacritty, iTerm2, Windows Terminal, Kitty or base16.",
            File(Act::ImportTheme, "Import"),
        ),
    ],
};

pub(super) const ARCHIVES: Group = Group {
    section: Section::Transfer,
    title: "Archive limits",
    settings: &[
        set(
            "import_export.max_entries",
            "Files",
            "Most files in an archive.",
            whole!(ArchiveMaxEntries, 1_000),
        ),
        set(
            "import_export.max_total_mib",
            "Size",
            "Most MB an archive holds once unpacked.",
            whole!(ArchiveMaxTotalMib, 64),
        ),
    ],
};

pub(super) const ADVANCED: Group = Group {
    section: Section::Transfer,
    title: "Advanced",
    settings: &[act(
        "Config folder",
        "Where the settings, shortcuts and themes are stored as files.",
        Button(Act::OpenConfigFolder),
    )],
};

pub(super) const UPDATES: Group = Group {
    section: Section::Updates,
    title: "Updates",
    settings: &[
        set(
            "updates.check_automatically",
            "Check automatically",
            "Looks for a new version at most once a day. Kept; this version does not check yet.",
            Toggle,
        ),
        set(
            "updates.channel",
            "Channel",
            "Which versions are offered. Kept; this version does not check yet.",
            Choice(&[("stable", "Stable"), ("beta", "Beta")]),
        ),
        act(
            "Check now",
            "Opens the page with the released versions in your browser.",
            Button(Act::CheckUpdates),
        ),
    ],
};

pub(super) const ABOUT: Group = Group {
    section: Section::About,
    title: "Ferrum",
    settings: &[
        act(
            "Version",
            "A terminal that keeps your sessions running.",
            Fixed(env!("CARGO_PKG_VERSION")),
        ),
        act(
            "License",
            "Free software: you may use, study, share and change it.",
            Fixed(env!("CARGO_PKG_LICENSE")),
        ),
        act(
            "Third-party notices",
            "Software, fonts and themes by others that Ferrum includes.",
            Button(Act::OpenNotices),
        ),
    ],
};
