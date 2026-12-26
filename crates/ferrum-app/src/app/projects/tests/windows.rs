//! Several windows (`FR-UI-018`) against a fake daemon: where a project opens, that no two
//! windows show one, that each question and answer is one window's, and that closing one of them
//! ends nothing. What needs real windows is in `ferrum-daemon`'s `tests/ui_windows.rs`.

use std::sync::atomic::Ordering;

use ferrum_config::{KeepSessions, OpenProjectIn};
use ferrum_project::transfer::{ImportMode, Preview, TransferOutcome};
use ferrum_proto::{
    CLIPBOARD_MINOR, ClipboardTarget, END_SESSIONS_MINOR, SETTINGS_MINOR, SearchOptions,
    SelectAction,
};
use ferrum_ui::Command;
use ferrum_ui::edit::TransferRequest;

use super::*;
use crate::pick::{Picked, Task};

pub(super) fn id(project: u128) -> ProjectId {
    ProjectId(Uuid::from_u128(project))
}

/// An app that shows project 1 of three, each with the session of its number.
pub(super) fn three(settings: Settings) -> Harness {
    three_at(SETTINGS_MINOR, settings)
}

fn three_at(minor: u16, settings: Settings) -> Harness {
    let mut h = harness_with(minor, settings);
    h.daemon(&[project(1, "one"), project(2, "two"), project(3, "three")]);
    h.daemon(&[session(1, 1), session(2, 2), session(3, 3), DaemonMessage::Synced]);
    assert_eq!(windows(&h), [(Some(1), Some(1))]);
    let _earlier = h.sent();
    h
}

fn opening_in(place: OpenProjectIn) -> Settings {
    let mut settings = Settings::default();
    settings.window.open_project_in = place;
    settings
}

/// The project and the focused session of each window, the one in hand first.
pub(super) fn windows(h: &Harness) -> Vec<(Option<u128>, Option<u64>)> {
    let own = (h.app.shown, h.app.focused);
    let parked = h.app.others.iter().map(|other| (other.shown, other.focused));
    let numbers = |(project, session): (Option<ProjectId>, Option<SessionId>)| {
        (project.map(|p| p.0.as_u128()), session.map(|s| s.0))
    };
    std::iter::once(own).chain(parked).map(numbers).collect()
}

pub(super) fn show(h: &mut Harness, project: u128) {
    h.act(Action::EditProject(id(project), ProjectEdit::Show));
    h.app.refresh_model();
}

pub(super) fn new_window(h: &mut Harness) {
    assert_eq!(h.app.dispatch(Action::Command(Command::NewWindow)), None);
}

#[test]
fn a_project_opens_where_the_setting_says() {
    let ways: [fn(&mut Harness); 3] = [
        |h| show(h, 2),
        |h| assert_eq!(h.app.dispatch(Action::FocusSession(SessionId(2))), None),
        |h| assert_eq!(h.app.dispatch(Action::OpenInSplit(SessionId(2))), None),
    ];
    for open in ways {
        let mut h = three(opening_in(OpenProjectIn::CurrentWindow));
        open(&mut h);
        assert_eq!(windows(&h), [(Some(2), Some(2))]);
        let mut h = three(opening_in(OpenProjectIn::NewWindow));
        open(&mut h);
        assert_eq!(windows(&h), [(Some(1), Some(1)), (Some(2), Some(2))]);
        open(&mut h);
        assert_eq!(windows(&h).len(), 2, "it is shown already");
    }
}

/// What the daemon makes for a request opens there too, and only once it exists.
#[test]
fn a_new_project_opens_where_the_setting_says() {
    let mut h = three(opening_in(OpenProjectIn::NewWindow));
    h.act(Action::QuickTerminal);
    h.daemon(&[project(4, "Scratch"), session(4, 4)]);
    assert_eq!(windows(&h).len(), 1);
    h.daemon(&[DaemonMessage::Answered { request: 1, session: Some(SessionId(4)) }]);
    assert_eq!(windows(&h), [(Some(1), Some(1)), (Some(4), Some(4))]);

    let mut h = harness_with(0, opening_in(OpenProjectIn::NewWindow)); // protocol 1.0
    h.daemon(&[project(1, "one"), session(1, 1), DaemonMessage::Synced]);
    h.act(Action::QuickTerminal);
    h.daemon(&[project(2, "Scratch"), session(2, 2)]);
    assert_eq!(windows(&h), [(Some(1), Some(1)), (Some(2), Some(2))]);
}

/// Two windows never show one project, so no session has two sizes or two panes.
#[test]
fn a_project_that_is_shown_is_gone_to() {
    for place in [OpenProjectIn::CurrentWindow, OpenProjectIn::NewWindow] {
        let mut h = three(opening_in(place));
        new_window(&mut h);
        assert_eq!(windows(&h), [(Some(1), Some(1)), (Some(2), Some(2))]);
        h.daemon(&[session(5, 2)]);
        assert_eq!(h.app.dispatch(Action::FocusSession(SessionId(5))), None);
        assert_eq!(windows(&h), [(Some(1), Some(1)), (Some(2), Some(5))], "{place:?}");
        show(&mut h, 2);
        assert_eq!(windows(&h)[0], (Some(1), Some(1)), "{place:?}");
        for _ in 0..2 {
            h.app.cycle_project(Direction::Forward);
            assert_ne!(h.app.shown, Some(id(2)), "the next project skips it");
        }
    }
}

#[test]
fn a_new_window_shows_a_project_no_window_shows_and_starts_nothing() {
    let mut h = three(Settings::default());
    show(&mut h, 3);
    show(&mut h, 2);
    h.daemon(&[closed(3)]);
    let _earlier = h.sent();
    new_window(&mut h); // project 3 is the one shown last
    new_window(&mut h);
    new_window(&mut h);
    let shown = [(Some(2), Some(2)), (Some(3), None), (Some(1), Some(1)), (None, None)];
    assert_eq!(windows(&h), shown);
    let sent = h.sent();
    assert!(sent.iter().all(|m| matches!(m, ClientMessage::RefreshCwd { .. })), "{sent:?}");
    // The empty one waits for the user: a project somebody makes is not its own.
    h.daemon(&[project(4, "four"), session(4, 4)]);
    assert_eq!(windows(&h), shown);
    let numbers: Vec<u32> = h.app.others.iter().map(|other| other.number).collect();
    assert_eq!(numbers, [2, 3, 4]);
}

/// The projects of the windows are the newest ones, and no message changes their order.
#[test]
fn the_projects_of_all_windows_are_the_recent_ones() {
    let mut h = three(Settings::default());
    new_window(&mut h);
    let kept = |h: &Harness| h.app.state_to_keep().recent_projects;
    h.daemon(&[session(5, 1)]);
    let before = kept(&h);
    assert_eq!(before, [id(2).0.to_string(), id(1).0.to_string()]);
    h.app.trade(0); // whichever is in hand
    h.daemon(&[session(6, 2)]);
    assert_eq!(kept(&h), before);
}

/// The next launch finds the projects of both Ferrums that ended, and none that was removed.
#[test]
fn a_removed_project_is_not_a_recent_one_again() {
    let mut h = three(Settings::default());
    let file = h.app.places.window_state().to_owned();
    let text = |project| id(project).0.to_string();
    let store = |projects: &[u128]| {
        let ids = projects.iter().map(|project| text(*project)).collect();
        WindowState::default().with_recent_projects(ids).save(&file).unwrap();
    };
    let kept = || {
        let now = std::time::SystemTime::UNIX_EPOCH;
        WindowState::load(&file, now).unwrap().value.recent_projects
    };
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    store(&[3, 2]);
    let removed = ProjectEvent::Removed { project_id: id(2) };
    h.daemon(&[closed(2), DaemonMessage::ProjectEvent(removed)]);
    h.app.save_state();
    assert_eq!(kept(), [text(1), text(3)]);
    store(&[3, 2]);
    h.app.disconnected();
    h.app.save_state();
    assert_eq!(kept(), [text(1), text(3), text(2)], "nobody knows");
}

#[test]
fn what_a_window_loses_goes_to_no_other_ones_project() {
    let mut h = three(Settings::default());
    new_window(&mut h);
    // The session of this window moves to the project of the other one.
    h.daemon(&[session(5, 1)]);
    let moved =
        ProjectEvent::SessionMoved { session_id: SessionId(1), project_id: id(2), index: 0 };
    h.daemon(&[DaemonMessage::ProjectEvent(moved)]);
    assert_eq!(windows(&h), [(Some(1), Some(5)), (Some(2), Some(2))]);
    // The project of this one is removed: the next one that no window shows.
    let remove =
        |project| DaemonMessage::ProjectEvent(ProjectEvent::Removed { project_id: id(project) });
    h.daemon(&[closed(5), remove(1)]);
    assert_eq!(windows(&h), [(Some(3), Some(3)), (Some(2), Some(2))]);
    h.daemon(&[closed(3), remove(3)]);
    assert_eq!(windows(&h), [(None, None), (Some(2), Some(2))]);
}

/// A window that is not the last one goes without a question, and ends nothing.
#[test]
fn only_the_last_window_asks_about_the_sessions() {
    for keep in [KeepSessions::Ask, KeepSessions::Never, KeepSessions::Always] {
        let mut settings = Settings::default();
        settings.window.keep_sessions_on_close = keep;
        let mut h = three(settings);
        new_window(&mut h);
        let _earlier = h.sent();
        assert_eq!(h.app.dispatch(Action::CloseWindow), Some(Action::CloseWindow), "{keep:?}");
        assert_eq!(h.sent(), [], "{keep:?}");
        h.app.is_closed = true;
        h.app.trade(0);
        let is_gone = h.app.dispatch(Action::CloseWindow).is_some();
        // Without a real window there is nobody to ask.
        assert_eq!(is_gone, keep != KeepSessions::Never, "{keep:?}");
        assert_eq!(h.sent().len(), if keep == KeepSessions::Never { 3 } else { 0 });
        new_window(&mut h);
        assert_eq!(windows(&h).len(), if keep == KeepSessions::Never { 2 } else { 3 });
    }
}

#[test]
fn every_window_finds_its_project_again_when_the_daemon_restarts() {
    let mut h = three(Settings::default());
    new_window(&mut h);
    let link = h.app.link;
    h.app.disconnected();
    let frozen = [(Some(1), Some(1)), (Some(2), Some(2))];
    assert_eq!(windows(&h), frozen, "`docs/09` §12: sessions shown frozen");
    h.app.link = link;
    let _earlier = h.sent();
    h.daemon(&[DaemonMessage::Welcome { protocol_version: PROTOCOL_VERSION }]);
    // As many copies as may wait for the daemon: these wait for none.
    let copies = (0..crate::ipc::MAX_DESK_CHORES).map(|_| Action::CopySelection {
        session: SessionId(1),
        board: ClipboardTarget::Clipboard,
    });
    for act in acts_on(SessionId(1)).into_iter().chain(copies) {
        assert_eq!(h.app.dispatch(act), None);
    }
    assert_eq!(h.sent(), [], "session 1 may be another one now");
    h.daemon(&[project(1, "one"), project(2, "two"), session(1, 1), session(2, 2)]);
    assert_eq!(windows(&h), frozen, "not before it knows them all");
    h.daemon(&[DaemonMessage::Synced]);
    assert_eq!(windows(&h), [(Some(1), Some(1)), (Some(2), Some(2))]);
    for act in acts_on(SessionId(1)) {
        let what = format!("{act:?}");
        assert_eq!(h.app.dispatch(act), None);
        assert_eq!(h.sent().len(), 1, "it is known again: {what}");
    }
}

/// What a window asks about a session with the keyboard, the pointer and by itself.
fn acts_on(session: SessionId) -> [Action; 9] {
    let query = "x".to_owned();
    [
        Action::Input { session, bytes: b"rm".to_vec() },
        Action::Scroll { session, offset: 3 },
        Action::DetachSession(session),
        Action::Find { session, request: 1, query, options: SearchOptions::default() },
        Action::CopySelection { session, board: ClipboardTarget::Clipboard },
        Action::ListPrompts { session, request: 1, line: 0 },
        Action::Images(ClientMessage::GetImage { session_id: session, image: 1, offset: 0 }),
        Action::Select { session, action: SelectAction::Clear },
        Action::RestartSession(session),
    ]
}

/// `docs/09` §12: what is asked for while the daemon is away is not done, and the sessions that
/// come back are not taken for it.
#[test]
fn what_was_asked_while_away_moves_no_focus_after_the_recovery() {
    let asks: [fn(&mut Harness); 3] = [
        |h| h.act(Action::EditProject(id(1), ProjectEdit::NewSessionIn(0))),
        |h| {
            let axis = ferrum_project::Axis::Horizontal;
            assert_eq!(h.app.dispatch(Action::SplitPane { session: SessionId(3), axis }), None);
        },
        |h| h.act(Action::QuickTerminal),
    ];
    for (at, ask) in asks.into_iter().enumerate() {
        let mut h = harness(PROTOCOL_VERSION.minor);
        let told = [project(1, "one"), project(2, "Scratch"), session(1, 1), session(3, 1)];
        h.daemon(&told);
        h.daemon(&[DaemonMessage::Synced]);
        h.app.focus(SessionId(3));
        let before = windows(&h);
        let link = h.app.link;
        h.app.disconnected();
        ask(&mut h);
        h.app.link = link;
        h.daemon(&[DaemonMessage::Welcome { protocol_version: PROTOCOL_VERSION }]);
        h.daemon(&told);
        h.daemon(&[DaemonMessage::Synced]);
        assert_eq!(windows(&h), before, "ask {at}");
    }
}

/// Each answer goes to the window that asked, whichever is in hand when it comes.
#[test]
fn an_answer_goes_to_the_window_that_asked() {
    let mut h = three(Settings::default());
    new_window(&mut h);
    h.act(Action::QuickTerminal);
    h.app.trade(0); // the other window has the keyboard now
    h.act(Action::QuickTerminal);
    h.daemon(&[project(4, "Scratch"), session(4, 4), session(5, 4)]);
    h.daemon(&[DaemonMessage::Answered { request: 1, session: Some(SessionId(4)) }]);
    assert_eq!(windows(&h), [(Some(2), Some(2)), (Some(4), Some(4))]);
    // The second one asked for the same project: it is shown where it is.
    h.daemon(&[DaemonMessage::Answered { request: 2, session: Some(SessionId(5)) }]);
    assert_eq!(windows(&h), [(Some(2), Some(2)), (Some(4), Some(5))]);

    h.act(Action::PickFolders(PickPurpose::Folders(ferrum_ui::InputId::default())));
    let (token, _) = h.app.pending.pick.unwrap();
    h.app.trade(0);
    assert_eq!(h.app.pending.pick, None);
    h.app.picked(token, Picked::Paths(Vec::new()));
    assert_eq!(h.app.others[0].pending.pick, None);
}

#[test]
fn a_copy_of_a_parked_window_reaches_the_clipboard_once() {
    let mut h = three(Settings::default());
    assert!(h.app.protocol_minor >= Some(CLIPBOARD_MINOR));
    new_window(&mut h);
    let copy = Action::CopySelection { session: SessionId(1), board: ClipboardTarget::Clipboard };
    assert_eq!(h.app.dispatch(copy), None);
    h.app.trade(0);
    let text = Text::new("copied");
    h.daemon(&[DaemonMessage::SelectionText { request: 1, text, is_truncated: false }]);
    while !h.app.ipc.is_desk_queue_empty() {
        std::thread::yield_now();
    }
    let _done = h.sent();
    h.app.settings_request(ferrum_ui::edit::settings::SettingsRequest::Change(Vec::new()));
    while !matches!(h.events.recv_timeout(DEADLINE).unwrap(), UserEvent::Settings(_)) {}
    assert_eq!(h.clipboard.written.lock().unwrap().len(), 1);
}

/// `FR-TERM-018`: the window of the project rings; for a project no window shows, one does.
#[test]
fn a_bell_rings_in_one_window() {
    let mut h = three(Settings::default());
    new_window(&mut h);
    let bell = |session| DaemonMessage::SessionEvent {
        session_id: SessionId(session),
        event: SessionEvent::Bell,
    };
    h.daemon(&[bell(2)]);
    let rang = |h: &Harness| (h.app.pending.rang_at, h.app.others[0].pending.rang_at);
    assert!(matches!(rang(&h), (None, Some(_))));
    h.daemon(&[bell(3)]);
    assert!(matches!(rang(&h), (Some(_), Some(_))));
}

/// An export or import is one at a time in the process: a second window is told, and cancelling
/// its dialog ends nothing of the first.
#[test]
fn a_window_does_not_end_the_transfer_of_another() {
    let mut h = three(Settings::default());
    h.act(Action::Transfer(TransferRequest::Open { path: h.dir.join("a.ferrum") }));
    let token = h.app.transfer_token();
    assert!(token.is_some());
    new_window(&mut h);
    h.app.trade(0);
    h.act(Action::Transfer(TransferRequest::Open { path: h.dir.join("b.ferrum") }));
    h.act(Action::Transfer(TransferRequest::Cancel));
    assert_eq!(h.app.transfer_token(), None);
    h.app.trade(0);
    assert_eq!(h.app.transfer_token(), token);
}

/// Opens an archive in the window in hand: it is unpacked, and no helper runs.
pub(super) fn open_archive(h: &mut Harness) {
    h.act(Action::Transfer(TransferRequest::Open { path: h.dir.join("a.ferrum") }));
    let token = h.app.transfer_token().unwrap();
    h.app.picked(token, Picked::Transferred(TransferOutcome::Opened(Preview::default())));
    assert_eq!(h.app.transfer_token(), None);
}

/// The window in hand closes and the parked one takes its place.
pub(super) fn close_window(h: &mut Harness) {
    h.app.is_closed = true;
    h.app.trade(0);
    assert!(h.app.drop_closed());
    assert_eq!(h.app.others.len(), 0);
}

/// `docs/10` §4: what a window unpacked is removed when its dialog is cancelled, whatever the
/// other windows do, and when the window closes.
#[test]
fn what_a_window_unpacked_is_removed_with_its_dialog() {
    let mut h = three(Settings::default());
    open_archive(&mut h);
    new_window(&mut h);
    h.app.trade(0);
    let path = h.dir.join("b.ferrum");
    h.act(Action::Transfer(TransferRequest::Export { path: path.clone(), parts: Vec::new() }));
    let export = h.app.transfer_token();
    h.app.trade(0);
    h.act(Action::Transfer(TransferRequest::Cancel));
    assert!(h.app.transfer_token() > export, "it is asked for at once, and waits its turn");
    h.app.trade(0);
    assert_eq!(h.app.transfer_token(), export);
    let before = h.app.last_id;
    close_window(&mut h);
    assert_eq!(h.app.last_id, before + 1, "the export ends and its file goes");
    h.act(Action::Transfer(TransferRequest::Export { path, parts: Vec::new() }));
    assert!(
        h.app.transfer_token() > Some(before + 1),
        "no transfer of a closed window is in the way"
    );

    let mut h = three(Settings::default());
    new_window(&mut h);
    let before = h.app.last_id;
    close_window(&mut h);
    assert_eq!(h.app.last_id, before, "nothing to remove");

    let mut h = three(Settings::default());
    open_archive(&mut h);
    h.act(Action::Transfer(TransferRequest::Cancel));
    let before = h.app.last_id;
    h.app.leave_transfer();
    assert_eq!(h.app.last_id, before, "it was asked for already");
}

/// An import goes on without its window, and what it may leave is removed after it.
#[test]
fn an_import_of_a_closed_window_ends_by_itself() {
    let mut h = three(Settings::default());
    open_archive(&mut h);
    let import = TransferRequest::Import { mode: ImportMode::Merge, roots: Vec::new() };
    h.act(Action::Transfer(import));
    let token = h.app.transfer_token().unwrap();
    new_window(&mut h);
    close_window(&mut h);
    assert_eq!(h.app.last_id, token + 1);
}

/// Only the native picker over the window's own dialog ends with it.
#[test]
fn a_cancel_does_not_end_the_picker_of_another_window() {
    let mut h = three(Settings::default());
    h.act(Action::PickFolders(PickPurpose::Folders(ferrum_ui::InputId::default())));
    let (token, _) = h.app.pending.pick.unwrap();
    new_window(&mut h);
    h.app.trade(0);
    open_archive(&mut h);
    h.act(Action::Transfer(TransferRequest::Cancel));
    h.act(Action::PickFolders(PickPurpose::Folders(ferrum_ui::InputId::default())));
    let (own, _) = h.app.pending.pick.unwrap();
    h.act(Action::Transfer(TransferRequest::Cancel));
    let ends = |(_, task): &(u64, Task)| match task {
        Task::Discard { ends, .. } => Some(ends.clone()),
        _ => None,
    };
    let begun = Instant::now();
    let ends: Vec<Vec<u64>> = loop {
        let ends: Vec<_> = h.started.lock().unwrap().iter().filter_map(ends).collect();
        if ends.len() == 2 {
            break ends;
        }
        assert!(begun.elapsed() < DEADLINE, "two are asked for: {ends:?}");
        std::thread::yield_now();
    };
    assert!(ends.iter().all(|ends| !ends.contains(&token)) && ends[1].contains(&own), "{ends:?}");
}

/// *Quit* closes every window, and what the setting says of the sessions is for all of them.
#[test]
fn quit_closes_every_window_as_the_last_one_closes() {
    let quit = || Action::Command(Command::Quit);
    for keep in [KeepSessions::Always, KeepSessions::Never] {
        let mut settings = Settings::default();
        settings.window.keep_sessions_on_close = keep;
        let mut h = three(settings);
        new_window(&mut h);
        let _earlier = h.sent();
        let goes = h.app.dispatch(quit()).is_some();
        assert_eq!(goes, keep == KeepSessions::Always, "{keep:?}");
        if !goes {
            assert_eq!(h.sent().len(), 3, "every session ends");
            assert_eq!(h.app.dispatch(quit()), Some(Action::CloseWindow), "asked again");
        }
        h.app.gone();
        assert!(h.app.is_closed && h.app.is_last_window(), "{keep:?}");
    }
}

/// A *Quit* that was cancelled leaves the close button of a window its own meaning.
#[test]
fn a_window_that_closes_after_a_cancelled_quit_goes_alone() {
    let mut h = three(Settings::default());
    new_window(&mut h);
    let _asked = h.app.dispatch(Action::Command(Command::Quit));
    assert_eq!(h.app.dispatch(Action::CloseWindow), Some(Action::CloseWindow));
    h.app.gone();
    assert!(h.app.is_closed && !h.app.is_last_window());
}

/// The system ends the app (*Quit* in the Dock of macOS) without closing its windows: what they
/// keep is saved, and sessions that shall not go on are told to end before the thread stops.
#[test]
fn an_app_that_the_system_ends_does_what_closing_does() {
    let older = [KeepSessions::Always, KeepSessions::Ask, KeepSessions::Never];
    let all = older.map(|keep| (SETTINGS_MINOR, keep, 3));
    // One request ends them all since 1.9.
    let newest = [(END_SESSIONS_MINOR, KeepSessions::Never, 1)];
    for (minor, keep, asked) in all.into_iter().chain(newest) {
        let mut settings = Settings::default();
        settings.window.keep_sessions_on_close = keep;
        let mut h = three_at(minor, settings);
        let mark = h.wire.written_until(&[]).len();
        h.app.wrap_up();
        assert!(h.dir.join("state").join("window.toml").is_file());
        let ended = if keep == KeepSessions::Never { asked } else { 0 };
        let mut frames = 0;
        let written = h.wire.written_until(&[]);
        let mut rest = written.get(mark..).unwrap();
        while let Some(frame) = split_frame(rest).unwrap() {
            let message = ferrum_proto::decode_message::<ClientMessage>(frame.payload).unwrap();
            frames += usize::from(matches!(
                message,
                ClientMessage::CloseSession { .. } | ClientMessage::EndSessions { .. }
            ));
            rest = rest.get(frame.consumed..).unwrap();
        }
        assert_eq!(frames, ended, "{keep:?}");
        // Whether they ended, only the next launch can see.
        assert_eq!(kept(&h).has_kept_sessions, keep == KeepSessions::Never, "{keep:?}");
    }
}

/// The items that need no window of the system; the others are in `menu/tests.rs`.
#[cfg(target_os = "macos")]
#[test]
fn the_items_of_the_menu_bar_do_what_they_say() {
    use crate::menu::{Entry, Item};
    let mut h = harness(SETTINGS_MINOR);
    for (item, command) in [(Item::Quit, Command::Quit), (Item::Settings, Command::Settings)] {
        h.app.menu_item(item);
        assert_eq!(std::mem::take(&mut h.app.actions), [Action::Command(command)]);
    }
    for expected in [Entry::Secure, Entry::Plain] {
        h.app.menu_item(Item::SecureEntry);
        assert_eq!(h.app.desktop.secure.wanted, expected);
    }
}

fn kept(h: &Harness) -> WindowState {
    let file = h.dir.join("state").join("window.toml");
    WindowState::load(&file, std::time::SystemTime::now()).unwrap().value
}

/// A daemon that cannot be told to end the sessions keeps neither the app nor its state, and the
/// next launch tells that they go on.
#[test]
fn an_app_whose_daemon_does_not_listen_ends_all_the_same() {
    let mut settings = Settings::default();
    settings.window.keep_sessions_on_close = KeepSessions::Never;
    let stuck = |h: &mut Harness| h.wire.is_stuck.store(true, Ordering::SeqCst);
    let gone = |h: &mut Harness| h.wire.is_gone.store(true, Ordering::SeqCst);
    let away = |h: &mut Harness| h.app.disconnected();
    let breaks: [fn(&mut Harness); 3] = [stuck, gone, away];
    for break_it in breaks {
        let mut h = three(settings.clone());
        h.app.window_state = WindowState::new((640.0, 480.0), None, None);
        break_it(&mut h);
        h.app.wrap_up();
        assert_eq!((kept(&h).width.get(), kept(&h).has_kept_sessions), (640, true));
    }

    let mut h = harness_with(SETTINGS_MINOR, settings.clone());
    let _asked = seen::open(&mut h.app);
    let notice = |h: &Harness| h.app.window.as_ref().unwrap().view.notice().map(str::to_owned);
    h.app.ending.has_kept_sessions = true; // as the state says
    h.daemon(&[project(1, "one"), session(1, 1)]);
    assert_eq!(notice(&h), None, "not before the daemon listed them");
    h.daemon(&[DaemonMessage::Synced]);
    assert_eq!(notice(&h).as_deref(), Some(strings::close::SESSIONS_KEPT));
    h.app.window.as_mut().unwrap().view.notify(&ferrum_ui::Notice::NoLink);
    h.daemon(&[session(2, 1)]);
    assert_eq!(notice(&h).as_deref(), Some(strings::NO_LINK), "once");

    let mut h = harness_with(SETTINGS_MINOR, settings);
    let _asked = seen::open(&mut h.app);
    h.app.ending.has_kept_sessions = true;
    h.daemon(&[project(1, "one"), DaemonMessage::Synced]);
    assert_eq!((notice(&h), h.app.ending.has_kept_sessions), (None, false), "they did end");
}
