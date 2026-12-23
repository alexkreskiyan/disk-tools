#!/usr/bin/env bash
# A version's build published into the studio's Artifact Keeper, as agent-kit publishes its own:
# `disk-tools/v<version>/` holds every archive, `SHA256SUMS`, `NOTES.md` and the installers, each
# read back whole and held to its SHA-256; then `index.json` names the version — **last**, so a
# release is published when the index says so. A rehearsal `vX.Y.Z-rc.N` goes under `prereleases`
# and is never `latest`; a release also leaves its installers at the set's root.
#
#   ci/publish.sh <tag> [<dist dir>]     # dist: target/dist, as ci/package.sh leaves it
#
# A version is frozen once the set holds its SHA256SUMS: a run again adopts the archives it holds
# (another build is other bytes) and sends only what is missing; before that, archives are replaced.
# A server's failure (no answer, 429, 5xx) is asked again four times, waiting longer each time; a
# refused token (401, 403) never is.
#
# PACKAGES_TOKEN — the organisation's token, sent in a header and never on a command line.
# RELEASE_SET    — the set (default the studio's generic-releases-disk-tools); RELEASE_WAIT — the first
#                  wait in seconds before asking again (2).
set -euo pipefail

SET="${RELEASE_SET:-https://packages.kreskiyan.com/api/v1/repositories/generic-releases-disk-tools}"
SET="${SET%/}"
WAIT="${RELEASE_WAIT:-2}"

die() { echo "publish: $*" >&2; exit 1; }

tag="${1:-}"
dist="${2:-target/dist}"
[[ "$tag" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)(-rc\.[0-9]+)?$ ]] || die "usage: publish.sh vX.Y.Z[-rc.N] [<dist dir>]"
version="${tag#v}"
prerelease=false
[ -n "${BASH_REMATCH[2]}" ] && prerelease=true
[ -n "${PACKAGES_TOKEN:-}" ] || die "PACKAGES_TOKEN is not set: the workflow hands over the organisation's token"
dir="$dist/$tag"
[ -d "$dir" ] || die "no $dir: run ci/package.sh $tag first"

sha() { if command -v sha256sum > /dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

work="$(mktemp -d)"
trap 'rm -r -f "$work"' EXIT

# One request; prints the status. `req <METHOD> <url> [<in-file>] [<out-file>]`.
req() {
  local method="$1" url="$2" in="${3:-}" out="${4:-/dev/null}" status wait="$WAIT" try
  local args=(-sS -o "$out" -w '%{http_code}' -X "$method" --connect-timeout 10)
  [ -n "$in" ] && args+=(--data-binary "@$in" -H 'Content-Type: application/octet-stream')
  for try in 1 2 3 4 5; do
    status="$(printf 'header = "Authorization: Bearer %s"\n' "$PACKAGES_TOKEN" \
      | curl -K - "${args[@]}" "$url" 2>/dev/null)" || status="${status:-000}"
    case "$status" in
      401 | 403) die "$method $url was refused ($status): PACKAGES_TOKEN may not write $SET" ;;
      000 | 429 | 500 | 502 | 503 | 504) ;;
      *) echo "$status"; return 0 ;;
    esac
    [ "$try" = 5 ] && break
    echo "publish: $method $url answered $status, asked again in ${wait}s" >&2
    sleep "$wait"
    wait=$((wait * 2))
  done
  echo "$status"
}

download() { echo "$SET/download/$1"; }
upload() { echo "$SET/artifacts/$1"; }

# A file put once: skipped when the set holds the same, refused when it holds another.
# `put_once <path> <file> keep` keeps whatever the set holds instead of comparing.
put_once() {
  local path="$1" file="$2" keep="${3:-}" status
  status="$(req GET "$(download "$path")" "" "$work/held")"
  case "$status" in
    200)
      [ -n "$keep" ] || [ "$(sha "$work/held")" = "$(sha "$file")" ] || die "$path differs from what the set holds: a path is written once"
      echo "publish: $path held already"
      return 0
      ;;
    404) ;;
    *) die "GET $path answered $status" ;;
  esac
  status="$(req PUT "$(upload "$path")" "$file")"
  [[ "$status" =~ ^20[01]$ ]] || die "PUT $path answered $status"
  read_back "$path" "$file"
}

# A file replaced: PUT, and where the set holds the path (409), DELETE and PUT again.
replace() {
  local path="$1" file="$2" status
  status="$(req PUT "$(upload "$path")" "$file")"
  if [ "$status" = 409 ]; then
    status="$(req DELETE "$(upload "$path")")"
    [[ "$status" =~ ^20[04]$ ]] || die "DELETE $path answered $status"
    status="$(req PUT "$(upload "$path")" "$file")"
    [[ "$status" =~ ^20[01]$ ]] || die "PUT $path answered $status after its DELETE: the set holds no $path now, run the job again"
  fi
  [[ "$status" =~ ^20[01]$ ]] || die "PUT $path answered $status"
  read_back "$path" "$file"
}

read_back() {
  local path="$1" file="$2" status
  status="$(req GET "$(download "$path")" "" "$work/back")"
  [ "$status" = 200 ] && [ "$(sha "$work/back")" = "$(sha "$file")" ] \
    || die "$path reads back otherwise ($status): run the job again"
  echo "publish: $path"
}

# --- the version's files ----------------------------------------------------------------
installers=(install.sh install.ps1)
for f in SHA256SUMS NOTES.md "${installers[@]}"; do [ -f "$dir/$f" ] || die "no $f in $dir"; done
shopt -s nullglob
archives=("$dir"/disk-tools-"$tag"-*.tar.gz "$dir"/disk-tools-"$tag"-*.zip)
[ ${#archives[@]} -gt 0 ] || die "no archive in $dir"
(cd "$dir" && if command -v sha256sum > /dev/null; then sha256sum -c --quiet SHA256SUMS; else shasum -a 256 -c --quiet SHA256SUMS; fi) \
  || die "the archives do not match $dir/SHA256SUMS"

# **SHA256SUMS freezes a version.** Archives go first and SHA256SUMS after them, so until the set
# holds it nothing names an archive and another build's may replace it. Once it does, a run again —
# whose build is other bytes — adopts what the set holds: each archive it names, checked against it,
# into the dist dir.
status="$(req GET "$(download "disk-tools/$tag/SHA256SUMS")" "" "$work/sums")"
case "$status" in
  200)
    echo "publish: disk-tools/$tag is held already, adopting its archives"
    while read -r want file; do
      [[ "$file" == disk-tools-"$tag"-*.tar.gz || "$file" == disk-tools-"$tag"-*.zip ]] || die "the held SHA256SUMS names $file"
      status="$(req GET "$(download "disk-tools/$tag/$file")" "" "$work/archive")"
      [ "$status" = 200 ] || die "disk-tools/$tag/$file, named by the held SHA256SUMS, answered $status"
      [ "$(sha "$work/archive")" = "$want" ] || die "disk-tools/$tag/$file does not match the held SHA256SUMS"
      cp "$work/archive" "$dir/$file"
    done < "$work/sums"
    for archive in "${archives[@]}"; do
      grep -q " $(basename "$archive")\$" "$work/sums" || rm "$archive"
    done
    cp "$work/sums" "$dir/SHA256SUMS"
    for f in NOTES.md "${installers[@]}"; do put_once "disk-tools/$tag/$f" "$dir/$f" keep; done
    ;;
  404)
    for archive in "${archives[@]}"; do replace "disk-tools/$tag/$(basename "$archive")" "$archive"; done
    for f in SHA256SUMS NOTES.md "${installers[@]}"; do put_once "disk-tools/$tag/$f" "$dir/$f"; done
    ;;
  *) die "GET disk-tools/$tag/SHA256SUMS answered $status" ;;
esac
if ! $prerelease; then
  for f in "${installers[@]}"; do replace "$f" "$dir/$f"; done
fi

targets=()
while read -r _ file; do
  name="${file%.tar.gz}"
  name="${name%.zip}"
  targets+=("${name#disk-tools-"$tag"-}")
done < "$dir/SHA256SUMS"

# --- the index, last --------------------------------------------------------------------
status="$(req GET "$(download index.json)" "" "$work/index.json")"
case "$status" in
  200) ;;
  404) echo '{}' > "$work/index.json" ;;
  *) die "GET index.json answered $status" ;;
esac
when="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
jq --arg v "$version" --arg when "$when" --argjson pre "$prerelease" \
  --argjson targets "$(printf '%s\n' "${targets[@]}" | jq -R . | jq -s 'sort')" '
  def vkey: (.version | split("-")) as $p
    | ($p[0] | split(".") | map(tonumber))
      + [if $p[1] then 0 else 1 end, ($p[1] // "rc.0" | ltrimstr("rc.") | tonumber)];
  (if $pre then "prereleases" else "releases" end) as $k
  | .releases = (.releases // []) | .prereleases = (.prereleases // [])
  | .[$k] = ([.[$k][] | select(.version != $v)] + [{version: $v, targets: $targets, published: $when}] | sort_by(vkey))
  | if (.releases | length) > 0 then .latest = (.releases | last | .version) else del(.latest) end
' "$work/index.json" > "$work/index.next.json"
replace index.json "$work/index.next.json"
echo "publish: index.json names $version$($prerelease && echo ' (prerelease)' || echo ", latest $(jq -r .latest "$work/index.next.json")")"
