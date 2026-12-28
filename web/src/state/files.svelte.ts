import { assetUrl } from "../lib/config";
import { scanDroppedTransfer } from "../lib/drop";
import { errorText } from "../lib/errors";
import { readSmallText } from "../lib/fileio";
import { GitignoreMatcher, parseGitignore, type GitignoreFile } from "../lib/gitignore";
import { detectLanguages } from "../lib/languages";
import { pickDirectory, pickFiles } from "../lib/picker";
import { scanDirectoryHandle, scanFileList, scanFiles, type ScanResult } from "../lib/scan";
import {
  PAGE_SIZE,
  checkState,
  collectCheckedFiles,
  countFiles,
  invalidateTree,
  setSubtreeChecked,
  sortChildren,
  uniqueName,
  type TreeNode
} from "../lib/tree";
import { TkocWasm } from "../lib/wasm";

/**
 * The selected file trees and everything that narrows them down: check
 * marks, “排除 .git”, “.gitignore” (per root) and the language filter.
 * `effectiveFiles()` is the set a run counts.
 */

export interface LanguageItem {
  name: string;
  count: number;
  checked: boolean;
}

export interface FileStats {
  /** Files in the trees. */
  total: number;
  /** Files whose check box is on. */
  checked: number;
  /** Of those, skipped by “排除 .git”. */
  git: number;
  /** Of those, skipped by “.gitignore”. */
  gitignore: number;
  /** Of those, skipped by the language filter. */
  languages: number;
  /** Files a run will count. */
  effective: number;
}

export type LangStatus = "idle" | "wasm" | "detecting" | "ready" | "error";

const MAX_GITIGNORE_BYTES = 1024 * 1024;
const RECOMPUTE_DELAY = 120;
const CATCH_ALL_ROOT = "未归类";
const MULTI_ROOT_KEY = "tkoc-multi-root";

function readMultiRootPreference(): boolean {
  if (typeof localStorage === "undefined") return false;
  try {
    return localStorage.getItem(MULTI_ROOT_KEY) === "1";
  } catch {
    return false;
  }
}

function writeMultiRootPreference(value: boolean): void {
  try {
    localStorage.setItem(MULTI_ROOT_KEY, value ? "1" : "0");
  } catch {
    // Storage can be unavailable; the mode still applies for this page.
  }
}

function emptyStats(): FileStats {
  return { total: 0, checked: 0, git: 0, gitignore: 0, languages: 0, effective: 0 };
}

function inGitDir(path: string): boolean {
  const parts = path.split("/");
  for (let i = 0; i < parts.length - 1; i++) {
    if (parts[i] === ".git") return true;
  }
  return false;
}

class FileStore {
  /** Bumped on every tree change; components read it to re-derive rows. */
  rev = $state(0);
  /** One root per picked directory plus the shared “未归类” file bucket. */
  roots = $state.raw<TreeNode[]>([]);
  /** True while at least one root is present. */
  hasTree = $derived(this.roots.length > 0);
  /** Display name of the most recently added root (kept for tooltips). */
  rootName = $state("");
  scanning = $state(false);
  scanMessage = $state("");
  scanError = $state("");
  notes = $state.raw<string[]>([]);
  excludeGit = $state(true);
  useGitignore = $state(true);
  /**
   * Multi-root mode (off by default = single-root): new selections append to
   * the existing roots instead of replacing them. Turning it off immediately
   * keeps only the latest selection. The preference is cached locally.
   */
  multiRoot = $state(readMultiRootPreference());
  langStatus = $state<LangStatus>("idle");
  langMessage = $state("");
  langProgress = $state.raw({ done: 0, total: 0 });
  languages = $state.raw<LanguageItem[]>([]);
  stats = $state.raw<FileStats>(emptyStats());

  private effective: TreeNode[] = [];
  /** The root that received the latest pick/drop (the flat file bucket counts as one root). */
  private latestRoot: TreeNode | null = null;
  /** Roots produced by the most recent pick/drop (kept when switching back to single-root). */
  private lastSelection: TreeNode[] = [];
  private generation = 0;
  private wasm: Promise<TkocWasm | null> | null = null;
  private timer: ReturnType<typeof setTimeout> | null = null;

  get busy(): boolean {
    return this.scanning || this.langStatus === "wasm" || this.langStatus === "detecting";
  }

  getRoots(): TreeNode[] {
    return this.roots;
  }

  /** Most recently added root; legacy helper for single-root callers. */
  getRoot(): TreeNode | null {
    return this.roots[this.roots.length - 1] ?? null;
  }

  /** The root that received the latest pick/drop (used when single-root mode is enabled). */
  getLatestRoot(): TreeNode | null {
    if (this.latestRoot && this.roots.includes(this.latestRoot)) return this.latestRoot;
    return this.roots[this.roots.length - 1] ?? null;
  }

  effectiveFiles(): TreeNode[] {
    return this.effective;
  }

  async pick(kind: "files" | "dir"): Promise<void> {
    if (this.scanning) return;
    let picked;
    try {
      picked = kind === "dir" ? await pickDirectory() : await pickFiles();
    } catch (err) {
      this.scanError = errorText(err);
      return;
    }
    if (!picked) return;

    this.scanning = true;
    this.scanError = "";
    this.scanMessage = "正在读取…";
    try {
      let results: ScanResult[];
      if (picked.kind === "handle") {
        results = [
          await scanDirectoryHandle(picked.handle, (files) => {
            this.scanMessage = `正在读取… 已发现 ${files} 个文件`;
          })
        ];
      } else if (kind === "files") {
        results = [scanFiles(picked.files, CATCH_ALL_ROOT, "files")];
      } else {
        results = scanFileList(picked.files);
      }
      this.appendResults(results);
    } catch (err) {
      this.scanError = `读取失败：${errorText(err)}`;
    } finally {
      this.scanning = false;
      this.scanMessage = "";
    }
  }

  /** Read a drop (files and/or directories) and append it to the trees. */
  async importDrop(transfer: DataTransfer): Promise<void> {
    if (this.busy) return;
    this.scanning = true;
    this.scanError = "";
    this.scanMessage = "正在读取…";
    try {
      const outcome = await scanDroppedTransfer(transfer, (files) => {
        this.scanMessage = `正在读取… 已发现 ${files} 个文件`;
      });
      if (outcome.roots.length === 0) {
        if (outcome.warnings.length > 0) {
          this.scanError = `读取失败：${outcome.warnings[0]}`;
        }
        return;
      }
      this.appendResults(outcome.roots, outcome.warnings);
    } catch (err) {
      this.scanError = `读取失败：${errorText(err)}`;
    } finally {
      this.scanning = false;
      this.scanMessage = "";
    }
  }

  toggleNode(node: TreeNode, checked: boolean): void {
    setSubtreeChecked(node, checked);
    this.touch();
  }

  setAll(checked: boolean): void {
    if (this.roots.length === 0) return;
    for (const root of this.roots) setSubtreeChecked(root, checked);
    this.touch();
  }

  toggleExpand(node: TreeNode): void {
    node.expanded = !node.expanded;
    this.rev++;
  }

  showMore(node: TreeNode): void {
    node.page += PAGE_SIZE;
    this.rev++;
  }

  /**
   * Remove a row from the list only (never from disk): a file leaves its
   * parent's children, a directory/root leaves its whole subtree.
   */
  removeNode(node: TreeNode): void {
    const parent = node.parent;
    if (parent) {
      const index = parent.children.indexOf(node);
      if (index < 0) return;
      parent.children = parent.children.filter((_, i) => i !== index);
    } else {
      if (!this.roots.includes(node)) return;
      this.roots = this.roots.filter((root) => root !== node);
      if (this.latestRoot === node) {
        this.latestRoot = this.roots[this.roots.length - 1] ?? null;
      }
      this.rootName = this.getLatestRoot()?.name ?? "";
      if (this.roots.length === 0) {
        this.latestRoot = null;
        this.notes = [];
        this.scanError = "";
        this.scanMessage = "";
      }
    }
    // Do not let a run start from the stale effective set while recomputing.
    this.effective = [];
    invalidateTree();
    this.rev++;
    void this.recompute();
  }

  setExcludeGit(value: boolean): void {
    this.excludeGit = value;
    this.scheduleRecompute();
  }

  setUseGitignore(value: boolean): void {
    this.useGitignore = value;
    this.scheduleRecompute();
  }

  /** Keep only the roots from the most recent selection (or the latest root as a fallback). */
  private retainLatestSelection(): void {
    const roots = this.roots;
    if (roots.length <= 1) return;
    const keepSet = new Set(this.lastSelection.filter((root) => roots.includes(root)));
    let keep = roots.filter((root) => keepSet.has(root));
    if (keep.length === 0) {
      const latest = this.getLatestRoot();
      keep = latest ? [latest] : [];
    }
    this.roots = keep;
    this.latestRoot = keep[keep.length - 1] ?? null;
    this.rootName = this.latestRoot?.name ?? "";
  }

  setMultiRoot(value: boolean): void {
    this.multiRoot = value;
    writeMultiRootPreference(value);
    if (!value) this.retainLatestSelection();
    this.effective = [];
    invalidateTree();
    this.rev++;
    void this.recompute();
  }

  setLanguageChecked(name: string, checked: boolean): void {
    this.languages = this.languages.map((item) =>
      item.name === name ? { ...item, checked } : item
    );
    this.scheduleRecompute();
  }

  /** Recompute the effective set; a newer call supersedes an older one. */
  async recompute(): Promise<void> {
    const generation = ++this.generation;
    const stale = (): boolean => generation !== this.generation;
    const roots = this.roots;
    if (roots.length === 0) {
      this.effective = [];
      this.languages = [];
      this.stats = emptyStats();
      this.langStatus = "idle";
      return;
    }

    const allGroups = roots.map((root) => ({ root, files: collectCheckedFiles(root) }));
    const stats = emptyStats();
    stats.total = countFiles(roots);
    stats.checked = allGroups.reduce((total, group) => total + group.files.length, 0);

    const groups = allGroups;

    // Each root has its own .gitignore matcher and its own path base.
    const matchers = new Map<TreeNode, GitignoreMatcher>();
    if (this.useGitignore) {
      const built = await Promise.all(
        roots.map(async (root) => ({ root, matcher: await this.readGitignore(root) }))
      );
      if (stale()) return;
      for (const { root, matcher } of built) matchers.set(root, matcher);
    }

    const candidates: TreeNode[] = [];
    for (const { root, files } of groups) {
      const matcher = matchers.get(root) ?? null;
      for (const node of files) {
        if (this.excludeGit && inGitDir(node.path)) {
          stats.git++;
        } else if (matcher?.isIgnored(node.path, false)) {
          stats.gitignore++;
        } else {
          candidates.push(node);
        }
      }
    }
    // Show the file counts right away; the language split follows.
    stats.effective = candidates.length;
    this.stats = { ...stats };

    const wasm = await this.ensureWasm();
    if (stale()) return;
    if (wasm) {
      this.langStatus = "detecting";
      await detectLanguages(
        wasm,
        candidates,
        (progress) => {
          if (!stale()) this.langProgress = progress;
        },
        stale
      );
      if (stale()) return;
    }

    const counts = new Map<string, number>();
    for (const node of candidates) {
      const language = node.language ?? "Other";
      counts.set(language, (counts.get(language) ?? 0) + 1);
    }
    const previous = new Map(this.languages.map((item) => [item.name, item.checked]));
    const languages: LanguageItem[] = [...counts]
      .map(([name, count]) => ({ name, count, checked: previous.get(name) ?? true }))
      .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));
    const selected = new Set(languages.filter((item) => item.checked).map((item) => item.name));

    this.effective = candidates.filter((node) => selected.has(node.language ?? "Other"));
    stats.languages = candidates.length - this.effective.length;
    stats.effective = this.effective.length;
    this.languages = languages;
    this.stats = stats;
    this.langStatus = wasm ? "ready" : "error";
  }

  /**
   * Append scanned trees. Directory roots stay separate (duplicate names get
   * a “ (2)” suffix while keeping the original name); every flat file batch
   * is merged into one shared “未归类” root.
   */
  private appendResults(results: ScanResult[], extraWarnings: string[] = []): void {
    const warnings: string[] = [...extraWarnings];
    // Single-root mode (the default): a new selection replaces the previous
    // roots instead of adding to them. Failed/empty selections leave the old
    // roots alone.
    if (!this.multiRoot && results.length > 0) {
      this.roots = [];
      this.latestRoot = null;
      this.rootName = "";
      this.lastSelection = [];
      this.notes = [];
    }
    const batch: TreeNode[] = [];
    for (const result of results) {
      const baseName = result.root.originalName ?? result.root.name;
      const appended = this.appendRoot(result.root);
      batch.push(appended);
      this.latestRoot = appended;
      for (const warning of result.warnings) warnings.push(`${baseName}：${warning}`);
    }
    if (batch.length > 0) this.lastSelection = [...new Set(batch)];
    if (warnings.length > 0) this.notes = [...this.notes, ...warnings];
    this.scanError = "";
    this.effective = [];
    invalidateTree();
    this.rev++;
    void this.recompute();
  }

  private appendRoot(root: TreeNode): TreeNode {
    if (root.rootKind === "files") {
      const bucket = this.roots.find((item) => item.rootKind === "files");
      if (bucket) {
        this.mergeChildren(bucket, root);
        bucket.expanded = true;
        this.rootName = bucket.name;
        return bucket;
      }
      // The flat-file bucket always keeps the name "未归类"; a real directory
      // that happens to have that name is moved aside instead.
      root.name = "未归类";
      const reserved = new Set(["未归类"]);
      for (const item of this.roots) {
        if (item.name !== "未归类") continue;
        const display = uniqueName("未归类", reserved);
        item.originalName = item.originalName ?? "未归类";
        item.name = display;
        reserved.add(display);
      }
      // A single pick/drop can already contain two files with the same name
      // (from different folders); keep sibling display names distinguishable.
      this.dedupeChildren(root);
      this.roots = [...this.roots, root];
      this.rootName = root.name;
      return root;
    }
    const original = root.name || "root";
    // Reserve "未归类" for the flat-file bucket (a real directory of that name
    // is displayed as "未归类 (2)" even if no file has been added yet).
    const used = new Set([...this.roots.map((item) => item.name), "未归类"]);
    const display = uniqueName(original, used);
    if (display !== original) {
      root.originalName = root.originalName ?? original;
      root.name = display;
    }
    this.roots = [...this.roots, root];
    this.rootName = root.name;
    return root;
  }

  /** Merge a file batch into the “未归类” root, renaming duplicate display names. */
  private mergeChildren(target: TreeNode, incoming: TreeNode): void {
    const used = new Set(target.children.map((child) => child.name));
    for (const child of incoming.children) {
      const display = uniqueName(child.name, used);
      if (display !== child.name) {
        child.originalName = child.originalName ?? child.name;
        child.name = display;
      }
      used.add(display);
      child.parent = target;
      target.children.push(child);
    }
    target.children = sortChildren(target.children);
  }

  private dedupeChildren(root: TreeNode): void {
    const used = new Set<string>();
    for (const child of root.children) {
      const display = uniqueName(child.name, used);
      if (display !== child.name) {
        child.originalName = child.originalName ?? child.name;
        child.name = display;
      }
      used.add(display);
    }
    root.children = sortChildren(root.children);
  }

  private touch(): void {
    invalidateTree();
    this.rev++;
    this.scheduleRecompute();
  }

  private scheduleRecompute(): void {
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.recompute();
    }, RECOMPUTE_DELAY);
  }

  /**
   * .gitignore files of every directory that still has checked content;
   * each one is parsed relative to its own directory (one tree per root).
   */
  private async readGitignore(root: TreeNode): Promise<GitignoreMatcher> {
    const files: GitignoreFile[] = [];
    const walk = async (dir: TreeNode): Promise<void> => {
      if (checkState(dir) === "none") return;
      for (const child of dir.children) {
        if (child.kind === "dir") {
          await walk(child);
        } else if (child.name === ".gitignore") {
          const text = await readSmallText(child, MAX_GITIGNORE_BYTES);
          if (text !== null) files.push(parseGitignore(text, dir.path));
        }
      }
    };
    await walk(root);
    return new GitignoreMatcher(files);
  }

  /** One wasm instance on the main thread, used only for tkoc_language. */
  private ensureWasm(): Promise<TkocWasm | null> {
    if (!this.wasm) {
      this.langStatus = "wasm";
      this.wasm = TkocWasm.load(assetUrl("tkoc.wasm")).catch((err: unknown) => {
        this.langStatus = "error";
        this.langMessage = `无法加载 tkoc.wasm：${errorText(err)}`;
        return null;
      });
    }
    return this.wasm;
  }
}

export const files = new FileStore();
