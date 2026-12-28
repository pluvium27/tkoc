/**
 * IndexedDB cache for tokenizer bytes, keyed by SHA-256.
 *
 * Metadata lives in its own store so the startup list of locally added
 * tokenizers never has to read the (multi-megabyte) byte records.
 * Every function fails soft: the cache is an optimisation, not a requirement.
 */

const DB_NAME = "tkoc-web";
const DB_VERSION = 1;
const STORE_BYTES = "tokenizer-bytes";
const STORE_META = "tokenizer-meta";

export interface TokenizerMeta {
  key: string;
  name: string;
  size: number;
  addedAt: number;
  local: boolean;
}

export interface TokenizerRecord extends TokenizerMeta {
  bytes: ArrayBuffer;
}

let dbPromise: Promise<IDBDatabase> | null = null;

export function idbAvailable(): boolean {
  try {
    return typeof indexedDB !== "undefined" && indexedDB !== null;
  } catch {
    return false;
  }
}

function openDb(): Promise<IDBDatabase> {
  if (dbPromise) return dbPromise;
  dbPromise = new Promise<IDBDatabase>((resolve, reject) => {
    if (!idbAvailable()) {
      reject(new Error("当前环境不支持 IndexedDB"));
      return;
    }
    const request = indexedDB.open(DB_NAME, DB_VERSION);
    request.onupgradeneeded = () => {
      const db = request.result;
      for (const store of [STORE_BYTES, STORE_META]) {
        if (!db.objectStoreNames.contains(store)) db.createObjectStore(store);
      }
    };
    request.onsuccess = () => {
      const db = request.result;
      db.onversionchange = () => {
        db.close();
        dbPromise = null;
      };
      db.onclose = () => {
        dbPromise = null;
      };
      resolve(db);
    };
    request.onerror = () => {
      dbPromise = null;
      reject(request.error ?? new Error("无法打开 IndexedDB"));
    };
    request.onblocked = () => {
      dbPromise = null;
      reject(new Error("IndexedDB 被其他标签页占用"));
    };
  });
  return dbPromise;
}

function request<T>(
  db: IDBDatabase,
  storeName: string,
  mode: IDBTransactionMode,
  run: (store: IDBObjectStore) => IDBRequest<T>
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    let req: IDBRequest<T>;
    try {
      req = run(db.transaction(storeName, mode).objectStore(storeName));
    } catch (err) {
      reject(err);
      return;
    }
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error("IndexedDB 请求失败"));
  });
}

export async function getCachedBytes(key: string): Promise<ArrayBuffer | null> {
  try {
    const db = await openDb();
    const value = await request<ArrayBuffer | undefined>(db, STORE_BYTES, "readonly", (store) =>
      store.get(key)
    );
    return value instanceof ArrayBuffer ? value : null;
  } catch {
    return null;
  }
}

export async function putCachedTokenizer(record: TokenizerRecord): Promise<boolean> {
  try {
    const db = await openDb();
    const { bytes, ...meta } = record;
    await request(db, STORE_BYTES, "readwrite", (store) => store.put(bytes, record.key));
    await request(db, STORE_META, "readwrite", (store) => store.put(meta, record.key));
    return true;
  } catch {
    return false;
  }
}

export async function deleteCachedTokenizer(key: string): Promise<void> {
  try {
    const db = await openDb();
    await request(db, STORE_BYTES, "readwrite", (store) => store.delete(key));
    await request(db, STORE_META, "readwrite", (store) => store.delete(key));
  } catch {
    /* nothing to clean up */
  }
}

export async function listCachedMeta(): Promise<TokenizerMeta[]> {
  try {
    const db = await openDb();
    const values = await request<unknown[]>(db, STORE_META, "readonly", (store) =>
      store.getAll()
    );
    return values.filter(isMeta);
  } catch {
    return [];
  }
}

/** Keys that have cached metadata (built-in and local). */
export async function listCachedKeys(): Promise<Set<string>> {
  try {
    const db = await openDb();
    const keys = await request<IDBValidKey[]>(db, STORE_META, "readonly", (store) =>
      store.getAllKeys()
    );
    return new Set(keys.filter((key): key is string => typeof key === "string"));
  } catch {
    return new Set();
  }
}

function isMeta(value: unknown): value is TokenizerMeta {
  if (!value || typeof value !== "object") return false;
  const meta = value as Partial<TokenizerMeta>;
  return typeof meta.key === "string" && typeof meta.name === "string" && meta.local === true;
}
