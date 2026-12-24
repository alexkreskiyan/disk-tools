---
uid: 01MAKCQEY4HZC4S4SA0ZQBM1FY
title: "Spec: DT-13"
description: "The specification of DT-13: Free space unchanged after a removal on Linux"
created: 2026-12-24
---

# Spec: DT-13

## Problem

In a Linux container `clean` removed 8.6 MB and printed `(+0B)`. Measured in a container on the same
machine: `statvfs` did not move for 2.6 s after a 50 MB file was removed, and moved after `sync`.

## Change

On Linux the volume is synced (`syncfs`) before each reading of its free space.

## Acceptance

- In a container the report shows the space a removal gave back.
