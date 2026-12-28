import { LANGUAGE_HEAD_BYTES } from "./config";
import { readHead } from "./fileio";
import type { TreeNode } from "./tree";
import type { TkocWasm } from "./wasm";

/**
 * Language detection through the core's own tkoc_language, so the filter
 * panel cannot drift from what count_file reports.
 *
 * The first 1 KiB of every file is passed along: the core needs it for
 * shebangs and for extensions that are shared by several languages
 * (`.m` is Objective-C or MATLAB depending on the content).
 */

const LANES = 24;

export interface LanguageProgress {
  done: number;
  total: number;
}

export async function detectLanguages(
  wasm: TkocWasm,
  files: TreeNode[],
  onProgress?: (progress: LanguageProgress) => void,
  isStale?: () => boolean
): Promise<void> {
  const pending = files.filter((node) => node.language === null);
  const total = pending.length;
  let next = 0;
  let done = 0;
  onProgress?.({ done: 0, total });

  const lane = async (): Promise<void> => {
    while (next < total) {
      if (isStale?.()) return;
      const node = pending[next++];
      node.language = await detectOne(wasm, node);
      done++;
      if (done % 25 === 0 || done === total) onProgress?.({ done, total });
    }
  };

  const lanes = Array.from({ length: Math.max(1, Math.min(LANES, total)) }, lane);
  await Promise.all(lanes);
}

async function detectOne(wasm: TkocWasm, node: TreeNode): Promise<string> {
  try {
    const head = await readHead(node, LANGUAGE_HEAD_BYTES);
    return wasm.language(node.path, head) || "Other";
  } catch {
    // Unreadable or rejected by the core: the file shows up as Other and the
    // counting run reports the real failure.
    return "Other";
  }
}
