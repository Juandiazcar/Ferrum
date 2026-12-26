//! The order in which clients learn of changes announced in one loop turn.

use std::io::{self, Read, Write};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ferrum_proto::{NONCE_LEN, decode_message, split_frame};
use ferrum_testkit::temp::TempDir;

use super::*;
use crate::client::{Client, Phase};
use crate::worker::Done;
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

/// `daemon` with a client; what the client is sent goes to the bytes returned.
fn with_client(daemon: &mut Daemon) -> Arc<Mutex<Vec<u8>>> {
    let written = Arc::new(Mutex::new(Vec::new()));
    let sink = Box::new(Sink(Arc::clone(&written)));
    let mut client = Client::new(sink, Instant::now(), Arc::clone(&daemon.outputs));
    client.phase = Phase::Ready(ferrum_proto::PROTOCOL_VERSION);
    daemon.clients.insert(0, client);
    written
}

/// The messages in `written`.
fn messages(written: &Mutex<Vec<u8>>) -> Vec<DaemonMessage> {
    let bytes = written.lock().unwrap();
    let mut rest = bytes.as_slice();
    let mut seen = Vec::new();
    while let Some(frame) = split_frame(rest).unwrap() {
        seen.push(decode_message::<DaemonMessage>(frame.payload).unwrap());
        rest = &rest[frame.consumed..];
    }
    seen
}

/// Session events wait on the bus until the end of the turn: what the worker finished after them
/// in the same turn must not overtake them (a removed project's sessions are closed first), nor
/// the answer to a request that came before it (an import is answered before a removal that
/// waited for it).
#[test]
fn a_client_learns_in_the_order_the_worker_finished() {
    let home = TempDir::new("d-order").unwrap();
    let mut daemon = daemon(&home);
    let written = with_client(&mut daemon);
    let closed =
        DaemonMessage::SessionEvent { session_id: SessionId(1), event: SessionEvent::Closed };
    let result = ferrum_proto::TransferResult::Done;
    let answer = DaemonMessage::Transferred { request: 1, result };
    let project_id = ProjectId(ferrum_project::ProjectId::new_random().0);
    let removed = DaemonMessage::ProjectEvent(ProjectEvent::Removed { project_id });
    let (results, done) = sync_channel(3);
    results.send(Done::Announced(Box::new(closed.clone()))).unwrap();
    results.send(Done::Replied { client: 0, message: Box::new(answer.clone()) }).unwrap();
    results.send(Done::Announced(Box::new(removed.clone()))).unwrap();
    let real = std::mem::replace(&mut daemon.worker.done, done);

    daemon.drain_worker();
    daemon.worker.done = real;
    daemon.deliver_events();
    daemon.deliver_replies();
    daemon.flush_clients();

    assert_eq!(messages(&written), [closed, answer, removed]);
}
