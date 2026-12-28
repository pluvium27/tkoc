/** Per-file outcomes of one tokenizer round, and their reduction to the result table. */

export type FileOutcome =
  | { kind: "counted"; language: string; bytes: number; tokens: number }
  | { kind: "binary" }
  | { kind: "oversize"; bytes: number }
  | { kind: "error"; message: string };

export interface TokenizerRound {
  name: string;
  /** Keyed by the unique TreeNode id (multi-root trees can share relative paths). */
  outcomes: Map<string, FileOutcome>;
}

export interface ResultRow {
  language: string;
  files: number;
  /** One entry per tokenizer, in `tokenizers` order. */
  tokens: number[];
}

export interface CountSummary {
  tokenizers: string[];
  rows: ResultRow[];
  sum: { files: number; tokens: number[] };
  textFiles: number;
  ignored: { total: number; binary: number; oversize: number; failed: number };
  warnings: string[];
}

interface PathState {
  language: string | null;
  tokens: (number | null)[];
  binary: boolean;
  oversize: boolean;
  failed: boolean;
}

/**
 * Reduce rounds to a per-language table. A file is a text file when any
 * round counted it; otherwise it is ignored as binary, oversize or failed
 * (in that order of preference). Languages are sorted by the first
 * tokenizer's token total, then by name.
 */
export function aggregate(rounds: TokenizerRound[], warnings: string[] = []): CountSummary {
  const tokenizers = rounds.map((round) => round.name);
  const paths = new Map<string, PathState>();

  rounds.forEach((round, index) => {
    for (const [path, outcome] of round.outcomes) {
      let state = paths.get(path);
      if (!state) {
        state = {
          language: null,
          tokens: tokenizers.map(() => null),
          binary: false,
          oversize: false,
          failed: false
        };
        paths.set(path, state);
      }
      switch (outcome.kind) {
        case "counted":
          state.language ??= outcome.language || "Other";
          state.tokens[index] = outcome.tokens;
          break;
        case "binary":
          state.binary = true;
          break;
        case "oversize":
          state.oversize = true;
          break;
        case "error":
          state.failed = true;
          break;
      }
    }
  });

  const byLanguage = new Map<string, ResultRow>();
  const missed = tokenizers.map(() => 0);
  const sum = { files: 0, tokens: tokenizers.map(() => 0) };
  const ignored = { total: 0, binary: 0, oversize: 0, failed: 0 };

  for (const state of paths.values()) {
    if (state.language !== null) {
      let row = byLanguage.get(state.language);
      if (!row) {
        row = { language: state.language, files: 0, tokens: tokenizers.map(() => 0) };
        byLanguage.set(state.language, row);
      }
      row.files++;
      sum.files++;
      state.tokens.forEach((tokens, index) => {
        if (tokens === null) {
          missed[index]++;
        } else {
          row.tokens[index] += tokens;
          sum.tokens[index] += tokens;
        }
      });
    } else if (state.binary) {
      ignored.binary++;
    } else if (state.oversize) {
      ignored.oversize++;
    } else {
      ignored.failed++;
    }
  }
  ignored.total = ignored.binary + ignored.oversize + ignored.failed;

  const rows = [...byLanguage.values()].sort(
    (a, b) => (b.tokens[0] ?? 0) - (a.tokens[0] ?? 0) || a.language.localeCompare(b.language)
  );

  const allWarnings = [...warnings];
  missed.forEach((count, index) => {
    if (count > 0) allWarnings.push(`${tokenizers[index]}：${count} 个文件计数失败，未计入该列`);
  });

  return { tokenizers, rows, sum, textFiles: sum.files, ignored, warnings: allWarnings };
}
