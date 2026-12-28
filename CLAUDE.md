# disc-tools

Cross-platform disk-utilities CLI in Rust, distributed as `disk-tools`. It finds
what eats disk space — a fast parallel scan printing a dust-style size-sorted
tree — shows what could go (`disk-tools preview`), removes it (`disk-tools
clean`, **to the OS trash**), and browses it interactively (`disk-tools ui`).

**v0.1 (scan + tree report), v0.2 (detectors + cleanup engine), v0.3 (config +
declarative rules), v0.4 (the TUI) and v0.5 (preview + clean) are complete.**
Detection is declarative and reads a TOML config; flags beat the file; the
cleanup verbs walk the rule roots when given no path; `clean` refuses while
anything needing confirmation is in the plan. See the
[concept](kb/concepts/2026.07/2026.07.14-disk-tools.md) for the full vision and
its Roadmap for what lands when; the
[v0.1](kb/specs/2026.07/2026.07.14-disk-tools-v0.1-scan-report.md),
[v0.2](kb/specs/2026.07/2026.07.25-disk-tools-v0.2-detectors-cleanup.md) and
[v0.3](kb/specs/2026.07/2026.07.26-disk-tools-v0.3-config-rules.md) specs are
the authoritative task breakdowns; [v0.4](kb/specs/2026.07/2026.07.26-disk-tools-v0.4-tui.md)
(the TUI) **is complete** — `disk-tools ui` browses a directory as a table, sizes
its subdirectories in the background, colours them by what the rules say, filters
with `/`, and always gives the terminal back. **Its rule editor is gone** — see
the configuration section.
**[v0.5](kb/specs/2026.07/2026.07.29-disk-tools-v0.5-preview-clean.md) is
complete** — `preview` shows and `clean` removes, on an identical flag set;
`--apply` and `--allow-dirty` are gone; the report unfolds by `-d` and orders by
`--sort`; where a candidate goes is a third tier (`purge` / `trash` / `confirm`);
and both verbs speak `--json`.
**[v0.7](kb/specs/2026.07/2026.07.30-disk-tools-v0.7-duplicate-rules.md) is
complete** — a rule is a **name, a consequence and a list of parts**, and
satisfying any part satisfies the rule; `clean-rules:` and `duplicate-rules:` are
two lists on that one shape, where a duplicate rule's parts **pool** rather than
match; pool membership is exclusive, first rule in list order; and `--explain`
says what a command would do without walking, reading or removing anything.
**[v0.6](kb/specs/2026.07/2026.07.30-disk-tools-v0.6-duplicates.md) is
complete** — `--dup` on both verbs switches the candidate source from the rules
to file *contents*, found by a staged size → xxh3-128 → blake3 funnel; each group
keeps one copy, chosen by `--keep` (creation time by default) or by `--keep-in`;
every duplicate is confirm-tier, so `clean --dup` refuses without `--yes`. User-facing
usage, flags, the safety model and the documented limitations live in the
[README](README.md).

## Important: Documentation Requirements

All code changes MUST be reflected in documentation. When making changes:

1. Update relevant snapshots in `kb/architecture/` or `kb/guides/`
2. Keep `CLAUDE.md` in sync with project structure changes
3. Run `/document-repository` to refresh docs after significant changes (creates a new dated snapshot under `kb/<folder>/<YYYY.MM>/`)

If unsure how to document a change, ask the user before proceeding.

## Quick Reference

Stack: **Rust** — a Cargo workspace with `disk-tools-core` (lib) + `disk-tools` (bin).

`justfile` is the single entry point for local tooling; add new operations there
rather than as ad-hoc commands.

| Command | Description |
|---------|-------------|
| `just` | List all recipes |
| `just build` | Build the workspace (`cargo build --workspace`) |
| `just test` | Run all tests (`cargo test --workspace`) |
| `just lint` | Clippy, warnings as errors |
| `just lint-windows` | The same, cross-checked against `x86_64-pc-windows-msvc` — clippy only sees what the host compiles, so `#[cfg(windows)]` code is otherwise linted by CI alone |
| `just fmt` / `just fmt-check` | Format / check formatting |
| `just verify` | Pre-commit gate: `fmt-check` + `lint` + `lint-windows` + `doc` + `check-minimal` + `test` |
| `just doc` | Build docs with warnings as errors — catches a public item linking to a private one, which clippy cannot see |
| `just check-minimal` | Core without default features: proves a scan-only consumer still compiles without the trash backend |
| `just smoke-trash` | The `#[ignore]`d tests that move real files to the OS trash, in both crates |
| `just coverage-branch` | Nightly-only branch coverage; advisory, mirrored by a non-blocking CI job |
| `just check` | `cargo check --workspace --all-targets` — CI runs it pinned to MSRV 1.88 |
| `just run <ARGS>` | Run the CLI, e.g. `just run scan ~/Downloads --json` |
| `just build-release` | Optimized host build → `target/release/disk-tools` |
| `just release::bump X.Y.Z` / `finish` / `tag` | A version's flow — see below |
| `just release::test` | The flow's own tests, `install.ps1`'s too where there is a `pwsh` |
| `just install-cli` | `cargo install --path cli`, then check that the installed copy is the one first on PATH |
| `just bench-dup <dir>` | Read-only diagnostic: run the duplicate pipeline over a real tree and print the funnel and the biggest groups. `DT_DUP_MIN` sets the floor |
| `just bench-fixtures <dir>` / `just bench <dir>` / `just bench-memory <path>` / `just bench-phases <path>` / `just bench-stat <dir>` | Benchmark harness — needs `hyperfine` + `diskus`; results recorded in `kb/benchmarks/` |

**The forge is the studio's Forgejo** (`origin`); GitHub is a mirror. `.forgejo/workflows/ci.yml` gates
pull requests on Linux and macOS; the mirror's `.github/workflows/ci.yml` adds Windows, after a merge.

CI (`.github/workflows/ci.yml`) runs `just verify` + `just build` + `just smoke-trash`
on Linux, macOS and Windows, plus a Linux job pinned to MSRV 1.88 running
`just check` and a non-blocking nightly branch-coverage job. It calls the justfile
recipes rather than duplicating cargo commands, so a new local check added there
is automatically enforced in CI.

## Working Through `ak`

The repository is an agent-kit workspace: `.ak/profile.yml` declares the forge, the checkout and the kb.

| Command | Description |
|---------|-------------|
| `ak kb task create <slug> --type … --title … --description …` | A task, `DT-<n>`, in `kb/tasks/` |
| `ak kb create <space> <slug> --title … --description …` | A dated document in any other space, `uid` and `index.md` included |
| `ak kb fix plan` | Everything wrong with the kb; must be clean before a commit that touches it |
| `ak kb fix apply` | Regenerate the `index.md` files, which are never edited by hand |
| `ak forge cr create --repo disk-tools --source … --target …` | A pull request, as `my-bot` |

**A change goes into the open version's branch `release-vX.Y.Z`**, squashed; `main` takes that branch
alone, fast-forward only. Until the first version is opened, changes go into `main`. If no version is
open after that, ask the owner which to open. `bump`, `tag` and merging a version are the owner's. The
tag makes CI build six targets and publish them: [Releasing](kb/guides/2026.12/2026.12.23-releasing.md).

## Project Structure

```
disc-tools/
├── Cargo.toml          # workspace: members core, cli; edition 2024, MSRV 1.88
├── justfile            # single entry point for local tooling
├── .ak/profile.yml     # agent-kit workspace: forge, checkout, kb spaces
├── .forgejo/workflows/ # the studio's CI
│   ├── ci.yml          # source, verify (ubuntu, macos), msrv
│   ├── coverage.yml    # nightly branch coverage
│   └── release.yml     # a `v*` tag: build every target, publish
├── .github/workflows/
│   └── ci.yml          # the mirror's: verify matrix on ×3 OS + an MSRV-pinned check job
├── ci/                 # the release: release.sh (flow), package.sh, publish.sh, notes.py, tests
│   └── release/        # the build image: zig, cargo-zigbuild, stubs of the macOS libraries
├── install.sh / install.ps1  # what a release is installed with
├── just/release.justfile     # `just release::*`
├── core/               # disk-tools-core (lib) — the engine
│   ├── Cargo.toml      # rayon; serde + trash (optional); windows-sys on Windows
│   └── src/
│       ├── lib.rs      # deny(unsafe_code); pub fn scan(); re-exports
│       ├── options.rs  # ScanOptions
│       ├── walk.rs     # read_dir + rayon par_iter recursion, skip collection
│       ├── size.rs     # allocated (blocks*512 | GetCompressedFileSizeW) + apparent
│       ├── clones.rs   # cfg(macos): what an APFS file holds alone (`getattrlist`)
│       ├── dedup.rs    # hardlink attribution + the link groups it finds
│       ├── duplicates.rs # cfg(feature="duplicates"): identical contents, staged
│       ├── dup_rules.rs  # cfg(feature="duplicates"): pools, and who belongs to which
│       ├── sweep.rs    # what may go from inside a Cargo target/ still in use
│       ├── tree.rs     # ScanNode / ScanTree / SkippedEntry + aggregation
│       ├── windows_dir.rs  # cfg(windows): AllocationSize, file id, LastWriteTime
│       ├── paths.rs    # the path comparisons that decide what is a candidate
│       ├── rules.rs    # Part / Rule / Rules — one GlobSet over every part; list order is precedence
│       ├── detect.rs   # the one pass that applies them
│       ├── expr/       # `when`: parse.rs (the whole grammar), check.rs (ROWS: what may be
│       │               #   asked), clean.rs (`clean`: steps, entries), run.rs (`run`), listing.rs (`paths_from`), mod.rs (three-valued tests, Outside)
│       ├── git.rs      # is there uncommitted work here?
│       ├── clean.rs    # denylist, tiers, totals → CleanPlan (both sources). Writes nothing
│       ├── measure.rs  # one subtree's bytes and its claim; reports each directory as it finishes
│       └── trash.rs    # cfg(feature="trash"): the only code that removes anything
├── cli/                # disk-tools (bin) — CLI frontend
│   ├── Cargo.toml      # clap, yaml_serde, serde, serde_ignored, indicatif, unicode-width
│   ├── src/
│   │   ├── main.rs     # verb dispatch (scan | preview | clean | ui | config | version); spinner to stderr
│   │   ├── explain.rs  # --explain: what would happen, and where each value came from
│   │   ├── args.rs     # clap derive; parse_size, parse_duration; Mode
│   │   ├── completions.rs  # Tab: the shell stub, and the values it offers. Reads the disk, never the network
│   │   ├── version/    # `disk-tools version`: name.rs (what may become a path), home.rs
│   │   │               #   (versions/ and the `current` link), source.rs (the release set)
│   │   ├── config/     # locate/parse/validate the YAML file; `config init`
│   │   ├── ui/         # the TUI
│   │   │   ├── term.rs     # restores the terminal on every path
│   │   │   ├── app.rs      # cwd, cursor, order, filter — every key as a function
│   │   │   ├── listing.rs  # one directory, one metadata call per entry
│   │   │   ├── sort.rs     # five orders; reports the one it could apply
│   │   │   ├── layout.rs   # the table: which columns fit, and what is in them
│   │   │   ├── measure.rs  # the sizing worker, its queue and its session cache
│   │   │   └── removal.rs  # `D`: plan on a worker, ask, remove on a worker, say
│   │   │                   #   only what is true while it runs
│   │   ├── lock.rs     # one `clean` at a time
│   │   ├── run.rs      # starts the commands of a `clean`: if_ok, timeout, how it ended
│   │   ├── space.rs    # free space of each volume, before and after a removal
│   │   ├── env.rs      # UserDirs + XDG from the environment — what the core refuses
│   │   └── render/
│   │       ├── mod.rs
│   │       ├── tree.rs     # dust-style tree, parent-relative bars
│   │       ├── dup.rs      # the duplicate report: groups, keep/remove, the basis, the pools
│   │       ├── line.rs     # --quiet: one line for a log
│   │       ├── json.rs     # --json: the tree, a plan, or an outcome — raw byte counts
│   │       ├── clean.rs    # the plan by depth, and what a removal did
│   │       └── skipped.rs  # skipped-entries summary (capped at 10)
│   └── tests/cli.rs    # integration tests
├── scripts/
│   └── bench-fixtures.sh   # generates the three benchmark fixture shapes
├── README.md           # user-facing usage, flags, limitations, benchmarks
├── CLAUDE.md           # this file
└── kb/                 # agentic knowledge base (dated snapshots)
```

`core/src/units.rs` from the spec's §2 sketch was never split out — size
formatting lives in `cli/src/render/tree.rs`, since only the renderer needs it
(the core returns raw byte counts).

## Key Concepts

| Item | Where | Role |
|------|-------|------|
| `scan(&ScanOptions) -> ScanTree` | `core/src/lib.rs` | Walk → dedup → aggregate, in that order |
| `plan(&ScanTree, &CleanOptions) -> CleanPlan` | `core/src/clean.rs` | Decides what may go and what that frees. **Writes nothing** |
| `duplicates(&ScanTree, &DuplicateOptions, progress) -> Duplicates` | `core/src/duplicates.rs` | Files with identical contents, as groups with a keeper. The **only** code here that reads file contents; still writes nothing and still returns its failures as data |
| `plan_duplicates(&ScanTree, &Duplicates, &CleanOptions) -> CleanPlan` | `core/src/clean.rs` | The same plan type, from the other source. Keeps the denylist, `--safe`, `--purge`, `--min-size` and `shared`; drops the git guard, which says nothing about a photograph |
| `Keep` / `Kept` | `core/src/duplicates.rs`, `core/src/clean.rs` | Which copy stays, and — on every candidate — which one did and what decided it |
| `CleanPlan::merge(Vec<CleanPlan>)` | `core/src/clean.rs` | One plan from several roots. Additive **only because** `Rules::scan_roots` drops nested roots |
| `measure(root, claim, cancel, finished) -> Measured` | `core/src/measure.rs` | One subtree's bytes **and what the rules claim of them**, from one walk. Reports **every directory as that directory finishes**, so an outer walk subsumes the inner ones instead of racing them |
| `Claim` | `core/src/measure.rs` | The rules, `now`, and whether `root` is *already* claimed — without the last, a walk of a `node_modules` reports nothing reclaimable, since nothing inside one matches `**/node_modules/` |
| `apply(&CleanPlan, progress) -> CleanOutcome` | `core/src/trash.rs` | The only function that removes anything. Takes **no** removal mode: where each candidate goes is already on it, so `preview` prints exactly what this does. Trashing batches; purging is per item |
| `ScanOptions` | `core/src/options.rs` | The scan's whole input — and the file that states the core reads no config and no environment |
| `ScanNode` / `ScanTree` | `core/src/tree.rs` | A node carries `path`, sizes, `is_dir`, `modified`, `links`, `children`; the tree adds `skipped` and `link_groups` |
| `Part` / `Rule` / `Rules` | `core/src/rules.rs` | Detection as data. A rule is a name, a tier and a list of **parts**; satisfying **any** part satisfies the rule. **List order is precedence** — over parts as well, since they are flattened in (rule, part) order |
| `DuplicateRule` / `DuplicateRules` / `Pool` | `core/src/dup_rules.rs` | The same parts, pooling instead of matching. `pool(path)` returns the **first** rule that matches — membership is exclusive |
| `Dropped` / `Why` | `core/src/rules.rs` | What compilation threw away and why. Dropping is silent by design; this is what `--explain` asks |
| `Source` / `Sources` | `cli/src/args.rs` | Where each shown value came from — flag, file, or default. Recorded by the same function that chooses it |
| `Rules::state -> State` | `core/src/rules.rs` | Why a row is that colour: `untracked` / `in scope` / `included` / `excluded`. Shares `matching`, `excluded` **and `predicates_hold`** with `detect`, so `included` means exactly "detect would claim this" |
| `Facts` | `core/src/rules.rs` | What the caller knows of a match: siblings, mtime, `now`, its `Contents` (from the scan, from the disk, or `Unseen`) and the `Outside` (free space, repositories), which is `None` where a screen is being painted. `any_sibling` is a *predicate over names*, not a name: only `Rules` has the glob compiled |
| `DetectOptions` / `Detection` | `core/src/detect.rs` | The pass's input and output. `now` is mandatory, so a rule's `older_than` can never be half-armed |
| `CleanPlan` / `Candidate` / `Excluded` | `core/src/clean.rs` | Sorted, non-overlapping candidates; refusals carried with a reason; `filtered_out` / `too_small` count the user's own narrowings. `Candidate.tier` is the **rule's** word and `Candidate.purge` is where it actually goes — see the invariant |
| `CleanOutcome` | `core/src/trash.rs` | `trashed` / `purged` / `failed` — never a `Result`, and the two halves are **never added up by the core**: one figure over both would not say what can be brought back |
| `SkippedEntry` / `SkipReason` | `core/src/tree.rs` | Failures returned **as data** — the core never prints |
| `RenderOptions` | `cli/src/render/tree.rs` | Display-only knobs |
| `Duplicating` | `cli/src/args.rs` | What `--dup` resolved to. **Its presence is the switch**: `Some` means the candidates come from contents, so an empty duplicate run still prints the duplicate report |
| `Intent` | `cli/src/args.rs` | `Preview` or `Removing` — the verb, as a value. The closing line of the report differs, and printing the wrong one before a deletion is the defect it exists for |
| `Report` | `cli/src/args.rs` | `depth` and `sort` — display only. Nothing in it can keep a candidate out of the removal, only out of the printout |
| `Config` / `Environment` | `cli/src/config.rs`, `cli/src/args.rs` | The file's contents, and everything the frontend resolved before the args became work |

Invariants worth keeping in mind:

- **Phase order matters.** Hardlink attribution must settle before any directory
  total is summed, or totals drift run to run under the parallel walk.
- **Display filters never touch totals.** `--depth`, `--min-size` and `-n` prune
  output only; directory sizes stay full-subtree (du semantics).
- **stdout is for the report, stderr for everything else** — that is what keeps
  `--json` pipe-clean.
- **Windows reads its facts from the directory, not from each file.** Allocated
  size and file identity both come from one `GetFileInformationByHandleEx` call
  per directory; `size.rs` is only the fallback there. Unix takes the per-file
  path and is unchanged.
- **`*` stops at a separator; only `**` crosses one.** globset does not do this
  by default, and until v0.7 the two were synonyms — so `parent/*/` claimed
  grandchildren and "the direct children of this directory" was inexpressible.
  Set once, in `rules::compile`, because both rule kinds compile through it.
- **A part is a self-contained statement.** Everything deciding *whether* an
  object qualifies is in the part; everything about the *consequence* is on the
  rule. A tier on a part would make the part a rule, and the rule would stop
  being the unit the report groups by. There is **no flat form**: two spellings
  of one thing would have to be answered for in every example, message and field
  added later.
- **A part that cannot be expressed is dropped and its siblings stand — but a
  rule left with no parts is dropped whole.** Keeping it would put a name in
  `names()` and `get()` that can never match, which is exactly the "my rule is
  not running" state the browser must be able to tell from "my rule does not
  cover this".
- **`older-than` asks about the newest date inside** (`Facts::untouched_inside`). `detect` answers from
  the tree; the sizing worker from the disk; the screen's thread never does, says `InScope`, and takes
  `Included` from the worker (`Finished::claimed`).
- **A sweep dates a Cargo unit by whether its fingerprint was read, and dates alone do not say.** APFS
  moves an access time only while it is older than the modification time. `sweep::watch` sets it back,
  so the next read shows; the last date known to be in use is the fingerprint directory's mtime.
  Unwatched counts as used now. Test a change here against real Cargo, ageing `target/` with `utimes`:
  unit tests set the dates themselves and pass either way.
- **`watch` is called by `clean` alone.** `preview` changes not even a date.
- **A swept candidate's path stays.** `Candidate::swept` names what goes; `CleanOutcome::swept` is apart
  from `purged`, so nothing reports `target/` as removed. Cargo's `.cargo-lock` is held meanwhile.
- **`--rule` and `--tag` take a part of the whole plan** (`Rules::only`). The rules left out go on
  claiming; `plan` drops what they claimed. Leaving them out at compile time would hand their
  directories to a later, broader rule with another tier. Tags stay in `Config`: they decide nothing
  about a path.
- **For a clean rule the parts are matchers; for a duplicate rule they are a
  population.** Adding a part to the first adds candidates; adding one to the
  second can *create* groups that did not exist, because two populations can now
  pair.
- **Pool membership is exclusive.** Overlapping pools are not an ambiguity but a
  corrupt plan: one would name a file its keeper while another listed it for
  removal, and both merge. The cost — two separate rules never compare their
  files — is paid for by the report always saying how many pools it searched and
  how big each was.
- **`purge` is refused on a duplicate rule.** For a clean rule it claims "one
  command regenerates this"; nothing regenerates a copy. `--purge` the flag still
  applies, typed by hand, like `--yes`.
- **`..` is refused in every pattern field.** It is the only way a pattern can
  leave its root, and every way it could is a mistake that would otherwise be
  silent — the glob never matches and the part stops claiming anything.
- **Removing runs on a worker, and the progress says only what is true.**
  `apply` reports a trashed candidate **before** submitting the batch, so those
  callbacks mean *listed*, not *gone* — the modal counts them as such and then
  says it is waiting on one call. Purging is per item, so there the figure is
  real. No key is offered while it runs: stopping half way through a batch the OS
  already has is not a promise this can keep.
- **A removal re-walks only what changed.** `Sizer::forget` is called on the one
  path that was removed from and the listing is re-requested — `request` skips
  what it already holds, so exactly one walk runs. It happens where the
  **outcome arrives**, not where the key was pressed, because the two are no
  longer the same moment. `remeasure`, which forgets the
  whole listing, stays what the `r` key does. And the re-read goes through
  `refresh`, not `arrive`: the latter clears the filter, which is right for a
  move and wrong for standing still.
- **Sorting by what would be freed degrades like sorting by creation time.**
  Both read a figure that may not be there — one because the platform never
  recorded it, one because the walk has not finished — so both fall back to name
  and **say so**, and an unknown sorts last in either direction. The difference
  is that this one corrects itself: `absorb_sizes` re-sorts when a walk
  completes, for `Size` and `Cleanable` alike.
- **The browser removes only what a rule claims, and always asks.** `D` plans
  the subtree under the cursor exactly as `clean <path>` would, on a **worker**
  so the screen keeps drawing. The **strictest tier in the plan** decides how it
  is **announced**: anything destroying puts a red heading on the modal and
  names every share as destroyed. Agreeing is `Y` either way — the tier changes
  what is said, not what is asked. On the command line the verb is the moment of intent; a
  keypress has none, so the modal supplies one. `Backspace` is not the key — it
  navigates, and a destructive action must not share a finger with a habit.
- **`--explain` exits without walking, reading or removing.** Explaining and then
  acting would make it a log line; the point of a check is that it happens first.
  It names every flag passed, including the display-only ones, because a flag
  passed and never mentioned reads as a flag ignored.
- **`version` is the only verb that uses the network**, through the system's `curl` and `tar`: a TLS
  stack would bring C code, which `lint-windows` cannot build on a Unix host. It reads no config — a
  file only a newer version understands must not stop the update to it — and a version's name is
  parsed before it becomes a path. The installers write the layout `version/home.rs` reads: change
  both or neither.
- **Hardlink collapse cost nothing to write.** `dedup::attribute` zeroes every
  name of an inode but one, and a zeroed entry fails the duplicate pass's first
  filter — which is exactly right, since removing one name frees no bytes. The
  concept's "hardlink-collapse" stage is a stage that never had to exist.
- **A file that could not be read is not evidence.** It drops out of its group
  **and is reported**; if fewer than two members remain the group disappears. A
  copy is never proposed for removal against content the tool could not read.
- **A keeper rule degrades rather than misleads.** A copy whose date the platform
  did not record never wins; a group where *none* has it falls back to the other
  date, then to the path, and says so per group (`Kept::fell_back`). "Kept the
  oldest" and "kept the first path" are different claims about one run.
- **Both dates come from the re-stat the pass already makes**, so choosing by
  creation time costs no syscall and `ScanNode` never grew a field for it.
- **Which report is printed is settled by the mode, not by the plan.** An empty
  `--dup` run has to say *no duplicates found* and name the two things that
  explain it; a plan with no candidates cannot be told from any other empty plan.
- **`--dup` is not a config key**, for the same reason `--yes` and `--purge` are
  not: a file that switched what `clean` removes would switch it invisibly.
  `duplicate` is a **reserved rule name** — one line of a plan must not be able
  to mean two things, and they differ where it matters, since a rule may say
  `tier = "purge"` and a duplicate never can.
- **The safe-list is data, not code.** Five built-in `Rule`s replace v0.2's four
  hardcoded categories, and a user may edit any of them. **The denylist is the
  one thing no rule, flag or config can reach.**
- **Every question a part asks is one `expr::Test`**: `requires`, `older-than` and `when`, joined. An
  answer is `Option<bool>`, unknown survives `not`, and only a plain yes takes a match. A new question is
  a row in `expr::check::ROWS`. A caller that has not looked says `Unseen`, not "no".
- **`clean` decides and does nothing.** `plan` works its steps out into `Candidate.actions`, `preview`
  prints them and `apply` carries them out. Empty means the match goes whole. Entries are collapsed so none
  is in another, and each is held to the denylist by itself.
- **The core starts no command.** `Action::Run` is data; `apply_running` hands it to the caller's runner,
  which is `cli/src/run.rs` and reached by `clean` alone. `apply` reports a command as failed.
- **A `paths_from` command is started by `preview` too**, by `plan_asking`'s caller; plain `plan` starts
  nothing. What it names is looked up among the scanned nodes of the match, so nothing outside can go. An
  answer that is no list of full paths takes nothing: it is a changed tool.
- **No test reaches the real Trash** unless it is `#[ignore]`d: the browser's have a stand-in for `apply`
  (`ui/removal.rs`), a CLI test that removes says `--purge` or `tier: purge`.
- **The browser takes only whole matches** (`Rules::taking_whole`). A part that leaves its match standing
  goes on claiming, so no broader rule gets the directory there and not on the command line.
- **A rule that cannot be expressed matches nothing** — disabled, an unresolvable
  `~`, a non-UTF-8 root. Unknown reads as *no*, never as *any*.
- **`requires_sibling` is a glob over file names, matched `all`.** Outside Cargo
  no build system offers a fixed marker name — a `bin/` is proven by
  `Whatever.csproj` — and an exact comparison made the field silently claim
  nothing. Separate matchers rather than one `GlobSet`, because two required
  siblings are two questions and a set could only say *something* matched.
- **`deny(unsafe_code)` is exempted per function, never per module** — four
  `#[cfg(windows)]` functions and one for macOS, each listed in `core/src/lib.rs`.
- **`Candidate.least` promises, `allocated` does not.** It counts private bytes alone. A clone id is no
  promise: a clone written to gets another id and keeps the blocks it did not touch. `None` is "nobody
  counts that here", and one `None` leaves the plan without a sum. Asked of candidates' files only,
  never of a walk.
- **`clean` refuses while a confirm-tier candidate remains,** unless `--safe` or
  `--yes`, and exits **2** — not 1, which already means "the removal partly
  failed". It reads the *plan*, not the arguments, which is why clap could never
  have enforced it. There is no interactive prompt and no config key for
  `--yes`: a file that answered yes in advance would cancel the confirmation
  invisibly.
- **`preview` shows and `clean` removes.** Identical flag sets, resolved by one
  function, because a preview is acted on by retyping the same line with the
  other verb. `--apply` is gone.
- **Three tiers, one field: `purge` · `trash` · `confirm`.** All three answer
  *what does `clean` do with this*, which the old `purge`/`auto`/`confirm` could
  not — `purge` named a destination while `auto` named a ceremony. `--safe`
  drops what needs confirming, so it **admits purge**: that is a stronger claim
  of regenerability than trash, not a weaker one.
- **`Candidate.tier` is the rule's word; `Candidate.purge` is where it goes.**
  Two fields because `--purge` overrides only the destination. Rewriting the
  tier would let one flag cancel a confirmation it has nothing to do with, so
  `--safe` and the refusal read `tier` and `apply` reads `purge`.
- **The plan says what will happen, so `apply` takes no removal mode.** That is
  what lets `preview` print exactly what `clean` does instead of a description
  kept in step by hand.
- The denylist stays absolute: no flag and no tier overrides it, `purge`
  included. Nothing goes whole that has a protected directory inside (`is_denied_whole`).
- **Trashing is batched** — one backend call, not one per candidate, because on
  macOS each is a ~230 ms `osascript` round-trip. The per-item loop survives as
  the diagnostic path, run only when the batch reports a failure.
- **The core reads no clock and no environment.** `now` and `UserDirs` come from
  `cli/src/env.rs`; that is what makes every rule testable with a temp directory
  standing in for a home.
- **Every path the tool acts on is made absolute in `Args::resolve`**, through
  `args::absolute` — `std::path::absolute`, never `canonicalize`. A rooted rule
  is compiled against an absolute root (`~` resolves to one), so a relative path
  produces nodes no such glob can match and the run silently claims nothing:
  `preview .` inside a project said "Nothing to clean" while `preview /full/path`
  to the same directory found gigabytes. The core cannot do this itself — it
  reads no environment, so it has no working directory to join.
  **Known limitation:** the working directory the kernel returns is already
  symlink-resolved, so a home behind a symlink (`/var` → `/private/var` on
  macOS) makes `~`-rooted rules miss a relative path. Fixing that would mean
  `canonicalize`, which would report and remove somewhere the user never named.
- **No candidate nests inside another** (`detect` never descends into a match),
  which is what lets totals be summed and removals not repeat.
- **A measured total is keyed on its absolute path**, never on the row it came
  from. That is what lets a walk outlive the screen moving on, and it is why the
  browser has no generation counter: a stale answer is not wrong, it is just
  about somewhere else. **A rule change is the exception** — `Sizer`'s `epoch`
  drops answers measured against rules no longer in force, which is a different
  question rather than a different place.
- **Sizes are copied onto the rows before they are sorted.** Sorting first and
  filling the column in after leaves "by size" showing name order in any
  directory measured earlier, because `absorb_sizes` re-sorts only when a walk
  finishes and there no walk has to run. `App::arrive` is the one place that
  orders classify → request → apply → sort.
- **The current directory is a row, not the `..` row.** `..` is the way out;
  `App::here` is what the screen is about. Its figures are the sum of the
  listing — walking `cwd` would cover every row a second time, through them.
- **A fixed column is as wide as its label plus a sort arrow.** `created↑` in a
  seven-wide column shifted every separator after it, in the header only, and
  only while that column sorted.
- **The TUI cancels only what the user asks it to** (`r`) and what exit
  requires. Cancelling on navigation destroyed work that was about to be wanted.
- **The tool never writes the config file except `config init`,** which refuses
  to overwrite without `-f`. v0.4's comment-preserving write-back is gone with
  the TOML it was built on: the YAML editor that could have replaced it produces
  wrong indentation on the one operation it was needed for (appending a mapping
  to a sequence), and a config editor that can corrupt a config is worse than
  none. An **absent `rules:` still means "leave the built-ins alone"**, and an
  empty list still means "no rules".
- **A colour and a candidate are decided by the same code.** `detect::claim` and
  `Rules::state` both run `matching` → `excluded` → `predicates_hold`, in that
  order. A `target/` with no `Cargo.toml` beside it is `in scope`, not
  `included`, because that is what `clean` would do with it.
- **`in scope` is a state of its own.** "My rule does not cover this" and "my
  rule is not running" are different problems, and folding them together leaves
  the user unable to tell which they have.
- **Anything that really deletes is `#[ignore]`d** and run by `just smoke-trash`
  — with **no name filter**. One used to be there and stopped matching when the
  test it named was renamed, so the recipe ran zero tests and reported success.
- **`just lint-windows` compiles for Windows; it does not run there.** Anything
  about the *shape* of a path is invisible to the local gate: `/x` is absolute on
  Unix and drive-relative on Windows, and `canonicalize` returns a verbatim
  `\\?\C:\…` there and a plain path here. Both reached `main` green and were
  caught only by the CI matrix. A test that hard-codes a path literal, or that
  canonicalises a fixture, needs a thought about the other two platforms.

## Configuration

`disk-tools` reads a YAML file (see [the v0.7 snapshot](kb/architecture/2026.08/2026.08.01-parts-and-pools.md) for the rule model): `$XDG_CONFIG_HOME/disk-tools/config.yml` when
that is set (on **every** platform), otherwise `%APPDATA%\disk-tools\config.yml`
on Windows and `~/.config/disk-tools/config.yml` elsewhere. `--config <PATH>`
overrides it; `disk-tools config init` writes the commented defaults, and refuses to overwrite without `-f`.

The file supplies both rule lists. An absent `clean-rules:` leaves the built-ins alone;
an empty list means none. A leftover `config.toml` with no `config.yml` beside it
is an **error**, not a fallback: ignoring it would run `clean` under rules the
user did not write. `root` is required, and `"*"` is how a rule says
it applies wherever the scan goes. `tier` is one of `purge` / `trash` /
`confirm`, and `"auto"` is an **error** naming `trash` rather than an alias.

The **denylist is not in the file** and cannot be put there, and neither is
`--yes` or a global `--purge`. Per rule, `tier = "purge"` says the same thing
about exactly what that rule claims, which is finer and visible where it applies;
the git guard is `requires-clean-repo` for the same reason.

Precedence is **flag > file > built-in default**, expressed in exactly one place
(`Args::resolve`). No overridable flag carries a clap `default_value`: with one,
`--min-size 0` and an absent `--min-size` would arrive identical, and the first
has to beat the file while the second defers to it. One limitation: a boolean
turned **on** in the file cannot be turned back off from the command line, since
a flag can only be passed or not passed.

What configuration exists beyond that is build-time:

| File | Holds |
|------|-------|
| `Cargo.toml` (workspace) | `version`, `edition = "2024"`, `rust-version = "1.88"`, inherited by both crates |
| `core/Cargo.toml` | The optional `serde` and `duplicates` features; `windows-sys` under `[target.'cfg(windows)'.dependencies]`. **blake3 carries `features = ["pure"]`** — its default build assembles x86 sources through `cc`, which needs `ml64.exe` on the Windows target and so breaks `just lint-windows` on a Unix host |
| `cli/Cargo.toml` | Enables the core's `serde` feature for `--json`; `yaml_serde` (the maintained fork of the archived `serde_yaml`) for the config |
| `.gitattributes` | `* text=auto eol=lf` — a CRLF checkout would fail `cargo fmt --check` on Windows |

`.gitignore` also lists `.env`, `.direnv/`, `chat/` and `logs/`; none of these
exist in the repository — they are leftovers from the initial scaffold, not
features.

## Knowledge Base

All agentic documentation lives under `kb/` with a fixed chronological layout:

```
kb/<folder>/<YYYY.MM>/<YYYY.MM.DD>-<slug>.md
```

| Folder | Purpose | Latest snapshot |
|--------|---------|-----------------|
| `kb/architecture/` | System design, key patterns | `2026.08/2026.08.02` |
| `kb/guides/` | Developer-facing how-tos | `2026.12/2026.12.23` |
| `kb/benchmarks/` | Recorded performance/memory measurements | `2026.08/2026.08.01` |
| `kb/concepts/` | Concept documents (`/write-concept`) | `2026.07` |
| `kb/specs/` | Feature specs (`/write-spec`) | `2026.07/2026.07.30` |
| `kb/brainstorms/` | Brainstorm sessions (`/brainstorm`) | `2026.07` |
| `kb/research/` | Research reports (`/research`) | `2026.12/2026.12.23` |
| `kb/plans/` | Execution plans (`/brainstorm`) | `2026.07/2026.07.25` |
| `kb/handoffs/` | Task handoffs (`/implement-task`) | `2026.07/2026.07.27` |

Files are always written under a `<YYYY.MM>/` folder — never directly under `kb/<folder>/`. Filenames begin with `<YYYY.MM.DD>-` and never include the folder name. `ak kb create` does both.

`kb/tasks/<KEY>-<slug>/` is the exception: the tracker, where a new spec, plan or handoff lives beside
its task. `kb/specs/`, `kb/plans/` and `kb/handoffs/` are the record up to v0.7. Frontmatter is `uid`,
`title`, `description` and `created` — any other key fails `ak kb fix plan` — and the `#` heading
repeats `title`.

## Documentation

**Architecture** (snapshots from `kb/architecture/`)
- [After v0.7: removing from the browser, and what a progress report may claim](kb/architecture/2026.08/2026.08.02-removal-from-the-browser.md) — why a keypress needs a modal to supply intent, why the trash and purge halves count differently, where the tidying belongs
- [After v0.7: parts, pools, and what a configuration cannot say for itself](kb/architecture/2026.08/2026.08.01-parts-and-pools.md) — why the cross product could not say "or", why pools are exclusive, and what `--explain` is answering
- [After v0.6: a second source of candidates](kb/architecture/2026.07/2026.07.30-duplicates.md) — why `--dup` is a flag and not a verb, what the staged funnel costs, what the keeper rule went through
- [After v0.5: two verbs, three tiers, and a plan that says what it will do](kb/architecture/2026.07/2026.07.30-preview-and-clean.md) — what was ceremony and what was a guard, why `--purge` must not rewrite a tier, display versus plan
- [After v0.4: the browser, and why it does not scan](kb/architecture/2026.07/2026.07.27-tui-lazy-model.md) — the lazy model, what replaced the generation counter, what four rounds of real use found
- [After v0.3: detection as data](kb/architecture/2026.07/2026.07.26-overview.md) — the rule engine, the config path, multi-root `clean`, which invariants moved
- [Overview](kb/architecture/2026.07/2026.07.25-overview.md) — the three-phase pipeline, data model, invariants, platform splits
- [Rust crate structure](kb/architecture/2026.07/2026.07.25-rust-crates.md) — workspace, feature flags, unsafe policy

**Guides** (snapshots from `kb/guides/`)
- [Releasing](kb/guides/2026.12/2026.12.23-releasing.md) — the version flow, what CI does with a tag, the macOS stubs
- [Development](kb/guides/2026.07/2026.07.25-development.md) — workflow, justfile recipes, CI, benchmark harness
- [Testing](kb/guides/2026.07/2026.07.25-testing.md) — test layout, platform gating, fixture patterns

**Benchmarks** (snapshots from `kb/benchmarks/2026.07/`)
- [v0.1 scan performance and memory](kb/benchmarks/2026.07/2026.07.25-v0.1-scan-performance.md)
- [What the cleanup engine costs](kb/benchmarks/2026.07/2026.07.25-clean-latency.md) — the git guard at ~23 ms per repository
- [The trash backend](kb/benchmarks/2026.07/2026.07.25-trash-backend.md) — 10,000 files across three platforms
- [What detection costs](kb/benchmarks/2026.07/2026.07.26-detect-budget.md) — 285 ns per node before v0.3's rule engine, 201 ns after
- [What the duplicate search costs](kb/benchmarks/2026.07/2026.07.30-duplicate-cost.md) — the funnel on real trees, and what the 1 MiB floor is worth
- [What duplicate rules are worth](kb/benchmarks/2026.08/2026.08.01-duplicate-rules-cost.md) — a rooted pool: 49.8 GiB read in 13.6 s becomes 125 MiB in 0.38 s
