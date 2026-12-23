//! What a version is called.

use std::fmt;
use std::str::FromStr;

/// `X.Y.Z`, or a rehearsal `X.Y.Z-rc.N`, with or without its `v`.
///
/// Parsed rather than kept as text because it becomes a directory's name: what
/// does not parse never reaches a path, so `version remove ../..` is a usage
/// error and not a deletion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Release {
    core: [u64; 3],
    rc: Option<u64>,
}

impl Release {
    pub fn is_rehearsal(&self) -> bool {
        self.rc.is_some()
    }

    /// The version the program itself was built as: a rehearsal's is the
    /// version it rehearses.
    pub fn built_as(&self) -> String {
        let [major, minor, patch] = self.core;
        format!("{major}.{minor}.{patch}")
    }

    /// A rehearsal comes before the release it rehearses.
    fn key(&self) -> ([u64; 3], bool, u64) {
        (self.core, self.rc.is_none(), self.rc.unwrap_or(0))
    }
}

impl Ord for Release {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key().cmp(&other.key())
    }
}

impl PartialOrd for Release {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// The tag, which is the directory's name too: `v0.8.0-rc.1`.
impl fmt::Display for Release {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}", self.built_as())?;
        match self.rc {
            Some(n) => write!(f, "-rc.{n}"),
            None => Ok(()),
        }
    }
}

impl FromStr for Release {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let parsed = || {
            let text = text.strip_prefix('v').unwrap_or(text);
            let (core, rc) = match text.split_once("-rc.") {
                Some((core, n)) => (core, Some(number(n)?)),
                None => (text, None),
            };
            let mut parts = core.split('.').map(number);
            let core = [parts.next()??, parts.next()??, parts.next()??];
            parts.next().is_none().then_some(Self { core, rc })
        };
        parsed().ok_or_else(|| format!("`{text}` is not a version: 0.8.0 or 0.8.0-rc.1"))
    }
}

/// Digits only: `u64::from_str` would take a `+`.
fn number(text: &str) -> Option<u64> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())?
}

/// What a command is asked for: one version, or whichever is the newest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wanted {
    Latest,
    Exact(Release),
}

impl FromStr for Wanted {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "latest" => Ok(Self::Latest),
            _ => text
                .parse()
                .map(Self::Exact)
                .map_err(|err| format!("{err}, or latest")),
        }
    }
}

impl fmt::Display for Wanted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Latest => f.write_str("the latest version"),
            Self::Exact(release) => release.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(text: &str) -> Release {
        text.parse().expect("a version")
    }

    #[test]
    fn a_version_reads_with_or_without_its_v() {
        assert_eq!(release("0.8.0"), release("v0.8.0"));
        assert_eq!(release("0.8.0-rc.2").to_string(), "v0.8.0-rc.2");
        assert_eq!(release("0.8.0-rc.2").built_as(), "0.8.0");
    }

    #[test]
    fn what_is_not_a_version_never_becomes_a_path() {
        for text in [
            "",
            "v",
            "0.8",
            "0.8.0.1",
            "0.8.x",
            "0.8.+1",
            "0..1",
            "../..",
            "0.8.0/..",
            "0.8.0-rc.",
            "0.8.0-beta",
            "vv0.8.0",
        ] {
            assert!(text.parse::<Release>().is_err(), "{text:?} was taken");
        }
    }

    #[test]
    fn versions_order_by_number_and_a_rehearsal_precedes_its_release() {
        let mut all: Vec<_> = ["0.10.0", "0.9.0", "0.10.0-rc.10", "0.10.0-rc.2"]
            .map(release)
            .to_vec();
        all.sort();
        assert_eq!(
            all.iter().map(Release::to_string).collect::<Vec<_>>(),
            ["v0.9.0", "v0.10.0-rc.2", "v0.10.0-rc.10", "v0.10.0"]
        );
    }
}
