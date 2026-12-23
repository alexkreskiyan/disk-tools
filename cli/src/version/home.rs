//! The versions on disk, and the link that says which is in use.

use super::name::Release;
use super::source::PROGRAM;
use disk_tools_core::UserDirs;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Home {
    root: PathBuf,
}

impl Home {
    /// `DISK_TOOLS_ROOT`, or where this platform keeps a user's programs. `None`
    /// when the environment names no home.
    pub fn locate(chosen: Option<PathBuf>, dirs: &UserDirs) -> Option<Self> {
        let default = || {
            if cfg!(windows) {
                Some(dirs.local_app_data.as_ref()?.join("Programs/disk-tools"))
            } else {
                Some(dirs.home.as_ref()?.join(".local/share/disk-tools"))
            }
        };
        let root = chosen.or_else(default)?;
        // A relative one would make the link and PATH mean a different place in
        // every directory.
        Some(Self {
            root: std::path::absolute(&root).unwrap_or(root),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn versions(&self) -> PathBuf {
        self.root.join("versions")
    }

    fn link(&self) -> PathBuf {
        self.root.join("current")
    }

    /// Oldest first. A directory that is not a version's is not ours to list.
    pub fn installed(&self) -> Result<Vec<Release>, String> {
        let entries = match fs::read_dir(self.versions()) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(self.failed(&self.versions(), &err)),
        };
        let mut found: Vec<Release> = entries
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let name = entry.file_name().into_string().ok()?;
                let release: Release = name.parse().ok()?;
                // `0.8.0` parses as well; only the name this tool gives is its own.
                (release.to_string() == name && entry.path().join(PROGRAM).is_file())
                    .then_some(release)
            })
            .collect();
        found.sort_unstable();
        Ok(found)
    }

    pub fn current(&self) -> Option<Release> {
        self.release_of(&self.link().join(PROGRAM))
    }

    /// The version a program belongs to, if it is one of these.
    pub fn release_of(&self, program: &Path) -> Option<Release> {
        // Both sides resolved: the program is reached through the link, and the
        // root itself may be (`/var` on macOS).
        let program = fs::canonicalize(program).ok()?;
        let versions = fs::canonicalize(self.versions()).ok()?;
        let mut inside = program.strip_prefix(versions).ok()?.components();
        inside.next()?.as_os_str().to_str()?.parse().ok()
    }

    /// `fill` writes the program into an empty directory; it becomes the version
    /// only once the program has run and named itself.
    pub fn install(
        &self,
        release: Release,
        fill: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        let stage = self
            .versions()
            .join(format!(".{release}.{}", std::process::id()));
        fs::create_dir_all(&stage).map_err(|err| self.failed(&stage, &err))?;
        let done = fill(&stage)
            .and_then(|()| check(&stage.join(PROGRAM), release))
            .and_then(|()| {
                let target = self.versions().join(release.to_string());
                fs::rename(&stage, &target).map_err(|err| self.failed(&target, &err))
            });
        if done.is_err() {
            let _ = fs::remove_dir_all(&stage);
        }
        done
    }

    pub fn set(&self, release: Release) -> Result<(), String> {
        if !self.installed()?.contains(&release) {
            return Err(format!(
                "{release} is not installed: `disk-tools version add {release} --set`"
            ));
        }
        let link = self.link();
        point(&link, &self.versions().join(release.to_string()))
            .map_err(|err| self.failed(&link, &err))
    }

    pub fn remove(&self, release: Release) -> Result<(), String> {
        if !self.installed()?.contains(&release) {
            return Err(format!("{release} is not installed"));
        }
        if self.current() == Some(release) {
            return Err(format!(
                "{release} is in use: `disk-tools version set` another one first"
            ));
        }
        let path = self.versions().join(release.to_string());
        fs::remove_dir_all(&path).map_err(|err| self.failed(&path, &err))
    }

    /// What to say when typing `disk-tools` would not run the version in use.
    pub fn shadowed(&self, path: Option<&OsStr>) -> Option<String> {
        let first = path
            .into_iter()
            .flat_map(std::env::split_paths)
            .map(|dir| dir.join(PROGRAM))
            .find(|candidate| candidate.is_file());
        match first {
            Some(first) if self.release_of(&first).is_some() => None,
            Some(first) => Some(format!(
                "WARNING: {} comes first on PATH, not the version in use\n",
                first.display()
            )),
            None => Some(format!("add it to PATH: {}\n", self.link().display())),
        }
    }

    fn failed(&self, path: &Path, err: &io::Error) -> String {
        format!("{}: {err}", path.display())
    }
}

/// Run it: a program of another platform, or a truncated one, is found out here
/// rather than after the link points at it.
fn check(program: &Path, release: Release) -> Result<(), String> {
    let output = Command::new(program)
        .arg("--version")
        .output()
        .map_err(|err| format!("the program of {release} does not run here: {err}"))?;
    let said = String::from_utf8_lossy(&output.stdout);
    let said = said.trim();
    if !output.status.success() || said.split(' ').nth(1) != Some(&release.built_as()) {
        return Err(format!(
            "the program of {release} calls itself `{said}`: not installed"
        ));
    }
    Ok(())
}

/// A new link renamed over the old one, so `current` is never missing. Relative,
/// so the root can be moved whole.
#[cfg(unix)]
fn point(link: &Path, target: &Path) -> io::Result<()> {
    let relative = Path::new("versions").join(target.file_name().unwrap_or_default());
    let next = link.with_extension(std::process::id().to_string());
    std::os::unix::fs::symlink(relative, &next)?;
    fs::rename(&next, link).inspect_err(|_| {
        let _ = fs::remove_file(&next);
    })
}

/// A junction, which takes no Developer Mode as a symlink does. `std` makes none
/// on stable, so `mklink` does; nothing replaces one in a single step, hence the
/// moment without a link.
#[cfg(windows)]
fn point(link: &Path, target: &Path) -> io::Result<()> {
    // `remove_dir`, never `remove_dir_all`: the link goes, not the version.
    match fs::remove_dir(link) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    let output = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(io::Error::other(said.trim().to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs(root: &Path) -> UserDirs {
        UserDirs {
            home: Some(root.join("home")),
            local_app_data: Some(root.join("local")),
            app_data: None,
        }
    }

    fn release(text: &str) -> Release {
        text.parse().expect("a version")
    }

    /// Files that are not programs: nothing here runs them.
    fn with(versions: &[&str]) -> (tempfile::TempDir, Home) {
        let dir = tempfile::tempdir().expect("tempdir");
        let home = Home::locate(Some(dir.path().join("root")), &dirs(dir.path())).expect("a home");
        for version in versions {
            let at = home.versions().join(version);
            fs::create_dir_all(&at).expect("mkdir");
            fs::write(at.join(PROGRAM), version).expect("write");
        }
        (dir, home)
    }

    #[test]
    fn the_root_is_the_platforms_unless_one_is_chosen() {
        let base = std::env::temp_dir();
        let default = Home::locate(None, &dirs(&base)).expect("a home");
        assert!(default.root().starts_with(&base));
        assert!(Home::locate(None, &UserDirs::default()).is_none());
        let chosen = Home::locate(Some(base.join("mine")), &UserDirs::default());
        assert_eq!(chosen.expect("a home").root(), base.join("mine"));
    }

    #[test]
    fn only_a_versions_own_directory_is_installed() {
        let (_dir, home) = with(&["v0.10.0", "v0.9.0", "0.8.0", "notes", ".v0.7.0.1"]);
        fs::create_dir_all(home.versions().join("v0.1.0")).expect("mkdir");
        assert_eq!(
            home.installed().expect("listed"),
            [release("0.9.0"), release("0.10.0")],
            "in order, and without the empty one"
        );
    }

    #[test]
    fn set_moves_the_link_and_keeps_every_version() {
        let (_dir, home) = with(&["v0.8.0", "v0.9.0"]);
        assert_eq!(home.current(), None);
        home.set(release("0.8.0")).expect("set");
        home.set(release("0.9.0")).expect("moved");
        assert_eq!(home.current(), Some(release("0.9.0")));
        home.set(release("0.8.0")).expect("rolled back");
        assert_eq!(home.current(), Some(release("0.8.0")));
        assert_eq!(home.installed().expect("listed").len(), 2);
        assert!(home.set(release("1.0.0")).is_err());
        assert_eq!(
            home.current(),
            Some(release("0.8.0")),
            "a refusal moves nothing"
        );
    }

    #[test]
    fn the_version_in_use_is_not_removed() {
        let (_dir, home) = with(&["v0.8.0", "v0.9.0"]);
        home.set(release("0.9.0")).expect("set");
        assert!(home.remove(release("0.9.0")).is_err());
        home.remove(release("0.8.0")).expect("removed");
        assert_eq!(home.installed().expect("listed"), [release("0.9.0")]);
        assert!(home.remove(release("0.8.0")).is_err(), "not there twice");
    }

    #[test]
    fn a_failed_install_leaves_nothing() {
        let (_dir, home) = with(&[]);
        let failed = home.install(release("0.8.0"), |stage| {
            fs::write(stage.join(PROGRAM), "not a program").map_err(|err| err.to_string())
        });
        assert!(failed.is_err());
        assert_eq!(
            fs::read_dir(home.versions()).expect("versions").count(),
            0,
            "neither the version nor its stage"
        );
    }

    #[test]
    fn another_copy_first_on_path_is_said() {
        let (dir, home) = with(&["v0.8.0"]);
        home.set(release("0.8.0")).expect("set");
        let other = dir.path().join("other");
        fs::create_dir_all(&other).expect("mkdir");
        fs::write(other.join(PROGRAM), "old").expect("write");

        let path = |dirs: &[&Path]| std::env::join_paths(dirs).expect("a PATH");
        let ours = home.link();
        assert_eq!(home.shadowed(Some(&path(&[&ours, &other]))), None);
        let warned = home.shadowed(Some(&path(&[&other, &ours]))).expect("said");
        assert!(warned.contains("other"), "{warned}");
        assert!(home.shadowed(None).expect("said").contains("PATH"));
    }
}
