"""The notes of a release: the done tasks of the kb iteration named after its version.

    python3 ci/notes.py <version> [<kb dir>]

`<version>` is `X.Y.Z` or a rehearsal `X.Y.Z-rc.N`, which reads the iteration `X.Y.Z`. The
iterations are `<kb>/tasks/_iterations.yml` (`ak kb iteration`), a task's iteration and status its
`task.md` frontmatter. Read with nothing but the standard library: the files are what `ak` writes,
one `key: value` a line. No iteration of that name is an error — `bump` makes it.
"""

import os
import re
import sys


def unquote(value):
    value = value.strip()
    if len(value) >= 2 and value[0] == value[-1] and value[0] in "\"'":
        inner = value[1:-1]
        return inner.replace('\\"', '"').replace("\\\\", "\\") if value[0] == '"' else inner.replace("''", "'")
    return value


def iteration_number(kb, name):
    number = None
    with open(os.path.join(kb, "tasks", "_iterations.yml"), encoding="utf-8") as f:
        for line in f:
            m = re.match(r"^-?\s*(number|name):\s*(.*)$", line.strip())
            if not m:
                continue
            if m.group(1) == "number":
                number = unquote(m.group(2))
            elif unquote(m.group(2)) == name and number is not None:
                return number
    return None


def frontmatter(path):
    fields = {}
    with open(path, encoding="utf-8") as f:
        if f.readline().strip() != "---":
            return fields
        for line in f:
            if line.strip() == "---":
                break
            m = re.match(r"^([A-Za-z_]+):\s*(.*)$", line)
            if m:
                fields[m.group(1)] = unquote(m.group(2))
    return fields


def key(task_id):
    m = re.search(r"(\d+)$", task_id)
    return int(m.group(1)) if m else 0


def main():
    if len(sys.argv) not in (2, 3):
        sys.exit("usage: notes.py <version> [<kb dir>]")
    version = sys.argv[1]
    kb = sys.argv[2] if len(sys.argv) == 3 else "kb"
    name = version.split("-", 1)[0]
    number = iteration_number(kb, name)
    if number is None:
        sys.exit("notes: no iteration %s in %s/tasks/_iterations.yml" % (name, kb))
    tasks = []
    root = os.path.join(kb, "tasks")
    for entry in sorted(os.listdir(root)):
        path = os.path.join(root, entry, "task.md")
        if not os.path.isfile(path):
            continue
        fields = frontmatter(path)
        if fields.get("iteration") == number and fields.get("status") == "done":
            tasks.append((fields.get("id", entry), fields.get("title", entry)))
    print("# disk-tools v%s\n" % version)
    if tasks:
        for task_id, title in sorted(tasks, key=lambda t: key(t[0])):
            print("- %s — %s" % (task_id, title))
    else:
        print("No task is recorded as done in iteration %s." % name)


if __name__ == "__main__":
    main()
