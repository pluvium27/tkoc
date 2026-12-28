/**
 * Strings and limits that the Lead may change after the wasm/CLI are verified.
 * Every placeholder that is not part of the confirmed page design lives here.
 */

/**
 * Public origin of the page currently serving the app. The static bundle can be
 * hosted anywhere (Vercel, IGA Pages, a preview domain), so the site URL comes
 * from the browser at runtime instead of being baked into the build.
 * Browser-only: the CLI receives the same value through TKOC_SITE.
 */
export function siteOrigin(): string {
  const origin = typeof window === "undefined" ? "" : window.location.origin;
  if (!origin || origin === "null") {
    throw new Error("siteOrigin() is only available in the browser");
  }
  return origin;
}

/**
 * One-line command shown under “在命令行使用：”.
 *
 * `webcPath` is the Vite-hashed `.webc` asset. wasmer caches remote packages
 * by URL, so the hash in the filename makes every rebuild a fresh download.
 * The CLI cannot see window.location, so the page passes this site explicitly;
 * tkoc.wasm then fetches the catalog and tokenizers from that same origin.
 * WASI networking must be enabled with --net. `--volume .:/cwd` mounts the
 * host's current directory for WASI preview 1 (whose initial cwd is `/`, so
 * using `.` would scan the guest root instead).
 */
export function cliCommandFor(site: string, webcPath: string): string {
  const origin = site.replace(/\/+$/, "");
  const webc = webcPath.startsWith("/") ? webcPath : `/${webcPath}`;
  return `wasmer run --net --env TKOC_SITE=${origin} --volume .:/cwd ${origin}${webc} -- --tokenizer interactive /cwd`;
}

/**
 * Prompt shown under the CLI command for handing the task to an AI agent.
 * The site URL is the same runtime origin passed to the CLI above.
 */
export function agentPromptFor(site: string): string {
  const origin = site.replace(/\/+$/, "");
  return [
    "安装 tkoc, 以便你快速统计文件或目录的 token 量. 这可用于统计代码与模块对于 LLM 的信息量, 从而避免读入大量文件, 并在用户需要时作为依据(或和 cloc 等工具对照).",
    `阅读 ${origin} 上的 "在命令行中使用" 说明并按照它操作; 如果该页面无法打开, 向用户求助.`,
    "说明: 该分词器使用 wasm 技术优化"
  ].join("\n");
}

/** Project license, linked from the footer (only the license name is a link). */
export const LICENSE_PREFIX = "licensed under ";
export const LICENSE_LABEL = "MITNC-1.0";
export const LICENSE_PATH = "/LICENSE";

/** Corner ribbon. */
export const GITHUB_URL = "https://github.com/pluvium27/tkoc";
export const GITHUB_REPO_LABEL = GITHUB_URL.replace(/^https?:\/\//, "").replace(/\/+$/, "");

/** Fixed page copy (docs §6). */
export const SITE_TITLE = "tkoc";
export const SITE_SUBTITLE = "文件 token 用量统计";

/** Files larger than this are skipped and counted as ignored (same rule as the CLI). */
export const MAX_FILE_BYTES = 32 * 1024 * 1024;
export const MAX_FILE_LABEL = "32 MiB";

/** Bytes of file content handed to tkoc_language. */
export const LANGUAGE_HEAD_BYTES = 1024;

/** Worker pool size: min(4, max(1, hardwareConcurrency - 1)). */
export function defaultPoolSize(hardwareConcurrency?: number): number {
  const reported =
    hardwareConcurrency ??
    (typeof navigator !== "undefined" ? navigator.hardwareConcurrency : 0) ??
    0;
  return Math.min(4, Math.max(1, (reported || 2) - 1));
}

/**
 * Resolve a path below the site base (Vite `base`). Main thread only: the
 * worker gets the wasm URL from the main thread instead.
 */
export function assetUrl(path: string): string {
  const base = import.meta.env?.BASE_URL || "./";
  const documentBase =
    typeof document !== "undefined"
      ? document.baseURI
      : typeof self !== "undefined"
        ? self.location.href
        : "http://localhost/";
  return new URL(base + path, documentBase).href;
}
