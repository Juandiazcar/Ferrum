//! Where a session works: the shell's report first, then the system's (`docs/11` §2).

use std::path::PathBuf;

use ferrum_pty::{
    ExitSource, ExitStatus, PtyBackend, PtyChild, PtyError, PtyKiller, PtySession, SpawnSpec,
};

use super::*;
use crate::echo_pty::EchoBackend;

/// The echo PTY, on a system that says where its programs work.
#[derive(Clone, Default)]
pub(super) struct SystemCwd(Arc<Mutex<Option<PathBuf>>>);

impl SystemCwd {
    fn set(&self, path: &str) {
        *self.0.lock().unwrap() = Some(path.into());
    }
}

impl PtyBackend for SystemCwd {
    fn spawn(&self, spec: &SpawnSpec) -> Result<PtySession, PtyError> {
        let session = EchoBackend.spawn(spec)?;
        let child = Child { inner: session.child, cwd: self.clone() };
        Ok(PtySession { child: Box::new(child), ..session })
    }
}

struct Child {
    inner: Box<dyn PtyChild>,
    cwd: SystemCwd,
}

impl PtyChild for Child {
    fn pid(&self) -> Option<u32> {
        self.inner.pid()
    }
    fn foreground_cwd(&self) -> Option<PathBuf> {
        self.cwd.0.lock().unwrap().clone()
    }
    fn try_wait(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        self.inner.try_wait()
    }
    fn exit_source(&self) -> ExitSource {
        self.inner.exit_source()
    }
    fn kill(&mut self) -> Result<(), PtyError> {
        self.inner.kill()
    }
    fn killer(&self) -> Box<dyn PtyKiller> {
        self.inner.killer()
    }
    fn close(self: Box<Self>) -> Result<(), PtyError> {
        self.inner.close()
    }
}

/// The directories the client was told, in order.
fn told(client: &TestClient) -> Vec<&str> {
    let uris = client.got.iter().filter_map(|message| match message {
        DaemonMessage::SessionEvent { event: SessionEvent::CwdChanged(uri), .. } => {
            Some(uri.as_str())
        }
        _ => None,
    });
    uris.collect()
}

fn refresh(rig: &mut Rig, client: &mut TestClient, session_id: SessionId) {
    rig.send(client, &ClientMessage::RefreshCwd { session_id });
    rig.turn();
    rig.turn();
    client.receive();
}

#[test]
fn the_system_is_asked_on_attach_focus_and_title_and_only_changes_are_told() {
    let mut rig = Rig::new();
    rig.cwd.set("/w/one");
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    refresh(&mut rig, &mut client, session);
    assert_eq!(told(&client), ["file:///w/one"], "once, though asked twice");
    rig.cwd.set("/w/two");
    refresh(&mut rig, &mut client, session);
    rig.cwd.set("/w/three");
    rig.print(&client, session, "\x1b]2;vim\x07T", "T");
    client.receive();
    assert_eq!(told(&client), ["file:///w/one", "file:///w/two", "file:///w/three"]);
}

/// The path the shell reports is absolute on every system.
#[test]
fn the_report_of_the_shell_wins_and_reaches_a_client_that_comes_later() {
    let mut rig = Rig::new();
    rig.cwd.set("/system");
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.print(&client, session, "\x1b]7;file://h/C:/shell\x07P", "P");
    refresh(&mut rig, &mut client, session);
    assert_eq!(told(&client), ["file:///system", "file://h/C:/shell"]);
    let later = rig.connect(PROTOCOL_VERSION);
    assert_eq!(told(&later), ["file://h/C:/shell"]);
}

/// A report that names no directory of this machine changes nothing.
#[test]
fn a_report_without_a_usable_path_keeps_the_directory() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.print(&client, session, "\x1b]7;file://h/C:/shell\x07P", "P");
    for bad in ["", "http://h/x", "file://h/bad%2", "file://h"] {
        rig.print(&client, session, &format!("\x1b]7;{bad}\x07\r\nQ{}", bad.len()), "Q");
    }
    client.receive();
    assert_eq!(told(&client), ["file://h/C:/shell"]);
}
