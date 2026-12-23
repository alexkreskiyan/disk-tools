---
uid: 01MAKCB45PSVDFKNC6RGDCHHDD
title: "Spec: DT-6"
description: "The specification of DT-6: Age a directory by what moves inside it"
created: 2026-12-24
---

# Spec: DT-6

## Problem

`older-than` reads the entry's own modification time. A directory's moves only when an entry directly in
it is added or removed, so a directory written to every hour, deeper down, can look months old.

## Change

A directory is as old as the newest date among itself and everything in it. A file is unchanged.

- No new key: a rule that says `older-than: 30d` about a directory means "untouched", and this is what
  the word says. An existing rule claims the same or less than before, never more.
- The scan already holds every date, so it costs no filesystem call. It is worked out only for a match
  whose other predicates hold.
- `--older-than` goes the same way: a directory with one fresh file in it is no longer taken whole, and
  the pass goes on into it.
- A date nobody recorded anywhere in the subtree makes its age unknown, which matches nothing.
- The browser holds one directory at a time and no dates below it. How it colours a directory under an
  `older-than` rule has to be settled with this task; it must not say more than `clean` would take.

## Acceptance

- A directory whose own date is old and whose content is fresh is not claimed, by a rule or by
  `--older-than`.
- One that is old throughout is claimed whole.
