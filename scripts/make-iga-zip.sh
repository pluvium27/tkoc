#!/usr/bin/env bash
# Build the two IGA Pages archives from an already-built site.
#   release/tkoc-iga-upload.zip  source + prebuilt wasm/webc for the console
#                                "上传文件创建" flow (IGA builds web only)
#   release/tkoc-iga-dist.zip    fully built static site for IGA CLI upload
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

for required in web/dist/index.html web/public/tkoc.wasm web/src/assets/tkoc.webc; do
  if [ ! -f "$required" ]; then
    echo "make-iga-zip: $required is missing; run 'just build' first" >&2
    exit 1
  fi
done

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p release

# The IGA console upload expects project source at the archive root. Put web/
# there, drop local build output, and keep the prebuilt wasm plus hashed webc.
tar -C web \
  --exclude='./node_modules' \
  --exclude='./dist' \
  --exclude='./.svelte-kit' \
  --exclude='./.gitignore' \
  --exclude='./.DS_Store' \
  -cf - . | tar -C "$stage" -xf -

cat > "$stage/iga.json" <<'EOF'
{
  "installCommand": "npx --yes pnpm@12.23.0 install --frozen-lockfile",
  "buildCommand": "npx --yes pnpm@12.23.0 build",
  "outputDirectory": "dist"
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

zip_dir "$stage" release/tkoc-iga-upload.zip
zip_dir web/dist release/tkoc-iga-dist.zip

echo "make-iga-zip: wrote:"
ls -lh release/tkoc-iga-upload.zip release/tkoc-iga-dist.zip
