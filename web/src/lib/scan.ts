import { errorText } from "./errors";
import { createNode, joinPath, sortChildren, type TreeNode } from "./tree";

/** Turns what the user picked into a tree of nodes holding file handles. */

export interface ScanResult {
  root: TreeNode;
  warnings: string[];
}

/** One file with its path relative to the root it will live under. */
export interface ScannedFile {
  file: File;
  path: string;
}

interface DirectoryEntries {
  values(): AsyncIterableIterator<FileSystemDirectoryHandle | FileSystemFileHandle>;
}

export async function scanDirectoryHandle(
  handle: FileSystemDirectoryHandle,
  onProgress?: (files: number) => void
): Promise<ScanResult> {
  const root = createNode("dir", handle.name || "root", "", null);
  root.rootKind = "dir";
  root.expanded = true;
  const warnings: string[] = [];
  let files = 0;

  const walk = async (dirHandle: FileSystemDirectoryHandle, dirNode: TreeNode): Promise<void> => {
    const children: TreeNode[] = [];
    try {
      const entries = dirHandle as unknown as DirectoryEntries;
      for await (const entry of entries.values()) {
        const path = joinPath(dirNode.path, entry.name);
        if (entry.kind === "directory") {
          const child = createNode("dir", entry.name, path, dirNode);
          child.handle = entry;
          children.push(child);
          await walk(entry, child);
        } else {
          const child = createNode("file", entry.name, path, dirNode);
          child.handle = entry;
          children.push(child);
          files++;
          if (files % 200 === 0) onProgress?.(files);
        }
      }
    } catch (err) {
      dirNode.note = `无法读取：${errorText(err)}`;
      warnings.push(`${dirNode.path || dirNode.name}：${errorText(err)}`);
    }
    dirNode.children = sortChildren(children);
  };

  await walk(handle, root);
  onProgress?.(files);
  return { root, warnings };
}

/**
 * Assemble a tree from files that already know their root-relative path.
 * Directories on the way are created on demand; the root gets its own
 * checkbox and fold arrow like any other directory.
 */
export function buildTree(
  rootName: string,
  scanned: ScannedFile[],
  rootKind: "dir" | "files" = "dir"
): ScanResult {
  const root = createNode("dir", rootName || "root", "", null);
  root.rootKind = rootKind;
  root.expanded = true;
  const dirs = new Map<string, TreeNode>([["", root]]);

  for (const { file, path } of scanned) {
    const parts = path.split("/").filter(Boolean);
    const name = parts.pop() ?? file.name;
    let dirPath = "";
    let parent = root;
    for (const part of parts) {
      dirPath = joinPath(dirPath, part);
      let dir = dirs.get(dirPath);
      if (!dir) {
        dir = createNode("dir", part, dirPath, parent);
        dirs.set(dirPath, dir);
        parent.children.push(dir);
      }
      parent = dir;
    }
    const node = createNode("file", name, joinPath(dirPath, name), parent);
    node.file = file;
    node.size = file.size;
    parent.children.push(node);
  }

  const sortRecursively = (node: TreeNode): void => {
    node.children = sortChildren(node.children);
    for (const child of node.children) sortRecursively(child);
  };
  sortRecursively(root);
  return { root, warnings: [] };
}

/** Flat files (a multiple selection, or files dropped without a folder). */
export function scanFiles(
  files: File[],
  rootName = "未归类",
  rootKind: "dir" | "files" = "files"
): ScanResult {
  return buildTree(
    rootName,
    files.map((file) => ({ file, path: file.name })),
    rootKind
  );
}

/**
 * Files from an <input> or a drag fallback: each top-level directory from
 * webkitRelativePath becomes its own root; files without a path land in the
 * shared “未归类” root.
 */
export function scanFileList(files: File[]): ScanResult[] {
  const groups = new Map<string, ScannedFile[]>();
  const flat: ScannedFile[] = [];
  for (const file of files) {
    const raw = (file as File & { webkitRelativePath?: string }).webkitRelativePath ?? "";
    const parts = raw.split("/").filter(Boolean);
    if (parts.length > 1) {
      const top = parts[0];
      const entries = groups.get(top) ?? [];
      entries.push({ file, path: parts.slice(1).join("/") });
      groups.set(top, entries);
    } else {
      flat.push({ file, path: file.name });
    }
  }
  const results: ScanResult[] = [];
  for (const [top, entries] of groups) results.push(buildTree(top, entries, "dir"));
  if (flat.length > 0) results.push(buildTree("未归类", flat, "files"));
  return results;
}
