import crypto from 'node:crypto';

export const WASI_MODULE = 'wasi_snapshot_preview1';
export const WASIX_MODULE = 'wasix_32v1';

export const REQUIRED_ABI_EXPORTS = [
  'tkoc_alloc',
  'tkoc_free',
  'tkoc_init',
  'tkoc_count_file',
  'tkoc_language',
  'tkoc_out_ptr',
  'tkoc_out_len'
];

// Instantiate the wasm with browser-style WASI stubs. Every import from
// wasi_snapshot_preview1 becomes a function; random_get is served from
// crypto.getRandomValues and every other call records itself and returns
// ENOSYS so that ABI tests can prove no host syscall is needed.
export function instantiateAbi(wasmBytesOrModule) {
  const module = wasmBytesOrModule instanceof WebAssembly.Module
    ? wasmBytesOrModule
    : new WebAssembly.Module(wasmBytesOrModule);
  const importDescriptions = WebAssembly.Module.imports(module);
  const exportDescriptions = WebAssembly.Module.exports(module);
  const calls = Object.create(null);
  let memory = null;
  const namespaces = {
    [WASI_MODULE]: Object.create(null),
    [WASIX_MODULE]: Object.create(null)
  };
  for (const entry of importDescriptions) {
    const key = entry.module + '.' + entry.name;
    const wasi = namespaces[entry.module];
    if (!wasi) {
      throw new Error('unsupported import namespace: ' + key);
    }
    if (entry.kind !== 'function') {
      throw new Error('unsupported non-function import: ' + key);
    }
    wasi[entry.name] = (...args) => {
      calls[entry.name] = (calls[entry.name] || 0) + 1;
      if (entry.name === 'random_get') {
        if (!memory) return 52;
        const buf = args[0] >>> 0;
        const len = args[1] >>> 0;
        if (len === 0) return 0;
        const view = new Uint8Array(memory.buffer, buf, len);
        for (let offset = 0; offset < len; offset += 65536) {
          crypto.getRandomValues(view.subarray(offset, Math.min(len, offset + 65536)));
        }
        return 0;
      }
      if (entry.name === 'proc_exit') {
        throw new Error('proc_exit(' + args[0] + ') called');
      }
      return 52;
    };
  }
  const instance = new WebAssembly.Instance(module, namespaces);
  const rawExports = instance.exports;
  if (!(rawExports.memory instanceof WebAssembly.Memory)) {
    throw new Error('wasm module does not export memory');
  }
  memory = rawExports.memory;
  return new Abi(instance, { calls, importDescriptions, exportDescriptions, module });
}

export class Abi {
  constructor(instance, probe) {
    this.instance = instance;
    this.exports = instance.exports;
    this.probe = probe;
    this.encoder = new TextEncoder();
    this.decoder = new TextDecoder('utf-8', { fatal: true });
  }

  resetWasiCalls() {
    for (const key of Object.keys(this.probe.calls)) delete this.probe.calls[key];
  }

  wasiCalls() {
    return { ...this.probe.calls };
  }

  allocBytes(bytes) {
    const data = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    if (data.byteLength === 0) return { ptr: 0, len: 0 };
    const ptr = this.exports.tkoc_alloc(data.byteLength) >>> 0;
    if (ptr === 0) throw new Error('tkoc_alloc(' + data.byteLength + ') returned 0');
    new Uint8Array(this.exports.memory.buffer, ptr, data.byteLength).set(data);
    return { ptr, len: data.byteLength };
  }

  allocString(text) {
    return this.allocBytes(this.encoder.encode(text));
  }

  free(slice) {
    if (slice && slice.len > 0) this.exports.tkoc_free(slice.ptr, slice.len);
  }

  readOutput() {
    const ptr = this.exports.tkoc_out_ptr() >>> 0;
    const len = this.exports.tkoc_out_len() >>> 0;
    if (len === 0) throw new Error('output buffer is empty');
    if (ptr + len > this.exports.memory.buffer.byteLength) {
      throw new Error('output buffer is out of bounds');
    }
    const bytes = new Uint8Array(this.exports.memory.buffer, ptr, len);
    const text = this.decoder.decode(bytes);
    let json;
    try {
      json = JSON.parse(text);
    } catch {
      throw new Error('output is not valid JSON: ' + text.slice(0, 200));
    }
    return { ptr, len, text, json };
  }

  parseReturn(code) {
    const out = this.readOutput();
    return { code, ...out };
  }

  invoke(fnName, ...args) {
    const fn = this.exports[fnName];
    if (typeof fn !== 'function') throw new Error('missing export ' + fnName);
    const code = fn(...args);
    return this.parseReturn(code);
  }

  // Host-side helper: allocate name/tokenizer/mode, call, read JSON, free.
  init(name, tokenizerBytes, mode = 'all') {
    const nameSlice = this.allocString(name);
    const tokSlice = this.allocBytes(tokenizerBytes);
    const modeSlice = this.allocString(mode);
    try {
      const code = this.exports.tkoc_init(
        nameSlice.ptr, nameSlice.len,
        tokSlice.ptr, tokSlice.len,
        modeSlice.ptr, modeSlice.len
      );
      return this.parseReturn(code);
    } finally {
      this.free(nameSlice);
      this.free(tokSlice);
      this.free(modeSlice);
    }
  }

  countFile(filePath, data) {
    const pathSlice = this.allocString(filePath);
    const dataSlice = this.allocBytes(data);
    try {
      const code = this.exports.tkoc_count_file(
        pathSlice.ptr, pathSlice.len, dataSlice.ptr, dataSlice.len
      );
      return this.parseReturn(code);
    } finally {
      this.free(pathSlice);
      this.free(dataSlice);
    }
  }

  language(filePath, head = new Uint8Array(0)) {
    const pathSlice = this.allocString(filePath);
    const headSlice = this.allocBytes(head);
    try {
      const code = this.exports.tkoc_language(
        pathSlice.ptr, pathSlice.len, headSlice.ptr, headSlice.len
      );
      return this.parseReturn(code);
    } finally {
      this.free(pathSlice);
      this.free(headSlice);
    }
  }
}
