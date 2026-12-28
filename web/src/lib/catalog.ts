import type { Catalog, TokenizerModel, TokenizerProvider } from "./types";

/** Fetch and validate tokenizers/catalog.json. */

export async function fetchCatalog(url: string): Promise<Catalog> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return normalizeCatalog(await response.json());
}

export function normalizeCatalog(json: unknown): Catalog {
  if (!json || typeof json !== "object") throw new Error("catalog 不是对象");
  const raw = json as { version?: unknown; providers?: unknown };
  if (!Array.isArray(raw.providers)) throw new Error("catalog 缺少 providers");
  const providers = raw.providers.map(normalizeProvider);
  return { version: typeof raw.version === "number" ? raw.version : 1, providers };
}

function normalizeProvider(value: unknown): TokenizerProvider {
  if (!value || typeof value !== "object") throw new Error("catalog 的 provider 无效");
  const raw = value as Record<string, unknown>;
  if (typeof raw.id !== "string" || typeof raw.name !== "string" || !Array.isArray(raw.models)) {
    throw new Error("catalog 的 provider 缺少 id/name/models");
  }
  return {
    id: raw.id,
    name: raw.name,
    defaultExpanded: raw.defaultExpanded === true,
    models: raw.models.map(normalizeModel)
  };
}

function normalizeModel(value: unknown): TokenizerModel {
  if (!value || typeof value !== "object") throw new Error("catalog 的 model 无效");
  const raw = value as Record<string, unknown>;
  if (typeof raw.id !== "string" || typeof raw.name !== "string" || typeof raw.path !== "string") {
    throw new Error("catalog 的 model 缺少 id/name/path");
  }
  return {
    id: raw.id,
    name: raw.name,
    path: raw.path,
    size: typeof raw.size === "number" ? raw.size : undefined,
    downloadSize: typeof raw.downloadSize === "number" ? raw.downloadSize : undefined,
    sha256: typeof raw.sha256 === "string" ? raw.sha256 : undefined,
    defaultChecked: raw.defaultChecked === true
  };
}
