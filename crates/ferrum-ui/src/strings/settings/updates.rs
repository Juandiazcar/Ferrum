//! What the updater tells (`FR-DIST-002`).

use std::time::Duration;

use super::A;
use crate::edit::settings::UpdateNews;

/// This start put version `{a}` in place.
pub const UPDATED: &str = "Ferrum was updated to {a}.";
/// This start could not.
pub const NOT_UPDATED: &str =
    "The update could not be put in place. This is the version you had; nothing was lost.";

/// This start could not, and neither undo it.
pub const HALF_UPDATED: &str =
    "The update stopped halfway: close Ferrum and start it again. If this stays, install it again.";
/// Another process has not finished it.
pub const UPDATE_STUCK: &str =
    "An update is taking too long. Close Ferrum and start it again in a few minutes.";

const CHECKING: &str = "Looking for a new version…";
const BUSY: &str = "Another Ferrum is looking for a new version. Try again in a minute.";
const OTHER_CHANNEL: &str = "This channel was not checked yet, but the other one was.";
const INTERRUPTED: &str = "The last check was stopped before its end.";
const CURRENT: &str = "This is the newest version.";
const READY: &str = "Ferrum {a} is ready. It is used the next time Ferrum starts.";
const AVAILABLE: &str = "Ferrum {a} is available. Update it the way you installed Ferrum.";
const NO_KEY: &str = "This build cannot check updates, so it does not look for any.";
const NO_UPDATER: &str =
    "The part of Ferrum that updates it is missing or does not start. Install Ferrum again.";
const UNREACHABLE: &str =
    "The page of releases did not answer. Is this computer connected to the internet?";
const BAD_ANSWER: &str = "The page of releases answered with an error.";
const UNTRUSTED: &str = "An update was refused: it is not what Ferrum's maintainer signed.";
const UNUSABLE: &str =
    "This Ferrum cannot use the package of the new version. Install that version by hand.";
const DOES_NOT_RUN: &str = "The new version does not run on this computer, so this one stays.";
const NOT_STORED: &str =
    "Ferrum could not write to its state folder. Is the disk full, or the folder protected?";
const NOT_PLACED: &str =
    "The new version was downloaded but could not be put in place, so this one stays.";

/// When Ferrum can look again.
const NEXT_HOUR: &str = " The next check is possible within the hour.";
const NEXT_HOURS: &str = " The next check is possible in {a} hours.";

/// What follows the result of a check when the next one is possible after `wait`.
pub(crate) fn next_check(wait: Option<Duration>) -> String {
    match wait.map(|wait| wait.as_secs().div_ceil(3_600)) {
        None => String::new(),
        Some(0 | 1) => NEXT_HOUR.to_owned(),
        Some(hours) => NEXT_HOURS.replace(A, &hours.to_string()),
    }
}

/// What `news` says, and whether it is a problem.
pub(crate) fn update_text(news: &UpdateNews) -> (String, bool) {
    let (text, is_problem) = match news {
        UpdateNews::Ready(version) => return (READY.replace(A, version), false),
        UpdateNews::Available(version) => return (AVAILABLE.replace(A, version), false),
        UpdateNews::Checking => (CHECKING, false),
        UpdateNews::Current => (CURRENT, false),
        UpdateNews::Busy => (BUSY, true),
        UpdateNews::OtherChannel => (OTHER_CHANNEL, false),
        UpdateNews::Interrupted => (INTERRUPTED, true),
        UpdateNews::NoKey => (NO_KEY, true),
        UpdateNews::NoUpdater => (NO_UPDATER, true),
        UpdateNews::Unreachable => (UNREACHABLE, true),
        UpdateNews::BadAnswer => (BAD_ANSWER, true),
        UpdateNews::Untrusted => (UNTRUSTED, true),
        UpdateNews::Unusable => (UNUSABLE, true),
        UpdateNews::DoesNotRun => (DOES_NOT_RUN, true),
        UpdateNews::NotStored => (NOT_STORED, true),
        UpdateNews::NotPlaced => (NOT_PLACED, true),
    };
    (text.to_owned(), is_problem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_named_and_a_problem_is_one() {
        let ready = update_text(&UpdateNews::Ready("1.2.3".into()));
        assert_eq!(
            ready,
            ("Ferrum 1.2.3 is ready. It is used the next time Ferrum starts.".into(), false)
        );
        assert!(update_text(&UpdateNews::Available("1.2.3".into())).0.contains("1.2.3"));
        assert_eq!(next_check(None), "");
        assert!(next_check(Some(Duration::from_secs(3_600))).ends_with("within the hour."));
        assert!(next_check(Some(Duration::from_secs(3_601))).ends_with("in 2 hours."));
        assert!(update_text(&UpdateNews::NoUpdater).0.ends_with("Install Ferrum again."));
        assert!(update_text(&UpdateNews::Untrusted).1 && !update_text(&UpdateNews::Current).1);
    }
}
