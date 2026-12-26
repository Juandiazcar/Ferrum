//! The selection and the clipboard over a real session (protocol 1.4, WP-11): a client's
//! selection is painted back and copied (`FR-TERM-014`, `FR-UI-009`), OSC 52 requests reach the
//! client's policy and an allowed read is answered (`docs/10` §3 item 4, `AC-SEC-01`), and a 1.3
//! client gets none of it.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test code: a failure is a failed test"
)]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;

use std::io::Write;

use ferrum_proto::{
    ClientMessage, ClipboardRequest, ClipboardTarget, DaemonMessage, Point, ProtocolVersion,
    SelectAction, SelectionKind, SelectionShape, SelectionSpan, SessionId, StablePoint, Text,
};
use harness::{Client, Home, kill};

/// The session child (see `support/helper.rs`); ignored when run directly.
#[test]
#[ignore = "the session child of the daemon tests, started by ferrumd"]
fn helper_child() {
    helper::run_if_child_with(osc52);
}

/// `osc52 set`: writes `hello` to the clipboard; `osc52 get`: asks to read it; `osc52 raw`:
/// turns off the line discipline's line editing and echo (a canonical line holds only a few KiB,
/// an answer up to 1 MB), then asks; a line holding an OSC 52 answer is echoed back as
/// `GOT <first base64 characters> LEN <base64 length>`.
fn osc52(line: &str, out: &mut dyn Write) -> Option<std::io::Result<()>> {
    let answer = match line {
        "osc52 set" => write!(out, "\x1b]52;c;aGVsbG8=\x07"),
        "osc52 get" => write!(out, "\x1b]52;c;?\x07READING\r\n"),
        "osc52 raw" => std::process::Command::new("stty")
            .args(["-icanon", "-echo"])
            .stdin(std::process::Stdio::inherit())
            .status()
            .and_then(|_| write!(out, "\x1b]52;c;?\x07READING\r\n")),
        _ => {
            let (_, rest) = line.split_once("]52;c;")?;
            let payload: String = rest.chars().take_while(char::is_ascii_alphanumeric).collect();
            let head: String = payload.chars().take(8).collect();
            write!(out, "GOT {head} LEN {}\r\n", payload.len())
        }
    };
    Some(answer.and_then(|()| out.flush()))
}

/// A session showing `LINE0`..`LINE2`, and the screen row of `LINE1`.
fn session_with_lines(client: &mut Client, home: &Home) -> (SessionId, i32) {
    let project = client.create_project(&home.dir("data"));
    let session = client.create_session(project);
    client.attach(session, 0);
    client.wait_text(session, "READY", |text| text.contains("READY"));
    client.type_line(session, "lines 3");
    client.wait_text(session, "DONE3", |text| text.contains("DONE3"));
    let text = client.mirrors[&session].text();
    let row = text.lines().position(|line| line == "LINE1").unwrap();
    (session, i32::try_from(row).unwrap())
}

/// Column `col` of screen row `row` as the client shows it.
fn stable(client: &Client, session: SessionId, row: i32, col: u16) -> StablePoint {
    let (numbering, top) = client.tops[&session];
    StablePoint { numbering, line: top + u64::try_from(row).unwrap(), col }
}

/// The number of the last OSC 52 read, which must ask for the clipboard.
fn last_read(client: &Client) -> u64 {
    match client.clipboard.last() {
        Some(ClipboardRequest::Load { request, target: ClipboardTarget::Clipboard }) => *request,
        other => panic!("the read did not reach the client: {other:?}"),
    }
}

fn select(client: &mut Client, session: SessionId, action: SelectAction) {
    client.send(&ClientMessage::SelectStable { session_id: session, action });
}

fn wait_span(client: &mut Client) -> Option<SelectionSpan> {
    let message = client.wait_for("a selection", |m| matches!(m, DaemonMessage::Selection { .. }));
    let DaemonMessage::Selection { span, .. } = message else { unreachable!() };
    span
}

fn copy(client: &mut Client, session: SessionId, request: u64) -> String {
    client.send(&ClientMessage::CopySelection { session_id: session, request });
    let message = client.wait_for(
        "the selection's text",
        |m| matches!(m, DaemonMessage::SelectionText { request: r, .. } if *r == request),
    );
    let DaemonMessage::SelectionText { text, is_truncated, .. } = message else { unreachable!() };
    assert!(!is_truncated);
    text.as_str().to_owned()
}

#[test]
fn a_selection_is_painted_back_and_copied() {
    let home = Home::new("clip");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let (session, row) = session_with_lines(&mut client, &home);
    let start = Point { line: row, col: 0 };
    let (point, kind) = (stable(&client, session, row, 0), SelectionKind::Simple);
    select(&mut client, session, SelectAction::Start { point, kind });
    let point = stable(&client, session, row + 1, 2);
    select(&mut client, session, SelectAction::Extend(point));
    let end = Point { line: row + 1, col: 2 };
    let mut span = wait_span(&mut client);
    while span.is_some_and(|span| span.end != end) {
        span = wait_span(&mut client); // the frame after the start, then the one after the end
    }
    assert_eq!(span, Some(SelectionSpan { start, end, shape: SelectionShape::Linear }));
    assert_eq!(copy(&mut client, session, 1), "LINE1\nLIN");
    // A double-click takes the word; a clear ends the selection.
    let (point, kind) = (stable(&client, session, row, 2), SelectionKind::Word);
    select(&mut client, session, SelectAction::Start { point, kind });
    assert_eq!(copy(&mut client, session, 2), "LINE1");
    select(&mut client, session, SelectAction::Clear);
    assert_eq!(copy(&mut client, session, 3), "");
    kill(&mut daemon);
}

#[test]
fn osc_52_reaches_the_client_and_an_allowed_read_is_answered() {
    let home = Home::new("osc52");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let (session, _) = session_with_lines(&mut client, &home);
    client.type_line(session, "osc52 set");
    let store =
        client.wait_for("the OSC 52 write", |m| matches!(m, DaemonMessage::Clipboard { .. }));
    let expected =
        ClipboardRequest::Store { target: ClipboardTarget::Clipboard, text: Text::new("hello") };
    assert_eq!(store, DaemonMessage::Clipboard { session_id: session, request: expected });
    client.type_line(session, "osc52 get");
    // The read goes out before the frame that shows the line printed after it.
    client.wait_text(session, "READING", |text| text.contains("READING"));
    if cfg!(windows) {
        // ConPTY does not pass a program's OSC 52 read on to the terminal (measured on the
        // windows-latest runner, run 49742994118; the documented difference of `docs/14` Q-52
        // and `docs/11` §5): nothing to answer there.
        assert_eq!(client.clipboard.len(), 1, "ConPTY passed the read on");
        return kill(&mut daemon);
    }
    let request = last_read(&client);
    let reply =
        ClientMessage::ClipboardReply { session_id: session, request, text: Text::new("hi") };
    client.send(&reply);
    client.type_line(session, "");
    client.wait_text(session, "the answer", |text| text.contains("GOT aGk"));
    // A second reply has no read waiting: nothing reaches the program.
    client.send(&reply);
    client.type_line(session, "lines 1");
    client.wait_text(session, "DONE1", |text| text.contains("DONE1"));
    assert_eq!(client.mirrors[&session].text().matches("GOT").count(), 1);
    kill(&mut daemon);
}

/// A-02: an allowed read whose answer is as large as OSC 52 allows (750 000 bytes, 1 MB of
/// base64, `docs/10` §3 item 4) reaches the program whole.
#[cfg(unix)] // Windows: ConPTY does not pass the read on (`docs/14` Q-52)
#[test]
fn an_allowed_read_of_the_largest_answer_reaches_the_program() {
    let home = Home::new("osc52l");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let (session, _) = session_with_lines(&mut client, &home);
    client.type_line(session, "osc52 raw");
    client.wait_text(session, "READING", |text| text.contains("READING"));
    let request = last_read(&client);
    let text = Text::new("x".repeat(ferrum_vt::MAX_CLIPBOARD_REPLY_BYTES));
    client.send(&ClientMessage::ClipboardReply { session_id: session, request, text });
    client.type_line(session, "");
    client.wait_text(session, "the whole answer", |text| text.contains("GOT eHh4eHh4 LEN 1000000"));
    kill(&mut daemon);
}

/// A-03: the text of a copy at its cap reaches a client that stopped reading while output kept
/// coming, once it reads again, without costing it the connection.
#[test]
fn a_copy_at_its_cap_reaches_a_client_that_was_behind() {
    let home = Home::new("clipbig");
    home.write_settings(|settings| {
        settings.terminal.scrollback_lines = ferrum_config::ScrollbackLines::new(50_000).unwrap();
    });
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let mut watcher = home.connect();
    let (session, _) = session_with_lines(&mut client, &home);
    watcher.attach(session, 0);
    // 20 000 lines of 60 columns: more than 1 MB of text, all of it kept.
    client.type_line(session, "wide 20000");
    client.wait_text(session, "DONE20000", |text| text.contains("DONE20000"));
    let end = stable(&client, session, 23, 79);
    let (point, kind) = (StablePoint { line: 0, col: 0, ..end }, SelectionKind::Simple);
    select(&mut client, session, SelectAction::Start { point, kind });
    select(&mut client, session, SelectAction::Extend(end));
    // The client stops reading; output for it piles up while its copy is answered.
    client.hold_reading();
    client.type_line(session, "lines 3000");
    client.send(&ClientMessage::CopySelection { session_id: session, request: 7 });
    watcher.wait_text(session, "DONE3000", |text| text.contains("DONE3000"));
    watcher.type_line(session, "lines 2");
    watcher.wait_text(session, "DONE2", |text| text.contains("DONE2"));
    client.release_reading();
    let message = client
        .wait_for("the copy", |m| matches!(m, DaemonMessage::SelectionText { request: 7, .. }));
    let DaemonMessage::SelectionText { text, is_truncated, .. } = message else { unreachable!() };
    let (len, cap) = (text.as_str().len(), ferrum_proto::MAX_SELECTION_TEXT_BYTES);
    assert!(is_truncated && len <= cap && len > cap - 100, "{len} bytes, cut: {is_truncated}");
    client.wait_text(session, "the output after", |text| text.contains("DONE2"));
    kill(&mut daemon);
}

#[test]
fn a_1_3_client_gets_no_selection_and_no_clipboard_request() {
    let home = Home::new("clip13");
    let mut daemon = home.start_daemon();
    let mut client = Home::connect_at(&home.run_dir(), ProtocolVersion { major: 1, minor: 3 });
    let (session, row) = session_with_lines(&mut client, &home);
    let line = u64::try_from(row).unwrap(); // nothing scrolled: the top row is line 0
    let point = StablePoint { numbering: 0, line, col: 0 };
    select(&mut client, session, SelectAction::Start { point, kind: SelectionKind::Line });
    client.type_line(session, "osc52 set");
    client.type_line(session, "lines 1");
    client.wait_text(session, "DONE1", |text| text.contains("DONE1"));
    client.type_line(session, "lines 2");
    // Every frame after the select and the OSC 52 write went by: none carried 1.4 messages.
    client.wait_text(session, "DONE2", |text| text.contains("DONE2"));
    assert_eq!(client.selections, 0, "a 1.3 client got a selection or an OSC 52 request");
    kill(&mut daemon);
}

/// A clip saved in `dir` two days ago. It is put there with its date: a sweep running meanwhile
/// would date one that looks newer than the sweep itself.
fn old_clip(dir: &std::path::Path) -> std::path::PathBuf {
    let image = ferrum_platform::clipboard::Image { width: 1, height: 1, rgba: vec![0; 4] };
    let saved = std::time::SystemTime::now() - std::time::Duration::from_hours(48);
    let made = ferrum_platform::clips::save(&dir.with_extension("made"), &image, saved).unwrap();
    let file = std::fs::OpenOptions::new().write(true).open(&made).unwrap();
    file.set_modified(saved).unwrap();
    std::fs::create_dir_all(dir).unwrap();
    let clip = dir.join(made.file_name().unwrap());
    std::fs::rename(made, &clip).unwrap();
    clip
}

fn wait_removed(clip: &std::path::Path) {
    let start = std::time::Instant::now();
    while clip.exists() {
        assert!(start.elapsed() < harness::DEADLINE, "the old clip was not removed");
        std::thread::yield_now();
    }
}

/// Waits until the daemon of `home` listens, without being its client.
fn wait_listening(home: &Home) {
    let start = std::time::Instant::now();
    while ferrum_platform::ipc::connect(&home.run_dir()).is_err() {
        assert!(start.elapsed() < harness::DEADLINE, "the daemon never listened");
        std::thread::yield_now();
    }
}

/// A clip saved in `dir` now.
fn young_clip(dir: &std::path::Path) -> std::path::PathBuf {
    let image = ferrum_platform::clipboard::Image { width: 1, height: 1, rgba: vec![0; 4] };
    ferrum_platform::clips::save(dir, &image, std::time::SystemTime::now()).unwrap()
}

/// `docs/10` §4: the clips are wiped when the daemon exits, and those of a killed one when the
/// next starts; the user's own files in a directory they chose stay.
#[test]
fn clips_are_removed_when_the_daemon_starts_and_exits() {
    use ferrum_platform::clips;

    let home = Home::new("clips");
    // Nobody connects: the daemon exits after this grace, long after its first sweep.
    home.write_settings(|settings| {
        let grace = ferrum_config::DaemonExitGraceSecs::new(5).unwrap();
        settings.performance.daemon_exit_grace_secs = grace;
    });
    let dir = home.run_dir().join(clips::CLIPS_DIR);
    let left = [old_clip(&dir), young_clip(&dir)];
    let foreign = dir.join("1.png");
    std::fs::write(&foreign, b"not a clip").unwrap();
    let mut daemon = home.start_daemon();
    wait_listening(&home);
    assert!(!left.iter().any(|clip| clip.exists()), "a UI could have saved one by now");
    let young = young_clip(&dir);
    assert!(young.exists(), "removed before its day and before the exit");
    harness::wait_success(&mut daemon, "the idle daemon");
    assert!(!young.exists(), "the daemon left a clip behind");
    assert!(foreign.exists());
}

/// Two daemons with other runtime directories may share `terminal.clips_dir`: neither removes the
/// new images of the other, only those a day old. Each still wipes its own directory, also with
/// what an earlier setting left there.
#[test]
fn a_daemon_keeps_the_new_clips_of_another() {
    let homes = [Home::new("clip-a"), Home::new("clip-b")];
    let shared = homes[0].dir("shared");
    for home in &homes {
        home.write_settings(|settings| {
            settings.terminal.clips_dir = Some(shared.clone());
            let grace = ferrum_config::DaemonExitGraceSecs::new(5).unwrap();
            settings.performance.daemon_exit_grace_secs = grace;
        });
    }
    let mut first = homes[0].start_daemon();
    let _client = homes[0].connect();
    let own = homes[1].run_dir().join(ferrum_platform::clips::CLIPS_DIR);
    let (new, old, left) = (young_clip(&shared), old_clip(&shared), young_clip(&own));
    let mut second = homes[1].start_daemon();
    wait_listening(&homes[1]);
    assert!(new.exists(), "removed by the start of the second daemon");
    assert!(!left.exists(), "its own directory is wiped before it listens");
    let left = young_clip(&own);
    wait_removed(&old);
    harness::wait_success(&mut second, "the second daemon");
    assert!(new.exists(), "removed by the end of the second daemon");
    assert!(!left.exists(), "its own directory is wiped at the end");
    kill(&mut first);
}

#[cfg(unix)]
fn send_signal(daemon: &std::process::Child, signal: &str) {
    let sent = std::process::Command::new("kill")
        .args([&format!("-{signal}"), &daemon.id().to_string()])
        .status();
    assert!(sent.unwrap().success());
}

/// `docs/10` §4: a daemon that a signal ends wipes the clips and the spill files too, and leaves
/// neither socket nor nonce. Its sessions are listed for the next one.
#[cfg(unix)]
#[test]
fn a_signal_that_ends_the_daemon_wipes_what_an_exit_does() {
    use ferrum_platform::{clips, instance::NONCE_FILE, ipc::SOCKET_FILE};

    let home = Home::new("sig");
    home.write_settings(|settings| {
        settings.performance.spill_threshold_lines =
            ferrum_config::SpillThresholdLines::new(1_024).unwrap();
    });
    let is_run_file =
        |name: &str| name.starts_with("spill-") || [NONCE_FILE, SOCKET_FILE].contains(&name);
    let run_files = || {
        let entries = std::fs::read_dir(home.run_dir()).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        names.filter(|name| is_run_file(name)).collect::<Vec<_>>()
    };
    for (round, signal) in ["TERM", "INT", "HUP"].into_iter().enumerate() {
        let mut daemon = home.start_daemon();
        let mut client = home.connect();
        let is_session = |message: &&DaemonMessage| {
            matches!(
                message,
                DaemonMessage::SessionEvent { event: ferrum_proto::SessionEvent::Created(_), .. }
            )
        };
        assert_eq!(client.state.iter().filter(is_session).count(), round, "{signal}: restored");
        let project = client.create_project(&home.dir("data"));
        let session = client.create_session(project);
        client.attach(session, 0);
        client.wait_text(session, "READY", |text| text.contains("READY"));
        client.type_line(session, "lines 9000");
        client.wait_text(session, "the lines", |text| text.contains("DONE9000"));
        assert!(run_files().iter().any(|name| name.starts_with("spill-")), "nothing spilled");
        let clip = young_clip(&home.run_dir().join(clips::CLIPS_DIR));
        send_signal(&daemon, signal);
        harness::wait_success(&mut daemon, signal);
        assert!(!clip.exists(), "{signal}: the clip stays");
        assert_eq!(run_files(), [""; 0], "{signal}");
    }
}

/// The shells of a daemon that a signal ends are hung up, not killed: that is when they save their
/// history.
#[cfg(unix)]
#[test]
fn a_signal_that_ends_the_daemon_hangs_its_shells_up() {
    let home = Home::new("hup");
    let saved = home.dir("history");
    home.write_settings(|settings| {
        let mut shell = ferrum_config::Profile::new("shell", "/bin/sh");
        let script = "trap 'echo saved > \"$0\"; exit' HUP; echo READY; while :; do read x; done";
        shell.args = vec!["-c".into(), script.into(), saved.to_string_lossy().into_owned()];
        shell.shell_integration = false;
        settings.shells.profiles = vec![shell];
        settings.shells.default_profile = Some("shell".into());
    });
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let project = client.create_project(&home.dir("data"));
    let session = client.create_session(project);
    client.attach(session, 0);
    client.wait_text(session, "READY", |text| text.contains("READY"));
    send_signal(&daemon, "TERM");
    harness::wait_success(&mut daemon, "TERM");
    let start = std::time::Instant::now();
    while !saved.exists() {
        assert!(start.elapsed() < harness::DEADLINE, "the shell was not hung up");
        std::thread::yield_now();
    }
}

/// The UI saves its clips where the settings it read at its start say. A daemon that runs on with
/// older settings finds them there too, and still where they were before.
#[test]
fn clips_are_removed_where_a_later_ui_saves_them() {
    let home = Home::new("cdir");
    let mut daemon = home.start_daemon();
    drop(home.connect());
    let before = old_clip(&home.run_dir().join(ferrum_platform::clips::CLIPS_DIR));
    let moved = home.run_dir().join("moved");
    let after = old_clip(&moved);
    home.write_settings(|settings| settings.terminal.clips_dir = Some(moved.clone()));
    let _client = home.connect(); // the UI, started again
    wait_removed(&after);
    wait_removed(&before);
    kill(&mut daemon);
}
