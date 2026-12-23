---
uid: 01MAHP3KRCAYQT6XVCN96PREDW
title: "Spec: DT-1"
description: "The specification of DT-1: disk-tools version: install, switch and remove released versions"
created: 2026-12-23
---

# Spec: DT-1

## Why

A released binary could be updated only by running the installer again. agent-kit updates itself with
`ak version add latest --set` and goes back with `ak version set`; this tool does the same, before its
first release, so no installation has to be moved to another layout later.

## The work

`disk-tools version get | list [--available] | add <version|latest> [--set] | set <version|latest> |
remove <version>`, in `cli/src/version/`.

- A version is `<root>/versions/v<X.Y.Z>/`, holding the program; `<root>/current` links to the one in
  use, a junction on Windows. The root is `~/.local/share/disk-tools`, `%LOCALAPPDATA%\Programs\disk-tools`
  on Windows, or `DISK_TOOLS_ROOT`. The installers write the same layout.
- `add` checks the archive against `SHA256SUMS`, unpacks it into a stage beside the versions, runs it
  with `--version`, and only then renames it into place. A failure leaves nothing.
- A name is parsed before it becomes a path, so `remove ../..` is a usage error.
- `latest` is never a rehearsal; one is installed by its name.
- `set` says when another copy comes first on `PATH`.
- No config is read: one that only a newer version understands must not stop the update to it.
- `--explain` says what would be downloaded, linked or deleted, and does none of it.

**`curl` and `tar` do the downloading and unpacking.** macOS and Windows 10 ship both and the installers
need them anyway. An HTTP client brings a TLS stack, whose C code the project keeps out for
`just lint-windows` (see blake3's `pure` in `core/Cargo.toml`).

## Deferred, and not doing

- No background check for a newer version: only `add` and `list --available` touch the network.
- No signature. `SHA256SUMS` comes from the same place as the archive, so it guards against a damaged
  download and not a substituted one.
- The Windows junction is compiled and linted here, and run only by the mirror's CI, after a merge.

## Measurements this rests on

None.
