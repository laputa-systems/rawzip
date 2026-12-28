#!/usr/bin/env bash
# Run a make target with the Forge backend.
#
# The published Linux Forge plugin links against a musl-hosted rustc, so the
# glibc-hosted runner builds inside Alpine with that toolchain mounted.
set -euo pipefail

target=$1
toolchain=nightly-2026-11-09-aarch64-unknown-linux-musl

rustup toolchain install "$toolchain" --profile minimal --force-non-host
forge_root=$(dirname "$(dirname "$(realpath "$(command -v forge)")")")
backend_rel=${FORGE_BACKEND#"$forge_root"/}
toolchain_root="$HOME/.rustup/toolchains/$toolchain"

# The plugin directory must belong to the build user inside the container,
# so copy the read-only mount to /opt/forge as root, as xsh does.
docker run --rm --platform linux/arm64 \
  -v "$PWD:$PWD" -w "$PWD" \
  -v "$HOME/.rustup:$HOME/.rustup:ro" \
  -v "$HOME/.cargo:$HOME/.cargo" \
  -v "$forge_root:/opt/forge-install:ro" \
  -v "$FORGE_STORE:$FORGE_STORE" \
  -v "$FORGE_HOME:$FORGE_HOME" \
  -e FORGE_STORE -e FORGE_HOME -e FORGE_NO_LLVM_FALLBACK \
  -e FORGE_BACKEND="/opt/forge/$backend_rel" \
  -e FORGE_CARGO="$toolchain_root/bin/cargo" \
  -e FORGE_RUSTC="$toolchain_root/bin/rustc" \
  -e CARGO_HOME="$HOME/.cargo" \
  -e CARGO_CMD=forge \
  -e PATH="/opt/forge/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin" \
  alpine:3.24 sh -eu -c \
  'apk add --no-cache bash make gcc musl-dev libgcc >/dev/null && cp -R /opt/forge-install /opt/forge && make "$1"' _ "$target"
sudo chown -R "$(id -u):$(id -g)" .
