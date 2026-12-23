---
uid: 01MAHXF6JJSB8X6PYSH3K87PB1
title: "Spec: DT-3"
description: "The specification of DT-3: Say what the disk got back"
created: 2026-12-23
---

# Spec: DT-3

## Problem

"Freed 90 GB" is a sum of sizes. APFS clones, hardlinks from outside and the trash itself make it
wrong, and a nightly log repeats the wrong number every night.

## Change

`clean` reads the free space of every volume it removes from, before and after, and prints what
changed beside the computed total. `--json` carries the same figures.

- The change is the volume's, so whatever else writes meanwhile is in it, and the text says "free
  space", not "freed".
- Read by the frontend: the core stays free of it, and its total keeps its meaning.
- A volume whose free space cannot be read is left out, not shown as zero.

## Acceptance

- After a purge the report names the volume's free space before and after.
- A trash-only removal shows the disk got nothing back, in words.
- `preview` prints none of it.
