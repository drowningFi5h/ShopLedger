import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  server: {
    port: 5173,
    strictPort: true,
    proxy: { "/api": "http://127.0.0.1:4319" },
    watch: { ignored: ["**/target/**", "**/crates/**", "**/src-tauri/**"] },
  },
  build: { target: "es2022", chunkSizeWarningLimit: 600 },
});
