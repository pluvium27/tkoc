#!/usr/bin/env bash
# Build the two IGA Pages archives from an already-built site.
#   build/tkoc-iga-upload.zip  source + prebuilt wasm/webc for the console
#                              "上传文件创建" flow (IGA builds web only)
#   build/tkoc-iga-dist.zip    fully built static site for IGA CLI upload
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

for required in build/web/index.html build/tkoc.wasm build/tkoc.webc; do
  if [ ! -f "$required" ]; then
    echo "make-iga-zip: $required is missing; run 'just build' first" >&2
    exit 1
  fi
done

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p build

# The IGA console upload expects the project source at the archive root. Keep
# the repo layout (web/ plus the prebuilt build/ assets) so Vite resolves the
# generated wasm/webc exactly as it does locally; IGA only runs the web build.
mkdir -p "$stage/web" "$stage/build"
tar -C web \
  --exclude='./node_modules' \
  --exclude='./dist' \
  --exclude='./build' \
  --exclude='./.svelte-kit' \
  --exclude='./.gitignore' \
  --exclude='./.DS_Store' \
  --exclude='./public/tkoc.wasm' \
  --exclude='./src/assets/tkoc.webc' \
  -cf - . | tar -C "$stage/web" -xf -
install -Dm644 build/tkoc.wasm "$stage/build/tkoc.wasm"
install -Dm644 build/tkoc.webc "$stage/build/tkoc.webc"

cat > "$stage/iga.json" <<'EOF'
{
  "installCommand": "cd web && npx --yes pnpm@12.23.0 install --frozen-lockfile",
  "buildCommand": "cd web && npx --yes pnpm@12.23.0 build",
  "outputDirectory": "build/web"
}
EOF

zip_dir() {
  python3 - "$1" "$2" <<'PY'
import sys, zipfile
from pathlib import Path
source, target = Path(sys.argv[1]), Path(sys.argv[2])
with zipfile.ZipFile(target, 'w', zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
    for path in sorted(source.rglob('*')):
        if path.is_file():
            archive.write(path, path.relative_to(source).as_posix())
PY
}

zip_dir "$stage" build/tkoc-iga-upload.zip
zip_dir build/web build/tkoc-iga-dist.zip

echo "make-iga-zip: wrote:"
ls -lh build/tkoc-iga-upload.zip build/tkoc-iga-dist.zip
