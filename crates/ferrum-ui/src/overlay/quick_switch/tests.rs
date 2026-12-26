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
    assert_eq!(
        hits.first().map(|h| h.target),
        Some(Target::Place(SwitchTarget::Session(SessionId(2))))
    );
    let hits = search(&model, "nok");
    assert_eq!(
        hits.first().map(|h| h.target),
        Some(Target::Place(SwitchTarget::Project(ProjectId(Uuid::from_u128(2)))))
    );
    assert_eq!(search(&model, "").len(), 5, "an empty query lists everything");
    assert_eq!(search(&model, "zzz"), []);
}

#[test]
fn better_matches_go_first_and_equal_ones_keep_the_sidebar_order() {
    let all: Vec<_> = search(&model(), "").into_iter().map(|hit| hit.label).collect();
    let session = |project: &str, name: &str| {
        strings::SWITCH_SESSION.replace(strings::NAME, name).replace(strings::PROJECT, project)
    };
    let (back, front) = (session("Helpdesk", "backend"), session("Helpdesk", "frontend"));
    assert_eq!(all, ["Helpdesk", &back, &front, "Nokai", &session("Nokai", "server")]);
    let scores: Vec<_> = search(&model(), "e").iter().map(|hit| hit.score).collect();
    assert!(scores.len() > 2 && scores.is_sorted_by(|a, b| a >= b), "{scores:?}");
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

/// The palette with the default shortcuts, laid out after each key as the window does.
fn palette(keys: &str) -> (QuickSwitch, super::super::Reply, Vec<Action>) {
    let keymap = Keymap::new(Platform::Other, &ferrum_config::Keybindings::default());
    let mut palette = QuickSwitch::palette(Platform::Other, &keymap, Some((SessionId(3), 64)));
    let (mut out, mut reply) = (Vec::new(), super::super::Reply::Keep);
    palette.layout(&crate::overlay::tests::frame(900), &model());
    for ch in keys.chars() {
        let text = ch.to_string();
        let event = match ch {
            '\n' => KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE),
            _ => KeyEvent::typed(&text, Modifiers::NONE),
        };
        let mut ctx = super::super::Ctx { platform: Platform::Other, out: &mut out };
        reply = palette.key(&event, &mut ctx);
        palette.layout(&crate::overlay::tests::frame(900), &model());
    }
    (palette, reply, out)
}

/// `FR-UI-006`: every action of the table, with its shortcut.
#[test]
fn the_palette_lists_every_command_and_runs_one() {
    let (all, _, _) = palette("");
    assert_eq!(all.hits.len(), COMMANDS.len() - 1, "all but the palette itself");
    let (found, reply, _) = palette("zoom pane\n");
    assert_eq!(found.hits.first().map(|hit| hit.label.as_str()), Some(strings::ZOOM_PANE));
    assert!(found.hits.first().is_some_and(|hit| hit.keys.starts_with("Ctrl+Shift+")));
    assert!(matches!(reply, super::super::Reply::Run(Command::ZoomPane)));
}

/// The window menu is that of Windows and Linux: macOS has none to open.
#[test]
fn a_command_that_does_nothing_on_the_platform_is_not_offered() {
    let offers = |platform| {
        let keymap = Keymap::new(platform, &ferrum_config::Keybindings::default());
        let mut palette = QuickSwitch::palette(platform, &keymap, None);
        palette.layout(&crate::overlay::tests::frame(900), &model());
        palette.hits.iter().any(|hit| hit.label == strings::WINDOW_MENU)
    };
    assert!(offers(Platform::Other) && !offers(Platform::Mac));
}

/// `docs/09` §6: "supports arguments via a second step (e.g., *Rename session* → text input)".
#[test]
fn rename_session_asks_for_the_name() {
    let (_, reply, out) = palette("rename session\n");
    assert!(matches!(reply, super::super::Reply::Keep) && out.is_empty());
    let (_, reply, out) = palette("rename session\nbuild\n");
    assert!(matches!(reply, super::super::Reply::Close));
    let session = SessionId(3);
    assert_eq!(out, [Action::RenameSession { session, name: "build".to_owned() }]);
}
