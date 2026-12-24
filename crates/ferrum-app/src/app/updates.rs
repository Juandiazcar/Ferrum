//! Checks for updates (`FR-DIST-002`): `ferrum-update`, a helper process, makes them. An automatic
//! one is due once a day; it is started when a window gets the keyboard, so nothing waits for the
//! hour and an idle Ferrum does nothing (`NFR-PERF-06`).

use std::time::SystemTime;

use ferrum_app::update::{CHECK_EVERY, Outcome, Problem, Version, When, keys};
use ferrum_ui::Notice;
use ferrum_ui::edit::settings::{SettingsNews, UpdateNews};

use super::App;
use crate::Update;
use crate::pick::{Check, Picked, Task};

/// The checks of this run.
#[derive(Debug)]
pub(super) struct Updates {
    /// When the next automatic one is; `None` in a build without a key, which makes none.
    next: Option<SystemTime>,
    /// The one under way.
    running: Option<Running>,
    /// How the update went that this start comes from, until the user is told.
    came_from: Option<Update>,
}

#[derive(Debug, Clone, Copy)]
struct Running {
    token: u64,
    /// The user waits for the answer.
    is_asked: bool,
}

impl Updates {
    pub(super) fn new(next: SystemTime, came_from: Option<Update>) -> Self {
        Self::with_keys(&keys(), next, came_from)
    }

    /// [`Self::new`] in a build with `keys`.
    pub(super) fn with_keys(keys: &[&str], next: SystemTime, came_from: Option<Update>) -> Self {
        Self { next: (!keys.is_empty()).then_some(next), running: None, came_from }
    }
}

impl App {
    /// Starts the automatic check when it is due and wanted.
    pub(super) fn check_when_due(&mut self) {
        let now = SystemTime::now();
        let is_due = self.updates.next.is_some_and(|next| next <= now);
        if is_due && self.settings.updates.check_automatically && self.updates.running.is_none() {
            self.updates.next = now.checked_add(CHECK_EVERY);
            self.start_check(When::Due);
        }
    }

    /// *Check now*.
    pub(super) fn check_for_updates(&mut self) {
        self.settings_news(&SettingsNews::Update(UpdateNews::Checking));
        match &mut self.updates.running {
            Some(running) => running.is_asked = true,
            None => self.start_check(When::Now),
        }
    }

    fn start_check(&mut self, when: When) {
        let token = self.next_id();
        self.updates.running = Some(Running { token, is_asked: when == When::Now });
        let (channel, state) = (self.settings.updates.channel, self.places.state.clone());
        self.ipc.start_helper(token, Task::Update(Check { channel, when, state }));
    }

    /// The helper of `token` answered; `false` when it is not the updater.
    pub(super) fn update_answered(&mut self, token: u64, picked: &Picked) -> bool {
        let Some(running) = self.updates.running.take_if(|running| running.token == token) else {
            return false;
        };
        let news = match picked {
            Picked::Update(outcome) => news_of(*outcome),
            _ => UpdateNews::NotStored,
        };
        if matches!(news, UpdateNews::Ready(_) | UpdateNews::Available(_)) && !running.is_asked {
            self.notify(&Notice::Update(news.clone()));
        }
        if let Picked::Update(Outcome::Failed(problem)) = picked {
            tracing::warn!(?problem, "the check for updates failed");
        }
        // The page says it too when it is open, but for a check that did not happen.
        if running.is_asked || news != UpdateNews::Busy {
            self.settings_news(&SettingsNews::Update(news));
        }
        true
    }

    /// Tells once how the update went that this start comes from.
    pub(super) fn tell_updated(&mut self) {
        let notice = match self.updates.came_from.take() {
            Some(Update::Done) => Notice::Updated(env!("CARGO_PKG_VERSION").to_owned()),
            Some(Update::Failed) => Notice::NotUpdated,
            Some(Update::Waits) | None => return,
        };
        self.notify(&notice);
    }
}

fn news_of(outcome: Outcome) -> UpdateNews {
    let text = |version: Version| version.to_string();
    match outcome {
        Outcome::NotDue => UpdateNews::Busy,
        Outcome::Current => UpdateNews::Current,
        Outcome::Ready(version) => UpdateNews::Ready(text(version)),
        Outcome::Available(version) => UpdateNews::Available(text(version)),
        Outcome::Failed(Problem::NoKey) => UpdateNews::NoKey,
        Outcome::Failed(Problem::Network) => UpdateNews::Unreachable,
        Outcome::Failed(Problem::Untrusted) => UpdateNews::Untrusted,
        Outcome::Failed(Problem::DoesNotRun) => UpdateNews::DoesNotRun,
        Outcome::Failed(Problem::Disk) => UpdateNews::NotStored,
    }
}

#[cfg(test)]
impl Updates {
    /// The checks of a build with a key, the next one at `next`.
    pub(super) fn due_at(next: SystemTime) -> Self {
        Self::with_keys(&["a key"], next, None)
    }

    /// The token of the check under way.
    pub(super) fn token(&self) -> Option<u64> {
        self.running.map(|running| running.token)
    }
}
