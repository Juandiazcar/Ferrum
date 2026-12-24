//! Checks for updates (`FR-DIST-002`): once a day when wanted, by the helper process.

use std::time::{Duration, Instant, SystemTime};

use ferrum_app::update::{Outcome, When};
use ferrum_config::Channel;
use ferrum_ui::edit::settings::{Act, SettingsRequest};

use super::*;
use crate::app::updates::Updates;
use crate::pick::{Check, Picked, Task};

impl Harness {
    /// The checks started so far (the IPC thread takes them in its own time).
    fn checks(&self, count: usize) -> Vec<Check> {
        let end = Instant::now() + DEADLINE;
        loop {
            let started = self.started.lock().unwrap().clone();
            let check = |(_, task)| if let Task::Update(check) = task { Some(check) } else { None };
            let checks: Vec<Check> = started.into_iter().filter_map(check).collect();
            if checks.len() >= count {
                return checks;
            }
            assert!(Instant::now() < end, "{} of {count} checks", checks.len());
            std::thread::yield_now();
        }
    }
}

#[test]
fn a_check_is_made_once_a_day_and_only_when_wanted() {
    let mut h = harness(PROTOCOL_VERSION.minor);
    let now = SystemTime::now();
    h.app.updates = Updates::with_keys(&[], now, None);
    h.app.check_when_due();
    assert_eq!(h.app.updates.token(), None, "a build without a key");
    h.app.updates = Updates::due_at(now + Duration::from_mins(1));
    h.app.check_when_due();
    assert_eq!(h.app.updates.token(), None, "not due yet");
    h.app.updates = Updates::due_at(now);
    h.app.settings.updates.check_automatically = false;
    h.app.check_when_due();
    assert_eq!(h.app.updates.token(), None, "turned off");
    h.app.settings.updates.check_automatically = true;
    h.app.check_when_due();
    let token = h.app.updates.token().unwrap();
    let state = h.dir.join("state");
    let check = Check { channel: Channel::Stable, when: When::Due, state };
    assert_eq!(h.checks(1), [check]);
    assert!(h.app.update_answered(token, &Picked::Update(Outcome::Current)));
    h.app.check_when_due();
    assert_eq!(h.app.updates.token(), None, "not twice a day");
}

/// *Check now* works also when the automatic check is off, and joins one under way.
#[test]
fn the_user_can_ask_for_a_check() {
    let mut h = harness(PROTOCOL_VERSION.minor);
    h.app.settings.updates.check_automatically = false;
    h.app.settings.updates.channel = Channel::Beta;
    let ask = Action::Settings(SettingsRequest::Open(Act::CheckUpdates));
    assert_eq!(h.app.dispatch(ask.clone()), None);
    let token = h.app.updates.token().unwrap();
    let check = &h.checks(1)[0];
    assert_eq!((check.when, check.channel), (When::Now, Channel::Beta));
    assert_eq!(h.app.dispatch(ask), None);
    assert_eq!(h.app.updates.token(), Some(token), "the same one");
    assert!(!h.app.update_answered(token + 1, &Picked::Failed), "another helper's answer");
    assert!(h.app.update_answered(token, &Picked::Failed));
    assert_eq!(h.app.updates.token(), None);
}
