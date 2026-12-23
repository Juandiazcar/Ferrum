//! How an import ends when the daemon does not say that its part is done: it went away before or
//! after it, or it refused; and what the user is told then has to be true.

use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};

use ferrum_platform::ipc::Endpoint;
use ferrum_proto::{PROTOCOL_VERSION, TransferResult, decode_message, encode_frame, split_frame};

use super::crashes::{font_size, names, project, start_daemon, start_window};
use super::*;

const ID: u64 = 5;

/// The next message of the helper.
fn next(stream: &mut UnixStream, bytes: &mut Vec<u8>) -> ClientMessage {
    loop {
        if let Some(frame) = split_frame(bytes).unwrap() {
            let (message, used) = (decode_message(frame.payload).unwrap(), frame.consumed);
            bytes.drain(..used);
            return message;
        }
        let mut chunk = [0; 4096];
        let read = stream.read(&mut chunk).unwrap();
        assert!(read > 0, "the helper went away");
        bytes.extend_from_slice(&chunk[..read]);
    }
}

fn send(stream: &mut UnixStream, message: &DaemonMessage) {
    let mut frame = Vec::new();
    encode_frame(message, &mut frame).unwrap();
    stream.write_all(&frame).unwrap();
}

/// Imports settings (12 for 17) and a project (`new` for `old`) with a daemon that, asked for its
/// part, does `part` and answers what it gives, or goes away.
fn import(
    part: impl FnOnce(&Dirs) -> Option<TransferResult> + Send + 'static,
) -> (Home, TransferOutcome) {
    let home = Home::new("t-n");
    home.write_config(SETTINGS_FILE, &settings_text(17.0));
    let (file, text) = project(&home, "old");
    write(&home.dirs.data.join(PROJECTS_DIR).join(file), &text);
    let (file, text) = project(&home, "new");
    let entry = format!("data/{PROJECTS_DIR}/{file}");
    let path = home.root.join("all.ferrum");
    let settings = settings_text(12.0);
    fs::write(&path, packed(&[("config/settings.toml", &settings), (&entry, &text)])).unwrap();
    let _preview = home.opened(ID, &path);

    let Endpoint::Socket(socket) = ferrum_platform::ipc::endpoint(&home.dirs.runtime).unwrap()
    else {
        panic!("not a socket")
    };
    let _nonce = ferrum_platform::instance::write_nonce(&home.dirs.runtime).unwrap();
    let listener = UnixListener::bind(&socket).unwrap();
    let dirs = home.dirs.clone();
    let daemon = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut bytes = Vec::new();
        assert!(matches!(next(&mut stream, &mut bytes), ClientMessage::Hello { .. }));
        send(&mut stream, &DaemonMessage::Welcome { protocol_version: PROTOCOL_VERSION });
        let ClientMessage::ImportProjects { request, .. } = next(&mut stream, &mut bytes) else {
            panic!("not an import")
        };
        if let Some(result) = part(&dirs) {
            send(&mut stream, &DaemonMessage::Transferred { request, result });
        }
    });
    let outcome = home.import(ID, ImportMode::Replace, &[]);
    daemon.join().unwrap();
    fs::remove_file(socket).unwrap();
    (home, outcome)
}

fn projects(home: &Home) -> Vec<String> {
    names(&home.dirs.data.join(PROJECTS_DIR))
}

fn assert_size(home: &Home, size: f32) {
    let here = font_size(&home.dirs.config);
    assert!((here - size).abs() < f32::EPSILON, "{here}");
}

/// The daemon's part, as far as its swap is applied.
fn swapped(dirs: &Dirs) -> Swap {
    let swap = Swap::new(&dirs.data, DATA_PART, ID);
    let ready = staging_dir(&dirs.data, ID).join("ready").join(PROJECTS_DIR);
    fs::create_dir_all(swap.new_dir()).unwrap();
    fs::rename(ready, swap.new_dir().join(PROJECTS_DIR)).unwrap();
    swap.start(&[PROJECTS_DIR.to_owned()]).unwrap();
    swap.step(PROJECTS_DIR).unwrap();
    swap
}

/// The import is not left for the next start: the window stays open, and its user goes on.
#[test]
fn a_daemon_that_goes_away_has_the_import_ended_at_once() {
    let (home, outcome) = import(|_| None);
    assert_eq!(failed(&outcome), TransferFailure::Stopped);
    assert_size(&home, 17.0);
    assert_eq!(projects(&home), ["old"]);
    assert_eq!(home.everything().len(), 2, "nothing is left: {:?}", home.everything().keys());

    let (home, outcome) = import(|dirs| {
        swapped(dirs).commit().unwrap();
        None
    });
    let TransferOutcome::Imported { parts, backups, .. } = outcome else { panic!("{outcome:?}") };
    assert_eq!((parts.len(), backups.len()), (2, 2), "the projects were in place");
    assert_size(&home, 12.0);
    assert_eq!(projects(&home), ["new"]);
}

/// The settings are edited while the import is half done: they are not deleted with it.
#[test]
fn settings_changed_during_an_import_that_is_undone_are_kept_and_told() {
    for answer in [None, Some(TransferResult::Failed)] {
        let (home, outcome) = import(move |dirs| {
            fs::write(dirs.config.join(SETTINGS_FILE), settings_text(23.0)).unwrap();
            answer
        });
        assert_eq!(failed(&outcome), TransferFailure::Kept, "{answer:?}");
        assert_size(&home, 17.0);
        let kept = Swap::new(&home.dirs.config, "config", ID).changed_dir();
        let kept = fs::read_to_string(kept.join(SETTINGS_FILE)).unwrap();
        assert_eq!(kept, settings_text(23.0), "{answer:?}");
    }
}

/// "Nothing was changed" is said only when it is so: here the settings, or the projects, cannot
/// be moved back yet.
#[test]
fn an_undo_that_fails_is_told_and_done_by_the_next_start() {
    let mode = |dir: &Path, mode| fs::set_permissions(dir, fs::Permissions::from_mode(mode));
    let (home, outcome) = import(move |dirs| {
        mode(&dirs.config, 0o500).unwrap();
        Some(TransferResult::Failed)
    });
    mode(&home.dirs.config, 0o700).unwrap();
    assert_eq!(failed(&outcome), TransferFailure::Interrupted, "the settings");
    assert_size(&home, 12.0);
    start_window(&home);
    assert_size(&home, 17.0);

    let (home, outcome) = import(|dirs| {
        let _applied = swapped(dirs);
        Some(TransferResult::Failed)
    });
    assert_eq!(failed(&outcome), TransferFailure::Interrupted, "the projects");
    assert_eq!(projects(&home), ["new"]);
    start_daemon(&home);
    assert_eq!(projects(&home), ["old"]);
    assert_size(&home, 17.0);
}
