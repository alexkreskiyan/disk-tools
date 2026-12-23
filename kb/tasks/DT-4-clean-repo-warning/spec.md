---
uid: 01MAHXF6VW872YH00MAK74BG5F
title: "Spec: DT-4"
description: "The specification of DT-4: Warn about a build rule with no git guard"
created: 2026-12-23
---

# Spec: DT-4

## Problem

The built-in `rust-target` leaves a project with uncommitted work alone. A config that rewrites the
rule and leaves `requires-clean-repo` out gets `false`, and nothing says the guard is gone.

## Change

Reading the config warns about a part that has all of these: its rule's tier is `purge`, one of its
`includes` is a pattern a built-in guards, and it does not say `requires-clean-repo`. The message names
the rule, the part and the key.

Writing the key either way silences it: `false` is a decision, an absent key may be an oversight. The
default stays `false`, since a changed default would change what an existing config removes.

## Acceptance

- The warning appears on stderr for such a part, and not for one that says `true` or `false`.
- What is removed does not change.
