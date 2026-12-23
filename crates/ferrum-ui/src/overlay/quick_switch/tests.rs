//! The quick switcher, the palette and the new name of a session.

use super::*;
use crate::model::{ProjectEntry, SessionChips, SessionDetails, SessionEntry, SessionState};
use ferrum_proto::{ProjectId, SessionId, Uuid};

fn model() -> Model {
    let session = |id, name: &str| SessionEntry {
        id: SessionId(id),
        name: name.into(),
        state: SessionState::Running,
        details: SessionDetails::default(),
        chips: SessionChips::default(),
    };
    let project = |id, name: &str, sessions| ProjectEntry {
        id: ProjectId(Uuid::from_u128(id)),
        name: name.into(),
        color: ferrum_render::Rgb::BLACK,
        icon: None,
        roots: Vec::new(),
        sessions,
    };
    Model {
        projects: vec![
            project(1, "Helpdesk", vec![session(1, "backend"), session(2, "frontend")]),
            project(2, "Nokai", vec![session(3, "server")]),
        ],
        ..Model::default()
    }
}

#[test]
fn the_best_match_comes_first_and_both_kinds_are_searched() {
    let model = model();
    let hits = search(&model, "front");
    assert_eq!(hits.first().map(|h| h.target), Some(SwitchTarget::Session(SessionId(2))));
    let hits = search(&model, "nok");
    assert_eq!(
        hits.first().map(|h| h.target),
        Some(SwitchTarget::Project(ProjectId(Uuid::from_u128(2))))
    );
    assert_eq!(search(&model, "").len(), 5, "an empty query lists everything");
    assert_eq!(search(&model, "zzz"), []);
}

#[test]
fn enter_shows_and_the_command_enter_splits() {
    let model = model();
    let mut switch = QuickSwitch { hits: search(&model, "server"), ..QuickSwitch::default() };
    let mut out = Vec::new();
    let mut ctx = super::super::Ctx { platform: Platform::Other, out: &mut out };
    let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::CTRL);
    assert!(matches!(switch.key(&enter, &mut ctx), super::super::Reply::Close));
    assert_eq!(out, [Action::OpenInSplit(SessionId(3))]);
    let mut out = Vec::new();
    let mut ctx = super::super::Ctx { platform: Platform::Mac, out: &mut out };
    let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE);
    let _reply = switch.key(&enter, &mut ctx);
    assert_eq!(out, [Action::FocusSession(SessionId(3))]);
}
