//! Checks for updates (`FR-DIST-002`): `ferrum-update`, a helper process, makes them, at most one a
//! day, whoever asks. An automatic one is started when a window gets the keyboard, so nothing waits for the
//! hour and an idle Ferrum does nothing (`NFR-PERF-06`).

use std::time::{Duration, SystemTime};

use ferrum_app::update::{Answer, CHECK_EVERY, Outcome, Problem, Version, keys};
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
        let latest = now.checked_add(CHECK_EVERY);
        // Never further away than a day, also when the clock was set back.
        self.updates.next = self.updates.next.min(latest);
        let is_due = self.updates.next.is_some_and(|next| next <= now);
        if is_due && self.settings.updates.check_automatically && self.updates.running.is_none() {
            self.updates.next = latest;
            self.start_check();
        }
    }

    /// *Check now*: the helper makes no second request in a day, and tells the last result then.
    pub(super) fn check_for_updates(&mut self) {
        self.settings_news(&SettingsNews::Update(UpdateNews::Checking, None));
        if self.updates.running.is_none() {
            self.start_check();
        }
        if let Some(running) = &mut self.updates.running {
            running.is_asked = true;
        }
    }

    fn start_check(&mut self) {
        let token = self.next_id();
        self.updates.running = Some(Running { token, is_asked: false });
        let (channel, state) = (self.settings.updates.channel, self.places.state.clone());
        self.ipc.start_helper(token, Task::Update(Check { channel, state }));
    }

    /// The helper of `token` answered; `false` when it is not the updater.
    pub(super) fn update_answered(&mut self, token: u64, picked: &Picked) -> bool {
        let Some(running) = self.updates.running.take_if(|running| running.token == token) else {
            return false;
        };
        if let Picked::Update(answer) = picked {
            self.updates.next = self.updates.next.map(|_| answer.next);
        }
        let (news, wait) = news_after(picked);
        if matches!(news, UpdateNews::Ready(_) | UpdateNews::Available(_)) && !running.is_asked {
            self.notify(&Notice::Update(news.clone()));
        }
        if let Picked::Update(Answer { outcome: Outcome::Failed(problem), .. }) = picked {
            tracing::warn!(?problem, "the check for updates failed");
        }
        // The page says it too when it is open, but for a check that did not happen.
        if running.is_asked || news != UpdateNews::Busy {
            self.settings_news(&SettingsNews::Update(news, wait));
        }
        true
    }

    /// Tells once how the update went that this start comes from.
    pub(super) fn tell_updated(&mut self) {
        if let Some(notice) = self.updates.came_from.take().and_then(notice_of) {
            self.notify(&notice);
        }
    }
}

/// What the user is told after `update`.
fn notice_of(update: Update) -> Option<Notice> {
    match update {
        Update::Done => Some(Notice::Updated(env!("CARGO_PKG_VERSION").to_owned())),
        Update::Failed => Some(Notice::NotUpdated),
        Update::Halfway => Some(Notice::HalfUpdated),
        Update::Stuck => Some(Notice::UpdateStuck),
        Update::Waits => None,
    }
}

/// How long until the next check is possible; `None` when this one did not count.
fn wait_of(answer: &Answer) -> Option<Duration> {
    match answer.outcome {
        Outcome::Busy | Outcome::Failed(Problem::NoKey) => None,
        _ => answer.next.duration_since(SystemTime::now()).ok(),
    }
}

/// What the updater's answer tells the user, and how long until the next check is possible.
fn news_after(picked: &Picked) -> (UpdateNews, Option<Duration>) {
    match picked {
        Picked::Update(answer) => (news_of(answer.outcome), wait_of(answer)),
        Picked::NoUpdater => (UpdateNews::NoUpdater, None),
        // It started and ended without an answer.
        _ => (UpdateNews::Interrupted, None),
    }
}

fn news_of(outcome: Outcome) -> UpdateNews {
    let text = |version: Version| version.to_string();
    match outcome {
        Outcome::Busy => UpdateNews::Busy,
        Outcome::OtherChannel => UpdateNews::OtherChannel,
        Outcome::Current => UpdateNews::Current,
        Outcome::Ready(version) => UpdateNews::Ready(text(version)),
        Outcome::Available(version) => UpdateNews::Available(text(version)),
        Outcome::Failed(Problem::NoKey) => UpdateNews::NoKey,
        Outcome::Failed(Problem::Network) => UpdateNews::Unreachable,
        Outcome::Failed(Problem::Answer) => UpdateNews::BadAnswer,
        Outcome::Failed(Problem::Untrusted) => UpdateNews::Untrusted,
        Outcome::Failed(Problem::Unusable) => UpdateNews::Unusable,
        Outcome::Failed(Problem::DoesNotRun) => UpdateNews::DoesNotRun,
        Outcome::Failed(Problem::Disk) => UpdateNews::NotStored,
        Outcome::Failed(Problem::NotPlaced) => UpdateNews::NotPlaced,
        Outcome::Failed(Problem::Interrupted) => UpdateNews::Interrupted,
    }
}

#[cfg(test)]
impl Updates {
    /// The checks of a build with a key, the next one at `next`.
    pub(super) fn due_at(next: SystemTime) -> Self {
        Self::with_keys(&["a key"], next, None)
    }

    /// When the next automatic check is.
    pub(super) fn next(&self) -> Option<SystemTime> {
        self.next
    }

    /// The token of the check under way.
    pub(super) fn token(&self) -> Option<u64> {
        self.running.map(|running| running.token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Nothing was lost" only where that is so.
    #[test]
    fn the_user_is_told_how_the_update_went() {
        assert_eq!(notice_of(Update::Failed), Some(Notice::NotUpdated));
        assert_eq!(notice_of(Update::Halfway), Some(Notice::HalfUpdated));
        assert_eq!(notice_of(Update::Stuck), Some(Notice::UpdateStuck));
        assert_eq!(notice_of(Update::Waits), None);
    }

    /// Each names its own cause.
    #[test]
    fn the_user_is_told_why_a_check_failed() {
        assert_eq!(news_after(&Picked::NoUpdater), (UpdateNews::NoUpdater, None));
        assert_eq!(news_after(&Picked::Failed), (UpdateNews::Interrupted, None));
        for (problem, news) in [
            (Problem::NoKey, UpdateNews::NoKey),
            (Problem::Network, UpdateNews::Unreachable),
            (Problem::Answer, UpdateNews::BadAnswer),
            (Problem::Untrusted, UpdateNews::Untrusted),
            (Problem::Unusable, UpdateNews::Unusable),
            (Problem::DoesNotRun, UpdateNews::DoesNotRun),
            (Problem::Disk, UpdateNews::NotStored),
            (Problem::NotPlaced, UpdateNews::NotPlaced),
            (Problem::Interrupted, UpdateNews::Interrupted),
        ] {
            assert_eq!(news_of(Outcome::Failed(problem)), news);
        }
    }
}
