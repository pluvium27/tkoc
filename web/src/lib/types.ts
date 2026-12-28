/** Shapes shared between the catalog, the worker protocol and the UI. */

export interface TokenizerModel {
  id: string;
  name: string;
  path: string;
  size?: number;
  /** Size of the static asset as transferred (gzip archive), when compressed. */
  downloadSize?: number;
  sha256?: string;
  defaultChecked?: boolean;
}

export interface TokenizerProvider {
  id: string;
  name: string;
  defaultExpanded?: boolean;
  models: TokenizerModel[];
}

export interface Catalog {
  version: number;
  providers: TokenizerProvider[];
}

/** `info` of a successful tkoc_init. */
export interface TokenizerInfo {
  name: string;
  sha256: string;
  vocabSize: number;
  mergeCount: number;
  addedTokens: number;
}

/** `result` of a successful tkoc_count_file. */
export interface CountFileResult {
  path: string;
  language: string;
  bytes: number;
  tokens: number;
  /** Present and true only for binary files. */
  binary?: boolean;
}

export type Style = "cloc" | "markdown" | "html";
