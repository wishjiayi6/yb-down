import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import { resolve } from "node:path";

export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  resolve: {
    extensions: [".ts", ".tsx", ".mts", ".js", ".jsx", ".mjs", ".json", ".vue"]
  },
  server: {
    port: 1430,
    strictPort: true
  },
  envPrefix: ["VITE_", "TAURI_"],
  build: {
    target: ["es2020", "chrome105", "safari13"],
    rollupOptions: {
      input: {
        main: resolve(__dirname, "index.html"),
        downloadDialog: resolve(__dirname, "download-dialog.html"),
        completionToast: resolve(__dirname, "completion-toast.html")
      }
    }
  }
});
