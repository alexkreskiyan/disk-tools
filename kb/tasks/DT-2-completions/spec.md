---
uid: 01MAHXBPFAB4HV9FV2Y8HB9EW5
title: "Spec: DT-2"
description: "The specification of DT-2: Tab completion, answered by the program"
created: 2026-12-23
---

# Spec: DT-2

## Problem

The tool has five verbs and some thirty flags, and `version set` takes a name only the disk knows. No
shell completes any of it.

## Change

`disk-tools completions <shell>` prints a stub, as `ak completions` does. The stub calls `disk-tools`
back on every Tab (`clap_complete`'s dynamic engine) and the program answers from its own clap tree.

- The stub is asked for by `DISK_TOOLS_COMPLETE`, not by the default `COMPLETE`, which any program may
  export.
- `version set` offers what is installed and `latest`; `version remove` leaves out the one in use;
  `version add` offers `latest` alone, since what is published is the server's to say.
- A Tab never uses the network.
- No config is read to print the stub: it runs at every shell's start.

`clap_complete`'s engine is behind its `unstable-dynamic` feature. The lock file holds the version, and
the integration tests put the question the way the stub does.

## Acceptance

- Commands, flags, flag values and paths complete, and so does an alias in zsh.
- The versions offered are those installed, with or without the leading `v` as typed.
- A broken config does not stop the stub.
