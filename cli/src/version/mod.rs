//! `disk-tools version`: the released versions on this machine, and the one in
//! use.
//!
//! A version is a directory, `<root>/versions/v<X.Y.Z>/`, holding the program
//! alone; `<root>/current` is a link to the one in use. Updating puts a new
//! directory beside the old one and moves the link, so a running program keeps
//! its file, a failed download leaves nothing changed, and going back is one
//! `set`. `install.sh` and `install.ps1` put the same layout.
//!
//! The network is touched by `add` and `list --available` and by nothing else:
//! no other verb of this tool looks for an update.

mod home;
mod name;
mod source;

pub use home::Home;
pub use name::{Release, Wanted};
pub use source::Source;

use crate::completions;
use clap::Subcommand;
use clap_complete::engine::ArgValueCompleter;
use std::fmt::Write;

#[derive(Subcommand, Debug, Clone, PartialEq)]
pub enum VersionAction {
    /// The version running, and where it runs from.
    Get,

    /// Every version installed, the one in use marked.
    List {
        /// Read the release source's index too, and list what is published there.
        #[arg(long)]
        available: bool,
    },

    /// Download a published version, check it, and install it beside the others.
    ///
    /// Putting it in use is `version set`, or `--set` here: the whole of an
    /// update is `disk-tools version add latest --set`.
    Add {
        /// A published version, `0.8.0` or `0.8.0-rc.1`, or `latest`.
        #[arg(value_name = "VERSION", add = ArgValueCompleter::new(completions::to_add))]
        name: Wanted,

        /// Put it in use too.
        #[arg(long)]
        set: bool,
    },

    /// Put an installed version in use. An older one is a rollback.
    Set {
        /// An installed version, or `latest`: the highest release installed.
        #[arg(value_name = "VERSION", add = ArgValueCompleter::new(completions::to_set))]
        name: Wanted,
    },

    /// Delete an installed version. The one in use is refused.
    Remove {
        #[arg(value_name = "VERSION", add = ArgValueCompleter::new(completions::to_remove))]
        name: Release,
    },
}

/// Do it, and return what there is to say about it.
///
/// The error is a sentence for the user; there is nothing a caller could do
/// with its kind.
pub fn run(action: &VersionAction, home: &Home, source: &Source) -> Result<String, String> {
    match action {
        VersionAction::Get => Ok(get(home)),
        VersionAction::List { available } => list(home, source, *available),
        VersionAction::Add { name, set } => add(home, source, *name, *set),
        VersionAction::Set { name } => {
            let release = match name {
                Wanted::Exact(release) => *release,
                // A rehearsal is never `latest`, here as in the index.
                Wanted::Latest => home
                    .installed()?
                    .into_iter()
                    .rfind(|release| !release.is_rehearsal())
                    .ok_or("no release is installed: `disk-tools version add latest --set`")?,
            };
            put_in_use(home, release)
        }
        VersionAction::Remove { name } => {
            home.remove(*name)?;
            Ok(format!("removed {name}\n"))
        }
    }
}

/// `--explain`'s half: what `run` would do, without doing any of it.
pub fn describe(action: &VersionAction, home: &Home, source: &Source) -> String {
    let root = home.root().display();
    match action {
        VersionAction::Get => "Would say which version is running.\n".into(),
        VersionAction::List { available: false } => {
            format!("Would list the versions installed in {root}.\n")
        }
        VersionAction::List { available: true } => format!(
            "Would list the versions installed in {root} and those published at {}.\n",
            source.base()
        ),
        VersionAction::Add { name, set } => format!(
            "Would download {name} from {} and install it in {root}{}.\n",
            source.base(),
            if *set {
                ", and put it in use"
            } else {
                ", leaving the version in use as it is"
            }
        ),
        VersionAction::Set { name } => format!("Would put {name}, installed in {root}, in use.\n"),
        VersionAction::Remove { name } => {
            format!("Would delete {name} from {root}, not to the trash.\n")
        }
    }
}

fn get(home: &Home) -> String {
    let mut out = format!("disk-tools {}\n", env!("CARGO_PKG_VERSION"));
    let Ok(exe) = std::env::current_exe() else {
        return out;
    };
    let _ = writeln!(out, "{}", exe.display());
    match home.release_of(&exe) {
        // Said by directory: a rehearsal's program carries only `X.Y.Z`.
        Some(release) => {
            let _ = writeln!(out, "installed as {release}");
        }
        None => {
            let _ = writeln!(
                out,
                "not installed by `disk-tools version`, which will not change this copy"
            );
        }
    }
    out
}

fn list(home: &Home, source: &Source, available: bool) -> Result<String, String> {
    let installed = home.installed()?;
    let current = home.current();
    let mut all = installed.clone();
    if available {
        all.extend(source.index()?.published());
        all.sort_unstable();
        all.dedup();
    }
    if all.is_empty() {
        return Ok(format!(
            "no version {} — `disk-tools version add latest --set`\n",
            if available {
                "installed or published"
            } else {
                "installed"
            }
        ));
    }

    let mut out = String::new();
    // Newest first: the question is nearly always about the top of the list.
    for release in all.iter().rev() {
        let state = if current == Some(*release) {
            "in use"
        } else if installed.contains(release) {
            "installed"
        } else {
            "available"
        };
        let _ = writeln!(out, "{:<14} {state}", release.to_string());
    }
    Ok(out)
}

fn add(home: &Home, source: &Source, name: Wanted, set: bool) -> Result<String, String> {
    let release = match name {
        Wanted::Exact(release) => release,
        Wanted::Latest => source.index()?.latest()?,
    };
    let mut out = if home.installed()?.contains(&release) {
        format!("{release} is installed already\n")
    } else {
        home.install(release, |stage| source.download(release, stage))?;
        format!("installed {release}\n")
    };
    if set {
        out += &put_in_use(home, release)?;
    } else if home.current() != Some(release) {
        let _ = writeln!(out, "put it in use: disk-tools version set {release}");
    }
    Ok(out)
}

fn put_in_use(home: &Home, release: Release) -> Result<String, String> {
    home.set(release)?;
    let mut out = format!("{release} is in use\n");
    // The link moved, and that decides nothing if PATH finds another copy first
    // — `just install-cli` leaves one in ~/.cargo/bin. Unsaid, the update would
    // look done while the old program went on running.
    if let Some(warning) = home.shadowed(std::env::var_os("PATH").as_deref()) {
        out += &warning;
    }
    Ok(out)
}
