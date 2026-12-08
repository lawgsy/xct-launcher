import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
// @ts-expect-error type error without @types/node package
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

// import { resolve } from "path";
// import { fileURLToPath, URL } from "node:url";

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [react()],

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
  
  build: {
    rollupOptions: {
      input: {
        // main: resolve(__dirname, "index.html"),
        // splash: resolve(__dirname, "splash.html"),
        // main: new URL("./index.html", import.meta.url),
        // splash: new URL("./splash.html", import.meta.url),
        main: "./index.html",
        splash: "./splash.html",
      },
    },
  },
}));
