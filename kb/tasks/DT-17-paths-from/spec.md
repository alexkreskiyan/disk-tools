---
uid: 01MAYVSVRJTGTNKBC5JQG3SPJJ
title: "Spec: DT-17"
description: "The specification of DT-17: Take the list of what to remove from a command"
created: 2026-12-28
---

# Spec: DT-17

## Why

`preview` cannot say what a `run` frees, and the denylist does not reach into one. See the [task](task.md).

The store this is needed for is Homebrew: `brew cleanup -n` names old versions and downloads by path, and
its nightly rule is a `run` today. `cargo clean -n -v` works too, but names the whole of `target/`.

## The work

- `paths_from(program, arguments…, line="…{}…")` gives entries, so `remove`, `.older` and `.except` take
  it as they do `entries(…)`. `core/src/expr/listing.rs`.
- `plan_asking` takes whoever starts the command; the frontend's is `Lister` in `cli/src/run.rs`, which
  asks one command once. `plan` starts nothing.

Decided here:

- **What is named is looked up in the scan of the match.** Sizes, dates and the denylist come with it, and
  a path outside is out of reach. It stays and is named in the report, unless
  another match takes it: two parts may share one list. One that is gone is passed over,
  and so is the match itself, which `cargo clean` names last.
- **`line` is written and not guessed.** Homebrew puts a size after the path; cutting a bracket off by
  guess could turn `a (1)` into `a`.
- **An answer in another shape takes nothing** and fails a `clean`: a relative path, or no line that fits.
- **It needs `parts`.** Without a match there is nothing to be inside of.
- No `run(…, preview=[…])`: an estimate may differ from what goes.

## Acceptance

- `preview` gives the size, `clean` removes the same paths, and nothing else on the list.
- `--explain` starts nothing; the browser does not offer such a rule.
- A failed command removes nothing and is exit 1; one not installed is a skip.

## Deferred, and not doing

- Tools that print several paths in a line, as `go clean -n -cache` does.
