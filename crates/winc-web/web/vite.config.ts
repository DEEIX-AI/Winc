import fs from "node:fs";
import path from "node:path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

/**
 * Strips legacy .ttf/.woff sources from katex.min.css and keeps only .woff2
 * (inlined as data URIs) so dist/ stays strictly {index.html, app.js, app.css}
 * for Rust include_bytes! embedding while keeping crisp offline KaTeX math rendering.
 */
function katexWoff2Only(): Plugin {
  return {
    name: "katex-woff2-only",
    enforce: "pre",
    load(id) {
      if (!id.endsWith("katex/dist/katex.min.css")) return null;
      const dir = path.dirname(id);
      let css = fs.readFileSync(id, "utf8");
      css = css.replace(/src:([^;]+);/g, (_match, sources: string) => {
        const woff2 = sources.match(/url\((fonts\/[^)]+\.woff2)\)\s*format\("woff2"\)/);
        if (!woff2) return `src:${sources};`;
        const fontPath = path.join(dir, woff2[1]);
        const b64 = fs.readFileSync(fontPath).toString("base64");
        return `src:url(data:font/woff2;base64,${b64}) format("woff2");`;
      });
      return css;
    },
  };
}

// 构建产物文件名固定为 index.html / app.js / app.css，由 Rust 端 include_bytes! 内嵌。
export default defineConfig({
  base: "/",
  plugins: [katexWoff2Only(), react()],
  build: {
    outDir: "dist",
    emptyOutDir: true,
    cssCodeSplit: false,
    rollupOptions: {
      output: {
        inlineDynamicImports: true,
        entryFileNames: "app.js",
        chunkFileNames: "app.[name].js",
        assetFileNames: "app.[ext]",
      },
    },
  },
  server: {
    proxy: {
      "/api": "http://127.0.0.1:8080",
      "/ws": { target: "ws://127.0.0.1:8080", ws: true },
    },
  },
});
