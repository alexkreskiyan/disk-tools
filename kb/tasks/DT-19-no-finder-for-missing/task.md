---
uid: 01MAZ8BDMW6TG5791G0Y1XSZBY
id: DT-19
title: Do not ask the trash for a path that is not there
description: One vanished path fails the whole batch and everything goes one by one; three tests wait on Finder for minutes in CI, where it never answers.
type: bug
status: done
priority: medium
created: 2026-12-29
repos:
  - disk-tools
size: small
use_worktree: false
iteration: "6"
branches:
  disk-tools:
    - dt-19-no-finder
---

# Do not ask the trash for a path that is not there

One vanished path fails the whole batch and everything goes one by one; three tests wait on Finder for minutes in CI, where it never answers.
