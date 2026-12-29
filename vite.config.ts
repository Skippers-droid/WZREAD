import { defineConfig } from "vite"
import react from "@vitejs/plugin-react"
import path from "path"

const host = process.env.TAURI_DEV_HOST

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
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
      ignored: ["**/src-tauri/**", "**/.agents/**", "**/.opencode/**", "**/.kiro/**", "**/.claude/**", "**/.grok/**", "**/.git/**"],
    },
  },
  resolve: {
    alias: {
      "~": path.resolve(__dirname, "src"),
      "~/components": path.resolve(__dirname, "src/components"),
      "@tauri-apps/api/core": path.resolve(__dirname, "src/api/invoke-shim.ts"),
    },
  },
  build: {
    rollupOptions: {
      output: {
        manualChunks: {
          vendor: ["react", "react-dom", "react-router-dom"],
          mui: ["@mui/material", "@mui/icons-material", "@emotion/react", "@emotion/styled"],
          query: ["@tanstack/react-query"],
          motion: ["framer-motion"],
          i18n: ["i18next", "react-i18next"],
        },
      },
    },
    chunkSizeWarningLimit: 1000,
    minify: "esbuild",
    cssCodeSplit: true,
    brotliSize: false,
    reportCompressedSize: false,
  },
  esbuild: {
    drop: ["console"],
  },
})