//! The order in which clients learn of changes announced in one loop turn.

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ferrum_proto::{NONCE_LEN, decode_message, split_frame};
use ferrum_testkit::temp::TempDir;

use super::*;
use crate::client::{Client, Phase};
use crate::{ClipSweep, DaemonConfig, Ports, SpillFactory, SystemClock};

/// A connection that takes every byte.
struct Sink(Arc<Mutex<Vec<u8>>>);

impl mio::event::Source for Sink {
    fn register(&mut self, _: &mio::Registry, _: mio::Token, _: mio::Interest) -> io::Result<()> {
        Ok(())
    }
    fn reregister(&mut self, _: &mio::Registry, _: mio::Token, _: mio::Interest) -> io::Result<()> {
        Ok(())
    }
    fn deregister(&mut self, _: &mio::Registry) -> io::Result<()> {
        Ok(())
    }
}

impl Read for Sink {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::WouldBlock.into())
    }
}

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl ferrum_platform::ipc::Connection for Sink {
    fn is_peer_owner(&mut self) -> io::Result<bool> {
        Ok(true)
    }
}

struct NoSpill;

impl SpillFactory for NoSpill {
    fn create(&self, _: u64, _: u64) -> Option<Box<dyn ferrum_scrollback::SpillStore>> {
        None
    }
}

struct NoClips;

impl ClipSweep for NoClips {
    fn sweep(&self, _: std::time::SystemTime) -> Option<std::time::SystemTime> {
        None
    }
}

/// A daemon without sessions on the directories of `home`.
fn daemon(home: &TempDir) -> Daemon {
    let (data_dir, runtime_dir) = (home.join("data"), home.join("run"));
    std::fs::create_dir(&data_dir).unwrap();
    ferrum_platform::prepare_private_dir(&runtime_dir).unwrap();
    let ports = Ports {
        pty: ferrum_pty::native_backend(),
        exits: ferrum_pty::native_exit_watch().unwrap(),
        listener: ferrum_platform::ipc::listen(&runtime_dir).unwrap(),
        spill: Box::new(NoSpill),
        memory: Box::new(ferrum_platform::memory::SystemMemory),
        clock: Box::new(SystemClock),
        clips: Arc::new(NoClips),
        timer: ferrum_platform::wake_timer::wake_timer().unwrap(),
    };
    let config = DaemonConfig {
        set_aside: Vec::new(),
        settings_file: "none".into(),
        data_dir,
        runtime_dir,
        nonce: [0; NONCE_LEN],
        default_shell: ferrum_platform::default_shell(),
        settings: ferrum_config::Settings::default(),
    };
    Daemon::new(config, ports).unwrap()
}

/// Session events wait on the bus until the end of the turn: a project event announced after
/// them in the same turn must not overtake them (a removed project's sessions are closed first).
#[test]
fn a_project_event_follows_the_session_events_announced_before_it() {
    let home = TempDir::new("d-order").unwrap();
    let mut daemon = daemon(&home);
    let written = Arc::new(Mutex::new(Vec::new()));
    let sink = Box::new(Sink(Arc::clone(&written)));
    let mut client = Client::new(sink, Instant::now(), Arc::clone(&daemon.outputs));
    client.phase = Phase::Ready(ferrum_proto::PROTOCOL_VERSION);
    daemon.clients.insert(0, client);
    let closed =
        DaemonMessage::SessionEvent { session_id: SessionId(1), event: SessionEvent::Closed };
    let project_id = ProjectId(ferrum_project::ProjectId::new_random().0);
    let removed = DaemonMessage::ProjectEvent(ProjectEvent::Removed { project_id });

    daemon.announced(closed.clone());
    daemon.announced(removed.clone());
    daemon.deliver_events();
    daemon.flush_clients();

    let bytes = written.lock().unwrap();
    let mut rest = bytes.as_slice();
    let mut seen = Vec::new();
    while let Some(frame) = split_frame(rest).unwrap() {
        seen.push(decode_message::<DaemonMessage>(frame.payload).unwrap());
        rest = &rest[frame.consumed..];
    }
    assert_eq!(seen, [closed, removed]);
}
