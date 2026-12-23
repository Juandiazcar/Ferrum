//! The settings read again while the daemon runs (protocol 1.7).

use ferrum_config::{MaxFps, Settings};
use ferrum_proto::{IMAGES_MINOR, SETTINGS_MINOR};

use super::*;
use crate::server::settings::Reload;

impl Rig {
    fn write_settings(&self, text: &str) {
        std::fs::write(self.dir.join("settings.toml"), text).unwrap();
    }

    fn reload(&mut self, client: &TestClient) {
        self.send(client, &ClientMessage::ReloadSettings);
        self.daemon.serve_clients();
    }

    fn settled(&mut self) {
        self.until("the settings", |rig| rig.daemon.reload == Reload::Idle);
    }
}

const FPS_30: &str = "schema_version = 1\n[performance]\nmax_fps = \"30\"\n";

/// `docs/09` §8, "changes apply live", for the settings the daemon uses.
#[test]
fn changed_settings_are_adopted_without_a_restart() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.write_settings(FPS_30);
    rig.reload(&client);
    rig.settled();
    assert_eq!(rig.daemon.config.settings.performance.max_fps, MaxFps::Fps30);
    assert!(rig.daemon.sessions.contains_key(&session), "what runs goes on");
}

/// A program that prints nothing still shows the cursor the user chose.
#[test]
fn a_quiet_session_shows_the_new_cursor() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let _session = rig.session(&mut client);
    rig.write_settings("schema_version = 1\n[appearance]\ncursor_style = \"bar\"\n");
    rig.reload(&client);
    rig.wait(
        &mut client,
        "a bar",
        |m| matches!(m, DaemonMessage::Damage(d) if d.cursor.shape == ferrum_proto::CursorShape::Bar),
    );
}

#[test]
fn an_unusable_or_missing_file_leaves_the_settings_in_force() {
    let mut rig = Rig::new();
    let client = rig.connect(PROTOCOL_VERSION);
    rig.write_settings(FPS_30);
    rig.reload(&client);
    rig.settled();
    let before = rig.daemon.config.settings.clone();
    for text in ["schema_version = 1\n[performance]\nmax_fps = \"fast\"\n", "not toml ["] {
        rig.write_settings(text);
        rig.reload(&client);
        rig.settled();
        assert_eq!(rig.daemon.config.settings, before, "{text}");
    }
    let _missing = std::fs::remove_file(rig.dir.join("settings.toml"));
    rig.reload(&client);
    rig.settled();
    assert_eq!(rig.daemon.config.settings, before);
}

/// `docs/10` §2: a client that asks all the time queues nothing, and the last file still counts.
#[test]
fn many_requests_wait_as_one_read() {
    let mut rig = Rig::new();
    let client = rig.connect(PROTOCOL_VERSION);
    rig.write_settings("schema_version = 1\n");
    for _ in 0..50 {
        rig.daemon.reload_settings(client.id);
    }
    assert_eq!(rig.daemon.reload, Reload::ReadingThenAgain);
    rig.write_settings(FPS_30);
    rig.settled();
    assert_eq!(rig.daemon.config.settings.performance.max_fps, MaxFps::Fps30);
}

#[test]
fn a_client_that_negotiated_less_changes_nothing() {
    let mut rig = Rig::new();
    let version = ProtocolVersion { minor: IMAGES_MINOR, ..PROTOCOL_VERSION };
    assert!(version.minor < SETTINGS_MINOR);
    let client = rig.connect(version);
    rig.write_settings(FPS_30);
    rig.reload(&client);
    assert_eq!(rig.daemon.reload, Reload::Idle);
    assert_eq!(rig.daemon.config.settings, Settings::default());
}
