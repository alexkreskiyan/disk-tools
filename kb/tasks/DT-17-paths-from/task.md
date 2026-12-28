---
uid: 01MAYVCCGAT92658XB250G10SH
id: DT-17
title: Take the list of what to remove from a command
description: remove(paths_from(...)) runs a tool's own dry run, such as cargo clean -n -v, and disk-tools removes the paths it named, so preview knows the size and the denylist holds.
type: feature
status: done
priority: medium
created: 2026-12-28
repos:
  - disk-tools
size: full
use_worktree: false
iteration: "5"
branches:
  disk-tools:
    - dt-17-paths-from
---

# Take the list of what to remove from a command

remove(paths_from(...)) runs a tool's own dry run, such as cargo clean -n -v, and disk-tools removes the paths it named, so preview knows the size and the denylist holds.

## Why

`preview` says of a `run` that what it frees is not known. Some tools can list it:

| Command | What it prints |
|---|---|
| `cargo clean -n -v` | a path per line; checked with cargo 1.99.1 |
| `cargo sweep -d -v` | paths inside debug log lines; checked with 0.8.0 |
| `brew cleanup -n` | said to print paths with sizes; not checked |
| `docker … prune` | no paths: the data is inside the VM |

## The idea

```yaml
clean: remove(paths_from("cargo", "clean", "-n", "-v", in=dir.parent))
```

The command only names; disk-tools removes. So the plan is exact, the tier applies, and the denylist
holds for every path, which it cannot for `run`.

The [concept](../../concepts/2026.12/2026.12.24-rule-expressions.md) left out a command's own dry run,
because `preview` would start something only the user can call harmless. Writing `paths_from` is the user
saying so.

## To settle

- A path outside the match is refused, and so is a relative one or one that is not there.
- `preview` starts it; `--explain` and the browser do not.
- `cargo clean` lists the whole of `target/`. What is unused is already `cargo.unused`, so name a store
  this is needed for before building it.
- The other way, `run(..., preview=[...])`: the command removes and the list is an estimate alone, which
  may differ from what goes.
