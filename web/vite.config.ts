import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Build outputs live in the repository-level build/ directory.
const repoRoot = fileURLToPath(new URL("..", import.meta.url));

// `base` has to stay an absolute path (the default "/"). The worker resolves
// tkoc.wasm from BASE_URL without a document, so a relative "./" base would
// point at the worker chunk directory instead of the site root.
export default defineConfig({
  base: "/",
  plugins: [svelte()],
  worker: { format: "es" },
  server: { fs: { allow: [repoRoot] } },
  build: {
    target: "es2022",
    chunkSizeWarningLimit: 1500,
    outDir: "../build/web",
    emptyOutDir: true,
    rolldownOptions: {
      output: {
        assetFileNames: (asset) => {
          const files = [...asset.names, ...asset.originalFileNames];
          return files.some((name) => name.endsWith(".wasm"))
            ? "tkoc.wasm"
            : "assets/[name]-[hash][extname]";
        },
      },
    },
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"],
  },
});
