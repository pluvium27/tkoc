# Bundled fonts

- `source-sans-3-latin.woff2`, `source-sans-3-latin-ext.woff2`: Source Sans 3, SIL OFL 1.1; see `OFL.txt`.
- `tkoc-help.woff2`: Font Awesome Free 7.3.1 solid `circle-question` (U+F059), subset to that single glyph and renamed to `tkoc-help-icon` by `scripts/subset-icon-fonts.sh`. Icons are CC BY 4.0; the font is SIL OFL 1.1. Font Awesome Free is Copyright (c) Fonticons, Inc. (https://fontawesome.com).
- `tkoc-github.woff2`: Font Awesome Free 7.3.1 brands `github` (U+F09B), subset to that single glyph and renamed to `tkoc-github-icon` by the same script.

The full license text is in `LICENSE-fontawesome.txt` and is also served as `/fonts-fontawesome-LICENSE.txt`.

The frontend references only these two subsets (`web/src/assets/fonts.css`); the full Font Awesome CSS/font package is a devDependency used solely to regenerate the subsets and is never imported into the build.
