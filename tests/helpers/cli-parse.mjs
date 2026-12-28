const LF = String.fromCharCode(10);

function parseIntStrict(text, what) {
  if (typeof text !== 'string' || text.length === 0) throw new Error('missing integer for ' + what);
  for (const ch of text) {
    if (ch < '0' || ch > '9') throw new Error('not an integer for ' + what + ': ' + JSON.stringify(text));
  }
  return parseInt(text, 10);
}

export function parseFilesLine(line) {
  if (!line.startsWith('Files: ')) throw new Error('bad Files line: ' + line);
  const rest = line.slice('Files: '.length);
  const marker = ' ignored (';
  const at = rest.indexOf(marker);
  if (at < 0) throw new Error('bad Files line: ' + line);
  const left = rest.slice(0, at);
  const right = rest.slice(at + marker.length);
  if (!right.endsWith(')')) throw new Error('bad Files line: ' + line);
  const leftParts = left.split(', ');
  if (leftParts.length !== 2 || !leftParts[0].endsWith(' text')) {
    throw new Error('bad Files line: ' + line);
  }
  const textFiles = parseIntStrict(leftParts[0].slice(0, -' text'.length), 'text files');
  const ignored = parseIntStrict(leftParts[1], 'ignored files');
  const reasons = {};
  for (const part of right.slice(0, -1).split(', ')) {
    const idx = part.indexOf(': ');
    if (idx < 0) throw new Error('bad ignored reason: ' + part);
    reasons[part.slice(0, idx)] = parseIntStrict(part.slice(idx + 2), part);
  }
  const ignoredDetails = {
    binary: reasons['binary'] ?? 0,
    tooLarge: reasons['too large'] ?? 0,
    readFailed: reasons['read failed'] ?? 0,
    scanErrors: reasons['scan errors'] ?? 0,
  };
  const reasonTotal = ignoredDetails.binary + ignoredDetails.tooLarge + ignoredDetails.readFailed + ignoredDetails.scanErrors;
  if (reasonTotal !== ignored) throw new Error('ignored reasons do not add up: ' + line);
  return { textFiles, ignored, ignoredDetails };
}

export function parseTokensLine(line) {
  if (!line.startsWith('Tokens: ')) throw new Error('bad Tokens line: ' + line);
  const rest = line.slice('Tokens: '.length);
  if (rest === '(none)') return { names: [], totals: [] };
  const names = [];
  const totals = [];
  for (const part of rest.split(', ')) {
    const idx = part.lastIndexOf(' ');
    if (idx <= 0) throw new Error('bad Tokens part: ' + JSON.stringify(part));
    names.push(part.slice(0, idx));
    totals.push(parseIntStrict(part.slice(idx + 1), 'token total'));
  }
  return { names, totals };
}

function parseHeaderCells(cells) {
  if (cells.length < 3) throw new Error('header has too few columns');
  if (cells[0] !== 'Language' || cells[1] !== 'files') {
    throw new Error('unexpected header: ' + JSON.stringify(cells));
  }
  const names = [];
  for (const cell of cells.slice(2)) {
    if (!cell.startsWith('tokens(') || !cell.endsWith(')')) {
      throw new Error('bad token column header: ' + JSON.stringify(cell));
    }
    names.push(cell.slice('tokens('.length, -1));
  }
  return names;
}

function finishReport({ format, files, tokens, names, rows, sum }) {
  if (tokens.names.length !== names.length) {
    throw new Error(format + ': Tokens line has ' + tokens.names.length + ' names, header has ' + names.length);
  }
  for (let index = 0; index < names.length; index += 1) {
    if (tokens.names[index] !== names[index]) {
      throw new Error(format + ': Tokens line order differs from header');
    }
  }
  if (sum.files !== files.textFiles) {
    throw new Error(format + ': SUM files ' + sum.files + ' differs from ' + files.textFiles);
  }
  if (sum.tokens.length !== names.length) throw new Error(format + ': bad SUM token count');
  for (let index = 0; index < names.length; index += 1) {
    if (sum.tokens[index] !== tokens.totals[index]) {
      throw new Error(format + ': SUM tokens differ from Tokens line');
    }
  }
  for (const row of rows) {
    if (row.tokens.length !== names.length) throw new Error(format + ': bad row token count');
  }
  return {
    format,
    textFiles: files.textFiles,
    ignored: files.ignored,
    ignoredDetails: files.ignoredDetails,
    tokenizerNames: names,
    rows,
    sum,
    tokenTotals: tokens.totals,
  };
}

export function parseCloc(text) {
  const lines = text.split(LF);
  while (lines.length > 0 && lines[lines.length - 1] === '') lines.pop();
  if (lines.length < 5) throw new Error('cloc output is too short');
  const files = parseFilesLine(lines[0]);
  const tokens = parseTokensLine(lines[1]);
  if (lines[2] !== '') throw new Error('cloc: expected a blank line before the table');
  const headerCells = lines[3].trim().split('  ').map((cell) => cell.trim()).filter((cell) => cell.length > 0);
  const names = parseHeaderCells(headerCells);
  const separator = lines[4];
  if (!separator || separator[0] !== '-') throw new Error('cloc: bad separator line');
  for (const ch of separator) {
    if (ch !== '-') throw new Error('cloc: separator line is not a dash run');
  }
  const numericColumns = 1 + names.length;
  const rows = [];
  let sum = null;
  for (const line of lines.slice(5)) {
    if (line.trim() === '') continue;
    const parts = line.trim().split(' ').filter((part) => part.length > 0);
    if (parts.length < numericColumns + 1) throw new Error('cloc: row has too few columns: ' + line);
    const numericParts = parts.slice(-numericColumns);
    const numbers = numericParts.map((part, index) => parseIntStrict(part, 'cloc column ' + index));
    const language = parts.slice(0, -numericColumns).join(' ');
    if (language === '') throw new Error('cloc: empty language: ' + line);
    const row = { language, files: numbers[0], tokens: numbers.slice(1) };
    if (language === 'SUM') sum = { files: row.files, tokens: row.tokens };
    else rows.push(row);
  }
  if (!sum) throw new Error('cloc: missing SUM row');
  return finishReport({ format: 'cloc', files, tokens, names, rows, sum });
}

function pipeCells(line) {
  const trimmed = line.trim();
  if (!trimmed.startsWith('|') || !trimmed.endsWith('|')) {
    throw new Error('markdown: not a pipe row: ' + line);
  }
  return trimmed.slice(1, -1).split('|').map((cell) => cell.trim());
}

export function parseMarkdown(text) {
  const lines = text.split(LF);
  const pipeLines = lines.filter((line) => line.trim().startsWith('|'));
  const summaryLines = lines.filter((line) => line.trim() !== '' && !line.trim().startsWith('|'));
  if (summaryLines.length !== 2) throw new Error('markdown: expected two summary lines');
  const files = parseFilesLine(summaryLines[0]);
  const tokens = parseTokensLine(summaryLines[1]);
  if (pipeLines.length < 3) throw new Error('markdown: table is too short');
  const headerCells = pipeCells(pipeLines[0]);
  const separatorCells = pipeCells(pipeLines[1]);
  const names = parseHeaderCells(headerCells);
  if (separatorCells.length !== 2 + names.length) throw new Error('markdown: bad separator row');
  if (separatorCells[0] !== '---' || separatorCells[1] !== '---:') {
    throw new Error('markdown: Language/files alignment markers are unexpected');
  }
  const rows = [];
  let sum = null;
  for (const line of pipeLines.slice(2)) {
    const cells = pipeCells(line);
    if (cells.length !== 2 + names.length) throw new Error('markdown: bad row width: ' + line);
    const language = cells[0];
    const row = {
      language,
      files: parseIntStrict(cells[1], 'markdown files'),
      tokens: cells.slice(2).map((cell, index) => parseIntStrict(cell, 'markdown token column ' + index)),
    };
    if (language === 'SUM') sum = { files: row.files, tokens: row.tokens };
    else rows.push(row);
  }
  if (!sum) throw new Error('markdown: missing SUM row');
  return finishReport({ format: 'markdown', files, tokens, names, rows, sum });
}

function decodeHtml(text) {
  return text
    .split('&lt;').join('<')
    .split('&gt;').join('>')
    .split('&quot;').join('"')
    .split('&#39;').join("'")
    .split('&amp;').join('&');
}

export function parseHtml(text) {
  const paragraphs = [...text.matchAll(new RegExp('<p>(.*?)</p>', 'g'))].map((match) => decodeHtml(match[1]));
  if (paragraphs.length !== 2) throw new Error('html: expected two summary paragraphs, got ' + paragraphs.length);
  const files = parseFilesLine(paragraphs[0]);
  const tokens = parseTokensLine(paragraphs[1]);
  const rowBlocks = [...text.matchAll(new RegExp('<tr>(.*?)</tr>', 'g'))].map((match) => match[1]);
  if (rowBlocks.length < 2) throw new Error('html: table has too few rows');
  const cellRows = rowBlocks.map((block) =>
    [...block.matchAll(new RegExp('<t[dh][^>]*>(.*?)</t[dh]>', 'g'))].map((match) => decodeHtml(match[1]))
  );
  const names = parseHeaderCells(cellRows[0]);
  const rows = [];
  let sum = null;
  for (const cells of cellRows.slice(1)) {
    if (cells.length !== 2 + names.length) throw new Error('html: bad row width: ' + JSON.stringify(cells));
    const language = cells[0];
    const row = {
      language,
      files: parseIntStrict(cells[1], 'html files'),
      tokens: cells.slice(2).map((cell, index) => parseIntStrict(cell, 'html token column ' + index)),
    };
    if (language === 'SUM') sum = { files: row.files, tokens: row.tokens };
    else rows.push(row);
  }
  if (!sum) throw new Error('html: missing SUM row');
  return finishReport({ format: 'html', files, tokens, names, rows, sum });
}

export function reportInfo(report) {
  return {
    textFiles: report.textFiles,
    ignored: report.ignored,
    ignoredDetails: report.ignoredDetails,
    tokenizerNames: report.tokenizerNames,
    rows: report.rows.map((row) => ({ language: row.language, files: row.files, tokens: row.tokens.slice() })),
    sum: { files: report.sum.files, tokens: report.sum.tokens.slice() },
    tokenTotals: report.tokenTotals.slice(),
  };
}
