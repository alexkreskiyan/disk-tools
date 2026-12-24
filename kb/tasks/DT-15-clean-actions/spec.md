---
uid: 01MAKXNCHDQQZDSWRAMW780B4S
title: "Spec: DT-15"
description: "The specification of DT-15: What a rule does to a match: clean"
created: 2026-12-24
---

# Spec: DT-15

Concept: [rules with expressions](../../concepts/2026.12/2026.12.24-rule-expressions.md), its second step.

## Why

A rule could remove its match or sweep a Cargo directory. "All but the three newest" and "the logs in it"
had no spelling.

## The work

- `clean` on a rule, one action or a list, compiled with the grammar and the table of DT-14:
  `remove(dir)`, `remove(entries(…))` with `.older` and `.except`, `cargo.unused`.
- `plan` turns the steps into `Candidate.actions`, in place of `Candidate.swept`. This changes `--json`:
  what was `swept` is `actions: [{inside: …}]`, and `units`, `of` are `builds: {taken, of}`.
- Entries go where the tier says, the trash included, in one call for all matches.
- The union of a rule's actions holds nothing twice. Each entry is held to the denylist.
- `sweep` runs as `cargo.unused` and is printed so.

Decided here:

- `remove` takes the match or entries in it, and no other path: the plan's sizes and its promise that no
  two candidates overlap rest on that.
- The browser takes whole matches only. A part that leaves its match claims it there too, so a broader rule
  further down cannot take in the browser what it would not on the command line.

## Acceptance

- `except(newest=1)` leaves the newest and the directory, in `preview`, `--json` and on disk.
- An entry of no known date is never taken by `older` or `except`.
- A protected directory in a match stays and is named.
- `sweep` does what it did.

## Deferred, and not doing

- `run` and `path(…)` are DT-7's.
