import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Tauri serves the built assets from the binary; relative base is required.
export default defineConfig({
  plugins: [svelte()],
  base: "./",
  clearScreen: false,
  server: {
    port: 5183,
    strictPort: true,
  },
  build: {
    target: "safari15",
    minify: "esbuild",
    sourcemap: false,
    assetsInlineLimit: 8192,
  },
});
