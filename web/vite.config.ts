/// <reference types="vitest" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  server: {
    port: 5173,
    // In development the Rust server runs on 8080 (docker compose up db app, or cargo run).
    proxy: { "/api": { target: "http://localhost:8080", changeOrigin: true } },
  },
  build: { sourcemap: true },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    css: false,
    env: { TZ: "America/New_York" },
  },
});
