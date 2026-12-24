---
uid: 01MAKCQEFXH0V312JZJNXNQ33M
id: DT-13
title: Free space unchanged after a removal on Linux
description: "clean printed (+0B) after removing 8.6M in a container: the filesystem counts freed space only once it has synced, so it is synced before each reading."
type: bug
status: done
priority: medium
created: 2026-12-24
size: small
use_worktree: false
iteration: "3"
branches:
  disk-tools:
    - dt-13-linux-free-space
---

# Free space unchanged after a removal on Linux

clean printed (+0B) after removing 8.6M in a container: the filesystem counts freed space only once it has synced, so it is synced before each reading.
