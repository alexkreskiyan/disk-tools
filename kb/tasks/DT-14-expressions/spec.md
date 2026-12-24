---
uid: 01MAKVABMWAM40E7FQA5XG9EJJ
title: "Spec: DT-14"
description: "The specification of DT-14: Rule expressions and when"
created: 2026-12-24
---

# Spec: DT-14

Concept: [rules with expressions](../../concepts/2026.12/2026.12.24-rule-expressions.md). This is its first
step: the language, and `when` on a part.

## Why

Each new question about a match was a new key. `when` is one key for all of them.

## The work

- `core/src/expr/parse.rs` reads the whole grammar, lists and named arguments included, and keeps where
  each thing was written. `check.rs` types and compiles against one table, `ROWS`.
- A question answers yes, no or unknown. Unknown survives `not`, and takes nothing.
- `requires` and `older-than` are built from the same functions. `requires-clean-repo` stays the guard in
  `plan`, which names what it refused; `git.clean` is a question and names nothing.
- A repository git cannot read is unknown to `git.clean` and still guarded by `requires-clean-repo`.
- Both sides of `and` and `or` are free of effects, so the one that reads less is asked first.
- Free space is read by the frontend and handed to `Rules`; repositories are asked once a pass.
- The browser's listing says it does not know what is in a directory; the sizing worker looks.
- An error stops the run before anything is walked, exit 2, and points at the place.
- `--explain` prints a part's whole condition, the shorthand written out.

Found on the way: `requires: src/main.rs` was documented and has never matched, since names alone are
compared. The documents say so now, and such a part is named on stderr.

## Acceptance

- `older-than: 30d`, `dir.age >= 30d` and `not dir.age < 30d` find the same.
- A match nobody knows the age of is taken by neither `dir.age < 30d` nor its `not`.
- The scan and the disk answer every question alike.
- A mistake is refused with its place.

## Deferred, and not doing

- `clean` (DT-15) and `run` (DT-7) add rows and actions to this.
- A file's colour in the browser does not wait for git or the volume.
