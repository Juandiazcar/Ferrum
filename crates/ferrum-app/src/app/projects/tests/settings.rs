//! Settings changed while the app runs: in force at once, stored by the IPC thread, and read
//! again by the daemon.

use ferrum_config::{ActionName, Change, Chord, Rebind, SettingValue};
use ferrum_proto::{IMAGES_MINOR, SETTINGS_MINOR};
use ferrum_ui::edit::settings::{Act, RecipeEdit, SettingsNews, SettingsRequest};
use ferrum_ui::model::SessionState;

use super::*;
use crate::ipc::{DeskChore, SettingsAnswer};

impl Harness {
    fn settings(&mut self, request: SettingsRequest) {
        assert_eq!(self.app.dispatch(Action::Settings(request)), None);
    }

    /// Handles the answers of the chores until one matches.
    fn settled(&mut self, is_last: impl Fn(&SettingsAnswer) -> bool) {
        loop {
            if let UserEvent::Settings(answer) = self.events.recv_timeout(DEADLINE).unwrap() {
                let is_done = is_last(&answer);
                self.app.settings_answer(answer);
                if is_done {
                    return;
                }
            }
        }
    }

    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join("config").join(name)).unwrap()
    }
}

fn set(key: &str, value: SettingValue) -> SettingsRequest {
    SettingsRequest::Change(vec![Change::set(key, value)])
}

fn stored(answer: &SettingsAnswer) -> bool {
    matches!(answer, SettingsAnswer::Files(_))
}

#[test]
fn a_change_is_in_force_stored_and_told_to_the_daemon() {
    let mut h = harness(SETTINGS_MINOR);
    h.settings(set("appearance.theme", SettingValue::Text("Nord".into())));
    assert_eq!(h.app.theme.name, "Nord", "before it is on disk");
    h.settled(stored);
    assert!(h.file("settings.toml").contains("Nord"));
    assert_eq!(h.sent(), [ClientMessage::ReloadSettings]);
    h.settings(set("performance.glyph_cache_mib", SettingValue::Int(2)));
    h.settings(set("terminal.use_program_title", SettingValue::Bool(false)));
    h.settled(stored);
    h.settled(stored);
    let on_disk = ferrum_config::store::load::<Settings>(
        &h.dir.join("config").join("settings.toml"),
        &ferrum_config::SETTINGS_SCHEMA,
    );
    assert_eq!(on_disk.unwrap().value, h.app.settings, "nothing lost between two changes");
}

/// The answer to an older change does not take the newer one back, and in the end the window has
/// what the file has, also what another program wrote there.
#[test]
fn the_window_ends_with_what_the_file_holds() {
    let mut h = harness(SETTINGS_MINOR);
    let cache = |h: &Harness| h.app.settings.performance.glyph_cache_mib.get();
    h.app.reload_settings();
    h.settings(set("performance.glyph_cache_mib", SettingValue::Int(2)));
    h.settled(stored);
    assert_eq!(cache(&h), 2, "the file as it was before the change");
    h.settled(stored);
    assert_eq!(cache(&h), 2);
    let text = format!("{}\n[terminal]\nscroll_speed = 9\n", h.file("settings.toml"));
    std::fs::write(h.dir.join("config").join("settings.toml"), text).unwrap();
    h.settings(set("performance.glyph_cache_mib", SettingValue::Int(4)));
    h.settled(stored);
    assert_eq!((cache(&h), h.app.settings.terminal.scroll_speed.get()), (4, 9));
    assert!(h.app.settling.saved.is_none(), "no copy stays");
}

/// The file is the truth: what could not be stored does not stay in force.
#[test]
fn a_change_that_is_not_stored_is_taken_back() {
    let mut h = harness(SETTINGS_MINOR);
    let file = h.dir.join("config").join("settings.toml");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "schema_version = 99\n").unwrap();
    let before = h.app.settings.clone();
    h.settings(set("performance.glyph_cache_mib", SettingValue::Int(2)));
    assert_ne!(h.app.settings, before, "in force at once");
    h.settled(|answer| matches!(answer, SettingsAnswer::News(SettingsNews::NotSaved)));
    assert_eq!(h.app.settings, before);
}

/// More changes than the IPC thread takes: those left out are not in force either.
#[test]
fn a_change_that_cannot_be_queued_is_not_in_force() {
    let mut h = harness(SETTINGS_MINOR);
    let written = Arc::clone(&h.clipboard.written);
    let held = written.lock().unwrap();
    let board = ferrum_platform::clipboard::Board::Clipboard;
    let chore = DeskChore::Write { board, text: String::new() };
    assert!(h.app.ipc.desk(chore)); // the IPC thread waits in this one
    let changes = 1_000;
    for size in 1..=changes {
        h.settings(set("terminal.scrollback_lines", SettingValue::Int(1_000 + size)));
    }
    let lines = h.app.settings.terminal.scrollback_lines.get();
    assert!(i64::from(lines) < 1_000 + changes, "the last ones were left out");
    drop(held);
    while h.app.settling.pending > 0 {
        h.settled(stored);
    }
    assert_eq!(h.app.settings.terminal.scrollback_lines.get(), lines);
    assert!(h.file("settings.toml").contains(&lines.to_string()));
}

/// The daemon of the last version keeps its settings until it starts again.
#[test]
fn an_older_daemon_is_not_told() {
    let mut h = harness(IMAGES_MINOR);
    h.settings(set("terminal.copy_on_select", SettingValue::Bool(true)));
    h.settled(stored);
    assert_eq!(h.sent(), []);
}

#[test]
fn a_change_the_model_refuses_changes_nothing() {
    let mut h = harness(SETTINGS_MINOR);
    let before = h.app.settings.clone();
    h.settings(set("appearance.font_size", SettingValue::Float(-1.0)));
    assert_eq!(h.app.settings, before);
    assert!(h.app.ipc.is_desk_queue_empty());
}

#[test]
fn shortcuts_are_changed_reset_and_imported() {
    let mut h = harness(SETTINGS_MINOR);
    let action = ActionName::try_from("new_session".to_owned()).unwrap();
    let chord = Chord::parse("Ctrl+Alt+N").unwrap();
    h.settings(SettingsRequest::Rebind(vec![(action, Rebind::To(chord))]));
    assert_eq!(h.app.keybindings.bindings.len(), 1);
    let folder = h.dir.path().to_owned();
    h.settings(SettingsRequest::ExportKeys(folder.clone()));
    h.settled(|_| true);
    h.settings(SettingsRequest::ResetKeys);
    assert_eq!(h.app.keybindings, Keybindings::default());
    h.settings(SettingsRequest::ImportKeys(folder.join("keybindings.toml")));
    h.settled(stored);
    h.settled(stored);
    assert_eq!(h.app.keybindings.bindings.len(), 1);
    assert!(h.file("keybindings.toml").contains("new_session"));
}

/// A theme of the user is read by the IPC thread; the one in force stays until then.
#[test]
fn a_user_theme_is_found_and_used() {
    let mut h = harness(SETTINGS_MINOR);
    let mut mine = ferrum_ui::builtin_theme("Dracula").unwrap();
    mine.meta.name = "Mine".into();
    let dir = h.dir.join("config").join("themes");
    ferrum_config::add_user_theme(&dir, mine, &[]).unwrap();
    h.settings(set("appearance.theme", SettingValue::Text("Mine".into())));
    assert_eq!(h.app.theme.name, ferrum_config::DEFAULT_THEME);
    h.settled(|answer| matches!(answer, SettingsAnswer::Theme(_)));
    assert_eq!(h.app.theme.name, "Mine");
    let settings = h.app.settings.clone();
    let found = crate::app::startup::theme_of(&settings, &dir).unwrap();
    assert_eq!(found.meta.name, "Mine", "at the next start too");
    std::fs::remove_dir_all(&dir).unwrap();
    let found = crate::app::startup::theme_of(&settings, &dir).unwrap();
    assert_eq!(found.meta.name, ferrum_config::DEFAULT_THEME);
}

/// `docs/10` §4: a report the user pastes anywhere names no directory, project or host.
#[test]
fn the_diagnostics_hold_no_names_or_paths() {
    let mut h = harness(SETTINGS_MINOR);
    h.daemon(&[project(1, "secret-project"), session(3, 1)]);
    h.settings(SettingsRequest::Open(Act::CopyDiagnostics));
    h.settings(SettingsRequest::Change(Vec::new()));
    h.settled(stored); // the chores before it ran
    let written = h.clipboard.written.lock().unwrap().clone();
    let [(_, text)] = written.as_slice() else { panic!("one copy: {written:?}") };
    assert!(text.contains("Sessions: 1") && text.contains("Daemon protocol: 1.7"), "{text}");
    assert!(!text.contains("secret-project") && !text.contains("/w"), "{text}");
}

/// Each path field opens the dialog for what it takes.
#[test]
fn the_picker_shows_the_files_of_its_field() {
    use crate::pick::Task;
    let input = ferrum_ui::InputId::default();
    for (purpose, task) in [
        (PickPurpose::ThemeFile(input), Task::Theme),
        (PickPurpose::KeysFile(input), Task::Keys),
        (PickPurpose::KeysFolder(input), Task::Folders),
    ] {
        let mut h = harness(SETTINGS_MINOR);
        h.act(Action::PickFolders(purpose));
        h.app.ipc.inspect(vec!["relative".into()]); // served after the helpers started
        while !matches!(h.events.recv_timeout(DEADLINE).unwrap(), UserEvent::Inspected(_)) {}
        assert_eq!(*h.started.lock().unwrap(), [(1, task)]);
    }
}

/// `terminal.bell`: a bell leaves its mark until somebody types in the session, `off` leaves none.
#[test]
fn a_bell_marks_its_session_until_the_next_input_unless_it_is_off() {
    let bell = DaemonMessage::SessionEvent { session_id: SessionId(1), event: SessionEvent::Bell };
    for (setting, mark) in [
        (ferrum_config::Bell::Visual, SessionState::Bell),
        (ferrum_config::Bell::Off, SessionState::Running),
    ] {
        let mut settings = Settings::default();
        settings.terminal.bell = setting;
        let mut h = harness_with(SETTINGS_MINOR, settings);
        h.daemon(&[project(1, "api"), session(1, 1)]);
        let state = |h: &Harness| {
            h.app.state.model((h.app.shown, None), crate::state::Extras::default()).projects[0]
                .sessions[0]
                .state
        };
        h.daemon(std::slice::from_ref(&bell));
        assert_eq!(state(&h), mark, "{setting:?}");
        let typed = Action::Input { session: SessionId(1), bytes: vec![b'a'] };
        assert_eq!(h.app.dispatch(typed), None);
        assert_eq!(state(&h), SessionState::Running);
    }
}

/// A daemon before protocol 1.9 is given a moment in which another session may start.
fn quiet(h: &mut Harness) {
    assert!(!h.app.has_left(), "one may still start");
    let at = h.app.ending.again_at.unwrap();
    h.app.end_the_rest(at);
}

/// `window.keep_sessions_on_close = "never"`: the window goes once the daemon closed them, or
/// at a second request.
#[test]
fn sessions_that_shall_not_be_kept_end_before_the_window_goes() {
    let mut settings = Settings::default();
    settings.window.keep_sessions_on_close = ferrum_config::KeepSessions::Never;
    let mut h = harness_with(SETTINGS_MINOR, settings);
    h.daemon(&[project(1, "api"), session(1, 1), session(2, 1), DaemonMessage::Synced]);
    let _attached = h.sent();
    assert_eq!(h.app.dispatch(Action::CloseWindow), None, "it waits");
    let mut ended = h.sent();
    ended.sort_by_key(|message| format!("{message:?}"));
    let end = |id| ClientMessage::CloseSession { session_id: SessionId(id) };
    assert_eq!(ended, [end(1), end(2)]);
    h.daemon(&[closed(1)]);
    assert!(!h.app.has_left());
    assert_eq!(h.app.dispatch(Action::CloseWindow), Some(Action::CloseWindow), "asked again");
    h.app.ending.again_at = None;
    h.daemon(&[closed(2)]); // the moment counts from here
    quiet(&mut h);
    assert!(h.app.has_left());
}

#[test]
fn kept_sessions_are_left_alone() {
    use ferrum_ui::Leaving;
    let mut settings = Settings::default();
    settings.window.keep_sessions_on_close = ferrum_config::KeepSessions::Always;
    let mut h = harness_with(SETTINGS_MINOR, settings);
    h.daemon(&[project(1, "api"), session(1, 1)]);
    assert_eq!(h.app.state.running_count(), 1);
    for action in [Action::CloseWindow, Action::Leave(Leaving::KeepSessions)] {
        assert_eq!(h.app.dispatch(action), Some(Action::CloseWindow));
    }
    assert_eq!(h.sent(), []);
}
/// *Never* while the window reconnects: the daemon still has the sessions, so the window waits
/// for it and ends them then; a second request leaves.
#[test]
fn a_choice_made_without_a_connection_is_kept() {
    let mut settings = Settings::default();
    settings.window.keep_sessions_on_close = ferrum_config::KeepSessions::Never;
    let mut h = harness_with(SETTINGS_MINOR, settings);
    let listed = [project(1, "api"), session(1, 1), DaemonMessage::Synced];
    h.daemon(&listed);
    let _attached = h.sent();
    let link = h.app.link;
    h.app.disconnected();
    assert_eq!(h.app.dispatch(Action::CloseWindow), None);
    assert!(!h.app.has_left(), "no session is listed, but they run");
    h.app.link = link;
    h.daemon(&listed);
    assert_eq!(h.sent(), [ClientMessage::CloseSession { session_id: SessionId(1) }]);
    h.daemon(&[closed(1)]);
    quiet(&mut h);
    assert!(h.app.has_left());
    assert_eq!(h.sent(), [], "no session is started for a window that goes");
    h.app.disconnected();
    assert_eq!(h.app.dispatch(Action::CloseWindow), Some(Action::CloseWindow), "asked again");
}

/// *Ask*: only when sessions run, or may: without a connection the window knows of none, and says
/// no number.
#[test]
fn the_window_asks_when_sessions_run_or_may() {
    use crate::app::closing::Closing;
    use ferrum_ui::Leaving;
    let mut settings = Settings::default();
    settings.window.keep_sessions_on_close = ferrum_config::KeepSessions::Ask;
    let mut h = harness_with(SETTINGS_MINOR, settings);
    assert_eq!(h.app.closing(), Closing::Ask(None), "the daemon did not list them yet");
    h.daemon(&[project(1, "api"), DaemonMessage::Synced]);
    assert_eq!(h.app.closing(), Closing::Leave(Leaving::KeepSessions), "none runs");
    h.daemon(&[session(1, 1), session(2, 1)]);
    assert_eq!(h.app.closing(), Closing::Ask(Some(2)));
    h.app.disconnected();
    assert_eq!(h.app.closing(), Closing::Ask(None), "they run all the same");
}

/// A theme of the user that brings a font: the fonts of the system are looked for.
#[test]
fn a_theme_with_a_font_of_its_own_has_it_looked_for() {
    let mut h = harness(SETTINGS_MINOR);
    let themes = h.dir.join("config").join("themes");
    std::fs::create_dir_all(&themes).unwrap();
    let nord = include_str!("../../../../../../assets/themes/nord.toml");
    let own = format!("{}\n[fonts]\nfamily = \"Other Mono\"\n", nord.replace("Nord", "Mine"));
    std::fs::write(themes.join("mine.toml"), own).unwrap();
    h.settings(set("appearance.theme", SettingValue::Text("Mine".into())));
    h.settled(|answer| matches!(answer, SettingsAnswer::Theme(_)));
    assert_eq!(h.app.theme.fonts.family(&h.app.settings.appearance), "Other Mono");
    while !matches!(h.events.recv_timeout(DEADLINE).unwrap(), UserEvent::Fonts(_)) {}
}

#[test]
fn a_recipe_is_asked_of_a_daemon_that_knows_them() {
    let project = ProjectId(Uuid::from_u128(1));
    let edit = RecipeEdit { project, was: None, recipe: None };
    for (minor, asked) in [(SETTINGS_MINOR, 2), (IMAGES_MINOR, 0)] {
        let mut h = harness(minor);
        h.settings(SettingsRequest::ReadRecipe(project));
        h.settings(SettingsRequest::SetRecipe(Box::new(edit.clone())));
        assert_eq!(h.sent().len(), asked, "1.{minor}");
    }
}

/// `docs/09` §8: the setting bounds the list, and the next launch has it.
#[test]
fn the_projects_shown_last_are_kept_for_the_next_launch() {
    let mut h = harness(SETTINGS_MINOR);
    for id in 1..=4 {
        h.app.daemon_message(&project(id, "p"));
    }
    h.app.daemon_message(&DaemonMessage::Synced);
    let id = |id| Uuid::from_u128(id).to_string();
    let kept = |h: &Harness| h.app.state_to_keep().recent_projects;
    assert_eq!(kept(&h), [id(1)], "the one shown at startup");
    for next in [2, 3, 2, 4] {
        h.app.show_project(ProjectId(Uuid::from_u128(next)));
        h.app.refresh_model();
    }
    assert_eq!(kept(&h), [id(4), id(2), id(3), id(1)], "the newest first, each once");
    h.settings(set("projects.recent_projects", SettingValue::Int(2)));
    assert_eq!(kept(&h), [id(4), id(2)]);
    h.app.show_project(ProjectId(Uuid::from_u128(1)));
    h.app.refresh_model();
    h.settings(set("projects.recent_projects", SettingValue::Int(50)));
    assert_eq!(kept(&h), [id(1), id(4)], "no more are kept than the setting says");
    let state = h.app.state_to_keep().with_recent_projects(vec!["?".into(), id(3)]);
    h.app.recent = super::super::super::recent::Recent::of(&state);
    assert_eq!(kept(&h), [id(3)], "what is no id is left out");
    h.app.show_project(ProjectId(Uuid::from_u128(1)));
    let removed = ProjectEvent::Removed { project_id: ProjectId(Uuid::from_u128(3)) };
    h.app.daemon_message(&DaemonMessage::ProjectEvent(removed));
    assert_eq!(kept(&h), [id(1)], "a removed project gives its place up");
    h.settings(set("projects.recent_projects", SettingValue::Int(0)));
    assert_eq!(kept(&h), Vec::<String>::new());
}

/// `FR-TERM-019`: off until the user turns them on for the font in use, then at once.
#[test]
fn ligatures_are_drawn_once_they_are_on_for_the_font() {
    let mut h = harness(SETTINGS_MINOR);
    let before = h.app.glyphs.generation();
    let fonts = |name: &str| SettingValue::List(vec![name.to_owned()]);
    h.settings(set("appearance.ligature_fonts", fonts("Fira Code")));
    assert_eq!(h.app.glyphs.generation(), before, "another font");
    h.settings(set("appearance.ligature_fonts", fonts(ferrum_config::DEFAULT_FONT_FAMILY)));
    assert_ne!(h.app.glyphs.generation(), before);
}
