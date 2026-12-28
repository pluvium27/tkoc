#!/usr/bin/env bash
# Regenerate the single-glyph icon fonts in web/src/assets/fonts/ from the
# pinned Font Awesome devDependency:
#   tkoc-help.woff2   -> solid circle-question (U+F059), family tkoc-help-icon
#   tkoc-github.woff2 -> brands github (U+F09B), family tkoc-github-icon
# The full Font Awesome CSS/fonts must never be imported by the frontend.
#
# Requires: pnpm install (web), pyftsubset (fonttools + brotli), python3.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
fa="$root/web/node_modules/@fortawesome/fontawesome-free/webfonts"
outdir="$root/web/src/assets/fonts"

if [[ ! -f "$fa/fa-solid-900.woff2" || ! -f "$fa/fa-brands-400.woff2" ]]; then
  echo "missing Font Awesome webfonts — run 'pnpm install' in web/ first" >&2
  exit 1
fi

tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT

subset_one() {
  local src="$1" codepoint="$2" family="$3" out="$4"
  local tmp="$tmpdir/$(basename "$out")"
  pyftsubset "$src" \
    --unicodes="U+$codepoint" \
    --flavor=woff2 \
    --layout-features="" \
    --no-hinting \
    --drop-tables+=DSIG \
    --output-file="$tmp"

  # Rename the derivative (OFL reserves the "Font Awesome" name); only the
  # requested glyph remains in the font.
  python3 - "$tmp" "$out" "$family" <<'PY'
import sys
from fontTools.ttLib import TTFont

src, dst, family = sys.argv[1:4]
font = TTFont(src)
short = family.removeprefix("tkoc-").removesuffix("-icon")
renames = {
    1: family,
    2: "Regular",
    3: f"{family}-1.0",
    4: family,
    5: "Version 1.0 (subset of Font Awesome Free 7.3.1)",
    6: family,
    10: f"tkoc {short} icon (single-glyph subset)",
    16: family,
    17: "Regular",
}
for record in font["name"].names:
    value = renames.get(record.nameID)
    if value is None:
        continue
    if record.platformID in (0, 3):
        record.string = value.encode("utf-16-be")
    else:
        record.string = value.encode("latin-1")

cff = font["CFF "].cff
cff.fontNames = [family]
top = cff.topDictIndex[0]
top.FullName = family
top.FamilyName = family
top.Weight = "Regular"

font.flavor = "woff2"
font.save(dst)
PY
  echo "generated $out ($(wc -c < "$out") bytes)"
}

subset_one "$fa/fa-solid-900.woff2" "F059" "tkoc-help-icon" "$outdir/tkoc-help.woff2"
subset_one "$fa/fa-brands-400.woff2" "F09B" "tkoc-github-icon" "$outdir/tkoc-github.woff2"
