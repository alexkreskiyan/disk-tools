---
uid: 01MAKZ215MZZT9A7TT5WWKDDXX
title: "Spec: DT-7"
description: "The specification of DT-7: Rules that run a command"
created: 2026-12-24
---

# Spec: DT-7

Concept: [rules with expressions](../../concepts/2026.12/2026.12.24-rule-expressions.md), its third step.

## Why

Docker's images and a shared Cargo cache cannot be cleaned by removing paths. Their own tools can.

## The work

- `run(…)` in `clean`: `core/src/expr/run.rs` checks it and makes a `Command` for a match. No shell.
- The core starts nothing. `apply_running` takes a runner; the frontend's is `cli/src/run.rs`.
- Actions of one match go in order, and the first that does not succeed is the last.
- A rule without `parts` is planned by `plan_alone`, once, when no path was given. In the plan its `path`
  is where the command runs.
- Commands stand apart in the report, are candidates like any other for `--yes` and `--safe`, and are in
  `--json` as `actions` of a plan and `ran` of an outcome.

Decided here:

- Durations got `s`, `min` and `h`: without them `timeout` could not say ten minutes. One above a day is
  refused, because `timeout=10m` would be ten months.
- A program written with a path has to have a full one. A relative one would be whatever lies in the match.
- The program is named by the rule and never taken from the match.
- `--min-size` compares the match, since what a command frees is unknown.
- `timeout` stops the program started, not what that one started. A process group of its own would reach
  those and keep Ctrl-C from all of them.

## Acceptance

- `preview` starts nothing, `if_ok` included.
- A path with spaces arrives as one argument.
- A stopped Docker is a skip and exit 0; a failed command is exit 1.
- With `confirm`, nothing runs without `--yes`.

## Deferred, and not doing

- Commands from the browser.
- A lock against two runs, and the log line: DT-8.
