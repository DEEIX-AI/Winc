import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { tags as t } from "@lezer/highlight";
import { EditorView } from "@codemirror/view";
import type { Extension } from "@codemirror/state";
import { javascript } from "@codemirror/lang-javascript";
import { json } from "@codemirror/lang-json";
import { python } from "@codemirror/lang-python";
import { markdown } from "@codemirror/lang-markdown";
import { html } from "@codemirror/lang-html";
import { css } from "@codemirror/lang-css";
import { rust } from "@codemirror/lang-rust";
import { go } from "@codemirror/lang-go";
import { cpp } from "@codemirror/lang-cpp";
import { java } from "@codemirror/lang-java";
import { yaml } from "@codemirror/lang-yaml";
import { sql } from "@codemirror/lang-sql";
import { xml } from "@codemirror/lang-xml";
import { php } from "@codemirror/lang-php";
import type { Palette } from "../types";

export function languageNameFor(name: string): string {
  const lower = name.toLowerCase();
  if (lower === "dockerfile") return "Dockerfile";
  if (lower === "makefile") return "Makefile";
  if (lower.startsWith(".env")) return "Dotenv";
  if (lower.startsWith(".git")) return "Git Config";
  const dot = lower.lastIndexOf(".");
  const ext = dot >= 0 ? lower.slice(dot + 1) : "";
  switch (ext) {
    case "py": case "pyi": return "Python";
    case "ts": case "mts": case "cts": return "TypeScript";
    case "tsx": return "TypeScript JSX";
    case "js": case "mjs": case "cjs": return "JavaScript";
    case "jsx": return "JavaScript JSX";
    case "rs": return "Rust";
    case "go": return "Go";
    case "c": case "h": return "C";
    case "cc": case "cpp": case "cxx": case "hpp": return "C++";
    case "java": return "Java";
    case "kt": return "Kotlin";
    case "json": case "jsonc": case "webmanifest": return "JSON";
    case "md": case "markdown": case "mdx": return "Markdown";
    case "html": case "htm": return "HTML";
    case "vue": return "Vue";
    case "svelte": return "Svelte";
    case "css": return "CSS";
    case "scss": return "SCSS";
    case "less": return "Less";
    case "yaml": case "yml": return "YAML";
    case "toml": return "TOML";
    case "ini": case "cfg": return "INI";
    case "sql": case "psql": return "SQL";
    case "xml": case "plist": return "XML";
    case "svg": return "SVG";
    case "sh": case "bash": case "zsh": return "Shell";
    case "php": return "PHP";
    case "rb": return "Ruby";
    case "swift": return "Swift";
    case "zig": return "Zig";
    case "txt": return "纯文本";
    default: return "纯文本";
  }
}

export function languageExtensionFor(name: string): Extension {
  const dot = name.lastIndexOf(".");
  const ext = dot >= 0 ? name.slice(dot + 1).toLowerCase() : "";
  switch (ext) {
    case "js":
    case "mjs":
    case "cjs":
      return javascript();
    case "jsx":
      return javascript({ jsx: true });
    case "ts":
    case "mts":
    case "cts":
      return javascript({ typescript: true });
    case "tsx":
      return javascript({ typescript: true, jsx: true });
    case "json":
    case "jsonc":
    case "webmanifest":
      return json();
    case "py":
    case "pyi":
      return python();
    case "md":
    case "markdown":
    case "mdx":
      return markdown();
    case "html":
    case "htm":
    case "vue":
    case "svelte":
      return html();
    case "css":
    case "scss":
    case "less":
      return css();
    case "rs":
      return rust();
    case "go":
      return go();
    case "c":
    case "h":
    case "cc":
    case "cpp":
    case "cxx":
    case "hpp":
      return cpp();
    case "java":
    case "kt":
      return java();
    case "yaml":
    case "yml":
      return yaml();
    case "sql":
    case "psql":
      return sql();
    case "xml":
    case "svg":
    case "plist":
      return xml();
    case "php":
      return php();
    default:
      return [];
  }
}

export function buildWincCmTheme(p: Palette): Extension {
  const theme = EditorView.theme(
    {
      "&": {
        backgroundColor: p.editorBg,
        color: p.syntaxText,
        height: "100%",
      },
      ".cm-content": {
        caretColor: p.caret,
        fontFamily: "var(--font-mono)",
        padding: "6px 0",
      },
      ".cm-cursor, .cm-dropCursor": {
        borderLeftColor: p.caret,
        borderLeftWidth: "1.6px",
      },
      "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection": {
        backgroundColor: p.selection,
      },
      ".cm-gutters": {
        backgroundColor: p.editorBg,
        color: p.gutterText,
        borderRight: "none",
      },
      ".cm-lineNumbers .cm-gutterElement": {
        padding: "0 10px 0 8px",
        minWidth: "36px",
      },
      ".cm-activeLineGutter": {
        backgroundColor: "transparent",
        color: p.gutterTextCurrent,
      },
      ".cm-activeLine": {
        backgroundColor: p.currentLine,
      },
      ".cm-matchingBracket": {
        backgroundColor: p.matchBrace,
        outline: "none",
      },
      ".cm-searchMatch": {
        backgroundColor: p.searchMatch,
      },
      ".cm-searchMatch.cm-searchMatch-selected": {
        backgroundColor: p.searchCurrent,
      },
      ".cm-selectionMatch": {
        backgroundColor: p.occurrence,
      },
      ".cm-tooltip": {
        backgroundColor: p.popupBg,
        border: `1px solid ${p.popupBorder}`,
        borderRadius: "8px",
        boxShadow: `0 8px 24px ${p.shadow}`,
        color: p.text,
      },
      ".cm-tooltip-autocomplete > ul > li[aria-selected]": {
        backgroundColor: p.selected,
        color: p.text,
      },
    },
    { dark: p.dark },
  );

  const highlight = HighlightStyle.define([
    { tag: [t.keyword, t.controlKeyword, t.moduleKeyword, t.definitionKeyword], color: p.syntaxKeyword },
    { tag: [t.typeName, t.className, t.self], color: p.syntaxType },
    { tag: [t.string, t.special(t.string), t.regexp], color: p.syntaxString },
    { tag: [t.number, t.integer, t.float, t.bool, t.null], color: p.syntaxNumber },
    { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], color: p.syntaxComment, fontStyle: "italic" },
    { tag: [t.function(t.variableName), t.function(t.definition(t.variableName)), t.labelName], color: p.syntaxFunction },
    { tag: [t.meta, t.annotation, t.processingInstruction], color: p.syntaxDecorator },
    { tag: [t.propertyName, t.definition(t.propertyName)], color: p.syntaxProperty },
    { tag: [t.variableName], color: p.syntaxVariable },
    { tag: [t.constant(t.variableName), t.standard(t.variableName)], color: p.syntaxConstant },
    { tag: [t.namespace], color: p.syntaxNamespace },
    { tag: [t.operator, t.punctuation], color: p.syntaxOperator },
    { tag: [t.tagName], color: p.syntaxTag },
    { tag: [t.attributeName], color: p.syntaxAttribute },
    { tag: [t.escape], color: p.syntaxEscape },
    { tag: [t.macroName], color: p.syntaxMacro },
    { tag: [t.heading], color: p.syntaxKeyword, fontWeight: "600" },
    { tag: [t.link, t.url], color: p.accent, textDecoration: "underline" },
    { tag: [t.emphasis], fontStyle: "italic" },
    { tag: [t.strong], fontWeight: "700" },
  ]);

  return [theme, syntaxHighlighting(highlight)];
}
