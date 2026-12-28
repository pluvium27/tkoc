import { defineConfig } from "vitest/config";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// `base` has to stay an absolute path (the default "/"). The worker resolves
// tkoc.wasm from BASE_URL without a document, so a relative "./" base would
// point at the worker chunk directory instead of the site root.
export default defineConfig({
  base: "/",
  plugins: [svelte()],
  worker: { format: "es" },
  build: {
    target: "es2022",
    chunkSizeWarningLimit: 1500
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"]
  }
});
