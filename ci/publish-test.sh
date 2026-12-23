#!/usr/bin/env bash
# Tests of the release's last steps on a stand-in for the studio's set (ci/fake-set.py): the notes
# from the kb (ci/notes.py), the publish (ci/publish.sh) and the installer (install.sh). The build
# itself (ci/package.sh, zig) is CI's, rehearsed on a `-rc` tag.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
T="$(mktemp -d)"
SERVER=""
cleanup() { [ -n "$SERVER" ] && kill "$SERVER" 2>/dev/null; rm -r -f "$T"; }
trap cleanup EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { echo "ok: $*"; }
refuses() { # refuses <what> <expected message part> <command…>
  local what="$1" part="$2"; shift 2
  local out
  if out="$("$@" 2>&1)"; then fail "$what: succeeded: $out"; fi
  [[ "$out" == *"$part"* ]] || fail "$what: said: $out"
  ok "$what"
}
sha() { if command -v sha256sum > /dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

# --- notes from the kb ------------------------------------------------------------------
mkdir -p "$T/kb/tasks/DT-1-a" "$T/kb/tasks/DT-2-b" "$T/kb/tasks/DT-3-c" "$T/kb/tasks/DT-4-d"
cat > "$T/kb/tasks/_iterations.yml" <<'EOF'
# The iterations this kb plans its tasks into, in order — written by `ak kb iteration`.
iterations:
- number: 1
  name: 0.1.0
- number: 2
  name: 0.2.0
EOF
task() { # task <dir> <id> <title> <status> <iteration or "">
  {
    echo "---"; echo "id: $2"; echo "title: \"$3\""; echo "type: feature"; echo "status: $4"
    [ -n "$5" ] && echo "iteration: \"$5\""
    echo "---"; echo; echo "# $3"
  } > "$T/kb/tasks/$1/task.md"
}
task DT-1-a DT-1 "Первая: с кавычками \\\"внутри\\\"" "done" 1
task DT-2-b DT-2 "Вторая" "done" 2
task DT-3-c DT-3 "Третья, не сделана" in-progress 1
task DT-4-d DT-4 "Четвёртая" "done" ""
notes="$(python3 "$ROOT/ci/notes.py" 0.1.0 "$T/kb")"
[[ "$notes" == *"# disk-tools v0.1.0"* ]] || fail "notes: no heading: $notes"
[[ "$notes" == *"- DT-1 — Первая: с кавычками \"внутри\""* ]] || fail "notes: the done task missing: $notes"
[[ "$notes" != *"DT-2"* && "$notes" != *"DT-3"* && "$notes" != *"DT-4"* ]] || fail "notes: tasks of elsewhere: $notes"
ok "notes: the done tasks of the version's iteration"
notes="$(python3 "$ROOT/ci/notes.py" 0.1.0-rc.2 "$T/kb")"
[[ "$notes" == *"# disk-tools v0.1.0-rc.2"* && "$notes" == *"DT-1"* ]] || fail "notes: a rehearsal reads its version's iteration: $notes"
ok "notes: a rehearsal reads its version's iteration"
refuses "notes: no iteration of the version" "no iteration" python3 "$ROOT/ci/notes.py" 0.9.0 "$T/kb"

# --- the set ----------------------------------------------------------------------------
mkdir -p "$T/set"
python3 "$ROOT/ci/fake-set.py" "$T/set" s3cret "$T/port" &
SERVER=$!
for _ in $(seq 50); do [ -s "$T/port" ] && break; sleep 0.1; done
[ -s "$T/port" ] || fail "the stand-in set did not start"
RELEASE_SET="http://127.0.0.1:$(cat "$T/port")"
export RELEASE_SET PACKAGES_TOKEN=s3cret RELEASE_WAIT=0
held() { [ -f "$T/set/files/$1" ]; }

# A build's output, as ci/package.sh leaves it: an archive per target, sums, notes, installer.
dist() { # dist <version> <marker>
  local d="$T/dist/v$1"
  rm -r -f "$d"; mkdir -p "$d" "$T/pack"
  local target
  printf '#!/bin/sh\necho "disk-tools %s %s"\n' "$1" "$2" > "$T/pack/disk-tools"
  chmod +x "$T/pack/disk-tools"
  for target in aarch64-apple-darwin x86_64-unknown-linux-gnu; do
    tar -czf "$d/disk-tools-v$1-$target.tar.gz" -C "$T/pack" disk-tools
  done
  cp "$T/pack/disk-tools" "$T/pack/disk-tools.exe"
  python3 -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1], "w").write(sys.argv[2], "disk-tools.exe")' \
    "$d/disk-tools-v$1-x86_64-pc-windows-gnu.zip" "$T/pack/disk-tools.exe"
  (cd "$d" && for f in disk-tools-v*; do echo "$(sha "$f")  $f"; done > SHA256SUMS)
  echo "# disk-tools v$1" > "$d/NOTES.md"
  cp "$ROOT/install.sh" "$ROOT/install.ps1" "$d/"
}

# --- publish ----------------------------------------------------------------------------
dist 0.1.0-rc.1 one
PACKAGES_TOKEN="" refuses "publish: no token" "PACKAGES_TOKEN" "$ROOT/ci/publish.sh" v0.1.0-rc.1 "$T/dist"
refuses "publish: not a tag of a version" "vX.Y.Z" "$ROOT/ci/publish.sh" 0.1.0 "$T/dist"

echo "PUT disk-tools/v0.1.0-rc.1/SHA256SUMS 503" > "$T/set/fail"
"$ROOT/ci/publish.sh" v0.1.0-rc.1 "$T/dist" > /dev/null
for f in disk-tools-v0.1.0-rc.1-{aarch64-apple-darwin.tar.gz,x86_64-unknown-linux-gnu.tar.gz,x86_64-pc-windows-gnu.zip} SHA256SUMS NOTES.md install.sh install.ps1; do
  held "disk-tools/v0.1.0-rc.1/$f" || fail "publish: $f not in the set"
done
held index.json || fail "publish: no index.json"
[ "$(jq -r '.prereleases[0].version' "$T/set/files/index.json")" = 0.1.0-rc.1 ] || fail "publish: the rehearsal not under prereleases"
[ "$(jq -r '.prereleases[0].targets | join(",")' "$T/set/files/index.json")" = aarch64-apple-darwin,x86_64-pc-windows-gnu,x86_64-unknown-linux-gnu ] \
  || fail "publish: targets: $(cat "$T/set/files/index.json")"
[ "$(jq -r '.latest // "none"' "$T/set/files/index.json")" = none ] || fail "publish: a rehearsal made latest"
! held install.sh || fail "publish: a rehearsal left the root installer"
[ "$(tail -1 "$T/set/requests.log")" = "GET /download/index.json" ] || fail "publish: index.json not read back last"
ok "publish: a rehearsal, a 503 asked again, the index last"

: > "$T/set/requests.log"
"$ROOT/ci/publish.sh" v0.1.0-rc.1 "$T/dist" > /dev/null
! grep -q "^PUT /artifacts/disk-tools/" "$T/set/requests.log" || fail "publish: a held file sent again"
ok "publish: run again, sends nothing it holds"

# A run again builds archives of other bytes. The version the set holds — its SHA256SUMS is there —
# is adopted: its archives into dist.
dist 0.1.0-rc.1 other
"$ROOT/ci/publish.sh" v0.1.0-rc.1 "$T/dist" > /dev/null
x86=disk-tools-v0.1.0-rc.1-x86_64-unknown-linux-gnu.tar.gz
[ "$(sha "$T/dist/v0.1.0-rc.1/$x86")" = "$(sha "$T/set/files/disk-tools/v0.1.0-rc.1/$x86")" ] || fail "publish: the held archive not adopted"
mkdir -p "$T/adopted" && tar -xzf "$T/dist/v0.1.0-rc.1/$x86" -C "$T/adopted"
[ "$("$T/adopted/disk-tools")" = "disk-tools 0.1.0-rc.1 one" ] || fail "publish: dist holds the rebuilt archive"
ok "publish: run again on other bytes, adopts what the set holds"

cp "$T/dist/v0.1.0-rc.1/NOTES.md" "$T/set/files/disk-tools/v0.1.0-rc.1/disk-tools-v0.1.0-rc.1-aarch64-apple-darwin.tar.gz"
refuses "publish: a held archive its SHA256SUMS does not match" "SHA256SUMS" "$ROOT/ci/publish.sh" v0.1.0-rc.1 "$T/dist"

# Archives sent and the job stopped before SHA256SUMS: nothing names them yet, so another build replaces them.
dist 0.2.0-rc.1 one
echo "PUT disk-tools/v0.2.0-rc.1/SHA256SUMS 401" > "$T/set/fail"
refuses "publish: stopped after the archives" "PACKAGES_TOKEN" "$ROOT/ci/publish.sh" v0.2.0-rc.1 "$T/dist"
: > "$T/set/fail"
held disk-tools/v0.2.0-rc.1/disk-tools-v0.2.0-rc.1-x86_64-unknown-linux-gnu.tar.gz || fail "publish: the archives were not sent first"
dist 0.2.0-rc.1 other
"$ROOT/ci/publish.sh" v0.2.0-rc.1 "$T/dist" > /dev/null
x86=disk-tools-v0.2.0-rc.1-x86_64-unknown-linux-gnu.tar.gz
[ "$(sha "$T/dist/v0.2.0-rc.1/$x86")" = "$(sha "$T/set/files/disk-tools/v0.2.0-rc.1/$x86")" ] || fail "publish: the unnamed archive not replaced"
ok "publish: archives no SHA256SUMS names yet are replaced"

dist 0.1.0 one
echo "PUT disk-tools/v0.1.0/NOTES.md 401" > "$T/set/fail"
refuses "publish: a refused token" "PACKAGES_TOKEN" "$ROOT/ci/publish.sh" v0.1.0 "$T/dist"
: > "$T/set/fail"
"$ROOT/ci/publish.sh" v0.1.0 "$T/dist" > /dev/null
[ "$(jq -r .latest "$T/set/files/index.json")" = 0.1.0 ] || fail "publish: the release not latest"
[ "$(jq -r '.prereleases[0].version' "$T/set/files/index.json")" = 0.1.0-rc.1 ] || fail "publish: the rehearsal lost from the index"
for f in install.sh install.ps1; do held "$f" || fail "publish: no root $f"; done
ok "publish: a release, latest, the root installer"

dist 0.0.9 old
"$ROOT/ci/publish.sh" v0.0.9 "$T/dist" > /dev/null
[ "$(jq -r .latest "$T/set/files/index.json")" = 0.1.0 ] || fail "publish: an older release made latest"
[ "$(jq -r '[.releases[].version] | join(",")' "$T/set/files/index.json")" = 0.0.9,0.1.0 ] || fail "publish: releases not in order"
ok "publish: an older release is not latest"

for n in 10 2; do dist "0.2.0-rc.$n" x; "$ROOT/ci/publish.sh" "v0.2.0-rc.$n" "$T/dist" > /dev/null; done
[ "$(jq -r '[.prereleases[].version] | join(",")' "$T/set/files/index.json")" = 0.1.0-rc.1,0.2.0-rc.1,0.2.0-rc.2,0.2.0-rc.10 ] \
  || fail "publish: rehearsals out of order: $(jq -c .prereleases "$T/set/files/index.json")"
ok "publish: rehearsals in numeric order"

# --- install ----------------------------------------------------------------------------
export DISK_TOOLS_RELEASES="$RELEASE_SET/download/" DISK_TOOLS_TARGET=x86_64-unknown-linux-gnu
DISK_TOOLS_ROOT="$T/root" DISK_TOOLS_BIN="$T/bin" sh "$T/set/files/install.sh" > /dev/null
[ "$("$T/bin/disk-tools")" = "disk-tools 0.1.0 one" ] || fail "install: not the latest: $("$T/bin/disk-tools")"
ok "install: the latest"
DISK_TOOLS_ROOT="$T/root" DISK_TOOLS_BIN="$T/bin" sh "$T/set/files/install.sh" v0.0.9 > /dev/null
[ "$("$T/bin/disk-tools")" = "disk-tools 0.0.9 old" ] || fail "install: not the version named"
[ -x "$T/root/versions/v0.1.0/disk-tools" ] || fail "install: the version before is gone"
ok "install: the version named, the one before kept"
DISK_TOOLS_TARGET=riscv64-unknown-linux-gnu DISK_TOOLS_ROOT="$T/root" DISK_TOOLS_BIN="$T/bin2" refuses "install: no package for the machine" "no package" \
  sh "$T/set/files/install.sh"
# install.ps1, where there is a PowerShell to run it: the program's `.exe` here is a script.
if command -v pwsh > /dev/null; then
  ps1() { DISK_TOOLS_TARGET=x86_64-pc-windows-gnu DISK_TOOLS_ROOT="$1" pwsh -NoProfile -File "$T/set/files/install.ps1" "${@:2}"; }
  ps1 "$T/ps" > /dev/null
  [ "$(sh "$T/ps/current/disk-tools.exe")" = "disk-tools 0.1.0 one" ] || fail "install.ps1: not the latest"
  ps1 "$T/ps" v0.0.9 > /dev/null
  [ "$(sh "$T/ps/current/disk-tools.exe")" = "disk-tools 0.0.9 old" ] || fail "install.ps1: not the version named"
  echo "0000  disk-tools-v0.0.9-x86_64-pc-windows-gnu.zip" > "$T/set/files/disk-tools/v0.0.9/SHA256SUMS"
  refuses "install.ps1: a damaged download" "SHA-256" ps1 "$T/ps2" v0.0.9
  [ ! -e "$T/ps2/current" ] || fail "install.ps1: a damaged download installed"
  ok "install.ps1: the latest, the version named"
else
  echo "skipped: install.ps1 (no pwsh here)"
fi

echo "0000  disk-tools-v0.1.0-x86_64-unknown-linux-gnu.tar.gz" > "$T/set/files/disk-tools/v0.1.0/SHA256SUMS"
DISK_TOOLS_ROOT="$T/root" DISK_TOOLS_BIN="$T/bin3" refuses "install: a damaged download" "SHA-256" sh "$T/set/files/install.sh" v0.1.0
[ ! -e "$T/bin3/disk-tools" ] || fail "install: a damaged download installed"

echo "all passed"
