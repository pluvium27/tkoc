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
    bash scripts/build-webc.sh

# Build the web frontend (installs dependencies first)
web: webc
    cd web && pnpm install && pnpm build

# Build wasm and the web frontend
build: web

# Build wasm, then start the Vite dev server
dev: webc
    cd web && pnpm install && pnpm dev --host 127.0.0.1

# Build the site and package IGA Pages upload archives (build/*.zip)
iga-zip: web
    bash scripts/make-iga-zip.sh

# Run the Rust test suite
test:
    cargo test

# Run the cross-component acceptance tests (Node + Python + wasmer)
test-qa:
    node tests/verify.mjs

# Run the frontend unit tests (vitest)
test-web:
    cd web && pnpm test

# Regenerate the single-glyph Font Awesome icon fonts (needs pyftsubset + python3)
icons:
    bash scripts/subset-icon-fonts.sh

# Type-check the frontend
check:
    cd web && pnpm check

# Remove build artifacts and installed dependencies; keeps web/public sources
clean:
    rm -rf build web/node_modules web/.svelte-kit

# List recipes
list:
    @just --list
