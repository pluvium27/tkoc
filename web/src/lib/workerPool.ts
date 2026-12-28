import type { MainToWorker, WorkerToMain } from "./protocol";
import type { CountFileResult, TokenizerInfo } from "./types";

/**
 * Fixed pool of tkoc workers. Workers are created once per run, reused for
 * every tokenizer and file of that run, and terminated on cancel or when
 * the run ends. init goes to every worker; count jobs are dispatched to
 * whichever worker is idle.
 */

export interface WorkerLike {
  postMessage(message: MainToWorker, transfer?: Transferable[]): void;
  terminate(): void;
  onmessage: ((event: MessageEvent<WorkerToMain>) => void) | null;
  onerror: ((event: { message?: string }) => void) | null;
}

export type WorkerFactory = () => WorkerLike;

/** Thrown for every job that was still pending when the pool was terminated. */
export class CancelledError extends Error {
  constructor() {
    super("已取消");
    this.name = "CancelledError";
  }
}

interface Job {
  path: string;
  bytes: ArrayBuffer;
  resolve: (result: CountFileResult) => void;
  reject: (error: Error) => void;
}

interface Slot {
  worker: WorkerLike;
  busy: boolean;
  dead: boolean;
  jobs: Map<number, Job>;
  init: { resolve: (info: TokenizerInfo) => void; reject: (error: Error) => void } | null;
  ready: Promise<void>;
  settleReady: ((error?: Error) => void) | null;
}

export function defaultWorkerFactory(): WorkerLike {
  return new Worker(new URL("./worker.ts", import.meta.url), { type: "module" }) as unknown as WorkerLike;
}

export class WorkerPool {
  readonly size: number;
  private readonly wasmUrl: string;
  private readonly factory: WorkerFactory;
  private readonly slots: Slot[] = [];
  private readonly queue: Job[] = [];
  private nextId = 1;
  private terminated = false;

  constructor(size: number, wasmUrl: string, factory: WorkerFactory = defaultWorkerFactory) {
    this.size = Math.max(1, Math.floor(size));
    this.wasmUrl = wasmUrl;
    this.factory = factory;
  }

  /** Create the workers and wait until every one of them has its wasm instance. */
  async start(): Promise<void> {
    if (this.slots.length > 0) return;
    const ready: Promise<void>[] = [];
    for (let index = 0; index < this.size; index++) {
      const worker = this.factory();
      const slot: Slot = {
        worker,
        busy: false,
        dead: false,
        jobs: new Map(),
        init: null,
        ready: null as unknown as Promise<void>,
        settleReady: null
      };
      slot.ready = new Promise<void>((resolve, reject) => {
        slot.settleReady = (error?: Error) => (error ? reject(error) : resolve());
      });
      // A rejected ready must not surface as an unhandled rejection while the
      // caller is still waiting for the other workers.
      slot.ready.catch(() => {});
      worker.onmessage = (event) => this.onMessage(slot, event.data);
      worker.onerror = (event) => this.onWorkerError(slot, event);
      this.slots.push(slot);
      ready.push(slot.ready);
      worker.postMessage({ type: "boot", wasmUrl: this.wasmUrl });
    }
    try {
      await Promise.all(ready);
    } catch (err) {
      this.terminate();
      throw err;
    }
  }

  /** Select the same tokenizer on every worker; rejects if any worker refuses it. */
  async initAll(name: string, bytes: ArrayBuffer): Promise<TokenizerInfo> {
    if (this.terminated) throw new CancelledError();
    const infos = await Promise.all(this.slots.map((slot) => this.initOne(slot, name, bytes)));
    return infos[0];
  }

  /** Queue one file; the buffer is transferred to the worker. */
  count(path: string, bytes: ArrayBuffer): Promise<CountFileResult> {
    if (this.terminated) return Promise.reject(new CancelledError());
    return new Promise<CountFileResult>((resolve, reject) => {
      this.queue.push({ path, bytes, resolve, reject });
      this.pump();
    });
  }

  terminate(): void {
    if (this.terminated) return;
    this.terminated = true;
    const cancelled = new CancelledError();
    for (const slot of this.slots) {
      try {
        slot.worker.terminate();
      } catch {
        /* already gone */
      }
      for (const job of slot.jobs.values()) job.reject(cancelled);
      slot.jobs.clear();
      slot.init?.reject(cancelled);
      slot.init = null;
      slot.settleReady?.(cancelled);
    }
    for (const job of this.queue.splice(0)) job.reject(cancelled);
  }

  private initOne(slot: Slot, name: string, bytes: ArrayBuffer): Promise<TokenizerInfo> {
    if (slot.dead) return Promise.reject(new Error("worker 已退出"));
    return new Promise<TokenizerInfo>((resolve, reject) => {
      slot.init = { resolve, reject };
      // No transfer: the main thread keeps the bytes for the other workers.
      slot.worker.postMessage({ type: "init", name, bytes, mode: "all" });
    });
  }

  private pump(): void {
    if (this.terminated) return;
    for (const slot of this.slots) {
      if (this.queue.length === 0) return;
      if (slot.busy || slot.dead) continue;
      const job = this.queue.shift() as Job;
      const id = this.nextId++;
      slot.busy = true;
      slot.jobs.set(id, job);
      slot.worker.postMessage({ type: "count", id, path: job.path, bytes: job.bytes }, [job.bytes]);
    }
    // Nothing left that could ever take the remaining jobs.
    if (this.queue.length > 0 && this.slots.every((slot) => slot.dead)) {
      const error = new Error("所有 worker 都已退出");
      for (const job of this.queue.splice(0)) job.reject(error);
    }
  }

  private onMessage(slot: Slot, message: WorkerToMain): void {
    if (!message || typeof message !== "object") return;
    switch (message.type) {
      case "ready":
        slot.settleReady?.();
        slot.settleReady = null;
        return;
      case "fatal":
        this.failSlot(slot, new Error(message.error || "worker 报告了致命错误"));
        return;
      case "inited": {
        const pending = slot.init;
        slot.init = null;
        if (!pending) return;
        if (message.ok && message.info) pending.resolve(message.info);
        else pending.reject(new Error(message.error || "init 失败"));
        return;
      }
      case "counted": {
        const job = slot.jobs.get(message.id);
        slot.jobs.delete(message.id);
        slot.busy = slot.jobs.size > 0;
        if (job) {
          if (message.ok && message.result) job.resolve(message.result);
          else job.reject(new Error(message.error || "count 失败"));
        }
        this.pump();
        return;
      }
    }
  }

  private onWorkerError(slot: Slot, event: { message?: string }): void {
    this.failSlot(slot, new Error(event?.message || "worker 异常退出"));
  }

  /** A worker that cannot continue: its pending work fails loudly, nothing is swallowed. */
  private failSlot(slot: Slot, error: Error): void {
    if (slot.dead) return;
    slot.dead = true;
    slot.busy = true;
    for (const job of slot.jobs.values()) job.reject(error);
    slot.jobs.clear();
    slot.init?.reject(error);
    slot.init = null;
    slot.settleReady?.(error);
    slot.settleReady = null;
    this.pump();
  }
}
