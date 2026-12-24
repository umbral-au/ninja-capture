import { resolve } from "node:path";
import { defineConfig } from "vite";
import { named } from "./scripts/page-notices.mjs";

// The editor (index.html), the region-selection overlay, the shelf and the
// island. Tauri opens each page by path, so all of them must be Rollup inputs.
export default defineConfig({
  // Tauri owns the console output; Vite clearing it hides Rust panics.
  clearScreen: false,
  plugins: [named()],
  server: {
    port: 1430,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "chrome110",
    rollupOptions: {
      input: {
        editor: resolve(__dirname, "index.html"),
        overlay: resolve(__dirname, "overlay.html"),
        shelf: resolve(__dirname, "shelf.html"),
        island: resolve(__dirname, "island.html"),
      },
    },
  },
});
