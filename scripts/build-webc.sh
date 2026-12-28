#!/usr/bin/env bash
# Package the wasm into a WebC so `wasmer run <url>/tkoc-<hash>.webc` works
# without curl. Wasmer CLI (tested 6.1.0 and 7.6.0) is required.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

wasm=web/public/tkoc.wasm
if [ ! -f "$wasm" ]; then
  echo "build-webc: $wasm is missing; run 'just wasm' first" >&2
  exit 1
fi
if ! command -v wasmer >/dev/null 2>&1; then
  echo "build-webc: the wasmer CLI is required (https://wasmer.io/)" >&2
  exit 1
fi

version=$(awk -F'\"' '/^version = / { print $2; exit }' Cargo.toml)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp "$wasm" "$tmp/tkoc.wasm"
cat > "$tmp/wasmer.toml" <<EOF
[package]
name = "tkoc"
version = "$version"
description = "Count LLM tokens in source code"

[[module]]
name = "tkoc"
source = "tkoc.wasm"
abi = "wasi"

[module.interfaces]
wasi = "0.1.0-unstable"

[[command]]
name = "tkoc"
module = "tkoc"
runner = "wasi"
EOF

wasmer package build "$tmp" -o "$tmp/tkoc.webc"
mkdir -p web/src/assets
install -Dm644 "$tmp/tkoc.webc" web/src/assets/tkoc.webc
echo "build-webc: wrote web/src/assets/tkoc.webc"
