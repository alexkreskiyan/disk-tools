//! The questions a rule asks of a match, compiled to functions.
//!
//! A `when` is parsed ([`parse`]), checked against a table of what may be asked
//! ([`check`]) and turned into closures once, when the rules are read. The older
//! keys of a part (`requires`, `older-than`) are built from the same closures, so
//! there is one engine and one reading of what is not known.
//!
//! **Unknown is a third answer, not a no.** Read as a no, `not (dir.age < 30d)`
//! would take exactly the directories nobody knows the age of. So every question
//! answers `Option`, `None` survives `not`, and only a plain yes takes a match.

mod check;
mod parse;

pub use parse::ExprError;

use crate::git::{self, RepoState};
use crate::rules::Facts;
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// What an answer costs, as bits: the highest one set is the dearest thing read,
/// so comparing two sums compares their costs.
pub(crate) type Reads = u8;
pub(crate) const NOTHING: Reads = 0;
pub(crate) const LISTING: Reads = 1;
pub(crate) const CONTENTS: Reads = 1 << 1;
pub(crate) const VOLUME: Reads = 1 << 2;
pub(crate) const REPOSITORY: Reads = 1 << 3;

/// One match, being asked about.
pub(crate) struct Asked<'a> {
    pub path: &'a Path,
    pub facts: &'a Facts<'a>,
}

pub(crate) type Ask<T> = Arc<dyn Fn(&Asked<'_>) -> Option<T> + Send + Sync>;

/// A compiled question with a yes, a no, or no answer.
#[derive(Clone)]
pub(crate) struct Test {
    pub reads: Reads,
    pub ask: Ask<bool>,
}

impl Test {
    pub fn new(
        reads: Reads,
        ask: impl Fn(&Asked<'_>) -> Option<bool> + Send + Sync + 'static,
    ) -> Self {
        Test {
            reads,
            ask: Arc::new(ask),
        }
    }

    pub fn holds(&self, asked: &Asked<'_>) -> bool {
        (self.ask)(asked) == Some(true)
    }

    pub fn negated(self) -> Self {
        let ask = self.ask;
        Test::new(self.reads, move |asked| ask(asked).map(|yes| !yes))
    }

    pub fn and(self, other: Test) -> Self {
        self.joined(other, false)
    }

    pub fn or(self, other: Test) -> Self {
        self.joined(other, true)
    }

    /// `settling` is the answer that decides whatever the other side says.
    ///
    /// The side that reads less is asked first; neither has an effect, so the
    /// order is nobody's business but the clock's. An unknown does not settle
    /// anything: `unknown and false` is false, and a `not` around it is a yes.
    fn joined(self, other: Test, settling: bool) -> Self {
        let reads = self.reads | other.reads;
        let (first, second) = if other.reads < self.reads {
            (other.ask, self.ask)
        } else {
            (self.ask, other.ask)
        };
        Test::new(reads, move |asked| {
            let one = first(asked);
            if one == Some(settling) {
                return one;
            }
            match second(asked) {
                Some(answer) if answer == settling => Some(settling),
                // It did not settle, so what is left is the first one's answer,
                // unless this one has none.
                Some(_) => one,
                None => None,
            }
        })
    }
}

/// Is there something beside the match with a name this accepts?
pub(crate) fn beside(wanted: globset::GlobMatcher) -> Test {
    Test::new(LISTING, move |asked| {
        Some((asked.facts.any_sibling)(&|name| wanted.is_match(name)))
    })
}

/// Has nothing in the match, itself included, been touched for this long? The
/// boundary is inclusive.
pub(crate) fn at_least_as_old_as(age: Duration) -> Test {
    Test::new(CONTENTS, move |asked| {
        untouched_since(asked, asked.facts.now.checked_sub(age)?)
    })
}

/// The same without the boundary.
fn older_than(age: Duration) -> Test {
    // The next moment a file's date can hold: NTFS counts in steps of 100 ns.
    const STEP: Duration = Duration::from_nanos(if cfg!(windows) { 100 } else { 1 });
    Test::new(CONTENTS, move |asked| {
        let threshold = asked.facts.now.checked_sub(age)?.checked_sub(STEP)?;
        untouched_since(asked, threshold)
    })
}

fn untouched_since(asked: &Asked<'_>, since: SystemTime) -> Option<bool> {
    let itself = asked.facts.modified.map(|at| at <= since);
    // Its own date is at hand, and one thing newer is enough to say no.
    if itself == Some(false) || !asked.facts.is_dir {
        return itself;
    }
    match asked.facts.contents.untouched(since) {
        Some(true) => itself,
        other => other,
    }
}

/// The condition of a part, as its file wrote it: checked and compiled.
#[derive(Clone)]
pub struct When {
    /// As it was understood, which is what `--explain` prints.
    text: String,
    pub(crate) test: Test,
}

impl When {
    /// Compile `text` for a part with these `includes`: they decide whether it
    /// speaks of a `dir` or of a `file`.
    pub fn new(text: &str, includes: &[String]) -> Result<Self, ExprError> {
        let node = parse::parse(text)?;
        let directories = includes.iter().filter(|it| it.ends_with('/')).count();
        let subject = match directories {
            0 => check::Subject::File,
            all if all == includes.len() => check::Subject::Dir,
            _ => {
                return Err(ExprError {
                    at: 0..text.trim_end().len(),
                    message: "`includes` names both directories (`…/`) and files here; make two \
                              parts of them"
                        .into(),
                });
            }
        };
        Ok(When {
            test: check::condition(&node, subject)?,
            // Joined to the shorthand with `and`, so an `or` keeps its brackets.
            text: node.inside(1),
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

impl fmt::Debug for When {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "When({})", self.text)
    }
}

impl PartialEq for When {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for When {}

/// The shorthand keys as expressions, for showing.
pub(crate) fn beside_text(pattern: &str) -> String {
    format!("beside({})", parse::quoted(pattern))
}

pub(crate) fn age_text(subject: &str, age: Duration) -> String {
    format!("{subject}.age >= {}", parse::days(age))
}

/// Reads the free space of the volume a path is on.
pub type FreeSpace = Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

/// What is asked of the machine and not of the match: the free space of its
/// volume, and whether its repository has uncommitted work.
///
/// One for each pass over the rules. A verdict about a repository is kept while
/// the pass lasts, because many matches share one, and not longer: the next pass
/// may be the one that removes.
#[derive(Default)]
pub struct Outside {
    pub(crate) free: Option<FreeSpace>,
    repos: Mutex<HashMap<PathBuf, RepoState>>,
}

impl Outside {
    pub(crate) fn new(free: Option<FreeSpace>) -> Self {
        Outside {
            free,
            repos: Mutex::default(),
        }
    }

    fn free_space(&self, path: &Path) -> Option<u64> {
        self.free.as_ref()?(path)
    }

    fn clean_repo(&self, path: &Path) -> Option<bool> {
        let Some(repo) = git::enclosing_repo(path) else {
            return Some(true);
        };
        let mut repos = self.repos.lock().ok()?;
        let state = *repos
            .entry(repo)
            .or_insert_with_key(|repo| git::state(repo));
        match state {
            RepoState::Clean => Some(true),
            RepoState::Dirty => Some(false),
            RepoState::Unreadable => None,
        }
    }
}

/// What is inside a match, asked only when a rule wants to know.
///
/// `None` is "cannot tell", and takes nothing.
pub trait Contents {
    /// Is nothing inside, at any depth, dated after that moment?
    fn untouched(&self, since: SystemTime) -> Option<bool>;

    /// The match's own bytes on disk, everything in it included.
    fn allocated(&self) -> Option<u64>;

    /// Does this accept anything inside, by its path relative to the match and
    /// whether it is a directory?
    fn contains(&self, wanted: PathTest<'_>) -> Option<bool>;
}

/// One rule's question about one thing inside a match.
pub type PathTest<'a> = &'a dyn Fn(&Path, bool) -> bool;

/// A match nobody has looked into yet: a directory in a listing.
pub struct Unseen;

impl Contents for Unseen {
    fn untouched(&self, _: SystemTime) -> Option<bool> {
        None
    }

    fn allocated(&self) -> Option<u64> {
        None
    }

    fn contains(&self, _: PathTest<'_>) -> Option<bool> {
        None
    }
}

/// A file, and its size if that is known. There is nothing in it.
pub struct OneFile(pub Option<u64>);

impl Contents for OneFile {
    fn untouched(&self, _: SystemTime) -> Option<bool> {
        Some(true)
    }

    fn allocated(&self) -> Option<u64> {
        self.0
    }

    fn contains(&self, _: PathTest<'_>) -> Option<bool> {
        Some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::ffi::OsStr;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_750_000_000)
    }

    /// A match described by hand, which notes what it was asked.
    #[derive(Default)]
    struct Match {
        path: &'static str,
        own: Option<SystemTime>,
        inside: Option<SystemTime>,
        bytes: Option<u64>,
        holds: Option<Vec<(&'static str, bool)>>,
        beside: Vec<&'static str>,
        free: Option<u64>,
        asked: RefCell<Vec<&'static str>>,
    }

    impl Contents for Match {
        fn untouched(&self, since: SystemTime) -> Option<bool> {
            self.asked.borrow_mut().push("dates");
            self.inside.map(|at| at <= since)
        }

        fn allocated(&self) -> Option<u64> {
            self.asked.borrow_mut().push("size");
            self.bytes
        }

        fn contains(&self, wanted: PathTest<'_>) -> Option<bool> {
            let holds = self.holds.as_ref()?;
            Some(
                holds
                    .iter()
                    .any(|(path, dir)| wanted(Path::new(path), *dir)),
            )
        }
    }

    fn compiled(text: &str) -> When {
        When::new(text, &["**/x/".into()])
            .unwrap_or_else(|err| panic!("\n{}", err.pointing_into(text)))
    }

    impl Match {
        fn answers(&self, text: &str) -> Option<bool> {
            let free = self.free;
            let outside = Outside::new(Some(Arc::new(move |_| free)));
            let facts = Facts {
                is_dir: true,
                modified: self.own,
                contents: self,
                outside: Some(&outside),
                now: now(),
                any_sibling: &|wanted| {
                    self.asked.borrow_mut().push("listing");
                    self.beside.iter().any(|name| wanted(OsStr::new(name)))
                },
            };
            (compiled(text).test.ask)(&Asked {
                path: Path::new(self.path),
                facts: &facts,
            })
        }
    }

    fn project() -> Match {
        Match {
            path: "/home/me/app/target",
            own: Some(now() - 40 * DAY),
            inside: Some(now() - 30 * DAY),
            bytes: Some(5 << 30),
            holds: Some(vec![("debug", true), ("debug/deps/a.rlib", false)]),
            beside: vec!["Cargo.toml"],
            free: Some(80 << 30),
            ..Match::default()
        }
    }

    #[test]
    fn every_question_is_answered() {
        for (text, answer) in [
            (r#"dir.name == "target""#, true),
            (r#"dir.name != "target""#, false),
            (r#"dir.name.matches("tar*")"#, true),
            (r#""abc".matches("b*")"#, false),
            (r#"dir.path.matches("/home/*/app/*")"#, true),
            (r#"dir.parent.matches("**/app")"#, true),
            (r#"dir.parent.matches("**/target")"#, false),
            (r#"beside("*.toml")"#, true),
            (r#"beside("package.json")"#, false),
            (r#"contains("debug/deps/*.rlib")"#, true),
            // Relative to the match, and `*` stops at a separator.
            (r#"contains("*.rlib")"#, false),
            (r#"contains("**/*.rlib")"#, true),
            (r#"contains("debug/")"#, true),
            (r#"contains("**/a.rlib/")"#, false),
            ("dir.size >= 5G", true),
            ("dir.size > 5G", false),
            ("4G < dir.size", true),
            ("disk.free < 100G", true),
            ("disk.free < dir.size", false),
            ("2 > 1 and 30d == 1m and true", true),
        ] {
            assert_eq!(project().answers(text), Some(answer), "{text}");
        }
    }

    /// Exactly thirty days old, which is where the six differ.
    #[test]
    fn an_age_is_compared_at_its_boundary() {
        for (text, answer) in [
            ("dir.age >= 30d", true),
            ("dir.age > 30d", false),
            ("dir.age <= 30d", true),
            ("dir.age < 30d", false),
            ("dir.age == 30d", true),
            ("dir.age != 30d", false),
            ("30d <= dir.age", true),
            ("30d < dir.age", false),
            ("dir.age > 29d", true),
            ("dir.age < 31d", true),
            ("dir.age != 29d", true),
        ] {
            assert_eq!(project().answers(text), Some(answer), "{text}");
        }
    }

    /// The reason there are three answers and not two.
    #[test]
    fn what_is_not_known_takes_nothing_under_not_either() {
        let nobody_knows = Match {
            path: "/x",
            own: None,
            ..Match::default()
        };
        for text in [
            "dir.age < 30d",
            "not dir.age < 30d",
            "not dir.age >= 30d",
            "dir.size > 1G",
            "not dir.size > 1G",
            r#"not contains("*")"#,
            "not disk.free < 1G",
            "dir.size > 1G and true",
            "dir.size > 1G or false",
            "not (dir.size > 1G or false)",
        ] {
            assert_eq!(nobody_knows.answers(text), None, "{text}");
        }
        // And what is settled without it, is settled.
        for (text, answer) in [
            ("dir.size > 1G and false", false),
            ("false and dir.size > 1G", false),
            ("not (dir.size > 1G and false)", true),
            ("dir.size > 1G or true", true),
            ("true or dir.size > 1G", true),
        ] {
            assert_eq!(nobody_knows.answers(text), Some(answer), "{text}");
        }
    }

    #[test]
    fn one_thing_newer_answers_for_an_unknown_date_beside_it() {
        // The directory has no date of its own, and something in it is fresh.
        let fresh = Match {
            path: "/x",
            inside: Some(now() - DAY),
            ..Match::default()
        };
        assert_eq!(fresh.answers("dir.age >= 30d"), Some(false));
        assert_eq!(fresh.answers("dir.age < 30d"), Some(true));
        // All that is dated is old, which says nothing about what is not.
        assert_eq!(fresh.answers("dir.age >= 1d"), None);
    }

    #[test]
    fn the_cheaper_side_is_asked_first_whichever_way_it_was_written() {
        let asked = |text: &str| {
            let it = project();
            it.answers(text);
            it.asked.into_inner()
        };
        assert_eq!(asked(r#"dir.size > 1G and beside("no")"#), ["listing"]);
        assert_eq!(asked(r#"dir.size > 1G or beside("*")"#), ["listing"]);
        assert_eq!(
            asked(r#"dir.size > 1G and beside("*")"#),
            ["listing", "size"]
        );
        assert_eq!(asked(r#"beside("*") and dir.name == "x""#), [""; 0]);
        // Its own date is newer: nobody goes inside.
        assert_eq!(asked("dir.age > 50d"), [""; 0]);
    }

    #[test]
    fn what_makes_no_sense_is_refused_where_it_stands() {
        for (text, at, said) in [
            (
                "dir.size > 30d",
                "30d",
                "a duration, and `dir.size` is a size",
            ),
            ("dir.age > 5G", "5G", "a size, and `dir.age` is a duration"),
            ("dir.size > 5", "5", "a number, and `dir.size` is a size"),
            ("dir.size", "dir.size", "this is a size"),
            ("dir", "dir", "it has `name`"),
            ("dir.colour == \"red\"", "dir.colour", "no `colour`"),
            ("disk.size > 1G", "disk.size", "it has `free`"),
            ("size > 1G", "size", "not known"),
            ("besides(\"x\")", "besides(\"x\")", "`beside`"),
            ("beside", "beside", "called with a pattern"),
            ("beside()", "beside()", "one pattern"),
            (
                "beside(\"a\", \"b\")",
                "beside(\"a\", \"b\")",
                "one pattern",
            ),
            ("beside(name=\"a\")", "\"a\"", "no argument `name`"),
            ("beside(dir.name)", "dir.name", "double quotes"),
            ("beside(\"src/main.rs\")", "\"src/main.rs\"", "no `/`"),
            ("contains(\"../x\")", "\"../x\"", "climb"),
            ("contains(\"\")", "\"\"", "empty"),
            ("contains(\"[\")", "\"[\"", "unclosed"),
            ("contains([\"a\"])", "[\"a\"]", "double quotes"),
            ("dir.size() > 1G", "dir.size()", "without parentheses"),
            ("dir.name < \"b\"", "dir.name < \"b\"", "`==` and `!=`"),
            ("dir.path == \"/x\"", "dir.path", ".matches"),
            ("git.clean == true", "git.clean", "not compared"),
            ("dir.age == dir.age", "dir.age", "written here"),
            (
                "dir.size.matches(\"x\")",
                "dir.size.matches(\"x\")",
                "nothing to ask",
            ),
            ("not dir.name", "dir.name", "this is a string"),
            ("file.size > 1G", "file", "write `dir`"),
        ] {
            let err = When::new(text, &["**/x/".into()]).expect_err(text);
            assert_eq!(&text[err.at.clone()], at, "{text}: {}", err.message);
            assert!(err.message.contains(said), "{text}: {}", err.message);
        }
    }

    #[test]
    fn the_includes_say_whether_it_is_a_dir_or_a_file() {
        let of = |text: &str, includes: &[&str]| {
            let includes: Vec<_> = includes.iter().map(|it| (*it).to_owned()).collect();
            When::new(text, &includes)
        };
        of("file.size > 1G", &["*.iso"]).expect("a file");
        for (text, includes, said) in [
            ("dir.size > 1G", &["*.iso"][..], "write `file`"),
            ("contains(\"x\")", &["*.iso"], "nothing is in a file"),
            ("true", &["*.iso", "x/"], "two parts"),
        ] {
            let err = of(text, includes).expect_err(text);
            assert!(err.message.contains(said), "{text}: {}", err.message);
        }
    }

    #[test]
    fn a_repository_is_asked_once_a_pass_and_unreadable_is_unknown() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = Outside::new(None);
        assert_eq!(outside.clean_repo(dir.path()), Some(true), "none above it");

        std::fs::write(dir.path().join(".git"), "not a link").expect("write");
        assert_eq!(outside.clean_repo(&dir.path().join("target")), None);
        // The verdict stands for as long as the pass does.
        std::fs::remove_file(dir.path().join(".git")).expect("remove");
        std::fs::create_dir(dir.path().join(".git")).expect("mkdir");
        assert_eq!(outside.repos.lock().expect("lock").len(), 1);
        assert_eq!(outside.free_space(dir.path()), None, "nobody handed it in");
    }
}
