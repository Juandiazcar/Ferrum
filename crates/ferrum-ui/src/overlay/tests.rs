//! What the tests of the overlays lay out: a frame and a project.

use std::sync::LazyLock;

use super::*;

/// The text of every [`frame`]: a static, because Miri reports a leaked box.
static TEXT: LazyLock<UiText> = LazyLock::new(UiText::default);

/// Text as wide as it is in the app.
pub(crate) fn text() -> UiText {
    let fonts = ferrum_render::font::Fonts::new(ferrum_render::font::Family::Embedded, None);
    let mut text = UiText::default();
    text.update(&ferrum_render::Glyphs::new(fonts.unwrap(), 1 << 20), frame(0).scale).unwrap();
    text
}

/// A project named `name` with `sessions` sessions.
pub(crate) fn project(name: &str, sessions: u64) -> crate::model::ProjectEntry {
    let session = |id| crate::model::SessionEntry {
        id: ferrum_proto::SessionId(id),
        name: format!("s{id}"),
        state: crate::model::SessionState::Running,
        details: crate::model::SessionDetails::default(),
        chips: crate::model::SessionChips::default(),
    };
    crate::model::ProjectEntry {
        id: ferrum_proto::ProjectId(ferrum_proto::Uuid::from_u128(1)),
        name: name.to_owned(),
        color: Rgb::BLACK,
        icon: None,
        roots: Vec::new(),
        sessions: (1..=sessions).map(session).collect(),
    }
}

/// A frame for a window `height` px tall (1440 wide), at scale 1 with the default chrome.
pub(crate) fn frame(height: u32) -> Frame<'static> {
    Frame {
        area: Rect::new(0, 0, 1440, height),
        scale: Scale::new(1.0).unwrap(),
        row: 36,
        text: &TEXT,
        metrics: Chrome::default(),
        swatches: [Rgb::BLACK; SWATCHES],
    }
}
