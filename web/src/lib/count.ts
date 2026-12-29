import type { FileOutcome, TokenizerRound } from "./aggregate";
import { MAX_FILE_BYTES } from "./config";
import { errorText } from "./errors";
import { getFile } from "./fileio";
import type { TreeNode } from "./tree";
import { CancelledError, type WorkerPool } from "./workerPool";

/**
 * One tokenizer round over the selected files. Files are read here, on the
 * main thread, right before they are handed to a worker, and at most one
 * file per worker is in flight, so memory use does not grow with the tree.
 */

export interface RoundProgress {
  done: number;
  total: number;
  tokens: number;
  bytes: number;
}

export interface CountRoundOptions {
  pool: WorkerPool;
  name: string;
  files: TreeNode[];
  isCancelled: () => boolean;
  onProgress?: (progress: RoundProgress) => void;
  onFileResult?: (node: TreeNode, outcome: FileOutcome) => void;
}

export interface RoundResult extends TokenizerRound {
  failures: string[];
}

export async function countRound(options: CountRoundOptions): Promise<RoundResult> {
  const { pool, name, files, isCancelled, onProgress, onFileResult } = options;
  const outcomes = new Map<string, FileOutcome>();
  const failures: string[] = [];
  const total = files.length;
  let next = 0;
  let done = 0;
  let tokens = 0;
  let bytes = 0;

  const lane = async (): Promise<void> => {
    for (;;) {
      if (isCancelled()) return;
      const index = next++;
      if (index >= total) return;
      const node = files[index];
      const outcome = await countFile(pool, node);
      if (outcome.kind === "counted") {
        tokens += outcome.tokens;
        bytes += outcome.bytes;
      } else if (outcome.kind === "error") {
        failures.push(`${node.path}: ${outcome.message}`);
      }
      // Node ids are unique across roots; a root-relative path is not.
      outcomes.set(String(node.id), outcome);
      onFileResult?.(node, outcome);
      done++;
      onProgress?.({ done, total, tokens, bytes });
    }
  };

  const lanes = Array.from({ length: Math.max(1, Math.min(pool.size, total)) }, lane);
  await Promise.all(lanes);
  if (isCancelled()) throw new CancelledError();
  return { name, outcomes, failures };
}

export async function countFile(pool: WorkerPool, node: TreeNode): Promise<FileOutcome> {
  let file: File | null;
  try {
    file = await getFile(node);
  } catch (err) {
    return { kind: "error", message: `读取失败：${errorText(err)}` };
  }
  if (!file) return { kind: "error", message: "文件不可用" };
  if (file.size > MAX_FILE_BYTES) return { kind: "oversize", bytes: file.size };

  let buffer: ArrayBuffer;
  try {
    buffer = await file.arrayBuffer();
  } catch (err) {
    return { kind: "error", message: `读取失败：${errorText(err)}` };
  }

  try {
    const result = await pool.count(node.path, buffer);
    if (result.binary) return { kind: "binary" };
    return {
      kind: "counted",
      language: result.language || "Other",
      bytes: typeof result.bytes === "number" ? result.bytes : file.size,
      tokens: result.tokens
    };
  } catch (err) {
    if (err instanceof CancelledError) throw err;
    return { kind: "error", message: errorText(err) };
  }
}
