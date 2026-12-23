---
uid: 01MAHYCHD0RAGF0T2JRKSSZGB4
title: "Spec: DT-5"
description: "The specification of DT-5: Sweep inside a claimed directory"
created: 2026-12-23
---

# Spec: DT-5

## Why

A `target/` in active work grew from 10 to 47 GB in nine days (see the
[scheduled cleanup note](../../research/2026.12/2026.12.23-scheduled-cleanup-gaps.md)). A rule could take
it whole, at the cost of a full build each morning, or leave it.

## The work

A part may carry `sweep: { kind: cargo, unused-for, keep-under }`. The match still claims the directory;
the candidate names what goes from inside it.

- A **unit** is a fingerprint and every artifact with its hash, or one crate's directory in
  `incremental/`. Units go whole. What is not a unit is never taken.
- `unused-for` takes units by their last known use, `keep-under` the least recently used after that.
- A fingerprint's use is watched (`core/src/sweep.rs`): `clean` puts its access time one second before
  its modification time, and a read moves it. Not watched counts as used now. A volume is probed first,
  and one that records no reads is left unwatched.
- `.cargo-lock` is tried when planning and held when removing. A running build skips the directory.
- `tier: purge` is required. The browser drops sweeping parts, since it colours and counts whole paths.
- `on-request: true` on any rule: in force only when `--rule` or `--tag` selects it. Without it a sweep
  and a rule for the whole directory cannot stand in one file, because the first takes both runs.

## Deferred, and not doing

- No other layout than Cargo's. Every kind needs its own evidence of use.
- `cargo sweep`'s `--installed` and `--toolchains` are not copied: an old toolchain's units go unread,
  and age.
- Windows gets no watch: its access times are often off, and move by the hour where on.

## Measurements this rests on

- A build with nothing to do reads `.fingerprint/*/lib-*` and writes nothing. On APFS it moves an access
  time only where that is older than the modification time; the second read moves nothing. So an access
  time cannot date a unit, and a sweep by it takes live dependencies (reproduced with real Cargo).
- With the watch, a project aged by 20 and then 5 days: every development build stayed fresh, and the
  unused `release/` units went.
- One live worktree of `agentik/ak`: 14.7 GB in `incremental/`, 0.4 GB in the first 4000 files of `deps/`.
