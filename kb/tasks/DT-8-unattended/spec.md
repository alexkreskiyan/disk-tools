---
uid: 01MAKZ7Q0CW3BSB4K1JCKAMZBX
title: "Spec: DT-8"
description: "The specification of DT-8: Run unattended"
created: 2026-12-24
---

# Spec: DT-8

Concept: [rules with expressions](../../concepts/2026.12/2026.12.24-rule-expressions.md), its last step.

## Why

A nightly run has nobody watching. Its log has to say in a line whether it did its work, and it must not
collide with a run typed by hand.

## The work

- `--quiet` on both verbs: one line on stdout with the time, what went, what did not and the free space
  after. A line also when nothing went. Failures and skips on stderr.
- `clean` holds a lock from before the scan until it ends; a second one exits 2. The lock is the system's
  on an open file, so a killed run leaves none. Where it cannot be made, `clean` goes on without.
- The exit codes are written down.

Decided here:

- The time is UTC: the standard library knows no local offset, and a dependency for it is not worth it.
- The browser takes no lock. Its removal is asked for by a person looking at the screen.

## Acceptance

- `--quiet` prints one line whatever happens, and nothing beside it when all went well.
- A second `clean` removes nothing, says why and exits 2, while `preview` works.
- Under launchd: the trash works or says why it does not, and what cannot be read is counted.

## Checked under launchd

macOS 27.2, 2026-12-24, a job of the user's `gui` domain with `ProcessType` `Background`:

- One directory went to the Trash and one was destroyed; the line and exit 0 were right. No question about
  controlling Finder held it up. Whether another machine asks, this does not say.
- `PATH` was `/usr/bin:/bin:/usr/sbin:/sbin`: `docker` and `brew` were skipped as not installed, and named.
- Not checked: folders that need Full Disk Access.
