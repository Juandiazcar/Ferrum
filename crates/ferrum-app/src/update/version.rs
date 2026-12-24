//! Versions of Ferrum and their order (`docs/06` §7).

use std::fmt;
use std::str::FromStr;

/// Longest version text read. Reason: `999.999.999-alpha.999` fits.
const MAX_CHARS: usize = 32;

/// How finished a version is; the order is the one of `SemVer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Alpha(u32),
    Beta(u32),
    Rc(u32),
    Release,
}

/// `MAJOR.MINOR.PATCH`, or that with `-alpha.N`, `-beta.N` or `-rc.N`: the versions Ferrum
/// releases. Any other text is refused, so a version is safe to show and to put in a URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    numbers: [u32; 3],
    stage: Stage,
}

impl Version {
    /// The version of this build.
    pub fn current() -> Option<Self> {
        env!("CARGO_PKG_VERSION").parse().ok()
    }

    /// Whether it is offered on the beta channel only.
    pub fn is_prerelease(self) -> bool {
        self.stage != Stage::Release
    }
}

/// The text is no version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a version of Ferrum")]
pub struct NotAVersion;

/// A number without a sign or leading zeros.
fn number(text: &str) -> Result<u32, NotAVersion> {
    let is_plain = text.bytes().all(|byte| byte.is_ascii_digit());
    if !is_plain || (text.len() > 1 && text.starts_with('0')) {
        return Err(NotAVersion);
    }
    text.parse().map_err(|_| NotAVersion)
}

impl FromStr for Version {
    type Err = NotAVersion;

    fn from_str(text: &str) -> Result<Self, NotAVersion> {
        if text.len() > MAX_CHARS {
            return Err(NotAVersion);
        }
        let (numbers, stage) = match text.split_once('-') {
            None => (text, Stage::Release),
            Some((numbers, stage)) => match stage.split_once('.') {
                Some(("alpha", n)) => (numbers, Stage::Alpha(number(n)?)),
                Some(("beta", n)) => (numbers, Stage::Beta(number(n)?)),
                Some(("rc", n)) => (numbers, Stage::Rc(number(n)?)),
                _ => return Err(NotAVersion),
            },
        };
        let mut parts = numbers.split('.');
        let mut next = || number(parts.next().ok_or(NotAVersion)?);
        let numbers = [next()?, next()?, next()?];
        if parts.next().is_some() {
            return Err(NotAVersion);
        }
        Ok(Self { numbers, stage })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.numbers;
        write!(f, "{major}.{minor}.{patch}")?;
        match self.stage {
            Stage::Alpha(n) => write!(f, "-alpha.{n}"),
            Stage::Beta(n) => write!(f, "-beta.{n}"),
            Stage::Rc(n) => write!(f, "-rc.{n}"),
            Stage::Release => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_ordered_as_they_are_released() {
        let order = [
            "0.9.9",
            "0.10.0-alpha.2",
            "0.10.0-beta.1",
            "0.10.0-rc.2",
            "0.10.0-rc.10",
            "0.10.0",
            "0.10.1",
            "1.0.0-rc.1",
            "1.0.0",
        ];
        let versions = order.map(|text| text.parse::<Version>().unwrap());
        assert!(versions.is_sorted_by(|a, b| a < b));
        assert_eq!(versions.map(|version| version.to_string()), order);
        assert!(versions[7].is_prerelease() && !versions[8].is_prerelease());
    }

    #[test]
    fn anything_else_is_refused() {
        let long = format!("1.0.{}", "1".repeat(40));
        let texts = [
            "",
            "1",
            "1.0",
            "1.0.0.0",
            "v1.0.0",
            "1.0.0-",
            "1.0.0-rc",
            "1.0.0-rc.",
            "1.0.0-dev.1",
            "01.0.0",
            "1.0.+1",
            "1.0.-1",
            "1.0.0/..",
            "1.0.0 ",
            "1.0.4294967296",
            "1.0.0-rc.1.2",
            &long,
        ];
        for text in texts {
            assert_eq!(text.parse::<Version>(), Err(NotAVersion), "{text}");
        }
    }

    #[test]
    fn this_build_has_a_version() {
        assert!(Version::current().is_some());
    }
}
