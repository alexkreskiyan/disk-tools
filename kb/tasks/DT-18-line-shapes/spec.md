---
uid: 01MAZ8BEH8FR26N1Y8FTWT487A
title: "Spec: DT-18"
description: "The specification of DT-18: Let paths_from read lines of several shapes"
created: 2026-12-29
---

# Spec: DT-18

## Why

`brew cleanup -n` has a line of its own for broken links and for empty directories. A run where nothing else
is left has no line of the shape the rule gives, reads as a changed tool, and `clean` exits 1.

## The work

- `line` is a shape or a list of them; the first that fits a line gives its path.
- An output where none fits stays a failure. Passing it over would hide a tool that changed its words.

## Acceptance

- An output of broken links alone is a list, and they are removed.
- One shape written as a string reads as before.
