import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import { resolve } from "node:path";

// Tauri expects a fixed port in dev
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [vue()],
  base: "./",
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    target: ["es2022", "chrome100", "safari15"],
    rollupOptions: {
      input: {
        main: resolve(__dirname, "index.html"),
        capture: resolve(__dirname, "capture.html"),
        card: resolve(__dirname, "card.html"),
        reminder: resolve(__dirname, "reminder.html"),
        review: resolve(__dirname, "review.html"),
      },
    },
  },
});
