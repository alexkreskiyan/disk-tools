//! `run(…)`: a command, as the rule wrote it and as one match makes it.

use super::check::{Args, Scope, Subject, asked_for};
use super::parse::{Arg, ExprError, Kind, Node};
use crate::clean::Command;
use crate::rules::{UserDirs, user_path};
use std::path::Path;
use std::time::Duration;

/// Longer than any cleanup, and shorter than a month: `10m` is ten of those.
const LONGEST: Duration = Duration::from_secs(24 * 60 * 60);

/// One argument, before the match is known.
#[derive(Clone)]
enum Word {
    Text(String),
    Path,
    Parent,
    Name,
    /// `path("~/…")`, until the rules are compiled for a user.
    User(String),
    Joined(Box<Word>, Box<Word>),
}

#[derive(Clone)]
pub(crate) struct Run {
    program: Word,
    args: Vec<Word>,
    dir: Option<Word>,
    env: Vec<(String, Word)>,
    timeout: Option<Duration>,
    if_ok: Vec<Word>,
}

impl Run {
    pub(super) fn new(args: &mut Args<'_>) -> Result<Self, ExprError> {
        let scope = args.scope;
        let given = std::mem::take(&mut args.left);
        let Some(first) = given.first().filter(|arg| arg.name.is_none()) else {
            return Err(args.misused());
        };
        let mut run = Run {
            program: program(&first.value, scope)?,
            args: Vec::new(),
            dir: None,
            env: Vec::new(),
            timeout: None,
            if_ok: Vec::new(),
        };
        let mut named: Vec<&str> = Vec::new();
        for Arg { name, value } in &given[1..] {
            let Some(name) = name.as_deref() else {
                run.args.push(word(value, scope)?);
                continue;
            };
            let refuse = |message: &str| Err(ExprError::new(value.at.clone(), message));
            if named.contains(&name) {
                return refuse(&format!("`{name}` is said twice"));
            }
            named.push(name);
            match (name, &value.kind) {
                ("in", _) => run.dir = Some(word(value, scope)?),
                ("env", Kind::Map(items)) => {
                    for (key, value) in items {
                        run.env.push((key.clone(), word(value, scope)?));
                    }
                }
                ("env", _) => return refuse("`env` is a map: `{NAME=\"value\"}`"),
                ("timeout", Kind::Duration(limit)) if *limit <= LONGEST => {
                    run.timeout = Some(*limit);
                }
                ("timeout", Kind::Duration(_)) => {
                    return refuse("at most a day; `m` is a month here, and minutes are `min`");
                }
                ("timeout", _) => return refuse("`timeout` is a duration, such as `10min`"),
                ("if_ok", Kind::List(items)) if !items.is_empty() => {
                    run.if_ok.push(program(&items[0], scope)?);
                    for item in &items[1..] {
                        run.if_ok.push(word(item, scope)?);
                    }
                }
                ("if_ok", _) => return refuse("`if_ok` is a command: `[\"docker\", \"info\"]`"),
                _ => {
                    return refuse(&format!(
                        "a command has no `{name}`; it has `in`, `env`, `timeout`, `if_ok`"
                    ));
                }
            }
        }
        Ok(run)
    }

    /// Put this user's directories in. The token that names none comes back, and
    /// the rule cannot run on this machine.
    pub(super) fn settle(&mut self, dirs: &UserDirs, matches: bool) -> Result<(), String> {
        if self.dir.is_none() && !matches {
            self.dir = Some(Word::User("~".into()));
        }
        let words = [&mut self.program]
            .into_iter()
            .chain(&mut self.args)
            .chain(&mut self.dir)
            .chain(self.env.iter_mut().map(|(_, word)| word))
            .chain(&mut self.if_ok);
        for word in words {
            word.settle(dirs)?;
        }
        Ok(())
    }

    /// The command for one match, or `None` when a path in it is not text and no
    /// argument can carry it.
    pub fn command(&self, path: &Path, is_dir: bool) -> Option<Command> {
        let all = |words: &[Word]| -> Option<Vec<String>> {
            words.iter().map(|word| word.of(path)).collect()
        };
        let env = self.env.iter();
        Some(Command {
            program: self.program.of(path)?,
            args: all(&self.args)?,
            dir: match &self.dir {
                Some(dir) => dir.of(path)?.into(),
                None if is_dir => path.to_path_buf(),
                None => path.parent()?.to_path_buf(),
            },
            env: env
                .map(|(name, word)| Some((name.clone(), word.of(path)?)))
                .collect::<Option<_>>()?,
            timeout_secs: self.timeout.map(|limit| limit.as_secs()),
            if_ok: all(&self.if_ok)?,
        })
    }
}

impl Word {
    fn settle(&mut self, dirs: &UserDirs) -> Result<(), String> {
        match self {
            Word::User(written) => {
                let found = user_path(written, dirs);
                let text = found.and_then(|path| path.to_str().map(str::to_owned));
                *self = Word::Text(text.ok_or_else(|| written.clone())?);
                Ok(())
            }
            Word::Joined(a, b) => a.settle(dirs).and_then(|()| b.settle(dirs)),
            _ => Ok(()),
        }
    }

    fn of(&self, path: &Path) -> Option<String> {
        let text = |path: &Path| path.to_str().map(str::to_owned);
        match self {
            Word::Text(text) => Some(text.clone()),
            Word::Path => text(path),
            Word::Parent => text(path.parent()?),
            Word::Name => text(Path::new(path.file_name()?)),
            // `settle` came first; without it there is no answer.
            Word::User(_) => None,
            Word::Joined(a, b) => Some(a.of(path)? + &b.of(path)?),
        }
    }
}

/// The program: a name looked for on `PATH`, or a whole path. One relative to the
/// working directory would be whatever lies in the match.
fn program(node: &Node, scope: Scope) -> Result<Word, ExprError> {
    if let Kind::Text(text) = &node.kind
        && (text.is_empty() || (text.contains(['/', '\\']) && !Path::new(text).is_absolute()))
    {
        return Err(ExprError::new(
            node.at.clone(),
            "a program is a name on `PATH`, a full path, or `path(\"~/…\")`",
        ));
    }
    match word(node, scope)? {
        found @ (Word::Text(_) | Word::User(_)) => Ok(found),
        _ => Err(ExprError::new(
            node.at.clone(),
            "the program is named in the rule, and not taken from the match",
        )),
    }
}

/// An argument: a string, the match, something of its path, or `path("~/…")`.
fn word(node: &Node, scope: Scope) -> Result<Word, ExprError> {
    let itself = |of: &Node| matches!(&of.kind, Kind::Name(name) if name == scope.subject.word());
    let one = |args: &[Arg]| match args {
        [Arg { name: None, value }] => Some(value.clone()),
        _ => None,
    };
    match &node.kind {
        Kind::Text(text) => return Ok(Word::Text(text.clone())),
        Kind::Name(_) if itself(node) => return Ok(Word::Path),
        Kind::Member(of, name, None) if itself(of) => match name.as_str() {
            "path" => return Ok(Word::Path),
            "parent" => return Ok(Word::Parent),
            "name" => return Ok(Word::Name),
            _ => {}
        },
        Kind::Member(of, name, Some(args)) if name == "then" => {
            let Some(next) = one(args) else {
                let message = "write `\"--dir=\".then(dir.path)`";
                return Err(ExprError::new(node.at.clone(), message));
            };
            return Ok(Word::Joined(
                Box::new(word(of, scope)?),
                Box::new(word(&next, scope)?),
            ));
        }
        Kind::Call(name, args) if name == "path" => {
            let written = one(args).map(|arg| arg.kind);
            if let Some(Kind::Text(text)) = written
                && (text.starts_with(['~', '%']) || Path::new(&text).is_absolute())
            {
                return Ok(Word::User(text));
            }
            let message = "write `path(\"~/…\")`, or a full path in it";
            return Err(ExprError::new(node.at.clone(), message));
        }
        _ => {}
    }
    // Whatever is wrong inside it is the better answer.
    let found = asked_for(node, scope)?;
    let word = match scope.subject {
        Subject::Nothing => String::new(),
        subject => format!(", `{0}`, `{0}.parent`, `{0}.name`", subject.word()),
    };
    Err(ExprError::new(
        node.at.clone(),
        format!("{found}; an argument is a string in quotes{word} or `path(\"~/…\")`"),
    ))
}

#[cfg(test)]
mod tests {
    use crate::clean::Command;
    use crate::expr::{Clean, Step};
    use crate::rules::UserDirs;
    use std::path::Path;

    fn command(text: &str, includes: &[&str], path: &str) -> Result<Command, String> {
        let includes: Vec<_> = includes.iter().map(|it| (*it).to_owned()).collect();
        let mut clean = Clean::new(&[text.to_owned()], &includes)
            .map_err(|(_, err)| format!("{}|{}", &text[err.at.clone()], err.message))?;
        let dirs = UserDirs {
            home: Some("/home/me".into()),
            ..UserDirs::default()
        };
        clean.settle(&dirs, !includes.is_empty())?;
        let [Step::Run(run)] = &clean.steps[..] else {
            panic!("{text} is no `run`");
        };
        let is_dir = includes.first().is_some_and(|it| it.ends_with('/'));
        run.command(Path::new(path), is_dir)
            .ok_or("not text".into())
    }

    #[test]
    fn the_match_is_put_into_the_command_as_whole_arguments() {
        let made = command(
            r#"run("cargo", "--dir=".then(dir.path), dir, dir.name, "x y; rm *", in=dir.parent,
                env={TARGET=dir, KIND="a"}, timeout=10min, if_ok=["cargo", "--version"])"#,
            &["**/target/"],
            "/w/my app/target",
        )
        .expect("a command");
        assert_eq!(made.program, "cargo");
        assert_eq!(
            made.args,
            [
                "--dir=/w/my app/target",
                "/w/my app/target",
                "target",
                "x y; rm *"
            ]
        );
        assert_eq!(made.dir, Path::new("/w/my app"));
        assert_eq!(made.env["TARGET"], "/w/my app/target");
        assert_eq!(made.timeout_secs, Some(600));
        assert_eq!(made.if_ok, ["cargo", "--version"]);
    }

    #[test]
    fn it_runs_in_the_match_beside_a_file_or_at_home() {
        let dir = |includes: &[&str], path| {
            let made = command(r#"run("x")"#, includes, path);
            made.expect("a command").dir
        };
        assert_eq!(dir(&["a/"], "/w/a"), Path::new("/w/a"));
        assert_eq!(dir(&["*.iso"], "/w/a.iso"), Path::new("/w"));
        assert_eq!(dir(&[], ""), Path::new("/home/me"));
        let own = command(r#"run(path("~/bin/tidy"), "-v")"#, &[], "").expect("a command");
        assert_eq!(Path::new(&own.program), Path::new("/home/me/bin/tidy"));
    }

    #[test]
    fn a_command_that_makes_no_sense_is_refused() {
        for (text, at, said) in [
            ("run()", "run()", "write `run("),
            (r#"run(in=dir)"#, "run(in=dir)", "write `run("),
            (r#"run("./tidy")"#, r#""./tidy""#, "on `PATH`"),
            (r#"run("")"#, r#""""#, "on `PATH`"),
            ("run(dir.name)", "dir.name", "named in the rule"),
            (
                r#"run("x", dir.size)"#,
                "dir.size",
                "a size; an argument is",
            ),
            (r#"run("x", 3)"#, "3", "a number; an argument is"),
            (r#"run("x", dir.colour)"#, "dir.colour", "no `colour`"),
            (r#"run("x", timeout=10m)"#, "10m", "minutes are `min`"),
            (r#"run("x", timeout=5)"#, "5", "a duration"),
            (r#"run("x", cwd=dir)"#, "dir", "no `cwd`"),
            (r#"run("x", in=dir, in=dir)"#, "dir", "twice"),
            (r#"run("x", if_ok="y")"#, r#""y""#, "a command"),
            (r#"run("x", if_ok=[])"#, "[]", "a command"),
            (r#"run("x", env=["y"])"#, r#"["y"]"#, "a map"),
            (r#"run("x", path("bin"))"#, r#"path("bin")"#, "full path"),
            (r#"run("x", "a".then())"#, r#""a".then()"#, "then(dir.path)"),
        ] {
            let err = command(text, &["a/"], "/w/a").expect_err(text);
            let (pointed, message) = err.split_once('|').expect("a place");
            assert_eq!(pointed, at, "{text}: {message}");
            assert!(message.contains(said), "{text}: {message}");
        }
        for text in [r#"run("x", dir)"#, "remove(dir)", r#"remove(entries("*"))"#] {
            let err = command(text, &[], "").expect_err(text);
            assert!(err.contains("no `parts`"), "{text}: {err}");
        }
    }
}
