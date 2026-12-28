# tkoc v0.2 acceptance tests

Independent acceptance checks for the v0.2 single-wasm design. The harness only
writes under `tests/` (`.work/`, `results/`). It never edits `src/`, `web/`,
`Cargo.toml`, `docs/`, or `tokenizers/`. It may run `cargo build` for the default
`target/wasm32-wasip1/release/tkoc.wasm` (see below).

## Requirements

- Node.js >= 20 (tested with v26.15.0)
- Python 3 with `tokenizers==0.23.3` (tested with Python 3.14.10)
- wasmer 6.1.0 at `/tmp/wasmer/bin/wasmer` (or pass `--wasmer PATH`)
- The repository's existing `web/public/tokenizers/*.json.gz` (and `catalog.json`); no network needed

## Run

```sh
node tests/verify.mjs                  # full run, default target wasm
node tests/verify.mjs --skip-cli       # ABI + Python oracle only
node tests/verify.mjs --no-build       # do not call cargo before testing
node tests/verify.mjs --wasm <path>    # test a custom wasm artifact
node tests/verify.mjs --wasmer <path>  # alternate WASI runner
```

The same run is available as `just test-qa` from the repository root.

By default the script runs `cargo build --release --target wasm32-wasip1` for
the default target before testing, so a stale target artifact cannot silently
be accepted. It does **not** copy the result to `web/public/tkoc.wasm`; the
§7 sha256 parity check reports that as a failure for the Lead to refresh with
`just wasm`.

Exit status is 0 only when every PASS/FAIL check passes; SKIP and INFO do not
fail the run. The script prints one line per check, then a summary. It writes:

- `tests/results/latest.md` and `tests/results/latest.json`: full machine-readable report
- `tests/results/run.log`: stdout of the last run
- `tests/.work/`: fresh generated oracle request/response and CLI scenario trees.
  Both `results/` and `.work/` are ignored by `tests/.gitignore`; `.work/` is deleted and
  recreated on each run (about 34 MB) and can be removed after inspecting the results.

## What is covered

- wasm structure: `_start`, `memory`, all seven `tkoc_*` exports; imports are all
  functions under `wasi_snapshot_preview1` and `wasix_32v1` (the latter only for
  the CLI's remote-tokenizer fetch; browser stubs return ENOSYS); a Node
  instance with minimal browser-style WASI stubs (including `random_get`) can
  call ABI functions without running `_start`.
- ABI: init success/failure, mode validation, empty/special display names,
  count before init, JSON shapes and fields, binary detection at the 8191/8192
  NUL boundary, empty/binary/CRLF/Unicode/emoji/long content, path echo,
  `tkoc_language` (extension/special name/shebang/Other), pointer bounds and
  invalid UTF-8 errors, alloc/free independence and reuse, `out_ptr`/`out_len`,
  tokenizer switching and failed-init state preservation. During ABI calls only
  `random_get` is observed.
- Counting correctness: Python `tokenizers 0.23.3` oracle for all 22 unique
  built-in tokenizer files (one representative per shared catalog file) over the
  8-file e2e fixture (7 text + binary.bin), generated edge
  files, and every file under `src/`, `web/src/`, `docs/` plus representative root
  config files. Valid UTF-8 counts must match exactly; invalid UTF-8 is checked
  for no-trap and lossy counts are compared informationally.
- CLI (wasmer): help/version, exit codes 0/1/2, stdout/stderr separation, single
  files, directories, multiple paths, empty directory, binary/ignored counts,
  all 22 unique tokenizer columns plus shared-file model aliases,
  cloc/markdown/html identical information, tokenizer alias and direct-path
  forms, `.gitignore` defaults (negation, nested, dir
  rules, `.ignore` not honored, hidden included, no git repo needed, parent
  `.gitignore` not read, `.git/info/exclude` not honored), `--no-gitignore`,
  `--include-git`, `--exclude`, unreadable files, 32 MiB boundary, Unicode/space
  paths, and the repository's own source tree.
- Design checks: all 36 catalog models (including models that share one gzip
  file) for gzip paths/raw sizes/downloadSize/sha256/defaultChecked, same sha256 for
  `web/public/tkoc.wasm` and the tested artifact.

## Fixtures

`tests/fixtures/e2e/` is a copy of `/tmp/tkoc-v2-e2e/proj` and
`tests/fixtures/e2e-expected.json` is a copy of `/tmp/tkoc-v2-e2e/expected.json`
(independent golden values). Other corpora are generated deterministically by
`tests/helpers/corpus.mjs` in `tests/.work/` on each run.

## Files

- `tests/verify.mjs` - main runner
- `tests/helpers/oracle.py` - Python tokenizers oracle (implements the real encode counts)
- `tests/helpers/abi.mjs` - wasm instantiation with WASI stubs and ABI helpers
- `tests/helpers/corpus.mjs` - fixture generation
- `tests/helpers/cli-parse.mjs` - cloc/markdown/html parsers
- `tests/fixtures/e2e/`, `tests/fixtures/e2e-expected.json` - copied e2e fixture
- `tests/tokenizer-data/` - golden and synthetic tokenizer test data for Rust tests
- `tests/results/` - generated run reports and logs (ignored by Git)

## Benchmark

The native tokenizer benchmark is an ignored test, separate from the wasm run:

```sh
cargo test --release tokenizer::tests::benchmark -- --ignored --nocapture
```

Its output is a local performance measurement and is not committed.

## Not verified here

- Browser UI, Web Worker protocol, IndexedDB/gitignore front-end behavior, and
  `pnpm build`/`svelte-check` (Lead's browser acceptance). ABI compatibility was
  checked with browser-style stubs at the wasm boundary only.
- Node WASI CLI runner (CLI tested with wasmer 6.1.0; ABI tested with Node's
  WebAssembly APIs and custom WASI stubs).

## Minor documentation/implementation notes (no functional deviation found)

- Design says `--exclude <NAME>`; `--help` says `<DIR>`. The implementation
  excludes directory basenames at any depth. Wording only.
- `--tokenizer` also accepts `<NAME>.json.gz` and legacy `<NAME>.json` alias
  values (in addition to `<NAME>` and an existing path), and `-t` is a short
  form; both are extensions.
- The CLI uses the shared `analyze::classify` core (same code as the ABI) instead
  of calling the `tkoc_count_file` export internally; observable results match.
