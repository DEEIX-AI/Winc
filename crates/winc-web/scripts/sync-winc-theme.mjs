#!/usr/bin/env node
// Generates crates/winc-web/src/themes_generated.json and
// crates/winc-web/web/src/generated/fileKinds.ts directly from crates/winc-theme/src/*.rs
// so winc-web stays 100% faithful to desktop Winc without pulling in cpui-render/fontconfig.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "../../..");
const themeSrc = path.join(repoRoot, "crates/winc-theme/src");
const outJson = path.join(repoRoot, "crates/winc-web/src/themes_generated.json");
const outKinds = path.join(repoRoot, "crates/winc-web/web/src/generated/fileKinds.ts");

function read(file) {
  return fs.readFileSync(path.join(themeSrc, file), "utf8");
}

function rgb(n) {
  return {
    r: ((n >> 16) & 0xff) / 255,
    g: ((n >> 8) & 0xff) / 255,
    b: (n & 0xff) / 255,
    a: 1,
  };
}

function alpha(c, a) {
  return { r: c.r, g: c.g, b: c.b, a };
}

function mix(fg, bg, t) {
  return {
    r: bg.r + (fg.r - bg.r) * t,
    g: bg.g + (fg.g - bg.g) * t,
    b: bg.b + (fg.b - bg.b) * t,
    a: 1,
  };
}

function toHex(c) {
  const b = (v) =>
    Math.max(0, Math.min(255, Math.round(v * 255)))
      .toString(16)
      .padStart(2, "0");
  return `#${b(c.r)}${b(c.g)}${b(c.b)}`;
}

function toCss(c) {
  if (c.a >= 0.999) return toHex(c);
  const r = Math.round(c.r * 255);
  const g = Math.round(c.g * 255);
  const b = Math.round(c.b * 255);
  const a = Number(c.a.toFixed(3));
  return `rgba(${r}, ${g}, ${b}, ${a})`;
}

const WHITE = rgb(0xffffff);
const BLACK = rgb(0x000000);
const DELETED_DARK = rgb(0x9da1a8);
const DELETED_LIGHT = rgb(0x70737d);

const BADGES_DARK = [
  0xf2949f, 0xf5b07e, 0xebcb72, 0x9ad3a2, 0x7dd3cb,
  0x86c5ee, 0x9fb4f7, 0xc4a8f2, 0xeba0d2, 0xb6bfcc,
].map((c) => [rgb(c), rgb(0x1a1b1f)]);

const BADGES_LIGHT = [
  0xd9475d, 0xde7333, 0xb98618, 0x3e9c58, 0x1f948c,
  0x2e86c7, 0x4767db, 0x8454d4, 0xc14596, 0x637189,
].map((c) => [rgb(c), WHITE]);

const LANE_ORDER = [6, 3, 0, 7, 4, 1, 8, 5, 2, 9];

function shade(mark, card, dark) {
  const t = dark ? [0.16, 0.31, 0.3, 0.38, 0.72] : [0.13, 0.29, 0.25, 0.34, 0.62];
  return {
    line: toHex(mix(mark, card, t[0])),
    word: toHex(mix(mark, card, t[1])),
    head: toHex(mix(mark, card, t[2])),
    edge: toHex(mix(mark, card, t[3])),
    mark: toHex(mix(mark, card, t[4])),
  };
}

function buildPalette(tok, adjustName) {
  const dark = tok.dark;
  const ink = dark ? WHITE : BLACK;
  const selectedInactive = mix(ink, tok.card, dark ? 0.12 : 0.07);
  const caret = dark ? mix(WHITE, tok.text, 0.4) : BLACK;
  let tab, fill, edge;
  if (tok.tintedTab && dark) {
    tab = tok.accentFill; fill = 0.24; edge = 0.6;
  } else if (tok.tintedTab && !dark) {
    tab = tok.accentFill; fill = 0.1; edge = 0.45;
  } else if (!tok.tintedTab && dark) {
    tab = ink; fill = 0.085; edge = 0.14;
  } else {
    tab = ink; fill = 0.04; edge = 0.11;
  }
  const syn = tok.syntax;
  const variable = syn[8];
  const parameter = variable;
  const builtin = syn[2];
  const constant = builtin;
  const namespace = syn[2];
  const operator = syn[0];
  const tag = syn[1];
  const attribute = syn[8];
  const escape = syn[4];
  const macro = syn[7];
  const variant = constant;
  const badges = dark ? BADGES_DARK : BADGES_LIGHT;
  const grayDeleted = dark ? DELETED_DARK : DELETED_LIGHT;
  const diffDeleted = {
    ...shade(grayDeleted, tok.card, dark),
    mark: shade(tok.git[2], tok.card, dark).mark,
  };
  const palette = {
    dark,
    frameBg: toHex(tok.frame),
    sidebarBg: toHex(tok.card),
    editorBg: toHex(tok.card),
    popupBg: toHex(tok.popup),
    tabFill: toHex(mix(tab, tok.card, fill)),
    tabEdge: toHex(mix(tab, tok.card, edge)),
    groupBg: toHex(mix(ink, tok.card, dark ? 0.035 : 0.03)),
    border: toHex(mix(ink, tok.card, dark ? 0.07 : 0.09)),
    popupBorder: toCss(alpha(ink, dark ? 0.09 : 0.08)),
    shadow: toCss(alpha(BLACK, dark ? 0.5 : 0.14)),
    tabDivider: toCss(alpha(ink, dark ? 0.08 : 0.1)),
    scrim: toCss(alpha(BLACK, dark ? 0.4 : 0.08)),
    scrimStrong: toCss(alpha(BLACK, dark ? 0.5 : 0.3)),
    text: toHex(tok.text),
    textMuted: toHex(tok.textMuted),
    textDim: toHex(tok.textDim),
    textOnAccent: toHex(WHITE),
    accent: toHex(tok.accent),
    accentFill: toHex(tok.accentFill),
    error: toHex(tok.error),
    warning: toHex(tok.warning),
    hover: toCss(alpha(ink, dark ? 0.05 : 0.045)),
    selected: toHex(
      tok.tintedRows
        ? mix(tok.accentFill, tok.card, dark ? 0.32 : 0.16)
        : mix(ink, tok.card, dark ? 0.18 : 0.15)
    ),
    selectedInactive: toHex(selectedInactive),
    selectedUnfocused: toHex(
      tok.tintedRows
        ? mix(tok.accentFill, tok.card, dark ? 0.16 : 0.08)
        : mix(ink, tok.card, dark ? 0.12 : 0.105)
    ),
    currentFile: toCss(alpha(ink, dark ? 0.08 : 0.07)),
    switchOff: toCss(alpha(ink, dark ? 0.16 : 0.14)),
    switchKnob: toHex(WHITE),
    separator: toCss(alpha(ink, dark ? 0.06 : 0.07)),
    folder: toHex(tok.textMuted),
    gutterText: toHex(tok.gutter[0]),
    gutterTextCurrent: toHex(tok.gutter[1]),
    currentLine: toCss(alpha(ink, dark ? 0.03 : 0.025)),
    selection: toHex(tok.selection),
    selectionInactive: toHex(
      mix(tok.selection, mix(ink, tok.card, dark ? 0.12 : 0.08), 0.3)
    ),
    caret: toHex(caret),
    indentGuide: toCss(alpha(ink, dark ? 0.07 : 0.08)),
    indentGuideActive: toCss(alpha(ink, dark ? 0.2 : 0.24)),
    searchMatch: toCss(alpha(rgb(dark ? 0xe8b34a : 0xf5c542), dark ? 0.18 : 0.24)),
    searchCurrent: toCss(alpha(rgb(0xff9f1c), dark ? 0.5 : 0.62)),
    searchRuler: toCss(alpha(rgb(dark ? 0xffa726 : 0xf08c00), dark ? 0.88 : 0.85)),
    matchBrace: toCss(alpha(ink, dark ? 0.12 : 0.1)),
    occurrence: toCss(alpha(tok.accent, dark ? 0.14 : 0.1)),
    occurrenceWrite: toCss(alpha(tok.accent, dark ? 0.28 : 0.22)),
    scrollbar: toCss(alpha(ink, dark ? 0.16 : 0.18)),
    scrollbarActive: toCss(alpha(ink, dark ? 0.32 : 0.36)),
    rulerOccurrence: toCss(alpha(ink, dark ? 0.34 : 0.24)),
    rulerOccurrenceWrite: toCss(alpha(tok.accent, dark ? 0.55 : 0.45)),
    rulerCaret: toCss(alpha(ink, dark ? 0.55 : 0.45)),
    dropTarget: toCss(alpha(tok.accent, dark ? 0.14 : 0.1)),
    modifiedDot: toHex(tok.text),
    gitModified: toHex(tok.git[0]),
    gitAdded: toHex(tok.git[1]),
    gitDeleted: toHex(tok.git[2]),
    gitConflict: toHex(tok.git[3]),
    gitUntracked: toHex(tok.git[4]),
    diffModified: shade(tok.git[0], tok.card, dark),
    diffAdded: shade(tok.git[1], tok.card, dark),
    diffDeleted,
    badges: badges.map(([bg, fg]) => [toHex(bg), toHex(fg)]),
    gitLanes: LANE_ORDER.map((i) => toHex(badges[i][0])),
    syntaxText: toHex(syn[0]),
    syntaxKeyword: toHex(syn[1]),
    syntaxType: toHex(syn[2]),
    syntaxString: toHex(syn[3]),
    syntaxNumber: toHex(syn[4]),
    syntaxComment: toHex(syn[5]),
    syntaxFunction: toHex(syn[6]),
    syntaxDecorator: toHex(syn[7]),
    syntaxProperty: toHex(syn[8]),
    syntaxInterpolation: toHex(syn[9]),
    syntaxVariable: toHex(variable),
    syntaxParameter: toHex(parameter),
    syntaxConstant: toHex(constant),
    syntaxNamespace: toHex(namespace),
    syntaxBuiltin: toHex(builtin),
    syntaxOperator: toHex(operator),
    syntaxTag: toHex(tag),
    syntaxAttribute: toHex(attribute),
    syntaxEscape: toHex(escape),
    syntaxMacro: toHex(macro),
    syntaxVariant: toHex(variant),
    terminalFg: toHex(syn[0]),
    terminalBg: toHex(tok.card),
    terminalCursor: toHex(caret),
    terminalCursorText: toHex(tok.card),
    terminalSelection: toHex(tok.selection),
    terminalSelectionInactive: toHex(selectedInactive),
    ansi: tok.ansi.map(toHex),
    tintedTab: tok.tintedTab,
    tintedRows: tok.tintedRows,
  };
  if (adjustName === "adjust_light") {
    palette.currentLine = "#f5f8fe";
    palette.occurrence = "#edebfc";
  } else if (adjustName === "adjust_ember") {
    palette.matchBrace = "#3b514d";
    palette.occurrence = "#344134";
  }
  return palette;
}

function parseHexArray(block, field) {
  const m = block.match(new RegExp(`${field}:\\s*\\[([\\s\\S]*?)\\]`));
  if (!m) throw new Error(`Missing array field ${field}`);
  return [...m[1].matchAll(/hex\(0x([0-9A-Fa-f]{6})\)/g)].map((x) => rgb(parseInt(x[1], 16)));
}

function parseHexField(block, field) {
  const m = block.match(new RegExp(`${field}:\\s*hex\\(0x([0-9A-Fa-f]{6})\\)`));
  if (!m) throw new Error(`Missing hex field ${field}`);
  return rgb(parseInt(m[1], 16));
}

function parseBoolField(block, field) {
  const m = block.match(new RegExp(`${field}:\\s*(true|false)`));
  if (!m) throw new Error(`Missing bool field ${field}`);
  return m[1] === "true";
}

function parseTokensMap(src) {
  const map = {};
  const re = /const\s+(\w+_TOKENS):\s*Tokens\s*=\s*Tokens\s*\{([\s\S]*?)^\};/gm;
  for (const m of src.matchAll(re)) {
    const [, name, body] = m;
    map[name] = {
      dark: parseBoolField(body, "dark"),
      frame: parseHexField(body, "frame"),
      card: parseHexField(body, "card"),
      popup: parseHexField(body, "popup"),
      text: parseHexField(body, "text"),
      textMuted: parseHexField(body, "text_muted"),
      textDim: parseHexField(body, "text_dim"),
      accent: parseHexField(body, "accent"),
      accentFill: parseHexField(body, "accent_fill"),
      selection: parseHexField(body, "selection"),
      gutter: parseHexArray(body, "gutter"),
      error: parseHexField(body, "error"),
      warning: parseHexField(body, "warning"),
      git: parseHexArray(body, "git"),
      tintedTab: parseBoolField(body, "tinted_tab"),
      tintedRows: parseBoolField(body, "tinted_rows"),
      syntax: parseHexArray(body, "syntax"),
      ansi: parseHexArray(body, "ansi"),
    };
  }
  return map;
}

const tokens = {
  ...parseTokensMap(read("winc.rs")),
  ...parseTokensMap(read("palettes.rs")),
  ...parseTokensMap(read("veil.rs")),
};

// Parse localized names from settings.ftl
function parseThemeNames(locale) {
  const ftl = fs.readFileSync(
    path.join(repoRoot, `crates/winc-i18n/locales/${locale}/settings.ftl`),
    "utf8"
  );
  const out = {};
  for (const m of ftl.matchAll(/^settings-theme-name-([\w-]+)\s*=\s*(.+)$/gm)) {
    out[m[1]] = m[2].trim();
  }
  return out;
}

const namesZh = parseThemeNames("zh-CN");
const namesEn = parseThemeNames("en-US");

const listSrc = read("list.rs");
const themes = [];
for (const m of listSrc.matchAll(
  /BuiltIn::new\("([^"]+)",\s*(\w+_TOKENS),\s*(None|Some\((\w+)\)),/g
)) {
  const [, id, tokName, , adjustName] = m;
  const tok = tokens[tokName];
  if (!tok) throw new Error(`Missing token set ${tokName} for ${id}`);
  themes.push({
    id,
    dark: tok.dark,
    names: {
      "zh-CN": namesZh[id] || id,
      "en-US": namesEn[id] || id,
    },
    palette: buildPalette(tok, adjustName || null),
  });
}

fs.writeFileSync(outJson, JSON.stringify({ themes }, null, 2) + "\n");
console.log(`Generated ${outJson} (${themes.length} themes)`);

// Also extract file icon colors from kinds.rs
const kindsSrc = read("kinds.rs");
const colorConsts = {};
for (const m of kindsSrc.matchAll(/const\s+([A-Z0-9_]+):\s*\[u32;\s*2\]\s*=\s*\[0x([0-9A-Fa-f]{6}),\s*0x([0-9A-Fa-f]{6})\];/g)) {
  colorConsts[m[1]] = [`#${m[2].toLowerCase()}`, `#${m[3].toLowerCase()}`];
}

function resolveColor(expr) {
  expr = expr.trim();
  if (colorConsts[expr]) return colorConsts[expr];
  const m = expr.match(/\[0x([0-9A-Fa-f]{6}),\s*0x([0-9A-Fa-f]{6})\]/);
  if (m) return [`#${m[1].toLowerCase()}`, `#${m[2].toLowerCase()}`];
  throw new Error(`Unknown color expr: ${expr}`);
}

function parseGlyph(expr) {
  expr = expr.trim();
  const lm = expr.match(/^Letters\("([^"]+)"\)$/);
  if (lm) return { glyph: "Letters", label: lm[1] };
  return { glyph: expr };
}

const byExtBlock = kindsSrc.slice(kindsSrc.indexOf("fn by_extension("));
const extRules = {};
for (const m of byExtBlock.matchAll(/((?:"[^"]+"\s*\|\s*)*"[^"]+")\s*=>\s*\(([^,]+),\s*(\[[^\]]+\]|[A-Z0-9_]+)\)/g)) {
  const keys = [...m[1].matchAll(/"([^"]+)"/g)].map((k) => k[1]);
  const g = parseGlyph(m[2]);
  const c = resolveColor(m[3]);
  for (const k of keys) {
    extRules[k] = [g.glyph, c[0], c[1], ...(g.label ? [g.label] : [])];
  }
}

const wholeFnStart = kindsSrc.indexOf("let whole = match lower {");
const wholeFnEnd = kindsSrc.indexOf("if let Some(kind) = whole", wholeFnStart);
const wholeBlock = kindsSrc.slice(wholeFnStart, wholeFnEnd);
const wholeRules = {};
for (const m of wholeBlock.matchAll(/((?:"[^"]+"\s*\|\s*)*"[^"]+")\s*=>\s*Some\(\(([^,]+),\s*(\[[^\]]+\]|[A-Z0-9_]+)\)\)/g)) {
  const keys = [...m[1].matchAll(/"([^"]+)"/g)].map((k) => k[1]);
  const g = parseGlyph(m[2]);
  const c = resolveColor(m[3]);
  for (const k of keys) {
    wholeRules[k] = [g.glyph, c[0], c[1], ...(g.label ? [g.label] : [])];
  }
}

fs.mkdirSync(path.dirname(outKinds), { recursive: true });
const kindsOut = `// Auto-generated from crates/winc-theme/src/kinds.rs — do not edit by hand.
// Run: node crates/winc-web/scripts/sync-winc-theme.mjs

export type FileGlyph =
  | "Code" | "Text" | "Data" | "Shell" | "Image" | "Archive"
  | "Audio" | "Video" | "Font" | "Binary" | "Lock" | "Json"
  | "Config" | "Markdown" | "Docker" | "Git" | "License" | "Info"
  | "Key" | "Package" | "Table" | "Database" | "Letters" | "Java"
  | "Zig" | "Project" | "Plain";

export type KindEntry = [glyph: FileGlyph, dark: string, light: string, label?: string];

const WHOLE: Record<string, KindEntry> = ${JSON.stringify(wholeRules, null, 2)};

const EXT: Record<string, KindEntry> = ${JSON.stringify(extRules, null, 2)};

const PLAIN: KindEntry = ["Plain", "${colorConsts.PLAIN[0]}", "${colorConsts.PLAIN[1]}"];
const DOCKER: KindEntry = ["Docker", "${colorConsts.DOCKER[0]}", "${colorConsts.DOCKER[1]}"];
const KEY: KindEntry = ["Key", "${colorConsts.YELLOW[0]}", "${colorConsts.YELLOW[1]}"];
const DATA_DIM: KindEntry = ["Data", "${colorConsts.DIM[0]}", "${colorConsts.DIM[1]}"];
const LICENSE: KindEntry = ["License", "${colorConsts.YELLOW[0]}", "${colorConsts.YELLOW[1]}"];
const INFO: KindEntry = ["Info", "${colorConsts.DOC[0]}", "${colorConsts.DOC[1]}"];
const TEXT_DOC: KindEntry = ["Text", "${colorConsts.DOC[0]}", "${colorConsts.DOC[1]}"];

export function fileKind(name: string): KindEntry {
  const lower = name.toLowerCase();
  const dot = lower.indexOf(".");
  const stem = dot >= 0 ? lower.slice(0, dot) : lower;

  if (WHOLE[lower]) return WHOLE[lower];
  if (lower.startsWith("dockerfile.") || lower.endsWith(".dockerfile")) return DOCKER;
  if ((stem === "docker-compose" || stem === "compose") && (lower.endsWith(".yml") || lower.endsWith(".yaml"))) return DOCKER;
  if (lower.startsWith(".env.")) return KEY;
  if (stem.startsWith("requirements") && (lower.endsWith(".txt") || lower.endsWith(".in"))) {
    return ["Package", "${colorConsts.PYTHON[0]}", "${colorConsts.PYTHON[1]}"];
  }

  let ext = lower;
  if (lower.startsWith(".") && lower.indexOf(".", 1) < 0) {
    ext = lower.slice(1);
  } else {
    const last = lower.lastIndexOf(".");
    if (last >= 0) ext = lower.slice(last + 1);
  }

  let known = EXT[ext];
  if (!known && ext.endsWith("ignore")) known = DATA_DIM;

  const documentish = !known || known[0] === "Text" || known[0] === "Markdown";
  if (documentish) {
    if (stem.startsWith("license") || stem.startsWith("licence") || stem === "copying") return LICENSE;
    if (stem === "notice") return TEXT_DOC;
    if (stem.startsWith("readme")) return INFO;
  }
  return known ?? PLAIN;
}
`;
fs.writeFileSync(outKinds, kindsOut);
console.log(`Generated ${outKinds} (${Object.keys(wholeRules).length} whole + ${Object.keys(extRules).length} ext rules)`);
