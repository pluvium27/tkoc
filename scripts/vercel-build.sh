#!/usr/bin/env bash
# Vercel production build: compile the shared wasm, then build the static site.
# The wasm is not committed, so this runs on every deployment.
set -euo pipefail

RUST_VERSION=1.96.0
RUST_TARGET=wasm32-wasip1

# ring (rustls's crypto backend) compiles C for wasm with clang. The Vercel
# build image has no clang, so install it from its own package manager.
if ! command -v clang >/dev/null 2>&1; then
  SUDO=""
  if [ "$(id -u)" != 0 ] && command -v sudo >/dev/null 2>&1; then SUDO=sudo; fi
  if command -v dnf >/dev/null 2>&1; then
    $SUDO dnf install -y -q clang llvm lld
  elif command -v apt-get >/dev/null 2>&1; then
    $SUDO apt-get update -qq
    $SUDO apt-get install -y -qq clang llvm lld
  else
    echo "vercel-build: clang is required for the wasm build" >&2
    exit 1
  fi
fi
export CC_wasm32_wasip1="${CC_wasm32_wasip1:-clang}"
if command -v llvm-ar >/dev/null 2>&1; then
  export AR_wasm32_wasip1="${AR_wasm32_wasip1:-llvm-ar}"
fi

# Keep the wasm reproducible across deploy images. Vercel may already include
# rustup; if not, install a minimal toolchain privately.
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$HOME/.cargo/bin:/rust/bin:$PATH"
if ! command -v rustup >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain "$RUST_VERSION"
  export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$HOME/.cargo/bin:$PATH"
fi
rustup toolchain install "$RUST_VERSION" --profile minimal
rustup target add "$RUST_TARGET" --toolchain "$RUST_VERSION"

cargo +"$RUST_VERSION" build --locked --release --target "$RUST_TARGET"
install -Dm644 "target/$RUST_TARGET/release/tkoc.wasm" web/public/tkoc.wasm

# wasmer can run remote .webc packages but not raw .wasm URLs. Vercel's image
# has no wasmer, so fetch the pinned CLI just to package tkoc.webc.
WASMER_VERSION=6.1.0
if ! command -v wasmer >/dev/null 2>&1; then
  mkdir -p /tmp/wasmer-cli
  curl -fsSL "https://github.com/wasmerio/wasmer/releases/download/v${WASMER_VERSION}/wasmer-linux-amd64.tar.gz" \
    | tar -xz -C /tmp/wasmer-cli
  export PATH="/tmp/wasmer-cli/bin:$PATH"
fi
bash scripts/build-webc.sh

cd web
# Vercel's image ships an older pnpm that cannot read this lockfile; pin it.
npx --yes pnpm@12.23.0 build
