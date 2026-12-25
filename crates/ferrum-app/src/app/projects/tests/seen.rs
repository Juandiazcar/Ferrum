//! What each of several windows (`FR-UI-018`) does by itself, with windows that need no display:
//! which one gets an event, an answer or a frame's request, and what they share.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use ferrum_config::{Change, KeepSessions, SettingValue};
use ferrum_proto::{
    Bytes, ClipboardRequest, ClipboardTarget, Cursor, CursorShape, ImageHold, ImagePlacement,
    MAX_IMAGE_PIECE_BYTES, RowBlock, SETTINGS_MINOR, Snapshot, TerminalModes, Viewport,
};
use ferrum_ui::Point;
use ferrum_ui::edit::settings::SettingsRequest;
use winit::event::WindowEvent;
use winit::window::WindowId;

use super::windows::{close_window, id, new_window, open_archive, show, three};
use super::*;
use crate::ipc::{Pasted, Visibility};
use crate::pick::Picked;
use crate::window::AppWindow;
use crate::window::fakes::Asked;

/// Gives the window in hand a view without a display.
pub(super) fn open(app: &mut App) -> Rc<Asked> {
    let keymap = Keymap::new(Platform::current(), &app.keybindings);
    let mut view = WindowView::new(app.style(), &app.settings, app.theme.clone(), keymap);
    view.set_protocol_minor(app.protocol_minor.unwrap());
    let (window, asked) = AppWindow::fake(app.number, view, &app.glyphs);
    app.window = Some(window);
    asked
}

/// Lets the windows do what is to be done, as the event loop does with each event and frame.
pub(super) fn settle(h: &mut Harness) {
    h.app.each_window(&mut |app| {
        app.refresh_model();
        if let Some(window) = &mut app.window {
            window.view.prepare(&app.glyphs, &mut app.actions).unwrap();
        }
    });
    h.app.share_images();
    while h.app.has_actions() {
        h.app.each_window(&mut App::run_own_actions);
        h.app.share_images();
    }
}

/// Windows 1 and 2 with the projects and sessions of their numbers, the first in hand.
fn two(settings: Settings) -> (Harness, [Rc<Asked>; 2]) {
    let mut h = three(settings);
    let first = open(&mut h.app);
    new_window(&mut h);
    let second = h.app.with_parked(0, open);
    settle(&mut h);
    settle(&mut h); // both claim the sizes of their sessions
    let _attached = h.sent();
    (h, [first, second])
}

/// The files of the start are told, and *Open backup folder* asks for their folder. This one
/// cannot be made, as a file has its place, so no window of the system opens.
#[test]
fn the_folder_of_a_file_set_aside_at_the_start_opens() {
    let mut h = harness_of(SETTINGS_MINOR, Settings::default(), |dir| {
        std::fs::write(dir.join("file"), "").unwrap();
        let path = dir.join("file/settings.toml");
        vec![Backup { backup: path.with_extension("bad"), path }]
    });
    let _asked = open(&mut h.app);
    settle(&mut h);
    let news = |h: &Harness| h.app.window.as_ref().unwrap().view.model().set_aside.len();
    assert_eq!(news(&h), 1);
    h.app.actions.push(Action::Command(ferrum_ui::Command::OpenBackupFolder));
    settle(&mut h);
    settle(&mut h);
    assert_eq!(news(&h), 0, "seen");
    let is_refused = |event| matches!(event, UserEvent::Settings(_));
    assert!(std::iter::from_fn(|| h.events.recv_timeout(DEADLINE).ok()).any(is_refused));
}

/// `docs/09` §12: *Edit profile*, and a question that ends with the connection.
#[test]
fn a_window_edits_a_profile_and_hears_of_the_disconnect() {
    let (mut h, _windows) = two(Settings::default());
    assert_eq!(h.app.project_action(Action::EditProfile(SessionId(1))), None);
    assert!(h.app.window.as_mut().unwrap().view.is_in_settings());

    let (mut h, _windows) = two(Settings::default());
    h.daemon(&[screen(1)]);
    let asks = |h: &mut Harness| {
        let view = &mut h.app.window.as_mut().unwrap().view;
        let mut out = Vec::new();
        view.paste(SessionId(1), "one\ntwo", &mut out);
        let is_asked = !out.iter().any(|action| matches!(action, Action::Input { .. }));
        // With the question open there is no pane to paste into.
        is_asked && !view.can_edit(ferrum_ui::Edit::Paste)
    };
    assert!(asks(&mut h));
    h.app.disconnected();
    let view = &mut h.app.window.as_mut().unwrap().view;
    assert!(view.can_edit(ferrum_ui::Edit::Paste), "the question is gone");
}

/// Another daemon tells its whole state: what the last one had is not kept.
#[test]
fn a_session_that_did_not_come_back_is_gone() {
    let (mut h, _windows) = two(Settings::default());
    reconnect(&mut h);
    h.daemon(&[project(1, "one"), session(1, 1), DaemonMessage::Synced]);
    assert!(h.app.state.has_session(SessionId(1)) && !h.app.state.has_session(SessionId(2)));
}

/// `docs/02` §10, `docs/09` §12 "Config corrupt": the files of the start and those the daemon
/// tells of are named in every window, also while it is away, until the user has seen them.
#[test]
fn files_set_aside_are_named_in_every_window_until_dismissed() {
    let (mut h, _windows) = two(Settings::default());
    let named = |h: &mut Harness| {
        settle(h);
        let mut named = Vec::new();
        h.app.each_window(&mut |app| {
            let files = &app.window.as_ref().unwrap().view.model().set_aside;
            named.push(files.iter().map(|file| file.path.clone()).collect::<Vec<_>>());
        });
        named
    };
    let backup = h.dir.join("p.toml.bad-1").to_str().unwrap().to_owned();
    let told = DaemonMessage::FileSetAside { path: Text::new("p"), backup: Text::new(backup) };
    h.daemon(&[told]);
    assert_eq!(named(&mut h), [["p"], ["p"]]);
    h.app.disconnected();
    assert_eq!(named(&mut h), [["p"], ["p"]], "while the daemon is away too");
    h.app.actions.push(Action::Command(ferrum_ui::Command::DismissNotice));
    settle(&mut h); // it runs; the models follow at the next turn
    assert_eq!(named(&mut h), [Vec::<String>::new(), Vec::new()]);
}

/// `docs/02` §10: "user notified once" that a session keeps no history on disk, in every window.
#[test]
fn a_session_without_history_on_disk_is_named_until_dismissed() {
    let (mut h, _windows) = two(Settings::default());
    let named = |h: &mut Harness| {
        settle(h);
        let mut named = Vec::new();
        h.app.each_window(&mut |app| {
            named.push(app.window.as_ref().unwrap().view.model().unspilled.clone());
        });
        named
    };
    let name = h.app.state.session_name(SessionId(1)).unwrap();
    h.daemon(&[DaemonMessage::SessionEvent {
        session_id: SessionId(1),
        event: SessionEvent::SpillDisabled,
    }]);
    assert_eq!(named(&mut h), [[name.clone()], [name.clone()]]);
    h.app.disconnected();
    assert_eq!(named(&mut h), [[name.clone()], [name]], "while the daemon is away too");
    h.app.actions.push(Action::Command(ferrum_ui::Command::DismissNotice));
    settle(&mut h);
    assert_eq!(named(&mut h), [Vec::<String>::new(), Vec::new()]);
}

/// The daemon went away and is back.
fn reconnect(h: &mut Harness) {
    let link = h.app.link;
    h.app.disconnected();
    h.app.link = link;
    let version = ProtocolVersion { minor: SETTINGS_MINOR, ..PROTOCOL_VERSION };
    h.daemon(&[DaemonMessage::Welcome { protocol_version: version }]);
}

fn system_id(number: u64) -> WindowId {
    WindowId::from(number)
}

/// The first frame of `session`, empty.
pub(super) fn screen(session: u64) -> DaemonMessage {
    let shape = CursorShape::Block;
    DaemonMessage::Snapshot(Snapshot {
        session_id: SessionId(session),
        viewport: Viewport { cols: 80, rows: 24 },
        cursor: Cursor { col: 0, row: 0, shape, is_blinking: false, is_visible: true },
        modes: TerminalModes::default(),
        title: Text::new(""),
        rows: RowBlock::default(),
        has_more: false,
        history_rows: 0,
    })
}

/// The keys `session` got since the last look.
fn typed(h: &mut Harness, session: u64) -> String {
    let mut keys = String::new();
    for message in h.sent() {
        if let ClientMessage::Input { session_id, bytes } = message {
            assert_eq!(session_id, SessionId(session));
            keys.push_str(str::from_utf8(bytes.as_slice()).unwrap());
        }
    }
    keys
}

/// The sessions of a closed window get no frames any more.
#[test]
fn a_closed_window_leaves_its_sessions() {
    let (mut h, _) = two(Settings::default());
    h.app.trade(0);
    close_window(&mut h);
    assert_eq!(h.sent(), [ClientMessage::Detach { session_id: SessionId(2) }]);
}

/// A session that went to another window's pane is attached there: leaving it here ends nothing.
#[test]
fn a_session_another_window_shows_stays_attached() {
    let (mut h, _) = two(Settings::default());
    assert_eq!(h.app.dispatch(Action::DetachSession(SessionId(2))), None);
    assert_eq!(h.sent(), []);
    assert_eq!(h.app.dispatch(Action::DetachSession(SessionId(1))), None);
    assert_eq!(h.sent(), [ClientMessage::Detach { session_id: SessionId(1) }]);
}

#[test]
fn the_window_with_the_keyboard_is_the_one_in_hand() {
    let (mut h, _) = two(Settings::default());
    assert!(h.app.deliver(system_id(2), &WindowEvent::Focused(false)));
    assert_eq!(h.app.number, 1);
    assert!(h.app.deliver(system_id(2), &WindowEvent::Focused(true)));
    assert_eq!(h.app.number, 2);
    assert!(h.app.deliver(system_id(2), &WindowEvent::Focused(true)));
    assert_eq!(h.app.number, 2);
    assert!(!h.app.deliver(system_id(3), &WindowEvent::Focused(true)), "one that is gone");
}

#[test]
fn the_memory_is_sampled_while_any_window_is_seen() {
    let (mut h, _) = two(Settings::default());
    let mut seen = Vec::new();
    for (number, covered) in [(1, true), (2, true), (2, false), (1, false)] {
        assert!(h.app.deliver(system_id(number), &WindowEvent::Occluded(covered)));
        seen.push(h.app.ipc.is_visible());
    }
    assert_eq!(seen, [true, false, true, true]);
    assert_eq!(h.app.window.as_ref().unwrap().visibility, Visibility::Visible);
}

/// What a session does is one window's business, the one that shows it: a program's text is put on
/// the clipboard once, with that window's notice.
#[test]
fn what_a_session_sends_is_for_one_window() {
    let (mut h, _) = two(Settings::default());
    let target = ClipboardTarget::Clipboard;
    let request = ClipboardRequest::Store { target, text: Text::new("copied") };
    h.daemon(&[DaemonMessage::Clipboard { session_id: SessionId(2), request }]);
    assert_eq!(h.app.actions, []);
    let write = Action::WriteClipboard { board: target, text: "copied".into() };
    assert!(h.app.others[0].actions.contains(&write));
}

/// A project that is shown is brought to the front where it is.
#[test]
fn the_window_that_shows_a_project_is_raised() {
    let (mut h, [first, second]) = two(Settings::default());
    show(&mut h, 2);
    assert_eq!((first.raised.get(), second.raised.get()), (0, 1));
    show(&mut h, 3);
    assert_eq!((first.raised.get(), second.raised.get()), (0, 1), "it opens where the user is");
}

/// The system's lists of windows tell them apart.
#[test]
fn a_window_is_named_after_its_project() {
    let (mut h, [first, second]) = two(Settings::default());
    assert_eq!(*first.titles.borrow(), ["one - Ferrum"]);
    assert_eq!(*second.titles.borrow(), ["two - Ferrum"]);
    show(&mut h, 3);
    assert_eq!(first.titles.borrow().last().unwrap(), "three - Ferrum");
    let removed =
        |project| DaemonMessage::ProjectEvent(ProjectEvent::Removed { project_id: id(project) });
    h.daemon(&[closed(1), closed(3), removed(3), removed(1)]);
    assert_eq!(first.titles.borrow().last().unwrap(), "Ferrum", "no project");
    assert_eq!(second.titles.borrow().len(), 1, "only when it changes");
}

/// Its size, the branch of its session and its cursor's next blink are each window's own.
#[test]
fn each_window_keeps_what_is_its_own() {
    let (mut h, _) = two(Settings::default());
    h.app.with_parked(0, |app| app.keep_sidebar(200));
    assert_eq!(h.app.window_state.sidebar_width, None);
    let at = Instant::now();
    h.app.next_blink = None;
    h.app.with_parked(0, |app| app.next_blink = Some(at));
    assert_eq!(h.app.next_blink, None);
    assert!(h.app.timers().any(|timer| timer == at), "the loop wakes up for it");
    let cwd = |session, dir: &Path| {
        // OSC 7's form: `file://host/path`, forward slashes (`file://host/C:/...` on Windows).
        let path = dir.to_str().unwrap().replace('\\', "/");
        let uri = Text::new(format!("file://host/{}", path.trim_start_matches('/')));
        DaemonMessage::SessionEvent {
            session_id: SessionId(session),
            event: SessionEvent::CwdChanged(uri),
        }
    };
    let (here, there) = (h.dir.join("here"), h.dir.join("there"));
    h.daemon(&[cwd(1, &here), cwd(2, &there)]);
    h.app.branch_read(&there, Some(&"topic".to_owned()));
    assert_eq!(h.app.extras.branch, None);
    h.app.trade(0);
    assert_eq!(h.app.window_state.sidebar_width.map(ferrum_config::SidebarWidth::get), Some(200));
    assert_eq!(h.app.next_blink, Some(at));
    assert_eq!(h.app.extras.branch.as_deref(), Some("topic"));
}

#[test]
fn a_changed_setting_is_in_force_in_every_window() {
    let (mut h, _) = two(Settings::default());
    let change = Change::set("appearance.font_size", SettingValue::Int(20));
    h.app.settings_request(SettingsRequest::Change(vec![change]));
    let mut sizes = Vec::new();
    h.app.each_window(&mut |app| sizes.push(app.window.as_ref().unwrap().view.font_size()));
    assert_eq!(sizes, [20.0, 20.0]);
}

/// The settings an import replaced are read again though its window is closed.
#[test]
fn an_import_of_a_closed_window_brings_its_settings() {
    let mut h = three(Settings::default());
    open_archive(&mut h);
    let import = ferrum_project::transfer::ImportMode::Merge;
    h.act(Action::Transfer(ferrum_ui::edit::TransferRequest::Import {
        mode: import,
        roots: Vec::new(),
    }));
    let token = h.app.transfer_token().unwrap();
    new_window(&mut h);
    close_window(&mut h);
    assert_eq!(h.app.settling.pending, 0);
    let outcome = ferrum_project::transfer::TransferOutcome::Imported {
        parts: Vec::new(),
        skipped_shortcuts: 0,
        backups: Vec::new(),
    };
    h.app.picked(token, Picked::Transferred(outcome));
    assert_eq!(h.app.settling.pending, 1);
}

/// A clipboard that was read, and paths that were dropped, go to the window that they are for.
#[test]
fn a_paste_and_a_drop_reach_their_window() {
    let (mut h, _) = two(Settings::default());
    h.daemon(&[screen(2)]);
    let board = ClipboardTarget::Clipboard;
    let _asked =
        h.app.with_parked(0, |app| app.dispatch(Action::Paste { session: SessionId(2), board }));
    let token = h.app.last_id;
    h.app.pasted(token, Pasted::Text("pasted".into()));
    settle(&mut h);
    assert_eq!(typed(&mut h, 2), "pasted");
    h.app.with_parked(0, |app| app.clip.drop_path("dropped".into(), || Some(Point::new(700, 400))));
    h.app.take_all_drops();
    settle(&mut h);
    assert!(typed(&mut h, 2).contains("dropped"));
}

/// A connection made again is told of every window.
#[test]
fn every_window_starts_again_with_a_new_connection() {
    let (mut h, _) = two(Settings::default());
    reconnect(&mut h);
    h.daemon(&[project(1, "one"), project(2, "two"), session(1, 1), session(2, 2)]);
    h.daemon(&[DaemonMessage::Synced]);
    settle(&mut h);
    let sent = h.sent();
    let sizes = sent.iter().filter(|m| matches!(m, ClientMessage::CellSize { .. })).count();
    let attached = sent.iter().filter(|m| matches!(m, ClientMessage::Attach { .. })).count();
    assert_eq!((sizes, attached), (2, 2), "{sent:?}");
}

/// An image of 5 pieces: more than half of the 512 KiB the windows have for images here.
const SIZE: (u32, u32) = (320, 240);

fn images(session: u64, count: usize) -> DaemonMessage {
    let place = ImagePlacement {
        image: 7,
        line: 0,
        col: 0,
        cols: 1,
        rows: 1,
        skip: (0, 0),
        offset: (0, 0),
        size: SIZE,
        cell: (10, 20),
        source: [0, 0, SIZE.0, SIZE.1],
        z: 0,
        hold: ImageHold::Line,
    };
    let placements = List::new(vec![place; count]).unwrap();
    DaemonMessage::Images { session_id: SessionId(session), numbering: 0, placements }
}

/// Answers every request for pixels until none is made; how many there were. Never two of them
/// are under way: the daemon remembers one.
fn load(h: &mut Harness) -> usize {
    let mut served = 0;
    loop {
        settle(h);
        let mut requests = h.sent();
        requests.retain(|message| matches!(message, ClientMessage::GetImage { .. }));
        assert!(requests.len() <= 1, "{requests:?}");
        let Some(ClientMessage::GetImage { session_id, image, offset }) = requests.pop() else {
            return served;
        };
        served += 1;
        let all = usize::try_from(SIZE.0 * SIZE.1 * 4).unwrap();
        let left = all - usize::try_from(offset).unwrap();
        let bytes = Bytes::new(vec![9; left.min(MAX_IMAGE_PIECE_BYTES)]);
        let (size, original) = (SIZE, SIZE);
        h.daemon(&[DaemonMessage::ImageData { session_id, image, size, original, offset, bytes }]);
    }
}

/// `docs/03` §2: the limit is for all windows together, and one that shows none takes no part.
#[test]
fn the_windows_that_show_images_share_the_room_for_them() {
    let mut settings = Settings::default();
    settings.performance.image_cache_mib = ferrum_config::ImageCacheMib::new(1).unwrap();
    let (mut h, _) = two(settings);
    h.daemon(&[images(1, 1)]);
    assert_eq!(load(&mut h), 5, "all of the room, while the other window shows none");
    h.daemon(&[images(2, 1)]);
    assert_eq!(load(&mut h), 2, "neither fits in half of it: each is refused once");
    h.daemon(&[images(2, 0)]);
    assert_eq!(load(&mut h), 5, "the room is this window's again");
    h.daemon(&[images(2, 1)]);
    let _refused = load(&mut h);
    h.app.trade(0);
    close_window(&mut h);
    assert_eq!(load(&mut h), 5, "also when the other window closes");
}

/// Two images at once in two windows: each piece is asked for once.
#[test]
fn two_windows_load_their_images_with_one_request_a_piece() {
    let (mut h, _) = two(Settings::default());
    h.daemon(&[images(1, 1), images(2, 1)]);
    assert_eq!(load(&mut h), 10);
}

/// A daemon without sessions after a restart: one window opens its project, as at startup, and
/// one that the user left empty stays so, also when it is the last.
#[test]
fn one_window_opens_its_project_after_a_restart() {
    let mut h = three(Settings::default());
    for _ in 0..3 {
        new_window(&mut h);
    }
    reconnect(&mut h);
    h.daemon(&[project(1, "one"), project(2, "two"), project(3, "three"), DaemonMessage::Synced]);
    let opened: Vec<_> = h.sent();
    let opened = opened.iter().filter(|m| matches!(m, ClientMessage::OpenProject { .. })).count();
    assert_eq!(opened, 1);
    let empty = h.app.others.iter().position(|other| other.shown.is_none()).unwrap();
    h.app.trade(empty);
    h.app.others.clear();
    h.daemon(&[session(9, 1)]);
    assert_eq!(h.app.shown, None);
}

/// `docs/10` §4: closing the last window and *Quit*, with one window or two, remove what each
/// window unpacked before the thread that starts the helpers ends; an exit with nothing to remove
/// starts none.
#[test]
fn the_end_of_the_app_removes_what_its_windows_unpacked() {
    for (open, expected) in [(&[false][..], 0), (&[true], 1), (&[true, true], 2)] {
        let mut settings = Settings::default();
        settings.window.keep_sessions_on_close = KeepSessions::Always; // nothing is asked
        let mut h = three(settings);
        for (index, unpacks) in open.iter().enumerate() {
            if index > 0 {
                new_window(&mut h);
                h.app.trade(0);
            }
            if *unpacks {
                open_archive(&mut h);
            }
        }
        assert!(h.app.quit());
        h.app.gone();
        h.app.wrap_up();
        // The thread ended: what did not start by now never does.
        let started = h.started.lock().unwrap();
        let removed =
            started.iter().filter(|(_, task)| matches!(task, crate::pick::Task::Discard { .. }));
        assert_eq!(removed.count(), expected, "{open:?}: {started:?}");
    }
}

/// While the daemon is away each window keeps its project in the title, as in the sidebar.
#[test]
fn the_title_stays_while_the_daemon_is_away() {
    let (mut h, [first, second]) = two(Settings::default());
    h.app.disconnected();
    settle(&mut h);
    reconnect(&mut h); // what is known stays until the daemon told all of it again
    settle(&mut h);
    assert_eq!(*first.titles.borrow(), ["one - Ferrum"]);
    assert_eq!(*second.titles.borrow(), ["two - Ferrum"]);
}

/// The request under way when the connection ended is never answered: the images of the next
/// connection do not wait for it.
#[test]
fn images_go_on_with_a_new_connection() {
    let (mut h, _) = two(Settings::default());
    h.daemon(&[images(1, 1), images(2, 1)]);
    settle(&mut h);
    let asked = h.sent();
    assert!(matches!(asked[..], [ClientMessage::GetImage { .. }]), "{asked:?}");
    reconnect(&mut h);
    h.daemon(&[project(1, "one"), project(2, "two"), session(1, 1), session(2, 2)]);
    h.daemon(&[DaemonMessage::Synced]);
    h.daemon(&[images(1, 1), images(2, 1)]); // told again to who attaches again
    assert_eq!(load(&mut h), 10);
}

/// `docs/03` §2: the limit holds from the moment a window gets images, not from the next turn.
#[test]
fn a_window_gives_up_room_before_another_gets_images() {
    let mut settings = Settings::default();
    settings.performance.image_cache_mib = ferrum_config::ImageCacheMib::new(1).unwrap();
    let (mut h, _) = two(settings);
    h.daemon(&[images(1, 1)]);
    let _whole = load(&mut h);
    let taken = |h: &Harness| h.app.window.as_ref().unwrap().view.image_bytes();
    assert!(taken(&h) > 256 * 1024);
    h.daemon(&[images(2, 1)]);
    assert!(taken(&h) <= 256 * 1024);
}

/// `docs/09` §12: what is shown stays while the daemon is away, also when the titlebar's style
/// changes meanwhile: the windows are made again once their text can come again.
#[test]
fn windows_are_not_made_again_while_the_daemon_is_away() {
    let (mut h, _) = two(Settings::default());
    h.app.disconnected();
    let change = Change::set("window.titlebar", SettingValue::Text("native".into()));
    h.app.settings_request(SettingsRequest::Change(vec![change]));
    assert!(h.app.settling.needs_window && !h.app.can_renew_windows());
    reconnect(&mut h);
    assert!(!h.app.can_renew_windows());
    h.daemon(&[DaemonMessage::Synced]);
    assert!(h.app.can_renew_windows());
}

/// A session without a terminal at the moment (failed, or its lines wrap anew) sends no rows, so
/// the scrolled view gets a frame of its own.
#[test]
fn a_scrolled_view_does_not_wait_for_rows_that_never_come() {
    let (mut h, _asked) = two(Settings::default());
    let deadline = |h: &Harness| h.app.window.as_ref().unwrap().retry.deadline();
    let session = SessionId(1);
    assert_eq!(h.app.dispatch(Action::Scroll { session, offset: 0 }), None);
    assert_eq!(deadline(&h), None, "the live screen is already here");
    assert_eq!(h.app.dispatch(Action::Scroll { session, offset: 3 }), None);
    assert!(deadline(&h).is_some(), "a frame, unless the rows bring one before");
}

/// `docs/02` §4, `NFR-PERF-04`: the frame of a title that comes between two frames of output
/// waits, and the next rows show it; rows never wait.
#[test]
fn a_frame_without_rows_goes_with_the_next_rows() {
    let (mut h, _asked) = two(Settings::default());
    let shown = Instant::now() + Duration::from_secs(3_600); // the test takes less
    h.app.window.as_mut().unwrap().retry.shown(shown);
    let deadline = |h: &Harness| h.app.window.as_ref().unwrap().retry.deadline();
    h.app.own_event(&WindowEvent::RedrawRequested);
    assert!(deadline(&h).is_some_and(|at| at > shown), "not in the interval of the last frame");
    h.daemon(&[screen(1)]);
    assert_eq!(deadline(&h), None, "painted with the rows");
}

/// The loop sleeps while a timed key waits for its frame, as it does for a key of the user.
#[test]
fn a_timed_key_leaves_no_deadline_that_has_passed() {
    let (mut h, _asked) = two(Settings::default());
    let mut script = crate::script::Script::new("latency 2 times");
    let step = script.current().unwrap().clone();
    script.resume_at = Some(Instant::now());
    h.app.script = Some(script);
    assert!(!h.app.latency(&step), "it waits for the frame");
    assert!(h.app.script.as_ref().unwrap().keystroke.is_some());
    let now = Instant::now();
    assert!(h.app.timers().all(|at| at > now));
}
