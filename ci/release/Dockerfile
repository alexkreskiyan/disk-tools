# The release job's image: Rust with zig and cargo-zigbuild, which build every target — macOS and
# Windows included — from one Linux machine. Built by .forgejo/workflows/release.yml; its tag is the
# hash of this directory. zig and cargo-zigbuild are agent-kit's proven pair.
FROM docker.io/library/rust:1.99.1-trixie

ARG ZIG=0.15.2
ARG ZIGBUILD=0.24.0

# node runs the job's JavaScript actions (checkout, cache); zip packs the Windows archives.
RUN apt-get update \
 && apt-get install -y --no-install-recommends nodejs jq xz-utils zip \
 && rm -rf /var/lib/apt/lists/*

# zig from its PyPI wheel, not ziglang.org: see zig.py.
COPY zig.py /tmp/zig.py
RUN python3 /tmp/zig.py "${ZIG}" "$(uname -m)" && rm /tmp/zig.py \
 && ln -s /opt/ziglang/zig /usr/local/bin/zig \
 && zig version

RUN cargo install cargo-zigbuild --locked --version "${ZIGBUILD}" \
 && rm -rf "$CARGO_HOME/registry" "$CARGO_HOME/git"

RUN rustup target add aarch64-apple-darwin x86_64-apple-darwin \
      aarch64-unknown-linux-gnu x86_64-unknown-linux-gnu \
      x86_64-pc-windows-gnu aarch64-pc-windows-gnullvm

# macOS is linked against an SDK root of our own (macos-sdk/): no Apple file, only a stub of each
# framework and library a dependency links — the `trash` crate takes Foundation and
# libobjc. A stub names the install path and the symbols called directly (libobjc's; Foundation's
# classes are looked up at run time). A new dependency shows as "unable to find framework" or
# "undefined symbol: …" and gets a stub, or its symbol a place in one.
COPY macos-sdk/ /opt/macos-sdk/MacOSX.sdk/
ENV SDKROOT=/opt/macos-sdk/MacOSX.sdk

RUN git config --system --add safe.directory '*'
