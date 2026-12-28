import { errorText } from "./errors";
import { buildTree, scanFileList, scanFiles, type ScanResult, type ScannedFile } from "./scan";
import { joinPath } from "./tree";

/** Drag & drop reading through the entries API, with depth/size guards. */

export const MAX_DROP_FILES = 10000;
export const MAX_DROP_DEPTH = 32;

export interface DropScanOutcome {
  roots: ScanResult[];
  warnings: string[];
}

interface DropState {
  files: number;
  truncated: boolean;
}

interface WalkContext {
  files: ScannedFile[];
  warnings: string[];
  state: DropState;
  report: () => void;
}

/**
 * Read a drop synchronously up to the point where the items are captured:
 * DataTransfer items are only valid during the drop event, so every entry is
 * taken before the first await. Directories become one root each; plain files
 * are merged into the shared “未归类” root by FileStore.
 */
export async function scanDroppedTransfer(
  transfer: DataTransfer,
  onProgress?: (files: number) => void
): Promise<DropScanOutcome> {
  const warnings: string[] = [];
  const items = transfer.items ? Array.from(transfer.items) : [];
  const directories: FileSystemDirectoryEntry[] = [];
  const fileTasks: Promise<File | null>[] = [];
  const looseFiles: File[] = [];
  let entryCount = 0;

  for (const item of items) {
    if (item.kind !== "file") continue;
    let entry: FileSystemEntry | null = null;
    try {
      entry = typeof item.webkitGetAsEntry === "function" ? item.webkitGetAsEntry() : null;
    } catch {
      entry = null;
    }
    if (entry?.isDirectory) {
      directories.push(entry as FileSystemDirectoryEntry);
      entryCount++;
      continue;
    }
    if (entry?.isFile) {
      entryCount++;
      fileTasks.push(
        fileFromEntry(entry as FileSystemFileEntry).catch((err: unknown) => {
          warnings.push(`无法读取文件 ${entry?.name ?? ""}：${errorText(err)}`);
          return null;
        })
      );
      continue;
    }
    const file = typeof item.getAsFile === "function" ? item.getAsFile() : null;
    if (file) looseFiles.push(file);
  }

  // No entries API (or it returned nothing): fall back to DataTransfer.files.
  if (entryCount === 0) {
    const fallback = Array.from(transfer.files ?? []);
    const files = fallback.length > 0 ? fallback : looseFiles;
    if (files.length === 0) return { roots: [], warnings: [] };
    const roots = scanFileList(files);
    onProgress?.(files.length);
    return { roots, warnings: [] };
  }

  const state: DropState = { files: 0, truncated: false };
  let reported = 0;
  const report = (): void => {
    if (state.files - reported >= 100) {
      reported = state.files;
      onProgress?.(state.files);
    }
  };
  const roots: ScanResult[] = [];

  for (const directory of directories) {
    const scanned: ScannedFile[] = [];
    const rootWarnings: string[] = [];
    await walkDirectory(directory, "", 0, { files: scanned, warnings: rootWarnings, state, report });
    const result = buildTree(directory.name || "root", scanned, "dir");
    result.warnings = rootWarnings;
    roots.push(result);
  }

  const resolved = await Promise.all(fileTasks);
  const files: File[] = [...looseFiles];
  for (const file of resolved) if (file) files.push(file);
  const remaining = Math.max(0, MAX_DROP_FILES - state.files);
  const bucketFiles = files.slice(0, remaining);
  if (files.length > remaining) state.truncated = true;
  if (bucketFiles.length > 0) {
    roots.push(scanFiles(bucketFiles));
    state.files += bucketFiles.length;
  }
  if (state.truncated) {
    warnings.push(`拖入的文件超过 ${MAX_DROP_FILES} 个，其余已忽略`);
  }
  onProgress?.(state.files);
  return { roots, warnings };
}

function fileFromEntry(entry: FileSystemFileEntry): Promise<File> {
  return new Promise((resolve, reject) => entry.file(resolve, reject));
}

function readAllEntries(directory: FileSystemDirectoryEntry): Promise<FileSystemEntry[]> {
  return new Promise((resolve, reject) => {
    const reader = directory.createReader();
    const all: FileSystemEntry[] = [];
    const next = (): void => {
      reader.readEntries((entries) => {
        if (entries.length === 0) {
          resolve(all);
          return;
        }
        all.push(...entries);
        next();
      }, reject);
    };
    next();
  });
}

async function walkDirectory(
  directory: FileSystemDirectoryEntry,
  prefix: string,
  depth: number,
  ctx: WalkContext
): Promise<void> {
  if (ctx.state.files >= MAX_DROP_FILES) {
    ctx.state.truncated = true;
    return;
  }
  if (depth > MAX_DROP_DEPTH) {
    ctx.warnings.push(`目录层级过深，已跳过：${prefix || directory.name}`);
    return;
  }
  let entries: FileSystemEntry[];
  try {
    entries = await readAllEntries(directory);
  } catch (err) {
    ctx.warnings.push(`无法读取目录 ${prefix || directory.name}：${errorText(err)}`);
    return;
  }
  for (const entry of entries) {
    if (ctx.state.files >= MAX_DROP_FILES) {
      ctx.state.truncated = true;
      return;
    }
    const path = joinPath(prefix, entry.name);
    if (entry.isDirectory) {
      await walkDirectory(entry as FileSystemDirectoryEntry, path, depth + 1, ctx);
      continue;
    }
    if (!entry.isFile) continue;
    try {
      const file = await fileFromEntry(entry as FileSystemFileEntry);
      ctx.files.push({ file, path });
      ctx.state.files++;
      ctx.report();
    } catch (err) {
      ctx.warnings.push(`无法读取文件 ${path}：${errorText(err)}`);
    }
  }
}
