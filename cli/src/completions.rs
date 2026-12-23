//! Tab completion, answered by the program itself.
//!
//! What a shell is given is a stub that calls `disk-tools` back on every Tab.
//! The commands and flags are read from the clap tree of the program installed,
//! so nothing is generated that an update could leave stale, and a value can be
//! what is on *this* machine — the versions installed.
//!
//! **A Tab reads the disk and nothing else.** No request to the release set: it
//! would run on a keystroke, unasked, and a slow server would hang the prompt.
//! An answer that cannot be had is an empty one, since there is nobody to tell.

use crate::args::Args;
use crate::config::{self, Config, Tags};
use crate::env;
use clap::CommandFactory;
use clap_complete::engine::CompletionCandidate;
use clap_complete::env::{CompleteEnv, Shells};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::PathBuf;

/// Says that a run is the stub asking. Not clap's default `COMPLETE`: any
/// program may export that, and every `disk-tools` under it would print
/// candidates instead of doing its work, and exit 0.
const VAR: &str = "DISK_TOOLS_COMPLETE";

const PROGRAM: &str = "disk-tools";

/// Answer the stub and exit; in any other run, do nothing.
pub fn answer_if_asked() {
    CompleteEnv::with_factory(Args::command).var(VAR).complete();
}

pub fn shells() -> Vec<&'static str> {
    Shells::builtins().names().collect()
}

/// The stub for one of [`shells`].
pub fn registration(shell: &str) -> String {
    let mut out = Vec::new();
    // By name, not by path: the stub then follows `version set` and PATH.
    if let Some(completer) = Shells::builtins().completer(shell) {
        let _ = completer.write_registration(VAR, PROGRAM, PROGRAM, PROGRAM, &mut out);
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `version add`: what is published is the server's to say.
pub fn to_add(typed: &OsStr) -> Vec<CompletionCandidate> {
    starting(typed, vec![latest("the newest release published")])
}

/// `version set`: what is installed, newest first.
pub fn to_set(typed: &OsStr) -> Vec<CompletionCandidate> {
    let mut all = installed(typed, true);
    all.push(latest("the newest release installed"));
    starting(typed, all)
}

/// `version remove`: the one in use is refused, so it is not offered.
pub fn to_remove(typed: &OsStr) -> Vec<CompletionCandidate> {
    starting(typed, installed(typed, false))
}

/// `--rule`: the rules of the config this line would read.
pub fn rules() -> Vec<CompletionCandidate> {
    let Some((config, dup)) = config_of_the_line() else {
        return Vec::new();
    };
    let named = |name: &str, enabled: bool| {
        CompletionCandidate::new(name).help((!enabled).then(|| "off in the file".into()))
    };
    if dup {
        let rules = config.duplicate_rules.iter();
        rules.map(|r| named(&r.name, r.enabled)).collect()
    } else {
        let rules = config.rules.iter();
        rules.map(|r| named(&r.name, r.enabled)).collect()
    }
}

/// `--tag`, each with the rules it selects.
pub fn tags() -> Vec<CompletionCandidate> {
    let Some((config, dup)) = config_of_the_line() else {
        return Vec::new();
    };
    let tagged: &Tags = if dup {
        &config.duplicate_tags
    } else {
        &config.rule_tags
    };
    let mut by_tag: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (rule, tags) in tagged {
        for tag in tags {
            by_tag.entry(tag).or_default().push(rule);
        }
    }
    by_tag
        .into_iter()
        .map(|(tag, rules)| CompletionCandidate::new(tag).help(Some(rules.join(", ").into())))
        .collect()
}

/// The config the command being typed would read, and whether it says `--dup`.
///
/// A candidate function is told the word being typed and nothing about the rest
/// of the line. The stub passes the whole line as this process's arguments.
fn config_of_the_line() -> Option<(Config, bool)> {
    let line: Vec<_> = std::env::args_os().collect();
    let named = line.iter().enumerate().find_map(|(at, word)| {
        if word == "--config" {
            return line.get(at + 1).map(PathBuf::from);
        }
        word.to_str()?.strip_prefix("--config=").map(PathBuf::from)
    });
    let config = config::load(named.as_deref(), &env::user_dirs(), env::xdg_config_home()).ok()?;
    Some((config, line.iter().any(|word| word == "--dup")))
}

fn starting(typed: &OsStr, mut all: Vec<CompletionCandidate>) -> Vec<CompletionCandidate> {
    let typed = typed.to_string_lossy();
    all.retain(|one| one.get_value().to_string_lossy().starts_with(&*typed));
    all
}

fn latest(help: &'static str) -> CompletionCandidate {
    CompletionCandidate::new("latest").help(Some(help.into()))
}

fn installed(typed: &OsStr, with_current: bool) -> Vec<CompletionCandidate> {
    let Some(home) = env::version_home() else {
        return Vec::new();
    };
    // Both `0.8.0` and `v0.8.0` are accepted, so both complete.
    let bare = typed
        .as_encoded_bytes()
        .first()
        .is_some_and(u8::is_ascii_digit);
    let current = home.current();
    home.installed()
        .unwrap_or_default()
        .into_iter()
        .rev()
        .filter(|release| with_current || current != Some(*release))
        .map(|release| {
            let name = release.to_string();
            let name = if bare { &name[1..] } else { &name };
            let state = (current == Some(release)).then_some("in use");
            CompletionCandidate::new(name).help(state.map(Into::into))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shell_offered_has_a_stub_that_calls_the_program_back() {
        assert!(!shells().is_empty());
        for shell in shells() {
            let stub = registration(shell);
            assert!(stub.contains(VAR), "{shell}: {stub}");
            assert!(stub.contains(PROGRAM), "{shell}: {stub}");
            assert!(!stub.contains("--json"), "{shell} carries the flags");
        }
    }
}
