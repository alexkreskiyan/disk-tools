//! Starting the commands a rule's `clean` names.
//!
//! The core decides what would be run and starts nothing. A `run` is started by
//! `clean` alone; `preview` prints the same command and stops. The dry run of a
//! `paths_from` is started by both, or the plan would not know what goes.

use disk_tools_core::{Command, Ended, Unlisted};
use std::collections::HashMap;
use std::io::{self, Read};
use std::process::{Child, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long `if_ok` may think. It asks whether something is there at all.
const ASKING: Duration = Duration::from_secs(60);

/// Runs commands one after another, and asks each `if_ok` once.
#[derive(Default)]
pub struct Runner {
    asked: HashMap<Vec<String>, Result<(), String>>,
}

impl Runner {
    pub fn run(&mut self, command: &Command) -> Ended {
        if let Err(why) = self.may(command) {
            return Ended::Skipped(why);
        }

        eprintln!("disk-tools: running {}", shown(command));
        let mut starting = prepared(command);
        // stdout is for the report, which may be JSON.
        starting.stdout(io::stderr());
        let limit = command.timeout_secs.map(Duration::from_secs);
        match finish(&mut starting, limit) {
            Ok(Some(status)) if status.success() => Ended::Done,
            Ok(Some(status)) => Ended::Failed(status.to_string()),
            Ok(None) => Ended::Failed("stopped, having run out of `timeout`".into()),
            Err(err) => match unstarted(command, &err) {
                Unlisted::Skipped(why) => Ended::Skipped(why),
                Unlisted::Failed(why) => Ended::Failed(why),
            },
        }
    }

    /// Does its `if_ok` let it start?
    fn may(&mut self, command: &Command) -> Result<(), String> {
        if command.if_ok.is_empty() {
            return Ok(());
        }
        let asked = self.asked.entry(command.if_ok.clone());
        asked.or_insert_with(|| ask(command)).clone()
    }
}

/// Runs the commands of `paths_from`, each once however many matches ask the
/// same: two parts of a rule may each take their share of one list.
#[derive(Default)]
pub struct Lister {
    runner: Runner,
    said: Vec<(Command, Result<String, Unlisted>)>,
}

impl Lister {
    pub fn ask(&mut self, command: &Command) -> Result<String, Unlisted> {
        if let Some((_, said)) = self.said.iter().find(|(asked, _)| asked == command) {
            return said.clone();
        }
        let said = match self.runner.may(command) {
            Ok(()) => listed(command),
            Err(why) => Err(Unlisted::Skipped(why)),
        };
        self.said.push((command.clone(), said.clone()));
        said
    }
}

/// What it prints to stdout, once it has succeeded.
fn listed(command: &Command) -> Result<String, Unlisted> {
    let shown = shown(command);
    eprintln!("disk-tools: asking {shown}");
    let failed = |why: String| Unlisted::Failed(format!("`{shown}`: {why}"));
    let mut child = prepared(command)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|err| unstarted(command, &err))?;
    // Read aside, or a full pipe would stop it and nobody could stop the wait.
    let (send, receive) = mpsc::channel();
    if let Some(mut stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut said = Vec::new();
            let read = stdout.read_to_end(&mut said).map(|_| said);
            let _ = send.send(read);
        });
    }
    match wait(child, command.timeout_secs.map(Duration::from_secs)) {
        Ok(Some(status)) if status.success() => {}
        Ok(Some(status)) => return Err(failed(status.to_string())),
        Ok(None) => return Err(failed("stopped, having run out of `timeout`".into())),
        Err(err) => return Err(failed(err.to_string())),
    }
    // Something it left running may still hold the other end.
    let said = receive
        .recv_timeout(ASKING)
        .map_err(|_| failed("ended without closing its output".into()))?
        .map_err(|err| failed(err.to_string()))?;
    String::from_utf8(said).map_err(|_| failed("what it says is not UTF-8".into()))
}

fn prepared(command: &Command) -> std::process::Command {
    let mut starting = std::process::Command::new(&command.program);
    starting
        .args(&command.args)
        .current_dir(&command.dir)
        .envs(&command.env)
        .stdin(Stdio::null());
    starting
}

/// Why it did not start.
fn unstarted(command: &Command, err: &io::Error) -> Unlisted {
    // Of the program: with a folder that is not there the system gives the same
    // answer.
    if err.kind() == io::ErrorKind::NotFound && command.dir.is_dir() {
        Unlisted::Skipped(format!("`{}` is not installed", command.program))
    } else {
        Unlisted::Failed(format!("{}: {err}", command.dir.display()))
    }
}

fn ask(command: &Command) -> Result<(), String> {
    let shown = command.if_ok.join(" ");
    let mut asking = std::process::Command::new(&command.if_ok[0]);
    asking
        .args(&command.if_ok[1..])
        .envs(&command.env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match finish(&mut asking, Some(ASKING)) {
        Ok(Some(status)) if status.success() => Ok(()),
        Ok(Some(status)) => Err(format!("`{shown}` said no ({status})")),
        Ok(None) => Err(format!("`{shown}` did not answer")),
        Err(err) => Err(format!("`{shown}`: {err}")),
    }
}

/// Wait for it, or stop it at the limit and say `None`.
///
/// Stops what was started and not what that started in turn: a group of its own
/// would reach those, and would also keep Ctrl-C from reaching any of them.
fn finish(
    command: &mut std::process::Command,
    limit: Option<Duration>,
) -> io::Result<Option<ExitStatus>> {
    wait(command.spawn()?, limit)
}

fn wait(mut child: Child, limit: Option<Duration>) -> io::Result<Option<ExitStatus>> {
    let Some(limit) = limit else {
        return child.wait().map(Some);
    };
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The command as one would type it. For reading: it is started without a shell,
/// from its arguments as they are.
pub fn shown(command: &Command) -> String {
    let words = std::iter::once(&command.program).chain(&command.args);
    let words: Vec<_> = words.map(|word| quoted(word)).collect();
    words.join(" ")
}

fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "-_./:=@%+,~\\".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::path::Path;

    fn sh(script: &str, dir: &Path) -> Command {
        Command {
            program: "sh".into(),
            args: vec!["-c".into(), script.into()],
            dir: dir.to_path_buf(),
            env: [("SAID".to_owned(), "it's $HOME".to_owned())].into(),
            timeout_secs: None,
            if_ok: Vec::new(),
        }
    }

    #[test]
    fn it_runs_in_its_folder_with_its_environment() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ended = Runner::default().run(&sh(r#"printf %s "$SAID" > out"#, dir.path()));
        assert_eq!(ended, Ended::Done);
        let out = std::fs::read_to_string(dir.path().join("out")).expect("read");
        assert_eq!(out, "it's $HOME", "no shell looked at it on the way");
    }

    #[test]
    fn how_it_ended_is_told_apart() {
        let dir = tempfile::tempdir().expect("tempdir");
        let run = |command: &Command| Runner::default().run(command);
        let failed = |ended| matches!(ended, Ended::Failed(_));

        assert!(failed(run(&sh("exit 3", dir.path()))));

        let mut slow = sh("exec sleep 30", dir.path());
        slow.timeout_secs = Some(1);
        let began = Instant::now();
        assert!(failed(run(&slow)));
        assert!(began.elapsed() < Duration::from_secs(15));

        let mut absent = sh("", dir.path());
        absent.program = "disk-tools-no-such-program".into();
        let Ended::Skipped(why) = run(&absent) else {
            panic!("a program that is not installed is no failure");
        };
        assert!(why.contains("not installed"), "{why}");

        // The folder is what is missing, and the program is there.
        assert!(failed(run(&sh("true", &dir.path().join("gone")))));
    }

    #[test]
    fn what_it_waits_for_is_asked_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let count = dir.path().join("count");
        let mut runner = Runner::default();
        let mut command = sh("echo ran >> ran", dir.path());
        let asking = format!("echo x >> '{}'; exit 1", count.display());
        command.if_ok = vec!["sh".into(), "-c".into(), asking];
        for _ in 0..3 {
            assert!(matches!(runner.run(&command), Ended::Skipped(_)));
        }
        assert_eq!(std::fs::read_to_string(count).expect("read"), "x\n");
        assert!(!dir.path().join("ran").exists());

        command.if_ok = vec!["true".into()];
        assert_eq!(runner.run(&command), Ended::Done);
    }

    #[test]
    fn it_is_shown_as_it_would_be_typed() {
        let command = sh("a 'b'", Path::new("/"));
        assert_eq!(shown(&command), r"sh -c 'a '\''b'\'''");
    }
}
