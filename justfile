# tkoc v0.2 构建辅助。需要安装 just：https://github.com/casey/just

set default-list := true

core_wasm := "build/target/wasm32-wasip1/release/tkoc.wasm"
wasm_file := "build/tkoc.wasm"

# 构建浏览器与 CLI 共用的单个 wasm
wasm:
    cargo build --release --target wasm32-wasip1
    mkdir -p build
    cp {{core_wasm}} {{wasm_file}}

# 将 wasm 打包为 WebC（需要 wasmer CLI）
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

# 构建前端（会先安装依赖）
web: webc
    cd web && pnpm install && pnpm build

# 构建 wasm 和前端
build: web

# 构建 wasm 后启动 Vite 开发服务器
dev: webc
    cd web && pnpm install && pnpm dev --host 127.0.0.1

# 本地构建后把静态站点部署到 Vercel
deploy-vercel: build
    vercel deploy --prod

# 本地构建后把静态站点部署到 IGA Pages
deploy-iga: build
    rm -rf .iga/static
    mkdir -p .iga
    cp -R build/web .iga/static
    iga pages deploy --prebuilt

# 运行 Rust 测试
test:
    cargo test

# 运行跨组件验收测试（Node + Python + wasmer）
test-qa:
    node tests/verify.mjs

# 运行前端单元测试（vitest）
test-web:
    cd web && pnpm test

# 对前端做类型检查
check:
    cd web && pnpm check

# 删除构建产物和已安装依赖，保留 web/public 源文件
clean:
    rm -rf build web/node_modules web/.svelte-kit .iga/static

# 列出所有可用命令
list:
    @just --list
