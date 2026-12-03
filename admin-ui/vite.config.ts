import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

const target = process.env.VIBE_ADMIN_API ?? "http://localhost:8080";
const proxied = ["/admin/api", "/media", "/files", "/source.json", "/games", "/health"];

export default defineConfig({
  base: "/admin/",
  plugins: [svelte()],
  server: {
    port: 5174,
    strictPort: false,
    proxy: Object.fromEntries(proxied.map((p) => [p, { target, changeOrigin: false }])),
  },
  worker: { format: "es" },
  build: {
    target: "es2022",
    sourcemap: false,
    // Keine Inline-Skripte/-Module (CSP: script-src 'self').
    modulePreload: { polyfill: false },
    assetsInlineLimit: 0,
    chunkSizeWarningLimit: 800,
  },
});
