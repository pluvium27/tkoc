#!/usr/bin/env node
// tkoc v0.2 independent QA harness.
//
// Usage: node tests/verify.mjs [--wasm PATH] [--wasmer PATH] [--python PATH]
//                           [--report PATH] [--build] [--skip-cli]
//
// Requires: Node >= 20, Python 3 with tokenizers 0.23.3, and wasmer (or another
// WASI runner at --wasmer). It only writes under tests/ and never modifies src/,
// web/, Cargo files, docs/ or tokenizer JSON.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';
import { gunzipSync } from 'node:zlib';
import { instantiateAbi, REQUIRED_ABI_EXPORTS, WASI_MODULE, WASIX_MODULE } from './helpers/abi.mjs';
import { buildFileCorpus, buildCliFixtures } from './helpers/corpus.mjs';
import { parseCloc, parseMarkdown, parseHtml, reportInfo } from './helpers/cli-parse.mjs';

const LF = String.fromCharCode(10);
const ESC = String.fromCharCode(27);
const QA_DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(QA_DIR, '..');
const FIXTURE_DIR = path.join(QA_DIR, 'fixtures', 'e2e');
const EXPECTED_FIXTURE_PATH = path.join(QA_DIR, 'fixtures', 'e2e-expected.json');
const TOKENIZER_DIR = path.join(ROOT, 'web', 'public', 'tokenizers');
// Every catalog model is its own UI/CLI entry. Several models share one gzip
// file; this expected map asserts the intended sharing as well as the files.
const MODEL_FILES = {
  'deepseek-v4.1-flash': 'deepseek-v4.1-flash.json.gz',
  'deepseek-v4-pro': 'deepseek-v4-pro.json.gz',
  'deepseek-v4-flash': 'deepseek-v4-flash.json.gz',
  'deepseek-v3.2': 'deepseek-v3.2.json.gz',
  'deepseek-v3.1': 'deepseek-v3.1.json.gz',
  'deepseek-v3': 'deepseek-v3.json.gz',
  'deepseek-r1': 'deepseek-r1.json.gz',
  'qwen-4-35b-a3b': 'qwen-4-35b-a3b.json.gz',
  'qwen3.5-0.8b': 'qwen3.5+qwen3.6.json.gz',
  'qwen3.5-2b': 'qwen3.5+qwen3.6.json.gz',
  'qwen3.5-4b': 'qwen3.5+qwen3.6.json.gz',
  'qwen3.5-9b': 'qwen3.5+qwen3.6.json.gz',
  'qwen3.5-27b': 'qwen3.5+qwen3.6.json.gz',
  'qwen3.5-35b-a3b': 'qwen3.5+qwen3.6.json.gz',
  'qwen3.5-122b-a10b': 'qwen3.5+qwen3.6.json.gz',
  'qwen3.5-397b-a17b': 'qwen3.5+qwen3.6.json.gz',
  'qwen3.6-27b': 'qwen3.5+qwen3.6.json.gz',
  'qwen3.6-35b-a3b': 'qwen3.5+qwen3.6.json.gz',
  'qwen3.8-27b': 'qwen3.8-27b.json.gz',
  'qwen3-8b': 'qwen3-8b.json.gz',
  'gemma-3-1b-it': 'gemma-3-1b-it.json.gz',
  'gemma-4-e2b': 'gemma-4-e2b.json.gz',
  'gemma-4-e4b': 'gemma-4-e4b.json.gz',
  'gemma-4-12b': 'gemma-4-12b.json.gz',
  'gemma-4-26b-a4b': 'gemma-4-26b-a4b+31b.json.gz',
  'gemma-4-31b': 'gemma-4-26b-a4b+31b.json.gz',
  'kimi-dev-72b': 'kimi-dev-72b.json.gz',
  'kimi-k3': 'kimi-k3.json.gz',
  'kimi-k3.1-pro': 'kimi-k3.json.gz',
  'minicpm5-15b': 'minicpm5-15b+2b+1b.json.gz',
  'minicpm5-2b': 'minicpm5-15b+2b+1b.json.gz',
  'minicpm5-1b': 'minicpm5-15b+2b+1b.json.gz',
  'minicpm-v-4.7-35b-a3b': 'minicpm-v-4.7-35b-a3b.json.gz',
  'minimax-m3': 'minimax-m3+m3.1-flash.json.gz',
  'minimax-m3.1-flash': 'minimax-m3+m3.1-flash.json.gz',
  'minimax-m2.5': 'minimax-m2.5.json.gz',
};
// One representative per unique tokenizer file for the deep ABI/oracle/CLI
// loops; the design check above covers all model entries and their sharing.
const TOKENIZER_NAMES = [
  'deepseek-v4.1-flash',
  'deepseek-v4-pro',
  'deepseek-v4-flash',
  'deepseek-v3.2',
  'deepseek-v3.1',
  'deepseek-v3',
  'deepseek-r1',
  'qwen-4-35b-a3b',
  'qwen3.5-0.8b',
  'qwen3.8-27b',
  'qwen3-8b',
  'gemma-3-1b-it',
  'gemma-4-e2b',
  'gemma-4-e4b',
  'gemma-4-12b',
  'gemma-4-26b-a4b',
  'kimi-dev-72b',
  'kimi-k3',
  'minicpm5-15b',
  'minicpm-v-4.7-35b-a3b',
  'minimax-m3',
  'minimax-m2.5',
];
const TOKENIZER_FILES = Object.fromEntries(TOKENIZER_NAMES.map((name) => [name, MODEL_FILES[name]]));
const CLI_TOKENIZER = 'deepseek-v4.1-flash';
// The count loop ends on deepseek-v4.1-flash so later CLI expectations can
// reuse the already-loaded tokenizer without re-parsing Gemma's 33 MB file.
const COUNT_ORDER = [...TOKENIZER_NAMES.filter((name) => name !== CLI_TOKENIZER), CLI_TOKENIZER];
const WORK_DIR = path.join(QA_DIR, '.work');

const results = [];
const counts = { PASS: 0, FAIL: 0, SKIP: 0, INFO: 0 };
let currentGroup = 'setup';
const runInfo = { startedAt: new Date().toISOString() };

function setGroup(name) {
  currentGroup = name;
}

function addResult(status, name, detail = '', repro = '') {
  const text = typeof detail === 'string' ? detail : JSON.stringify(detail);
  results.push({ status, group: currentGroup, name, detail: text, repro });
  counts[status] += 1;
  process.stdout.write('[' + status + '] ' + currentGroup + ' :: ' + name + (text ? ' :: ' + text : '') + LF);
  if (status === 'FAIL' && repro) process.stdout.write('    repro: ' + repro + LF);
}

function pass(name, detail = '') { addResult('PASS', name, detail); }
function fail(name, detail = '', repro = '') { addResult('FAIL', name, detail, repro); }
function skip(name, detail = '') { addResult('SKIP', name, detail); }
function info(name, detail = '') { addResult('INFO', name, detail); }

function check(condition, name, passDetail = '', failDetail = '', repro = '') {
  if (condition) {
    pass(name, passDetail);
    return true;
  }
  fail(name, failDetail, repro);
  return false;
}

// Runs a list of { label, run, verify } cases and emits one aggregate result.
// verify(result) returns null on success or a problem string.
function checkCases(name, cases) {
  const problems = [];
  for (const item of cases) {
    let result;
    try {
      result = item.run();
    } catch (error) {
      problems.push(item.label + ': threw ' + (error && error.message ? error.message : String(error)));
      continue;
    }
    let problem;
    try {
      problem = item.verify(result);
    } catch (error) {
      problem = 'verifier threw ' + (error && error.message ? error.message : String(error));
    }
    if (problem) {
      problems.push(item.label + ': ' + problem + (result && result.command ? ' [' + result.command + ']' : ''));
    }
  }
  if (problems.length === 0) pass(name, cases.length + ' cases');
  else fail(name, problems.slice(0, 4).join(' | '), problems[0]);
}

function sha256(bytes) {
  return crypto.createHash('sha256').update(bytes).digest('hex');
}

function truncate(text, limit = 500) {
  const value = String(text);
  return value.length <= limit ? value : value.slice(0, limit) + '...';
}

function shellQuote(text) {
  return "'" + String(text).replaceAll("'", "'\"'\"'") + "'";
}

function formatCommand(file, args) {
  return [file, ...args].map(shellQuote).join(' ');
}

function usageText() {
  return [
    'Usage: node tests/verify.mjs [options]',
    '',
    '  --wasm PATH     wasm to test (default build/target/wasm32-wasip1/release/tkoc.wasm)',
    '  --wasmer PATH   wasmer binary (default /tmp/wasmer/bin/wasmer or wasmer in PATH)',
    '  --python PATH   Python interpreter with tokenizers 0.23.3 (default python3)',
    '  --report PATH   markdown report path (default tests/results/latest.md)',
    '  --build         force cargo build --release --target wasm32-wasip1 first',
    '  --no-build      do not rebuild the default wasm before testing',
    '  --skip-cli      skip wasmer CLI tests (ABI and oracle checks still run)',
  ].join(LF);
}

function parseOptions(argv) {
  const options = {
    wasm: path.join(ROOT, 'build', 'target', 'wasm32-wasip1', 'release', 'tkoc.wasm'),
    wasmer: fs.existsSync('/tmp/wasmer/bin/wasmer') ? '/tmp/wasmer/bin/wasmer' : 'wasmer',
    python: 'python3',
    build: false,
    noBuild: false,
    skipCli: false,
    report: path.join(QA_DIR, 'results', 'latest.md'),
  };
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    const takeValue = () => {
      if (index + 1 >= argv.length) throw new Error('missing value for ' + arg);
      index += 1;
      return argv[index];
    };
    if (arg === '--wasm') options.wasm = path.resolve(takeValue());
    else if (arg === '--wasmer') options.wasmer = takeValue();
    else if (arg === '--python') options.python = takeValue();
    else if (arg === '--report') options.report = path.resolve(takeValue());
    else if (arg === '--build') options.build = true;
    else if (arg === '--no-build') options.noBuild = true;
    else if (arg === '--skip-cli') options.skipCli = true;
    else if (arg === '--help' || arg === '-h') {
      process.stdout.write(usageText() + LF);
      process.exit(0);
    } else {
      throw new Error('unknown option: ' + arg + LF + usageText());
    }
  }
  return options;
}

function makeWasmRun(options, mapDirs, args, extraWasmerArgs = []) {
  const wasmerArgs = ['run', ...extraWasmerArgs];
  for (const [guest, host] of Object.entries(mapDirs)) {
    wasmerArgs.push('--mapdir', guest + ':' + host);
  }
  wasmerArgs.push(options.wasm, '--', ...args);
  const command = formatCommand(options.wasmer, wasmerArgs);
  const result = spawnSync(options.wasmer, wasmerArgs, {
    cwd: ROOT,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
    timeout: 300000,
  });
  return {
    status: result.status,
    signal: result.signal,
    stdout: result.stdout || '',
    stderr: result.stderr || '',
    error: result.error,
    command,
  };
}

function finalize() {
  const total = results.length;
  const failed = results.filter((item) => item.status === 'FAIL');
  const summary = 'SUMMARY: ' + counts.PASS + ' PASS, ' + counts.FAIL + ' FAIL, ' + counts.SKIP + ' SKIP, ' + counts.INFO + ' INFO (' + total + ' records)';
  process.stdout.write(LF + summary + LF);
  if (runInfo.reportPath) {
    try {
      const reportPath = runInfo.reportPath;
      const jsonPath = reportPath.endsWith('.md') ? reportPath.slice(0, -3) + '.json' : reportPath + '.json';
      fs.mkdirSync(path.dirname(reportPath), { recursive: true });
      const reportLines = [];
      reportLines.push('# tkoc v0.2 QA report');
      reportLines.push('');
      reportLines.push('- Started: ' + runInfo.startedAt);
      reportLines.push('- Node: ' + process.version);
      reportLines.push('- Python: ' + (runInfo.python || 'n/a'));
      reportLines.push('- Python tokenizers: ' + (runInfo.tokenizersVersion || 'n/a'));
      reportLines.push('- wasm: `' + (runInfo.wasm || 'n/a') + '`');
      reportLines.push('- wasm sha256: `' + (runInfo.wasmSha || 'n/a') + '`');
      reportLines.push('- wasmer: `' + (runInfo.wasmer || 'n/a') + '` ' + (runInfo.wasmerVersion || ''));
      reportLines.push('- Report: ' + summary);
      reportLines.push('');
      if (failed.length > 0) {
        reportLines.push('## Failures');
        reportLines.push('');
        for (const item of failed) {
          reportLines.push('### [' + item.group + '] ' + item.name);
          reportLines.push('');
          reportLines.push('```');
          reportLines.push(item.detail || '(no detail)');
          if (item.repro) reportLines.push('repro: ' + item.repro);
          reportLines.push('```');
          reportLines.push('');
        }
      }
      reportLines.push('## All checks');
      reportLines.push('');
      reportLines.push('| Status | Group | Check | Detail |');
      reportLines.push('| --- | --- | --- | --- |');
      for (const item of results) {
        const detail = (item.detail || '').split(LF).join(' ').split('|').join('\\|');
        reportLines.push('| ' + item.status + ' | ' + item.group + ' | ' + item.name.split('|').join('\\|') + ' | ' + detail + ' |');
      }
      fs.writeFileSync(reportPath, reportLines.join(LF) + LF);
      fs.writeFileSync(jsonPath, JSON.stringify({ runInfo, counts, results }, null, 1) + LF);
      process.stdout.write('report: ' + reportPath + LF);
      process.stdout.write('report: ' + jsonPath + LF);
    } catch (error) {
      process.stderr.write('failed to write report: ' + (error && error.stack ? error.stack : String(error)) + LF);
    }
  }
  return failed.length > 0 ? 1 : 0;
}

async function main() {
  const options = parseOptions(process.argv.slice(2));
  runInfo.reportPath = options.report;
  runInfo.wasm = options.wasm;
  runInfo.wasmer = options.wasmer;
  runInfo.python = options.python;

  const defaultWasmPath = path.resolve(ROOT, 'build', 'target', 'wasm32-wasip1', 'release', 'tkoc.wasm');
  const shouldBuild = options.build || (options.wasm === defaultWasmPath && !options.noBuild);
  if (shouldBuild) {
    setGroup('build');
    const build = spawnSync('cargo', ['build', '--release', '--target', 'wasm32-wasip1'], {
      cwd: ROOT,
      encoding: 'utf8',
      maxBuffer: 64 * 1024 * 1024,
      timeout: 600000,
    });
    const built = build.status === 0;
    check(
      built,
      'cargo build --release --target wasm32-wasip1',
      'build succeeded',
      'exit ' + build.status + ': ' + truncate((build.stderr || '') + (build.stdout || '')),
      'cargo build --release --target wasm32-wasip1'
    );
    if (!built) return;
  } else {
    setGroup('build');
    info('build skipped', options.wasm === defaultWasmPath ? '--no-build' : 'custom --wasm path');
  }

  // Only tests/.work is ever removed.
  const resolvedWork = path.resolve(WORK_DIR);
  if (resolvedWork !== path.join(QA_DIR, '.work') || path.dirname(resolvedWork) !== QA_DIR) {
    throw new Error('refusing to clean unexpected work directory ' + resolvedWork);
  }
  fs.rmSync(resolvedWork, { recursive: true, force: true });
  fs.mkdirSync(resolvedWork, { recursive: true });

  setGroup('wasm');
  if (!fs.existsSync(options.wasm)) {
    fail('wasm file exists', options.wasm + ' is missing');
    return;
  }
  const wasmBytes = fs.readFileSync(options.wasm);
  const wasmSha = sha256(wasmBytes);
  runInfo.wasmSha = wasmSha;
  info('wasm sha256', wasmSha + ' (' + wasmBytes.length + ' bytes)');

  let module;
  try {
    module = new WebAssembly.Module(wasmBytes);
    pass('wasm compiles', wasmBytes.length + ' bytes');
  } catch (error) {
    fail('wasm compiles', error && error.message ? error.message : String(error));
    return;
  }

  const exportsByName = new Map(WebAssembly.Module.exports(module).map((entry) => [entry.name, entry]));
  const requiredExports = ['_start', 'memory', ...REQUIRED_ABI_EXPORTS];
  const exportProblems = [];
  for (const name of requiredExports) {
    const entry = exportsByName.get(name);
    const expectedKind = name === 'memory' ? 'memory' : 'function';
    if (!entry) exportProblems.push(name + ' missing');
    else if (entry.kind !== expectedKind) exportProblems.push(name + ' is ' + entry.kind + ', expected ' + expectedKind);
  }
  check(
    exportProblems.length === 0,
    'exports include _start, memory, tkoc_alloc/free/init/count_file/language/out_ptr/out_len',
    requiredExports.join(', '),
    exportProblems.join('; ') + '; present: ' + [...exportsByName.keys()].join(', ')
  );
  info('exports', [...exportsByName.keys()].join(', '));

  const imports = WebAssembly.Module.imports(module);
  const allowedModules = new Set([WASI_MODULE, WASIX_MODULE]);
  const badImports = imports.filter((entry) => !allowedModules.has(entry.module) || entry.kind !== 'function');
  check(
    badImports.length === 0,
    'all imports are functions from ' + WASI_MODULE + ' / ' + WASIX_MODULE + ' (browser stubs can cover them)',
    imports.length + ' function imports',
    'unexpected imports: ' + badImports.map((entry) => entry.module + '.' + entry.name + ' (' + entry.kind + ')').join(', '),
    'node tests/verify.mjs'
  );
  const importNames = new Set(imports.map((entry) => entry.name));
  info('WASI imports', [...importNames].sort().join(', '));

  if (options.wasm === defaultWasmPath) {
    info('freshness', shouldBuild ? 'default wasm was built by cargo before testing' : 'not checked (--no-build)');
    const sharedWasmPath = path.join(ROOT, 'build', 'tkoc.wasm');
    const sharedWasm = fs.existsSync(sharedWasmPath) ? fs.readFileSync(sharedWasmPath) : null;
    check(
      sharedWasm !== null && sha256(sharedWasm) === wasmSha,
      'build/tkoc.wasm exists and has the same sha256 as the tested wasm (§7)',
      wasmSha,
      sharedWasm === null ? sharedWasmPath + ' is missing' : 'shared wasm sha ' + sha256(sharedWasm) + ' differs from ' + wasmSha,
      'just wasm'
    );
  } else {
    info('shared artifact parity check skipped for custom --wasm', options.wasm);
  }

  setGroup('design');
  const catalog = JSON.parse(fs.readFileSync(path.join(TOKENIZER_DIR, 'catalog.json'), 'utf8'));
  const catalogModels = catalog.providers.flatMap((provider) => provider.models);
  const expectedDefaultChecked = new Map(Object.keys(MODEL_FILES).map((name) => [name, name === CLI_TOKENIZER]));
  const catalogProblems = [];
  const catalogNames = new Set();
  if (catalogModels.length !== expectedDefaultChecked.size) {
    catalogProblems.push('catalog model count ' + catalogModels.length + ' != ' + expectedDefaultChecked.size);
  }
  const decompressedFiles = new Map();
  for (const model of catalogModels) {
    const name = model.id;
    if (catalogNames.has(name)) catalogProblems.push(name + ': duplicate catalog id');
    catalogNames.add(name);
    if (!expectedDefaultChecked.has(name)) {
      catalogProblems.push(name + ': unexpected catalog model');
      continue;
    }
    if (model.name !== name) catalogProblems.push(name + ': name ' + model.name + ' != ' + name);
    const expectedPath = 'tokenizers/' + MODEL_FILES[name];
    if (model.path !== expectedPath) catalogProblems.push(name + ': path ' + model.path + ' != ' + expectedPath);
    const assetPath = path.join(TOKENIZER_DIR, MODEL_FILES[name]);
    if (!fs.existsSync(assetPath)) {
      catalogProblems.push(name + ': missing ' + path.basename(assetPath));
      continue;
    }
    let bytes;
    let compressed = null;
    if (decompressedFiles.has(assetPath)) {
      bytes = decompressedFiles.get(assetPath).bytes;
      compressed = decompressedFiles.get(assetPath).compressed;
    } else {
      compressed = fs.readFileSync(assetPath);
      try {
        bytes = gunzipSync(compressed);
      } catch (error) {
        catalogProblems.push(name + ': gunzip ' + (error && error.message ? error.message : String(error)));
        continue;
      }
      decompressedFiles.set(assetPath, { bytes, compressed });
    }
    if (model.size !== bytes.length) catalogProblems.push(name + ': size ' + model.size + ' != ' + bytes.length);
    if (model.downloadSize !== compressed.length) catalogProblems.push(name + ': downloadSize ' + model.downloadSize + ' != ' + compressed.length);
    if (model.sha256 !== sha256(bytes)) catalogProblems.push(name + ': sha256 mismatch');
    if (model.defaultChecked !== expectedDefaultChecked.get(name)) catalogProblems.push(name + ': defaultChecked ' + model.defaultChecked + ' != ' + expectedDefaultChecked.get(name));
  }
  for (const name of expectedDefaultChecked.keys()) {
    if (!catalogNames.has(name)) catalogProblems.push(name + ': missing from catalog');
  }
  const catalogFiles = new Set(catalogModels.map((model) => path.basename(model.path)));
  for (const file of fs.readdirSync(TOKENIZER_DIR)) {
    if (file !== 'catalog.json' && !catalogFiles.has(file)) catalogProblems.push(file + ': not referenced by catalog');
  }
  check(
    catalogProblems.length === 0,
    'catalog.json gzip paths, raw sizes, downloadSize, sha256 and defaultChecked match the built-in tokenizer files',
    catalogModels.length + ' models checked',
    catalogProblems.join('; '),
    'node tests/verify.mjs'
  );

  setGroup('oracle');
  const { files, realExtras } = buildFileCorpus({ workDir: resolvedWork, root: ROOT, fixtureDir: FIXTURE_DIR });
  const cliFixtures = buildCliFixtures({ workDir: resolvedWork });
  const requestPath = path.join(resolvedWork, 'oracle-request.json');
  const oraclePath = path.join(resolvedWork, 'oracle.json');
  fs.writeFileSync(requestPath, JSON.stringify({
    tokenizerDir: TOKENIZER_DIR,
    tokenizers: TOKENIZER_NAMES.map((name) => ({ name, path: TOKENIZER_FILES[name] })),
    files: files.map((file) => ({ id: file.id, path: file.host })),
  }, null, 1) + LF);
  const oracleRun = spawnSync(options.python, [path.join(QA_DIR, 'helpers', 'oracle.py'), '--request', requestPath, '--output', oraclePath], {
    cwd: ROOT,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
    timeout: 600000,
  });
  if (oracleRun.status !== 0) {
    fail('python oracle runs', 'exit ' + oracleRun.status + ': ' + truncate((oracleRun.stderr || '') + (oracleRun.stdout || '') + (oracleRun.error ? String(oracleRun.error) : '')), 'python3 tests/helpers/oracle.py --request ' + requestPath + ' --output ' + oraclePath);
    throw new Error('python tokenizers oracle failed');
  }
  const oracle = JSON.parse(fs.readFileSync(oraclePath, 'utf8'));
  runInfo.python = oracle.python;
  runInfo.tokenizersVersion = oracle.tokenizersVersion;
  info('oracle', 'Python ' + oracle.python + ', tokenizers ' + oracle.tokenizersVersion + ', ' + files.length + ' files');
  check(
    oracle.tokenizersVersion === '0.23.3',
    'oracle uses Python tokenizers 0.23.3',
    oracle.tokenizersVersion,
    'found ' + oracle.tokenizersVersion + '; expected 0.23.3',
    'python3 -c "import tokenizers; print(tokenizers.__version__)"'
  );
  const oracleProblems = [];
  for (const file of files) {
    const record = oracle.files[file.id];
    if (!record) {
      oracleProblems.push(file.id + ': missing');
      continue;
    }
    if (record.error) {
      oracleProblems.push(file.id + ': ' + record.error);
      continue;
    }
    if (record.bytes !== file.data.length) oracleProblems.push(file.id + ': byte count mismatch');
    const countsForFile = record.validUtf8 ? record.tokens : record.lossyTokens;
    if (!countsForFile) {
      oracleProblems.push(file.id + ': no token counts');
      continue;
    }
    for (const name of TOKENIZER_NAMES) {
      if (typeof countsForFile[name] !== 'number') oracleProblems.push(file.id + '/' + name + ': no count');
    }
  }
  check(
    oracleProblems.length === 0,
    'oracle covered every corpus file with all ' + TOKENIZER_NAMES.length + ' tokenizers',
    files.length + ' files x ' + TOKENIZER_NAMES.length + ' tokenizers',
    truncate(oracleProblems.slice(0, 8).join('; ')),
    'node tests/verify.mjs'
  );
  const fixtureExpected = JSON.parse(fs.readFileSync(EXPECTED_FIXTURE_PATH, 'utf8'));
  const tokenizerBytes = {};
  for (const name of TOKENIZER_NAMES) {
    tokenizerBytes[name] = gunzipSync(fs.readFileSync(path.join(TOKENIZER_DIR, TOKENIZER_FILES[name])));
  }
  let abi = null;
  const abiResults = new Map();
  setGroup('abi');
  try {
    abi = instantiateAbi(module);
    pass('instantiate wasm with browser-style WASI stubs (without calling _start)', 'only wasi_snapshot_preview1 stubs supplied');
  } catch (error) {
    fail('instantiate wasm with browser-style WASI stubs', error && error.message ? error.message : String(error));
    throw error;
  }
  abi.resetWasiCalls();

  // Methods that must work on a fresh instance, before tkoc_init.
  {
    const fresh = instantiateAbi(module);
    const uninitCount = fresh.countFile('main.go', Buffer.from('package main' + LF));
    check(
      uninitCount.code === 1 && uninitCount.json.ok === false && typeof uninitCount.json.error === 'string' && uninitCount.json.error.length > 0,
      'tkoc_count_file before init returns code 1 and {ok:false,error}',
      truncate(uninitCount.text),
      'got ' + truncate(uninitCount.text),
      'node tests/verify.mjs'
    );
    check(
      Object.keys(uninitCount.json).sort().join(',') === 'error,ok',
      'failure JSON has exactly ok and error fields',
      'ok,error',
      'got ' + Object.keys(uninitCount.json).join(',')
    );
    const uninitLang = fresh.language('main.go', Buffer.from('package main' + LF));
    check(
      uninitLang.code === 0 && uninitLang.json.ok === true && uninitLang.json.language === 'Go' && Object.keys(uninitLang.json).sort().join(',') === 'language,ok',
      'tkoc_language works without init and returns {ok:true,language}',
      truncate(uninitLang.text),
      'got ' + truncate(uninitLang.text)
    );
  }

  // Allocation / free round trips.
  {
    try {
      const zero = abi.exports.tkoc_alloc(0) >>> 0;
      if (zero !== 0) abi.exports.tkoc_free(zero, 0);
      pass('tkoc_alloc(0) returns without trapping', 'returned ' + zero);
    } catch (error) {
      fail('tkoc_alloc(0) returns without trapping', error && error.message ? error.message : String(error));
    }
    const sliceA = abi.allocString('main.go');
    const sliceB = abi.allocString('package main' + LF);
    const readBackA = Buffer.from(new Uint8Array(abi.exports.memory.buffer, sliceA.ptr, sliceA.len)).toString('utf8');
    const readBackB = Buffer.from(new Uint8Array(abi.exports.memory.buffer, sliceB.ptr, sliceB.len)).toString('utf8');
    check(
      sliceA.ptr !== 0 && sliceB.ptr !== 0 && readBackA === 'main.go' && readBackB === 'package main' + LF,
      'tkoc_alloc buffers can be written by the host and read back',
      'two allocations',
      'read back ' + JSON.stringify([readBackA, readBackB])
    );
    const lang = abi.invoke('tkoc_language', sliceA.ptr, sliceA.len, sliceB.ptr, sliceB.len);
    check(
      lang.code === 0 && lang.json.ok === true && lang.json.language === 'Go',
      'wasm reads host-written tkoc_alloc buffers',
      truncate(lang.text),
      'got ' + truncate(lang.text)
    );
    abi.free(sliceA);
    abi.free(sliceB);
    try {
      abi.exports.tkoc_free(sliceA.ptr, sliceA.len);
      abi.exports.tkoc_free(0, 0);
      abi.exports.tkoc_free(0xdeadbeef, 16);
      const afterFree = abi.exports.tkoc_alloc(16) >>> 0;
      if (afterFree !== 0) abi.exports.tkoc_free(afterFree, 16);
      pass('tkoc_free tolerates double, null and unknown handles and allocation still works', 'after free alloc=' + afterFree);
    } catch (error) {
      fail('tkoc_free tolerates double, null and unknown handles and allocation still works', error && error.message ? error.message : String(error));
    }
    try {
      const huge = abi.exports.tkoc_alloc(0xffffffff) >>> 0;
      if (huge !== 0) abi.exports.tkoc_free(huge, 0xffffffff);
      check(huge === 0, 'tkoc_alloc rejects an impossible size without trapping', 'returned 0', 'returned ' + huge);
    } catch (error) {
      fail('tkoc_alloc rejects an impossible size without trapping', error && error.message ? error.message : String(error));
    }
    const handles = [];
    let patternsOk = false;
    try {
      for (let index = 0; index < 64; index += 1) {
        const ptr = abi.exports.tkoc_alloc(1024) >>> 0;
        if (ptr === 0) break;
        handles.push(ptr);
        new Uint8Array(abi.exports.memory.buffer, ptr, 1024).fill(0x40 + index);
      }
      patternsOk = handles.length === 64;
      for (let index = 0; index < handles.length && patternsOk; index += 1) {
        const view = new Uint8Array(abi.exports.memory.buffer, handles[index], 1024);
        if (view[0] !== 0x40 + index || view[511] !== 0x40 + index || view[1023] !== 0x40 + index) patternsOk = false;
      }
    } finally {
      for (const ptr of handles) abi.exports.tkoc_free(ptr, 1024);
    }
    check(patternsOk, '64 concurrent allocations stay independent and are freed', '64 x 1 KiB', 'only ' + handles.length + ' allocations kept their pattern');
  }

  // Language detection cases.
  {
    const languageCases = [
      { path: 'src/main.go', head: 'package main' + LF, expected: 'Go' },
      { path: 'script', head: '#!/usr/bin/env python3' + LF + 'print(1)' + LF, expected: 'Python' },
      { path: 'src/中文.go', head: '', expected: 'Go' },
      { path: 'Makefile', head: '', expected: 'Makefile' },
      { path: 'Dockerfile', head: '', expected: 'Dockerfile' },
      { path: 'script', head: '#!/bin/bash' + LF, expected: 'Bourne Again Shell' },
      { path: 'unknown.zzz', head: '', expected: 'Other' },
      { path: 'no_extension', head: '', expected: 'Other' },
      { path: '', head: '', expected: 'Other' },
    ];
    const problems = [];
    for (const item of languageCases) {
      const result = abi.language(item.path, Buffer.from(item.head));
      const keys = Object.keys(result.json || {}).sort().join(',');
      if (!(result.code === 0 && result.json && result.json.ok === true && result.json.language === item.expected)) {
        problems.push(JSON.stringify(item.path) + ': expected ' + item.expected + ', got ' + (result.json && result.json.language) + ' (' + truncate(result.text) + ')');
      } else if (keys !== 'language,ok') {
        problems.push(JSON.stringify(item.path) + ': keys ' + keys);
      }
    }
    check(
      problems.length === 0,
      'tkoc_language detects extensions, special names and shebangs',
      languageCases.length + ' cases',
      problems.slice(0, 6).join('; '),
      'node tests/verify.mjs'
    );
  }

  // Bad pointers and invalid UTF-8 must produce error JSON, never a trap.
  {
    const pointerCases = [
      { label: 'null path ptr with length', args: [0, 4, 0, 0], code: 1 },
      { label: 'all-ones path ptr', args: [0xffffffff, 4, 0, 0], code: 1 },
      { label: 'path range past memory end', args: [0xfffffff0, 0x20, 0, 0], code: 1 },
      { label: 'null head ptr with length', args: [0, 0, 0, 4], code: 1 },
      { label: 'zero length ignores bogus pointers', args: [0xffffffff, 0, 0xffffffff, 0], code: 0 },
    ];
    const problems = [];
    for (const item of pointerCases) {
      const result = abi.invoke('tkoc_language', ...item.args);
      const shapeOk = item.code === 1
        ? result.json && result.json.ok === false && typeof result.json.error === 'string'
        : result.json && result.json.ok === true;
      if (result.code !== item.code || !shapeOk) problems.push(item.label + ': code ' + result.code + ' ' + truncate(result.text));
    }
    const badPath = abi.allocBytes(Buffer.from([0x62, 0x61, 0x64, 0xff, 0x2e, 0x67, 0x6f]));
    const badUtf8 = abi.invoke('tkoc_language', badPath.ptr, badPath.len, 0, 0);
    abi.free(badPath);
    if (!(badUtf8.code === 1 && badUtf8.json.ok === false && typeof badUtf8.json.error === 'string' && badUtf8.json.error.includes('UTF-8'))) {
      problems.push('invalid UTF-8 path: ' + truncate(badUtf8.text));
    }
    check(
      problems.length === 0,
      'tkoc_language bad pointers and invalid UTF-8 become error JSON without panicking',
      (pointerCases.length + 1) + ' cases',
      problems.join('; '),
      'node tests/verify.mjs'
    );
  }

  // Init failures before any successful init.
  {
    const goodBytes = tokenizerBytes['deepseek-v4.1-flash'];
    const initFailureCases = [
      { label: 'not JSON', bytes: Buffer.from('not a tokenizer'), mode: 'all', needle: null },
      { label: 'empty JSON object', bytes: Buffer.from('{}'), mode: 'all', needle: null },
      { label: 'empty tokenizer data', bytes: Buffer.alloc(0), mode: 'all', needle: null },
      { label: 'mode code', bytes: goodBytes, mode: 'code', needle: 'unsupported mode' },
      { label: 'mode ALL', bytes: goodBytes, mode: 'ALL', needle: 'unsupported mode' },
      { label: 'empty mode', bytes: goodBytes, mode: '', needle: 'unsupported mode' },
    ];
    const problems = [];
    for (const item of initFailureCases) {
      let result;
      try {
        result = abi.init('bad', item.bytes, item.mode);
      } catch (error) {
        problems.push(item.label + ': threw ' + (error && error.message ? error.message : String(error)));
        continue;
      }
      if (!(result.code === 1 && result.json && result.json.ok === false && typeof result.json.error === 'string' && result.json.error.length > 0 && (!item.needle || result.json.error.includes(item.needle)))) {
        problems.push(item.label + ': code ' + result.code + ' ' + truncate(result.text));
      }
    }
    check(
      problems.length === 0,
      'tkoc_init rejects bad tokenizer data and unsupported modes with code 1 + error JSON',
      initFailureCases.length + ' cases',
      problems.join('; '),
      'node tests/verify.mjs'
    );
    const stillUninit = abi.countFile('main.go', Buffer.from('package main' + LF));
    check(
      stillUninit.code === 1 && stillUninit.json.ok === false,
      'failed tkoc_init leaves the tokenizer uninitialized',
      truncate(stillUninit.text),
      'got ' + truncate(stillUninit.text)
    );
    const nameSlice = abi.allocBytes(Buffer.from([0x62, 0xff]));
    const tokSlice = abi.allocBytes(goodBytes);
    const modeSlice = abi.allocString('all');
    const badName = abi.invoke('tkoc_init', nameSlice.ptr, nameSlice.len, tokSlice.ptr, tokSlice.len, modeSlice.ptr, modeSlice.len);
    abi.free(nameSlice);
    abi.free(tokSlice);
    abi.free(modeSlice);
    check(
      badName.code === 1 && badName.json.ok === false && typeof badName.json.error === 'string' && badName.json.error.includes('UTF-8'),
      'invalid UTF-8 init name returns error JSON',
      truncate(badName.text),
      'got ' + truncate(badName.text)
    );
  }

  // Load every built-in tokenizer, then count every corpus file with it.
  const countProblems = { structure: [], binary: [], validMismatches: [], invalidMismatches: [], language: [] };
  const initTimings = {};
  const countTimings = {};
  const countBytes = {};
  const longTimings = {};
  let validComparisons = 0;
  let invalidComparisons = 0;
  for (const name of COUNT_ORDER) {
    const initStart = performance.now();
    const initResult = abi.init(name, tokenizerBytes[name]);
    const initMs = performance.now() - initStart;
    initTimings[name] = initMs;
    const meta = oracle.tokenizers[name];
    const problems = [];
    if (initResult.code !== 0) problems.push('code ' + initResult.code);
    if (!initResult.json || initResult.json.ok !== true) {
      problems.push('not ok: ' + truncate(initResult.text, 200));
    } else {
      if (Object.keys(initResult.json).sort().join(',') !== 'info,ok') problems.push('top keys ' + Object.keys(initResult.json).join(','));
      const infoObj = initResult.json.info;
      if (!infoObj) {
        problems.push('missing info');
      } else {
        if (Object.keys(infoObj).sort().join(',') !== 'addedTokens,mergeCount,name,sha256,vocabSize') {
          problems.push('info keys ' + Object.keys(infoObj).join(','));
        }
        if (infoObj.name !== name) problems.push('name ' + JSON.stringify(infoObj.name));
        if (infoObj.sha256 !== sha256(tokenizerBytes[name])) problems.push('sha256 mismatch');
        if (infoObj.vocabSize !== meta.vocabSize) problems.push('vocabSize ' + infoObj.vocabSize + ' != ' + meta.vocabSize);
        if (infoObj.mergeCount !== meta.mergeCount) problems.push('mergeCount ' + infoObj.mergeCount + ' != ' + meta.mergeCount);
        if (infoObj.addedTokens !== meta.addedTokens) problems.push('addedTokens ' + infoObj.addedTokens + ' != ' + meta.addedTokens);
      }
    }
    check(
      problems.length === 0,
      'tkoc_init ' + name + ' returns the expected info',
      'sha256/vocabSize/mergeCount/addedTokens match raw JSON; ' + initMs.toFixed(1) + ' ms',
      problems.join('; '),
      'node tests/verify.mjs'
    );
    if (problems.length > 0) continue;
    const countStart = performance.now();
    let tokenizedBytes = 0;
    for (const file of files) {
      let result;
      try {
        result = abi.countFile(file.guest, file.data);
      } catch (error) {
        countProblems.structure.push(name + ' ' + file.id + ': threw ' + (error && error.message ? error.message : String(error)));
        continue;
      }
      if (result.code !== 0 || !result.json || result.json.ok !== true) {
        countProblems.structure.push(name + ' ' + file.id + ': code ' + result.code + ' ' + truncate(result.text, 120));
        continue;
      }
      const resultObj = result.json.result;
      if (!resultObj || typeof resultObj !== 'object') {
        countProblems.structure.push(name + ' ' + file.id + ': missing result');
        continue;
      }
      if (Object.keys(result.json).sort().join(',') !== 'ok,result') {
        countProblems.structure.push(name + ' ' + file.id + ': top keys ' + Object.keys(result.json).join(','));
      }
      const firstNul = file.data.indexOf(0);
      const expectedBinary = firstNul !== -1 && firstNul < 8192;
      const resultKeys = Object.keys(resultObj).sort().join(',');
      const expectedKeys = expectedBinary ? 'binary,bytes,language,path,tokens' : 'bytes,language,path,tokens';
      if (resultKeys !== expectedKeys) countProblems.structure.push(name + ' ' + file.id + ': result keys ' + resultKeys);
      if (resultObj.path !== file.guest) countProblems.structure.push(name + ' ' + file.id + ': path not echoed (' + resultObj.path + ')');
      if (resultObj.bytes !== file.data.length) countProblems.structure.push(name + ' ' + file.id + ': bytes ' + resultObj.bytes + ' != ' + file.data.length);
      if (!Number.isInteger(resultObj.tokens) || resultObj.tokens < 0) countProblems.structure.push(name + ' ' + file.id + ': tokens ' + resultObj.tokens);
      if (expectedBinary) {
        if (resultObj.binary !== true || resultObj.tokens !== 0 || resultObj.language !== '') {
          countProblems.binary.push(name + ' ' + file.id + ': ' + truncate(JSON.stringify(resultObj), 160));
        }
      } else {
        tokenizedBytes += file.data.length;
        if (Object.prototype.hasOwnProperty.call(resultObj, 'binary')) countProblems.structure.push(name + ' ' + file.id + ': text result has a binary field');
        if (typeof resultObj.language !== 'string' || resultObj.language.length === 0) countProblems.structure.push(name + ' ' + file.id + ': empty language');
        const oracleFile = oracle.files[file.id];
        if (oracleFile && oracleFile.validUtf8 === true) {
          validComparisons += 1;
          if (resultObj.tokens !== oracleFile.tokens[name]) {
            countProblems.validMismatches.push(name + ' ' + file.id + ': wasm ' + resultObj.tokens + ' != python ' + oracleFile.tokens[name]);
          }
        } else if (oracleFile && oracleFile.validUtf8 === false) {
          invalidComparisons += 1;
          if (resultObj.tokens !== oracleFile.lossyTokens[name]) {
            countProblems.invalidMismatches.push(name + ' ' + file.id + ': wasm ' + resultObj.tokens + ' != python-lossy ' + oracleFile.lossyTokens[name]);
          }
        } else {
          countProblems.structure.push(name + ' ' + file.id + ': oracle record missing');
        }
        if (name === COUNT_ORDER[0]) {
          const lang = abi.language(file.guest, file.data.subarray(0, Math.min(1024, file.data.length)));
          if (!(lang.code === 0 && lang.json && lang.json.ok === true && lang.json.language === resultObj.language)) {
            countProblems.language.push(name + ' ' + file.id + ': count language ' + resultObj.language + ' vs tkoc_language ' + (lang.json && lang.json.language));
          }
        }
      }
      if (!abiResults.has(file.id)) abiResults.set(file.id, {});
      abiResults.get(file.id)[name] = {
        path: resultObj.path,
        language: resultObj.language,
        bytes: resultObj.bytes,
        tokens: resultObj.tokens,
        binary: resultObj.binary === true,
      };
    }
    {
      const longFile = files.find((file) => file.id === 'edge/long_1m.txt');
      const longStart = performance.now();
      const longResult = abi.countFile(longFile.guest, longFile.data);
      const longMs = performance.now() - longStart;
      longTimings[name] = {
        ms: longMs,
        bytes: longFile.data.length,
        tokens: longResult.json && longResult.json.result ? longResult.json.result.tokens : null,
      };
      if (!(longResult.code === 0 && longResult.json && longResult.json.ok === true)) {
        countProblems.structure.push(name + ' long_1m: ' + truncate(longResult.text, 120));
      }
    }
    countTimings[name] = performance.now() - countStart;
    countBytes[name] = tokenizedBytes;
  }

  check(
    countProblems.structure.length === 0,
    'count_file JSON shape, path echo, bytes and field presence are correct',
    files.length + ' files x ' + COUNT_ORDER.length + ' tokenizers',
    countProblems.structure.slice(0, 8).join('; '),
    'node tests/verify.mjs'
  );
  check(
    countProblems.binary.length === 0,
    'binary detection is exactly a NUL in the first 8192 bytes (binary:true, language:"", tokens:0)',
    files.filter((file) => { const at = file.data.indexOf(0); return at !== -1 && at < 8192; }).length + ' binary files per tokenizer',
    countProblems.binary.slice(0, 8).join('; '),
    'node tests/verify.mjs'
  );
  check(
    countProblems.validMismatches.length === 0,
    'token counts match Python tokenizers 0.23.3 on every valid UTF-8 file',
    validComparisons + ' comparisons across ' + TOKENIZER_NAMES.length + ' tokenizers',
    countProblems.validMismatches.slice(0, 12).join('; '),
    'node tests/verify.mjs'
  );
  check(
    countProblems.language.length === 0,
    'count_file language agrees with tkoc_language for every text file',
    files.length + ' files',
    countProblems.language.slice(0, 8).join('; '),
    'node tests/verify.mjs'
  );
  const invalidErrors = countProblems.structure.filter((problem) => problem.includes('edge/invalid_'));
  check(
    invalidErrors.length === 0,
    'invalid UTF-8 data is counted without trapping or panicking',
    invalidComparisons + ' lossy comparisons',
    invalidErrors.join('; '),
    'node tests/verify.mjs'
  );
  info(
    'invalid UTF-8 vs Python errors=replace',
    invalidComparisons + ' comparisons, ' + countProblems.invalidMismatches.length + ' differ' +
      (countProblems.invalidMismatches.length > 0 ? ': ' + countProblems.invalidMismatches.slice(0, 6).join('; ') : '')
  );

  {
    const e2eFiles = files.filter((file) => file.kind === 'e2e');
    const e2eText = e2eFiles.filter((file) => {
      const at = file.data.indexOf(0);
      return !(at !== -1 && at < 8192);
    }).length;
    const e2eIgnored = e2eFiles.length - e2eText;
    check(
      e2eText === fixtureExpected.nFiles && e2eIgnored === fixtureExpected.nFilesIgnored,
      'fixture text/ignored counts match expected.json',
      e2eText + ' text, ' + e2eIgnored + ' ignored',
      e2eText + ' text, ' + e2eIgnored + ' ignored',
      'node tests/verify.mjs'
    );
    const fixtureMismatches = [];
    const fixtureTokenizerNames = Object.keys(fixtureExpected.tokenizers);
    for (const [fileName, countsByName] of Object.entries(fixtureExpected.files)) {
      for (const name of fixtureTokenizerNames) {
        const record = abiResults.get('e2e/' + fileName);
        const got = record && record[name] ? record[name].tokens : null;
        if (got !== countsByName[name]) fixtureMismatches.push(name + ' ' + fileName + ': ' + got + ' != ' + countsByName[name]);
      }
    }
    check(
      fixtureMismatches.length === 0,
      'e2e fixture counts match the independent expected.json golden',
      Object.keys(fixtureExpected.files).length + ' files x ' + fixtureTokenizerNames.length + ' tokenizers',
      fixtureMismatches.slice(0, 12).join('; '),
      'node tests/verify.mjs'
    );
  }

  for (const name of COUNT_ORDER) {
    if (initTimings[name] === undefined) continue;
    const bytes = countBytes[name] || 0;
    const seconds = (countTimings[name] || 0) / 1000;
    const mib = bytes / (1024 * 1024);
    const mibPerSec = seconds > 0 ? mib / seconds : 0;
    const long = longTimings[name];
    const longMibPerSec = long && long.ms > 0 ? (long.bytes / (1024 * 1024)) / (long.ms / 1000) : 0;
    info(
      'perf ' + name,
      'init ' + initTimings[name].toFixed(1) + ' ms; count ' + (countTimings[name] || 0).toFixed(1) + ' ms for ' + bytes + ' bytes (' + mibPerSec.toFixed(2) + ' MiB/s); long_1m ' +
        (long ? long.ms.toFixed(1) + ' ms (' + longMibPerSec.toFixed(2) + ' MiB/s, ' + long.tokens + ' tokens)' : 'n/a')
    );
  }
  info('note', 'the >=15 MB/s target in the design is for native single-thread; wasm numbers are informational');

  // A failed re-init must keep the previous tokenizer usable.
  {
    const goData = files.find((file) => file.id === 'e2e/main.go').data;
    const baseline = abi.countFile('/work/main.go', goData);
    const baselineTokens = baseline.json && baseline.json.result ? baseline.json.result.tokens : null;
    const failedReinit = abi.init('broken', Buffer.from('not a tokenizer'), 'all');
    check(
      failedReinit.code === 1 && failedReinit.json.ok === false,
      're-init with invalid data fails with error JSON',
      truncate(failedReinit.text),
      'got ' + truncate(failedReinit.text)
    );
    const afterFailedReinit = abi.countFile('/work/main.go', goData);
    check(
      afterFailedReinit.code === 0 && afterFailedReinit.json.ok === true && afterFailedReinit.json.result.tokens === baselineTokens,
      'failed init keeps the previous tokenizer usable',
      'tokens ' + baselineTokens,
      'got code ' + afterFailedReinit.code + ' ' + truncate(afterFailedReinit.text)
    );
    const failedMode = abi.init('broken-mode', tokenizerBytes['qwen-4-35b-a3b'], 'code');
    check(
      failedMode.code === 1 && failedMode.json.ok === false && failedMode.json.error.includes('unsupported mode'),
      'init with a mode other than all is rejected',
      truncate(failedMode.text),
      'got ' + truncate(failedMode.text)
    );
    const afterFailedMode = abi.countFile('/work/main.go', goData);
    check(
      afterFailedMode.code === 0 && afterFailedMode.json.ok === true && afterFailedMode.json.result.tokens === baselineTokens,
      'invalid mode keeps the previous tokenizer usable',
      'tokens ' + baselineTokens,
      'got ' + truncate(afterFailedMode.text)
    );
    const emptyName = abi.init('', tokenizerBytes['deepseek-v4.1-flash']);
    check(
      emptyName.code === 0 && emptyName.json.ok === true && emptyName.json.info.name === '',
      'tkoc_init accepts an empty display name',
      'info.name is the empty string',
      'got ' + truncate(emptyName.text)
    );
    const specialName = '模型 🚀 "quoted" name';
    const specialInit = abi.init(specialName, tokenizerBytes['deepseek-v4.1-flash']);
    check(
      specialInit.code === 0 && specialInit.json.ok === true && specialInit.json.info.name === specialName,
      'tkoc_init echoes a non-ASCII display name containing JSON quotes exactly',
      JSON.stringify(specialName),
      'got ' + truncate(specialInit.text)
    );
    const unicodeCount = abi.countFile('src/中文 🚀.go', goData);
    check(
      unicodeCount.code === 0 && unicodeCount.json.ok === true && unicodeCount.json.result.path === 'src/中文 🚀.go' &&
        unicodeCount.json.result.language === 'Go' && unicodeCount.json.result.tokens === baselineTokens,
      'count_file echoes a non-ASCII path and still detects Go and counts correctly',
      'path/language/tokens preserved',
      'got ' + truncate(unicodeCount.text)
    );
  }

  // More bad inputs after a tokenizer is loaded; errors must not clobber it.
  {
    const problems = [];
    const goData = files.find((file) => file.id === 'e2e/main.go').data;
    const baseline = abi.countFile('/work/main.go', goData);
    const baselineTokens = baseline.json && baseline.json.result ? baseline.json.result.tokens : null;
    const badPath = abi.allocBytes(Buffer.from([0x62, 0x61, 0x64, 0xff, 0x2e, 0x67, 0x6f]));
    const dataSlice = abi.allocBytes(Buffer.from('package main' + LF));
    const badPathResult = abi.invoke('tkoc_count_file', badPath.ptr, badPath.len, dataSlice.ptr, dataSlice.len);
    abi.free(badPath);
    abi.free(dataSlice);
    if (!(badPathResult.code === 1 && badPathResult.json.ok === false && typeof badPathResult.json.error === 'string' && badPathResult.json.error.includes('UTF-8'))) {
      problems.push('invalid UTF-8 count path: ' + truncate(badPathResult.text));
    }
    const pathSlice = abi.allocBytes(Buffer.from([0x61, 0x2e, 0x67, 0x6f]));
    const oobData = abi.invoke('tkoc_count_file', pathSlice.ptr, pathSlice.len, 0xfffffff0, 16);
    if (!(oobData.code === 1 && oobData.json.ok === false)) problems.push('out-of-bounds data pointer: ' + truncate(oobData.text));
    const nullData = abi.invoke('tkoc_count_file', pathSlice.ptr, pathSlice.len, 0, 4);
    if (!(nullData.code === 1 && nullData.json.ok === false)) problems.push('null data pointer: ' + truncate(nullData.text));
    abi.free(pathSlice);
    const nameSlice = abi.allocString('x');
    const tokSlice = abi.allocBytes(tokenizerBytes['deepseek-v4.1-flash']);
    const modeSlice = abi.allocString('all');
    const oobTok = abi.invoke('tkoc_init', nameSlice.ptr, nameSlice.len, 0xfffffff0, 16, modeSlice.ptr, modeSlice.len);
    if (!(oobTok.code === 1 && oobTok.json.ok === false)) problems.push('out-of-bounds tokenizer pointer: ' + truncate(oobTok.text));
    abi.free(nameSlice);
    abi.free(tokSlice);
    abi.free(modeSlice);
    const nullInit = abi.invoke('tkoc_init', 0, 4, 0, 0, 0, 0);
    if (!(nullInit.code === 1 && nullInit.json.ok === false)) problems.push('null init pointer: ' + truncate(nullInit.text));
    const after = abi.countFile('/work/main.go', goData);
    if (!(after.code === 0 && after.json.ok === true && after.json.result.tokens === baselineTokens)) {
      problems.push('tokenizer changed after failed calls: ' + truncate(after.text));
    }
    check(
      problems.length === 0,
      'bad count/init pointers and invalid UTF-8 become error JSON without changing the tokenizer',
      '6 bad-input cases',
      problems.join('; '),
      'node tests/verify.mjs'
    );
  }

  // tkoc_out_ptr / tkoc_out_len semantics.
  {
    const firstOut = abi.language('out.rs', Buffer.from('fn main() {}'));
    const outPtr1 = abi.exports.tkoc_out_ptr() >>> 0;
    const outLen1 = abi.exports.tkoc_out_len() >>> 0;
    const outPtr1b = abi.exports.tkoc_out_ptr() >>> 0;
    const outLen1b = abi.exports.tkoc_out_len() >>> 0;
    check(
      firstOut.code === 0 && outLen1 > 0 && outLen1 === Buffer.byteLength(firstOut.text, 'utf8') &&
        outPtr1 === outPtr1b && outLen1 === outLen1b && outPtr1 + outLen1 <= abi.exports.memory.buffer.byteLength,
      'tkoc_out_ptr/out_len describe a valid in-memory JSON output',
      'ptr=' + outPtr1 + ' len=' + outLen1,
      'ptr=' + outPtr1 + ' len=' + outLen1 + ' text=' + truncate(firstOut.text)
    );
    const secondOut = abi.language('out.py', Buffer.from('print(1)'));
    const outLen2 = abi.exports.tkoc_out_len() >>> 0;
    check(
      secondOut.code === 0 && secondOut.json.language === 'Python' && secondOut.text !== firstOut.text && outLen2 === Buffer.byteLength(secondOut.text, 'utf8'),
      'the output buffer is replaced by the next ABI call',
      'len=' + outLen2,
      'first=' + truncate(firstOut.text) + ' second=' + truncate(secondOut.text)
    );
  }

  const e2eIds = files.filter((file) => file.kind === 'e2e').map((file) => file.id);
  const realIds = files.filter((file) => file.kind === 'real').map((file) => file.id);
  const edgeIds = files.filter((file) => file.kind === 'edge').map((file) => file.id);
  const edgeDir = path.join(resolvedWork, 'edge');
  const fixtureMaps = { '/work': FIXTURE_DIR, '/tokenizers': TOKENIZER_DIR };
  const repoMaps = { '/repo': ROOT, '/tokenizers': TOKENIZER_DIR };
  let currentTokenizer = CLI_TOKENIZER;

  function ensureTokenizer(name) {
    if (currentTokenizer === name) return;
    const result = abi.init(name, tokenizerBytes[name]);
    if (!(result.code === 0 && result.json && result.json.ok === true)) {
      throw new Error('ABI init ' + name + ' failed: ' + truncate(result.text));
    }
    currentTokenizer = name;
  }

  function expectedFromAbiIds(ids, names, extraIgnored = {}) {
    const details = {
      binary: extraIgnored.binary || 0,
      tooLarge: extraIgnored.tooLarge || 0,
      readFailed: extraIgnored.readFailed || 0,
      scanErrors: extraIgnored.scanErrors || 0,
    };
    const rowsByLanguage = new Map();
    for (const id of ids) {
      const record = abiResults.get(id);
      if (!record) throw new Error('missing ABI result for ' + id);
      const first = record[names[0]];
      if (!first) throw new Error('missing ABI result for ' + id + ' / ' + names[0]);
      if (first.binary) {
        details.binary += 1;
        continue;
      }
      if (!rowsByLanguage.has(first.language)) {
        rowsByLanguage.set(first.language, { language: first.language, files: 0, tokens: names.map(() => 0) });
      }
      const row = rowsByLanguage.get(first.language);
      row.files += 1;
      names.forEach((name, index) => {
        const tokenizerRecord = record[name];
        if (!tokenizerRecord) throw new Error('missing ABI result for ' + id + ' / ' + name);
        row.tokens[index] += tokenizerRecord.tokens;
      });
    }
    const rows = [...rowsByLanguage.values()].sort((left, right) =>
      (right.tokens[0] - left.tokens[0]) ||
      (left.language < right.language ? -1 : left.language > right.language ? 1 : 0)
    );
    const tokenTotals = names.map((name, index) => rows.reduce((sum, row) => sum + row.tokens[index], 0));
    const textFiles = rows.reduce((sum, row) => sum + row.files, 0);
    return {
      textFiles,
      ignored: details.binary + details.tooLarge + details.readFailed + details.scanErrors,
      ignoredDetails: details,
      tokenizerNames: names,
      rows,
      sum: { files: textFiles, tokens: tokenTotals },
      tokenTotals,
    };
  }

  function expectedFromScenario({ baseDir, guestPrefix, rels, names, extraIgnored = {} }) {
    if (names.length !== 1) throw new Error('expectedFromScenario handles exactly one tokenizer');
    const details = {
      binary: extraIgnored.binary || 0,
      tooLarge: extraIgnored.tooLarge || 0,
      readFailed: extraIgnored.readFailed || 0,
      scanErrors: extraIgnored.scanErrors || 0,
    };
    const rowsByLanguage = new Map();
    for (const rel of rels) {
      const data = fs.readFileSync(path.join(baseDir, rel));
      const firstNul = data.indexOf(0);
      if (firstNul !== -1 && firstNul < 8192) {
        details.binary += 1;
        continue;
      }
      const guest = guestPrefix + '/' + rel;
      ensureTokenizer(names[0]);
      const result = abi.countFile(guest, data);
      if (!(result.code === 0 && result.json && result.json.ok === true)) {
        throw new Error('ABI count failed for ' + guest + ': ' + truncate(result.text));
      }
      const record = result.json.result;
      if (!rowsByLanguage.has(record.language)) {
        rowsByLanguage.set(record.language, { language: record.language, files: 0, tokens: [0] });
      }
      const row = rowsByLanguage.get(record.language);
      row.files += 1;
      row.tokens[0] += record.tokens;
    }
    const rows = [...rowsByLanguage.values()].sort((left, right) =>
      (right.tokens[0] - left.tokens[0]) ||
      (left.language < right.language ? -1 : left.language > right.language ? 1 : 0)
    );
    const tokenTotals = [rows.reduce((sum, row) => sum + row.tokens[0], 0)];
    const textFiles = rows.reduce((sum, row) => sum + row.files, 0);
    return {
      textFiles,
      ignored: details.binary + details.tooLarge + details.readFailed + details.scanErrors,
      ignoredDetails: details,
      tokenizerNames: names,
      rows,
      sum: { files: textFiles, tokens: tokenTotals },
      tokenTotals,
    };
  }

  function compareParsedToExpected(parsed, expected) {
    const actual = reportInfo(parsed);
    if (JSON.stringify(actual) === JSON.stringify(expected)) return null;
    return 'expected ' + truncate(JSON.stringify(expected), 320) + ' got ' + truncate(JSON.stringify(actual), 320);
  }

  function parseCli(format, text) {
    if (format === 'cloc') return parseCloc(text);
    if (format === 'markdown') return parseMarkdown(text);
    if (format === 'html') return parseHtml(text);
    throw new Error('unknown format ' + format);
  }

  function runAndCheck({ name, mapDirs, args, expected, format = 'cloc', allowStderr = false, extra = null }) {
    let result;
    try {
      result = makeWasmRun(options, mapDirs, args);
    } catch (error) {
      fail(name, 'spawning wasmer failed: ' + (error && error.message ? error.message : String(error)));
      return null;
    }
    let parsed = null;
    let problem = null;
    if (result.status !== 0) {
      problem = 'status ' + result.status + '; stderr=' + truncate(result.stderr, 300);
    } else if (!allowStderr && result.stderr !== '') {
      problem = 'stderr not empty: ' + truncate(result.stderr, 300);
    }
    if (!problem) {
      try {
        parsed = parseCli(format, result.stdout);
      } catch (error) {
        problem = 'could not parse stdout: ' + (error && error.message ? error.message : String(error));
      }
    }
    if (!problem) {
      const diff = compareParsedToExpected(parsed, expected);
      if (diff) problem = diff;
    }
    if (!problem && extra) {
      try {
        const more = extra(result, parsed);
        if (more) problem = more;
      } catch (error) {
        problem = 'extra check threw: ' + (error && error.message ? error.message : String(error));
      }
    }
    if (problem) fail(name, problem, result.command);
    else pass(name, 'format=' + format + ', text=' + expected.textFiles + ', ignored=' + expected.ignored + ', tokens=' + JSON.stringify(expected.tokenTotals));
    return { result, parsed };
  }

  let cliEnabled = !options.skipCli;
  setGroup('cli');
  if (cliEnabled) {
    const probe = spawnSync(options.wasmer, ['--version'], { encoding: 'utf8' });
    if (probe.error || probe.status !== 0) {
      skip('wasmer CLI tests', 'cannot run ' + options.wasmer + ': ' + (probe.error ? probe.error.message : truncate((probe.stderr || '') + (probe.stdout || ''))));
      cliEnabled = false;
    } else {
      runInfo.wasmerVersion = '(' + (probe.stdout || '').trim() + ')';
      info('wasmer version', (probe.stdout || '').trim());
    }
  } else {
    skip('wasmer CLI tests', '--skip-cli');
  }

  if (cliEnabled) {
    {
      const help = makeWasmRun(options, {}, ['--help']);
      const missingOptions = ['--tokenizer', '--format', '--no-gitignore', '--include-git', '--exclude', '--exclude-dir', '--exclude-ext', '--include-lang', '--vcs', '--files-from', '--include-submodules', '--list-file', '--by-file', '--json', '--csv', '--out', '--quiet', '--version', '--help'].filter((option) => !help.stdout.includes(option));
      const helpOk = help.status === 0 && help.stderr === '' && help.stdout.startsWith('Usage:') && help.stdout.includes('Usage: tkoc') && help.stdout.includes('Input Options') && help.stdout.includes('Filter Options') && help.stdout.includes('Output Options') && help.stdout.includes('Exit status') && missingOptions.length === 0;
      check(
        helpOk,
        '--help exits 0 on stdout and documents every §5 option',
        'status=' + help.status + ' missing=' + (missingOptions.join(',') || 'none'),
        'status=' + help.status + ' missing=' + missingOptions.join(',') + ' stderr=' + truncate(help.stderr, 200),
        help.command
      );
      const shortHelp = makeWasmRun(options, {}, ['-h']);
      check(
        shortHelp.status === 0 && shortHelp.stderr === '' && shortHelp.stdout === help.stdout,
        '-h prints the same help text',
        'identical',
        'status=' + shortHelp.status + ' differs=' + (shortHelp.stdout !== help.stdout),
        shortHelp.command
      );
      const version = makeWasmRun(options, {}, ['--version']);
      check(
        version.status === 0 && version.stderr === '' && version.stdout === 'tkoc v 0.2.0' + LF,
        '--version exits 0 with the package version',
        JSON.stringify(version.stdout),
        'status=' + version.status + ' stdout=' + JSON.stringify(version.stdout),
        version.command
      );
    }

    {
      const paramCases = [
        { label: 'no arguments', args: [], needle: 'at least one --tokenizer and one path' },
        { label: 'tokenizer but no path', args: ['-t', CLI_TOKENIZER], needle: 'at least one path' },
        { label: 'path but no tokenizer', args: ['/work'], needle: 'at least one --tokenizer' },
        { label: 'unknown format', args: ['-t', CLI_TOKENIZER, '--format', 'xml', '/work'], needle: 'unknown format' },
        { label: 'unknown option', args: ['-t', CLI_TOKENIZER, '--bogus', '/work'], needle: 'unknown option' },
        { label: 'missing option value', args: ['-t'], needle: 'requires a value' },
        { label: 'empty exclude', args: ['-t', CLI_TOKENIZER, '--exclude=', '/work'], needle: 'non-empty' },
        { label: 'empty tokenizer', args: ['-t', '', '/work'], needle: 'non-empty' },
      ];
      checkCases('CLI parameter errors exit 2, print to stderr only, and leave stdout empty', paramCases.map((item) => ({
        label: item.label,
        run: () => makeWasmRun(options, fixtureMaps, item.args),
        verify: (result) => (result.status === 2 && result.stdout === '' && result.stderr.includes(item.needle) && result.stderr.includes('Usage:'))
          ? null
          : 'status=' + result.status + ' stdout=' + JSON.stringify(truncate(result.stdout, 100)) + ' stderr=' + JSON.stringify(truncate(result.stderr, 200)),
      })));
    }

    {
      const runtimeCases = [
        { label: 'missing path', args: ['-t', CLI_TOKENIZER, '/work/does-not-exist'], needle: 'cannot access' },
        // A missing alias falls back to the remote site; use a dead local
        // site so this stays deterministic and tests the network-enabled path.
        { label: 'missing tokenizer', args: ['-t', 'no-such-tokenizer', '/work/main.go'], needle: 'tokenizer not found', wasmerArgs: ['--net', '--env', 'TKOC_SITE=http://127.0.0.1:9'] },
        { label: 'non-tokenizer file', args: ['-t', '/work/main.go', '/work/data.txt'], needle: 'failed to load tokenizer' },
        { label: 'directory as tokenizer', args: ['-t', '/work', '/work/main.go'], needle: 'not a file' },
      ];
      checkCases('CLI runtime errors exit 1, print to stderr only, and leave stdout empty', runtimeCases.map((item) => ({
        label: item.label,
        run: () => makeWasmRun(options, fixtureMaps, item.args, item.wasmerArgs),
        verify: (result) => (result.status === 1 && result.stdout === '' && result.stderr.startsWith('tkoc: ') && result.stderr.includes(item.needle) && !result.stderr.includes('panicked') && !result.stderr.includes('wasm trap'))
          ? null
          : 'status=' + result.status + ' stdout=' + JSON.stringify(truncate(result.stdout, 100)) + ' stderr=' + JSON.stringify(truncate(result.stderr, 240)),
      })));
    }

    // Default (cloc) run on the six-file fixture.
    const fixtureSingleExpected = expectedFromAbiIds(e2eIds, [CLI_TOKENIZER]);
    const baseline = runAndCheck({
      name: 'CLI default cloc on the fixture matches ABI/oracle counts (6 text, 1 ignored binary)',
      mapDirs: fixtureMaps,
      args: ['-t', CLI_TOKENIZER, '/work'],
      expected: fixtureSingleExpected,
      extra: (result, parsed) => {
        if (parsed.tokenizerNames.join(',') !== CLI_TOKENIZER) return 'column ' + parsed.tokenizerNames.join(',');
        if (parsed.tokenTotals[0] !== 168) return 'expected 168 tokens from expected.json, got ' + parsed.tokenTotals[0];
        if (result.stdout.includes(ESC)) return 'ANSI escape in stdout';
        if (!result.stdout.endsWith(LF)) return 'stdout has no trailing newline';
        if (result.stdout.includes('tkoc: warning')) return 'warning leaked to stdout';
        return null;
      },
    });
    if (baseline) {
      const explicit = runAndCheck({
        name: 'explicit --format cloc matches the default output',
        mapDirs: fixtureMaps,
        args: ['-t', CLI_TOKENIZER, '--format', 'cloc', '/work'],
        expected: fixtureSingleExpected,
      });
      if (explicit) {
        check(
          explicit.result.stdout === baseline.result.stdout && explicit.result.stderr === baseline.result.stderr && explicit.result.status === baseline.result.status,
          'explicit --format cloc produces byte-identical output to the default',
          'identical',
          'outputs differ',
          explicit.result.command
        );
      }
    }

    // markdown and html with two tokenizer columns.
    {
      const names = ['deepseek-v4-flash', 'qwen-4-35b-a3b'];
      const expected = expectedFromAbiIds(e2eIds, names);
      const formatResults = {};
      for (const format of ['cloc', 'markdown', 'html']) {
        formatResults[format] = runAndCheck({
          name: '--format ' + format + ' matches the shared report data (two tokenizer columns)',
          mapDirs: fixtureMaps,
          args: ['-t', names[0], '-t', names[1], '--format', format, '/work'],
          expected,
          format,
          extra: (result) => {
            if (result.stdout.includes(ESC)) return 'ANSI escape in stdout';
            if (!result.stdout.endsWith(LF)) return 'stdout has no trailing newline';
            if (format === 'cloc' && (result.stdout.includes('<table') || result.stdout.includes('| Language'))) return 'cloc contains markdown/html markup';
            if (format === 'markdown' && (!result.stdout.includes('| Language | files | tokens(deepseek-v4-flash) | tokens(qwen-4-35b-a3b) |') || result.stdout.includes('<table'))) return 'markdown structure missing';
            if (format === 'html' && (!result.stdout.includes('<table>') || !result.stdout.includes('<thead>') || !result.stdout.includes('style="text-align:right"'))) return 'html table structure missing';
            return null;
          },
        });
      }
      if (formatResults.cloc && formatResults.markdown && formatResults.html) {
        const base = JSON.stringify(reportInfo(formatResults.cloc.parsed));
        const mismatches = ['markdown', 'html'].filter((format) => JSON.stringify(reportInfo(formatResults[format].parsed)) !== base);
        check(
          mismatches.length === 0,
          'cloc, markdown and html report identical information',
          'summary, rows, SUM and totals',
          'differs: ' + mismatches.join(', '),
          'node tests/verify.mjs'
        );
      } else {
        skip('cloc, markdown and html report identical information', 'a format run failed');
      }
    }

    // All built-in tokenizers in one CLI run.
    {
      const args = [...TOKENIZER_NAMES.flatMap((name) => ['-t', name]), '/work'];
      const expected = expectedFromAbiIds(e2eIds, TOKENIZER_NAMES);
      const start = Date.now();
      const out = runAndCheck({
        name: 'CLI with all ' + TOKENIZER_NAMES.length + ' tokenizers matches every column',
        mapDirs: fixtureMaps,
        args,
        expected,
        extra: (result, parsed) => {
          for (const name of Object.keys(fixtureExpected.tokenizers)) {
            const index = TOKENIZER_NAMES.indexOf(name);
            const golden = Object.values(fixtureExpected.files).reduce((sum, fileCounts) => sum + fileCounts[name], 0);
            if (parsed.tokenTotals[index] !== golden) return 'expected.json total for ' + name + ' is ' + golden + ', got ' + parsed.tokenTotals[index];
          }
          return null;
        },
      });
      info('CLI all-tokenizer wall time', (Date.now() - start) + ' ms');
      if (out) {
        const again = makeWasmRun(options, fixtureMaps, args);
        check(
          again.status === out.result.status && again.stdout === out.result.stdout && again.stderr === out.result.stderr && again.stderr === '',
          'CLI output is deterministic across repeated all-tokenizer runs',
          'identical stdout/stderr',
          'outputs differ',
          again.command
        );
      }
    }

    // Single-file / empty / binary / multiple-path runs.
    {
      const cases = [
        { label: 'single main.go', args: ['/work/main.go'], ids: ['e2e/main.go'] },
        { label: 'single binary.bin', args: ['/work/binary.bin'], ids: ['e2e/binary.bin'] },
        { label: 'single empty.txt', args: ['/work/empty.txt'], ids: ['e2e/empty.txt'] },
        { label: 'two explicit files', args: ['/work/main.go', '/work/data.txt'], ids: ['e2e/main.go', 'e2e/data.txt'] },
      ];
      const problems = [];
      for (const item of cases) {
        const result = makeWasmRun(options, fixtureMaps, ['-t', CLI_TOKENIZER, ...item.args]);
        let problem = null;
        if (result.status !== 0) problem = 'status ' + result.status + ' stderr=' + truncate(result.stderr, 200);
        else if (result.stderr !== '') problem = 'stderr=' + truncate(result.stderr, 200);
        else {
          try {
            const parsed = parseCloc(result.stdout);
            const diff = compareParsedToExpected(parsed, expectedFromAbiIds(item.ids, [CLI_TOKENIZER]));
            if (diff) problem = diff;
          } catch (error) {
            problem = 'parse: ' + (error && error.message ? error.message : String(error));
          }
        }
        if (problem) problems.push(item.label + ': ' + problem);
      }
      check(
        problems.length === 0,
        'CLI handles single files, an empty file, a binary file and multiple paths',
        cases.length + ' cases',
        problems.join('; '),
        'node tests/verify.mjs'
      );
    }

    // Tokenizer aliases and direct paths.
    {
      const mainTokens = (name) => abiResults.get('e2e/main.go')[name].tokens;
      const forms = [
        { label: 'alias without extension', args: ['-t', CLI_TOKENIZER, '/work/main.go'], name: CLI_TOKENIZER, tokens: 36, maps: fixtureMaps },
        { label: 'legacy .json alias', args: ['-t', CLI_TOKENIZER + '.json', '/work/main.go'], name: CLI_TOKENIZER, tokens: 36, maps: fixtureMaps },
        { label: 'compressed alias', args: ['-t', CLI_TOKENIZER + '.json.gz', '/work/main.go'], name: CLI_TOKENIZER, tokens: 36, maps: fixtureMaps },
        { label: 'direct /tokenizers path', args: ['-t', '/tokenizers/' + CLI_TOKENIZER + '.json.gz', '/work/main.go'], name: CLI_TOKENIZER, tokens: 36, maps: fixtureMaps },
        { label: 'direct /repo path (kimi)', args: ['-t', '/repo/web/public/tokenizers/kimi-dev-72b.json.gz', '/repo/tests/fixtures/e2e/main.go'], name: 'kimi-dev-72b', tokens: 37, maps: repoMaps },
        { label: 'shared-file alias (Gemma 4 31B)', args: ['-t', 'gemma-4-31b', '/work/main.go'], name: 'gemma-4-31b', tokens: mainTokens('gemma-4-26b-a4b'), maps: fixtureMaps },
        { label: 'shared-file alias (Kimi K3.1-Pro)', args: ['-t', 'kimi-k3.1-pro', '/work/main.go'], name: 'kimi-k3.1-pro', tokens: mainTokens('kimi-k3'), maps: fixtureMaps },
        { label: 'shared-file alias (Qwen3.5 397B-A17B)', args: ['-t', 'qwen3.5-397b-a17b', '/work/main.go'], name: 'qwen3.5-397b-a17b', tokens: mainTokens('qwen3.5-0.8b'), maps: fixtureMaps },
        { label: 'shared-file alias (MiniCPM5 1B)', args: ['-t', 'minicpm5-1b', '/work/main.go'], name: 'minicpm5-1b', tokens: mainTokens('minicpm5-15b'), maps: fixtureMaps },
        { label: 'shared-file alias (MiniMax M3.1-Flash)', args: ['-t', 'minimax-m3.1-flash', '/work/main.go'], name: 'minimax-m3.1-flash', tokens: mainTokens('minimax-m3'), maps: fixtureMaps },
      ];
      const problems = [];
      for (const item of forms) {
        const result = makeWasmRun(options, item.maps, item.args);
        let problem = null;
        if (result.status !== 0) problem = 'status ' + result.status + ' stderr=' + truncate(result.stderr, 200);
        else if (result.stderr !== '') problem = 'stderr=' + truncate(result.stderr, 200);
        else {
          try {
            const parsed = parseCloc(result.stdout);
            if (parsed.tokenizerNames.join(',') !== item.name) problem = 'columns ' + parsed.tokenizerNames.join(',') + ', expected ' + item.name;
            else if (parsed.tokenTotals[0] !== item.tokens) problem = 'tokens ' + parsed.tokenTotals[0] + ', expected ' + item.tokens;
          } catch (error) {
            problem = 'parse: ' + (error && error.message ? error.message : String(error));
          }
        }
        if (problem) problems.push(item.label + ': ' + problem);
      }
      check(
        problems.length === 0,
        '--tokenizer resolves aliases (without extension, .json, .json.gz), shared-file model aliases and direct gzip paths',
        forms.length + ' forms',
        problems.join('; '),
        'node tests/verify.mjs'
      );
    }

    // .gitignore behaviour in a synthetic tree.
    {
      const fixture = cliFixtures.gitrepo;
      const maps = { '/work': fixture.dir, '/tokenizers': TOKENIZER_DIR };
      const defaultRels = fixture.defaultCandidates;
      const cases = [
        { label: 'default', args: ['-t', CLI_TOKENIZER, '/work'], rels: defaultRels },
        { label: '--no-gitignore', args: ['-t', CLI_TOKENIZER, '--no-gitignore', '/work'], rels: fixture.allExceptGit },
        { label: '--include-git', args: ['-t', CLI_TOKENIZER, '--include-git', '/work'], rels: [...defaultRels, ...fixture.includeGitExtra] },
        { label: '--exclude build', args: ['-t', CLI_TOKENIZER, '--exclude', 'build', '/work'], rels: defaultRels.filter((rel) => !fixture.excludedByBuild.includes(rel)) },
        { label: '--exclude=sub (equals form)', args: ['-t', CLI_TOKENIZER, '--exclude=sub', '/work'], rels: defaultRels.filter((rel) => !fixture.excludedBySub.includes(rel)) },
        { label: '--exclude build --exclude sub', args: ['-t', CLI_TOKENIZER, '--exclude', 'build', '--exclude', 'sub', '/work'], rels: defaultRels.filter((rel) => !fixture.excludedByBuild.includes(rel) && !fixture.excludedBySub.includes(rel)) },
      ];
      const problems = [];
      for (const item of cases) {
        const expected = expectedFromScenario({ baseDir: fixture.dir, guestPrefix: '/work', rels: item.rels, names: [CLI_TOKENIZER] });
        const result = makeWasmRun(options, maps, item.args);
        let problem = null;
        if (result.status !== 0) problem = 'status ' + result.status + ' stderr=' + truncate(result.stderr, 200);
        else if (result.stderr !== '') problem = 'stderr=' + truncate(result.stderr, 200);
        else {
          try {
            const parsed = parseCloc(result.stdout);
            const diff = compareParsedToExpected(parsed, expected);
            if (diff) problem = diff;
          } catch (error) {
            problem = 'parse: ' + (error && error.message ? error.message : String(error));
          }
        }
        if (problem) problems.push(item.label + ': ' + problem);
      }
      check(
        problems.length === 0,
        'default walking honors .gitignore (negation, nested, directories), skips .git, keeps hidden files and ignores .ignore files',
        cases.length + ' runs',
        problems.join('; '),
        'node tests/verify.mjs'
      );
    }

    // Parent .gitignore must not be read.
    // --vcs=git lists tracked files from .git/index without calling git.
    {
      const repo = path.join(resolvedWork, 'vcsgit');
      fs.mkdirSync(path.join(repo, 'src'), { recursive: true });
      fs.writeFileSync(path.join(repo, '.gitignore'), 'src/ignored.go\n');
      fs.writeFileSync(path.join(repo, 'main.go'), 'package main\n');
      fs.writeFileSync(path.join(repo, 'src', 'ignored.go'), 'package ignored\n');
      fs.writeFileSync(path.join(repo, 'src', 'keep.go'), 'package keep\n');
      fs.writeFileSync(path.join(repo, '中文 文件.go'), 'package cn\n');
      fs.writeFileSync(path.join(repo, 'gone.go'), 'package gone\n');
      const git = (args) => spawnSync('git', args, { cwd: repo, encoding: 'utf8' });
      const init = git(['init', '-q']);
      let lsFiles = null;
      if (init.status === 0) {
        git(['add', '.gitignore', 'main.go', 'src/ignored.go', 'src/keep.go', '中文 文件.go', 'gone.go']);
        fs.unlinkSync(path.join(repo, 'gone.go'));
        fs.writeFileSync(path.join(repo, 'untracked.go'), 'package untracked\n');
        lsFiles = git(['-c', 'core.quotepath=false', 'ls-files']);
      }
      if (!lsFiles || lsFiles.status !== 0) {
        skip('--vcs=git lists tracked files from .git/index without calling git', 'git unavailable');
      } else {
        const expected = lsFiles.stdout.split('\n').filter(Boolean).filter((rel) => fs.existsSync(path.join(repo, rel)) || rel === '中文 文件.go').sort();
        const problems = [];
        for (const flag of ['--vcs=git', '--vcs=auto']) {
          const result = makeWasmRun(options, { '/work': repo, '/tokenizers': TOKENIZER_DIR }, ['-t', CLI_TOKENIZER, flag, '--json', '--by-file', '/work']);
          let files = null;
          try {
            files = JSON.parse(result.stdout).files;
          } catch (error) {
            problems.push(flag + ': unparsable JSON (status ' + result.status + '): ' + truncate(result.stdout + result.stderr, 160));
            continue;
          }
          const keys = Object.keys(files).map((key) => key.replace(/^\/work\//, '')).sort();
          const want = expected;
          if (keys.join('|') !== want.join('|')) {
            problems.push(flag + ': got ' + keys.join(',') + ' want ' + want.join(','));
          }
          if (keys.includes('untracked.go') || keys.includes('gone.go')) {
            problems.push(flag + ': untracked/deleted file was counted');
          }
        }
        check(
          problems.length === 0,
          '--vcs=git/auto count exactly the existing tracked files (tracked+ignored yes, untracked/deleted no)',
          expected.length + ' files',
          problems.join('; '),
          'node tests/verify.mjs'
        );
      }
    }

    // Parent .gitignore must not be read.
    {
      const fixture = cliFixtures.parentim;
      const expected = expectedFromScenario({ baseDir: fixture.dir, guestPrefix: '/work', rels: fixture.candidates, names: [CLI_TOKENIZER] });
      runAndCheck({
        name: 'a parent .gitignore is not read (parents=false)',
        mapDirs: { '/work': fixture.dir, '/tokenizers': TOKENIZER_DIR },
        args: ['-t', CLI_TOKENIZER, fixture.guest],
        expected,
      });
    }

    // .gitignore applies even without a .git directory (require_git=false).
    {
      const noGitDir = path.join(resolvedWork, 'nogit');
      fs.mkdirSync(noGitDir, { recursive: true });
      fs.writeFileSync(path.join(noGitDir, '.gitignore'), 'skip.go' + LF);
      fs.writeFileSync(path.join(noGitDir, 'keep.go'), 'package keep' + LF);
      fs.writeFileSync(path.join(noGitDir, 'skip.go'), 'package skip' + LF);
      const expected = expectedFromScenario({ baseDir: noGitDir, guestPrefix: '/work', rels: ['.gitignore', 'keep.go'], names: [CLI_TOKENIZER] });
      runAndCheck({
        name: '.gitignore is honored without a .git directory (require_git=false)',
        mapDirs: { '/work': noGitDir, '/tokenizers': TOKENIZER_DIR },
        args: ['-t', CLI_TOKENIZER, '/work'],
        expected,
      });
    }

    // Unreadable file: counted as ignored and warned on stderr, stdout stays clean.
    {
      const fixture = cliFixtures.unreadable;
      const isRoot = typeof process.getuid === 'function' && process.getuid() === 0;
      if (isRoot) {
        skip('unreadable files are counted as ignored and reported as a stderr warning', 'running as root');
      } else {
        const expected = expectedFromScenario({ baseDir: fixture.dir, guestPrefix: '/work', rels: ['readable.go'], names: [CLI_TOKENIZER], extraIgnored: { readFailed: 1 } });
        let problem = null;
        let result = null;
        try {
          fs.chmodSync(fixture.locked, 0o000);
          result = makeWasmRun(options, { '/work': fixture.dir, '/tokenizers': TOKENIZER_DIR }, ['-t', CLI_TOKENIZER, '/work']);
        } catch (error) {
          problem = 'setup/run: ' + (error && error.message ? error.message : String(error));
        } finally {
          try { fs.chmodSync(fixture.locked, 0o644); } catch { /* ignore */ }
        }
        if (!problem && result) {
          if (result.status !== 0) problem = 'status ' + result.status + ' stderr=' + truncate(result.stderr, 240);
          else if (!(result.stderr.includes('warning') && result.stderr.includes('locked.go'))) problem = 'missing read-failure warning on stderr: ' + truncate(result.stderr, 240);
          else {
            try {
              const parsed = parseCloc(result.stdout);
              const diff = compareParsedToExpected(parsed, expected);
              if (diff) problem = diff;
              else if (result.stdout.includes('warning')) problem = 'warning leaked into stdout';
            } catch (error) {
              problem = 'parse: ' + (error && error.message ? error.message : String(error));
            }
          }
        }
        check(
          problem === null,
          'unreadable files are counted as ignored and reported as a stderr warning',
          '1 text, 1 ignored (read failed)',
          problem || '',
          result ? result.command : 'node tests/verify.mjs'
        );
      }
    }

    // 32 MiB limit.
    {
      const fixture = cliFixtures.limit;
      const maps = { '/work': fixture.dir, '/tokenizers': TOKENIZER_DIR };
      const runs = [
        { label: 'directory', args: ['-t', CLI_TOKENIZER, '/work'], expected: expectedFromScenario({ baseDir: fixture.dir, guestPrefix: '/work', rels: ['small.go'], names: [CLI_TOKENIZER], extraIgnored: { binary: 1, tooLarge: 1 } }) },
        { label: 'explicit >32 MiB file', args: ['-t', CLI_TOKENIZER, '/work/over.txt'], expected: expectedFromScenario({ baseDir: fixture.dir, guestPrefix: '/work', rels: [], names: [CLI_TOKENIZER], extraIgnored: { tooLarge: 1 } }) },
        { label: 'explicit exactly-32 MiB binary file', args: ['-t', CLI_TOKENIZER, '/work/at_32mib.bin'], expected: expectedFromScenario({ baseDir: fixture.dir, guestPrefix: '/work', rels: [], names: [CLI_TOKENIZER], extraIgnored: { binary: 1 } }) },
      ];
      const problems = [];
      for (const item of runs) {
        const result = makeWasmRun(options, maps, item.args);
        let problem = null;
        if (result.status !== 0) problem = 'status ' + result.status + ' stderr=' + truncate(result.stderr, 200);
        else if (result.stderr !== '') problem = 'stderr=' + truncate(result.stderr, 200);
        else {
          try {
            const parsed = parseCloc(result.stdout);
            const diff = compareParsedToExpected(parsed, item.expected);
            if (diff) problem = diff;
          } catch (error) {
            problem = 'parse: ' + (error && error.message ? error.message : String(error));
          }
        }
        if (problem) problems.push(item.label + ': ' + problem);
      }
      check(
        problems.length === 0,
        'only files larger than 32 MiB are skipped as too large; exactly 32 MiB is still processed',
        runs.length + ' runs',
        problems.join('; '),
        'node tests/verify.mjs'
      );
    }

    // Exactly 32 MiB of text must be processed, not treated as too large.
    {
      const fixture = cliFixtures.limittext;
      const result = makeWasmRun(options, { '/work': fixture.dir, '/tokenizers': TOKENIZER_DIR }, ['-t', CLI_TOKENIZER, '/work']);
      let problem = null;
      let parsed = null;
      if (result.status !== 0) problem = 'status ' + result.status + ' stderr=' + truncate(result.stderr, 200);
      else if (result.stderr !== '') problem = 'stderr=' + truncate(result.stderr, 200);
      else {
        try {
          parsed = parseCloc(result.stdout);
          if (parsed.textFiles !== 1 || parsed.ignored !== 0) problem = 'expected 1 text / 0 ignored, got ' + parsed.textFiles + ' text / ' + parsed.ignored + ' ignored';
          else if (parsed.tokenTotals[0] <= 0) problem = 'expected positive tokens, got ' + parsed.tokenTotals[0];
          else if (parsed.rows.length !== 1 || parsed.rows[0].files !== 1) problem = 'expected one language row, got ' + JSON.stringify(parsed.rows);
        } catch (error) {
          problem = 'parse: ' + (error && error.message ? error.message : String(error));
        }
      }
      check(
        problem === null,
        'an exactly 32 MiB text file is not skipped and yields a positive token count',
        '1 text, 0 ignored, ' + (parsed ? parsed.tokenTotals[0] : '?') + ' tokens',
        problem || '',
        result.command
      );
    }

    // Paths with spaces and non-ASCII characters.
    {
      const fixture = cliFixtures.paths;
      const expected = expectedFromScenario({ baseDir: fixture.dir, guestPrefix: '/work', rels: [fixture.rel], names: [CLI_TOKENIZER] });
      runAndCheck({
        name: 'paths containing spaces and non-ASCII characters are accepted',
        mapDirs: { '/work': fixture.dir, '/tokenizers': TOKENIZER_DIR },
        args: ['-t', CLI_TOKENIZER, '/work/path with space/子 目录'],
        expected,
      });
    }

    // Empty directory.
    {
      const emptyDir = path.join(resolvedWork, 'emptydir');
      fs.mkdirSync(emptyDir, { recursive: true });
      const expected = expectedFromScenario({ baseDir: emptyDir, guestPrefix: '/work', rels: [], names: [CLI_TOKENIZER] });
      runAndCheck({
        name: 'an empty directory reports zero files, zero ignored and an empty table',
        mapDirs: { '/work': emptyDir, '/tokenizers': TOKENIZER_DIR },
        args: ['-t', CLI_TOKENIZER, '/work'],
        expected,
      });
    }

    // Edge-case corpus through the CLI with all tokenizers.
    {
      const expected = expectedFromAbiIds(edgeIds, TOKENIZER_NAMES);
      runAndCheck({
        name: 'CLI counts the edge-case corpus with all ' + TOKENIZER_NAMES.length + ' tokenizers (invalid UTF-8, NUL boundary, CRLF, emoji, long text)',
        mapDirs: { '/work': edgeDir, '/tokenizers': TOKENIZER_DIR },
        args: [...TOKENIZER_NAMES.flatMap((name) => ['-t', name]), '/work'],
        expected,
      });
    }

    // The repository's own source tree compared with the oracle.
    {
      const args = [
        ...TOKENIZER_NAMES.flatMap((name) => ['-t', name]),
        '/repo/src', '/repo/web/src', '/repo/docs',
        ...realExtras.map((rel) => '/repo/' + rel),
      ];
      const expected = expectedFromAbiIds(realIds, TOKENIZER_NAMES);
      const start = Date.now();
      const out = runAndCheck({
        name: 'CLI on src/**, web/src/**, docs/** and root files matches ABI/oracle per-language rows',
        mapDirs: repoMaps,
        args,
        expected,
        extra: (result, parsed) => {
          const oracleTotals = TOKENIZER_NAMES.map((name) => realIds.reduce((sum, id) => {
            const record = abiResults.get(id);
            const oracleFile = oracle.files[id];
            if (!record || !record[name] || record[name].binary || !oracleFile || oracleFile.validUtf8 !== true) return sum;
            return sum + oracleFile.tokens[name];
          }, 0));
          for (let index = 0; index < oracleTotals.length; index += 1) {
            if (parsed.tokenTotals[index] !== oracleTotals[index]) return 'oracle total for ' + TOKENIZER_NAMES[index] + ' is ' + oracleTotals[index] + ', CLI says ' + parsed.tokenTotals[index];
          }
          return null;
        },
      });
      if (out) {
        info('CLI real-source run', realIds.length + ' files, ' + TOKENIZER_NAMES.length + ' tokenizers, ' + (Date.now() - start) + ' ms');
        info('CLI real-source token totals', out.parsed ? JSON.stringify(out.parsed.tokenTotals) : 'parse failed');
      }
    }
  }

  // Every ABI call made after instantiation must stay off the WASI host.
  setGroup('abi');
  {
    const wasiCalls = abi.wasiCalls();
    const unexpected = Object.keys(wasiCalls).filter((name) => name !== 'random_get');
    check(
      unexpected.length === 0,
      'ABI calls invoke only random_get among WASI imports (no host I/O, no proc_exit)',
      'random_get x' + (wasiCalls.random_get || 0),
      'also called ' + unexpected.map((name) => name + '=' + wasiCalls[name]).join(', '),
      'node tests/verify.mjs'
    );
  }
}

let exitCode = 0;
try {
  await main();
} catch (error) {
  setGroup('fatal');
  fail('unexpected harness error', error && error.stack ? error.stack : String(error));
} finally {
  exitCode = finalize();
}
process.exitCode = exitCode;
