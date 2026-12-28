import { fetchCatalog } from "../lib/catalog";
import { assetUrl } from "../lib/config";
import { errorText } from "../lib/errors";
import {
  deleteCachedTokenizer,
  getCachedBytes,
  listCachedKeys,
  listCachedMeta,
  putCachedTokenizer
} from "../lib/idb";
import { pickTokenizerFiles } from "../lib/picker";
import { sha256Hex } from "../lib/sha";
import { loadBuiltinBytes, type TokenizerProgress } from "../lib/tokenizerBytes";
import type { TokenizerModel } from "../lib/types";

/**
 * Tokenizer list: the built-in catalog plus locally added files, their
 * check marks, collapse state and lazily loaded bytes.
 *
 * Bytes are fetched the first time a tokenizer is needed (when the user
 * checks it, or at the latest when a run starts) and kept in memory for
 * the session; IndexedDB keeps them across sessions.
 */

export type TokenizerStatus = "idle" | "loading" | "ready" | "error";

export interface TokenizerEntry {
  key: string;
  name: string;
  source: "builtin" | "local";
  /** Built-in entries only. */
  model: TokenizerModel | null;
  /** IndexedDB key (sha256 when available). */
  cacheKey: string | null;
  /** Locally added entries only; restored entries read from IndexedDB instead. */
  file: File | null;
  size: number | null;
  /** Compressed download size for built-in entries, when catalog provides it. */
  downloadSize: number | null;
  checked: boolean;
  status: TokenizerStatus;
  error: string;
  /** Live download progress for built-in tokenizers that are not cached yet. */
  progress: TokenizerProgress | null;
  bytes: ArrayBuffer | null;
}

export interface TokenizerGroup {
  id: string;
  name: string;
  expanded: boolean;
  entries: TokenizerEntry[];
}

const LOCAL_GROUP = "local";

function displayName(fileName: string): string {
  const stripped = fileName.replace(/\.json$/i, "");
  return stripped || fileName;
}

function uniqueName(name: string, taken: string[]): string {
  if (!taken.includes(name)) return name;
  for (let n = 2; ; n++) {
    const candidate = `${name} (${n})`;
    if (!taken.includes(candidate)) return candidate;
  }
}

const TOKENIZER_SIDECARS = new Set([
  "tokenizer_config.json",
  "config.json",
  "generation_config.json",
  "special_tokens_map.json",
  "added_tokens.json"
]);

function isTokenizerSidecar(fileName: string): boolean {
  return TOKENIZER_SIDECARS.has(fileName.toLowerCase());
}

const SELECTION_KEY = "tkoc-tokenizers";
const EXPANDED_KEY = "tkoc-tokenizer-groups";

/** Saved check marks; null means the user never touched the default selection. */
function readSelection(): Set<string> | null {
  if (typeof localStorage === "undefined") return null;
  try {
    const raw = localStorage.getItem(SELECTION_KEY);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return null;
    return new Set(parsed.filter((key): key is string => typeof key === "string"));
  } catch {
    return null;
  }
}

function writeSelection(keys: Iterable<string>): void {
  try {
    localStorage.setItem(SELECTION_KEY, JSON.stringify([...keys]));
  } catch {
    // Storage can be unavailable; the selection still applies for this page.
  }
}

/** Saved group expansion; null means the user never toggled a group. */
function readExpanded(): Record<string, boolean> | null {
  if (typeof localStorage === "undefined") return null;
  try {
    const raw = localStorage.getItem(EXPANDED_KEY);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return null;
    const states: Record<string, boolean> = {};
    for (const [id, value] of Object.entries(parsed)) {
      if (typeof value === "boolean") states[id] = value;
    }
    return states;
  } catch {
    return null;
  }
}

function writeExpanded(states: Record<string, boolean>): void {
  try {
    localStorage.setItem(EXPANDED_KEY, JSON.stringify(states));
  } catch {
    // Storage can be unavailable; the expansion still applies for this page.
  }
}

class TokenizerStore {
  status = $state<"idle" | "loading" | "ready" | "error">("idle");
  error = $state("");
  localError = $state("");
  localNotice = $state("");
  providers = $state.raw<TokenizerGroup[]>([]);
  local = $state.raw<TokenizerEntry[]>([]);
  localExpanded = $state(readExpanded()?.[LOCAL_GROUP] ?? true);
  private readonly loading = new Map<string, Promise<ArrayBuffer>>();
  private selection = readSelection();
  private expanded = readExpanded();

  get groups(): TokenizerGroup[] {
    if (this.local.length === 0) return this.providers;
    return [
      ...this.providers,
      { id: LOCAL_GROUP, name: "本地", expanded: this.localExpanded, entries: this.local }
    ];
  }

  get entries(): TokenizerEntry[] {
    return this.groups.flatMap((group) => group.entries);
  }

  get checkedCount(): number {
    return this.entries.filter((entry) => entry.checked).length;
  }

  get allExpanded(): boolean {
    return this.groups.length > 0 && this.groups.every((group) => group.expanded);
  }

  /** Catalog plus previously cached local tokenizers. */
  async init(): Promise<void> {
    await Promise.all([this.loadCatalog(), this.restoreLocal()]);
  }

  async loadCatalog(): Promise<void> {
    if (this.status !== "idle") return;
    this.status = "loading";
    try {
      const [catalog, cachedKeys] = await Promise.all([
        fetchCatalog(assetUrl("tokenizers/catalog.json")),
        listCachedKeys()
      ]);
      this.providers = catalog.providers.map((provider) => ({
        id: provider.id,
        name: provider.name,
        expanded: this.expanded?.[provider.id] ?? provider.defaultExpanded === true,
        entries: provider.models.map((model) => ({
          key: `builtin:${model.id}`,
          name: model.name,
          source: "builtin" as const,
          model,
          cacheKey: model.sha256 ?? null,
          file: null,
          size: model.size ?? null,
          downloadSize: model.downloadSize ?? null,
          checked: this.selection
            ? this.selection.has(`builtin:${model.id}`)
            : model.defaultChecked === true,
          status: model.sha256 && cachedKeys.has(model.sha256) ? ("ready" as const) : ("idle" as const),
          error: "",
          progress: null,
          bytes: null
        }))
      }));
      this.status = "ready";
    } catch (err) {
      this.error = errorText(err);
      this.status = "error";
    }
  }

  toggleGroup(id: string): void {
    if (id === LOCAL_GROUP) {
      this.localExpanded = !this.localExpanded;
      this.rememberExpanded();
      return;
    }
    this.providers = this.providers.map((group) =>
      group.id === id ? { ...group, expanded: !group.expanded } : group
    );
    this.rememberExpanded();
  }

  /** Expand or fold every provider group, including the local group. */
  setAllExpanded(expanded: boolean): void {
    this.providers = this.providers.map((group) =>
      group.expanded === expanded ? group : { ...group, expanded }
    );
    this.localExpanded = expanded;
    this.rememberExpanded();
  }

  private rememberExpanded(): void {
    const states: Record<string, boolean> = { ...(this.expanded ?? {}) };
    for (const group of this.providers) states[group.id] = group.expanded;
    states[LOCAL_GROUP] = this.localExpanded;
    this.expanded = states;
    writeExpanded(states);
  }

  setChecked(key: string, checked: boolean): void {
    this.providers = this.providers.map((group) => ({
      ...group,
      entries: group.entries.map((entry) => (entry.key === key ? { ...entry, checked } : entry))
    }));
    this.local = this.local.map((entry) => (entry.key === key ? { ...entry, checked } : entry));
    this.rememberSelection(key, checked);
    // Warm the cache now so a slow or failing download shows up before the run.
    if (checked) void this.ensureBytes(key).catch(() => {});
  }

  /** Uncheck every built-in and local entry, persisting the empty selection. */
  clearChecked(): void {
    this.providers = this.providers.map((group) => ({
      ...group,
      entries: group.entries.map((entry) =>
        entry.checked ? { ...entry, checked: false } : entry
      )
    }));
    this.local = this.local.map((entry) =>
      entry.checked ? { ...entry, checked: false } : entry
    );
    this.selection = new Set();
    writeSelection(this.selection);
  }

  checkedEntries(): TokenizerEntry[] {
    return this.entries.filter((entry) => entry.checked);
  }

  /** Bytes of one tokenizer, loading them on first use. */
  async ensureBytes(key: string): Promise<ArrayBuffer> {
    const entry = this.find(key);
    if (!entry) throw new Error("分词预设不存在");
    if (entry.bytes) return entry.bytes;
    const inFlight = this.loading.get(key);
    if (inFlight) return inFlight;
    const promise = this.load(key).finally(() => this.loading.delete(key));
    this.loading.set(key, promise);
    return promise;
  }

  /** “从本地新增”: read tokenizer.json files, name them, add them to the list. */
  async addLocal(): Promise<void> {
    const files = await pickTokenizerFiles();
    if (!files || files.length === 0) return;
    this.localError = "";
    this.localNotice = "";
    const skipped: string[] = [];
    for (const file of files) {
      if (isTokenizerSidecar(file.name)) {
        skipped.push(file.name);
        continue;
      }
      try {
        await this.addLocalFile(file);
      } catch (err) {
        this.localError = `无法添加 ${file.name}：${errorText(err)}`;
      }
    }
    if (skipped.length > 0) {
      this.localNotice = `已忽略 ${skipped.join("、")}；分词只需要 tokenizer.json。`;
    }
  }

  removeLocal(key: string): void {
    const entry = this.local.find((candidate) => candidate.key === key);
    this.local = this.local.filter((candidate) => candidate.key !== key);
    this.rememberSelection(key, false);
    if (entry?.cacheKey) void deleteCachedTokenizer(entry.cacheKey);
  }

  private rememberSelection(key: string, checked: boolean): void {
    if (!this.selection) {
      this.selection = new Set(
        this.entries.filter((entry) => entry.checked).map((entry) => entry.key)
      );
    }
    if (checked) this.selection.add(key);
    else this.selection.delete(key);
    writeSelection(this.selection);
  }

  private find(key: string): TokenizerEntry | undefined {
    return this.entries.find((entry) => entry.key === key);
  }

  private patch(key: string, changes: Partial<TokenizerEntry>): void {
    this.providers = this.providers.map((group) => ({
      ...group,
      entries: group.entries.map((entry) => (entry.key === key ? { ...entry, ...changes } : entry))
    }));
    this.local = this.local.map((entry) => (entry.key === key ? { ...entry, ...changes } : entry));
  }

  private async load(key: string): Promise<ArrayBuffer> {
    this.patch(key, { status: "loading", error: "", progress: null });
    try {
      const entry = this.find(key);
      if (!entry) throw new Error("分词预设不存在");
      const bytes =
        entry.source === "builtin" && entry.model
          ? await loadBuiltinBytes(entry.model, (progress) => {
              this.patch(key, { progress });
            })
          : await this.loadLocalBytes(entry);
      this.patch(key, { status: "ready", error: "", progress: null, bytes });
      return bytes;
    } catch (err) {
      this.patch(key, { status: "error", error: errorText(err), progress: null });
      throw err;
    }
  }

  private async loadLocalBytes(entry: TokenizerEntry): Promise<ArrayBuffer> {
    if (entry.file) return entry.file.arrayBuffer();
    if (entry.cacheKey) {
      const cached = await getCachedBytes(entry.cacheKey);
      if (cached) return cached;
    }
    throw new Error("本地词表的缓存已失效，请重新添加");
  }

  private async addLocalFile(file: File): Promise<void> {
    const bytes = await file.arrayBuffer();
    const digest = await sha256Hex(bytes);
    const cacheKey = digest ?? `name:${file.name}:${file.size}:${file.lastModified}`;
    const key = `local:${cacheKey}`;
    if (this.local.some((entry) => entry.key === key)) {
      this.setChecked(key, true);
      return;
    }
    const name = uniqueName(
      displayName(file.name),
      this.local.map((entry) => entry.name)
    );
    this.local = [
      ...this.local,
      {
        key,
        name,
        source: "local",
        model: null,
        cacheKey,
        file,
        size: file.size,
        downloadSize: null,
        checked: true,
        status: "ready",
        error: "",
        progress: null,
        bytes
      }
    ];
    this.rememberSelection(key, true);
    await putCachedTokenizer({
      key: cacheKey,
      name,
      size: file.size,
      addedAt: Date.now(),
      local: true,
      bytes
    });
  }

  /** Bring back locally added tokenizers from an earlier session and restore their check marks. */
  private async restoreLocal(): Promise<void> {
    const metas = await listCachedMeta();
    const known = new Set(this.local.map((entry) => entry.cacheKey));
    const restored = metas
      .filter((meta) => !known.has(meta.key))
      .sort((a, b) => a.addedAt - b.addedAt)
      .map((meta) => ({
        key: `local:${meta.key}`,
        name: meta.name,
        source: "local" as const,
        model: null,
        cacheKey: meta.key,
        file: null,
        size: meta.size,
        downloadSize: null,
        checked: this.selection ? this.selection.has(`local:${meta.key}`) : false,
        status: "idle" as const,
        error: "",
        progress: null,
        bytes: null
      }));
    if (restored.length > 0) this.local = [...this.local, ...restored];
  }
}

export const tokenizers = new TokenizerStore();
