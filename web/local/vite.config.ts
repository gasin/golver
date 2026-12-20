import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// 開発時は Vite (5173)。API はバックエンド (3000) へプロキシ。
export default defineConfig({
  plugins: [react()],
  server: {
    port: 5173,
    proxy: {
      "/api": {
        target: "http://127.0.0.1:3000",
        changeOrigin: true,
      },
    },
  },
});
