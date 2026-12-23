#!/usr/bin/env bash
# A version's build: `disk-tools` for every target, one archive each into target/dist/<tag>/ with
# SHA256SUMS, the notes from the kb and the installers. Nothing is published: that is
# ci/publish.sh. Runs in the release image (ci/release/Dockerfile), on the tag's checkout.
#
#   ci/package.sh <tag> [<target>…]      # vX.Y.Z or vX.Y.Z-rc.N; default every target
#
# The tag's version is the workspace's (`[workspace.package]`). Linux targets ask glibc 2.28, so a
# machine of 2018 runs them; Windows is packed as .zip, the rest as .tar.gz.
set -euo pipefail

die() { echo "package: $*" >&2; exit 1; }

tag="${1:-}"
[[ "$tag" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)(-rc\.[0-9]+)?$ ]] || die "usage: package.sh vX.Y.Z[-rc.N] [<target>…]"
base="${BASH_REMATCH[1]}"
shift
targets=("$@")
[ ${#targets[@]} -gt 0 ] || targets=(
  aarch64-apple-darwin x86_64-apple-darwin
  aarch64-unknown-linux-gnu x86_64-unknown-linux-gnu
  x86_64-pc-windows-gnu aarch64-pc-windows-gnullvm
)

workspace="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
[ "$workspace" = "$base" ] || die "$tag is not the workspace's version $workspace"

export CARGO_INCREMENTAL=0

out="$PWD/target/dist/$tag"
rm -r -f "$out"
mkdir -p "$out"
# Before the build: a version with no iteration in the kb fails in a second, not after six targets.
python3 ci/notes.py "${tag#v}" > "$out/NOTES.md"
cp install.sh install.ps1 "$out/"

for target in "${targets[@]}"; do
  zig_target="$target"
  [[ "$target" == *-linux-gnu ]] && zig_target="$target.2.28"
  program=disk-tools
  [[ "$target" == *-windows-* ]] && program=disk-tools.exe
  echo "package: $target"
  cargo zigbuild --release --locked --bins --target "$zig_target" -p disk-tools
  stage="$PWD/target/dist/stage-$target"
  rm -r -f "$stage"
  mkdir -p "$stage"
  cp "${CARGO_TARGET_DIR:-target}/$target/release/$program" "$stage/"
  # The same program packs to the same bytes: no time, owner or order of this machine in it.
  # 1980 is the first year a zip can name.
  TZ=UTC touch -d '1980-01-01 00:00:00' "$stage/$program"
  if [[ "$program" == *.exe ]]; then
    (cd "$stage" && TZ=UTC zip -q -X "$out/disk-tools-$tag-$target.zip" "$program")
  else
    tar --mtime=@0 --owner=0 --group=0 --numeric-owner -cf - -C "$stage" "$program" \
      | gzip -n > "$out/disk-tools-$tag-$target.tar.gz"
  fi
  rm -r -f "$stage"
done
(cd "$out" && sha256sum disk-tools-"$tag"-* > SHA256SUMS)
echo "package: $out"
ls -l "$out"
