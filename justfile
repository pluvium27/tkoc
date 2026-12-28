# tkoc v0.2 build helpers. Requires just: https://github.com/casey/just

core_wasm := "target/wasm32-wasip1/release/tkoc.wasm"
web_wasm := "web/public/tkoc.wasm"

# Default recipe: build wasm and the web frontend
default: build

# Build the single wasm shared by the browser and the CLI
wasm:
    cargo build --release --target wasm32-wasip1
    mkdir -p web/public
    cp {{core_wasm}} {{web_wasm}}
    cp {{core_wasm}} tkoc.wasm

# Package the wasm as a WebC so wasmer can run it from a URL (needs wasmer CLI)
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

# Build the site and package IGA Pages upload archives (release/*.zip)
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

# Remove build artifacts; keeps web/public sources
clean:
    rm -f {{web_wasm}} tkoc.wasm
    rm -f web/src/assets/tkoc.webc
    rm -rf web/dist web/node_modules release
    cd web && rm -rf .svelte-kit 2>/dev/null || true

# List recipes
list:
    @just --list
