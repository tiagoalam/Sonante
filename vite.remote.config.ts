import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  root: "src-tauri/remote-web-ui",
  base: "/",
  plugins: [react()],
  clearScreen: false,
  build: {
    outDir: "../remote-web",
    emptyOutDir: true,
    assetsDir: ".",
    rollupOptions: {
      output: {
        entryFileNames: "app.js",
        chunkFileNames: "chunk-[name].js",
        assetFileNames: (asset) =>
          asset.name?.endsWith(".css") ? "style.css" : "asset-[name][extname]",
      },
    },
  },
});
