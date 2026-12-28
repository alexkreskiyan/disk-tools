//! What a removal gave back, as the volume counts it.
//!
//! The report's total is a sum of sizes, and a sum of sizes is not what the disk
//! gets back: a clone on APFS shares its bytes with another file, and what went
//! to the trash is still on the volume. Only the free space before and after
//! knows. It counts everything else that wrote meanwhile too, which is why it
//! stands beside the total and does not replace it.

use crate::render::tree::format_size;
use disk_tools_core::{Candidate, FreeSpace};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One volume something was removed from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Volume {
    pub path: PathBuf,
    pub free_before: u64,
    pub free_after: u64,
}

/// The free space read before a removal.
pub struct Before(Vec<(PathBuf, u64)>);

impl Before {
    /// A volume that does not say is left out: a zero would be a claim.
    pub fn read(candidates: &[Candidate]) -> Self {
        let mut roots = BTreeMap::new();
        for candidate in candidates {
            // The parent, which outlives the removal: no candidate is in another.
            if let Some(parent) = candidate.path.parent()
                && let Some(volume) = volume_of(parent)
            {
                roots.entry(volume).or_insert_with(|| parent.to_path_buf());
            }
        }
        Self(
            roots
                .into_values()
                .map(|inside| root_of(&inside))
                .filter_map(|root| {
                    let free = free_on(&root).ok()?;
                    Some((root, free))
                })
                .collect(),
        )
    }

    pub fn now(self) -> Vec<Volume> {
        self.0
            .into_iter()
            .filter_map(|(path, free_before)| {
                let free_after = free_on(&path).ok()?;
                Some(Volume {
                    path,
                    free_before,
                    free_after,
                })
            })
            .collect()
    }
}

/// The free space of the volume `root` is on.
///
/// btrfs counts what a removal gave back only when it commits, seconds later, and
/// would show nothing gained. So on Linux the volume is synced first; where that
/// fails the figure is read all the same.
fn free_on(root: &Path) -> std::io::Result<u64> {
    #[cfg(target_os = "linux")]
    if let Ok(root) = std::fs::File::open(root) {
        let _ = rustix::fs::syncfs(&root);
    }
    fs4::available_space(root)
}

/// For `disk.free` in a rule. Asked once for a match, so without the sync above.
pub fn reader() -> FreeSpace {
    Arc::new(|path| fs4::available_space(path).ok())
}

/// What tells two volumes apart.
#[cfg(unix)]
fn volume_of(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(std::fs::metadata(path).ok()?.dev())
}

/// By its drive or share. A volume mounted into a folder is counted with the
/// drive that holds the folder.
#[cfg(windows)]
fn volume_of(path: &Path) -> Option<std::ffi::OsString> {
    match path.components().next()? {
        std::path::Component::Prefix(prefix) => Some(prefix.as_os_str().to_owned()),
        _ => None,
    }
}

/// The highest folder above `path` still on its volume.
fn root_of(path: &Path) -> PathBuf {
    let volume = volume_of(path);
    path.ancestors()
        .take_while(|above| volume_of(above) == volume)
        .last()
        .unwrap_or(path)
        .to_path_buf()
}

/// The lines under the outcome.
pub fn report(volumes: &[Volume], trashed: bool) -> String {
    let mut out = String::new();
    for volume in volumes {
        let (sign, change) = if volume.free_after >= volume.free_before {
            ('+', volume.free_after - volume.free_before)
        } else {
            ('-', volume.free_before - volume.free_after)
        };
        let _ = writeln!(
            out,
            "Free space on {}: {}, was {} ({sign}{}).",
            volume.path.display(),
            format_size(volume.free_after),
            format_size(volume.free_before),
            format_size(change),
        );
    }
    if trashed && !volumes.is_empty() {
        let _ = writeln!(
            out,
            "What went to the trash takes its space until the trash is emptied."
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(free_before: u64, free_after: u64) -> Volume {
        Volume {
            path: "/data".into(),
            free_before,
            free_after,
        }
    }

    #[test]
    fn the_change_is_said_with_its_sign() {
        let grown = report(&[volume(2 << 30, 5 << 30)], false);
        assert_eq!(grown, "Free space on /data: 5.0G, was 2.0G (+3.0G).\n");
        // Something else wrote more than was removed.
        let shrunk = report(&[volume(5 << 30, 4 << 30)], false);
        assert!(shrunk.contains("(-1.0G)"), "{shrunk}");
    }

    #[test]
    fn the_trash_is_named_as_the_reason_nothing_came_back() {
        let said = report(&[volume(2 << 30, 2 << 30)], true);
        assert!(said.contains("until the trash is emptied"), "{said}");
        assert_eq!(report(&[], true), "", "nothing was read, nothing is said");
    }

    #[test]
    fn candidates_of_one_volume_are_one_line() {
        let dir = tempfile::tempdir().expect("tempdir");
        let candidate = |name: &str| Candidate {
            actions: Vec::new(),
            path: dir.path().join(name),
            rule: "rule".into(),
            tier: disk_tools_core::Tier::Purge,
            purge: true,
            allocated: 1,
            duplicate_of: None,
            least: None,
            shared: false,
        };

        let volumes = Before::read(&[candidate("a"), candidate("b")]).now();

        assert_eq!(volumes.len(), 1, "{volumes:?}");
        assert!(dir.path().starts_with(&volumes[0].path), "{volumes:?}");
        assert!(volumes[0].free_after > 0);
    }
}
