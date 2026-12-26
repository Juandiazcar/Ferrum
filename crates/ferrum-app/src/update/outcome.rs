//! What a check found, as `ferrum-update` prints it and `ferrum` reads it.

use std::fmt;
use std::str::FromStr;
use std::time::{Duration, SystemTime};

use super::error::UpdateError;
use super::version::Version;

/// Why a check gave no answer, as far as the user can do something about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// This build has no update key.
    NoKey,
    /// The server could not be reached, or the connection broke.
    Network,
    /// The server answered with an error or something unexpected.
    Answer,
    /// What came is not what the maintainer signed.
    Untrusted,
    /// It is what the maintainer signed, and this version cannot use it.
    Unusable,
    /// The new version does not run on this computer.
    DoesNotRun,
    /// A file could not be written.
    Disk,
    /// The new version was staged, and a start could not put it in place.
    NotPlaced,
    /// The check was stopped before its end.
    Interrupted,
}

/// What a check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Another Ferrum is checking.
    Busy,
    /// The last check was of the other channel, and the next one is not possible yet.
    OtherChannel,
    /// There is no newer version.
    Current,
    /// This version is staged; the next start uses it.
    Ready(Version),
    /// This version exists, and something else than Ferrum installs it here.
    Available(Version),
    /// There is no answer.
    Failed(Problem),
}

impl From<&UpdateError> for Outcome {
    fn from(error: &UpdateError) -> Self {
        Self::Failed(match error {
            UpdateError::Busy | UpdateError::InUse => return Self::Busy,
            UpdateError::NoKey => Problem::NoKey,
            UpdateError::Network => Problem::Network,
            UpdateError::Missing
            | UpdateError::Status(_)
            | UpdateError::Address
            | UpdateError::Redirects => Problem::Answer,
            UpdateError::Manifest | UpdateError::Archive | UpdateError::Unpacked => {
                Problem::Unusable
            }
            UpdateError::DoesNotRun => Problem::DoesNotRun,
            UpdateError::Io(_) => Problem::Disk,
            _ => Problem::Untrusted,
        })
    }
}

/// The problems and their words.
const PROBLEMS: [(Problem, &str); 9] = [
    (Problem::NoKey, "no-key"),
    (Problem::Network, "network"),
    (Problem::Answer, "answer"),
    (Problem::Untrusted, "untrusted"),
    (Problem::Unusable, "unusable"),
    (Problem::DoesNotRun, "does-not-run"),
    (Problem::Disk, "disk"),
    (Problem::NotPlaced, "not-placed"),
    (Problem::Interrupted, "interrupted"),
];

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("busy"),
            Self::OtherChannel => f.write_str("other-channel"),
            Self::Current => f.write_str("current"),
            Self::Ready(version) => write!(f, "ready {version}"),
            Self::Available(version) => write!(f, "available {version}"),
            Self::Failed(problem) => {
                let word = PROBLEMS.iter().find(|(known, _)| known == problem);
                write!(f, "failed {}", word.map_or("", |(_, word)| word))
            }
        }
    }
}

/// The text is no outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not the outcome of a check")]
pub struct NotAnOutcome;

impl FromStr for Outcome {
    type Err = NotAnOutcome;

    fn from_str(text: &str) -> Result<Self, NotAnOutcome> {
        let version = |text: &str| text.parse().map_err(|_| NotAnOutcome);
        match text.split_once(' ').unwrap_or((text, "")) {
            ("busy", "") => Ok(Self::Busy),
            ("other-channel", "") => Ok(Self::OtherChannel),
            ("current", "") => Ok(Self::Current),
            ("ready", text) => version(text).map(Self::Ready),
            ("available", text) => version(text).map(Self::Available),
            ("failed", word) => {
                let problem = PROBLEMS.iter().find(|(_, known)| *known == word);
                problem.map(|(problem, _)| Self::Failed(*problem)).ok_or(NotAnOutcome)
            }
            _ => Err(NotAnOutcome),
        }
    }
}

/// The answer of a check: what it found, or the last one when that was less than a day ago, and
/// when the next one is possible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// What was found.
    pub outcome: Outcome,
    /// When the next check is possible.
    pub next: SystemTime,
}

impl fmt::Display for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let next = self.next.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        write!(f, "{} {}", next.as_secs(), self.outcome)
    }
}

impl FromStr for Answer {
    type Err = NotAnOutcome;

    fn from_str(text: &str) -> Result<Self, NotAnOutcome> {
        let (seconds, outcome) = text.split_once(' ').ok_or(NotAnOutcome)?;
        let since = Duration::from_secs(seconds.parse().map_err(|_| NotAnOutcome)?);
        let next = SystemTime::UNIX_EPOCH.checked_add(since).ok_or(NotAnOutcome)?;
        Ok(Self { outcome: outcome.parse()?, next })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_is_told_as_what_it_is() {
        for (error, problem) in [
            (UpdateError::NoKey, Problem::NoKey),
            (UpdateError::Network, Problem::Network),
            (UpdateError::Missing, Problem::Answer),
            (UpdateError::Status(500), Problem::Answer),
            (UpdateError::Address, Problem::Answer),
            (UpdateError::Redirects, Problem::Answer),
            (UpdateError::Signature, Problem::Untrusted),
            (UpdateError::Hash, Problem::Untrusted),
            (UpdateError::TooLarge, Problem::Untrusted),
            (UpdateError::Manifest, Problem::Unusable),
            (UpdateError::Archive, Problem::Unusable),
            (UpdateError::Unpacked, Problem::Unusable),
            (UpdateError::DoesNotRun, Problem::DoesNotRun),
            (UpdateError::Io(std::io::ErrorKind::StorageFull.into()), Problem::Disk),
        ] {
            assert_eq!(Outcome::from(&error), Outcome::Failed(problem), "{error}");
        }
        assert_eq!(Outcome::from(&UpdateError::Busy), Outcome::Busy);
    }

    #[test]
    fn outcomes_come_back_as_they_were() {
        let version = "1.2.3-rc.1".parse().unwrap();
        let mut all = vec![
            Outcome::Busy,
            Outcome::OtherChannel,
            Outcome::Current,
            Outcome::Ready(version),
            Outcome::Available(version),
        ];
        all.extend(PROBLEMS.map(|(problem, _)| Outcome::Failed(problem)));
        for outcome in all {
            assert_eq!(outcome.to_string().parse(), Ok(outcome));
            let next = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
            let answer = Answer { outcome, next };
            assert_eq!(answer.to_string().parse(), Ok(answer));
        }
        for text in ["", "current", "x current", "18446744073709551616 current", "1 x"] {
            assert_eq!(text.parse::<Answer>(), Err(NotAnOutcome), "{text}");
        }
        for text in ["", "ready", "ready x", "failed", "current 1.0.0", "other"] {
            assert_eq!(text.parse::<Outcome>(), Err(NotAnOutcome), "{text}");
        }
    }
}
