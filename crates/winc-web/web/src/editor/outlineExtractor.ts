import type { OutlineSymbol } from "../types";

/** Lightweight fallback outline extractor for Markdown, TS/JS, Rust, Python, Go, CSS. */
export function extractOutline(name: string, content: string): OutlineSymbol[] {
  const lower = name.toLowerCase();
  const lines = content.split("\n");
  const out: OutlineSymbol[] = [];

  if (lower.endsWith(".md") || lower.endsWith(".markdown") || lower.endsWith(".mdx")) {
    let inFence = false;
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      if (/^```/.test(line.trim())) {
        inFence = !inFence;
        continue;
      }
      if (inFence) continue;
      const m = line.match(/^(#{1,6})\s+(.+?)\s*#*$/);
      if (m) {
        out.push({
          name: m[2],
          kind: "heading",
          line: i,
          endLine: i,
          children: [],
        });
      }
    }
    return out;
  }

  const patterns: { re: RegExp; kind: OutlineSymbol["kind"] }[] = [
    { re: /^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)/, kind: "function" },
    { re: /^\s*(?:pub(?:\([^)]*\))?\s+)?struct\s+(\w+)/, kind: "struct" },
    { re: /^\s*(?:pub(?:\([^)]*\))?\s+)?enum\s+(\w+)/, kind: "enum" },
    { re: /^\s*(?:pub(?:\([^)]*\))?\s+)?trait\s+(\w+)/, kind: "interface" },
    { re: /^\s*impl(?:<[^>]*>)?\s+(\w+)/, kind: "class" },
    { re: /^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s+(\w+)/, kind: "function" },
    { re: /^\s*(?:export\s+)?(?:abstract\s+)?class\s+(\w+)/, kind: "class" },
    { re: /^\s*(?:export\s+)?interface\s+(\w+)/, kind: "interface" },
    { re: /^\s*(?:export\s+)?type\s+(\w+)\s*=/, kind: "struct" },
    { re: /^\s*(?:export\s+)?const\s+(\w+)\s*=\s*(?:async\s*)?\(/, kind: "function" },
    { re: /^\s*(?:async\s+)?def\s+(\w+)\s*\(/, kind: "function" },
    { re: /^\s*func\s+(?:\([^)]*\)\s+)?(\w+)\s*\(/, kind: "function" },
    { re: /^\s*type\s+(\w+)\s+(?:struct|interface)/, kind: "struct" },
  ];

  for (let i = 0; i < lines.length && out.length < 250; i++) {
    const line = lines[i];
    for (const p of patterns) {
      const m = line.match(p.re);
      if (m && m[1]) {
        out.push({ name: m[1], kind: p.kind, line: i, endLine: i, children: [] });
        break;
      }
    }
  }
  return out;
}
