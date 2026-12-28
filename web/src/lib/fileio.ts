import type { TreeNode } from "./tree";

/** Reading file nodes; every call goes back to disk (nothing is cached). */

export function isFileHandle(handle: FileSystemHandle): handle is FileSystemFileHandle {
  return handle.kind === "file";
}

export async function getFile(node: TreeNode): Promise<File | null> {
  if (node.handle) {
    if (!isFileHandle(node.handle)) return null;
    return node.handle.getFile();
  }
  return node.file;
}

export async function readHead(node: TreeNode, bytes: number): Promise<Uint8Array> {
  const file = await getFile(node);
  if (!file) throw new Error("文件不可用");
  return new Uint8Array(await file.slice(0, bytes).arrayBuffer());
}

/** Text of a small file; returns null when it is missing, too large or unreadable. */
export async function readSmallText(node: TreeNode, maxBytes: number): Promise<string | null> {
  try {
    const file = await getFile(node);
    if (!file || file.size > maxBytes) return null;
    return await file.text();
  } catch {
    return null;
  }
}
