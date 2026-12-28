# tkoc v0.2 build helpers. Requires just: https://github.com/casey/just

set default-list := true

core_wasm := "build/target/wasm32-wasip1/release/tkoc.wasm"
wasm_file := "build/tkoc.wasm"

# Build the single wasm shared by the browser and the CLI
wasm:
    cargo build --release --target wasm32-wasip1
    mkdir -p build
    cp {{core_wasm}} {{wasm_file}}

# Package the wasm into a WebC (needs the wasmer CLI)
webc: wasm
    #!/usr/bin/env bash
    set -euo pipefail
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    cp build/tkoc.wasm "$tmp/tkoc.wasm"
    version=$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)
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
    install -Dm644 "$tmp/tkoc.webc" build/tkoc.webc
    echo "build-webc: wrote build/tkoc.webc"

# Build the web frontend (installs dependencies first)
web: webc
    cd web && pnpm install && pnpm build

# Build wasm and the web frontend
build: web

# Build wasm, then start the Vite dev server
dev: webc
    cd web && pnpm install && pnpm dev --host 127.0.0.1

# Build locally and deploy the static site to Vercel
deploy-vercel: build
    vercel deploy --prod

# Build locally and deploy the static site to IGA Pages
deploy-iga: build
    rm -rf .iga/static
    mkdir -p .iga
    cp -R build/web .iga/static
    iga pages deploy --prebuilt

# Run the Rust test suite
test:
    cargo test

# Run the cross-component acceptance tests (Node + Python + wasmer)
test-qa:
    node tests/verify.mjs

# Run the frontend unit tests (vitest)
test-web:
    cd web && pnpm test

# Type-check the frontend
check:
    cd web && pnpm check

# Remove build artifacts and installed dependencies; keeps web/public sources
clean:
    rm -rf build web/node_modules web/.svelte-kit .iga/static

# List recipes
list:
    @just --list
