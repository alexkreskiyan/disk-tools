//! What a rule does to a match, as steps worked out before anything is touched.
//!
//! A step decides and does nothing: [`crate::plan`] turns it into what goes, and
//! that is what `preview` prints and `clean` carries out.

use super::check::{self, Subject};
use super::listing::{Asking, Listed, Listing};
use super::parse::{self, ExprError};
use super::run::Run;
use crate::clean::ExcludeReason;
use crate::detect::untouched;
use crate::rules::UserDirs;
use crate::sweep::Sweep;
use crate::tree::ScanNode;
use globset::GlobMatcher;
use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// The `clean` of a rule: checked, compiled, and never empty.
#[derive(Clone)]
pub struct Clean {
    /// As it was understood, a text for each step.
    texts: Vec<String>,
    pub(crate) steps: Vec<Step>,
}

#[derive(Clone)]
pub(crate) enum Step {
    /// `remove(dir)`: what a rule without `clean` does.
    Whole,
    /// `remove(entries(…))` or `remove(paths_from(…))`.
    Entries(Selection),
    /// `cargo.unused(…)`.
    Cargo(Sweep),
    /// `run(…)`.
    Run(Run),
}

impl Clean {
    /// Compile the actions of a rule whose parts have these `includes`. An error
    /// comes with the index of the action it is in.
    pub fn new(actions: &[String], includes: &[String]) -> Result<Self, (usize, ExprError)> {
        let mut clean = Clean {
            texts: Vec::new(),
            steps: Vec::new(),
        };
        for (at, text) in actions.iter().enumerate() {
            let step = Subject::of(includes, text)
                .and_then(|subject| {
                    let node = parse::parse(text)?;
                    Ok((check::action(&node, subject)?, node.to_string()))
                })
                .map_err(|err| (at, err))?;
            clean.steps.push(step.0);
            clean.texts.push(step.1);
        }
        if clean.steps.is_empty() {
            let message = "an empty list does nothing; without `clean` the match is removed";
            return Err((0, ExprError::new(0..0, message)));
        }
        Ok(clean)
    }

    pub fn texts(&self) -> &[String] {
        &self.texts
    }

    /// Does it run a command? What one deletes is past any trash, and unknown.
    pub fn runs(&self) -> bool {
        self.steps.iter().any(|step| matches!(step, Step::Run(_)))
    }

    /// Put this user's directories in, or say which of them is not known.
    pub(crate) fn settle(&mut self, dirs: &UserDirs, matches: bool) -> Result<(), String> {
        for step in &mut self.steps {
            match step {
                Step::Run(run) => run.settle(dirs, matches)?,
                Step::Entries(Selection {
                    from: Source::Listed(listing),
                    ..
                }) => listing.run.settle(dirs, matches)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Does the match go whole, and nothing else is done?
    pub fn takes_all(&self) -> bool {
        !self.runs() && self.steps.iter().any(|step| matches!(step, Step::Whole))
    }

    /// Does it sweep a Cargo build directory? What that takes is compiled again
    /// and not put back, so the rule has to be a `purge` one.
    pub fn sweeps(&self) -> bool {
        self.steps.iter().any(|step| matches!(step, Step::Cargo(_)))
    }
}

impl fmt::Debug for Clean {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Clean({})", self.texts.join("; "))
    }
}

impl PartialEq for Clean {
    fn eq(&self, other: &Self) -> bool {
        self.texts == other.texts
    }
}

impl Eq for Clean {}

/// `sweep` written out.
pub(crate) fn sweep_text(sweep: &Sweep) -> String {
    let unused = sweep.unused_for.map(parse::days);
    let under = sweep
        .keep_under
        .map(|bytes| format!("under={}", parse::size(bytes)));
    let args: Vec<_> = unused.into_iter().chain(under).collect();
    format!("cargo.unused({})", args.join(", "))
}

/// `entries("…")` or `paths_from(…)`, and what narrows it.
#[derive(Clone)]
pub(crate) struct Selection {
    pub from: Source,
    pub narrowed: Vec<Narrowed>,
}

#[derive(Clone)]
pub(crate) enum Source {
    Fitting(Inside),
    Listed(Listing),
}

/// In the order written: `.older(30d).except(newest=3)` keeps three of the old
/// ones, `.except(newest=3).older(30d)` never touches the three newest of all.
#[derive(Clone, Copy)]
pub(crate) enum Narrowed {
    Older(Duration),
    ExceptNewest(u64),
    ExceptUnder(u64),
}

/// A pattern for what is in a match, by its path relative to it.
#[derive(Clone)]
pub(crate) struct Inside {
    pub glob: Arc<GlobMatcher>,
    /// It ended in `/`.
    pub dir_only: bool,
}

impl Inside {
    pub fn accepts(&self, inside: &Path, is_dir: bool) -> bool {
        (is_dir || !self.dir_only) && self.glob.is_match(inside)
    }
}

impl Selection {
    /// What it takes from `top`. No entry is in another: one that matches is
    /// taken whole, and nobody looks further into it.
    pub fn of<'a>(
        &self,
        top: &'a ScanNode,
        now: SystemTime,
        ask: Asking<'_>,
    ) -> Result<Listed<'a>, ExcludeReason> {
        let mut listed = match &self.from {
            Source::Listed(listing) => listing.of(top, ask)?,
            Source::Fitting(wanted) => {
                let mut nodes = Vec::new();
                collect(wanted, &top.children, &top.path, &mut nodes);
                Listed {
                    nodes,
                    outside: Vec::new(),
                }
            }
        };
        let mut found = listed.nodes;
        for narrowed in &self.narrowed {
            match *narrowed {
                Narrowed::Older(age) => {
                    let since = now.checked_sub(age);
                    found.retain(|node| {
                        let one = std::slice::from_ref(*node);
                        since.is_some_and(|since| untouched(one, since) == Some(true))
                    });
                }
                Narrowed::ExceptNewest(count) => {
                    let mut left = count;
                    found = beyond(found, |_| {
                        let kept = left > 0;
                        left = left.saturating_sub(1);
                        kept
                    });
                }
                Narrowed::ExceptUnder(limit) => {
                    // What has no date stays, and takes its room.
                    let undated = found.iter().filter(|node| newest(node).is_none());
                    let mut held: u64 = undated.map(|node| node.allocated).sum();
                    found = beyond(found, |node| {
                        held = held.saturating_add(node.allocated);
                        held <= limit
                    });
                }
            }
        }
        listed.nodes = found;
        Ok(listed)
    }
}

fn collect<'a>(wanted: &Inside, nodes: &'a [ScanNode], top: &Path, found: &mut Vec<&'a ScanNode>) {
    for node in nodes {
        let inside = node.path.strip_prefix(top);
        if inside.is_ok_and(|inside| wanted.accepts(inside, node.is_dir)) {
            found.push(node);
        } else {
            collect(wanted, &node.children, top, found);
        }
    }
}

/// What is left once the newest are kept, as long as `keeps` says so. One with
/// no known date is always kept: it may be the newest of all.
fn beyond(nodes: Vec<&ScanNode>, mut keeps: impl FnMut(&ScanNode) -> bool) -> Vec<&ScanNode> {
    let mut dated: Vec<_> = nodes
        .into_iter()
        .filter_map(|node| Some((newest(node)?, node)))
        .collect();
    // By path where the dates tie, or two runs would keep different ones.
    dated.sort_by(|(a, one), (b, other)| b.cmp(a).then_with(|| one.path.cmp(&other.path)));
    let gone = dated
        .iter()
        .position(|(_, node)| !keeps(node))
        .unwrap_or(dated.len());
    dated.drain(..gone);
    dated.into_iter().map(|(_, node)| node).collect()
}

/// The newest date in it, or `None` when any is missing.
fn newest(node: &ScanNode) -> Option<SystemTime> {
    node.children
        .iter()
        .try_fold(node.modified?, |found, child| {
            Some(found.max(newest(child)?))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_750_000_000)
    }

    fn node(path: &str, days: Option<u32>, allocated: u64, children: Vec<ScanNode>) -> ScanNode {
        ScanNode {
            path: PathBuf::from(path),
            allocated,
            apparent: allocated,
            is_dir: path.ends_with('/'),
            modified: days.map(|days| now() - days * DAY),
            links: Some(1),
            children,
        }
    }

    /// Versions of one program, each a directory; `v2` has something fresh in it
    /// and nobody knows the date of `v0`.
    fn versions() -> ScanNode {
        node(
            "/ide/",
            Some(90),
            0,
            vec![
                node("/ide/v0/", None, 10, vec![]),
                node("/ide/v1/", Some(90), 10, vec![]),
                node(
                    "/ide/v2/",
                    Some(80),
                    10,
                    vec![node("/ide/v2/log", Some(1), 10, vec![])],
                ),
                node("/ide/v3/", Some(40), 10, vec![]),
                node("/ide/v4/", Some(30), 10, vec![]),
                node("/ide/readme", Some(90), 10, vec![]),
            ],
        )
    }

    fn compiled(text: &str) -> Result<Clean, String> {
        Clean::new(&[text.to_owned()], &["**/ide/".to_owned()])
            .map_err(|(_, err)| format!("{}|{}", &text[err.at.clone()], err.message))
    }

    fn taken(text: &str) -> Vec<String> {
        let clean = compiled(text).expect(text);
        let [Step::Entries(entries)] = &clean.steps[..] else {
            panic!("{text} is no `remove(entries(…))`");
        };
        let top = versions();
        let nobody = &mut |_: &_| panic!("no command is named");
        let listed = entries.of(&top, now(), nobody).expect("entries");
        let mut names: Vec<_> = listed
            .nodes
            .iter()
            .map(|node| {
                let inside = node.path.strip_prefix("/ide").expect("inside");
                inside.display().to_string()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn entries_are_chosen_and_narrowed_in_the_order_written() {
        for (text, names) in [
            (
                r#"remove(entries("*/"))"#,
                &["v0", "v1", "v2", "v3", "v4"][..],
            ),
            (
                r#"remove(entries("*"))"#,
                &["readme", "v0", "v1", "v2", "v3", "v4"],
            ),
            // `v2` is as old as its log, `v0` nobody knows.
            (r#"remove(entries("*/").older(30d))"#, &["v1", "v3", "v4"]),
            (r#"remove(entries("*/").except(newest=2))"#, &["v1", "v3"]),
            (
                r#"remove(entries("*/").except(newest=0))"#,
                &["v1", "v2", "v3", "v4"],
            ),
            (r#"remove(entries("*/").except(newest=9))"#, &[]),
            (
                r#"remove(entries("*/").older(30d).except(newest=1))"#,
                &["v1", "v3"],
            ),
            (
                r#"remove(entries("*/").except(newest=1).older(30d))"#,
                &["v1", "v3", "v4"],
            ),
            // Of 30K, `v0` holds 10 for having no date.
            (r#"remove(entries("**/log"))"#, &["v2/log"]),
        ] {
            assert_eq!(taken(text), names, "{text}");
        }
    }

    #[test]
    fn what_fits_is_kept_newest_first() {
        let sized = |limit: u64| {
            let selection = Selection {
                from: Source::Fitting(Inside {
                    glob: Arc::new(crate::rules::glob("v*").expect("glob").compile_matcher()),
                    dir_only: true,
                }),
                narrowed: vec![Narrowed::ExceptUnder(limit)],
            };
            let top = versions();
            let nobody = &mut |_: &_| panic!("no command is named");
            let found = selection.of(&top, now(), nobody).expect("entries");
            let names = found.nodes.iter().map(|node| node.path.file_name());
            names
                .map(|name| name.expect("a name").to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        // `v0`, of no known date, is kept and takes ten of it.
        assert_eq!(sized(30), ["v3", "v1"]);
        assert_eq!(sized(29), ["v4", "v3", "v1"]);
        assert_eq!(sized(50), [""; 0]);
    }

    #[test]
    fn an_action_is_checked_like_a_question() {
        for (text, at, said) in [
            ("remove(dir.path)", "dir.path", "a path; what is removed"),
            ("remove()", "remove()", "write `remove(dir)`"),
            ("remove(dir, dir)", "remove(dir, dir)", "write"),
            ("remove", "remove", "called"),
            (r#"entries("*")"#, r#"entries("*")"#, "this is entries"),
            ("dir", "dir", "this is the match"),
            ("dir.size > 1G", "dir.size > 1G", "a condition"),
            (
                r#"remove(entries("*").older(3))"#,
                r#"entries("*").older(3)"#,
                "older(30d)",
            ),
            (
                r#"remove(entries("*").except(3))"#,
                r#"entries("*").except(3)"#,
                "newest=3",
            ),
            (
                r#"remove(entries("*").except(newest=3, under=5G))"#,
                r#"entries("*").except(newest=3, under=5G)"#,
                "newest=3",
            ),
            (r#"remove(entries("*").except(under=3))"#, "3", "a size"),
            (
                r#"remove(entries("*").newest)"#,
                r#"entries("*").newest"#,
                "`older`, `except`",
            ),
            (r#"remove(entries("../*"))"#, r#""../*""#, "climb"),
            ("cargo.unused()", "cargo.unused()", "or both"),
            ("cargo.unused", "cargo.unused", "or both"),
            ("cargo.clean()", "cargo.clean()", "it has `unused`"),
            ("delete(dir)", "delete(dir)", "`remove`"),
        ] {
            let err = compiled(text).expect_err(text);
            let (pointed, message) = err.split_once('|').expect("a place");
            assert_eq!(pointed, at, "{text}: {message}");
            assert!(message.contains(said), "{text}: {message}");
        }
    }

    #[test]
    fn a_when_does_nothing_and_says_where_it_is_done() {
        for text in ["remove(dir)", r#"entries("*")"#] {
            let err = super::super::When::new(text, &["x/".to_owned()]).expect_err(text);
            assert!(err.message.contains("`clean`"), "{}", err.message);
        }
        let err = super::super::When::new("cargo.unused(3d)", &["x/".to_owned()]);
        assert!(err.expect_err("refused").message.contains("not known"));
    }

    #[test]
    fn a_sweep_is_written_out_as_what_it_is_short_for() {
        for sweep in [
            Sweep {
                unused_for: Some(3 * DAY),
                keep_under: Some(10 << 30),
            },
            Sweep {
                unused_for: None,
                keep_under: Some(10 << 30),
            },
        ] {
            let clean = compiled(&sweep_text(&sweep)).expect("compiles");
            assert!(matches!(&clean.steps[..], [Step::Cargo(it)] if *it == sweep));
            assert!(clean.sweeps() && !clean.takes_all());
        }
    }
}
