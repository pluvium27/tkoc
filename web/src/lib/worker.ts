import { errorText } from "./errors";
import type { MainToWorker, WorkerToMain } from "./protocol";
import { TkocWasm } from "./wasm";

/**
 * Worker entry (docs §4): owns one tkoc.wasm instance and serves init/count
 * requests strictly in arrival order. A failed call is answered with
 * ok:false and the worker stays alive.
 */

interface WorkerScope {
  postMessage(message: WorkerToMain): void;
  onmessage: ((event: MessageEvent<MainToWorker>) => void) | null;
}

const scope = self as unknown as WorkerScope;

let tkoc: TkocWasm | null = null;
let boot: Promise<void> | null = null;
let queue: Promise<void> = Promise.resolve();

function post(message: WorkerToMain): void {
  scope.postMessage(message);
}

function bootWasm(url: string): Promise<void> {
  if (boot) return boot;
  boot = TkocWasm.load(url).then(
    (instance) => {
      tkoc = instance;
      post({ type: "ready" });
    },
    (err: unknown) => {
      post({ type: "fatal", error: errorText(err) });
      throw err;
    }
  );
  // Every consumer awaits this inside a try/catch; keep node-style
  // unhandled-rejection noise away from the worker.
  boot.catch(() => {});
  return boot;
}

function enqueue(task: () => Promise<void>): void {
  queue = queue.then(task).catch((err: unknown) => {
    console.error("[tkoc worker] request failed:", err);
  });
}

async function handle(message: MainToWorker): Promise<void> {
  if (message.type === "boot") {
    await bootWasm(message.wasmUrl).catch(() => {});
    return;
  }

  const isInit = message.type === "init";
  const id = message.type === "count" ? message.id : -1;
  const fail = (error: string): void => {
    if (isInit) {
      post({ type: "inited", ok: false, error });
    } else {
      post({ type: "counted", id, ok: false, error });
    }
  };

  try {
    if (!tkoc) throw new Error("wasm 尚未就绪");
    if (!(message.bytes instanceof ArrayBuffer)) throw new Error("bytes 必须是 ArrayBuffer");
    const bytes = new Uint8Array(message.bytes);

    if (isInit) {
      const reply = tkoc.init(String(message.name ?? ""), bytes, message.mode ?? "all");
      if (reply.ok && reply.info) {
        post({ type: "inited", ok: true, info: reply.info });
      } else {
        fail(reply.error || "init 失败");
      }
      return;
    }

    const reply = tkoc.countFile(String(message.path ?? ""), bytes);
    if (reply.ok && reply.result) {
      post({ type: "counted", id, ok: true, result: reply.result });
    } else {
      fail(reply.error || "count 失败");
    }
  } catch (err) {
    fail(errorText(err));
  }
}

scope.onmessage = (event) => {
  const message = event.data;
  if (!message || typeof message !== "object" || typeof message.type !== "string") return;
  if (message.type !== "boot" && message.type !== "init" && message.type !== "count") return;
  enqueue(() => handle(message));
};
