import fs from 'node:fs';
import path from 'node:path';

const LF = String.fromCharCode(10);
const CRLF = String.fromCharCode(13, 10);
const TAB = String.fromCharCode(9);

function ensureDir(dir) {
  fs.mkdirSync(dir, { recursive: true });
}

function writeText(file, text) {
  ensureDir(path.dirname(file));
  fs.writeFileSync(file, text);
}

function writeBytes(file, bytes) {
  ensureDir(path.dirname(file));
  fs.writeFileSync(file, bytes);
}

function walkFiles(root, prefix = '') {
  const out = [];
  const dir = prefix ? path.join(root, prefix) : root;
  const entries = fs.readdirSync(dir, { withFileTypes: true });
  entries.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  for (const entry of entries) {
    const rel = prefix ? prefix + '/' + entry.name : entry.name;
    if (entry.isDirectory()) out.push(...walkFiles(root, rel));
    else if (entry.isFile()) out.push(rel);
  }
  return out;
}

// Builds all file-level corpora: the copied e2e fixture, generated edge cases,
// and the repository's own source tree. Returns descriptors with id/host/guest.
export function buildFileCorpus({ workDir, root, fixtureDir }) {
  const files = [];
  for (const name of fs.readdirSync(fixtureDir).sort()) {
    const host = path.join(fixtureDir, name);
    if (!fs.statSync(host).isFile()) continue;
    files.push({
      id: 'e2e/' + name,
      kind: 'e2e',
      rel: name,
      host,
      guest: '/work/' + name,
      data: fs.readFileSync(host),
    });
  }

  const edgeDir = path.join(workDir, 'edge');
  ensureDir(edgeDir);
  const addEdge = (name, data) => {
    const buffer = Buffer.isBuffer(data) ? data : Buffer.from(data, 'utf8');
    const host = path.join(edgeDir, name);
    writeBytes(host, buffer);
    files.push({
      id: 'edge/' + name,
      kind: 'edge',
      rel: name,
      host,
      guest: '/work/edge/' + name,
      data: buffer,
    });
  };

  addEdge('crlf.txt', ['line one', 'line two 中文 二行', 'emoji 🚀', 'final line without newline'].join(CRLF));
  addEdge('unicode_zh.txt', [
    '这是一个用于验证分词器对中文文本计数的测试文件。',
    '中文标点：，。！？；：“”‘’（）【】《》',
    '混合代码：const 名字 = "值"; // 注释',
    '日本語のテキストと한국어 텍스트도 포함합니다.',
    '长破折号——省略号……以及重复的 中 文 字 符。',
  ].join(LF) + LF);
  addEdge('emoji.txt', [
    'emoji: 👨‍👩‍👧‍👦 flag: 🇨🇳 skin: 👍🏽 family: 👩🏽‍💻 keycap: 1️⃣',
    'symbols: ❤️ ✨ ☀️ ⚡ 🧑‍🚀 🏳️‍🌈',
    'variation: e' + String.fromCodePoint(0x0301) + ' vs ' + String.fromCodePoint(0x00e9),
  ].join(LF) + LF);
  addEdge('gemma_spaces.txt', [
    ' a  b   c    d' + TAB + TAB + 'e',
    ' leading spaces and trailing spaces   ',
    '▁ ▁▁ ▁a ▁▁▁ ▁▁a▁',
    'tabs' + TAB + 'and  double  spaces   end',
    'rare: ' + String.fromCodePoint(0x10fffd, 0x20000, 0x1f9ff, 0xe000),
    'math: ∑ ∫ √ ∞ ≠ ≤ ≥ π',
  ].join(LF) + LF);
  const combining = 'e' + String.fromCodePoint(0x0301) + ' n' + String.fromCodePoint(0x0303) + ' a' + String.fromCodePoint(0x0308) + ' A' + String.fromCodePoint(0x030a);
  const precomposed = String.fromCodePoint(0x00e9, 0x00f1, 0x00e4, 0x00c5, 0x212b);
  addEdge('nfc_kimi.txt', [
    'NFC: ' + precomposed + ' / NFD: ' + combining,
    'ligatures: ﬁ ﬂ ǅ ǆ',
    'hangul: 한글 vs ' + String.fromCodePoint(0x1112, 0x1161, 0x11ab, 0x1100, 0x1173, 0x11af),
    'greek: ' + String.fromCodePoint(0x03ac) + ' vs α' + String.fromCodePoint(0x0301),
  ].join(LF) + LF);
  addEdge('special_tokens.txt', [
    '<｜begin▁of▁sentence｜> <｜end▁of▁sentence｜> <｜▁pad▁｜> <｜place▁holder▁no▁0｜>',
    '<|endoftext|> <|im_start|> <|im_end|> <|object_ref_start|>',
    '<pad> <eos> <bos> <unk> <mask> [multimodal]',
    'partials: <｜begin▁of▁sentence｜ <|endoftext| <pa [multimoda',
    'embedded: pre<|im_start|>post pre<pad>post',
  ].join(LF) + LF);
  addEdge('whitespace.txt', [' ', '  ', '   ', TAB, TAB + TAB, '', ' ', ''].join(LF));
  addEdge('invalid_single.txt', Buffer.concat([Buffer.from('abc '), Buffer.from([0xff]), Buffer.from(' def' + LF)]));
  addEdge('invalid_truncated.txt', Buffer.concat([Buffer.from('abc '), Buffer.from([0xe2, 0x82]), Buffer.from(' def' + LF)]));
  addEdge('nul_at_8191.txt', Buffer.concat([Buffer.alloc(8191, 0x61), Buffer.from([0]), Buffer.from('tail' + LF)]));
  addEdge('nul_at_8192.txt', Buffer.concat([Buffer.alloc(8192, 0x61), Buffer.from([0]), Buffer.from('tail' + LF)]));

  const blocks = [
    'fn main() {' + LF + '    let x = "hello 世界 🚀";' + LF + '    println!("{}", x);' + LF + '}' + LF,
    'function add(a, b) { return a + b; } // comment ✅' + LF,
    '# Markdown 标题' + LF + LF + '- item 1' + LF + '- item 2' + LF + LF + '```rust' + LF + 'let v: Vec<u8> = vec![];' + LF + '```' + LF,
    'def f(x):' + LF + '    return x * 2' + LF,
    TAB + TAB + '  multiple   spaces' + TAB + 'and' + TAB + 'tabs' + LF,
    'special: <｜begin▁of▁sentence｜> <|endoftext|> <pad> [multimodal]' + LF,
    'combining: e' + String.fromCodePoint(0x0301) + ' n' + String.fromCodePoint(0x0303) + ' Å Å 한글' + LF,
    'emoji: 👨‍👩‍👧‍👦 🇨🇳 👍🏽 👩🏽‍💻 1️⃣' + LF,
  ].join('');
  const bigParts = [];
  let bigBytes = 0;
  while (bigBytes < 1024 * 1024) {
    bigParts.push(blocks);
    bigBytes += Buffer.byteLength(blocks);
  }
  addEdge('long_1m.txt', bigParts.join(''));
  addEdge('long_line.txt', 'the quick brown fox jumps over the lazy dog '.repeat(4096));

  // Repository source corpus: all files under src, web/src and docs, plus a
  // few representative root/web config files that exist.
  const realRels = new Set();
  for (const dir of ['src', 'web/src', 'docs']) {
    const abs = path.join(root, dir);
    if (!fs.existsSync(abs)) continue;
    for (const rel of walkFiles(abs)) realRels.add(dir + '/' + rel);
  }
  const extras = [
    'Cargo.toml', 'Cargo.lock', 'justfile', 'README.md',
    'web/package.json', 'web/pnpm-lock.yaml', 'web/vite.config.ts',
    'web/tsconfig.json', 'web/index.html', 'web/svelte.config.js',
  ];
  const realExtras = [];
  for (const rel of extras) {
    if (!fs.existsSync(path.join(root, rel))) continue;
    realExtras.push(rel);
    realRels.add(rel);
  }
  for (const rel of [...realRels].sort()) {
    const host = path.join(root, rel);
    files.push({
      id: 'real/' + rel,
      kind: 'real',
      rel,
      host,
      guest: '/repo/' + rel,
      data: fs.readFileSync(host),
    });
  }

  return { files, realExtras };
}

// Creates the CLI scenario trees. Candidates are the files the CLI should see
// after .gitignore/.git/exclude filtering (binary detection is left to the CLI).
export function buildCliFixtures({ workDir }) {
  const gitrepo = path.join(workDir, 'gitrepo');
  writeText(path.join(gitrepo, '.gitignore'), ['ignored.go', 'secret/', '*.log', '!keep.log'].join(LF) + LF);
  writeText(path.join(gitrepo, '.ignore'), 'keep.go' + LF);
  writeText(path.join(gitrepo, '.hidden.go'), 'package hidden' + LF);
  writeText(path.join(gitrepo, 'keep.go'), 'package keep' + LF);
  writeText(path.join(gitrepo, 'ignored.go'), 'package ignored' + LF);
  writeText(path.join(gitrepo, 'debug.log'), 'debug log' + LF);
  writeText(path.join(gitrepo, 'keep.log'), 'keep log' + LF);
  writeText(path.join(gitrepo, 'secret/hidden.go'), 'package hidden' + LF);
  writeText(path.join(gitrepo, 'build/a.go'), 'package build' + LF);
  writeText(path.join(gitrepo, 'sub/.gitignore'), ['*.md', '!keep.md'].join(LF) + LF);
  writeText(path.join(gitrepo, 'sub/drop.md'), '# drop' + LF);
  writeText(path.join(gitrepo, 'sub/keep.md'), '# keep' + LF);
  writeBytes(path.join(gitrepo, 'bin.dat'), Buffer.from([0x00, 0x01, 0x02, 0x62, 0x69, 0x6e]));
  writeText(path.join(gitrepo, '.git/config'), ['[core]', 'repositoryformatversion = 0'].join(LF) + LF);
  writeText(path.join(gitrepo, '.git/info/exclude'), 'keep.go' + LF);

  const defaultCandidates = [
    '.gitignore', '.ignore', '.hidden.go', 'build/a.go', 'keep.go', 'keep.log',
    'sub/.gitignore', 'sub/keep.md', 'bin.dat',
  ];
  const allExceptGit = [
    '.gitignore', '.ignore', '.hidden.go', 'build/a.go', 'keep.go', 'keep.log',
    'ignored.go', 'debug.log', 'secret/hidden.go', 'sub/.gitignore',
    'sub/drop.md', 'sub/keep.md', 'bin.dat',
  ];

  const parentim = path.join(workDir, 'parentim');
  writeText(path.join(parentim, '.gitignore'), 'child/ignored.go' + LF);
  writeText(path.join(parentim, 'child/ignored.go'), 'package ignored' + LF);
  writeText(path.join(parentim, 'child/keep.go'), 'package keep' + LF);

  const unreadable = path.join(workDir, 'unreadable');
  writeText(path.join(unreadable, 'readable.go'), 'package readable' + LF);
  writeText(path.join(unreadable, 'locked.go'), 'package locked' + LF);

  const maxBytes = 32 * 1024 * 1024;
  const limit = path.join(workDir, 'limit');
  writeText(path.join(limit, 'small.go'), 'package main' + LF);
  const overFd = fs.openSync(path.join(limit, 'over.txt'), 'w');
  fs.ftruncateSync(overFd, maxBytes + 1);
  fs.closeSync(overFd);
  const atPath = path.join(limit, 'at_32mib.bin');
  const atFd = fs.openSync(atPath, 'w');
  fs.writeSync(atFd, Buffer.from('abc' + String.fromCharCode(0) + 'def'), 0, 7, 0);
  fs.ftruncateSync(atFd, maxBytes);
  fs.closeSync(atFd);

  // Exactly 32 MiB of text, to prove the limit is strictly greater-than.
  const limittext = path.join(workDir, 'limittext');
  ensureDir(limittext);
  const textFd = fs.openSync(path.join(limittext, 'at_32mib_text.txt'), 'w');
  const chunk = Buffer.alloc(1024 * 1024, 0x61);
  for (let index = 0; index < 32; index += 1) fs.writeSync(textFd, chunk);
  fs.closeSync(textFd);

  const paths = path.join(workDir, 'paths');
  writeText(path.join(paths, 'path with space', '子 目录', '中文.go'), 'package main' + LF);

  return {
    gitrepo: {
      dir: gitrepo,
      defaultCandidates,
      allExceptGit,
      includeGitExtra: ['.git/config', '.git/info/exclude'],
      excludedByBuild: ['build/a.go'],
      excludedBySub: ['sub/.gitignore', 'sub/keep.md'],
    },
    parentim: { dir: parentim, guest: '/work/child', candidates: ['child/ignored.go', 'child/keep.go'] },
    unreadable: { dir: unreadable, locked: path.join(unreadable, 'locked.go') },
    limit: { dir: limit },
    limittext: { dir: limittext },
    paths: { dir: paths, rel: 'path with space/子 目录/中文.go', guest: '/work/path with space/子 目录/中文.go' },
  };
}
