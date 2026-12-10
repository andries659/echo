import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// `tauri android dev` sets TAURI_DEV_HOST to this PC's network address so the
// phone can load the dev server; desktop dev leaves it unset (localhost only).
declare const process: { env: Record<string, string | undefined> }; // avoids pulling in @types/node
const host = process.env.TAURI_DEV_HOST;
// Desktop dev uses 1420 (HMR 1421). `tauri android dev` runs its own server on
// 1430 (HMR 1431), set in tauri.android.conf.json, so both can run together.
const port = Number(process.env.ECHO_DEV_PORT) || 1420;

// Tauri expects a fixed port and must see Rust-side errors in the terminal.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: {
    port,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: port + 1 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    target: "es2022",
    sourcemap: false,
  },
});
