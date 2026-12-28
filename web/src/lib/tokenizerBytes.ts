import { assetUrl } from "./config";
import { getCachedBytes, putCachedTokenizer } from "./idb";
import { sha256Matches } from "./sha";
import type { TokenizerModel } from "./types";

export interface TokenizerProgress {
  loaded: number;
  total: number | null;
  bytesPerSecond: number;
}

/**
 * Uncompressed JSON bytes of a built-in tokenizer: IndexedDB first (keyed and
 * verified by the catalog's sha256), then a lazy fetch of the static file.
 * Built-in files are gzip-compressed; the browser decompresses them before
 * hashing and caching, so callers and IndexedDB always see the original JSON.
 */
export async function loadBuiltinBytes(
  model: TokenizerModel,
  onProgress?: (progress: TokenizerProgress) => void
): Promise<ArrayBuffer> {
  const expected = model.sha256;

  if (expected) {
    const cached = await getCachedBytes(expected);
    if (cached && (await sha256Matches(cached, expected))) return cached;
  }

  const url = assetUrl(model.path);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`下载 ${model.path} 失败：HTTP ${response.status}`);
  const headerSize = Number(response.headers.get("content-length"));
  const contentEncoding = response.headers.get("content-encoding");
  // When the server sets Content-Encoding, fetch() has already decoded the
  // response body, so progress is in uncompressed bytes. Otherwise the
  // transfer total is the compressed asset's size.
  const total = contentEncoding
    ? (model.size ?? null)
    : Number.isFinite(headerSize) && headerSize > 0
      ? headerSize
      : (model.path.endsWith(".gz") ? model.downloadSize : undefined) ?? model.size ?? null;
  // If the server decoded via Content-Encoding, the stream counts decoded JSON
  // bytes. Scale those counts to the compressed file size so the progress text
  // and the final ✓ download size use the same unit as catalog.downloadSize.
  const progressScale =
    contentEncoding && model.size && model.downloadSize ? model.downloadSize / model.size : 1;
  const progress = onProgress
    ? (value: TokenizerProgress) => {
        if (progressScale === 1) {
          onProgress(value);
          return;
        }
        onProgress({
          loaded: Math.min(value.loaded * progressScale, model.downloadSize ?? Infinity),
          total: value.total === null ? null : value.total * progressScale,
          bytesPerSecond: value.bytesPerSecond * progressScale
        });
      }
    : undefined;
  let bytes = await readResponse(response, total, progress);
  if (isGzip(bytes)) bytes = await gunzip(bytes, model.path);

  if (expected) {
    if (!(await sha256Matches(bytes, expected))) {
      throw new Error(`${model.path} 的 SHA-256 与 catalog 不一致`);
    }
    await putCachedTokenizer({
      key: expected,
      name: model.name,
      size: bytes.byteLength,
      addedAt: Date.now(),
      local: false,
      bytes
    });
  }
  return bytes;
}

function isGzip(bytes: ArrayBuffer): boolean {
  const head = new Uint8Array(bytes, 0, Math.min(2, bytes.byteLength));
  return head.length === 2 && head[0] === 0x1f && head[1] === 0x8b;
}

async function gunzip(bytes: ArrayBuffer, path: string): Promise<ArrayBuffer> {
  if (typeof DecompressionStream === "undefined") {
    throw new Error(`${path} 使用 gzip 压缩，但当前浏览器不支持 DecompressionStream`);
  }
  try {
    const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"));
    return await new Response(stream).arrayBuffer();
  } catch (err) {
    const detail = err instanceof Error ? err.message : String(err);
    throw new Error(`解压 ${path} 失败：${detail}`);
  }
}

async function readResponse(
  response: Response,
  total: number | null,
  onProgress?: (progress: TokenizerProgress) => void
): Promise<ArrayBuffer> {
  if (!onProgress) return response.arrayBuffer();

  const reader = response.body?.getReader();
  if (!reader) {
    const bytes = await response.arrayBuffer();
    onProgress({ loaded: bytes.byteLength, total, bytesPerSecond: 0 });
    return bytes;
  }

  const startedAt = performance.now();
  let lastReport = startedAt;
  let loaded = 0;
  const chunks: Uint8Array[] = [];
  const report = (force: boolean): void => {
    const now = performance.now();
    if (!force && now - lastReport < 100) return;
    lastReport = now;
    const elapsed = Math.max((now - startedAt) / 1000, 0.001);
    onProgress({ loaded, total, bytesPerSecond: loaded / elapsed });
  };

  report(true);
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if (value && value.byteLength > 0) {
      chunks.push(value);
      loaded += value.byteLength;
    }
    report(false);
  }
  report(true);

  const merged = new Uint8Array(loaded);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return merged.buffer;
}
