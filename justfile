# disk-tools development commands. Run `just --list`.
# This justfile is the single entry point for local tooling — add new local
# operations here rather than as ad-hoc commands.
set shell := ["bash", "-cu"]

# A version's flow: `just release::bump X.Y.Z`, `rc N`, `finish`, `tag` (just/release.justfile).
mod release 'just/release.justfile'

[private]
default:
    @just --list

# =============================================================================
# Build & run
# =============================================================================

# Build the whole workspace.
build:
    cargo build --workspace

# Run the CLI, e.g. `just run scan ~/Downloads --json`.
run *ARGS:
    cargo run -p disk-tools -- {{ARGS}}

# Builds for the host target only. Every target at once is the release workflow's
# (ci/package.sh, in the image of ci/release/): it needs a cross-linker per target.

# Build the optimized binary for this machine.
build-release:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --release
    echo
    echo "binary:  $PWD/target/release/disk-tools"
    echo "install: just install-cli"

# The `which` check is not ceremony. A `disk-tools` left in /usr/local/bin by an
# earlier install shadows ~/.cargo/bin, and `cargo install` says nothing about
# it — so the next run silently exercises the old binary, and its unfamiliar
# errors get blamed on the new code.

# Install the CLI into ~/.cargo/bin.
install-cli:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path cli
    echo
    installed="$(command -v disk-tools || true)"
    expected="${CARGO_HOME:-$HOME/.cargo}/bin/disk-tools"
    if [ "$installed" = "$expected" ]; then
        echo "on PATH: $installed — $(disk-tools --version)"
    elif [ -z "$installed" ]; then
        echo "WARNING: nothing named disk-tools is on PATH; add $expected to it."
    else
        echo "WARNING: $installed comes first on PATH, not the copy just installed"
        echo "         at $expected. Remove the former or reorder PATH."
    fi

# =============================================================================
# Quality
# =============================================================================

# Run all workspace tests.
test:
    cargo test --workspace

# Format code.
fmt:
    cargo fmt --all

# Check formatting without writing changes.
fmt-check:
    cargo fmt --all -- --check

# Lint with clippy; warnings are errors.
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Clippy only sees the code the host compiles, so every `#[cfg(windows)]` block —
# `windows_dir.rs`, the four unsafe functions, half a dozen tests — is invisible
# on a Unix machine. A lint fired in one of them and only CI found it, three
# commits later. Clippy does not link, so cross-checking costs nothing but the
# target being installed.

# Lint the Windows-only code, from any host.
lint-windows:
    rustup target add x86_64-pc-windows-msvc
    cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings

# rustdoc catches what clippy cannot: a public item documenting a link to a
# private one resolves to nothing in the built docs. Two of those reached code
# review before this recipe existed, which is why it does.
#
# `--all-features` because the serde-gated code carries doc links of its own.

# Build the docs; warnings are errors.
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features

# `core/Cargo.toml` promises a scan-only consumer can drop `clean` and stop
# compiling `objc2`/`windows` for a capability it never calls. Nothing enforced
# that until this recipe: the default build never exercises the cfg-gated paths,
# so the promise could rot unnoticed.

# Type-check the core without its default features.
check-minimal:
    cargo check -p disk-tools-core --no-default-features --all-targets

# Nightly-only (`-Z coverage-options=branch`), so it is not part of `verify` and
# does not gate CI. Worth having anyway: line coverage counts a line with two
# branches as covered once either runs, which hides precisely the half-tested
# conditions the safety rules are made of.

# Branch coverage report; needs a nightly toolchain and cargo-llvm-cov.
coverage-branch:
    cargo +nightly llvm-cov --workspace --all-features --branch --summary-only

# `--all-targets` so tests and benches are checked too — an API stabilized after
# the MSRV is just as breaking there. CI runs this under the pinned 1.88.

# Type-check everything, including tests.
check:
    cargo check --workspace --all-targets

# CI runs this recipe on all three platforms, so anything added here is
# enforced there too.

# Pre-commit gate: formatting, lints, docs, feature minimality, tests.
verify: fmt-check lint lint-windows doc check-minimal test

# =============================================================================
# Benchmarks
# =============================================================================
#
# Requires `hyperfine` and `diskus` (`cargo install hyperfine diskus`).
# Recorded results live in kb/benchmarks/.

# Generate the benchmark fixtures under DIR (~28 GB, a few minutes).
bench-fixtures DIR:
    scripts/bench-fixtures.sh "{{DIR}}"

# This is the exact invocation behind the numbers in kb/benchmarks/ — keep the
# two in step, or the recorded results stop being reproducible.
#   -N            no intermediate shell; its ~2-3 ms spawn cost swamps the
#                 `media` fixture and inflates du's variance
#   --output=null discards stdout, so rendering is compared on equal terms
#   --warmup 5    the spec's warm-cache condition
#   --depth 0     the like-for-like comparison with `du -sh`: one summary line
#                 each, where the default invocation also formats every entry

# Benchmark the release binary against `du -sh` and `diskus` over DIR's fixtures.
bench DIR:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --release
    bin="$PWD/target/release/disk-tools"
    for fixture in node_modules cache media; do
        path="{{DIR}}/$fixture"
        echo
        echo "### $fixture"
        # Single quotes survive hyperfine's own argument splitting under -N, so
        # a fixture path containing spaces still reaches the tool as one arg.
        hyperfine -N --warmup 5 --runs 20 --output=null \
            -n "disk-tools --depth 0"   "'$bin' scan '$path' --depth 0" \
            -n "disk-tools (full tree)" "'$bin' scan '$path'" \
            -n "du -sh"                 "du -sh '$path'" \
            -n "diskus"                 "diskus '$path'"
    done

# `time -l` is BSD/macOS; GNU time spells the same thing `-v`. Extra ARGS are
# passed to disk-tools, e.g. `just bench-memory ~/Projects --depth 0`.

# Prefix with RAYON_NUM_THREADS=1 to see which phases actually scale — only the
# walk does, and only across directories.

# Print where a scan of DIR spends its time, split by phase.
bench-phases DIR:
    DT_PHASE_PATH="{{DIR}}" cargo test --release -p disk-tools-core --lib \
        -- --ignored --nocapture phase_split

# Moves real files into your Trash — that is the point, and why the tests behind
# it are `#[ignore]` rather than part of `just test`.

# Both crates: the core's wrapper and `apply`, and the CLI's end-to-end
# `--apply`. The second line is not optional — the CLI test is the only one that
# proves the whole path from a typed flag to a file in the Trash.

# Smoke-test the OS trash backend and time it on 10,000 files.
smoke-trash:
    cargo test -p disk-tools-core --lib -- --ignored --nocapture trash
    # No name filter. One used to be here — `apply` — and it stopped matching the
    # moment the test it named was renamed with the flag it was named after. The
    # recipe then ran zero tests and reported success, in CI as well as here,
    # which is the one outcome a smoke test must not be able to produce.
    cargo test -p disk-tools --test cli -- --ignored --nocapture

# Read-only: the pipeline cannot remove anything and this prints what it found.
# Until `--dup` lands on preview/clean, this is the only way to point the
# duplicate pass at a real tree. `DT_DUP_MIN` sets the minimum size in bytes
# (default 1 MiB).

# Search DIR for duplicate files and print the biggest groups.
bench-dup DIR:
    DT_PHASE_PATH="{{DIR}}" cargo test --release -p disk-tools-core --lib \
        -- --ignored --nocapture duplicates::diagnostics

# Answers whether parallelising the per-directory loop is worth doing, or whether
# the kernel serialises the metadata path anyway.

# Does stat-ing one directory's entries scale?
bench-stat DIR:
    DT_PHASE_PATH="{{DIR}}" cargo test --release -p disk-tools-core --lib \
        -- --ignored --nocapture dir_stat_scaling

# Peak RSS of one scan of DIR (AC3 of the v0.1 spec's Task 11).
bench-memory DIR *ARGS:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --release
    if /usr/bin/time -l true 2>/dev/null; then flag=-l; else flag=-v; fi
    /usr/bin/time "$flag" ./target/release/disk-tools scan "{{DIR}}" {{ARGS}} > /dev/null
