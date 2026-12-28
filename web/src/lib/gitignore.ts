/**
 * .gitignore matching without git (docs §6.5).
 *
 * Supported: comments, blank lines, `!` negation, trailing `/` for
 * directories, leading or middle `/` anchoring, `*`, `?`, `[...]`, `**`,
 * nested .gitignore files relative to their own directory, and
 * last-match-wins ordering. A file whose parent directory is excluded
 * stays excluded even if a later `!` pattern names the file (git's rule).
 */

export interface GitignoreRule {
  /** Path of the .gitignore file the rule came from. */
  source: string;
  line: number;
  negate: boolean;
  dirOnly: boolean;
  regex: RegExp;
}

export interface GitignoreFile {
  /** Directory holding the file, relative to the selection root ("" for the root). */
  base: string;
  rules: GitignoreRule[];
}

export interface CompiledPattern {
  negate: boolean;
  dirOnly: boolean;
  regex: RegExp;
}

const REGEX_SPECIAL = /[\\^$.|?*+()[\]{}]/;

function escapeLiteral(ch: string): string {
  return REGEX_SPECIAL.test(ch) ? `\\${ch}` : ch;
}

function escapeClassChar(ch: string): string {
  return ch === "\\" || ch === "]" || ch === "^" || ch === "[" ? `\\${ch}` : ch;
}

/** Trailing spaces are ignored unless quoted with a backslash. */
function stripTrailingSpaces(pattern: string): string {
  let end = pattern.length;
  while (end > 0 && pattern[end - 1] === " ") {
    let backslashes = 0;
    for (let i = end - 2; i >= 0 && pattern[i] === "\\"; i--) backslashes++;
    if (backslashes % 2 === 1) break;
    end--;
  }
  return pattern.slice(0, end);
}

function parseClass(pattern: string, start: number): { source: string; next: number } | null {
  const n = pattern.length;
  let i = start + 1;
  let negate = false;
  if (i < n && (pattern[i] === "!" || pattern[i] === "^")) {
    negate = true;
    i++;
  }
  let body = "";
  let closed = false;
  if (i < n && pattern[i] === "]") {
    body += "\\]";
    i++;
  }
  while (i < n) {
    const ch = pattern[i];
    if (ch === "]") {
      closed = true;
      i++;
      break;
    }
    if (ch === "\\" && i + 1 < n) {
      body += escapeClassChar(pattern[i + 1]);
      i += 2;
      continue;
    }
    body += escapeClassChar(ch);
    i++;
  }
  if (!closed) return null;
  // A bracket expression never matches a path separator.
  return { source: `[${negate ? "^/" : ""}${body}]`, next: i };
}

function patternToSource(pattern: string, anchored: boolean): string {
  const n = pattern.length;
  let source = anchored ? "^" : "^(?:.*/)?";
  let i = 0;
  while (i < n) {
    const ch = pattern[i];
    if (ch === "*") {
      let j = i;
      while (j < n && pattern[j] === "*") j++;
      const many = j - i >= 2;
      const atSegmentStart = i === 0 || pattern[i - 1] === "/";
      const followedBySlash = j < n && pattern[j] === "/";
      if (many && atSegmentStart && followedBySlash) {
        // `**/` — any number of leading directories, including none.
        source += "(?:.*/)?";
        i = j + 1;
        continue;
      }
      if (many && atSegmentStart && j === n) {
        // `**` at the end — everything below the prefix.
        source += ".*";
        i = j;
        continue;
      }
      // A single `*`, and any `**` glued to other characters, stays within one segment.
      source += "[^/]*";
      i = j;
      continue;
    }
    if (ch === "?") {
      source += "[^/]";
      i++;
      continue;
    }
    if (ch === "\\") {
      if (i + 1 < n) {
        source += escapeLiteral(pattern[i + 1]);
        i += 2;
      } else {
        source += "\\\\";
        i++;
      }
      continue;
    }
    if (ch === "[") {
      const parsed = parseClass(pattern, i);
      if (parsed) {
        source += parsed.source;
        i = parsed.next;
        continue;
      }
      source += "\\[";
      i++;
      continue;
    }
    source += escapeLiteral(ch);
    i++;
  }
  return `${source}$`;
}

/** Compile one gitignore line; null for blank lines. */
export function compilePattern(raw: string): CompiledPattern | null {
  let pattern = stripTrailingSpaces(raw);
  if (pattern === "") return null;
  let negate = false;
  if (pattern.startsWith("!")) {
    negate = true;
    pattern = pattern.slice(1);
  } else if (pattern.startsWith("\\!") || pattern.startsWith("\\#")) {
    pattern = pattern.slice(1);
  }
  if (pattern === "") return null;
  let dirOnly = false;
  if (pattern.endsWith("/")) {
    dirOnly = true;
    pattern = pattern.slice(0, -1);
  }
  if (pattern === "") return null;
  // A slash anywhere but the (already removed) end anchors the pattern to the base directory.
  const anchored = pattern.includes("/");
  if (pattern.startsWith("/")) pattern = pattern.slice(1);
  if (pattern === "") return null;
  return { negate, dirOnly, regex: new RegExp(patternToSource(pattern, anchored)) };
}

export function parseGitignore(text: string, base: string, source?: string): GitignoreFile {
  const rules: GitignoreRule[] = [];
  const body = text.startsWith("\uFEFF") ? text.slice(1) : text;
  const lines = body.split("\n");
  for (let index = 0; index < lines.length; index++) {
    let line = lines[index];
    if (line.endsWith("\r")) line = line.slice(0, -1);
    if (line === "" || line.startsWith("#")) continue;
    const compiled = compilePattern(line);
    if (!compiled) continue;
    rules.push({
      source: source ?? (base ? `${base}/.gitignore` : ".gitignore"),
      line: index + 1,
      ...compiled
    });
  }
  return { base, rules };
}

function depthOf(base: string): number {
  return base === "" ? 0 : base.split("/").length;
}

/** Applies a set of .gitignore files to paths relative to the selection root. */
export class GitignoreMatcher {
  private readonly files: GitignoreFile[];
  private readonly dirCache = new Map<string, boolean>();

  constructor(files: GitignoreFile[]) {
    // Shallower files first: a deeper .gitignore overrides a shallower one.
    this.files = [...files].sort((a, b) => depthOf(a.base) - depthOf(b.base));
  }

  get ruleCount(): number {
    return this.files.reduce((total, file) => total + file.rules.length, 0);
  }

  isIgnored(path: string, isDir: boolean): boolean {
    const segments = path.split("/");
    let prefix = "";
    for (let i = 0; i < segments.length - 1; i++) {
      prefix = prefix ? `${prefix}/${segments[i]}` : segments[i];
      if (this.dirExcluded(prefix)) return true;
    }
    return this.match(path, isDir);
  }

  private dirExcluded(dir: string): boolean {
    let excluded = this.dirCache.get(dir);
    if (excluded === undefined) {
      excluded = this.match(dir, true);
      this.dirCache.set(dir, excluded);
    }
    return excluded;
  }

  /** Last matching rule wins; the files apply only below their own directory. */
  private match(path: string, isDir: boolean): boolean {
    let last: GitignoreRule | null = null;
    for (const file of this.files) {
      let relative: string;
      if (file.base === "") {
        relative = path;
      } else if (path.startsWith(`${file.base}/`)) {
        relative = path.slice(file.base.length + 1);
      } else {
        continue;
      }
      for (const rule of file.rules) {
        if (rule.dirOnly && !isDir) continue;
        if (rule.regex.test(relative)) last = rule;
      }
    }
    return last !== null && !last.negate;
  }
}
