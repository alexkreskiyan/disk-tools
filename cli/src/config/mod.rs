//! The configuration file: where it lives, what it may say, and what it means.
//!
//! `disk_tools_core::ScanOptions` states the rule this module exists to keep:
//! the core reads no config and consults no environment. So the file is found,
//! read, validated and converted **here**, and the core is handed values.
//!
//! Two things about the shape below are deliberate rather than incidental.
//!
//! **The file's rule schema is not the core's [`Rule`].** A rule in the file must
//! name a `root`, so that `clean` with no path knows what to walk; the core type
//! allows `None`, because the built-in rules genuinely apply wherever the scan
//! goes. [`RuleEntry`] is the bridge, and `root = "*"` is how the file spells the
//! permissive case.
//!
//! **A malformed file stops the program; an unfamiliar key does not.** A syntax
//! error or a rule missing its `includes` means the user's intent is unknown,
//! and guessing about the input to a delete operation is not on. An unknown key
//! is far more likely a typo or a newer version's setting, and refusing to run
//! over one would make the tool brittle for no safety gained — so it is a
//! warning, naming the key so the typo is findable.

use crate::args::{parse_duration, parse_size};
use disk_tools_core::{
    Clean, DuplicateRule, Keep, Part, Rule, Sweep, Tier, UserDirs, When, builtin_duplicate_rules,
    builtin_rules,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// What `config init` writes, comments included.
///
/// A template rather than serialized output, because **the comments are the
/// feature**: the default config is how a user finds out what the tool matches
/// and where. Serializing [`builtin_rules`] would produce a correct file that
/// explains nothing.
///
/// The cost of a template is that it can drift from the code it documents.
/// `the_written_config_parses_back_to_the_builtin_rules` is what stops that, and
/// it is the reason this may be a string at all.
pub const DEFAULT_CONFIG: &str = r#"# disk-tools configuration.
#
# Precedence: command-line flag > this file > built-in default.
#
# One exception, and it is a limitation rather than a rule: a true/false setting
# turned on here cannot be turned back off from the command line, because a flag
# can only be passed or not passed. `--purge` and `--yes` are absent from this
# file for the same reason inverted — a file that silently deleted past the
# trash, or answered a confirmation in advance, would hide that it had. The git
# guard is settled per rule instead, by `requires-clean-repo`.
#
# The never-touch denylist is NOT here and cannot be configured.

# Walk behaviour, for `scan <PATH>` only.
scan:
  one-file-system: false

# `scan` only, and display only — none of it ever changes a total. `preview`
# and `clean` list every candidate: that list is what you act on by running the
# other verb, and a truncated one would be acting on what was never shown.
#
# Commented-out keys are the built-in defaults; uncomment to change them.
#   n: 20        # show at most this many entries. Default: all of them.
#   depth: 2     # print at most this many levels. 0 is the root alone,
#                # exactly as --depth 0 means. Default: unlimited.
report:
  min-size: "0"
  apparent: false

clean:
  require-confirmation: true   # clean refuses while confirm-tier remains
  safe: false                  # as if --safe were always passed

# `preview --dup <PATH>` / `clean --dup <PATH>`. This section says *how* that
# searches, never whether it runs: there is no key here that turns duplicates
# on, for the same reason `--purge` and `--yes` are absent from this file.
#
# `min-size` is the one that decides how much is read — below it a file is never
# opened. `keep` chooses which copy of a group stays:
#
#   oldest-created   the copy that existed first. The default, because copying
#                    makes a new inode with a new creation time, while `cp -p`,
#                    rsync and unpacking an archive all carry the *modification*
#                    time onto the copy.
#   newest-created
#   oldest-modified
#   newest-modified
#   first            the first path in byte order. Reads no metadata, so it is
#                    the only one that cannot degrade.
#
# A date the platform did not record never wins. Where no copy in a group has
# the date asked for, the other date decides and the report says so — Linux
# without statx birth times is where that happens.
#
# `keep-in` beats `keep` outright: a group with a copy under one of these roots
# keeps that copy, and `keep` then only chooses among them. Tried in order.
# `~` and `%APPDATA%` expand as in a rule's `root`.
duplicates:
  min-size: "1M"
  keep: oldest-created
  # keep-in:
  #   - ~/Photos
  #   - ~/Documents

# Rules. A rule is a **name**, what its claim **means**, and a list of **parts**.
# A node is claimed when it satisfies any one of them.
#
# List order is precedence: the first rule that claims a node wins, and a
# claimed node is never descended into. Within a rule, its parts are tried in
# order too.
#
# Everything that decides *whether* a node qualifies lives in the part, so a
# part reads on its own. What the rule carries is what a part cannot: the name
# the report groups by, and the tier that says what happens to what it claims.
#
# In a part:
#
#   root      where it applies, and what `clean` walks when given no path.
#             Use "*" for a part that applies wherever the scan goes.
#             `~`, `%LOCALAPPDATA%` and `%APPDATA%` expand from your
#             environment; a token that cannot be resolved drops the part.
#   includes  globs relative to `root`. A trailing `/` means directory only,
#             as in gitignore — which is why `**/*.pyc` matches files and
#             `**/node_modules/` does not match a file of that name.
#
#             `*` stops at a separator and `**` crosses one, also as in
#             gitignore: `*/` is the direct children of `root` and nothing
#             deeper, while `**/` is everything under it. That is why the rules
#             below are written `**/target/` — a bare `target/` would only match
#             one directly inside the root.
#   excludes  likewise relative: matched by `includes`, but left alone.
#   requires  names beside the match, each of which must find something of its
#             own. Names and not paths: there is no `/` in one. Globs, since
#             most build systems name their marker after the project — the file
#             that proves a `bin/` is .NET output is `Whatever.csproj`.
#   older-than / min-size / requires-clean-repo  the other three questions.
#   when      any other question, as an expression that has to hold:
#
#               when: dir.size > 5G and disk.free < 100G
#               when: contains("*.log") and not beside("keep")
#
#             The README lists what can be asked. It is checked when the file is
#             read, and what cannot be told is a no, under `not` as well.
#
#   sweep     take only what is unused inside a Cargo build directory, and leave
#             the directory: `{ kind: cargo, unused-for: 3d, keep-under: 10G }`.
#             Needs `tier: purge`.
#
# On the rule, `clean` says what goes when it is not the whole match:
#
#   clean: remove(entries("*/").except(newest=3))
#   clean: run("cargo", "sweep", "--time", "14", in=dir.parent)
#
# `run` starts a program, without a shell, and never under `preview`. A rule of
# `clean` alone, without `parts`, runs once.
#
#   clean: remove(paths_from("cargo", "clean", "-n", "-v", in=dir.parent))
#
# `paths_from` takes the list of what goes from a command's own dry run, and
# starts it under `preview` too.
#
# No pattern may leave its root: `..` is refused wherever it appears.
#
# Two parts are how a rule says "either of these", which one part cannot:
# `requires` is matched *all*, so listing both markers in one part demands both
# beside the node.
#
# `tier` says what `clean` does with what the rule claims. Three answers to one
# question, and an unstated tier is the cautious one:
#
#   purge     destroys it. No confirmation, and no trash — for content a single
#             command regenerates, where the trash is a chore rather than a
#             safety net, since it frees nothing until it is emptied.
#   trash     moves it to the OS trash. No confirmation.
#   confirm   nothing, until you pass --yes. The default when `tier` is absent.
#
# `enabled: false` keeps a rule in the file without running it; `--rule <name>`
# runs it once all the same. `on-request: true` is for a rule that runs only when
# `--rule` or `--tag` asks for it, and then comes before the ones below it.
# `tags: [nightly]` is what `--tag nightly` selects
# by. Either flag takes a part of what a whole run would, never anything else.
#
# `--safe` drops what needs confirming, so it keeps *both* of the others: purge
# is a stronger claim of regenerability than trash, not a weaker one. Anything
# but `confirm` is a claim this tool cannot check — it takes your word and acts.

clean-rules:
  - name: rust-target
    tier: trash
    parts:
      - root: "*"
        includes: ["**/target/"]
        # Without the manifest this is an ordinary directory that happens to
        # share a name with a build one.
        requires: ["Cargo.toml"]
        requires-clean-repo: true

  - name: node-modules
    tier: trash
    parts:
      - root: "*"
        includes: ["**/node_modules/"]

  - name: pycache
    tier: trash
    parts:
      - root: "*"
        includes: ["**/__pycache__/", "**/*.pyc"]

  # The tilde is the whole safety of this one: `~/Library/Caches` is regenerable
  # user data, and `/Library/Caches` is on the denylist. No `**` — the cache root
  # itself is the candidate, not each thing inside it.
  - name: user-caches
    tier: trash
    parts:
      - root: "~"
        includes: [".cache/", "Library/Caches/"]

  - name: windows-temp
    tier: trash
    parts:
      - root: "%LOCALAPPDATA%"
        includes: ["Temp/"]
"#;

/// The file's contents, validated and converted.
#[derive(Debug)]
pub struct Config {
    /// Ready for `Rules::new`. The built-ins when the file said nothing about
    /// rules — an absent `[[rules]]` is not a request to have none.
    pub rules: Vec<Rule>,

    /// Ready for `DuplicateRules::new`. The built-in when the file said nothing
    /// — an absent list is not a request to search nowhere.
    pub duplicate_rules: Vec<DuplicateRule>,

    /// What `--tag` selects by. Beside the rules rather than on them: a tag
    /// decides nothing about a path, so the core has no use for it.
    pub rule_tags: Tags,
    pub duplicate_tags: Tags,

    // Merged against the flags in `Args::resolve`, which is the only place the
    // order flag > file > default is expressed.
    pub scan: ScanSettings,
    pub report: ReportSettings,
    pub clean: CleanSettings,
    pub duplicates: DuplicateSettings,

    /// What the file says that may not be what was meant, a sentence each.
    pub cautions: Vec<String>,

    /// Unknown keys, by their dotted path. The caller prints them; this module
    /// neither logs nor decides where diagnostics go.
    pub warnings: Vec<String>,
}

/// The tags of each rule that has any, by the rule's name.
pub type Tags = BTreeMap<String, Vec<String>>;

impl Default for Config {
    fn default() -> Self {
        Config {
            rules: builtin_rules(),
            duplicate_rules: builtin_duplicate_rules(),
            rule_tags: Tags::new(),
            duplicate_tags: Tags::new(),
            scan: ScanSettings::default(),
            report: ReportSettings::default(),
            clean: CleanSettings::default(),
            duplicates: DuplicateSettings::default(),
            cautions: Vec::new(),
            warnings: Vec::new(),
        }
    }
}

// Every field is `Option` because absence has to stay distinguishable from a
// written default — that is what v0.3 Task 3's "a flag beats the file, and an
// explicit `--min-size 0` beats it too" is built on. Task 2 parses and validates
// them; Task 3 merges them.

/// `[scan]` — how the walk behaves.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ScanSettings {
    pub one_file_system: Option<bool>,
}

/// `[report]` — what is shown. Never changes a total, and never reaches `clean`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ReportSettings {
    pub number: Option<usize>,
    pub depth: Option<usize>,
    pub min_size: Option<u64>,
    pub apparent: Option<bool>,
}

/// `[clean]`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CleanSettings {
    pub require_confirmation: Option<bool>,
    pub safe: Option<bool>,
}

/// `[duplicates]` — how a `--dup` run searches, never **whether** it does.
///
/// The mode itself has no key here, deliberately, and the same way `--yes` and
/// `--purge` have none: a file that changed what `clean` removes would change it
/// invisibly. What is here only refines a search the command line asked for.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DuplicateSettings {
    pub min_size: Option<u64>,
    pub keep: Option<Keep>,
    /// Preferred roots, in order, exactly as written.
    ///
    /// Left unexpanded because `~` needs the user's directories, which this
    /// module deliberately does not have — the same reason a rule's `root` is a
    /// string here and a path only once `Rules::new` sees it.
    pub keep_in: Vec<String>,
}

/// Why the configuration could not be used.
///
/// Every variant names the file, because a user with a global config and a
/// `--config` override needs to know which one is being complained about.
#[derive(Debug)]
pub enum ConfigError {
    /// `--config` named a file that is not there. Absent by default is fine;
    /// absent when explicitly named is a typo worth stopping for.
    Missing(PathBuf),
    Read(PathBuf, io::Error),
    /// Malformed TOML. The message carries the line and column, from `toml`.
    Parse(PathBuf, String),
    /// Well-formed TOML that does not describe a usable rule set.
    Invalid(PathBuf, String),
    /// `config init` will not write over something.
    Exists(PathBuf),
    /// A `config.toml` from before the format changed, with no `config.yml`
    /// beside it. Refused rather than ignored: ignoring it means running under
    /// rules the user did not write.
    Former(PathBuf),
    Write(PathBuf, io::Error),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Missing(path) => {
                write!(f, "{}: no such file", path.display())
            }
            ConfigError::Read(path, err) => write!(f, "{}: {err}", path.display()),
            ConfigError::Parse(path, message) => write!(f, "{}: {message}", path.display()),
            ConfigError::Invalid(path, message) => write!(f, "{}: {message}", path.display()),
            ConfigError::Exists(path) => write!(
                f,
                "{}: already exists; pass --force to overwrite it",
                path.display()
            ),
            ConfigError::Former(path) => write!(
                f,
                "{} is from before the configuration moved to YAML, and there is no {FILE} \
                 beside it.\nRewrite it as {FILE} — `disk-tools config init` writes a \
                 commented example — or delete it to run on the built-in rules",
                path.display()
            ),
            ConfigError::Write(path, err) => write!(f, "{}: {err}", path.display()),
        }
    }
}

impl std::error::Error for ConfigError {}

/// Where the configuration file is, if this environment implies one.
///
/// `$XDG_CONFIG_HOME` wins on **every** platform when set. A user who exports it
/// has said where their configuration lives; ignoring that on Windows because
/// the platform has a different habit would be overruling them. `%APPDATA%` and
/// `~/.config` are the fallbacks, not the rule.
pub fn locate(explicit: Option<&Path>, dirs: &UserDirs, xdg: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return Some(path.to_path_buf());
    }
    if let Some(xdg) = xdg {
        return Some(config_file(&xdg));
    }
    platform_dir(dirs).map(|dir| config_file(&dir))
}

fn config_file(dir: &Path) -> PathBuf {
    dir.join("disk-tools").join(FILE)
}

/// The file's name. YAML, because the rule model this describes is a list of
/// records with lists inside them, and TOML spells that as a stack of
/// `[[table]]` headers that reads worse the more of it there is.
pub const FILE: &str = "config.yml";

/// What the file used to be called.
///
/// Kept only to be refused: an unfamiliar *key* is a warning here, so a leftover
/// `config.toml` would simply not be found, the built-in rules would apply, and
/// `clean` would run under rules the user did not write. That is the one outcome
/// worth stopping for.
const FORMER: &str = "config.toml";

#[cfg(windows)]
fn platform_dir(dirs: &UserDirs) -> Option<PathBuf> {
    dirs.app_data.clone()
}

#[cfg(not(windows))]
fn platform_dir(dirs: &UserDirs) -> Option<PathBuf> {
    dirs.home.as_ref().map(|home| home.join(".config"))
}

/// Find and read the configuration, falling back to the built-in rules.
///
/// An absent file at the **default** path is an ordinary state — the tool ships
/// working defaults and needs no config to clean. An absent file at a path the
/// user *named* is a mistake: silently substituting defaults would hide it, and
/// they would be cleaning under rules they did not write.
pub fn load(
    explicit: Option<&Path>,
    dirs: &UserDirs,
    xdg: Option<PathBuf>,
) -> Result<Config, ConfigError> {
    let Some(path) = locate(explicit, dirs, xdg) else {
        return Ok(Config::default());
    };

    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&path, &text),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            if explicit.is_some() {
                return Err(ConfigError::Missing(path));
            }
            // An absent file at the default path is ordinary — unless the file
            // this one replaced is sitting right beside it, in which case the
            // user has rules that have silently stopped applying.
            if let Some(former) = path.parent().map(|dir| dir.join(FORMER))
                && former.exists()
            {
                return Err(ConfigError::Former(former));
            }
            Ok(Config::default())
        }
        Err(err) => Err(ConfigError::Read(path, err)),
    }
}

/// Write the default configuration to `target`.
///
/// Refuses an existing file without `--force`: a config is something a user
/// edits, and a command that reads as "show me the defaults" must not be able to
/// throw their edits away.
pub fn init(target: &Path, force: bool) -> Result<(), ConfigError> {
    if !force && target.exists() {
        return Err(ConfigError::Exists(target.to_path_buf()));
    }
    if let Some(parent) = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| ConfigError::Write(parent.to_path_buf(), err))?;
    }
    std::fs::write(target, DEFAULT_CONFIG)
        .map_err(|err| ConfigError::Write(target.to_path_buf(), err))
}

/// Parse a config from a literal, for the precedence tests in `args`.
///
/// Those tests are about the **merge**, not about parsing, so they need a
/// `Config` and nothing else. Going through the real `parse` rather than
/// building the struct by hand is what keeps them honest: a test that assembled
/// its own `Config` would still pass if the file's keys stopped reaching it.
#[cfg(test)]
pub fn parse_for_test(text: &str) -> Config {
    parse(Path::new("/test/config.toml"), text).expect("the literal must parse")
}

/// The whole of parsing, with no filesystem in it — which is what lets every
/// case below be tested from a string literal.
fn parse(path: &Path, text: &str) -> Result<Config, ConfigError> {
    let mut warnings = Vec::new();
    let syntax = |err: yaml_serde::Error| ConfigError::Parse(path.to_path_buf(), err.to_string());

    let deserializer = yaml_serde::Deserializer::from_str(text);
    let file: FileConfig = serde_ignored::deserialize(deserializer, |key| {
        warnings.push(readable(&key.to_string()));
    })
    .map_err(syntax)?;

    let invalid = |message: String| ConfigError::Invalid(path.to_path_buf(), message);

    // Refused rather than warned about. `serde_ignored` would report `rules` as
    // an unknown key and carry on with the built-ins — so a file full of the
    // user's own rules would stop applying without a word, and `clean` would run
    // on rules they never wrote. Checked before anything else, so a stale file
    // gets the one message that matters instead of a complaint about a key
    // inside a list that no longer exists.
    if file.rules.is_some() {
        return Err(invalid(
            "`rules:` is now `clean-rules:`, and a rule is a name, a tier and a list of parts:"
                .to_owned()
                + EXAMPLE,
        ));
    }

    // Absent means "say nothing about rules", which leaves the built-ins alone.
    // An explicitly empty list means "no rules", which is a thing a user may
    // legitimately want and is not the same statement.
    let rule_tags = tags(
        file.clean_rules
            .iter()
            .flatten()
            .map(|rule| (&rule.name, &rule.tags)),
    );
    let duplicate_tags = tags(
        file.duplicate_rules
            .iter()
            .flatten()
            .map(|rule| (&rule.name, &rule.tags)),
    );
    let written = file.clean_rules.as_deref().unwrap_or_default();
    let mut cautions = unguarded(written);
    cautions.extend(unreachable(written));
    let rules = match file.clean_rules {
        Some(entries) => convert(entries).map_err(invalid)?,
        None => builtin_rules(),
    };
    let duplicate_rules = match file.duplicate_rules {
        Some(entries) => convert_duplicates(entries).map_err(invalid)?,
        None => builtin_duplicate_rules(),
    };

    Ok(Config {
        rules,
        duplicate_rules,
        rule_tags,
        duplicate_tags,
        scan: ScanSettings {
            one_file_system: file.scan.one_file_system,
        },
        report: ReportSettings {
            number: file.report.n,
            depth: file.report.depth,
            min_size: file
                .report
                .min_size
                .map(|value| size(&value, "[report] min-size"))
                .transpose()
                .map_err(invalid)?,
            apparent: file.report.apparent,
        },
        clean: CleanSettings {
            require_confirmation: file.clean.require_confirmation,
            safe: file.clean.safe,
        },
        duplicates: DuplicateSettings {
            min_size: file
                .duplicates
                .min_size
                .map(|value| size(&value, "[duplicates] min-size"))
                .transpose()
                .map_err(invalid)?,
            keep: file
                .duplicates
                .keep
                .map(|word| keep(&word, "[duplicates] keep"))
                .transpose()
                .map_err(invalid)?,
            keep_in: file
                .duplicates
                .keep_in
                .map(Strings::into_vec)
                .unwrap_or_default(),
        },
        cautions,
        warnings,
    })
}

/// Parts that destroy what a built-in rule guards, without saying a word about
/// the guard.
///
/// The built-in `rust-target` leaves a project with uncommitted work alone. A
/// rule in the file replaces the built-ins, and an absent `requires-clean-repo`
/// is `false`, so rewriting the rule loses the guard with nothing to show for it.
/// Not a changed default: that would change what an existing file removes. Saying
/// the key either way is a decision, and ends the caution.
fn unguarded(rules: &[RuleEntry]) -> Vec<String> {
    let guarded: Vec<String> = builtin_rules()
        .into_iter()
        .flat_map(|rule| rule.parts)
        .filter(|part| part.requires_clean_repo)
        .flat_map(|part| part.includes)
        .collect();

    let mut said = Vec::new();
    for rule in rules {
        // A `clean` leaves the directory, or its author has said to take it.
        if rule.tier.as_deref() != Some("purge")
            || rule.enabled == Some(false)
            || rule.clean.is_some()
        {
            continue;
        }
        for (at, part) in rule.parts.iter().flatten().enumerate() {
            let includes = part.includes.clone().map(Strings::into_vec);
            let found = includes
                .unwrap_or_default()
                .into_iter()
                .find(|pattern| guarded.contains(pattern));
            let asks_git = part
                .when
                .as_ref()
                .is_some_and(|when| when.contains("git.clean"));
            if let (Some(pattern), None, None, false) =
                (found, part.requires_clean_repo, &part.sweep, asks_git)
            {
                said.push(format!(
                    "rule `{}`, part #{}: destroys `{pattern}` in projects with uncommitted work \
                     too. Say `requires-clean-repo: true` to leave those alone, or `false` to keep \
                     it so and end this message",
                    rule.name.as_deref().unwrap_or_default(),
                    at + 1,
                ));
            }
        }
    }
    said
}

/// Parts whose `requires` holds a path. It is compared with the names beside a
/// match, so such a part claims nothing, and says nothing about it either.
///
/// Not refused: the file has been read without a word until now, and refusing it
/// would stop the rules beside this one as well.
fn unreachable(rules: &[RuleEntry]) -> Vec<String> {
    let mut said = Vec::new();
    for rule in rules {
        for (at, part) in rule.parts.iter().flatten().enumerate() {
            let requires = part.requires.clone().map(Strings::into_vec);
            let path = |it: &String| it.contains('/');
            if let Some(pattern) = requires.unwrap_or_default().into_iter().find(path) {
                said.push(format!(
                    "rule `{}`, part #{}: claims nothing, because `requires` looks at names beside \
                     the match and `{pattern}` is a path",
                    rule.name.as_deref().unwrap_or_default(),
                    at + 1,
                ));
            }
        }
    }
    said
}

fn tags<'a>(rules: impl Iterator<Item = (&'a Option<String>, &'a Option<Strings>)>) -> Tags {
    rules
        .filter_map(|(name, tags)| Some((name.clone()?, tags.clone()?.into_vec())))
        .collect()
}

/// `serde_ignored`'s path, as a user could find it in their file.
///
/// It emits a `?` segment for every `Option` layer it descends through, so a
/// misspelt key inside `[[rules]]` comes back as `rules.?.0.tyer`. That is an
/// artefact of how this file's schema is typed, not something the user wrote,
/// and a message pointing at a path that does not exist is worse than none.
fn readable(key: &str) -> String {
    key.split('.')
        .filter(|segment| *segment != "?")
        .collect::<Vec<_>>()
        .join(".")
}

/// Validate and convert the file's rules into the core's.
///
/// Each message names the rule, by its name where it has one and by its position
/// where it does not — an error about "a rule"    in a file with twelve of them is
/// not an error a user can act on.
fn convert(entries: Vec<RuleEntry>) -> Result<Vec<Rule>, String> {
    let mut rules: Vec<Rule> = Vec::with_capacity(entries.len());

    for (index, entry) in entries.into_iter().enumerate() {
        let position = format!("rule #{}", index + 1);
        let name = entry.name.unwrap_or_default();
        if name.trim().is_empty() {
            return Err(format!(
                "{position}: `name` is required and must not be empty"
            ));
        }
        let where_ = format!("rule `{name}`");

        if rules.iter().any(|rule| rule.name == name) {
            return Err(format!(
                "{where_}: duplicate name; each rule needs its own, since that is what the report and the plan refer to"
            ));
        }

        // A field that used to sit on the rule now sits in a part, and a rule
        // still carrying one would match nothing at all — the silent failure
        // this names instead.
        for (field, present) in [
            ("root", entry.root.is_some()),
            ("includes", entry.includes.is_some()),
            ("excludes", entry.excludes.is_some()),
            ("requires", entry.requires.is_some()),
            ("requires-sibling", entry.requires_sibling.is_some()),
            ("requires-clean-repo", entry.requires_clean_repo.is_some()),
            ("older-than", entry.older_than.is_some()),
            ("min-size", entry.min_size.is_some()),
            ("when", entry.when.is_some()),
        ] {
            if present {
                return Err(format!(
                    "{where_}: `{field}` belongs to a part, not to the rule. A rule is a name, a tier and a list of parts:\n{EXAMPLE}"
                ));
            }
        }

        // Without the key a rule is about no path, and only runs something.
        let alone = entry.parts.is_none() && entry.clean.is_some();
        let parts = entry.parts.unwrap_or_default();
        if parts.is_empty() && !alone {
            return Err(format!(
                "{where_}: `parts` is required and must not be empty. A node is claimed when it satisfies any one of them:\n{EXAMPLE}"
            ));
        }

        let mut converted = Vec::with_capacity(parts.len());
        for (at, part) in parts.into_iter().enumerate() {
            converted.push(convert_part(part, &format!("{where_}, part #{}", at + 1))?);
        }

        let clean = entry
            .clean
            .map(|actions| clean(&actions.into_vec(), &converted, &where_))
            .transpose()?;

        rules.push(Rule {
            name,
            clean,
            tier: entry
                .tier
                .map(|word| tier(&word, &format!("{where_}: `tier`")))
                .transpose()?
                // Cautious when unstated: a rule that forgets to say gets the
                // answer that asks.
                .unwrap_or(Tier::Confirm),
            enabled: entry.enabled.unwrap_or(true),
            on_request: entry.on_request.unwrap_or(false),
            parts: converted,
        });
        let rule = rules.last().expect("just pushed");
        // Thousands of loose objects are nothing anyone could put back, and
        // Finder would take minutes over them.
        if rule.tier != Tier::Purge
            && (rule.parts.iter().any(|part| part.sweep.is_some())
                || rule.clean.as_ref().is_some_and(Clean::sweeps))
        {
            return Err(format!(
                "rule `{}`: a rule that sweeps has to say `tier: purge` — what it takes is \
                 compiled again, not put back",
                rule.name
            ));
        }
        if rule.tier == Tier::Trash && rule.clean.as_ref().is_some_and(Clean::runs) {
            return Err(format!(
                "rule `{}`: a rule that runs a command cannot say `tier: trash` — what a command \
                 deletes is not put back. `confirm` asks before it runs, `purge` does not",
                rule.name
            ));
        }
    }

    Ok(rules)
}

/// Validate and convert the file's duplicate rules.
///
/// The parts are the same object; what differs is what may sit beside them and
/// what a tier is allowed to say.
fn convert_duplicates(entries: Vec<DupRuleEntry>) -> Result<Vec<DuplicateRule>, String> {
    let mut rules: Vec<DuplicateRule> = Vec::with_capacity(entries.len());

    for (index, entry) in entries.into_iter().enumerate() {
        let position = format!("duplicate rule #{}", index + 1);
        let name = entry.name.unwrap_or_default();
        if name.trim().is_empty() {
            return Err(format!(
                "{position}: `name` is required and must not be empty"
            ));
        }
        let where_ = format!("duplicate rule `{name}`");

        if rules.iter().any(|rule| rule.name == name) {
            return Err(format!(
                "{where_}: duplicate name; each rule needs its own, since that is what the report refers to"
            ));
        }

        if entry.clean.is_some() {
            return Err(format!(
                "{where_}: `clean` cannot apply here — what goes is every copy but the kept one"
            ));
        }

        let tier = entry
            .tier
            .map(|word| duplicate_tier(&word, &format!("{where_}: `tier`")))
            .transpose()?
            .unwrap_or(Tier::Confirm);

        let parts = entry.parts.unwrap_or_default();
        if parts.is_empty() {
            return Err(format!(
                "{where_}: `parts` is required and must not be empty. Everything its parts match is one pool, and duplicates are searched inside it:\n{DUP_EXAMPLE}"
            ));
        }

        let mut converted = Vec::with_capacity(parts.len());
        for (at, part) in parts.into_iter().enumerate() {
            let where_part = format!("{where_}, part #{}", at + 1);
            let part = convert_part(part, &where_part)?;
            // The guard asks whether build output would regenerate identically
            // from committed source. That says nothing about a photograph.
            if part.requires_clean_repo {
                return Err(format!(
                    "{where_part}: `requires-clean-repo` cannot apply here — it asks whether build output would rebuild from committed source, which says nothing about a duplicate"
                ));
            }
            if part.when.is_some() {
                return Err(format!(
                    "{where_part}: `when` cannot apply here — a duplicate rule only says where copies are looked for"
                ));
            }
            if part.sweep.is_some() {
                return Err(format!(
                    "{where_part}: `sweep` cannot apply here — it thins a build directory, and a duplicate rule only says where copies are looked for"
                ));
            }
            converted.push(part);
        }

        rules.push(DuplicateRule {
            name,
            tier,
            enabled: entry.enabled.unwrap_or(true),
            on_request: entry.on_request.unwrap_or(false),
            keep: entry
                .keep
                .map(|word| keep(&word, &format!("{where_}: `keep`")))
                .transpose()?,
            keep_in: entry
                .keep_in
                .map(Strings::into_vec)
                .unwrap_or_default()
                .into_iter()
                .map(PathBuf::from)
                .collect(),
            parts: converted,
        });
    }

    Ok(rules)
}

/// The tier of a duplicate rule, which may not be `purge`.
///
/// For a clean rule `purge` means "one command regenerates this". A duplicate's
/// content is regenerated by **nothing** — the other copy is the only thing that
/// makes removing it safe, and if the keeper was chosen wrongly there is no way
/// back. The `--purge` flag still applies: typed by hand at the moment of
/// running, like `--yes`, rather than standing in a file.
fn duplicate_tier(word: &str, where_: &str) -> Result<Tier, String> {
    match tier(word, where_)? {
        Tier::Purge => Err(format!(
            "{where_}: `purge` cannot apply to duplicates — nothing regenerates a copy, so the trash is the only way back from a keeper chosen wrongly. Use `trash`, or pass --purge on the command line"
        )),
        other => Ok(other),
    }
}

/// What a duplicate rule looks like, shown wherever one is refused for its shape.
const DUP_EXAMPLE: &str = "\n  - name: everywhere\n    keep: oldest-created\n    parts:\n      - root: \"*\"\n        includes: [\"**\"]\n        excludes: [\"**/.git/\", \"**/.git/**\"]\n";

/// What a rule looks like, shown wherever one is refused for its shape.
const EXAMPLE: &str = "\n  - name: rust-target\n    tier: trash\n    parts:\n      - root: \"*\"\n        includes: [\"**/target/\"]\n        requires: [\"Cargo.toml\"]\n";

fn convert_part(entry: PartEntry, where_: &str) -> Result<Part, String> {
    if entry.requires_sibling.is_some() {
        return Err(format!(
            "{where_}: `requires-sibling` is now `requires` — the same globs, matched the same way"
        ));
    }

    let Some(root) = entry.root else {
        return Err(format!(
            "{where_}: `root` is required — use \"*\" for a part that applies wherever the scan goes"
        ));
    };

    let includes = entry.includes.map(Strings::into_vec).unwrap_or_default();
    if includes.is_empty() {
        return Err(format!(
            "{where_}: `includes` is required and must not be empty; a part that matches nothing is not a part"
        ));
    }
    let excludes = entry.excludes.map(Strings::into_vec).unwrap_or_default();
    let requires = entry.requires.map(Strings::into_vec).unwrap_or_default();

    // A pattern is relative to its part's root and may not leave it. `..` is the
    // only way it could, and every way it could is a mistake: an `includes` that
    // escapes compiles to a glob no absolute path can match, silently disabling
    // the part, and a `requires` that escapes cannot be checked statically at
    // all, since the match's depth under the root is unknown until it is found.
    for (field, patterns) in [
        ("includes", &includes),
        ("excludes", &excludes),
        ("requires", &requires),
    ] {
        for pattern in patterns {
            if leaves_its_root(pattern) {
                return Err(format!(
                    "{where_}: `{field}`: `{pattern}` leaves its root. A pattern is relative to `root` and may not climb above it"
                ));
            }
        }
    }

    let when = entry
        .when
        .map(|text| {
            When::new(&text, &includes)
                .map_err(|err| format!("{where_}, `when`:\n{}", err.pointing_into(&text)))
        })
        .transpose()?;

    Ok(Part {
        // The file's spelling of "no root". The core distinguishes an unrooted
        // part from one rooted at `/`, and this is how a required field still
        // expresses the former.
        root: (root != "*").then_some(root),
        includes,
        excludes,
        requires,
        requires_clean_repo: entry.requires_clean_repo.unwrap_or(false),
        older_than: entry
            .older_than
            .map(|value| {
                parse_duration(&value).map_err(|err| format!("{where_}: `older-than`: {err}"))
            })
            .transpose()?,
        min_size: entry
            .min_size
            .map(|value| size(&value, &format!("{where_}: `min-size`")))
            .transpose()?
            .unwrap_or(0),
        when,
        sweep: entry
            .sweep
            .map(|entry| sweep(entry, &format!("{where_}: `sweep`")))
            .transpose()?,
    })
}

fn clean(actions: &[String], parts: &[Part], where_: &str) -> Result<Clean, String> {
    if parts.iter().any(|part| part.sweep.is_some()) {
        return Err(format!(
            "{where_}: `sweep` is short for `clean: cargo.unused(…)`; say one of them"
        ));
    }
    let includes: Vec<_> = parts
        .iter()
        .flat_map(|part| part.includes.clone())
        .collect();
    Clean::new(actions, &includes).map_err(|(at, err)| {
        let which = match actions.len() {
            0 | 1 => String::new(),
            _ => format!(" #{}", at + 1),
        };
        let text = actions.get(at).map_or("", String::as_str);
        format!("{where_}, `clean`{which}:\n{}", err.pointing_into(text))
    })
}

fn sweep(entry: SweepEntry, where_: &str) -> Result<Sweep, String> {
    match entry.kind.as_deref() {
        Some("cargo") => {}
        other => {
            return Err(format!(
                "{where_}: `kind` must be `cargo`, the one layout it knows{}",
                other.map(|it| format!("; not `{it}`")).unwrap_or_default()
            ));
        }
    }
    let sweep = Sweep {
        unused_for: entry
            .unused_for
            .map(|value| {
                parse_duration(&value).map_err(|err| format!("{where_}: `unused-for`: {err}"))
            })
            .transpose()?,
        keep_under: entry
            .keep_under
            .map(|value| size(&value, &format!("{where_}: `keep-under`")))
            .transpose()?,
    };
    if sweep == Sweep::default() {
        return Err(format!(
            "{where_}: say `unused-for`, `keep-under` or both; with neither it takes nothing"
        ));
    }
    Ok(sweep)
}

/// Does this pattern contain a `..` component?
///
/// Both separators, because a config written on Windows is read on Linux and the
/// answer must not depend on which.
fn leaves_its_root(pattern: &str) -> bool {
    pattern
        .split(['/', '\\'])
        .any(|component| component == "..")
}

/// The keeper rule, by the word the file uses.
///
/// A plain string rather than a serde enum for the same reason as [`tier`]: the
/// message can then name every value, which matters most for the two that read
/// a date and can therefore degrade.
fn keep(word: &str, where_: &str) -> Result<Keep, String> {
    match word {
        "first" => Ok(Keep::First),
        "oldest-created" => Ok(Keep::OldestCreated),
        "newest-created" => Ok(Keep::NewestCreated),
        "oldest-modified" => Ok(Keep::OldestModified),
        "newest-modified" => Ok(Keep::NewestModified),
        // Named because "oldest" is the obvious thing to write and cannot mean
        // one thing: `cp -p` carries an mtime onto a copy and a creation time
        // never travels, so the two dates disagree exactly where it matters.
        "oldest" | "newest" => Err(format!(
            "{where_}: `{word}` does not say which date; write `{word}-created` or `{word}-modified`"
        )),
        other => Err(format!(
            "{where_}: unknown value `{other}`; expected first, oldest-created, newest-created, oldest-modified or newest-modified"
        )),
    }
}

/// One `parse_size` for the flag and the file both. Two would drift, and this
/// one decides how much a deletion rule is allowed to skip.
fn size(value: &str, where_: &str) -> Result<u64, String> {
    parse_size(value).map_err(|err| format!("{where_}: {err}"))
}

// ---- the file's own schema ----------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct FileConfig {
    #[serde(default)]
    scan: RawScan,
    #[serde(default)]
    report: RawReport,
    #[serde(default)]
    clean: RawClean,
    #[serde(default)]
    duplicates: RawDuplicates,
    clean_rules: Option<Vec<RuleEntry>>,
    duplicate_rules: Option<Vec<DupRuleEntry>>,
    /// The former spelling, kept only to be **refused**. An unfamiliar key is a
    /// warning here, so leaving it out would mean a file full of rules quietly
    /// stops applying while `clean` runs on the built-ins.
    rules: Option<serde::de::IgnoredAny>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RawScan {
    one_file_system: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RawReport {
    n: Option<usize>,
    depth: Option<usize>,
    /// A string, so `"1M"` works and one parser serves both the flag and this.
    min_size: Option<String>,
    apparent: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RawClean {
    require_confirmation: Option<bool>,
    safe: Option<bool>,
}

/// `[duplicates]`. No key here can switch the mode on — `--dup` is the only way
/// to ask for it, so an unfamiliar key trying to is a warning like any other.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RawDuplicates {
    min_size: Option<String>,
    keep: Option<String>,
    keep_in: Option<Strings>,
}

/// A rule as the file spells it.
///
/// Deliberately **not** `deny_unknown_fields`: that makes serde fail before
/// `serde_ignored` has anything to observe, and the two cannot both be used. An
/// unknown key is a warning here, so the observing side has to win.
///
/// Everything is `Option` even where it is required, so that the missing-field
/// message can name the rule. serde's own would say "missing field `root`" and
/// leave the user to find which of their rules it meant.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RuleEntry {
    name: Option<String>,
    tier: Option<String>,
    enabled: Option<bool>,
    on_request: Option<bool>,
    tags: Option<Strings>,
    clean: Option<Strings>,
    parts: Option<Vec<PartEntry>>,

    // Everything a rule used to carry itself, kept only to say where it went.
    // Silently ignoring them would leave a rule that matches nothing.
    root: Option<serde::de::IgnoredAny>,
    includes: Option<serde::de::IgnoredAny>,
    excludes: Option<serde::de::IgnoredAny>,
    requires: Option<serde::de::IgnoredAny>,
    requires_sibling: Option<serde::de::IgnoredAny>,
    requires_clean_repo: Option<serde::de::IgnoredAny>,
    older_than: Option<serde::de::IgnoredAny>,
    min_size: Option<serde::de::IgnoredAny>,
    when: Option<serde::de::IgnoredAny>,
}

/// A duplicate rule as the file spells it.
///
/// The same parts, and two fields a clean rule has no use for: which copy of a
/// group stays, and where it is preferred to be.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct DupRuleEntry {
    name: Option<String>,
    tier: Option<String>,
    enabled: Option<bool>,
    on_request: Option<bool>,
    tags: Option<Strings>,
    keep: Option<String>,
    keep_in: Option<Strings>,
    clean: Option<serde::de::IgnoredAny>,
    parts: Option<Vec<PartEntry>>,
}

/// One part as the file spells it.
///
/// Everything that decides whether an object qualifies, and nothing else: the
/// tier and the name are the rule's, because they are its consequence and its
/// identity rather than a question about a path.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct PartEntry {
    root: Option<String>,
    includes: Option<Strings>,
    excludes: Option<Strings>,
    requires: Option<Strings>,
    requires_clean_repo: Option<bool>,
    older_than: Option<String>,
    min_size: Option<String>,
    when: Option<String>,
    sweep: Option<SweepEntry>,

    /// The former spelling, refused by name — it did not change meaning, and an
    /// alias would outlive the rename.
    requires_sibling: Option<serde::de::IgnoredAny>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct SweepEntry {
    kind: Option<String>,
    unused_for: Option<String>,
    keep_under: Option<String>,
}

/// One pattern or several. `includes = "**/target/"` is the obvious thing to
/// write for a single glob, and refusing it would be pedantry.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum Strings {
    One(String),
    Many(Vec<String>),
}

impl Strings {
    fn into_vec(self) -> Vec<String> {
        match self {
            Strings::One(one) => vec![one],
            Strings::Many(many) => many,
        }
    }
}

/// The tier, by the word the file uses.
///
/// Read from a plain string rather than a serde enum so that both messages can
/// be written here. serde's own would list `auto` among the valid values while
/// rejecting it, or omit it and say nothing about where it went — and the whole
/// point of failing on `auto` is to name what replaced it.
fn tier(word: &str, where_: &str) -> Result<Tier, String> {
    match word {
        "purge" => Ok(Tier::Purge),
        "trash" => Ok(Tier::Trash),
        "confirm" => Ok(Tier::Confirm),
        // Not an alias. An alias lives for ever; an error costs one edit and
        // stops `clean` from starting on a file that has not been read through
        // — which, for a verb that now removes, is the safe direction.
        "auto" => Err(format!(
            "{where_}: `auto` was renamed to `trash` in v0.5. The three tiers say what \
             `clean` does: `purge` destroys, `trash` recovers, `confirm` waits for --yes"
        )),
        other => Err(format!(
            "{where_}: unknown tier `{other}`; expected `purge`, `trash` or `confirm`"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(text: &str) -> Result<Config, ConfigError> {
        parse(Path::new("/cfg/config.yml"), text)
    }

    fn rules_of(text: &str) -> Vec<Rule> {
        at(text).expect("parse").rules
    }

    fn message(text: &str) -> String {
        at(text).expect_err("must fail").to_string()
    }

    fn dirs(home: &str) -> UserDirs {
        UserDirs {
            home: Some(PathBuf::from(home)),
            app_data: Some(PathBuf::from(r"C:\Users\Me\AppData\Roaming")),
            ..UserDirs::default()
        }
    }

    // ---- location --------------------------------------------------------

    /// An exported `XDG_CONFIG_HOME` is the user saying where their config is,
    /// and it is honoured on every platform for that reason.
    #[test]
    fn xdg_config_home_wins_when_set() {
        assert_eq!(
            locate(None, &dirs("/home/me"), Some(PathBuf::from("/xdg"))),
            Some(PathBuf::from("/xdg/disk-tools/config.yml"))
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn without_xdg_the_path_is_under_dot_config() {
        assert_eq!(
            locate(None, &dirs("/home/me"), None),
            Some(PathBuf::from("/home/me/.config/disk-tools/config.yml"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn without_xdg_the_path_is_under_appdata() {
        assert_eq!(
            locate(None, &dirs(r"C:\Users\Me"), None),
            Some(PathBuf::from(
                r"C:\Users\Me\AppData\Roaming\disk-tools\config.yml"
            ))
        );
    }

    /// `--config` is not a hint. Neither XDG nor the platform path is consulted
    /// once it is given, so what the user named is what is read.
    #[test]
    fn an_explicit_path_beats_everything() {
        let explicit = PathBuf::from("/somewhere/else.toml");

        assert_eq!(
            locate(
                Some(&explicit),
                &dirs("/home/me"),
                Some(PathBuf::from("/xdg"))
            ),
            Some(explicit)
        );
    }

    /// No home, no `%APPDATA%`, no XDG: there is no path to guess at, and the
    /// built-in rules apply.
    #[test]
    fn an_unknown_environment_yields_no_path() {
        assert_eq!(locate(None, &UserDirs::default(), None), None);
    }

    // ---- the written defaults -------------------------------------------

    /// The one test that makes a commented template a legitimate way to write
    /// this file. Without it, `config init` could quietly document rules the tool
    /// no longer has.
    #[test]
    fn the_written_config_parses_back_to_the_builtin_rules() {
        assert_eq!(
            rules_of(DEFAULT_CONFIG),
            builtin_rules(),
            "the template and the code must describe the same rules"
        );
    }

    /// And the rest of the template is schema-valid too, not merely its rules —
    /// a stray key there would otherwise only surface as a warning on a user's
    /// first run.
    #[test]
    fn the_written_config_has_no_unknown_keys() {
        let config = at(DEFAULT_CONFIG).expect("parse");

        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
        assert_eq!(config.report.min_size, Some(0));
        assert_eq!(
            config.report.number, None,
            "`n` ships commented out: the written file must not change what a \
             scan prints, and without `-n` a scan has always printed everything"
        );
        assert_eq!(
            config.report.depth, None,
            "`depth` ships commented out too — 0 means the root alone for the \
             flag, so the file must not give the same value the opposite meaning"
        );
        assert_eq!(config.clean.require_confirmation, Some(true));
        assert_eq!(config.scan.one_file_system, Some(false));
    }

    // ---- rules -----------------------------------------------------------

    /// The file must name a root, and this is how it names "anywhere" — which is
    /// what the three unrooted built-ins mean and what `config init` writes.
    #[test]
    fn a_star_root_becomes_an_unrooted_rule() {
        let rules = rules_of(
            r#"
clean-rules:
  - name: "mine"
    parts:
      - root: "*"
        includes: ["**/x/"]
"#,
        );

        assert_eq!(rules[0].parts[0].root, None);
    }

    #[test]
    fn a_real_root_is_carried_through_as_written() {
        let rules = rules_of(
            r#"
clean-rules:
  - name: "mine"
    parts:
      - root: "~/Projects"
        includes: ["**/x/"]
"#,
        );

        assert_eq!(
            rules[0].parts[0].root.as_deref(),
            Some("~/Projects"),
            "the token is the core's to expand, not this module's"
        );
    }

    #[test]
    fn every_field_survives_the_conversion() {
        let rules = rules_of(
            r#"
clean-rules:
  - name: "mine"
    parts:
      - root: "*"
        includes: ["**/a/", "**/b"]
        excludes: "**/vendor/**"
        requires: ["Cargo.toml"]
        requires-clean-repo: true
        older-than: "90d"
        min-size: "1M"
    tier: "trash"
    enabled: false
"#,
        );

        assert_eq!(
            rules[0],
            Rule {
                clean: None,
                on_request: false,
                name: "mine".into(),
                tier: Tier::Trash,
                enabled: false,
                parts: vec![Part {
                    when: None,
                    sweep: None,
                    root: None,
                    includes: vec!["**/a/".into(), "**/b".into()],
                    excludes: vec!["**/vendor/**".into()],
                    requires: vec!["Cargo.toml".into()],
                    requires_clean_repo: true,
                    older_than: Some(Duration::from_secs(90 * 24 * 60 * 60)),
                    min_size: 1_048_576,
                }],
            }
        );
    }

    /// A single glob is the common case, and demanding brackets around it would
    /// be pedantry.
    #[test]
    fn includes_accepts_a_bare_string() {
        let rules = rules_of(
            r#"
clean-rules:
  - name: "mine"
    parts:
      - root: "*"
        includes: "**/x/"
"#,
        );

        assert_eq!(rules[0].parts[0].includes, vec!["**/x/".to_owned()]);
    }

    /// The three names, each accepted as written.
    #[test]
    fn every_tier_the_file_may_say() {
        for (word, expected) in [
            ("purge", Tier::Purge),
            ("trash", Tier::Trash),
            ("confirm", Tier::Confirm),
        ] {
            let rules = rules_of(&format!(
                "clean-rules:\n  - name: \"r\"\n    parts:\n      - root: \"*\"\n        includes: [\"x\"]\n    tier: \"{word}\"\n"
            ));
            assert_eq!(rules[0].tier, expected, "`{word}`");
        }
    }

    // ---- duplicate-rules -------------------------------------------------

    fn dup_rules_of(text: &str) -> Vec<disk_tools_core::DuplicateRule> {
        at(text).expect("parse").duplicate_rules
    }

    #[test]
    fn an_absent_duplicate_list_leaves_the_builtin_in_force() {
        let rules = dup_rules_of("");

        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].name, "everywhere");
        assert!(
            rules[0].parts[0]
                .excludes
                .iter()
                .any(|pattern| pattern.contains(".git")),
            "and it is the one that keeps LFS objects out: {rules:?}"
        );
    }

    /// A different statement from absence, and a legitimate one: compare
    /// nothing until I say where.
    #[test]
    fn an_empty_duplicate_list_means_no_pool_at_all() {
        assert!(dup_rules_of("duplicate-rules: []\n").is_empty());
    }

    #[test]
    fn a_duplicate_rule_carries_its_pool_and_its_policy() {
        let rules = dup_rules_of(
            r#"
duplicate-rules:
  - name: photos
    tier: trash
    keep: newest-modified
    keep-in: ["~/Photos"]
    parts:
      - root: "~/Photos"
        includes: ["**/*.jpg"]
      - root: "~/Downloads"
        includes: ["**/*.jpg"]
"#,
        );

        assert_eq!(rules.len(), 1);
        let rule = &rules[0];
        assert_eq!(rule.tier, Tier::Trash);
        assert_eq!(rule.keep, Some(Keep::NewestModified));
        assert_eq!(rule.keep_in, vec![PathBuf::from("~/Photos")]);
        assert_eq!(
            rule.parts.len(),
            2,
            "two places, one pool — which is what lets them be compared"
        );
    }

    /// For a clean rule `purge` means "one command regenerates this". Nothing
    /// regenerates a copy: the other one is the only thing that makes removing
    /// it safe, and the trash is the only way back from a keeper chosen wrongly.
    #[test]
    fn a_duplicate_rule_may_not_say_purge() {
        let message = message(
            "duplicate-rules:\n  - name: p\n    tier: purge\n    parts:\n      - root: \"*\"\n        includes: [\"**\"]\n",
        );

        assert!(message.contains("purge"), "{message}");
        assert!(
            message.contains("--purge"),
            "and names the way that is left: {message}"
        );
    }

    #[test]
    fn a_duplicate_part_may_not_ask_about_a_repository() {
        let message = message(
            "duplicate-rules:\n  - name: p\n    parts:\n      - root: \"*\"\n        includes: [\"**\"]\n        requires-clean-repo: true\n",
        );

        assert!(message.contains("requires-clean-repo"), "{message}");
        assert!(message.contains("part #1"), "{message}");
    }

    #[test]
    fn a_duplicate_rule_without_parts_is_refused_and_shown_one() {
        let message = message("duplicate-rules:\n  - name: p\n");

        assert!(message.contains("`parts` is required"), "{message}");
        assert!(message.contains("one pool"), "{message}");
    }

    /// The two lists never meet in one plan, so a name in both is not ambiguous.
    #[test]
    fn a_duplicate_rule_may_share_a_name_with_a_clean_one() {
        let config = at(
            "clean-rules:\n  - name: mine\n    parts:\n      - root: \"*\"\n        includes: [\"**/x/\"]\nduplicate-rules:\n  - name: mine\n    parts:\n      - root: \"*\"\n        includes: [\"**\"]\n",
        )
        .expect("parse");

        assert_eq!(config.rules[0].name, "mine");
        assert_eq!(config.duplicate_rules[0].name, "mine");
    }

    // ---- [duplicates] ----------------------------------------------------

    #[test]
    fn the_duplicates_section_is_read() {
        let config = at("duplicates:\n  min-size: \"4M\"\n  keep: \"newest-created\"\n  keep-in: [\"~/Photos\", \"/other\"]\n")
            .expect("parse");

        assert_eq!(
            config.duplicates,
            DuplicateSettings {
                min_size: Some(4 << 20),
                keep: Some(Keep::NewestCreated),
                keep_in: vec!["~/Photos".into(), "/other".into()],
            },
            "left unexpanded: `~` needs the user's directories, which this module does not have"
        );
    }

    #[test]
    fn an_absent_duplicates_section_settles_nothing() {
        assert_eq!(
            at("").expect("parse").duplicates,
            DuplicateSettings::default()
        );
    }

    /// `keep = "oldest"` is the obvious thing to write and cannot be answered:
    /// the two dates disagree exactly where it matters, since copying carries an
    /// mtime and never carries a creation time.
    #[test]
    fn a_keeper_rule_without_a_date_is_refused_by_name() {
        let message = message("duplicates:\n  keep: \"oldest\"\n");
        assert!(message.contains("oldest-created"), "{message}");
        assert!(message.contains("oldest-modified"), "{message}");
    }

    #[test]
    fn an_unknown_keeper_rule_names_all_five() {
        let message = message("duplicates:\n  keep: \"whichever\"\n");
        for word in [
            "first",
            "oldest-created",
            "newest-created",
            "oldest-modified",
            "newest-modified",
        ] {
            assert!(message.contains(word), "{word} missing from {message}");
        }
    }

    /// The mode is not a setting. A key that tried to switch it on is unknown
    /// like any other, so it warns and is ignored rather than turning `clean`
    /// into a different command than the one typed.
    #[test]
    fn no_key_here_can_switch_the_mode_on() {
        let config = at("duplicates:\n  dup: true\n  enabled: true\n").expect("parse");

        assert_eq!(
            config.warnings,
            vec!["duplicates.dup", "duplicates.enabled"]
        );
        assert_eq!(config.duplicates, DuplicateSettings::default());
    }

    // ---- the shape a rule must have --------------------------------------

    /// Not a warning. An unfamiliar key is one here, so leaving the old list
    /// name to `serde_ignored` would mean a file full of the user's rules stops
    /// applying without a word while `clean` runs on the built-ins.
    #[test]
    fn the_renamed_list_is_refused_by_name() {
        let message = message(
            "rules:\n  - name: mine\n    parts:\n      - root: \"*\"\n        includes: [\"x\"]\n",
        );

        assert!(message.contains("clean-rules"), "{message}");
        assert!(
            message.contains("parts"),
            "and it shows the shape, since both changed at once: {message}"
        );
    }

    /// The old list name wins over anything else wrong with the file: a stale
    /// config should get the one message that explains all of it.
    #[test]
    fn the_renamed_list_is_reported_before_anything_inside_it() {
        let message = message("rules:\n  - includes: [\"x\"]\n");
        assert!(message.contains("clean-rules"), "{message}");
        assert!(!message.contains("`name` is required"), "{message}");
    }

    #[test]
    fn a_rule_without_parts_is_refused_and_shown_one() {
        let message = message("clean-rules:\n  - name: mine\n    tier: trash\n");

        assert!(message.contains("`parts` is required"), "{message}");
        assert!(message.contains("mine"), "and names the rule: {message}");
        assert!(
            message.contains("includes:"),
            "and shows what one looks like: {message}"
        );
    }

    #[test]
    fn an_empty_parts_list_is_refused_too() {
        assert!(
            message("clean-rules:\n  - name: mine\n    parts: []\n")
                .contains("`parts` is required")
        );
    }

    /// A field that moved into the part would otherwise be an unknown key — a
    /// warning — and the rule would match nothing at all.
    #[test]
    fn a_field_left_on_the_rule_is_pointed_at_its_part() {
        for field in [
            "root: \"*\"",
            "includes: [\"x\"]",
            "excludes: [\"y\"]",
            "requires: [\"z\"]",
            "requires-clean-repo: true",
            "older-than: 90d",
            "min-size: \"1M\"",
        ] {
            let text = format!(
                "clean-rules:\n  - name: mine\n    {field}\n    parts:\n      - root: \"*\"\n        includes: [\"x\"]\n"
            );
            let message = message(&text);
            assert!(message.contains("belongs to a part"), "{field}: {message}");
        }
    }

    /// The rename did not change what the field means, only what it is called —
    /// and an alias would outlive the rename.
    #[test]
    fn the_renamed_field_is_refused_by_name() {
        let message = message(
            "clean-rules:\n  - name: mine\n    parts:\n      - root: \"*\"\n        includes: [\"x\"]\n        requires-sibling: [\"Cargo.toml\"]\n",
        );

        assert!(message.contains("`requires`"), "{message}");
        assert!(
            message.contains("part #1"),
            "and says which part: {message}"
        );
    }

    /// `..` is the only way a pattern can leave its root, and every way it can
    /// do so is a mistake that would otherwise be silent: the glob simply never
    /// matches, and the part it was written for stops claiming anything.
    #[test]
    fn a_pattern_may_not_climb_above_its_root() {
        for (field, pattern) in [
            ("includes", "../other/**"),
            ("excludes", "**/../keep/"),
            ("requires", "../Directory.Build.props"),
        ] {
            // The `includes` case replaces the line rather than adding a second
            // one: a duplicate key is a YAML error, and this test is about the
            // pattern, not about the file.
            let includes = if field == "includes" {
                format!("[\"{pattern}\"]")
            } else {
                "[\"**/x/\"]".to_owned()
            };
            let extra = if field == "includes" {
                String::new()
            } else {
                format!("        {field}: [\"{pattern}\"]\n")
            };
            let text = format!(
                "clean-rules:\n  - name: mine\n    parts:\n      - root: \"~/Projects\"\n        includes: {includes}\n{extra}"
            );
            let message = message(&text);
            assert!(message.contains("leaves its root"), "{field}: {message}");
            assert!(message.contains(pattern), "{field}: {message}");
        }
    }

    /// A Windows separator is the same mistake, and a file written on one
    /// platform is read on the others.
    #[test]
    fn a_backslash_climb_is_refused_as_well() {
        let message = message(
            "clean-rules:\n  - name: mine\n    parts:\n      - root: \"*\"\n        includes: [\"..\\\\other\"]\n",
        );
        assert!(message.contains("leaves its root"), "{message}");
    }

    /// Two parts under one name and one tier — the whole point of the shape.
    #[test]
    fn a_rule_may_carry_several_parts() {
        let rules = rules_of(
            r#"
clean-rules:
  - name: dotnet-output
    tier: purge
    parts:
      - root: "~/"
        includes: ["**/bin/", "**/obj/"]
        requires: ["*.csproj"]
      - root: "~/work"
        includes: ["**/bin/"]
        requires: ["*.fsproj"]
        min-size: "1M"
"#,
        );

        assert_eq!(rules.len(), 1);
        let rule = &rules[0];
        assert_eq!(rule.tier, Tier::Purge, "the consequence is the rule's");
        assert_eq!(rule.parts.len(), 2);
        assert_eq!(rule.parts[0].requires, vec!["*.csproj".to_owned()]);
        assert_eq!(rule.parts[1].root.as_deref(), Some("~/work"));
        assert_eq!(
            rule.parts[1].min_size, 1_048_576,
            "a threshold belongs to the part that set it"
        );
        assert_eq!(rule.parts[0].min_size, 0, "and not to the one beside it");
    }

    /// Not an alias. An alias lives for ever; an error costs one edit and stops
    /// `clean` — which now removes — from starting on a file nobody has read
    /// through.
    #[test]
    fn the_renamed_tier_is_refused_by_name() {
        let err = at(
            "clean-rules:\n  - name: \"r\"\n    parts:\n      - root: \"*\"\n        includes: [\"x\"]\n    tier: \"auto\"\n",
        )
        .expect_err("`auto` must not parse");

        let message = err.to_string();
        assert!(message.contains("auto"), "{message}");
        assert!(
            message.contains("trash"),
            "and it has to name what replaced it: {message}"
        );
    }

    #[test]
    fn an_unknown_tier_names_the_three() {
        let err =
            at("clean-rules:\n  - name: \"r\"\n    parts:\n      - root: \"*\"\n        includes: [\"x\"]\n    tier: \"maybe\"\n")
                .expect_err("`maybe` is not a tier");

        let message = err.to_string();
        for word in ["purge", "trash", "confirm"] {
            assert!(message.contains(word), "{word} missing from {message}");
        }
    }

    /// An unstated tier asks. The file cannot make a rule auto by omission.
    #[test]
    fn an_unstated_tier_is_confirm() {
        let rules = rules_of(
            r#"
clean-rules:
  - name: "mine"
    parts:
      - root: "*"
        includes: ["**/x/"]
"#,
        );

        assert_eq!(rules[0].tier, Tier::Confirm);
    }

    /// Saying nothing about rules leaves the built-ins alone; saying "none"
    /// means none. A `Vec` with a serde default could not tell the two apart,
    /// and would have turned a file that only sets `[report] n` into a file that
    /// silently disables every rule.
    #[test]
    fn absent_rules_keep_the_builtins_but_an_empty_list_does_not() {
        assert_eq!(rules_of("report:\n  n: 5\n"), builtin_rules());
        assert!(rules_of("clean-rules: []\n").is_empty());
    }

    // ---- what is refused -------------------------------------------------

    #[test]
    fn a_syntax_error_names_the_line() {
        let message = message("scan:\n  one-file-system: true\n bad-indent: 1\n");
        // yaml_serde counts from 1 and names the column, like `toml` did.

        assert!(
            message.contains("line 3"),
            "the message must locate the mistake: {message}"
        );
        assert!(message.contains("/cfg/config.yml"), "{message}");
    }

    #[test]
    fn a_rule_without_a_root_is_refused_by_name() {
        let message = message(
            r#"
clean-rules:
  - name: "mine"
    parts:
      - includes: ["**/x/"]
"#,
        );

        assert!(message.contains("rule `mine`"), "{message}");
        assert!(message.contains("root"), "{message}");
        assert!(
            message.contains('*'),
            "and it must say how to spell 'anywhere': {message}"
        );
    }

    #[test]
    fn a_rule_without_includes_is_refused_by_name() {
        for text in [
            "clean-rules:\n  - name: \"mine\"\n    parts:\n      - root: \"*\"\n",
            "clean-rules:\n  - name: \"mine\"\n    parts:\n      - root: \"*\"\n        includes: []\n",
        ] {
            let message = message(text);
            assert!(message.contains("rule `mine`"), "{message}");
            assert!(message.contains("includes"), "{message}");
        }
    }

    /// A nameless rule cannot be named back, so the message locates it by
    /// position instead.
    #[test]
    fn a_nameless_rule_is_refused_by_position() {
        let message =
            message("clean-rules:\n  - root: \"*\"\n    parts:\n      - includes: [\"**/x/\"]\n");

        assert!(message.contains("rule #1"), "{message}");
        assert!(message.contains("name"), "{message}");
    }

    /// Names are what the report and the plan refer to, so two rules cannot
    /// share one.
    #[test]
    fn a_duplicate_name_is_refused() {
        let message = message(
            r#"
clean-rules:
  - name: "mine"
    parts:
      - root: "*"
        includes: ["**/a/"]

  - name: "mine"
    parts:
      - root: "*"
        includes: ["**/b/"]
"#,
        );

        assert!(message.contains("rule `mine`"), "{message}");
        assert!(message.contains("duplicate"), "{message}");
    }

    #[test]
    fn a_bad_size_or_duration_names_the_key_and_the_rule() {
        let size = message(
            "clean-rules:\n  - name: \"mine\"\n    parts:\n      - root: \"*\"\n        includes: [\"x\"]\n        min-size: \"1Q\"\n",
        );
        assert!(
            size.contains("rule `mine`") && size.contains("min-size"),
            "{size}"
        );

        let age = message(
            "clean-rules:\n  - name: \"mine\"\n    parts:\n      - root: \"*\"\n        includes: [\"x\"]\n        older-than: \"90\"\n",
        );
        assert!(
            age.contains("rule `mine`") && age.contains("older-than"),
            "{age}"
        );
    }

    /// A malformed `[report] min-size` is refused when the config is read, not
    /// carried around as an unparsed string to fail later.
    #[test]
    fn a_bad_report_size_is_refused_at_read_time() {
        let message = message("report:\n  min-size: \"12x\"\n");

        assert!(message.contains("[report] min-size"), "{message}");
    }

    // ---- what is only warned about ---------------------------------------

    /// A typo or a setting from a newer version. Refusing to run over one would
    /// make the tool brittle and protect nothing, so it is named and skipped.
    #[test]
    fn an_unknown_key_warns_and_parsing_continues() {
        let config = at("scan:\n  one-file-sistem: true\n").expect("must not fail");

        assert_eq!(config.warnings, vec!["scan.one-file-sistem".to_owned()]);
        assert_eq!(
            config.rules,
            builtin_rules(),
            "and the rest of the file still applies"
        );
    }

    #[test]
    fn an_unknown_key_inside_a_rule_is_reported_with_its_path() {
        let config =
            at("clean-rules:\n  - name: \"mine\"\n    parts:\n      - root: \"*\"\n        includes: [\"x\"]\n    tyer: \"auto\"\n")
                .expect("must not fail");

        assert_eq!(config.warnings, vec!["clean-rules.0.tyer".to_owned()]);
        assert_eq!(
            config.rules[0].tier,
            Tier::Confirm,
            "the misspelt key did not silently become a tier"
        );
    }

    // ---- init ------------------------------------------------------------

    #[test]
    fn init_writes_a_file_that_parses() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("nested").join("config.toml");

        init(&target, false).expect("write");

        let text = std::fs::read_to_string(&target).expect("read back");
        assert_eq!(rules_of(&text), builtin_rules());
    }

    /// A config is something a user edits. "Show me the defaults" must not be
    /// able to throw those edits away.
    #[test]
    fn init_refuses_to_overwrite_without_force() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("config.toml");
        std::fs::write(&target, "# mine\n").expect("seed");

        let err = init(&target, false).expect_err("must refuse");
        assert!(err.to_string().contains("--force"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&target).expect("read"),
            "# mine\n",
            "and the file is untouched"
        );

        init(&target, true).expect("forced write");
        assert!(
            std::fs::read_to_string(&target)
                .expect("read")
                .contains("clean-rules:\n  - name:")
        );
    }

    // ---- load ------------------------------------------------------------

    /// The tool ships working defaults, so no config is an ordinary state.
    #[test]
    fn an_absent_default_file_is_not_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = load(None, &UserDirs::default(), Some(dir.path().to_path_buf()))
            .expect("must not fail");

        assert_eq!(config.rules, builtin_rules());
    }

    /// A file that **exists but cannot be read** is not the same as one that is
    /// not there, and only the second may fall back to defaults. Mutation
    /// testing found this: replacing the `NotFound` guard with `true` left every
    /// test passing, which meant an unreadable config would silently become the
    /// built-in rules — and the user would be cleaning under rules they did not
    /// write, with nothing said.
    #[cfg(unix)]
    #[test]
    fn an_unreadable_file_is_an_error_rather_than_a_fallback() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("tempdir");
        // Where `locate` will actually look, given this as `$XDG_CONFIG_HOME`.
        let path = config_file(dir.path());
        std::fs::create_dir_all(path.parent().expect("has a parent")).expect("mkdir");
        std::fs::write(&path, DEFAULT_CONFIG).expect("seed");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).expect("chmod");

        // Privileges that ignore the mode would read it fine and make this pass
        // for the wrong reason.
        if std::fs::read_to_string(&path).is_ok() {
            eprintln!("skipping: privileges ignore the unreadable mode");
            return;
        }

        let result = load(None, &UserDirs::default(), Some(dir.path().to_path_buf()));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("restore");

        let err = result.expect_err("an unreadable config must not become the defaults");
        assert!(
            matches!(err, ConfigError::Read(..)),
            "and it must say so, not claim the file is absent: {err}"
        );
    }

    /// But a path the user named and that is not there is a typo, and defaults
    /// substituted for it would mean cleaning under rules they never wrote.
    #[test]
    fn an_absent_explicit_file_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("nope.toml");

        let err = load(Some(&missing), &UserDirs::default(), None).expect_err("must fail");

        assert!(err.to_string().contains("nope.toml"), "{err}");
    }

    /// The guard a rewritten rule loses is named; a rule that says either way
    /// about it, one that can be put back from the trash, and one that is off are
    /// not.
    #[test]
    fn a_purge_that_drops_the_built_in_git_guard_is_cautioned_about() {
        let cautions = |tier: &str, rule: &str, part: &str| {
            parse_for_test(&format!(
                "clean-rules:\n  - name: mine\n    tier: {tier}\n    {rule}\n    parts:\n      \
                 - root: \"*\"\n        includes: [\"**/x/\", \"**/target/\"]\n        {part}\n"
            ))
            .cautions
        };

        let said = cautions("purge", "", "");
        assert_eq!(said.len(), 1, "{said:?}");
        for named in ["mine", "part #1", "**/target/", "requires-clean-repo"] {
            assert!(said[0].contains(named), "{said:?}");
        }

        assert!(cautions("purge", "", "requires-clean-repo: true").is_empty());
        assert!(cautions("purge", "", "requires-clean-repo: false").is_empty());
        assert!(cautions("trash", "", "").is_empty());
        assert!(cautions("purge", "enabled: false", "").is_empty());
        assert!(parse_for_test(DEFAULT_CONFIG).cautions.is_empty());
    }

    fn with_sweep(tier: &str, sweep: &str) -> Result<Config, ConfigError> {
        let text = format!(
            "clean-rules:\n  - name: mine\n    tier: {tier}\n    on-request: true\n    parts:\n      \
             - root: \"*\"\n        includes: \"**/target/\"\n        sweep: {sweep}\n"
        );
        parse(Path::new("/cfg/config.yml"), &text)
    }

    #[test]
    fn a_sweep_is_read_with_its_limits() {
        let config = with_sweep("purge", "{ kind: cargo, unused-for: 3d, keep-under: 10G }")
            .expect("well formed");
        assert!(config.rules[0].on_request);
        assert_eq!(
            config.rules[0].parts[0].sweep,
            Some(Sweep {
                unused_for: Some(std::time::Duration::from_secs(3 * 24 * 60 * 60)),
                keep_under: Some(10 << 30),
            })
        );
        // It leaves the project a working build, so the guard has nothing to keep.
        assert!(config.cautions.is_empty());
    }

    #[test]
    fn a_sweep_that_could_not_mean_anything_is_refused() {
        for (tier, sweep, named) in [
            ("trash", "{ kind: cargo, unused-for: 3d }", "tier: purge"),
            ("purge", "{ kind: maven, unused-for: 3d }", "maven"),
            ("purge", "{ unused-for: 3d }", "kind"),
            ("purge", "{ kind: cargo }", "keep-under"),
            ("purge", "{ kind: cargo, unused-for: 3 }", "unused-for"),
        ] {
            let said = with_sweep(tier, sweep).expect_err(sweep).to_string();
            assert!(said.contains(named) && said.contains("mine"), "{said}");
        }
    }

    fn read(text: &str) -> Result<Config, ConfigError> {
        parse(Path::new("/cfg/config.yml"), text)
    }

    fn with_when(when: &str) -> Result<Config, ConfigError> {
        read(&format!(
            "clean-rules:\n  - name: mine\n    tier: purge\n    parts:\n      - root: \"*\"\n        \
             includes: \"**/target/\"\n        when: {when}\n"
        ))
    }

    /// Unquoted, as the examples are: nothing in the syntax is YAML's own.
    #[test]
    fn a_when_is_read_as_it_is_written() {
        for (written, understood) in [
            (
                r#"beside("Cargo.toml") and dir.size > 5G and not disk.free > 100G"#,
                r#"beside("Cargo.toml") and dir.size > 5G and not disk.free > 100G"#,
            ),
            ("dir.age > 1y or git.clean", "(dir.age > 365d or git.clean)"),
            (
                ">\n          dir.size > 1G\n          and git.clean",
                "dir.size > 1G and git.clean",
            ),
            (
                "|\n          dir.size > 1G\n          and git.clean",
                "dir.size > 1G and git.clean",
            ),
        ] {
            let config = with_when(written).expect(written);
            let when = config.rules[0].parts[0].when.as_ref().expect("a when");
            assert_eq!(when.text(), understood);
        }
    }

    #[test]
    fn a_when_that_cannot_be_is_refused_with_its_place() {
        let said = with_when("dir.size > 30d")
            .expect_err("refused")
            .to_string();
        assert!(
            said.ends_with(
                "rule `mine`, part #1, `when`:\n    dir.size > 30d\n               \
                 ^^^ a duration, and `dir.size` is a size"
            ),
            "{said}"
        );
    }

    #[test]
    fn a_when_that_asks_git_has_answered_the_caution() {
        assert_eq!(with_when("dir.size > 1G").expect("reads").cautions.len(), 1);
        assert!(with_when("git.clean").expect("reads").cautions.is_empty());
    }

    #[test]
    fn a_when_belongs_to_the_part_of_a_clean_rule() {
        let on_the_rule = "clean-rules:\n  - name: mine\n    when: true\n    parts:\n      - root: \"*\"\n        includes: \"x\"\n";
        let on_a_pool = "duplicate-rules:\n  - name: mine\n    parts:\n      - root: \"*\"\n        includes: \"x\"\n        when: file.size > 1G\n";
        for (text, named) in [
            (on_the_rule, "belongs to a part"),
            (on_a_pool, "cannot apply"),
        ] {
            let said = read(text).expect_err(named).to_string();
            assert!(said.contains("`when`") && said.contains(named), "{said}");
        }
    }

    #[test]
    fn a_requires_that_can_find_nothing_is_named() {
        let of = |requires: &str| {
            read(&format!(
                "clean-rules:\n  - name: mine\n    parts:\n      - root: \"*\"\n        \
                 includes: \"x/\"\n        requires: \"{requires}\"\n"
            ))
            .expect("reads")
            .cautions
        };
        let said = of("src/main.rs");
        assert!(said[0].contains("`src/main.rs`"), "{said:?}");
        assert!(of("Cargo.toml").is_empty());
    }

    fn with_clean(tier: &str, part: &str, clean: &str) -> Result<Config, ConfigError> {
        read(&format!(
            "clean-rules:\n  - name: mine\n    tier: {tier}\n    parts:\n      - root: \"*\"\n        \
             includes: \"**/cache/\"\n{part}    clean: {clean}\n"
        ))
    }

    #[test]
    fn a_clean_is_one_action_or_a_list() {
        for (written, understood) in [
            (
                r#"remove(entries("*/").except(newest=3))"#,
                vec![r#"remove(entries("*/").except(newest=3))"#],
            ),
            (
                "[cargo.unused(1w), remove(entries(\"*.log\"))]",
                vec!["cargo.unused(7d)", r#"remove(entries("*.log"))"#],
            ),
        ] {
            // A flow list would split at the commas inside, so a list is written
            // down the page.
            let written = match written.strip_prefix('[') {
                Some(_) => "\n      - cargo.unused(1w)\n      - remove(entries(\"*.log\"))",
                None => written,
            };
            let config = with_clean("purge", "", written).expect(written);
            let clean = config.rules[0].clean.as_ref().expect("a clean");
            assert_eq!(clean.texts(), understood);
        }
    }

    #[test]
    fn a_clean_that_cannot_be_is_refused() {
        for (tier, part, clean, named) in [
            (
                "purge",
                "",
                "remove(dir.parent)",
                "    remove(dir.parent)\n           ^^^^^^^^^^ a path",
            ),
            ("trash", "", "cargo.unused(3d)", "`tier: purge`"),
            (
                "purge",
                "        sweep: { kind: cargo, unused-for: 3d }\n",
                "remove(dir)",
                "say one of them",
            ),
            (
                "purge",
                "",
                "\n      - remove(dir)\n      - remove()",
                "`clean` #2",
            ),
            ("purge", "", "[]", "does nothing"),
        ] {
            let said = with_clean(tier, part, clean).expect_err(clean).to_string();
            assert!(said.contains(named), "{clean}: {said}");
        }
        let on_a_pool = "duplicate-rules:\n  - name: mine\n    clean: remove(dir)\n    parts:\n      - root: \"*\"\n        includes: \"x\"\n";
        let said = read(on_a_pool).expect_err("refused").to_string();
        assert!(said.contains("`clean` cannot apply"), "{said}");
    }

    #[test]
    fn a_rule_without_parts_runs_something() {
        let rule = |rest: &str| read(&format!("clean-rules:\n  - name: docker\n    {rest}\n"));
        let config = rule(r#"clean: run("docker", "image", "prune", "-af", if_ok=["docker", "info"], timeout=10min)"#)
            .expect("reads");
        assert!(config.rules[0].parts.is_empty());
        for (rest, named) in [
            ("clean: remove(dir)", "no `parts`"),
            ("tier: trash\n    clean: run(\"docker\")", "`tier: trash`"),
            (
                "parts: []\n    clean: run(\"docker\")",
                "`parts` is required",
            ),
        ] {
            let said = rule(rest).expect_err(rest).to_string();
            assert!(said.contains(named), "{rest}: {said}");
        }
    }
}
