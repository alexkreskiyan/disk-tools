---
uid: 01MAYVSTQTAP8H0TYEYM76T379
title: "Spec: DT-16"
description: "The specification of DT-16: Count what APFS clones really free"
created: 2026-12-28
---

# Spec: DT-16

## Why

A plan promised 129G for a directory of VM disks that gives back 1.5G. See the [task](task.md).

## The work

- `core/src/clones.rs`: `getattrlist` for one file. The fifth function allowed `unsafe`.
- `Candidate.least`: `allocated` less files with a name outside, less what clones may hold. `None` where
  the volume does not count. `CleanPlan::least()` is the sum, or `None` when any candidate has none.
- `shared` is also set by clones. The report says "at most X, at least Y" when the two read differently.
- Duplicates go through the same: a copy that is a clone of the kept one frees nothing.

Decided here:

- **The clone id is not used.** `a`, `b`, `c` are clones; 5M of `c` is rewritten. Then `a` and `b` have one
  id and reference count 2, `c` another id, and `c` still holds 15M of theirs. A plan with `a` and `b` has
  every file of the id and frees 5M, not 20M. So only private bytes count, and a set of clones that all go
  is promised less than it frees.
- A clone id of 0 means the volume does not count (exFAT answers zeroes, not an error).
- The private size of a compressed file leaves its data out. It is taken whole when its reference count
  is 1: the first write unpacks it, so its blocks are never shared in part.
- A file with two names has a full private size, so hardlinks are judged first and apart.

## Acceptance

- Removing a clone promises only what was written since; a hardlink with a name outside promises nothing.
- An empty directory leaves the sum of the plan known.
- Off APFS the report is what it was.

## Deferred, and not doing

- `scan`, the browser's figures and `--min-size` go by allocated size.
- Clones on btrfs and XFS.

## Measurements this rests on

2026-12-28, macOS 27.2, release build, warm cache:

| What | Result |
|---|---|
| `~/.lima`, 10 candidates | at most 129.0G, at least 1.5G |
| a `target/` of 42 861 files | 3.8G, at least 3.1G; 0.5 s, was 0.2 s |
| one call | 15–30 µs; 9 ms for a VM disk of tens of gigabytes |
