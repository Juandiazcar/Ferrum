//! Settings → Performance & memory.

use super::Kind::{Button, Choice, Toggle};
use super::{Group, Kind, Section, Setting, act, set, whole};
use crate::edit::settings::Act;

pub(super) const DRAWING: Group = Group {
    section: Section::Performance,
    title: "Drawing",
    settings: &[
        set(
            "performance.max_fps",
            "Max FPS",
            "Most frames per second a session sends.",
            Choice(&[("30", "30"), ("60", "60"), ("120", "120"), ("auto", "Auto")]),
        ),
        set(
            "performance.sync_hold_ms",
            "Synchronized output",
            "Longest time in milliseconds a program may hold back its drawing.",
            whole!(SyncHoldMs, 10),
        ),
    ],
};

/// `docs/09` §8 lists it here and in *Terminal*: one setting in two places.
pub(super) const IMAGE_CACHE: Setting = set(
    "performance.image_cache_mib",
    "Image cache",
    "MB of images kept.",
    whole!(ImageCacheMib, 1),
);

pub(super) const MEMORY: Group = Group {
    section: Section::Performance,
    title: "Memory",
    settings: &[
        set(
            "window.status_bar.memory",
            "Show live memory in status bar",
            "Memory of the window and the sessions together.",
            Toggle,
        ),
        set(
            "performance.spill_threshold_lines",
            "Lines in memory",
            "Older lines of a new session go to a private file on disk.",
            whole!(SpillThresholdLines, 1_000),
        ),
        set(
            "performance.spill_disk_cap_mib",
            "Disk per session",
            "Most MB of lines one new session keeps on disk.",
            whole!(SpillDiskCapMib, 16),
        ),
        set(
            "performance.glyph_cache_mib",
            "Glyph cache",
            "MB of drawn characters kept.",
            whole!(GlyphCacheMib, 1),
        ),
        IMAGE_CACHE,
        set(
            "performance.daemon_exit_grace_secs",
            "Background process",
            "Seconds it waits with no session and no window before it ends.",
            whole!(DaemonExitGraceSecs, 5),
        ),
    ],
};

pub(super) const DIAGNOSTICS: Group = Group {
    section: Section::Performance,
    title: "Diagnostics",
    settings: &[
        act(
            "Log",
            "Problems Ferrum noted. It never holds terminal text or paths.",
            Button(Act::OpenLog),
        ),
        act(
            "Diagnostics",
            "Version, system and sizes, to paste into a bug report.",
            Button(Act::CopyDiagnostics),
        ),
    ],
};
