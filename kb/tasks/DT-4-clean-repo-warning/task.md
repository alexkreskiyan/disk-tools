---
uid: 01MAHX8JY7MZQVCWD5RDCCGB28
id: DT-4
title: Warn about a build rule with no git guard
description: A config rule that purges build output without saying requires-clean-repo is reported, since the built-in it replaces sets it.
type: feature
status: done
priority: medium
created: 2026-12-23
size: small
use_worktree: false
iteration: "2"
branches:
  disk-tools:
    - dt-4-clean-repo-warning
---

# Warn about a build rule with no git guard

A config rule that purges build output without saying requires-clean-repo is reported, since the built-in it replaces sets it.
