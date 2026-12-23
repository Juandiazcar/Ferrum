//! A daemon of protocol 1.2: what it cannot do is disabled and never sent.

use super::*;

/// The menu of a 1.2 daemon's project, chosen item by item from the keyboard: the actions it
/// produces, none of them one a 1.2 daemon cannot take.
fn older_menu_actions(project: &ProjectEntry) -> Vec<Action> {
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let mut actions = Vec::new();
    for downs in 0..8 {
        let mut view = WindowView::new(
            style,
            &Settings::default(),
            Theme::ferrum_dark().unwrap(),
            keymap.clone(),
        );
        view.set_protocol_minor(PROJECTS_MINOR - 1);
        let mut out = Vec::new();
        view.handle(&UiEvent::Resized { size: (1440, 900), scale_factor: 1.0 }, &mut out);
        let model = Model {
            projects: vec![project.clone()],
            shown: Some(project.id),
            is_connected: true,
            ..Model::default()
        };
        let _changed = view.set_model(model);
        let keys = [Key::Named(NamedKey::F(10))]
            .into_iter()
            .chain((0..downs).map(|_| Key::Named(NamedKey::Down)));
        for key in keys.chain([
            Key::Named(NamedKey::Enter),
            Key::Named(NamedKey::Down),
            Key::Named(NamedKey::Enter),
        ]) {
            let modifiers =
                if key == Key::Named(NamedKey::F(10)) { Modifiers::SHIFT } else { Modifiers::NONE };
            view.handle(&UiEvent::Key(KeyEvent::press(key, modifiers)), &mut out);
        }
        actions.extend(out.into_iter().filter(|a| !matches!(a, Action::Redraw)));
    }
    actions
}

#[test]
fn a_1_2_daemon_gets_only_what_it_can_do() {
    let mut h = harness(PROJECTS_MINOR - 1);
    h.daemon(&[project(1, "work"), session(1, 1), DaemonMessage::Synced]);
    let _earlier = h.sent();
    let entry = h
        .app
        .state
        .model((h.app.shown, h.app.focused), crate::state::Extras::default())
        .projects
        .remove(0);
    let actions = older_menu_actions(&entry);
    assert!(
        actions.iter().any(|a| matches!(a, Action::EditProject(_, ProjectEdit::CloseAllSessions))),
        "{actions:?}"
    );
    for action in &actions {
        assert!(
            !matches!(
                action,
                Action::EditProject(
                    _,
                    ProjectEdit::Remove
                        | ProjectEdit::DuplicateLayout(_)
                        | ProjectEdit::AddRoots(_)
                )
            ),
            "disabled: {action:?}"
        );
    }
    let id = entry.id;
    for edit in [
        ProjectEdit::Remove,
        ProjectEdit::DuplicateLayout("c".into()),
        ProjectEdit::AddRoots(vec!["/x".into()]),
    ] {
        h.act(Action::EditProject(id, edit));
    }
    assert!(h.sent().is_empty(), "nothing a 1.2 daemon cannot read is sent");
}

#[test]
fn a_1_2_daemons_quick_terminals_share_one_scratch_project() {
    let mut h = harness(PROJECTS_MINOR - 1);
    h.daemon(&[project(1, "work"), session(1, 1), DaemonMessage::Synced]);
    let _earlier = h.sent();
    h.act(Action::QuickTerminal);
    assert!(
        matches!(&h.sent()[..], [ClientMessage::CreateProject { name, .. }] if name.as_str() == strings::SCRATCH)
    );
    h.daemon(&[project(2, strings::SCRATCH)]);
    let scratch = ProjectId(Uuid::from_u128(2));
    assert_eq!(
        h.sent(),
        [ClientMessage::CreateSession {
            project_id: scratch,
            kind: SessionKind::Terminal,
            root: 0
        }],
        "opened"
    );
    h.daemon(&[session(2, 2)]);
    assert_eq!(h.app.focused, Some(SessionId(2)));
    h.act(Action::QuickTerminal);
    assert_eq!(
        h.sent(),
        [ClientMessage::CreateSession {
            project_id: scratch,
            kind: SessionKind::Terminal,
            root: 0
        }],
        "the Scratch project is reused, never duplicated"
    );
}
