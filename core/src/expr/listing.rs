//! `paths_from(…)`: entries named by a command's own dry run.
//!
//! The command only names. What it named is looked up in the match as it was
//! scanned, so sizes, dates, the denylist and the tier hold for each path, and a
//! path that is not in the match cannot be reached at all.

use super::check::Args;
use super::parse::{ExprError, Kind, Node};
use super::run::Run;
use crate::clean::{Command, ExcludeReason, Unlisted};
use crate::paths::{is_within, normalize_lexically};
use crate::tree::ScanNode;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Where the path stands in a line, in `line="Would remove: {} ("`.
const PLACE: &str = "{}";

/// Whoever starts a command for [`crate::plan_asking`] and returns what it said.
pub(crate) type Asking<'a> = &'a mut dyn FnMut(&Command) -> Result<String, Unlisted>;

#[derive(Clone)]
pub(crate) struct Listing {
    pub(super) run: Run,
    /// The lines that have a path. The first that fits is the one.
    shapes: Vec<Shape>,
}

/// A line of the output, as what stands on both sides of the path.
#[derive(Clone)]
struct Shape {
    before: String,
    after: String,
}

impl Shape {
    fn new(node: &Node) -> Result<Self, ExprError> {
        let split = match &node.kind {
            Kind::Text(text) => text.split_once(PLACE),
            _ => None,
        };
        match split {
            Some((before, after)) if !after.contains(PLACE) => Ok(Shape {
                before: before.to_owned(),
                after: after.to_owned(),
            }),
            _ => Err(ExprError::new(
                node.at.clone(),
                "`line` is a line of its output with `{}` once, where the path is: \
                 `\"Would remove: {} (\"`, or a list of such lines",
            )),
        }
    }

    /// The path in a line, or `None` when the line is about something else. Up to
    /// the **last** place `after` stands: a name may hold the same characters.
    fn path<'a>(&self, line: &'a str) -> Option<&'a str> {
        let rest = line.strip_prefix(&self.before)?;
        match self.after.as_str() {
            "" => Some(rest),
            after => rest.rfind(after).map(|end| &rest[..end]),
        }
    }
}

/// What a command named.
pub(crate) struct Listed<'a> {
    /// None of them in another.
    pub nodes: Vec<&'a ScanNode>,
    /// The paths that were not in the match.
    pub outside: Vec<PathBuf>,
}

impl Listing {
    pub(super) fn new(args: &mut Args<'_>) -> Result<Self, ExprError> {
        let given = args
            .left
            .iter()
            .position(|arg| arg.name.as_deref() == Some("line"));
        let shapes = match given.map(|at| &args.left.remove(at).value) {
            None => vec![Shape {
                before: String::new(),
                after: String::new(),
            }],
            Some(node) => match &node.kind {
                Kind::List(lines) if !lines.is_empty() => {
                    lines.iter().map(Shape::new).collect::<Result<_, _>>()?
                }
                _ => vec![Shape::new(node)?],
            },
        };
        Ok(Listing {
            run: Run::new(args)?,
            shapes,
        })
    }

    fn path<'a>(&self, line: &'a str) -> Option<&'a str> {
        self.shapes.iter().find_map(|shape| shape.path(line))
    }

    /// Ask, and find what it named in `top`. An answer that does not read as a
    /// list of full paths is refused whole: part of it would be a guess.
    pub fn of<'a>(&self, top: &'a ScanNode, ask: Asking<'_>) -> Result<Listed<'a>, ExcludeReason> {
        let command = self.run.command(&top.path, top.is_dir);
        let command = command.ok_or(ExcludeReason::NotText)?;
        let said = ask(&command).map_err(|unlisted| match unlisted {
            Unlisted::Skipped(why) => ExcludeReason::ListingSkipped(why),
            Unlisted::Failed(why) => ExcludeReason::ListingFailed(why),
        })?;
        let not_understood = |line: &str| {
            let why = format!("`{}` names no full path in: {line}", command.program);
            ExcludeReason::ListingFailed(why)
        };

        let mut inside = HashMap::new();
        collect(&top.children, &mut inside);
        let mut listed = Listed {
            nodes: Vec::new(),
            outside: Vec::new(),
        };
        let mut lines = said.lines().filter(|line| !line.trim().is_empty());
        let first = lines.clone().next();
        let mut named = lines
            .by_ref()
            .filter_map(|line| Some((line, self.path(line)?)));
        let mut any = false;
        for (line, path) in &mut named {
            any = true;
            let path = Path::new(path);
            if !path.is_absolute() {
                return Err(not_understood(line));
            }
            match inside.get(path) {
                Some(node) => listed.nodes.push(*node),
                // In it and not in the scan is gone since. The match itself is
                // what `cargo clean` ends with, and `remove(dir)` is for that.
                None if is_within(&normalize_lexically(path), &top.path) => {}
                None => listed.outside.push(path.to_path_buf()),
            }
        }
        if let (false, Some(line)) = (any, first) {
            return Err(not_understood(line));
        }
        listed.nodes.sort_by(|a, b| a.path.cmp(&b.path));
        listed
            .nodes
            .dedup_by(|inner, outer| is_within(&inner.path, &outer.path));
        Ok(listed)
    }
}

fn collect<'a>(nodes: &'a [ScanNode], into: &mut HashMap<&'a Path, &'a ScanNode>) {
    for node in nodes {
        into.insert(&node.path, node);
        collect(&node.children, into);
    }
}

// Paths of Unix; the Windows half of a path is `Path`'s own.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::expr::Step;
    use crate::expr::clean::Clean;
    use std::time::SystemTime;

    fn node(path: &str, children: Vec<ScanNode>) -> ScanNode {
        ScanNode {
            path: path.into(),
            allocated: 1,
            apparent: 1,
            is_dir: !children.is_empty(),
            modified: Some(SystemTime::UNIX_EPOCH),
            links: Some(1),
            children,
        }
    }

    fn cellar() -> ScanNode {
        node(
            "/brew",
            vec![
                node(
                    "/brew/zig",
                    vec![node(
                        "/brew/zig/0.16",
                        vec![node("/brew/zig/0.16/zig", vec![])],
                    )],
                ),
                node("/brew/odd (1)", vec![]),
                node("/brew/odd", vec![]),
            ],
        )
    }

    /// What `of` finds when the command says `said`, or why not.
    fn found(text: &str, said: &str) -> Result<(Vec<String>, usize), ExcludeReason> {
        let clean = Clean::new(&[text.into()], &["brew/".into()]);
        let clean = clean.map_err(|(_, err)| err.message).expect(text);
        let [Step::Entries(entries)] = &clean.steps[..] else {
            panic!("{text} is no `remove(paths_from(…))`");
        };
        let top = cellar();
        let listed = entries.of(&top, SystemTime::now(), &mut |command| {
            assert_eq!(command.program, "brew");
            Ok(said.to_owned())
        })?;
        let paths = listed.nodes.iter().map(|it| it.path.display().to_string());
        Ok((paths.collect(), listed.outside.len()))
    }

    const PLAIN: &str = r#"remove(paths_from("brew"))"#;
    const SHAPED: &str = r#"remove(paths_from("brew", "cleanup", line="Would remove: {} ("))"#;

    #[test]
    fn each_line_is_a_path_or_has_one_where_it_is_said() {
        let (paths, _) =
            found(PLAIN, "/brew/odd\n\n/brew/zig/0.16/zig\n/brew/zig/0.16\n").expect("a list");
        assert_eq!(paths, ["/brew/odd", "/brew/zig/0.16"], "none in another");

        // The bracket closest to the end is brew's, the other one the file's.
        let said = "Would remove: /brew/odd (1) (4KB)\n==> This would free 4KB\n";
        assert_eq!(found(SHAPED, said), Ok((vec!["/brew/odd (1)".into()], 0)));
        assert_eq!(found(SHAPED, ""), Ok((vec![], 0)));
    }

    /// What brew says when all that is left are links that lead nowhere.
    #[test]
    fn a_line_may_have_several_shapes() {
        let shapes = r#"remove(paths_from("brew",
            line=["Would remove: {} (", "Would remove (broken link): {}"]))"#;
        let said = "Would remove (broken link): /brew/odd (1)\n";
        assert_eq!(found(shapes, said), Ok((vec!["/brew/odd (1)".into()], 0)));
        let both = format!("{said}Would remove: /brew/zig/0.16 (4KB)\n==> Done\n");
        let (paths, _) = found(shapes, &both).expect("a list");
        assert_eq!(paths, ["/brew/odd (1)", "/brew/zig/0.16"]);
        assert!(found(SHAPED, said).is_err(), "a shape not told of");
    }

    #[test]
    fn only_what_is_in_the_match_is_taken() {
        let said = "/\n/etc/passwd\n/brewery\n/brew/../etc\n/brew\n/brew/gone\n";
        let (paths, outside) = found(PLAIN, said).expect("a list");
        assert!(paths.is_empty(), "{paths:?}");
        assert_eq!(outside, 4, "neither the match itself nor what is gone");
    }

    /// An answer in another shape than the rule says is a changed tool, and what
    /// it means is a guess.
    #[test]
    fn an_answer_that_is_no_list_of_paths_is_refused() {
        for (text, said) in [
            (PLAIN, "/brew/odd\nzig/0.16\n"),
            (SHAPED, "Removing: /brew/odd (4KB)\n"),
        ] {
            let err = found(text, said).expect_err(text);
            assert!(matches!(err, ExcludeReason::ListingFailed(_)), "{err:?}");
        }
    }

    #[test]
    fn a_listing_that_makes_no_sense_is_refused() {
        for (text, includes, said) in [
            (r#"remove(paths_from())"#, "a/", "write `paths_from("),
            (r#"remove(paths_from("x", line="no place"))"#, "a/", "once"),
            (r#"remove(paths_from("x", line="{} {}"))"#, "a/", "once"),
            (r#"remove(paths_from("x", line=3))"#, "a/", "once"),
            (r#"remove(paths_from("x", line=[]))"#, "a/", "once"),
            (
                r#"remove(paths_from("x", line=["{}", "no"]))"#,
                "a/",
                "once",
            ),
            (r#"remove(paths_from("x", cwd=dir))"#, "a/", "no `cwd`"),
            (r#"paths_from("x")"#, "a/", "entries"),
            (r#"remove(paths_from("x"))"#, "a", "nothing is in a file"),
            (r#"remove(paths_from("x"))"#, "", "no `parts`"),
        ] {
            let includes: Vec<String> = [includes]
                .iter()
                .filter(|it| !it.is_empty())
                .map(|it| (*it).into())
                .collect();
            let (_, err) = Clean::new(&[text.into()], &includes).expect_err(text);
            assert!(err.message.contains(said), "{text}: {}", err.message);
        }
    }
}
