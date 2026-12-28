//! What may be asked, of what, and what comes back.
//!
//! [`ROWS`] is the language's vocabulary: a new function is a new row, and
//! neither the grammar nor the checker changes. Checking and compiling are one
//! step, because a value that has its closure has its type.

use super::clean::{Inside, Narrowed, Selection, Source, Step};
use super::listing::Listing;
use super::parse::{Arg, ExprError, Kind, Node, Op};
use super::run::Run;
use super::{
    Ask, Asked, CONTENTS, LISTING, NOTHING, REPOSITORY, Reads, Test, VOLUME, at_least_as_old_as,
    beside, older_than,
};
use crate::rules::glob;
use crate::sweep::Sweep;
use globset::GlobMatcher;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// What the part's `includes` match, and so the word for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Subject {
    Dir,
    File,
    /// The rule has no parts, and runs once.
    Nothing,
}

impl Subject {
    pub fn of(includes: &[String], text: &str) -> Result<Self, ExprError> {
        let directories = includes.iter().filter(|it| it.ends_with('/')).count();
        match directories {
            _ if includes.is_empty() => Ok(Subject::Nothing),
            0 => Ok(Subject::File),
            all if all == includes.len() => Ok(Subject::Dir),
            _ => Err(ExprError::new(
                0..text.trim_end().len(),
                "`includes` names both directories (`…/`) and files here: make two parts of \
                 them for `when`, two rules for `clean`",
            )),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Subject::Nothing => "",
            Subject::Dir => "dir",
            Subject::File => "file",
        }
    }
}

/// Where an expression stands, which decides what it may say.
#[derive(Clone, Copy)]
pub(super) struct Scope {
    pub subject: Subject,
    /// In `clean`, where the match itself is a value and there are actions.
    acting: bool,
}

/// A compiled expression, by its type.
enum Value {
    Bool(Test),
    Integer(u64),
    Size(Reads, Ask<u64>),
    Duration(Duration),
    /// A duration too, but one that is only ever compared: whether anything is
    /// newer than a moment can be answered at the first thing that is.
    Age,
    /// A string written in the expression.
    Literal(String),
    Text(Ask<String>),
    Path(Ask<PathBuf>),
    /// The match, in `clean`.
    Itself,
    Entries(Selection),
    Action(Step),
}

impl Value {
    fn type_name(&self) -> &'static str {
        match self {
            Value::Bool(_) => "a condition",
            Value::Integer(_) => "a number",
            Value::Size(..) => "a size",
            Value::Duration(_) | Value::Age => "a duration",
            Value::Literal(_) | Value::Text(_) => "a string",
            Value::Path(_) => "a path",
            Value::Itself => "the match",
            Value::Entries(_) => "entries",
            Value::Action(_) => "an action",
        }
    }
}

/// What a name belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    /// A function on its own: `beside(…)`.
    Nothing,
    /// The match, written `dir` or `file`.
    Match,
    Disk,
    Git,
    /// In `clean` alone, as are the entries below.
    Cargo,
    Entries,
    /// `<string>.matches(…)`, and of a path alike.
    Text,
}

/// What a name comes to.
#[derive(Clone, Copy)]
enum Gives {
    /// A value, written without parentheses.
    Property(fn() -> Value),
    /// A question with one glob, handed what it was called on.
    Glob(fn(&str, Option<Value>) -> Result<Value, String>),
    /// Anything else in parentheses, in `clean` alone.
    Call(fn(Option<Value>, &mut Args<'_>) -> Result<Value, ExprError>),
}

/// The arguments of a call, taken one by one. What is left over is refused.
pub(super) struct Args<'a> {
    pub left: Vec<&'a Arg>,
    call: &'a Node,
    usage: &'static str,
    pub scope: Scope,
}

impl Args<'_> {
    /// The next one without a name.
    fn next(&mut self) -> Result<Option<(Value, Range<usize>)>, ExprError> {
        self.take(None)
    }

    fn take(&mut self, name: Option<&str>) -> Result<Option<(Value, Range<usize>)>, ExprError> {
        let at = |arg: &&Arg| arg.name.as_deref() == name;
        let Some(found) = self.left.iter().position(at) else {
            return Ok(None);
        };
        let node = &self.left.remove(found).value;
        Ok(Some((value(node, self.scope)?, node.at.clone())))
    }

    /// `under=5G` and the like: a size written here.
    fn size(&mut self, name: &str) -> Result<Option<u64>, ExprError> {
        let at = self
            .left
            .iter()
            .find(|arg| arg.name.as_deref() == Some(name));
        let Some(node) = at.map(|arg| &arg.value) else {
            return Ok(None);
        };
        let Kind::Size(bytes) = node.kind else {
            return Err(ExprError::new(
                node.at.clone(),
                format!("`{name}` is a size written here, such as `5G`"),
            ));
        };
        self.take(Some(name))?;
        Ok(Some(bytes))
    }

    pub fn misused(&self) -> ExprError {
        ExprError::new(self.call.at.clone(), format!("write {}", self.usage))
    }
}

struct Row {
    on: On,
    name: &'static str,
    gives: Gives,
}

impl Row {
    fn acts(&self) -> bool {
        matches!(self.on, On::Cargo | On::Entries)
            || ["remove", "entries", "paths_from", "run"].contains(&self.name)
    }

    fn usage(&self) -> &'static str {
        match self.name {
            "remove" => "`remove(dir)` or `remove(entries(\"…\"))`",
            "run" => "`run(\"program\", \"argument\", …)`",
            "entries" => "`entries(\"…\")`",
            "paths_from" => "`paths_from(\"program\", \"argument\", …)`",
            "older" => "`.older(30d)`",
            "except" => "`.except(newest=3)` or `.except(under=5G)`",
            _ => "`cargo.unused(3d)`, `cargo.unused(under=10G)` or both",
        }
    }
}

const ROWS: &[Row] = &[
    Row {
        on: On::Match,
        name: "name",
        gives: Gives::Property(|| Value::Text(Arc::new(name_of))),
    },
    Row {
        on: On::Match,
        name: "path",
        gives: Gives::Property(|| Value::Path(Arc::new(|asked| Some(asked.path.to_path_buf())))),
    },
    Row {
        on: On::Match,
        name: "parent",
        gives: Gives::Property(|| {
            Value::Path(Arc::new(|asked| asked.path.parent().map(PathBuf::from)))
        }),
    },
    Row {
        on: On::Match,
        name: "age",
        gives: Gives::Property(|| Value::Age),
    },
    Row {
        on: On::Match,
        name: "size",
        gives: Gives::Property(|| {
            Value::Size(CONTENTS, Arc::new(|asked| asked.facts.contents.allocated()))
        }),
    },
    Row {
        on: On::Disk,
        name: "free",
        gives: Gives::Property(|| {
            Value::Size(
                VOLUME,
                Arc::new(|asked| asked.facts.outside?.free_space(asked.path)),
            )
        }),
    },
    Row {
        on: On::Git,
        name: "clean",
        gives: Gives::Property(|| {
            Value::Bool(Test::new(REPOSITORY, |asked| {
                asked.facts.outside?.clean_repo(asked.path)
            }))
        }),
    },
    Row {
        on: On::Nothing,
        name: "beside",
        gives: Gives::Glob(|pattern, _| {
            if pattern.contains(['/', '\\']) {
                return Err("a name beside the match, so no `/` in it".into());
            }
            Ok(Value::Bool(beside(matcher(pattern)?)))
        }),
    },
    Row {
        on: On::Nothing,
        name: "contains",
        gives: Gives::Glob(|pattern, _| {
            let wanted = inside(pattern)?;
            Ok(Value::Bool(Test::new(CONTENTS, move |asked| {
                let contents = asked.facts.contents;
                contents.contains(&|inside, is_dir| wanted.accepts(inside, is_dir))
            })))
        }),
    },
    Row {
        on: On::Nothing,
        name: "entries",
        gives: Gives::Glob(|pattern, _| {
            Ok(Value::Entries(Selection {
                from: Source::Fitting(inside(pattern)?),
                narrowed: Vec::new(),
            }))
        }),
    },
    Row {
        on: On::Nothing,
        name: "paths_from",
        gives: Gives::Call(|_, args| {
            Ok(Value::Entries(Selection {
                from: Source::Listed(Listing::new(args)?),
                narrowed: Vec::new(),
            }))
        }),
    },
    Row {
        on: On::Nothing,
        name: "remove",
        gives: Gives::Call(|_, args| match args.next()? {
            Some((Value::Itself, _)) => Ok(Value::Action(Step::Whole)),
            Some((Value::Entries(entries), _)) => Ok(Value::Action(Step::Entries(entries))),
            Some((other, at)) => Err(ExprError::new(
                at,
                format!(
                    "{}; what is removed is the match or `entries(\"…\")` in it",
                    other.type_name()
                ),
            )),
            None => Err(args.misused()),
        }),
    },
    Row {
        on: On::Nothing,
        name: "run",
        gives: Gives::Call(|_, args| Ok(Value::Action(Step::Run(Run::new(args)?)))),
    },
    Row {
        on: On::Entries,
        name: "older",
        gives: Gives::Call(|of, args| match args.next()? {
            Some((Value::Duration(age), _)) => narrowed(of, Narrowed::Older(age), args),
            _ => Err(args.misused()),
        }),
    },
    Row {
        on: On::Entries,
        name: "except",
        gives: Gives::Call(|of, args| {
            if let Some(limit) = args.size("under")? {
                return narrowed(of, Narrowed::ExceptUnder(limit), args);
            }
            match args.take(Some("newest"))? {
                Some((Value::Integer(count), _)) => {
                    narrowed(of, Narrowed::ExceptNewest(count), args)
                }
                _ => Err(args.misused()),
            }
        }),
    },
    Row {
        on: On::Cargo,
        name: "unused",
        gives: Gives::Call(|_, args| {
            let unused_for = match args.next()? {
                Some((Value::Duration(age), _)) => Some(age),
                None => None,
                Some(_) => return Err(args.misused()),
            };
            let sweep = Sweep {
                unused_for,
                keep_under: args.size("under")?,
            };
            if sweep == Sweep::default() {
                return Err(args.misused());
            }
            Ok(Value::Action(Step::Cargo(sweep)))
        }),
    },
    Row {
        on: On::Text,
        name: "matches",
        gives: Gives::Glob(|pattern, of| {
            let wanted = matcher(pattern)?;
            Ok(Value::Bool(match of {
                Some(Value::Literal(text)) => {
                    let matched = wanted.is_match(text);
                    Test::new(NOTHING, move |_| Some(matched))
                }
                Some(Value::Text(text)) => Test::new(NOTHING, move |asked| {
                    text(asked).map(|text| wanted.is_match(text))
                }),
                Some(Value::Path(path)) => Test::new(NOTHING, move |asked| {
                    path(asked).map(|path| wanted.is_match(path))
                }),
                _ => return Err("only a string or a path is matched".into()),
            }))
        }),
    },
];

fn name_of(asked: &Asked<'_>) -> Option<String> {
    asked.path.file_name()?.to_str().map(str::to_owned)
}

fn matcher(pattern: &str) -> Result<GlobMatcher, String> {
    if pattern.is_empty() {
        return Err("an empty pattern matches nothing".into());
    }
    if pattern
        .split(['/', '\\'])
        .any(|component| component == "..")
    {
        return Err("a pattern may not climb with `..`".into());
    }
    Ok(glob(pattern)?.compile_matcher())
}

/// A pattern for what is in the match.
fn inside(pattern: &str) -> Result<Inside, String> {
    let (bare, dir_only) = match pattern.strip_suffix('/') {
        Some(bare) => (bare, true),
        None => (pattern, false),
    };
    Ok(Inside {
        glob: Arc::new(matcher(bare)?),
        dir_only,
    })
}

fn narrowed(of: Option<Value>, by: Narrowed, args: &Args<'_>) -> Result<Value, ExprError> {
    let Some(Value::Entries(mut entries)) = of else {
        return Err(args.misused());
    };
    entries.narrowed.push(by);
    Ok(Value::Entries(entries))
}

/// Check that `node` is an action, and compile it.
pub(super) fn action(node: &Node, subject: Subject) -> Result<Step, ExprError> {
    let scope = Scope {
        subject,
        acting: true,
    };
    match value(node, scope)? {
        Value::Action(step) => Ok(step),
        other => Err(ExprError::new(
            node.at.clone(),
            format!(
                "this is {}, and `clean` says what is done: `remove(…)`, `run(…)` or `cargo.unused(…)`",
                other.type_name()
            ),
        )),
    }
}

/// What `node` is, for saying that something else is wanted.
pub(super) fn asked_for(node: &Node, scope: Scope) -> Result<&'static str, ExprError> {
    value(node, scope).map(|value| value.type_name())
}

/// Check that `node` is a condition, and compile it.
pub(super) fn condition(node: &Node, subject: Subject) -> Result<Test, ExprError> {
    truth(
        node,
        Scope {
            subject,
            acting: false,
        },
    )
}

fn truth(node: &Node, scope: Scope) -> Result<Test, ExprError> {
    match value(node, scope)? {
        Value::Bool(test) => Ok(test),
        other => Err(ExprError::new(
            node.at.clone(),
            format!(
                "a condition is expected here, and this is {}",
                other.type_name()
            ),
        )),
    }
}

fn value(node: &Node, scope: Scope) -> Result<Value, ExprError> {
    let refuse = |message: String| Err(ExprError::new(node.at.clone(), message));
    Ok(match &node.kind {
        Kind::Bool(yes) => {
            let yes = *yes;
            Value::Bool(Test::new(NOTHING, move |_| Some(yes)))
        }
        Kind::Integer(value) => Value::Integer(*value),
        Kind::Size(bytes) => {
            let bytes = *bytes;
            Value::Size(NOTHING, Arc::new(move |_| Some(bytes)))
        }
        Kind::Duration(duration) => Value::Duration(*duration),
        Kind::Text(text) => Value::Literal(text.clone()),
        Kind::Not(inner) => Value::Bool(truth(inner, scope)?.negated()),
        Kind::And(l, r) => Value::Bool(truth(l, scope)?.and(truth(r, scope)?)),
        Kind::Or(l, r) => Value::Bool(truth(l, scope)?.or(truth(r, scope)?)),
        Kind::Compare(op, l, r) => Value::Bool(compare(*op, l, r, scope)?),
        Kind::Name(name) => {
            if let Some(on) = named(name, scope, &node.at)? {
                if on == On::Match && scope.acting {
                    return Ok(Value::Itself);
                }
                let of = names_on(on);
                return refuse(format!("`{name}` alone is no value; it has {of}"));
            }
            if ROWS
                .iter()
                .any(|row| row.on == On::Nothing && row.name == name)
            {
                return refuse(format!(
                    "`{name}` is called with a pattern: `{name}(\"…\")`"
                ));
            }
            return refuse(unknown(name, scope));
        }
        Kind::Call(name, args) => {
            let Some(row) = find(On::Nothing, name) else {
                return refuse(unknown(name, scope));
            };
            if ["contains", "entries", "paths_from"].contains(&name.as_str())
                && scope.subject == Subject::File
            {
                return refuse("the part matches files, and nothing is in a file".into());
            }
            if ["remove", "entries", "paths_from"].contains(&name.as_str())
                && scope.subject == Subject::Nothing
            {
                return refuse("the rule has no `parts`, so there is nothing to remove".into());
            }
            called(row, None, Some(args), node, scope)?
        }
        Kind::Member(of, name, args) => {
            let on = match &of.kind {
                Kind::Name(of_name) => named(of_name, scope, &of.at)?,
                _ => None,
            };
            let (on, of_value, of_type) = match on {
                Some(on) => (on, None, format!("`{of}`")),
                None => {
                    let value = value(of, scope)?;
                    let type_name = value.type_name();
                    let on = match value {
                        Value::Literal(_) | Value::Text(_) | Value::Path(_) => On::Text,
                        Value::Entries(_) => On::Entries,
                        _ => return refuse(format!("{type_name} has nothing to ask with `.`")),
                    };
                    (on, Some(value), type_name.to_owned())
                }
            };
            let Some(row) = find(on, name) else {
                return refuse(format!(
                    "{of_type} has no `{name}`; it has {}",
                    names_on(on)
                ));
            };
            called(row, of_value, args.as_deref(), node, scope)?
        }
        Kind::List(_) | Kind::Map(_) => {
            return refuse("nothing here takes a list or a map".into());
        }
    })
}

fn find(on: On, name: &str) -> Option<&'static Row> {
    ROWS.iter().find(|row| row.on == on && row.name == name)
}

/// `dir`, `disk` and the like, which hold values and are none.
fn named(name: &str, scope: Scope, at: &Range<usize>) -> Result<Option<On>, ExprError> {
    Ok(match name {
        "dir" | "file" if name == scope.subject.word() => Some(On::Match),
        "dir" | "file" if scope.subject == Subject::Nothing => {
            return Err(ExprError::new(
                at.clone(),
                "the rule has no `parts`, so there is no match to speak of",
            ));
        }
        "dir" => {
            return Err(ExprError::new(
                at.clone(),
                "the part matches files: write `file`, or end every pattern of `includes` with `/`",
            ));
        }
        "file" => {
            return Err(ExprError::new(
                at.clone(),
                "the part matches directories: write `dir`",
            ));
        }
        "disk" => Some(On::Disk),
        "git" => Some(On::Git),
        "cargo" if scope.acting && scope.subject == Subject::Dir => Some(On::Cargo),
        _ => None,
    })
}

fn names_on(on: On) -> String {
    let names: Vec<_> = ROWS
        .iter()
        .filter(|row| row.on == on)
        .map(|row| format!("`{}`", row.name))
        .collect();
    names.join(", ")
}

fn unknown(name: &str, scope: Scope) -> String {
    let functions: Vec<_> = ROWS
        .iter()
        .filter(|row| row.on == On::Nothing && row.acts() == scope.acting)
        .map(|row| format!("`{}`", row.name))
        .collect();
    let functions = functions.join(", ");
    if scope.acting {
        return format!("`{name}` is not known in `clean`; there are {functions} and `cargo`");
    }
    let word = scope.subject.word();
    format!("`{name}` is not known; there are `{word}`, `disk`, `git`, {functions}")
}

fn called(
    row: &Row,
    of: Option<Value>,
    args: Option<&[Arg]>,
    node: &Node,
    scope: Scope,
) -> Result<Value, ExprError> {
    let name = row.name;
    let refuse = |at: &Range<usize>, message: String| Err(ExprError::new(at.clone(), message));
    if row.acts() && !scope.acting {
        let message = format!("`{name}` belongs in the rule's `clean`: `when` only asks");
        return refuse(&node.at, message);
    }
    match (row.gives, args) {
        (Gives::Property(give), None) => Ok(give()),
        (Gives::Property(_), Some(_)) => {
            refuse(&node.at, format!("`{name}` is written without parentheses"))
        }
        (Gives::Glob(build), Some([arg])) => {
            if let Some(given) = &arg.name {
                return refuse(&arg.value.at, format!("`{name}` has no argument `{given}`"));
            }
            let Kind::Text(pattern) = &arg.value.kind else {
                return refuse(
                    &arg.value.at,
                    format!("`{name}` takes a pattern written here, in double quotes"),
                );
            };
            build(pattern, of).or_else(|message| refuse(&arg.value.at, message))
        }
        (Gives::Call(call), args) => {
            let mut args = Args {
                left: args.unwrap_or_default().iter().collect(),
                call: node,
                usage: row.usage(),
                scope,
            };
            let value = call(of, &mut args)?;
            if args.left.is_empty() {
                Ok(value)
            } else {
                Err(args.misused())
            }
        }
        (Gives::Glob(_), _) => refuse(
            &node.at,
            format!("`{name}` takes one pattern: `{name}(\"…\")`"),
        ),
    }
}

fn compare(op: Op, l: &Node, r: &Node, scope: Scope) -> Result<Test, ExprError> {
    let (left, right) = (value(l, scope)?, value(r, scope)?);
    let ordered = !matches!(op, Op::Equal | Op::Unequal);
    match (left, right) {
        (Value::Integer(a), Value::Integer(b)) => {
            Ok(Test::new(NOTHING, move |_| Some(holds(op, &a, &b))))
        }
        (Value::Size(ra, a), Value::Size(rb, b)) => Ok(Test::new(ra | rb, move |asked| {
            Some(holds(op, &a(asked)?, &b(asked)?))
        })),
        (Value::Duration(a), Value::Duration(b)) => {
            Ok(Test::new(NOTHING, move |_| Some(holds(op, &a, &b))))
        }
        (Value::Age, Value::Duration(than)) => Ok(aged(op, than)),
        (Value::Duration(than), Value::Age) => Ok(aged(op.flipped(), than)),
        (Value::Age, Value::Age) => Err(ExprError::new(
            r.at.clone(),
            "an age is compared with a duration written here, such as `30d`",
        )),
        (left @ (Value::Bool(_) | Value::Path(_)), _) => Err(ExprError::new(
            l.at.clone(),
            match left {
                Value::Bool(_) => "a condition is not compared: write it alone, or with `not`",
                _ => "a path is not compared: ask it with `.matches(\"…\")`",
            },
        )),
        (
            left @ (Value::Literal(_) | Value::Text(_)),
            right @ (Value::Literal(_) | Value::Text(_)),
        ) => {
            if ordered {
                return Err(ExprError::new(
                    l.at.start..r.at.end,
                    "strings are compared with `==` and `!=` alone",
                ));
            }
            let (a, b) = (text(left), text(right));
            Ok(Test::new(NOTHING, move |asked| {
                let same = same_name(&a(asked)?, &b(asked)?);
                Some(same == (op == Op::Equal))
            }))
        }
        (left, right) => Err(ExprError::new(
            r.at.clone(),
            format!("{}, and `{l}` is {}", right.type_name(), left.type_name()),
        )),
    }
}

fn text(value: Value) -> Ask<String> {
    match value {
        Value::Text(ask) => ask,
        Value::Literal(text) => Arc::new(move |_| Some(text.clone())),
        _ => Arc::new(|_| None),
    }
}

/// As the globs do: names differing in case alone are one name on Windows.
fn same_name(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn holds<T: Ord>(op: Op, a: &T, b: &T) -> bool {
    match op {
        Op::Less => a < b,
        Op::AtMost => a <= b,
        Op::More => a > b,
        Op::AtLeast => a >= b,
        Op::Equal => a == b,
        Op::Unequal => a != b,
    }
}

/// The match's age against `than`, each from the one question a walk answers.
fn aged(op: Op, than: Duration) -> Test {
    let at_least = || at_least_as_old_as(than);
    let more = || older_than(than);
    match op {
        Op::AtLeast => at_least(),
        Op::Less => at_least().negated(),
        Op::More => more(),
        Op::AtMost => more().negated(),
        Op::Equal => at_least().and(more().negated()),
        Op::Unequal => at_least().negated().or(more()),
    }
}

const _: () = assert!(LISTING < CONTENTS && CONTENTS < VOLUME && VOLUME < REPOSITORY);
