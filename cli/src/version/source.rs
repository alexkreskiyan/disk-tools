//! Where releases are read from: the set CI publishes into (`ci/publish.sh`).
//!
//! | Path | What |
//! |---|---|
//! | `index.json` | every published version, and `latest` |
//! | `disk-tools/v<version>/SHA256SUMS` | the archives of a version |
//! | `disk-tools/v<version>/disk-tools-v<version>-<target>.tar.gz` | one target's program; `.zip` on Windows |
//!
//! **Downloads go through the system's `curl` and `tar`**, not an HTTP client of
//! our own: macOS and Windows 10 ship both, the installers need them anyway,
//! and a TLS stack would bring the C code `core/Cargo.toml` keeps out.

use super::name::Release;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const DEFAULT_BASE: &str =
    "https://packages.kreskiyan.com/api/v1/repositories/generic-releases-disk-tools/download";

/// The program's file name, in an archive and in a version's directory.
pub const PROGRAM: &str = if cfg!(windows) {
    "disk-tools.exe"
} else {
    "disk-tools"
};

pub struct Source {
    base: String,
    target: String,
}

/// `index.json`. Unknown keys are read past: a newer writer may say more.
#[derive(Deserialize, Default)]
pub struct Index {
    latest: Option<String>,
    #[serde(default)]
    releases: Vec<Published>,
    #[serde(default)]
    prereleases: Vec<Published>,
}

#[derive(Deserialize)]
struct Published {
    version: String,
}

impl Index {
    pub fn latest(&self) -> Result<Release, String> {
        self.latest
            .as_deref()
            .ok_or("no release is published yet; a rehearsal is installed by its name")?
            .parse()
    }

    /// Every version of both channels this program can name.
    pub fn published(&self) -> impl Iterator<Item = Release> {
        self.releases
            .iter()
            .chain(&self.prereleases)
            .filter_map(|published| published.version.parse().ok())
    }
}

impl Source {
    /// `DISK_TOOLS_RELEASES` and `DISK_TOOLS_TARGET`, the installers' own
    /// variables; without them the studio's set and the target this was built for.
    pub fn new(base: Option<String>, target: Option<String>) -> Self {
        Self {
            base: base.unwrap_or_else(|| DEFAULT_BASE.into()),
            target: target.unwrap_or_else(built_for),
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn index(&self) -> Result<Index, String> {
        let work = temporary()?;
        let result = self
            .fetch("index.json", &work.join("index.json"))
            .and_then(|()| fs::read(work.join("index.json")).map_err(|err| err.to_string()))
            .and_then(|bytes| {
                serde_json::from_slice(&bytes).map_err(|err| format!("index.json: {err}"))
            });
        let _ = fs::remove_dir_all(&work);
        result
    }

    /// The program of `release` into `stage`, an empty directory of the caller's.
    ///
    /// The archive is held to its SHA-256 before anything reads it. That guards
    /// against a damaged download, not a substituted one: the sums come from
    /// the same place.
    pub fn download(&self, release: Release, stage: &Path) -> Result<(), String> {
        let folder = format!("disk-tools/{release}");
        let extension = if self.target.contains("-windows-") {
            "zip"
        } else {
            "tar.gz"
        };
        let archive = format!("disk-tools-{release}-{}.{extension}", self.target);

        let sums = stage.join("SHA256SUMS");
        self.fetch(&format!("{folder}/SHA256SUMS"), &sums)?;
        let sums_text = fs::read_to_string(&sums).map_err(|err| err.to_string())?;
        let want = sum_of(&sums_text, &archive)
            .ok_or_else(|| format!("{release} has no package for {}", self.target))?;

        let packed = stage.join(&archive);
        self.fetch(&format!("{folder}/{archive}"), &packed)?;
        if !sha256(&packed)
            .map_err(|err| err.to_string())?
            .eq_ignore_ascii_case(want)
        {
            return Err(format!(
                "{archive} does not match its SHA-256 in SHA256SUMS: a damaged download"
            ));
        }

        // By name, so nothing else an archive might hold is written.
        let status = Command::new(tar())
            .arg("-xf")
            .arg(&packed)
            .arg("-C")
            .arg(stage)
            .arg(PROGRAM)
            .status()
            .map_err(|err| format!("cannot run tar: {err}"))?;
        if !status.success() {
            return Err(format!("could not unpack {archive}"));
        }
        for done in [&packed, &sums] {
            fs::remove_file(done).map_err(|err| err.to_string())?;
        }
        Ok(())
    }

    /// One file of the set. A busy or failing server is asked again, 5, 10, 20
    /// and 40 seconds apart: the set limits anonymous requests.
    fn fetch(&self, path: &str, into: &Path) -> Result<(), String> {
        let url = format!("{}/{path}", self.base.trim_end_matches('/'));
        let mut waits = [5, 10, 20, 40].into_iter();
        loop {
            let output = Command::new("curl")
                .args([
                    "-sSL",
                    "--connect-timeout",
                    "10",
                    "-w",
                    "%{http_code}",
                    "-o",
                ])
                .arg(into)
                .arg("--")
                .arg(&url)
                .output()
                .map_err(|err| format!("cannot run curl: {err}"))?;
            let answer = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            match outcome(output.status.code(), &answer) {
                Outcome::Found => return Ok(()),
                Outcome::Refused => return Err(format!("{url} answered {answer}")),
                Outcome::Again => match waits.next() {
                    Some(wait) => {
                        eprintln!("disk-tools: {url} did not answer, asking again in {wait} s");
                        std::thread::sleep(Duration::from_secs(wait));
                    }
                    None => return Err(format!("{url} did not answer after five tries")),
                },
                Outcome::Failed => {
                    let said = String::from_utf8_lossy(&output.stderr);
                    return Err(format!("{url}: {}", said.trim()));
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Found,
    Refused,
    Again,
    Failed,
}

/// What curl's exit code and the server's answer come to.
fn outcome(code: Option<i32>, answer: &str) -> Outcome {
    match (code, answer) {
        (_, "429" | "500" | "502" | "503" | "504") => Outcome::Again,
        // Not resolved, not connected, timed out, a broken handshake or answer.
        (Some(6 | 7 | 28 | 35 | 52 | 56), _) => Outcome::Again,
        // A `file://` base, an offline copy of the set, answers no status.
        (Some(0), "000") => Outcome::Found,
        (Some(0), answer) if answer.starts_with('2') => Outcome::Found,
        (Some(0), _) => Outcome::Refused,
        _ => Outcome::Failed,
    }
}

/// `<hash>  <file>`, the hash of the one named.
fn sum_of<'a>(sums: &'a str, file: &str) -> Option<&'a str> {
    sums.lines()
        .filter_map(|line| line.split_once(char::is_whitespace))
        .find(|(_, name)| name.trim_start().trim_start_matches('*') == file)
        .map(|(hash, _)| hash)
}

fn sha256(path: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// The release's name for this build. Windows releases are the `-gnu` ones
/// whatever this was compiled with, and Linux ones the glibc ones.
fn built_for() -> String {
    let arch = std::env::consts::ARCH;
    if cfg!(target_os = "macos") {
        format!("{arch}-apple-darwin")
    } else if cfg!(windows) && arch == "aarch64" {
        "aarch64-pc-windows-gnullvm".into()
    } else if cfg!(windows) {
        format!("{arch}-pc-windows-gnu")
    } else {
        format!("{arch}-unknown-linux-gnu")
    }
}

/// Windows' own `tar`, which reads a zip. Git Bash puts GNU tar first on PATH,
/// and that one does not.
fn tar() -> PathBuf {
    match std::env::var_os("SystemRoot").filter(|_| cfg!(windows)) {
        Some(root) => PathBuf::from(root).join("System32").join("tar.exe"),
        None => "tar".into(),
    }
}

/// A directory of this process's own; `create_dir` refuses one already there.
fn temporary() -> Result<PathBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let dir = std::env::temp_dir().join(format!("disk-tools-{}-{nanos}", std::process::id()));
    fs::create_dir(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_server_is_asked_again_and_a_missing_file_is_not() {
        assert_eq!(outcome(Some(0), "200"), Outcome::Found);
        assert_eq!(outcome(Some(0), "000"), Outcome::Found);
        assert_eq!(outcome(Some(0), "404"), Outcome::Refused);
        assert_eq!(outcome(Some(0), "401"), Outcome::Refused);
        assert_eq!(outcome(Some(0), "429"), Outcome::Again);
        assert_eq!(outcome(Some(7), "000"), Outcome::Again);
        assert_eq!(outcome(Some(37), "000"), Outcome::Failed);
        assert_eq!(outcome(None, ""), Outcome::Failed);
    }

    #[test]
    fn a_sum_is_found_by_the_whole_name() {
        let sums = "aa  disk-tools-v1.0.0-x.tar.gz\nbb *disk-tools-v1.0.0-y.zip\n";
        assert_eq!(sum_of(sums, "disk-tools-v1.0.0-y.zip"), Some("bb"));
        assert_eq!(sum_of(sums, "disk-tools-v1.0.0-x"), None);
    }

    #[test]
    fn the_index_reads_past_what_it_does_not_know() {
        let index: Index = serde_json::from_str(
            r#"{"latest":"0.9.0","new":1,"releases":[{"version":"0.9.0","targets":["t"]},
                {"version":"odd"}],"prereleases":[{"version":"1.0.0-rc.1"}]}"#,
        )
        .expect("an index");
        assert_eq!(index.latest().expect("latest").to_string(), "v0.9.0");
        assert_eq!(
            index.published().count(),
            2,
            "what cannot be named is left out"
        );
        assert!(Index::default().latest().is_err());
    }
}
