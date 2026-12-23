#!/usr/bin/env bash
# Tests of ci/release.sh on a throwaway repository: a bare remote, a clone holding a minimal
# cargo workspace, and a stub `ak` that records what it is asked and answers from files.
# Run from anywhere; exits non-zero on the first failed case.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RELEASE="$ROOT/ci/release.sh"
T="$(mktemp -d)"
trap 'rm -r -f "$T"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { echo "ok: $*"; }

# The stub: every call appended to ak.log; answers from iterations.json, crs.json, green.
mkdir -p "$T/bin"
cat > "$T/bin/ak" <<'EOF'
#!/usr/bin/env bash
echo "$*" >> "$STUB/ak.log"
if [ -s "$STUB/fail" ] && [[ "$*" == *"$(cat "$STUB/fail")"* ]]; then echo "stub: failing $*" >&2; exit 1; fi
case "$*" in
  "--json kb iteration list") cat "$STUB/iterations.json" ;;
  "--json forge cr list --repo disk-tools") cat "$STUB/crs.json" ;;
  "forge cr check status"*) exit "$(cat "$STUB/green")" ;;
esac
EOF
chmod +x "$T/bin/ak"
export STUB="$T" AK="$T/bin/ak"
echo '{"iterations":[]}' > "$T/iterations.json"
echo '{"change_requests":[]}' > "$T/crs.json"
echo 0 > "$T/green"
: > "$T/ak.log"

git init -q --bare -b main "$T/remote.git"
git clone -q "$T/remote.git" "$T/work" 2>/dev/null
cd "$T/work"
git config user.name test && git config user.email test@localhost
mkdir -p a/src
cat > Cargo.toml <<'EOF'
[workspace]
resolver = "3"
members = ["a"]

[workspace.package]
version = "0.1.0"
edition = "2024"
EOF
printf '[package]\nname = "a"\nversion.workspace = true\nedition.workspace = true\n' > a/Cargo.toml
mkdir -p .ak
cat > .ak/profile.yml <<'EOF2'
integrations:
  forgejo:
    plugin: forgejo
    merge_method:
      main: squash
    draft_prefix: "WIP:"

  git:
    plugin: git
EOF2
: > a/src/lib.rs
cargo generate-lockfile --offline -q
git add -A && git commit -q -m init && git push -q origin main 2>/dev/null

refuses() { # refuses <what> <expected message part> <command…>
  local what="$1" part="$2"; shift 2
  local out
  if out="$("$@" 2>&1)"; then fail "$what: succeeded: $out"; fi
  [[ "$out" == *"$part"* ]] || fail "$what: said: $out"
  ok "$what"
}
version_of() { git show "$1:Cargo.toml" | sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p'; }
crs() { # crs <json array of change requests>
  echo "{\"change_requests\":$1}" > "$T/crs.json"
}

# --- source before any version ------------------------------------------------------------
"$RELEASE" source main dt-1-x > /dev/null || fail "source: refused before any version was opened"
ok "source: nothing to hold to before the first version"
REMOTE=nowhere refuses "source: the remote out of reach" "cannot list" "$RELEASE" source main dt-1-x

# --- bump -------------------------------------------------------------------------------
echo x > dirty
refuses "bump: a dirty tree" "not clean" "$RELEASE" bump 0.2.0
rm dirty

refuses "bump: not a version" "X.Y.Z" "$RELEASE" bump 0.2
refuses "bump: not past the current one" "past 0.1.0" "$RELEASE" bump 0.1.0

git checkout -q -b side && refuses "bump: off main" "on main" "$RELEASE" bump 0.2.0
git checkout -q main

git commit -q --allow-empty -m local
refuses "bump: main ahead of origin" "origin/main" "$RELEASE" bump 0.2.0
git reset -q --hard origin/main

echo "kb iteration add" > "$T/fail"
refuses "bump: a step failing before the push" "stub" "$RELEASE" bump 0.2.0
: > "$T/fail"
[ "$(git branch --show-current)" = main ] || fail "bump: not back on main after a failure"
[ -z "$(git status --porcelain)" ] || fail "bump: the tree left dirty: $(git status --porcelain)"
! git rev-parse -q --verify release-v0.2.0 > /dev/null || fail "bump: the branch left behind"
! git ls-remote --exit-code -q origin refs/heads/release-v0.2.0 > /dev/null || fail "bump: pushed after a failure"
ok "bump: a failure before the push leaves main as it was"
: > "$T/ak.log"

"$RELEASE" bump 0.2.0 > /dev/null
git ls-remote --exit-code -q origin refs/heads/release-v0.2.0 > /dev/null || fail "bump: no branch on origin"
[ "$(version_of origin/release-v0.2.0)" = 0.2.0 ] || fail "bump: Cargo.toml not moved"
git show origin/release-v0.2.0:Cargo.lock | grep -q 'version = "0.2.0"' || fail "bump: Cargo.lock not moved"
[ "$(version_of origin/main)" = 0.1.0 ] || fail "bump: main moved"
grep -qx "kb iteration add 1 0.2.0" "$T/ak.log" || fail "bump: no iteration: $(cat "$T/ak.log")"
grep -q "^forge cr create --repo disk-tools --source release-v0.2.0 --target main --title Release v0.2.0" "$T/ak.log" \
  || fail "bump: no change request: $(cat "$T/ak.log")"
[ "$(git branch --show-current)" = release-v0.2.0 ] || fail "bump: not left on the version's branch"
git show origin/release-v0.2.0:.ak/profile.yml > "$T/profile.yml"
grep -qx "      main: fast-forward-only" "$T/profile.yml" || fail "bump: main not fast-forward only: $(cat "$T/profile.yml")"
grep -qx "      release-v\*: squash" "$T/profile.yml" || fail "bump: release-v* not squash"
grep -qx "        - release-v\*" "$T/profile.yml" || fail "bump: main's sources not set"
grep -qx '    draft_prefix: "WIP:"' "$T/profile.yml" || fail "bump: the profile's other keys lost"
[ "$(git show origin/main:.ak/profile.yml | grep -c 'main: squash')" = 1 ] || fail "bump: main's profile moved"
ok "bump: opens the version"

git checkout -q main
refuses "bump: a version still open" "release-v0.2.0 is open" "$RELEASE" bump 0.3.0
git checkout -q release-v0.2.0

# --- rc ---------------------------------------------------------------------------------
git checkout -q main
refuses "rc: off a version's branch" "release-v" "$RELEASE" rc 1
git checkout -q release-v0.2.0
refuses "rc: not a number" "N" "$RELEASE" rc x
# shellcheck disable=SC2016 # the hook's own variables
printf '#!/bin/sh\nwhile read -r old new ref; do [ "$ref" = refs/tags/v0.2.0-rc.1 ] && exit 1; done; exit 0\n' > "$T/remote.git/hooks/pre-receive"
chmod +x "$T/remote.git/hooks/pre-receive"
refuses "rc: the push refused" "push" "$RELEASE" rc 1
! git rev-parse -q --verify refs/tags/v0.2.0-rc.1 > /dev/null || fail "rc: a local tag left after a refused push"
rm "$T/remote.git/hooks/pre-receive"
ok "rc: a refused push leaves no tag"
"$RELEASE" rc 1 > /dev/null
git ls-remote --exit-code -q origin refs/tags/v0.2.0-rc.1 > /dev/null || fail "rc: no tag on origin"
ok "rc: tags the rehearsal"
refuses "rc: the same one twice" "exists" "$RELEASE" rc 1

# --- finish -----------------------------------------------------------------------------
echo '{"iterations":[{"number":1,"name":"0.2.0","finished":false,"current":true,"open":0}]}' > "$T/iterations.json"
head="$(git rev-parse HEAD)"
version_cr="{\"id\":\"9\",\"state\":\"open\",\"draft\":true,\"source\":\"release-v0.2.0\",\"target\":\"main\",\"head\":\"$head\"}"
task_cr='{"id":10,"state":"open","draft":false,"source":"dt-1-x","target":"release-v0.2.0","head":"0"}'

crs "[$version_cr,$task_cr]"
refuses "finish: a task's change request still open" "!10" "$RELEASE" finish

crs "[$version_cr]"
echo '{"iterations":[]}' > "$T/iterations.json"
refuses "finish: no iteration of the version" "no iteration" "$RELEASE" finish
echo '{"iterations":[{"number":1,"name":"0.2.0","finished":false,"current":true,"open":2}]}' > "$T/iterations.json"
refuses "finish: tasks still planned into the version" "2 open" "$RELEASE" finish
echo '{"iterations":[{"number":1,"name":"0.2.0","finished":false,"current":true,"open":0}]}' > "$T/iterations.json"

crs '[]'
refuses "finish: no change request of the version" "no open change request" "$RELEASE" finish

crs "[${version_cr/$head/0000}]"
refuses "finish: CI read on another commit" "head" "$RELEASE" finish

crs "[$version_cr]"
echo 1 > "$T/green"
refuses "finish: CI not green" "not green" "$RELEASE" finish
echo 0 > "$T/green"

: > "$T/ak.log"
"$RELEASE" finish > /dev/null
grep -qx "forge cr state publish 9 --repo disk-tools" "$T/ak.log" || fail "finish: not published: $(cat "$T/ak.log")"
ok "finish: publishes the version's change request"

# --- release ----------------------------------------------------------------------------
git checkout -q main
refuses "release: main is not the version" "release-v0.1.0" "$RELEASE" release
git push -q origin release-v0.2.0:main 2>/dev/null   # the fast-forward the forge does
refuses "release: behind origin/main" "origin/main" "$RELEASE" release
git merge -q --ff-only origin/main
"$RELEASE" release > /dev/null
git ls-remote --exit-code -q origin refs/tags/v0.2.0 > /dev/null || fail "release: no tag on origin"
[ "$(git rev-parse 'v0.2.0^{commit}')" = "$(git rev-parse origin/release-v0.2.0)" ] || fail "release: tag elsewhere"
ok "release: tags the version"
refuses "release: twice" "exists" "$RELEASE" release

# --- the next version --------------------------------------------------------------------
: > "$T/ak.log"
"$RELEASE" bump 0.3.0 > /dev/null
grep -qx "kb iteration finish 1" "$T/ak.log" || fail "bump: the released iteration not finished: $(cat "$T/ak.log")"
grep -qx "kb iteration add 2 0.3.0" "$T/ak.log" || fail "bump: no next iteration: $(cat "$T/ak.log")"
[ "$(git show origin/release-v0.3.0:.ak/profile.yml | grep -c 'fast-forward-only')" = 1 ] || fail "bump: the profile switched twice"
ok "bump: finishes the released iteration"

# --- source -----------------------------------------------------------------------------
"$RELEASE" source main release-v0.3.0 > /dev/null || fail "source: a version refused"
"$RELEASE" source release-v0.3.0 dt-1-x > /dev/null || fail "source: a task into a version refused"
refuses "source: a task into main" "release-v" "$RELEASE" source main dt-1-x
refuses "source: a look-alike into main" "release-v" "$RELEASE" source main release-v0.3
ok "source"

echo "all passed"
