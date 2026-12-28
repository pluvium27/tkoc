import type { CountFileResult, TokenizerInfo } from "./types";

/**
 * Worker protocol (docs §4).
 *
 * `boot` is the one addition to the v1 message set: the worker cannot resolve
 * the site base on its own, so the main thread hands it the wasm URL once,
 * right after creating the worker. The worker answers with `ready` (or
 * `fatal`) after the wasm instance exists; init/count messages that arrive
 * earlier are queued until then.
 */
export type MainToWorker =
  | { type: "boot"; wasmUrl: string }
  | { type: "init"; name: string; bytes: ArrayBuffer; mode: "all" }
  | { type: "count"; id: number; path: string; bytes: ArrayBuffer };

export type WorkerToMain =
  | { type: "ready" }
  | { type: "fatal"; error: string }
  | { type: "inited"; ok: boolean; info?: TokenizerInfo; error?: string }
  | {
      type: "counted";
      id: number;
      ok: boolean;
      result?: CountFileResult;
      error?: string;
    };
