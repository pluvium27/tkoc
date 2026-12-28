import type { CountFileResult, TokenizerInfo } from "./types";

/**
 * Loader and thin wrapper for tkoc.wasm (docs §3.1).
 *
 * The module is a wasip1 command, so it imports functions from
 * `wasi_snapshot_preview1`. The CLI can also fetch tokenizers itself through
 * WASIX sockets (wasmer `--net`); those `wasix_32v1` imports get inert
 * ENOSYS stubs here because the browser never runs the CLI network path.
 * The browser never runs `_start`; it only calls the exported C ABI, and
 * supplies stubs for whatever the module imports.
 */

export const WASI_MODULE = "wasi_snapshot_preview1";
export const WASIX_MODULE = "wasix_32v1";

/** WASI errno: ENOSYS. */
const ERRNO_NOSYS = 52;
/** crypto.getRandomValues refuses more than this per call. */
const RANDOM_CHUNK = 65536;

export type MemoryGetter = () => WebAssembly.Memory | null;
export type WasiStub = (...args: never[]) => number;

/** Stub for one WASI import; `getMemory` is read again on every call (memory may grow). */
export function wasiStub(name: string, getMemory: MemoryGetter): WasiStub {
  switch (name) {
    case "random_get":
      return ((buf: number, len: number) => {
        const memory = getMemory();
        if (!memory || len <= 0) return ERRNO_NOSYS;
        const view = new Uint8Array(memory.buffer, buf, len);
        for (let offset = 0; offset < len; offset += RANDOM_CHUNK) {
          crypto.getRandomValues(view.subarray(offset, Math.min(len, offset + RANDOM_CHUNK)));
        }
        return 0;
      }) as WasiStub;
    case "clock_time_get":
      return ((_clockId: number, _precision: bigint, ptr: number) => {
        const memory = getMemory();
        if (!memory) return ERRNO_NOSYS;
        new DataView(memory.buffer).setBigUint64(ptr, BigInt(Date.now()) * 1000000n, true);
        return 0;
      }) as WasiStub;
    case "proc_exit":
      return ((code: number) => {
        throw new Error(`tkoc.wasm 调用了 proc_exit(${code})`);
      }) as WasiStub;
    default:
      // Never reached through the ABI; an errno keeps any accidental call harmless.
      return (() => ERRNO_NOSYS) as WasiStub;
  }
}

/** Build the import object for a compiled module from its own import list. */
export function buildWasiImports(module: WebAssembly.Module, getMemory: MemoryGetter): WebAssembly.Imports {
  const imports: WebAssembly.Imports = {};
  for (const entry of WebAssembly.Module.imports(module)) {
    const namespace = (imports[entry.module] ??= {});
    if (entry.name in namespace) continue;
    if (entry.module !== WASI_MODULE && entry.module !== WASIX_MODULE) {
      throw new Error(`tkoc.wasm 需要未提供的导入 ${entry.module}.${entry.name}`);
    }
    // wasix_32v1 is only used by the CLI's remote-tokenizer path; in the
    // browser it falls through to the ENOSYS default of wasiStub.
    namespace[entry.name] = wasiStub(entry.name, getMemory);
  }
  return imports;
}

interface TkocExports {
  memory: WebAssembly.Memory;
  tkoc_alloc(size: number): number;
  tkoc_free(ptr: number, size: number): void;
  tkoc_init(
    namePtr: number,
    nameLen: number,
    tokPtr: number,
    tokLen: number,
    modePtr: number,
    modeLen: number
  ): number;
  tkoc_count_file(pathPtr: number, pathLen: number, dataPtr: number, dataLen: number): number;
  tkoc_language(pathPtr: number, pathLen: number, headPtr: number, headLen: number): number;
  tkoc_out_ptr(): number;
  tkoc_out_len(): number;
}

const REQUIRED_EXPORTS = [
  "tkoc_alloc",
  "tkoc_free",
  "tkoc_init",
  "tkoc_count_file",
  "tkoc_language",
  "tkoc_out_ptr",
  "tkoc_out_len"
] as const;

interface Slice {
  ptr: number;
  len: number;
}

interface Reply {
  ok: boolean;
  error?: string;
}

export type InitReply = Reply & { info?: TokenizerInfo };
export type CountReply = Reply & { result?: CountFileResult };
export type LanguageReply = Reply & { language?: string };

export class TkocWasm {
  private readonly exports: TkocExports;
  private readonly encoder = new TextEncoder();
  private readonly decoder = new TextDecoder();

  private constructor(exports: TkocExports) {
    this.exports = exports;
  }

  static async load(url: string): Promise<TkocWasm> {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`加载 ${url} 失败：HTTP ${response.status}`);
    return TkocWasm.fromBytes(await response.arrayBuffer());
  }

  static async fromBytes(bytes: ArrayBuffer | Uint8Array): Promise<TkocWasm> {
    const module = await WebAssembly.compile(bytes as BufferSource);
    let memory: WebAssembly.Memory | null = null;
    const imports = buildWasiImports(module, () => memory);
    const instance = await WebAssembly.instantiate(module, imports);
    const exports = instance.exports as unknown as Record<string, unknown>;
    memory = exports.memory instanceof WebAssembly.Memory ? exports.memory : null;
    for (const name of REQUIRED_EXPORTS) {
      if (typeof exports[name] !== "function") throw new Error(`tkoc.wasm 缺少导出 ${name}`);
    }
    if (!memory) throw new Error("tkoc.wasm 没有导出 memory");
    return new TkocWasm(exports as unknown as TkocExports);
  }

  /** Parse and select the current tokenizer. Never throws for core errors. */
  init(name: string, tokenizer: Uint8Array, mode = "all"): InitReply {
    const nameSlice = this.writeString(name);
    const tokSlice = this.writeBytes(tokenizer);
    const modeSlice = this.writeString(mode);
    try {
      const code = this.exports.tkoc_init(
        nameSlice.ptr,
        nameSlice.len,
        tokSlice.ptr,
        tokSlice.len,
        modeSlice.ptr,
        modeSlice.len
      );
      return this.readReply<InitReply>("tkoc_init", code);
    } finally {
      this.free(nameSlice);
      this.free(tokSlice);
      this.free(modeSlice);
    }
  }

  /** Count one file; needs a successful init first. */
  countFile(path: string, data: Uint8Array): CountReply {
    const pathSlice = this.writeString(path);
    const dataSlice = this.writeBytes(data);
    try {
      const code = this.exports.tkoc_count_file(
        pathSlice.ptr,
        pathSlice.len,
        dataSlice.ptr,
        dataSlice.len
      );
      return this.readReply<CountReply>("tkoc_count_file", code);
    } finally {
      this.free(pathSlice);
      this.free(dataSlice);
    }
  }

  /** Language of a path plus an optional head; needs no init. */
  language(path: string, head: Uint8Array): string {
    const pathSlice = this.writeString(path);
    const headSlice = this.writeBytes(head);
    let reply: LanguageReply;
    try {
      const code = this.exports.tkoc_language(
        pathSlice.ptr,
        pathSlice.len,
        headSlice.ptr,
        headSlice.len
      );
      reply = this.readReply<LanguageReply>("tkoc_language", code);
    } finally {
      this.free(pathSlice);
      this.free(headSlice);
    }
    if (!reply.ok || typeof reply.language !== "string") {
      throw new Error(reply.error || "tkoc_language 失败");
    }
    return reply.language;
  }

  /**
   * Copy bytes into freshly allocated wasm memory. The buffer is re-read
   * after every allocation because tkoc_alloc may grow (and detach) it.
   */
  private writeBytes(bytes: Uint8Array): Slice {
    if (bytes.byteLength === 0) return { ptr: 0, len: 0 };
    const ptr = this.exports.tkoc_alloc(bytes.byteLength);
    if (!ptr) throw new Error("tkoc_alloc 返回 0");
    new Uint8Array(this.exports.memory.buffer, ptr, bytes.byteLength).set(bytes);
    return { ptr, len: bytes.byteLength };
  }

  private writeString(text: string): Slice {
    return this.writeBytes(this.encoder.encode(text));
  }

  private free(slice: Slice): void {
    if (slice.len > 0) this.exports.tkoc_free(slice.ptr, slice.len);
  }

  /** Decode the static output buffer; must run before the next ABI call. */
  private readReply<T extends Reply>(fn: string, code: number): T {
    const ptr = this.exports.tkoc_out_ptr();
    const len = this.exports.tkoc_out_len();
    if (!len) throw new Error(`${fn} 没有输出（返回码 ${code}）`);
    const text = this.decoder.decode(new Uint8Array(this.exports.memory.buffer, ptr, len));
    let json: unknown;
    try {
      json = JSON.parse(text);
    } catch {
      throw new Error(`${fn} 的输出不是 JSON：${text.slice(0, 200)}`);
    }
    if (!json || typeof json !== "object" || Array.isArray(json)) {
      throw new Error(`${fn} 的输出不是对象`);
    }
    const reply = json as T;
    if (typeof reply.ok !== "boolean") throw new Error(`${fn} 的输出缺少 ok`);
    if (!reply.ok && typeof reply.error !== "string") {
      reply.error = `${fn} 失败（返回码 ${code}）`;
    }
    return reply;
  }
}
