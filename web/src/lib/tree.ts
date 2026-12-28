/**
 * File tree model: plain nodes (never proxied by Svelte) plus the pure
 * helpers the UI needs: tri-state check boxes, collapse, and a flattened
 * list of the rows that are currently visible.
 */

export type NodeKind = "dir" | "file";
export type CheckState = "none" | "some" | "all";

export interface TreeNode {
  id: number;
  name: string;
  /** Path relative to the selection root, "/"-separated; "" for the root itself. */
  path: string;
  kind: NodeKind;
  parent: TreeNode | null;
  /** Directories only; empty until scanned. */
  children: TreeNode[];
  expanded: boolean;
  /** Files: own state. Directories: only meaningful while they have no children. */
  checked: boolean;
  /** Directories: how many children rows are rendered (see PAGE_SIZE). */
  page: number;
  handle: FileSystemHandle | null;
  file: File | null;
  size: number | null;
  /** Detected language; null until detected. */
  language: string | null;
  /** Per-node remark, e.g. a directory that could not be read. */
  note: string;
  /** Raw name before a duplicate (root or file) got a “ (2)” display suffix. */
  originalName?: string;
  /** Roots only: whether the root is a directory (`dir`) or the flat-file bucket (`files`). */
  rootKind?: "dir" | "files";
  cacheEpoch: number;
  cacheState: CheckState;
}

/** Children rendered per directory before a “show more” row appears. */
export const PAGE_SIZE = 300;
/** Hard cap on rendered rows, so a huge expanded tree cannot stall the page. */
export const MAX_ROWS = 2000;

let nextId = 1;
let epoch = 1;

/** Forget cached directory states after any check change. */
export function invalidateTree(): void {
  epoch++;
}

export function joinPath(parentPath: string, name: string): string {
  return parentPath ? `${parentPath}/${name}` : name;
}

/** Make `name` unique among `used` by appending " (2)", " (3)", … */
export function uniqueName(name: string, used: ReadonlySet<string>): string {
  if (!used.has(name)) return name;
  const match = /^(.*) \((\d+)\)$/.exec(name);
  const base = match ? match[1] : name;
  let n = match ? Number(match[2]) + 1 : 2;
  while (used.has(`${base} (${n})`)) n++;
  return `${base} (${n})`;
}

export function createNode(
  kind: NodeKind,
  name: string,
  path: string,
  parent: TreeNode | null
): TreeNode {
  return {
    id: nextId++,
    name,
    path,
    kind,
    parent,
    children: [],
    expanded: false,
    checked: true,
    page: PAGE_SIZE,
    handle: null,
    file: null,
    size: null,
    language: null,
    note: "",
    cacheEpoch: 0,
    cacheState: "none"
  };
}

export function sortChildren(children: TreeNode[]): TreeNode[] {
  return children.sort((a, b) => {
    if (a.kind !== b.kind) return a.kind === "dir" ? -1 : 1;
    return a.name.localeCompare(b.name);
  });
}

export function setSubtreeChecked(node: TreeNode, checked: boolean): void {
  node.checked = checked;
  for (const child of node.children) setSubtreeChecked(child, checked);
}

/** Tri-state of a node: files report their own flag, directories aggregate. */
export function checkState(node: TreeNode): CheckState {
  if (node.kind === "file") return node.checked ? "all" : "none";
  if (node.cacheEpoch === epoch) return node.cacheState;
  let state: CheckState;
  if (node.children.length === 0) {
    state = node.checked ? "all" : "none";
  } else {
    let all = true;
    let none = true;
    for (const child of node.children) {
      const childState = checkState(child);
      if (childState !== "all") all = false;
      if (childState !== "none") none = false;
    }
    state = all ? "all" : none ? "none" : "some";
  }
  node.cacheEpoch = epoch;
  node.cacheState = state;
  return state;
}

type TreeTarget = TreeNode | TreeNode[];

function rootsOf(target: TreeTarget): TreeNode[] {
  return Array.isArray(target) ? target : [target];
}

export function forEachFile(target: TreeTarget, visit: (file: TreeNode) => void): void {
  for (const node of rootsOf(target)) {
    if (node.kind === "file") {
      visit(node);
      continue;
    }
    for (const child of node.children) forEachFile(child, visit);
  }
}

export function collectCheckedFiles(target: TreeTarget): TreeNode[] {
  const files: TreeNode[] = [];
  const walk = (node: TreeNode): void => {
    if (node.kind === "file") {
      if (node.checked) files.push(node);
      return;
    }
    for (const child of node.children) walk(child);
  };
  for (const root of rootsOf(target)) walk(root);
  return files;
}

export function countFiles(target: TreeTarget): number {
  let total = 0;
  forEachFile(target, () => total++);
  return total;
}

export interface TreeRow {
  /** Stable key for keyed rendering. */
  key: string;
  node: TreeNode;
  depth: number;
  state: CheckState;
  /** > 0 on a “show more” row: how many children of `node` are still hidden. */
  more: number;
}

/** Rows for the visible part of the tree (collapsed subtrees are skipped). */
export function flattenVisible(target: TreeTarget): TreeRow[] {
  const rows: TreeRow[] = [];
  const walk = (node: TreeNode, depth: number): void => {
    if (rows.length >= MAX_ROWS) return;
    rows.push({ key: `n${node.id}`, node, depth, state: checkState(node), more: 0 });
    if (node.kind !== "dir" || !node.expanded) return;
    const shown = node.children.slice(0, node.page);
    for (const child of shown) walk(child, depth + 1);
    const hidden = node.children.length - shown.length;
    if (hidden > 0 && rows.length < MAX_ROWS) {
      rows.push({ key: `m${node.id}`, node, depth: depth + 1, state: "none", more: hidden });
    }
  };
  for (const root of rootsOf(target)) walk(root, 0);
  return rows;
}
