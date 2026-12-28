---
uid: 01MAYVCBFV3ADXRWFFZG3D1PJJ
id: DT-16
title: Count what APFS clones really free
description: "On macOS a clone reports its full size, so a plan promises more than the disk gets back: ask each candidate's files for private size and clone id, and report a range."
type: feature
status: done
priority: medium
created: 2026-12-28
repos:
  - disk-tools
size: full
use_worktree: false
iteration: "5"
branches:
  disk-tools:
    - dt-16-clones
---

# Count what APFS clones really free

On macOS a clone reports its full size, so a plan promises more than the disk gets back: ask each candidate's files for private size and clone id, and report a range.

## Why

Seen on 2026-12-28: six Lima VM disks and the images they were cloned from added up to about 180G by
allocated size, and hold about 45G. Removing the three VMs made from them would have freed 1.5G.

`(shared)` and "at most" come from hardlinks alone. The README lists clones as a known limitation.

## What macOS gives

`getattrlist` with `FSOPT_ATTR_CMN_EXTENDED`, checked on files made with `cp -c`:

| Files | Private size | Clone id | Reference count |
|---|---|---|---|
| three untouched clones of 20M | 0 each | the same | 3 |
| two clones of 20M, 5M rewritten in one | 5M each | differ | 1 |

- `ATTR_CMNEXT_PRIVATESIZE`: what goes when this file alone goes.
- `ATTR_CMNEXT_CLONEID` and `ATTR_CMNEXT_CLONE_REFCNT`: files of one id are the same blocks. That a plan
  holds all of them does **not** say the blocks go: see the [spec](spec.md).
- Clones that have diverged share blocks and no id, so for them there is only a range: from the sum of
  private sizes to the allocated size.

## To settle

- One call per file: only for the files of candidates, never for the whole walk. Measure it on a large
  `target/`.
- What the report prints for a range, and what `--json` carries.
- `unsafe`: today it is allowed for four Windows functions only.
