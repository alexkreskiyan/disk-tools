//! What may go from **inside** a Cargo build directory that is still in use.
//!
//! A `target/` taken whole costs its project a build from scratch, and one left
//! alone grows without end: Cargo never removes what a changed dependency, flag
//! or toolchain left behind. This finds the part nothing has used for a while.
//!
//! **An artifact's own dates do not say that.** A build with nothing to do reads
//! the fingerprints and writes nothing, so a dependency used every day has the
//! date it was compiled on. The access time does not say it either: APFS, and
//! Linux within a day, move it only while it is *older than the modification
//! time* — once, after a compilation, and never again.
//!
//! So the fingerprints are watched. [`watch`] sets their access time just before
//! their modification time, and the next build to read one moves it. A
//! fingerprint found still set back has not been read since; the date it was last
//! known to be in use is kept as its directory's modification time, which Cargo
//! does not look at. One never watched may be in use for all anyone knows, and
//! counts as used now — so the first run of a sweep takes only what the dates do
//! prove, and `clean` starts the watch.
//!
//! The artifacts carry their fingerprint's hash, and are dated by it.
//!
//! `incremental/` has no fingerprint. A crate's directory there is written when
//! the crate is compiled and at no other time, so its newest file dates it.
//!
//! Losing any of this costs a compilation and nothing else: Cargo looks for the
//! outputs a fingerprint promises, and compiles again when one is missing.

use crate::tree::ScanNode;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How a claimed Cargo build directory is thinned rather than removed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sweep {
    /// Take the units nothing has used for this long.
    pub unused_for: Option<Duration>,

    /// Then the least recently used, until the whole directory is this small.
    pub keep_under: Option<u64>,
}

/// What goes from inside a match, which itself stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Swept {
    pub entries: Vec<SweptEntry>,

    /// Set when it was a Cargo build directory that was swept.
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub builds: Option<Builds>,

    /// What Cargo holds while it builds here. A removal holds them too.
    pub locks: Vec<PathBuf>,
}

/// Compilations taken, out of how many there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Builds {
    pub taken: usize,
    pub of: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SweptEntry {
    pub path: PathBuf,
    pub allocated: u64,
}

impl SweptEntry {
    pub(crate) fn of(node: &ScanNode) -> Self {
        SweptEntry {
            path: node.path.clone(),
            allocated: node.allocated,
        }
    }
}

/// How far before its modification time a watched file's access time is put.
const SET_BACK: Duration = Duration::from_secs(1);

/// Everything of one compilation: it is used, and goes, together.
#[derive(Default)]
struct Unit<'a> {
    /// `None` when no date was recorded. Unknown is never old.
    used: Option<SystemTime>,
    /// Settles which of two goes first when both count as used now.
    compiled: Option<SystemTime>,
    nodes: Vec<&'a ScanNode>,
}

impl Unit<'_> {
    fn allocated(&self) -> u64 {
        self.nodes.iter().map(|node| node.allocated).sum()
    }
}

/// What a sweep of one directory came to.
#[derive(Default)]
pub(crate) struct Found<'a> {
    /// What goes, and the nodes it is made of. `None` when that is nothing.
    pub going: Option<(Swept, Vec<&'a ScanNode>)>,
    /// Fingerprints nobody watches yet, or that a build has read since.
    pub unwatched: Vec<PathBuf>,
}

/// What `sweep` takes from `target`.
///
/// `accessed` answers for one file. The scan records no access times — nothing
/// else wants them — so they are asked for here, for the fingerprints alone.
pub(crate) fn find<'a>(
    target: &'a ScanNode,
    sweep: &Sweep,
    now: SystemTime,
    accessed: &dyn Fn(&Path) -> Option<SystemTime>,
) -> Found<'a> {
    let mut layout = Layout::default();
    profiles(target, now, accessed, &mut layout);
    let Layout {
        units,
        locks,
        unwatched,
    } = layout;
    let of = units.len();

    let (mut going, mut staying): (Vec<Unit>, Vec<Unit>) = units.into_iter().partition(|unit| {
        let age = unit.used.and_then(|used| now.duration_since(used).ok());
        matches!((age, sweep.unused_for), (Some(age), Some(limit)) if age >= limit)
    });

    if let Some(limit) = sweep.keep_under {
        let taken: u64 = going.iter().map(Unit::allocated).sum();
        let mut left = target.allocated.saturating_sub(taken);
        staying.retain(|unit| unit.used.is_some());
        staying.sort_by_key(|unit| (unit.used, unit.compiled));
        for unit in staying {
            if left <= limit {
                break;
            }
            left = left.saturating_sub(unit.allocated());
            going.push(unit);
        }
    }

    let taken = going.len();
    // Fingerprints first, by path: stopped half way, a unit without one is
    // simply compiled again.
    let mut nodes: Vec<&ScanNode> = going.into_iter().flat_map(|unit| unit.nodes).collect();
    nodes.sort_by(|a, b| a.path.cmp(&b.path));
    let entries = nodes.iter().map(|node| SweptEntry::of(node)).collect();
    let going = (!nodes.is_empty()).then_some((
        Swept {
            entries,
            builds: Some(Builds { taken, of }),
            locks,
        },
        nodes,
    ));
    Found { going, unwatched }
}

#[derive(Default)]
struct Layout<'a> {
    units: Vec<Unit<'a>>,
    locks: Vec<PathBuf>,
    unwatched: Vec<PathBuf>,
}

/// Every profile directory under `dir` — `debug/`, `release/`, `<triple>/debug/`
/// — which is known by the `.fingerprint/` in it.
fn profiles<'a>(
    dir: &'a ScanNode,
    now: SystemTime,
    accessed: &dyn Fn(&Path) -> Option<SystemTime>,
    layout: &mut Layout<'a>,
) {
    let Some(fingerprints) = child(dir, ".fingerprint") else {
        for inner in dir.children.iter().filter(|inner| inner.is_dir) {
            profiles(inner, now, accessed, layout);
        }
        return;
    };

    if let Some(lock) = child(dir, ".cargo-lock") {
        layout.locks.push(lock.path.clone());
    }

    let mut by_hash: HashMap<&str, Unit<'a>> = HashMap::new();
    for one in &fingerprints.children {
        let Some(hash) = hash_of(one) else { continue };
        let unit = by_hash.entry(hash).or_default();
        // Set back, and still so: nothing has read it since. By exactly what
        // `watch` sets, and not merely by some: where reads go unrecorded every
        // file looks unread, and `watch` leaves those volumes alone.
        let unread = one.children.iter().all(|file| {
            let set_back = file.modified.and_then(|at| at.checked_sub(SET_BACK));
            set_back.is_some() && accessed(&file.path) == set_back
        });
        unit.used = unit.used.max(if unread { newest(one) } else { Some(now) });
        if !unread {
            layout.unwatched.push(one.path.clone());
        }
        unit.nodes.push(one);
    }
    for kind in ["build", "deps"] {
        for one in child(dir, kind).into_iter().flat_map(|dir| &dir.children) {
            let Some(hash) = hash_of(one) else { continue };
            let known = by_hash.contains_key(hash);
            let unit = by_hash.entry(hash).or_default();
            // With no fingerprint no build can use it; its own date is then all
            // there is, and it says when the last compilation that did ran.
            if !known || !fingerprinted(unit) {
                unit.used = unit.used.max(newest(one));
            }
            unit.nodes.push(one);
        }
    }
    layout.units.extend(by_hash.into_values().map(|mut unit| {
        unit.compiled = unit.nodes.iter().filter_map(|node| newest(node)).max();
        unit
    }));

    for one in child(dir, "incremental")
        .into_iter()
        .flat_map(|dir| &dir.children)
        .filter(|one| one.is_dir)
    {
        layout.units.push(Unit {
            used: newest(one),
            compiled: newest(one),
            nodes: vec![one],
        });
    }
}

fn fingerprinted(unit: &Unit<'_>) -> bool {
    unit.nodes.first().is_some_and(|node| {
        let parent = node.path.parent().and_then(Path::file_name);
        parent.is_some_and(|name| name == ".fingerprint")
    })
}

fn child<'a>(dir: &'a ScanNode, name: &str) -> Option<&'a ScanNode> {
    dir.children
        .iter()
        .find(|one| one.path.file_name().is_some_and(|found| found == name))
}

/// The newest date in a subtree.
fn newest(node: &ScanNode) -> Option<SystemTime> {
    let inside = node.children.iter().filter_map(newest).max();
    node.modified.max(inside)
}

/// `name-0123456789abcdef.anything`: the sixteen hex digits that tie an artifact
/// to its fingerprint. Whatever is named otherwise is not Cargo's to lose.
fn hash_of(node: &ScanNode) -> Option<&str> {
    let name = node.path.file_name()?.to_str()?;
    let (_, hash) = name.split('.').next()?.rsplit_once('-')?;
    (hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(hash)
}

pub(crate) fn accessed(path: &Path) -> Option<SystemTime> {
    std::fs::symlink_metadata(path).ok()?.accessed().ok()
}

/// Start watching these fingerprints, or go on after a build has read them.
///
/// Changes dates and nothing else. A volume that does not record reads is left
/// alone: there every fingerprint would look unread for ever, the ones in use
/// among them.
#[cfg(all(unix, feature = "trash"))]
pub(crate) fn watch(fingerprints: &[PathBuf], now: SystemTime) {
    let mut records: HashMap<PathBuf, bool> = HashMap::new();
    for dir in fingerprints {
        let Some(all) = dir.parent() else { continue };
        if !*records
            .entry(all.to_path_buf())
            .or_insert_with(|| records_reads(all).unwrap_or(false))
        {
            continue;
        }
        // Whatever fails here leaves a fingerprint unwatched, which keeps it.
        let _ = set_back(dir, now);
    }
}

/// Windows moves access times by rules of its own, often not at all.
#[cfg(all(not(unix), feature = "trash"))]
pub(crate) fn watch(_: &[PathBuf], _: SystemTime) {}

#[cfg(all(unix, feature = "trash"))]
fn set_back(dir: &Path, now: SystemTime) -> std::io::Result<()> {
    // The date first: stopped between the two, it is only watched for longer.
    let times = std::fs::FileTimes::new().set_modified(now);
    File::open(dir)?.set_times(times)?;
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let before = std::fs::symlink_metadata(&path)?.modified()? - SET_BACK;
        File::open(&path)?.set_times(std::fs::FileTimes::new().set_accessed(before))?;
    }
    Ok(())
}

/// Does reading a file here move an access time that was set back?
#[cfg(all(unix, feature = "trash"))]
fn records_reads(dir: &Path) -> std::io::Result<bool> {
    let path = dir.join(".disk-tools-probe");
    let answer = (|| {
        std::fs::write(&path, "?")?;
        let modified = std::fs::metadata(&path)?.modified()?;
        let before = modified - SET_BACK;
        File::open(&path)?.set_times(std::fs::FileTimes::new().set_accessed(before))?;
        std::fs::read(&path)?;
        Ok(std::fs::metadata(&path)?.accessed()? >= modified)
    })();
    let _ = std::fs::remove_file(&path);
    answer
}

/// Take what Cargo takes to build here, or say that a build has it.
///
/// Held until the result is dropped, so a build started meanwhile waits, as it
/// would for another build. A lock file that is gone or cannot be opened guards
/// nothing.
pub(crate) fn hold(locks: &[PathBuf]) -> Result<Vec<File>, String> {
    let mut held = Vec::new();
    for path in locks {
        let Ok(file) = File::open(path) else { continue };
        // Named in full: std has a method of this name past our MSRV.
        match fs4::fs_std::FileExt::try_lock_exclusive(&file) {
            Ok(true) => held.push(file),
            Ok(false) => return Err("a build is running in it".into()),
            Err(err) => return Err(err.to_string()),
        }
    }
    Ok(held)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + 20_000 * DAY
    }

    fn file(path: &str, days: u32, allocated: u64) -> ScanNode {
        ScanNode {
            path: PathBuf::from(path),
            allocated,
            apparent: allocated,
            is_dir: false,
            modified: Some(now() - days * DAY),
            links: Some(1),
            children: Vec::new(),
        }
    }

    fn dir(path: &str, children: Vec<ScanNode>) -> ScanNode {
        ScanNode {
            allocated: children.iter().map(|one| one.allocated).sum(),
            is_dir: true,
            modified: None,
            children,
            ..file(path, 0, 0)
        }
    }

    const LIVE: &str = "aaaaaaaaaaaaaaaa";
    const DEAD: &str = "bbbbbbbbbbbbbbbb";
    const LOST: &str = "cccccccccccccccc";

    /// Everything compiled 30 days ago. The fingerprints are watched; `live` has
    /// been read by a build since, `dead` has not, `lost` has none.
    fn target() -> ScanNode {
        let print = |name: &str, hash: &str| {
            let at = format!("/p/target/debug/.fingerprint/{name}-{hash}");
            dir(&at, vec![file(&format!("{at}/lib-{name}"), 30, 1)])
        };
        let dep = |name: String| file(&format!("/p/target/debug/deps/{name}"), 30, 100);
        let compiled = |name: &str, days: u32| {
            let at = format!("/p/target/debug/incremental/{name}");
            dir(&at, vec![file(&format!("{at}/s-1"), days, 1000)])
        };
        dir(
            "/p/target",
            vec![dir(
                "/p/target/debug",
                vec![
                    file("/p/target/debug/.cargo-lock", 30, 0),
                    dir(
                        "/p/target/debug/.fingerprint",
                        vec![print("live", LIVE), print("dead", DEAD)],
                    ),
                    dir(
                        "/p/target/debug/deps",
                        vec![
                            dep(format!("liblive-{LIVE}.rlib")),
                            dep(format!("libdead-{DEAD}.rlib")),
                            dep(format!("dead-{DEAD}.0abc.rcgu.o")),
                            dep(format!("lost-{LOST}")),
                            dep("not-cargos.txt".into()),
                        ],
                    ),
                    dir(
                        "/p/target/debug/incremental",
                        vec![compiled("live-1x", 1), compiled("dead-2y", 30)],
                    ),
                    file("/p/target/debug/program", 30, 100),
                ],
            )],
        )
    }

    fn read_today(path: &Path) -> Option<SystemTime> {
        let written = now() - 30 * DAY;
        let live = path.to_string_lossy().contains(LIVE);
        Some(if live { written } else { written - SET_BACK })
    }

    fn taken(sweep: &Sweep) -> Vec<String> {
        let target = target();
        find(&target, sweep, now(), &read_today)
            .going
            .map(|(swept, _)| swept.entries)
            .unwrap_or_default()
            .into_iter()
            .map(|one| {
                let inside = one.path.strip_prefix("/p/target/debug").expect("inside");
                inside.to_string_lossy().replace('\\', "/")
            })
            .collect()
    }

    /// The whole reason for the watch: by their own dates the live dependency is
    /// exactly as old as the dead one.
    #[test]
    fn a_unit_is_old_when_no_build_has_read_its_fingerprint() {
        let sweep = Sweep {
            unused_for: Some(3 * DAY),
            keep_under: None,
        };
        assert_eq!(
            taken(&sweep),
            [
                format!(".fingerprint/dead-{DEAD}"),
                format!("deps/dead-{DEAD}.0abc.rcgu.o"),
                format!("deps/libdead-{DEAD}.rlib"),
                format!("deps/lost-{LOST}"),
                "incremental/dead-2y".into(),
            ]
        );
    }

    /// `noatime`, and Windows as it is often set up: the access time stays where
    /// the file's creation put it, whoever reads.
    #[test]
    fn a_volume_that_records_no_reads_proves_nothing() {
        let sweep = Sweep {
            unused_for: Some(3 * DAY),
            keep_under: None,
        };
        let target = target();
        let never_moves = |_: &Path| Some(now() - 30 * DAY - DAY / 1000);
        let found = find(&target, &sweep, now(), &never_moves);
        assert_eq!(found.unwatched.len(), 2);
        let (swept, _) = found.going.expect("what needs no watch");
        assert!(
            !swept.entries.iter().any(|one| {
                let path = one.path.to_string_lossy();
                path.contains(LIVE) || path.contains(DEAD)
            }),
            "{swept:?}"
        );
    }

    #[test]
    fn a_size_limit_takes_the_least_recently_used_and_stops() {
        let limit = |keep_under| Sweep {
            unused_for: None,
            keep_under: Some(keep_under),
        };
        let whole = target().allocated;
        assert!(taken(&limit(whole)).is_empty(), "it fits already");
        // Yesterday's compilation goes before what was read today.
        let most = taken(&limit(350));
        assert!(most.contains(&"incremental/live-1x".into()), "{most:?}");
        assert!(!most.iter().any(|one| one.contains(LIVE)), "{most:?}");
        // What is not a unit is never taken, however small the limit.
        let all = taken(&limit(0));
        assert!(all.iter().any(|one| one.contains(LIVE)), "{all:?}");
        assert!(!all.iter().any(|one| one.contains("program")), "{all:?}");
        assert!(!all.iter().any(|one| one.contains("not-cargos")), "{all:?}");
    }

    #[test]
    fn a_date_nobody_recorded_is_not_an_old_one() {
        let mut target = target();
        fn undate(node: &mut ScanNode) {
            node.modified = None;
            node.children.iter_mut().for_each(undate);
        }
        undate(&mut target);
        let sweep = Sweep {
            unused_for: Some(DAY),
            keep_under: Some(0),
        };
        // Nothing is even watched, and only the size limit reaches those: what
        // has no date at all it leaves too.
        let found = find(&target, &sweep, now(), &|_| None);
        let taken = found.going.expect("the limit").0.entries;
        let undated = |name| {
            taken
                .iter()
                .any(|one| one.path.to_string_lossy().contains(name))
        };
        assert!(!undated("lost") && !undated("incremental"), "{taken:?}");
    }

    #[test]
    fn a_build_directory_is_found_at_any_depth() {
        let outer = dir("/p/outer", vec![target()]);
        let sweep = Sweep {
            unused_for: Some(3 * DAY),
            keep_under: None,
        };
        let found = find(&outer, &sweep, now(), &read_today);
        assert_eq!(found.unwatched.len(), 1, "the one read since");
        let (swept, _) = found.going.expect("something");
        assert_eq!(swept.builds, Some(Builds { taken: 3, of: 5 }));
        assert_eq!(swept.locks, [PathBuf::from("/p/target/debug/.cargo-lock")]);
    }

    /// Against the real filesystem, since it is the filesystem's rule that this
    /// rests on.
    #[cfg(all(unix, feature = "trash"))]
    #[test]
    fn a_watched_fingerprint_tells_whether_it_was_read() {
        let dir = tempfile::tempdir().expect("tempdir");
        let print = |name: &str| dir.path().join(name);
        for name in ["read", "unread"] {
            std::fs::create_dir(print(name)).expect("mkdir");
            std::fs::write(print(name).join("lib"), "hash").expect("write");
        }
        if !records_reads(dir.path()).expect("probe") {
            eprintln!("skipping: this volume does not record reads");
            return;
        }
        let since = now();
        watch(&[print("read"), print("unread")], since);
        std::fs::read(print("read").join("lib")).expect("read");

        let unread = |name: &str| {
            let file = std::fs::metadata(print(name).join("lib")).expect("stat");
            file.accessed().expect("a date") < file.modified().expect("a date")
        };
        assert!(unread("unread") && !unread("read"));
        let seen = std::fs::metadata(print("unread")).expect("stat").modified();
        assert_eq!(
            seen.expect("a date"),
            since,
            "when it was last known in use"
        );
        assert_eq!(std::fs::read_dir(dir.path()).expect("list").count(), 2);
    }

    #[test]
    fn a_running_build_is_noticed_and_its_absence_holds_the_lock() {
        let dir = tempfile::tempdir().expect("tempdir");
        let lock = dir.path().join(".cargo-lock");
        std::fs::write(&lock, "").expect("write");
        let locks = [lock, dir.path().join("absent")];

        let held = hold(&locks).expect("nobody builds");
        assert_eq!(held.len(), 1);
        assert!(hold(&locks).is_err(), "held by the first");
        drop(held);
        // On Linux a process another test is starting has a copy of the file until it
        // execs, and the lock lives as long as that: gone in a moment, not at once.
        let since = std::time::Instant::now();
        while hold(&locks).is_err() {
            assert!(since.elapsed() < Duration::from_secs(5), "still held");
            std::thread::yield_now();
        }
    }
}
