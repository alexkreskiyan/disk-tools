#!/bin/sh
# Install or upgrade `disk-tools` from a release, on a machine with no Rust and no checkout.
#
#   install.sh            the latest release
#   install.sh v0.8.0     that one; an older one is a rollback
#
# POSIX `sh` and `curl`, nothing else. From the studio's Artifact Keeper, read anonymously on the
# studio's network: `index.json` names `latest`, `disk-tools/v<version>/` holds an archive per
# target and `SHA256SUMS`. `SHA256SUMS` guards against a damaged download, not a substituted one.
#
# The layout is `disk-tools version`'s: <root>/versions/v<version>/ holds the program, <root>/current
# points at the version in use, and <bin>/disk-tools at the program there.
#
# DISK_TOOLS_ROOT moves the root (default ~/.local/share/disk-tools; `disk-tools version` reads it
# too), DISK_TOOLS_BIN the link (default ~/.local/bin), DISK_TOOLS_RELEASES the base read from,
# DISK_TOOLS_TARGET the target (default this machine's). On Windows, install.ps1.
set -eu

base="${DISK_TOOLS_RELEASES:-https://packages.kreskiyan.com/api/v1/repositories/generic-releases-disk-tools/download/}"
root="${DISK_TOOLS_ROOT:-$HOME/.local/share/disk-tools}"
bin="${DISK_TOOLS_BIN:-$HOME/.local/bin}"

die() {
    echo "install: $*" >&2
    exit 1
}

command -v curl >/dev/null 2>&1 || die "needs \`curl\`"

url() { printf '%s/%s' "${base%/}" "${1#/}"; }

# One file into a path. A 429, a 5xx or a host not reached is asked again, 5, 10, 20 and 40
# seconds apart: the set limits anonymous requests.
fetch() {
    for wait in 5 10 20 40 0; do
        rc=0
        code=$(curl -sSL --connect-timeout 10 -o "$2" -w '%{http_code}' "$(url "$1")") || rc=$?
        case "$rc:$code" in
            0:2??) return 0 ;;
            *:429 | *:500 | *:502 | *:503 | *:504 | 6:* | 7:* | 28:* | 35:* | 52:* | 56:*) ;;
            *)
                echo "install: $(url "$1") answered ${code:-nothing} (curl $rc)" >&2
                return 1
                ;;
        esac
        [ "$wait" = 0 ] && break
        sleep "$wait"
    done
    echo "install: $(url "$1") still answered $code after five tries" >&2
    return 1
}

target() {
    if [ -n "${DISK_TOOLS_TARGET:-}" ]; then
        echo "$DISK_TOOLS_TARGET"
        return
    fi
    case "$(uname -m)" in
        arm64 | aarch64) arch=aarch64 ;;
        x86_64 | amd64) arch=x86_64 ;;
        *) die "no package for $(uname -m)" ;;
    esac
    case "$(uname -s)" in
        Darwin) echo "$arch-apple-darwin" ;;
        Linux) echo "$arch-unknown-linux-gnu" ;;
        *) die "no package for $(uname -s): on Windows, install.ps1" ;;
    esac
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

work="$(mktemp -d)"
trap 'rm -r -f "$work"' EXIT

tag="${1:-}"
if [ -z "$tag" ]; then
    fetch index.json "$work/index.json" || die "could not read $(url index.json): on the studio's network?"
    latest="$(tr -d '\n' <"$work/index.json" | sed -n 's/.*"latest"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')"
    [ -n "$latest" ] || die "$(url index.json) names no latest release"
    tag="v$latest"
fi
case "$tag" in
    v*) ;;
    *) tag="v$tag" ;;
esac

t="$(target)"
archive="disk-tools-$tag-$t.tar.gz"
fetch "disk-tools/$tag/SHA256SUMS" "$work/SHA256SUMS" || die "no release $tag"
want="$(awk -v f="$archive" '$2 == f { print $1 }' "$work/SHA256SUMS")"
[ -n "$want" ] || die "no package of $tag for $t"
fetch "disk-tools/$tag/$archive" "$work/$archive" || die "could not download $archive"
[ "$(sha256 "$work/$archive")" = "$want" ] || die "$archive does not match its SHA-256 in SHA256SUMS: a damaged download"

# Unpacked beside the others and moved in whole, so a failed run leaves the last install as it was.
stage="$root/versions/.$tag.$$"
mkdir -p "$stage" "$bin"
trap 'rm -r -f "$work" "$stage"' EXIT
tar -xzf "$work/$archive" -C "$stage" disk-tools
"$stage/disk-tools" --version >/dev/null || die "the program of $tag does not run on this machine"
rm -r -f "$root/versions/$tag"
mv "$stage" "$root/versions/$tag"
ln -sfn "versions/$tag" "$root/current"
ln -sfn "$root/current/disk-tools" "$bin/disk-tools"
echo "installed disk-tools $tag ($t) into $root"
echo "to update: disk-tools version add latest --set"
case ":$PATH:" in
    *":$bin:"*)
        # An older copy earlier on PATH (`just install-cli` puts one in ~/.cargo/bin) would be the
        # one that runs, and nothing else would say so.
        first="$(command -v disk-tools || true)"
        [ "$first" = "$bin/disk-tools" ] || echo "WARNING: $first comes first on PATH, not the copy just installed"
        ;;
    *) echo "add it to PATH: export PATH=\"$bin:\$PATH\"" ;;
esac
