#!/usr/bin/env bash
# A version's flow, as agent-kit's (kb/guides, releasing): a branch `release-vX.Y.Z` that
# collects its tasks, merged into `main` fast-forward only, then tagged `vX.Y.Z` — the tag CI
# builds and publishes the release from.
#
#   release.sh bump X.Y.Z       open a version: from a clean main equal to origin/main, with no
#                               other version open; the branch, the workspace's version moved,
#                               the kb iteration, a draft change request into main; the first
#                               version also switches the ak profile's merge methods. The owner's:
#                               only owners push `release-v*`.
#   release.sh rc N             tag the version's branch head `vX.Y.Z-rc.N`: a rehearsal of the
#                               release, published as a prerelease. my-bot may.
#   release.sh finish           the version's change request marked ready once nothing is left
#                               open into the branch or planned into its iteration and CI is
#                               green on the very commit; merged by the owner, fast-forward only.
#   release.sh release          tag `vX.Y.Z` on a clean main equal to origin/main that is the
#                               version's branch head. The owner's: only owners push `v*` tags.
#   release.sh source BASE HEAD exit 1 when a change request into main does not come from a
#                               version's branch — the `ci / source` check; until the first
#                               version is opened (no `release-v*` on the remote), any.
#
# `AK` names the ak to call (`ak` by default), `REMOTE` the remote (`origin`).
set -euo pipefail

AK="${AK:-ak}"
REMOTE="${REMOTE:-origin}"
REPO=disk-tools
VERSION_RE='^[0-9]+\.[0-9]+\.[0-9]+$'
BRANCH_RE='^release-v[0-9]+\.[0-9]+\.[0-9]+$'

die() { echo "release: $*" >&2; exit 1; }

# The workspace's version, from `[workspace.package]` of Cargo.toml.
workspace_version() {
  sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml
}

# a > b, as versions.
newer() { [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -1)" = "$1" ]; }

clean() {
  [ -z "$(git status --porcelain)" ] || die "the tree is not clean"
}

# HEAD equal to the remote's copy of the branch named.
level_with() {
  git fetch -q "$REMOTE" --tags
  [ "$(git rev-parse HEAD)" = "$(git rev-parse "$REMOTE/$1")" ] \
    || die "HEAD is not $REMOTE/$1: pull or push first"
}

on_version_branch() {
  local branch
  branch="$(git branch --show-current)"
  [[ "$branch" =~ $BRANCH_RE ]] || die "not on a version's branch release-vX.Y.Z (on '$branch')"
  local version="${branch#release-v}"
  [ "$(workspace_version)" = "$version" ] \
    || die "Cargo.toml says $(workspace_version), the branch $version"
  echo "$version"
}

# Neither here nor on the remote; the remote out of reach is a refusal, not a free tag.
tag_free() {
  git rev-parse -q --verify "refs/tags/$1" > /dev/null && die "tag $1 exists here"
  local status=0
  git ls-remote --exit-code -q "$REMOTE" "refs/tags/$1" > /dev/null || status=$?
  case "$status" in
    0) die "tag $1 exists on $REMOTE" ;;
    2) ;;
    *) die "cannot ask $REMOTE for tag $1" ;;
  esac
}

# Tag HEAD and push the tag; a refused push takes the local tag back, so a retry can run.
push_tag() {
  git tag -a "$1" -m "$2"
  git push -q "$REMOTE" "refs/tags/$1" || { git tag -d "$1" > /dev/null; die "push of $1 refused"; }
}

# **The first version switches the ak profile**: until then a task's change request is
# squashed into main; from then on main takes a version's branch, fast-forward only, and a task goes
# into `release-v*` by squash. The switch rides in the commit that opens the version.
PROFILE=.ak/profile.yml
profile_state() {
  if [ ! -f "$PROFILE" ] || grep -q '^      main: fast-forward-only$' "$PROFILE"; then
    echo switched
  elif [ "$(grep -c '^      main: squash$' "$PROFILE")" = 1 ]; then
    echo squash
  else
    echo unknown
  fi
}
switch_profile() {
  awk '
    /^      main: squash$/ {
      print "      main: fast-forward-only"
      print "      release-v*: squash"
      print "    # main takes a version'"'"'s branch and nothing else."
      print "    sources:"
      print "      main:"
      print "        - release-v*"
      next
    }
    { print }
  ' "$PROFILE" > "$PROFILE.next"
  mv "$PROFILE.next" "$PROFILE"
}

bump_rollback() {
  trap - ERR
  git reset -q --hard
  [ "$BUMP_HAD_ITERATIONS" = 1 ] || rm -f kb/tasks/_iterations.yml
  git checkout -q main
  git branch -q -D "$BUMP_BRANCH"
  echo "release: bump failed, main is as it was" >&2
}

bump() {
  local version="${1:-}"
  [[ "$version" =~ $VERSION_RE ]] || die "usage: release.sh bump X.Y.Z"
  [ "$(git branch --show-current)" = main ] || die "bump runs on main"
  clean
  level_with main
  local current
  current="$(workspace_version)"
  newer "$version" "$current" || die "$version is not past $current"
  local open
  for open in $(git for-each-ref --format='%(refname:strip=3)' "refs/remotes/$REMOTE/release-v*"); do
    git merge-base --is-ancestor "$REMOTE/$open" "$REMOTE/main" \
      || die "$open is open: one version at a time"
  done
  tag_free "v$version"
  local profile
  profile="$(profile_state)"
  [ "$profile" != unknown ] || die "$PROFILE: no single 'main: squash' under merge_method to switch, and not switched"

  local branch="release-v$version"
  # Until the push, a failing step takes everything back: main as it was, no branch. The tree
  # was clean, so the reset loses only what this step wrote.
  local had_iterations=1
  git ls-files --error-unmatch kb/tasks/_iterations.yml > /dev/null 2>&1 || had_iterations=0
  BUMP_BRANCH="$branch" BUMP_HAD_ITERATIONS="$had_iterations"
  trap bump_rollback ERR
  git checkout -q -b "$branch"
  sed -i.bak '/^\[workspace.package\]/,/^\[/s/^version = ".*"/version = "'"$version"'"/' Cargo.toml
  rm Cargo.toml.bak
  cargo update -q --workspace --offline
  [ "$profile" = squash ] && switch_profile

  # The iteration the version's tasks are planned into; the one released before it finished.
  local iterations last
  iterations="$("$AK" --json kb iteration list)"
  last="$(jq -r '[.iterations[] | select(.finished | not)] | first | .number // empty' <<< "$iterations")"
  [ -n "$last" ] && "$AK" kb iteration finish "$last"
  local next
  next="$(jq -r '[.iterations[].number] | max // 0 | . + 1' <<< "$iterations")"
  "$AK" kb iteration add "$next" "$version"

  git add -A
  git commit -q -m "release: open v$version"
  git push -q -u "$REMOTE" "$branch"
  trap - ERR
  "$AK" forge cr create --repo "$REPO" --source "$branch" --target main --title "Release v$version" \
    || die "$branch is pushed, its change request is not: ak forge cr create --repo $REPO --source $branch --target main --title 'Release v$version'"
  echo "opened $branch: task branches start from it, their change requests target it"
}

rc() {
  local n="${1:-}"
  [[ "$n" =~ ^[0-9]+$ ]] || die "usage: release.sh rc N"
  local version branch
  version="$(on_version_branch)"
  branch="release-v$version"
  clean
  level_with "$branch"
  local tag="v$version-rc.$n"
  tag_free "$tag"
  push_tag "$tag" "Rehearsal $tag"
  echo "tagged $tag: CI publishes it as a prerelease"
}

finish() {
  local version branch
  version="$(on_version_branch)"
  branch="release-v$version"
  clean
  level_with "$branch"

  local crs open_tasks
  crs="$("$AK" --json forge cr list --repo "$REPO")"
  open_tasks="$(jq -r --arg b "$branch" \
    '[.change_requests[] | select(.state == "open" and .target == $b) | "!" + (.id | tostring)] | join(" ")' <<< "$crs")"
  [ -z "$open_tasks" ] || die "still open into $branch: $open_tasks"

  local planned
  planned="$("$AK" --json kb iteration list | jq -r --arg v "$version" \
    'first(.iterations[] | select(.name == $v) | .open) // empty')"
  [ -n "$planned" ] || die "no iteration $version in the kb: bump makes it"
  [ "$planned" = 0 ] || die "iteration $version has $planned open tasks"

  local cr id head
  cr="$(jq -c --arg b "$branch" \
    '[.change_requests[] | select(.state == "open" and .source == $b and .target == "main")] | first // empty' <<< "$crs")"
  [ -n "$cr" ] || die "no open change request from $branch into main"
  id="$(jq -r '.id | tostring' <<< "$cr")"
  head="$(jq -r .head <<< "$cr")"
  [ "$head" = "$(git rev-parse HEAD)" ] \
    || die "!$id's head is $head, the branch is $(git rev-parse HEAD): wait for the forge"
  "$AK" forge cr check status "$id" --repo "$REPO" > /dev/null || die "CI on !$id is not green"
  "$AK" forge cr state publish "$id" --repo "$REPO"
  echo "!$id is ready: the owner merges it, fast-forward only, then runs release.sh release on main"
}

release() {
  [ "$(git branch --show-current)" = main ] || die "release runs on main"
  clean
  level_with main
  local version
  version="$(workspace_version)"
  local branch="release-v$version"
  git rev-parse -q --verify "$REMOTE/$branch" > /dev/null || die "no $branch on $REMOTE"
  [ "$(git rev-parse HEAD)" = "$(git rev-parse "$REMOTE/$branch")" ] \
    || die "main is not $branch: merge the version first, fast-forward only"
  tag_free "v$version"
  push_tag "v$version" "Release v$version"
  echo "tagged v$version: CI builds and publishes it"
}

source_check() {
  local base="${1:-}" head="${2:-}"
  [ -n "$base" ] && [ -n "$head" ] || die "usage: release.sh source BASE HEAD"
  # Until the first version is opened, tasks still go into main.
  local versions
  versions="$(git ls-remote --heads "$REMOTE" 'release-v*')" || die "cannot list the branches of $REMOTE"
  if [ -z "$versions" ]; then
    echo "source ok: no version opened yet, $head into $base"
    return
  fi
  if [ "$base" = main ] && ! [[ "$head" =~ $BRANCH_RE ]]; then
    die "main takes a version's branch release-vX.Y.Z and nothing else, not '$head': target the open release-v* branch"
  fi
  echo "source ok: $head into $base"
}

case "${1:-}" in
  bump) bump "${2:-}" ;;
  rc) rc "${2:-}" ;;
  finish) finish ;;
  release) release ;;
  source) source_check "${2:-}" "${3:-}" ;;
  *) die "usage: release.sh bump X.Y.Z | rc N | finish | release | source BASE HEAD" ;;
esac
