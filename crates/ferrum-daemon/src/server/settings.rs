//! The settings changed while the daemon runs (protocol 1.7, `docs/09` §8 "changes apply live"):
//! a client wrote the file and says so; the worker reads it and the daemon adopts it. What runs
//! goes on; limits, frame pace, cursor and images follow at once, profiles and scrollback with
//! the next sessions.

use ferrum_config::Settings;
use ferrum_proto::{SETTINGS_MINOR, SessionId};

use super::Daemon;
use crate::frame::FrameEncoder;
use crate::worker::Job;

/// Reading the settings again. However often a client asks, one read runs and one waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Reload {
    #[default]
    Idle,
    Reading,
    /// The file changed again since the read began.
    ReadingThenAgain,
}

impl Daemon {
    /// A client says that the settings file changed.
    pub(super) fn reload_settings(&mut self, client: u64) {
        if !self.clients.get(&client).is_some_and(|c| c.speaks(SETTINGS_MINOR)) {
            return;
        }
        if self.reload == Reload::Idle {
            self.read_settings();
        } else {
            self.reload = Reload::ReadingThenAgain;
        }
    }

    fn read_settings(&mut self) {
        self.reload = Reload::Reading;
        self.submit(Job::Settings(self.config.settings_file.clone()));
    }

    /// The worker read the file; `None` when it cannot be used: the settings in force stay.
    pub(super) fn settings_read(&mut self, settings: Option<Box<Settings>>) {
        let is_stale = std::mem::take(&mut self.reload) == Reload::ReadingThenAgain;
        if is_stale {
            self.read_settings(); // first: a panic below does not lose it
        }
        if let Some(settings) = settings {
            self.adopt_settings(*settings);
        }
    }

    /// Goes on with `settings`.
    pub(super) fn adopt_settings(&mut self, settings: Settings) {
        self.config.settings = settings;
        self.encoder = FrameEncoder::new(self.config.default_cursor());
        self.resize_image_room();
        let ids: Vec<SessionId> = self.sessions.keys().copied().collect();
        for id in ids {
            self.schedule_frame(id); // the cursor of a quiet session follows too
        }
    }
}
