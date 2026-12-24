//! What the updater tells (`FR-DIST-002`).

use super::A;
use crate::edit::settings::UpdateNews;

/// This start put version `{a}` in place.
pub const UPDATED: &str = "Ferrum was updated to {a}.";
/// This start could not.
pub const NOT_UPDATED: &str =
    "The update could not be put in place. This is the version you had; nothing was lost.";

const CHECKING: &str = "Looking for a new version…";
const BUSY: &str = "Another Ferrum is looking for a new version. Try again in a minute.";
const CURRENT: &str = "This is the newest version.";
const READY: &str = "Ferrum {a} is ready. It is used the next time Ferrum starts.";
const AVAILABLE: &str = "Ferrum {a} is available. Update it the way you installed Ferrum.";
const NO_KEY: &str = "This build cannot check updates, so it does not look for any.";
const UNREACHABLE: &str = "The page of releases did not answer. Try again later.";
const UNTRUSTED: &str = "An update was refused: it is not what Ferrum's maintainer signed.";
const DOES_NOT_RUN: &str = "The new version does not run on this computer, so this one stays.";
const NOT_STORED: &str = "The update could not be saved. Is there space on the disk?";

/// What `news` says, and whether it is a problem.
pub(crate) fn update_text(news: &UpdateNews) -> (String, bool) {
    let (text, is_problem) = match news {
        UpdateNews::Ready(version) => return (READY.replace(A, version), false),
        UpdateNews::Available(version) => return (AVAILABLE.replace(A, version), false),
        UpdateNews::Checking => (CHECKING, false),
        UpdateNews::Current => (CURRENT, false),
        UpdateNews::Busy => (BUSY, true),
        UpdateNews::NoKey => (NO_KEY, true),
        UpdateNews::Unreachable => (UNREACHABLE, true),
        UpdateNews::Untrusted => (UNTRUSTED, true),
        UpdateNews::DoesNotRun => (DOES_NOT_RUN, true),
        UpdateNews::NotStored => (NOT_STORED, true),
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
        assert!(update_text(&UpdateNews::Untrusted).1 && !update_text(&UpdateNews::Current).1);
    }
}
