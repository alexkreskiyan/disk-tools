---
uid: 01MAHXF752DMZYD8JB68MWQZGN
title: "Spec: DT-9"
description: "The specification of DT-9: Run a subset of the rules"
created: 2026-12-23
---

# Spec: DT-9

## Problem

One config cannot serve both a nightly run and a "disk is full" run. The way round is two files, which
drift apart.

## Change

`preview` and `clean` take `--rule <NAME>` and `--tag <TAG>`, both repeatable; a rule runs when it is
named or carries one of the tags. A rule in the file, clean or duplicate, may carry `tags: [nightly]`.

**The result is a part of the full plan, never something else.** Every rule still claims what it would
claim, in the same order, and only then are the claims of the others dropped. Leaving the others out
earlier would hand their directories to a later, broader rule with another tier.

- Without a path only the selected rules' roots are walked.
- `--dup` selects among the duplicate rules; the clean rules go on pruning.
- `--older-than` adds its own rule, which is always selected.
- `--rule` runs a rule the file has switched off (`enabled: false`), once: a flag beats the file, and
  "kept for the day the disk is full" is what such rules are for. `--tag` does not.
- A name or tag no rule has is an error (exit 2), and so is a named rule that cannot apply on this
  machine: a typo in a scheduled command must not look like a clean disk.

## Acceptance

- `clean --rule X` removes exactly what `clean` would have removed under X, were X enabled.
- `--explain` lists the selected rules.
- Both flags complete on Tab from the config in force.
