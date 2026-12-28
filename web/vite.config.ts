import { fileURLToPath } from "node:url";
import fs from "node:fs";
import path from "node:path";
import { defineConfig } from "vitest/config";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import type { Plugin } from "vite";

// Build outputs live in the repository-level build/ directory. In dev, serve
// the generated wasm from there; on build, emit it at the site root so the
// page and CLI still get /tkoc.wasm.
const repoRoot = fileURLToPath(new URL("..", import.meta.url));
const wasmFile = path.join(repoRoot, "build", "tkoc.wasm");

function tkocBuildAssets(): Plugin {
  return {
    name: "tkoc-build-assets",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        if (req.url?.split("?")[0] !== "/tkoc.wasm") return next();
        if (!fs.existsSync(wasmFile)) {
          res.statusCode = 404;
          res.end("tkoc.wasm is missing; run `just wasm` first");
          return;
        }
        res.setHeader("Content-Type", "application/wasm");
        res.setHeader("Cache-Control", "no-store");
        fs.createReadStream(wasmFile).pipe(res);
      });
    },
    generateBundle() {
      if (!fs.existsSync(wasmFile)) {
        throw new Error("tkoc-build-assets: build/tkoc.wasm is missing; run `just wasm` first");
      }
      this.emitFile({ type: "asset", fileName: "tkoc.wasm", source: fs.readFileSync(wasmFile) });
    },
  };
}

// `base` has to stay an absolute path (the default "/"). The worker resolves
// tkoc.wasm from BASE_URL without a document, so a relative "./" base would
// point at the worker chunk directory instead of the site root.
export default defineConfig({
  base: "/",
  plugins: [svelte(), tkocBuildAssets()],
  worker: { format: "es" },
  server: { fs: { allow: [repoRoot] } },
  build: {
    target: "es2022",
    chunkSizeWarningLimit: 1500,
    outDir: "../build/web",
    emptyOutDir: true,
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"],
  },
});
