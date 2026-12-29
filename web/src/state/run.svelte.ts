import { SvelteMap } from "svelte/reactivity";
import { aggregate, type CountSummary, type FileOutcome, type TokenizerRound } from "../lib/aggregate";
import { defaultPoolSize } from "../lib/config";
import wasmUrl from "../../../build/tkoc.wasm?url";
import { countRound } from "../lib/count";
import { errorText } from "../lib/errors";
import { formatSource } from "../lib/format";
import type { Style } from "../lib/types";
import { CancelledError, WorkerPool } from "../lib/workerPool";
import { files } from "./files.svelte";
import { tokenizers } from "./tokenizers.svelte";

/**
 * One counting run: a worker pool, one round per checked tokenizer in
 * list order, progress for the sidebar, and the resulting summary.
 */

export interface FileResultEntry {
  tokenizerIndex: number;
  tokenizer: string;
  outcome: FileOutcome;
}

export interface DirectoryResultEntry {
  tokenizerIndex: number;
  tokenizer: string;
  tokens: number;
}

export interface RunProgress {
  phase: "wasm" | "tokenizer" | "init" | "count";
  tokenizer: string;
  tokenizerIndex: number;
  tokenizerTotal: number;
  filesDone: number;
  filesTotal: number;
  /** Tokens counted in the current round. */
  tokens: number;
  /** Tokens per second in the current round. */
  rate: number;
  /** Milliseconds since the run started (ticks while the run is active). */
  elapsedMs: number;
}

function idleProgress(): RunProgress {
  return { phase: "wasm", tokenizer: "", tokenizerIndex: 0, tokenizerTotal: 0, filesDone: 0, filesTotal: 0, tokens: 0, rate: 0, elapsedMs: 0 };
}

function formatElapsed(ms: number): string {
  const seconds = Math.max(0, ms) / 1000;
  if (seconds < 60) return `${seconds.toFixed(1)}s`;
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${Math.floor(seconds % 60).toString().padStart(2, "0")}`;
}

const MAX_LISTED_FAILURES = 5;

class RunStore {
  status = $state<"idle" | "running" | "done" | "cancelled" | "error">("idle");
  progress = $state.raw<RunProgress>(idleProgress());
  summary = $state.raw<CountSummary | null>(null);
  /** Per-file outcomes of the current run, keyed by TreeNode id. */
  readonly fileResults = new SvelteMap<number, FileResultEntry[]>();
  /** Per-tokenizer token sums for directories, keyed by TreeNode id. */
  readonly directoryResults = new SvelteMap<number, DirectoryResultEntry[]>();
  warnings = $state.raw<string[]>([]);
  error = $state("");
  style = $state<Style>("cloc");

  private pool: WorkerPool | null = null;
  private cancelRequested = false;
  private roundStartedAt = 0;
  private startedAt = 0;
  private ticker: ReturnType<typeof setInterval> | null = null;

  get hasResult(): boolean {
    return this.summary !== null;
  }

  get percent(): number {
    const p = this.progress;
    if (p.tokenizerTotal === 0) return 0;
    const fraction = p.phase === "count" && p.filesTotal > 0 ? p.filesDone / p.filesTotal : 0;
    return Math.min(100, ((p.tokenizerIndex + fraction) / p.tokenizerTotal) * 100);
  }

  get progressLabel(): string {
    const p = this.progress;
    if (p.phase === "wasm") return "正在加载 wasm…";
    if (p.phase === "tokenizer") return `正在加载 ${p.tokenizer}…`;
    if (p.phase === "init") return `正在初始化 ${p.tokenizer}…`;
    return `${p.tokenizerIndex + 1}/${p.tokenizerTotal} ${p.tokenizer} · ${p.filesDone}/${p.filesTotal}`;
  }

  /** Extra numbers for the tooltip of the progress bar. */
  get progressDetail(): string {
    const p = this.progress;
    const elapsed = formatElapsed(p.elapsedMs);
    if (p.phase !== "count") return `已用 ${elapsed} · 点击中止`;
    return `已用 ${elapsed} · ${p.tokens.toLocaleString("en-US")} tokens · ${Math.round(p.rate).toLocaleString("en-US")} tokens/s · 点击中止`;
  }

  /** Source text of the current style, for the Copy button. */
  copyText(): string {
    return this.summary ? formatSource(this.summary, this.style) : "";
  }

  async start(): Promise<void> {
    if (this.status === "running") return;
    const entries = tokenizers.checkedEntries();
    const selected = files.effectiveFiles();
    if (entries.length === 0 || selected.length === 0) return;

    this.status = "running";
    this.error = "";
    this.warnings = [];
    this.summary = null;
    this.fileResults.clear();
    this.directoryResults.clear();
    this.cancelRequested = false;
    this.startedAt = performance.now();
    this.progress = { ...idleProgress(), tokenizerTotal: entries.length, filesTotal: selected.length };
    this.ticker = setInterval(() => {
      if (this.status !== "running") return;
      this.setProgress({ elapsedMs: performance.now() - this.startedAt });
    }, 100);

    const pool = new WorkerPool(defaultPoolSize(), wasmUrl);
    this.pool = pool;
    const rounds: TokenizerRound[] = [];
    const warnings: string[] = [];
    const cancelled = (): boolean => this.cancelRequested;

    try {
      this.setProgress({ phase: "wasm" });
      await pool.start();

      for (let index = 0; index < entries.length; index++) {
        if (cancelled()) throw new CancelledError();
        const entry = entries[index];
        this.setProgress({ phase: "tokenizer", tokenizer: entry.name, tokenizerIndex: index });

        let bytes: ArrayBuffer;
        try {
          bytes = await tokenizers.ensureBytes(entry.key);
        } catch (err) {
          if (cancelled()) throw new CancelledError();
          warnings.push(`分词预设 ${entry.name} 加载失败，已跳过：${errorText(err)}`);
          continue;
        }
        if (cancelled()) throw new CancelledError();

        this.setProgress({ phase: "init" });
        try {
          await pool.initAll(entry.name, bytes);
        } catch (err) {
          if (cancelled() || err instanceof CancelledError) throw new CancelledError();
          warnings.push(`分词预设 ${entry.name} 初始化失败，已跳过：${errorText(err)}`);
          continue;
        }

        this.roundStartedAt = performance.now();
        this.setProgress({ phase: "count", filesDone: 0, filesTotal: selected.length, tokens: 0, rate: 0 });
        const round = await countRound({
          pool,
          name: entry.name,
          files: selected,
          isCancelled: cancelled,
          onProgress: (progress) => {
            const seconds = Math.max(0.001, (performance.now() - this.roundStartedAt) / 1000);
            this.setProgress({
              phase: "count",
              filesDone: progress.done,
              tokens: progress.tokens,
              rate: progress.tokens / seconds
            });
          },
          onFileResult: (node, outcome) => {
            const previous = this.fileResults.get(node.id);
            this.fileResults.set(node.id, [
              ...(previous ?? []),
              { tokenizerIndex: index, tokenizer: entry.name, outcome }
            ]);
            if (outcome.kind !== "counted") return;
            for (let dir = node.parent; dir !== null; dir = dir.parent) {
              const totals = this.directoryResults.get(dir.id) ?? [];
              const current = totals.find((item) => item.tokenizerIndex === index);
              const next = current
                ? totals.map((item) =>
                    item.tokenizerIndex === index
                      ? { ...item, tokens: item.tokens + outcome.tokens }
                      : item
                  )
                : [
                    ...totals,
                    { tokenizerIndex: index, tokenizer: entry.name, tokens: outcome.tokens }
                  ];
              this.directoryResults.set(dir.id, next);
            }
          }
        });
        rounds.push(round);
        for (const failure of round.failures.slice(0, MAX_LISTED_FAILURES)) {
          warnings.push(`${entry.name}：${failure}`);
        }
        if (round.failures.length > MAX_LISTED_FAILURES) {
          warnings.push(
            `${entry.name}：另有 ${round.failures.length - MAX_LISTED_FAILURES} 个文件失败`
          );
        }
      }

      if (rounds.length === 0) {
        this.error = "没有可用的分词预设，无法计算。";
        this.status = "error";
      } else {
        this.summary = aggregate(rounds, warnings);
        this.status = "done";
      }
    } catch (err) {
      if (cancelled() || err instanceof CancelledError) {
        this.status = "cancelled";
      } else {
        this.error = errorText(err);
        this.status = "error";
      }
    } finally {
      if (this.ticker !== null) {
        clearInterval(this.ticker);
        this.ticker = null;
      }
      pool.terminate();
      this.pool = null;
      if (this.status === "running") this.status = "idle";
      this.warnings = this.status === "done" ? (this.summary?.warnings ?? []) : warnings;
    }
  }

  /** Abort the run: workers are terminated and the button comes back at once. */
  cancel(): void {
    if (this.status !== "running") return;
    this.cancelRequested = true;
    this.pool?.terminate();
    this.status = "cancelled";
  }

  private setProgress(changes: Partial<RunProgress>): void {
    if (this.cancelRequested) return;
    this.progress = { ...this.progress, ...changes };
  }
}

export const run = new RunStore();
