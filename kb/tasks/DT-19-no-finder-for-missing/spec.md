---
uid: 01MAZ8BFC12PJ9XPCSPA4PRGAD
title: "Spec: DT-19"
description: "The specification of DT-19: Do not ask the trash for a path that is not there"
created: 2026-12-29
---

# Spec: DT-19

## Why

The trash backend on macOS asks Finder. In CI the user `ci` gets no answer, and three tests of paths that do
not exist waited for minutes each: `an_entry_that_would_not_go_is_named_and_not_counted`,
`an_unusable_backend_skips_rather_than_fails`, `trash_failure_is_reported_as_data`. A user pays too: one
path gone since the plan fails the batch, and all the others go one call each.

## The work

- `still_there` in `core/src/trash.rs`, before the batch and before a single call. What is gone is named as
  a failure, as it was, and is not sent.
- CI on macOS runs the whole `just verify` with a stand-in for `osascript` that writes its calls down, and
  fails when there are any. The four tests skipped there have not touched the trash for some versions.

## Acceptance

- No test that is not `#[ignore]`d starts `osascript`.
- One path that is gone leaves the rest to go in one call.

## Deferred, and not doing

- Trashing without Finder (`NSFileManager`), which would let `just smoke-trash` run there.
