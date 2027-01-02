import React, { useEffect, useRef, useState } from "react";
import { basicSetup } from "codemirror";
import { Compartment, EditorState, StateEffect, StateField } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  GutterMarker,
  WidgetType,
  gutter,
  highlightWhitespace,
  keymap,
} from "@codemirror/view";
import { indentUnit } from "@codemirror/language";
import { vim } from "@replit/codemirror-vim";
import { buildWincCmTheme, languageExtensionFor } from "../../editor/wincTheme";
import { extractOutline } from "../../editor/outlineExtractor";
import { useEditorStore, type EditorTab } from "../../stores/editorStore";
import { useGitStore } from "../../stores/gitStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { useMenuStore } from "../layout/ContextMenu";
import { detectLanguage, fileUri, type LspManager } from "../../lsp";
import {
  findReferences as lspFindReferences,
  jumpToDeclaration as lspJumpToDeclaration,
  jumpToDefinition as lspJumpToDefinition,
  jumpToImplementation as lspJumpToImplementation,
  jumpToTypeDefinition as lspJumpToTypeDefinition,
  renameSymbol as lspRenameSymbol,
} from "@codemirror/lsp-client";
import { wsBaseUrl, api, apiMessage } from "../../api/client";
import { IconChevron, IconClose } from "../../icons/Icons";
import type { Palette } from "../../types";

interface BlameCommit {
  oid: string;
  shortOid: string;
  author: string;
  local: string;
  summary: string;
}

interface BlameData {
  commits: BlameCommit[];
  lines: number[];
}

// ---------- Inline trailing ghost blame ----------
const setBlameDeco = StateEffect.define<DecorationSet>();
const blameField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    for (const e of tr.effects) {
      if (e.is(setBlameDeco)) return e.value;
    }
    return tr.docChanged ? value.map(tr.changes) : value;
  },
  provide: (f) => EditorView.decorations.from(f),
});

class BlameWidget extends WidgetType {
  constructor(readonly text: string) {
    super();
  }
  eq(other: BlameWidget) {
    return other.text === this.text;
  }
  toDOM() {
    const span = document.createElement("span");
    span.className = "winc-inline-blame";
    span.textContent = this.text;
    return span;
  }
}

function formatBlameDateLong(raw: string): string {
  const num = Number(raw);
  if (!Number.isFinite(num) || num <= 0) return raw;
  const d = new Date(num * 1000);
  return `${d.getFullYear()}年${d.getMonth() + 1}月${d.getDate()}日`;
}

function formatBlameDateShort(raw: string): string {
  const num = Number(raw);
  if (!Number.isFinite(num) || num <= 0) return "未提交";
  const d = new Date(num * 1000);
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${d.getFullYear()}/${m}/${day}`;
}

/** Exact FNV-1a commit hash slot matching crates/winc-app/src/view/editor/area/gutter.rs */
function blameColorSlot(oid: string): number {
  let hash = 2166136261 >>> 0;
  for (let i = 0; i < oid.length; i++) {
    hash ^= oid.charCodeAt(i);
    hash = Math.imul(hash, 16777619) >>> 0;
  }
  return hash;
}

function hexWithAlpha(hex: string, alpha: number): string {
  const m = hex.trim().match(/^#([0-9a-f]{6})$/i);
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  const r = (n >> 16) & 255;
  const g = (n >> 8) & 255;
  const b = n & 255;
  return `rgba(${r}, ${g}, ${b}, ${Math.max(0, Math.min(1, alpha)).toFixed(3)})`;
}

// ---------- Left Git Blame Gutter Marker (exact match to view/editor/area/gutter.rs) ----------
class BlameGutterMarker extends GutterMarker {
  constructor(
    readonly date: string,
    readonly author: string,
    readonly barColor: string,
    readonly tintColor: string,
    readonly follows: boolean,
    readonly boundary: boolean,
    readonly commit: BlameCommit,
    readonly uncommitted: boolean,
    readonly onHover: (oid: string | null) => void,
    readonly onClick: (oid: string) => void,
  ) {
    super();
  }
  eq(other: BlameGutterMarker) {
    return (
      other.commit.oid === this.commit.oid &&
      other.follows === this.follows &&
      other.boundary === this.boundary &&
      other.tintColor === this.tintColor
    );
  }
  toDOM() {
    const el = document.createElement("div");
    el.className = `winc-blame-cell${this.follows ? " follows" : ""}${this.boundary ? " boundary" : ""}`;
    el.style.background = this.tintColor;
    const bar = document.createElement("span");
    bar.className = "winc-blame-bar";
    bar.style.background = this.barColor;
    el.appendChild(bar);

    const textWrap = document.createElement("span");
    textWrap.className = "winc-blame-text";
    if (this.uncommitted) {
      textWrap.textContent = "未提交";
    } else {
      const dateEl = document.createElement("span");
      dateEl.className = "winc-blame-date";
      dateEl.textContent = this.date;
      const authorEl = document.createElement("span");
      authorEl.className = "winc-blame-author";
      authorEl.textContent = this.author;
      textWrap.appendChild(dateEl);
      textWrap.appendChild(authorEl);
    }
    el.appendChild(textWrap);

    if (!this.uncommitted) {
      el.title = `${this.commit.shortOid} · ${this.commit.author} (${this.date})\n${this.commit.summary}\n点击在 Git 日志中定位`;
      el.onmouseenter = () => this.onHover(this.commit.oid);
      el.onmouseleave = () => this.onHover(null);
      el.onclick = () => this.onClick(this.commit.oid);
    }
    return el;
  }
}

class BookmarkMarker extends GutterMarker {
  toDOM() {
    const dot = document.createElement("span");
    dot.className = "winc-bookmark-dot";
    dot.title = "书签";
    return dot;
  }
}

function buildBlameGutterExt(
  data: BlameData | null,
  enabled: boolean,
  palette: Palette | null,
  hoveredOid: string | null,
  onHover: (oid: string | null) => void,
  onClickCommit: (oid: string) => void,
) {
  if (!enabled || !data || data.commits.length === 0) return [];
  const times = data.commits
    .filter((c) => !/^0+$/.test(c.oid))
    .map((c) => Number(c.local))
    .filter((n) => Number.isFinite(n) && n > 0);
  const oldest = times.length ? Math.min(...times) : 0;
  const newest = times.length ? Math.max(...times) : 0;
  const lanes = palette?.gitLanes ?? [
    "#4767db", "#3e9c58", "#d9475d", "#8454d4", "#1f948c",
    "#de7333", "#c14596", "#2e86c7", "#b98618", "#637189",
  ];
  const modMark = palette?.diffModified.mark ?? "#7a9ee1";
  const hoverBg = palette?.hover ?? "rgba(0,0,0,0.06)";

  return [
    gutter({
      class: "winc-blame-gutter",
      lineMarker(view, line) {
        const lineIdx = view.state.doc.lineAt(line.from).number - 1;
        const commitIdx = data.lines[lineIdx];
        if (commitIdx === undefined || commitIdx < 0) return null;
        const commit = data.commits[commitIdx];
        if (!commit) return null;
        const uncommitted = /^0+$/.test(commit.oid);
        const tNum = Number(commit.local);
        const strength =
          uncommitted || newest === oldest || !Number.isFinite(tNum)
            ? 1.0
            : (tNum - oldest) / (newest - oldest);
        const hue = uncommitted ? modMark : lanes[blameColorSlot(commit.oid) % lanes.length];
        const isHovered = hoveredOid === commit.oid;
        const tint = isHovered ? hoverBg : hexWithAlpha(hue, 0.08 + 0.07 * strength);
        const bar = uncommitted ? hue : hexWithAlpha(hue, 0.45 + 0.5 * strength);
        const follows = lineIdx > 0 && data.lines[lineIdx - 1] === commitIdx;
        const boundary = lineIdx > 0 && !follows;
        return new BlameGutterMarker(
          formatBlameDateShort(commit.local),
          commit.author,
          bar,
          tint,
          follows,
          boundary,
          commit,
          uncommitted,
          onHover,
          onClickCommit,
        );
      },
    }),
  ];
}

function buildBookmarkGutterExt(bookmarks: number[]) {
  if (bookmarks.length === 0) return [];
  const set = new Set(bookmarks);
  return [
    gutter({
      class: "winc-bookmark-gutter",
      lineMarker(view, line) {
        const ln = view.state.doc.lineAt(line.from).number;
        return set.has(ln) ? new BookmarkMarker() : null;
      },
    }),
  ];
}

function smoothScrollScroller(scroller: HTMLElement, targetTop: number, durationMs = 125) {
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    scroller.scrollTop = targetTop;
    return;
  }
  const start = scroller.scrollTop;
  const delta = targetTop - start;
  if (Math.abs(delta) < 2) {
    scroller.scrollTop = targetTop;
    return;
  }
  const t0 = performance.now();
  const step = (now: number) => {
    const p = Math.min(1, (now - t0) / durationMs);
    const eased = 1 - Math.pow(1 - p, 3);
    scroller.scrollTop = start + delta * eased;
    if (p < 1) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

export const CodePane: React.FC<{
  tab: EditorTab;
  lspManager: LspManager;
}> = ({ tab, lspManager }) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const smoothCaretRef = useRef<HTMLDivElement | null>(null);

  const themeComp = useRef(new Compartment());
  const wrapComp = useRef(new Compartment());
  const vimComp = useRef(new Compartment());
  const wsComp = useRef(new Compartment());
  const tabComp = useRef(new Compartment());
  const langComp = useRef(new Compartment());
  const lspComp = useRef(new Compartment());
  const roComp = useRef(new Compartment());
  const blameGutterComp = useRef(new Compartment());
  const bookmarkGutterComp = useRef(new Compartment());
  const blameRef = useRef<BlameData | null>(null);
  const lspActiveRef = useRef(false);

  const palette = useThemeStore((s) => s.activeTheme?.palette ?? null);
  const prefs = usePrefsStore((s) => s.prefs);
  const isRepo = useGitStore((s) => s.isRepo);
  const activeRepo = useGitStore((s) => s.activeRepo);
  const {
    updateContent,
    updateCursor,
    saveTab,
    openDiff,
    toggleBlameGutter,
    toggleBookmark,
    setOutlineSymbols,
    findOpen,
    findReplaceOpen,
    setFindOpen,
  } = useEditorStore();
  const activeHost = useWorkspaceStore((s) => s.activeHost());
  const showMenu = useMenuStore((s) => s.show);

  const [findText, setFindText] = useState("");
  const [replaceText, setReplaceText] = useState("");
  const [caseSens, setCaseSens] = useState(false);
  const [blameData, setBlameData] = useState<BlameData | null>(null);
  const [hoveredBlameOid, setHoveredBlameOid] = useState<string | null>(null);

  const renderBlameForLine = (view: EditorView, lineIndex0: number) => {
    const enabled = usePrefsStore.getState().prefs.inlineBlame;
    const data = blameRef.current;
    if (!enabled || !data || lineIndex0 < 0 || lineIndex0 >= data.lines.length) {
      view.dispatch({ effects: setBlameDeco.of(Decoration.none) });
      return;
    }
    const commitIdx = data.lines[lineIndex0];
    const commit = commitIdx >= 0 ? data.commits[commitIdx] : null;
    if (!commit || /^0+$/.test(commit.oid)) {
      view.dispatch({ effects: setBlameDeco.of(Decoration.none) });
      return;
    }
    const lineNo = Math.min(lineIndex0 + 1, view.state.doc.lines);
    const line = view.state.doc.line(lineNo);
    const text = `${commit.author}, ${formatBlameDateLong(commit.local)} · ${commit.summary}`;
    const widget = Decoration.widget({ widget: new BlameWidget(text), side: 1 }).range(line.to);
    view.dispatch({ effects: setBlameDeco.of(Decoration.set([widget])) });
  };

  const syncSmoothCaret = (view: EditorView) => {
    const caret = smoothCaretRef.current;
    if (!caret) return;
    if (!view.hasFocus || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      caret.style.opacity = "0";
      return;
    }
    const head = view.state.selection.main.head;
    const coords = view.coordsAtPos(head);
    const scroller = view.scrollDOM;
    const sr = scroller.getBoundingClientRect();
    if (!coords) {
      caret.style.opacity = "0";
      return;
    }
    const x = coords.left - sr.left + scroller.scrollLeft;
    const y = coords.top - sr.top + scroller.scrollTop;
    const h = Math.max(14, coords.bottom - coords.top);
    caret.style.height = `${h}px`;
    caret.style.transform = `translate3d(${x}px, ${y}px, 0)`;
    caret.style.opacity = "1";
    caret.classList.remove("blink");
    void caret.offsetWidth;
    caret.classList.add("blink");
  };

  // Create editor once per mounted pane
  useEffect(() => {
    if (!containerRef.current) return;
    const view = new EditorView({
      parent: containerRef.current,
      state: EditorState.create({
        doc: tab.content,
        extensions: [
          blameGutterComp.current.of([]),
          bookmarkGutterComp.current.of([]),
          basicSetup,
          blameField,
          themeComp.current.of(palette ? buildWincCmTheme(palette) : []),
          wrapComp.current.of(prefs.wordWrap ? EditorView.lineWrapping : []),
          vimComp.current.of(prefs.vimMode ? vim() : []),
          wsComp.current.of(prefs.renderWhitespace ? highlightWhitespace() : []),
          tabComp.current.of(indentUnit.of(" ".repeat(prefs.tabWidth))),
          langComp.current.of(languageExtensionFor(tab.name)),
          lspComp.current.of([]),
          roComp.current.of(EditorState.readOnly.of(tab.readonly)),
          keymap.of([
            {
              key: "Mod-s",
              preventDefault: true,
              run: () => {
                void saveTab(useEditorStore.getState().activeTabId ?? tab.id);
                return true;
              },
            },
            {
              key: "Mod-f",
              preventDefault: true,
              run: () => {
                setFindOpen(true, false);
                return true;
              },
            },
            {
              key: "Mod-h",
              preventDefault: true,
              run: () => {
                setFindOpen(true, true);
                return true;
              },
            },
            {
              key: "F11",
              preventDefault: true,
              run: (v) => {
                const ln = v.state.doc.lineAt(v.state.selection.main.head).number;
                toggleBookmark(tab.id, ln);
                return true;
              },
            },
            {
              key: "Alt-F7",
              preventDefault: true,
              run: (v) => {
                const sel = v.state.selection.main;
                const wordRange = v.state.wordAt(sel.head);
                const word = !sel.empty
                  ? v.state.sliceDoc(sel.from, sel.to).trim()
                  : wordRange
                    ? v.state.sliceDoc(wordRange.from, wordRange.to)
                    : "";
                if (word) {
                  useWorkspaceStore.getState().requestSearch(word, {
                    caseSensitive: true,
                    wholeWord: true,
                    regex: false,
                  });
                }
                return true;
              },
            },
          ]),
          EditorView.updateListener.of((update) => {
            const currentId = useEditorStore.getState().activeTabId;
            if (!currentId) return;
            if (update.docChanged) {
              const text = update.state.doc.toString();
              updateContent(currentId, text);
            }
            if (update.selectionSet || update.docChanged || update.focusChanged) {
              const sel = update.state.selection.main;
              const line = update.state.doc.lineAt(sel.head);
              const totalSel = update.state.selection.ranges.reduce((acc, r) => acc + (r.to - r.from), 0);
              updateCursor(currentId, line.number - 1, sel.head - line.from, totalSel, update.state.selection.ranges.length);
              if (update.selectionSet) {
                const lineIdx = line.number - 1;
                queueMicrotask(() => {
                  if (viewRef.current) renderBlameForLine(viewRef.current, lineIdx);
                });
              }
              requestAnimationFrame(() => syncSmoothCaret(update.view));
            }
          }),
        ],
      }),
    });
    // Mount smooth glide caret inside scroller (CARET_MOVE = 120ms matching caret.rs)
    const caret = document.createElement("div");
    caret.className = "winc-smooth-caret";
    caret.style.opacity = "0";
    view.scrollDOM.appendChild(caret);
    smoothCaretRef.current = caret;
    viewRef.current = view;

    const onScroll = () => syncSmoothCaret(view);
    view.scrollDOM.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      view.scrollDOM.removeEventListener("scroll", onScroll);
      caret.remove();
      smoothCaretRef.current = null;
      view.destroy();
      viewRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tab.id]);

  // Fetch Git blame data whenever file is inside repo and either inlineBlame or blameGutter is on
  useEffect(() => {
    blameRef.current = null;
    setBlameData(null);
    if ((!prefs.inlineBlame && !tab.blameGutter) || !isRepo || !activeHost?.id || tab.id.startsWith("untitled:")) {
      if (viewRef.current) viewRef.current.dispatch({ effects: setBlameDeco.of(Decoration.none) });
      return;
    }
    let cancelled = false;
    const q = new URLSearchParams({ host: activeHost.id, path: tab.path });
    if (activeRepo) q.set("repo", activeRepo);
    void api<BlameData>(`/api/git/blame?${q.toString()}`)
      .then((data) => {
        if (cancelled || !viewRef.current) return;
        blameRef.current = data;
        setBlameData(data);
        const sel = viewRef.current.state.selection.main;
        const line = viewRef.current.state.doc.lineAt(sel.head);
        renderBlameForLine(viewRef.current, line.number - 1);
      })
      .catch(() => {
        // untracked or non-git file
      });
    return () => {
      cancelled = true;
    };
  }, [tab.id, tab.path, tab.blameGutter, isRepo, activeRepo, activeHost?.id, prefs.inlineBlame]);

  // Reconfigure left blame gutter
  useEffect(() => {
    if (!viewRef.current) return;
    const ext = buildBlameGutterExt(
      blameData,
      tab.blameGutter,
      palette,
      hoveredBlameOid,
      setHoveredBlameOid,
      (oid) => {
        usePrefsStore.getState().update({ gitPanelOpen: true });
        void useGitStore.getState().selectCommit(oid);
      },
    );
    viewRef.current.dispatch({ effects: blameGutterComp.current.reconfigure(ext) });
  }, [blameData, tab.blameGutter, palette, hoveredBlameOid]);

  // Reconfigure bookmark gutter
  useEffect(() => {
    if (!viewRef.current) return;
    viewRef.current.dispatch({
      effects: bookmarkGutterComp.current.reconfigure(buildBookmarkGutterExt(tab.bookmarks)),
    });
  }, [tab.bookmarks]);

  // Sync external content changes (reload/format)
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const current = view.state.doc.toString();
    if (current !== tab.content) {
      view.dispatch({
        changes: { from: 0, to: current.length, insert: tab.content },
      });
    }
    setOutlineSymbols(extractOutline(tab.name, tab.content));
  }, [tab.content, tab.name, setOutlineSymbols]);

  // Reconfigure theme
  useEffect(() => {
    if (!viewRef.current || !palette) return;
    viewRef.current.dispatch({
      effects: themeComp.current.reconfigure(buildWincCmTheme(palette)),
    });
  }, [palette]);

  // Reconfigure editor preferences & readonly
  useEffect(() => {
    if (!viewRef.current) return;
    viewRef.current.dispatch({
      effects: [
        wrapComp.current.reconfigure(prefs.wordWrap ? EditorView.lineWrapping : []),
        vimComp.current.reconfigure(prefs.vimMode ? vim() : []),
        wsComp.current.reconfigure(prefs.renderWhitespace ? highlightWhitespace() : []),
        tabComp.current.reconfigure(indentUnit.of(" ".repeat(prefs.tabWidth))),
        roComp.current.reconfigure(EditorState.readOnly.of(tab.readonly)),
      ],
    });
    const sel = viewRef.current.state.selection.main;
    renderBlameForLine(viewRef.current, viewRef.current.state.doc.lineAt(sel.head).number - 1);
  }, [prefs.wordWrap, prefs.vimMode, prefs.renderWhitespace, prefs.tabWidth, prefs.inlineBlame, tab.readonly]);

  // Reconfigure LSP plugin when host/file supports it
  useEffect(() => {
    const view = viewRef.current;
    if (!view || !activeHost?.rootReal || tab.id.startsWith("untitled:")) return;
    const lang = detectLanguage(activeHost, tab.name);
    if (!lang) {
      lspActiveRef.current = false;
      view.dispatch({ effects: lspComp.current.reconfigure([]) });
      return;
    }
    const session = lspManager.get(activeHost, lang, wsBaseUrl());
    if (!session) {
      lspActiveRef.current = false;
      return;
    }
    lspActiveRef.current = true;
    const uri = fileUri(activeHost.rootReal, tab.path);
    view.dispatch({ effects: lspComp.current.reconfigure(session.plugin(uri)) });
  }, [activeHost, tab.id, tab.name, tab.path, lspManager]);

  // Jump target with smooth scroll glide (SCROLL_GLIDE = 125ms)
  useEffect(() => {
    const view = viewRef.current;
    if (!view || !tab.jumpTarget) return;
    const lineNo = Math.min(Math.max(1, tab.jumpTarget.line + 1), view.state.doc.lines);
    const line = view.state.doc.line(lineNo);
    const pos = Math.min(line.from + tab.jumpTarget.col, line.to);
    view.dispatch({ selection: { anchor: pos } });
    requestAnimationFrame(() => {
      const coords = view.coordsAtPos(pos);
      if (coords) {
        const sr = view.scrollDOM.getBoundingClientRect();
        const targetTop = Math.max(0, view.scrollDOM.scrollTop + (coords.top - sr.top) - sr.height * 0.35);
        smoothScrollScroller(view.scrollDOM, targetTop, 125);
      }
      view.focus();
      syncSmoothCaret(view);
    });
  }, [tab.jumpTarget?.nonce]);

  const findNext = (backward = false) => {
    const view = viewRef.current;
    if (!view || !findText) return;
    const doc = view.state.doc.toString();
    const hay = caseSens ? doc : doc.toLowerCase();
    const needle = caseSens ? findText : findText.toLowerCase();
    const from = backward ? Math.max(0, view.state.selection.main.from - 1) : view.state.selection.main.to;
    let idx = backward ? hay.lastIndexOf(needle, from) : hay.indexOf(needle, from);
    if (idx < 0) idx = backward ? hay.lastIndexOf(needle) : hay.indexOf(needle, 0);
    if (idx >= 0) {
      view.dispatch({
        selection: { anchor: idx, head: idx + findText.length },
      });
      requestAnimationFrame(() => {
        const coords = view.coordsAtPos(idx);
        if (coords) {
          const sr = view.scrollDOM.getBoundingClientRect();
          const targetTop = Math.max(0, view.scrollDOM.scrollTop + (coords.top - sr.top) - sr.height * 0.35);
          smoothScrollScroller(view.scrollDOM, targetTop, 125);
        }
      });
    }
  };

  const replaceCurrent = () => {
    const view = viewRef.current;
    if (!view || !findText) return;
    const sel = view.state.selection.main;
    const selected = view.state.sliceDoc(sel.from, sel.to);
    if ((caseSens ? selected : selected.toLowerCase()) === (caseSens ? findText : findText.toLowerCase())) {
      view.dispatch({ changes: { from: sel.from, to: sel.to, insert: replaceText } });
    }
    findNext(false);
  };

  const replaceAll = () => {
    const view = viewRef.current;
    if (!view || !findText) return;
    const doc = view.state.doc.toString();
    const flags = caseSens ? "g" : "gi";
    const escaped = findText.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const next = doc.replace(new RegExp(escaped, flags), () => replaceText);
    if (next !== doc) {
      view.dispatch({ changes: { from: 0, to: doc.length, insert: next } });
    }
  };

  const formatCurrent = async () => {
    try {
      const ext = tab.name.includes(".") ? tab.name.slice(tab.name.lastIndexOf(".") + 1).toLowerCase() : "";
      const overrideTool = prefs.customFormatters[ext] || undefined;
      const res = await api<{ content: string; tool: string }>("/api/format", {
        method: "POST",
        body: JSON.stringify({ name: tab.name, content: tab.content, tabWidth: prefs.tabWidth, tool: overrideTool }),
      });
      if (res.content !== tab.content) {
        updateContent(tab.id, res.content);
        useWorkspaceStore.getState().toast(`已用 ${res.tool} 格式化`, "ok");
      }
    } catch (e) {
      useWorkspaceStore.getState().toast(apiMessage(e), "error");
    }
  };

  const jumpToLocalSymbol = (word: string): boolean => {
    const view = viewRef.current;
    if (!view || !word) return false;
    const symbols = useEditorStore.getState().outlineSymbols;
    const findSym = (list: typeof symbols): number | null => {
      for (const s of list) {
        if (s.name === word) return s.line;
        const inner = findSym(s.children);
        if (inner !== null) return inner;
      }
      return null;
    };
    const hitLine = findSym(symbols);
    if (hitLine !== null) {
      const ln = Math.min(Math.max(1, hitLine + 1), view.state.doc.lines);
      const pos = view.state.doc.line(ln).from;
      view.dispatch({ selection: { anchor: pos } });
      requestAnimationFrame(() => {
        const coords = view.coordsAtPos(pos);
        if (coords) {
          const sr = view.scrollDOM.getBoundingClientRect();
          smoothScrollScroller(view.scrollDOM, Math.max(0, view.scrollDOM.scrollTop + (coords.top - sr.top) - sr.height * 0.35), 125);
        }
      });
      return true;
    }
    return false;
  };

  const openEditorContextMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const view = viewRef.current;
    if (!view) return;

    // Match Winc's place_context_caret: move caret to click position when outside current selection.
    const pos = view.posAtCoords({ x: e.clientX, y: e.clientY });
    if (pos !== null) {
      const main = view.state.selection.main;
      if (main.empty || pos < main.from || pos > main.to) {
        view.dispatch({ selection: { anchor: pos } });
      }
    }

    const sel = view.state.selection.main;
    const hasSelection = !sel.empty;
    const startLine = view.state.doc.lineAt(sel.from).number;
    const endLine = view.state.doc.lineAt(hasSelection ? Math.max(sel.from, sel.to - 1) : sel.to).number;
    const wordRange = view.state.wordAt(sel.head);
    const wordAtCaret = hasSelection
      ? view.state.sliceDoc(sel.from, sel.to).trim()
      : wordRange
        ? view.state.sliceDoc(wordRange.from, wordRange.to)
        : "";
    const bookmarked = tab.bookmarks.includes(startLine);
    const editable = !tab.readonly;
    const saved = !tab.id.startsWith("untitled:");
    const selectedText = hasSelection ? view.state.sliceDoc(sel.from, sel.to) : "";
    const activeLineObj = view.state.doc.lineAt(sel.head);
    const lineOrSelText = hasSelection ? selectedText : activeLineObj.text;
    const toast = useWorkspaceStore.getState().toast;

    const copyText = (text: string, label?: string) => {
      void navigator.clipboard?.writeText(text).then(
        () => { if (label) toast(label, "ok"); },
        () => toast("无法访问剪贴板", "error"),
      );
    };

    const codeRef = hasSelection && endLine > startLine
      ? `${tab.path}:${startLine}-${endLine}`
      : `${tab.path}:${startLine}`;

    const pasteFromClipboard = () => {
      if (!editable) return;
      void navigator.clipboard?.readText().then(
        (txt) => {
          const cur = view.state.selection.main;
          view.dispatch({ changes: { from: cur.from, to: cur.to, insert: txt } });
          view.focus();
        },
        () => toast("浏览器拒绝读取剪贴板，请使用 Ctrl+V", "error"),
      );
    };

    const cutSelection = () => {
      if (!editable) return;
      if (hasSelection) {
        copyText(selectedText);
        view.dispatch({ changes: { from: sel.from, to: sel.to, insert: "" } });
      } else {
        copyText(activeLineObj.text + "\n");
        const delTo = Math.min(view.state.doc.length, activeLineObj.to + 1);
        view.dispatch({ changes: { from: activeLineObj.from, to: delTo, insert: "" } });
      }
      view.focus();
    };

    const showFileHistory = () => {
      if (!isRepo) return;
      usePrefsStore.getState().update({ gitPanelOpen: true });
      void useGitStore.getState().openFileHistory(tab.path);
    };

    const compareItems = [
      {
        label: hasSelection ? "与剪贴板比较选区" : "与剪贴板比较",
        onClick: () => {
          void navigator.clipboard?.readText().then(
            (clipText) => {
              const target = hasSelection ? selectedText : view.state.doc.toString();
              openDiff({
                mode: "memory",
                path: tab.path,
                leftContent: clipText,
                rightContent: target,
                leftTitle: "剪贴板",
                rightTitle: hasSelection ? `${tab.name} (选区)` : tab.name,
                label: `剪贴板 ↔ ${tab.name}`,
              });
            },
            () => toast("浏览器拒绝读取剪贴板，请允许剪贴板权限后重试", "error"),
          );
        },
      },
      {
        label: "与已保存的版本比较",
        disabled: !saved || !isRepo,
        onClick: () => {
          if (saved && isRepo) {
            openDiff({ mode: "worktree", path: tab.path, label: `${tab.name} (工作区)` });
          }
        },
      },
      ...(isRepo
        ? [
            {
              label: "与上一次提交比较",
              onClick: () =>
                openDiff({ mode: "unstaged", path: tab.path, label: `${tab.name} (HEAD)` }),
            },
            {
              label: "与分支比较…",
              onClick: () => {
                const branch = window.prompt("输入要比较的分支或提交号：", "main");
                if (branch?.trim()) {
                  openDiff({
                    mode: "commit",
                    path: tab.path,
                    left: branch.trim(),
                    right: "HEAD",
                    label: `${tab.name} (${branch.trim()})`,
                  });
                }
              },
            },
          ]
        : []),
    ];

    showMenu(e.clientX, e.clientY, [
      {
        label: "转到定义",
        shortcut: "Ctrl+B",
        onClick: () => {
          if (lspActiveRef.current && lspJumpToDefinition(view)) return;
          if (!jumpToLocalSymbol(wordAtCaret)) {
            if (wordAtCaret) {
              useWorkspaceStore.getState().requestSearch(wordAtCaret, {
                caseSensitive: true,
                wholeWord: true,
                regex: false,
              });
            } else {
              toast("请将光标放在符号上", "ok");
            }
          }
        },
      },
      {
        label: "在侧边打开定义",
        onClick: () => {
          useEditorStore.getState().setSplitTab(tab.id, "row");
          if (lspActiveRef.current && lspJumpToDefinition(view)) return;
          if (!jumpToLocalSymbol(wordAtCaret) && wordAtCaret) {
            useWorkspaceStore.getState().requestSearch(wordAtCaret, {
              caseSensitive: true,
              wholeWord: true,
              regex: false,
            });
          }
        },
      },
      ...(lspActiveRef.current
        ? [
            { label: "转到声明", onClick: () => void lspJumpToDeclaration(view) },
            { label: "转到类型定义", onClick: () => void lspJumpToTypeDefinition(view) },
            { label: "转到实现", onClick: () => void lspJumpToImplementation(view) },
            { label: "重命名符号", shortcut: "F2", onClick: () => void lspRenameSymbol(view) },
          ]
        : []),
      {
        label: "查找引用",
        shortcut: "Alt+F7",
        onClick: () => {
          if (lspActiveRef.current && lspFindReferences(view)) return;
          if (!wordAtCaret) {
            toast("请将光标放在标识符上", "ok");
            return;
          }
          useWorkspaceStore.getState().requestSearch(wordAtCaret, {
            caseSensitive: true,
            wholeWord: true,
            regex: false,
          });
        },
      },
      ...(hasSelection
        ? [
            {
              label: "在文件中查找",
              shortcut: "Ctrl+Shift+F",
              onClick: () =>
                useWorkspaceStore.getState().requestSearch(selectedText.trim(), {
                  caseSensitive: false,
                  wholeWord: false,
                  regex: false,
                }),
            },
          ]
        : []),
      { separator: true },
      {
        label: "添加书签",
        shortcut: "F11",
        disabled: bookmarked,
        onClick: () => {
          if (!bookmarked) {
            toggleBookmark(tab.id, startLine);
            toast(`已在第 ${startLine} 行添加书签`, "ok");
          }
        },
      },
      {
        label: "移除书签",
        shortcut: "F11",
        disabled: !bookmarked,
        onClick: () => {
          if (bookmarked) {
            toggleBookmark(tab.id, startLine);
            toast(`已移除第 ${startLine} 行书签`, "ok");
          }
        },
      },
      {
        label: "列出书签",
        shortcut: "Shift+F11",
        onClick: () => {
          if (tab.bookmarks.length === 0) {
            toast("当前文件没有书签", "ok");
            return;
          }
          showMenu(
            e.clientX + 12,
            e.clientY + 12,
            tab.bookmarks.map((ln) => ({
              label: `${tab.name}:${ln}`,
              onClick: () => {
                const lineNo = Math.min(Math.max(1, ln), view.state.doc.lines);
                const p = view.state.doc.line(lineNo).from;
                view.dispatch({ selection: { anchor: p } });
                requestAnimationFrame(() => {
                  const coords = view.coordsAtPos(p);
                  if (coords) {
                    const sr = view.scrollDOM.getBoundingClientRect();
                    smoothScrollScroller(view.scrollDOM, Math.max(0, view.scrollDOM.scrollTop + (coords.top - sr.top) - sr.height * 0.35), 125);
                  }
                  view.focus();
                });
              },
            })),
          );
        },
      },
      { separator: true },
      {
        label: "格式化文档",
        shortcut: "Ctrl+Alt+L",
        disabled: !editable,
        onClick: () => void formatCurrent(),
      },
      ...(hasSelection
        ? [
            {
              label: "格式化选区",
              disabled: !editable,
              onClick: () => void formatCurrent(),
            },
          ]
        : []),
      {
        label: "修复问题",
        disabled: !editable,
        onClick: () => void formatCurrent(),
      },
      { separator: true },
      { label: "比较", children: compareItems },
      { separator: true },
      { label: "剪切", shortcut: "Ctrl+X", disabled: !editable, onClick: cutSelection },
      { label: "复制", shortcut: "Ctrl+C", onClick: () => copyText(lineOrSelText) },
      { label: "粘贴", shortcut: "Ctrl+V", disabled: !editable, onClick: pasteFromClipboard },
      {
        label: "复制代码引用",
        shortcut: "Ctrl+Shift+Alt+C",
        onClick: () => copyText(codeRef, `已复制 ${codeRef}`),
      },
      ...(isRepo
        ? [
            {
              label: "复制仓库网页链接",
              onClick: () => {
                const q = new URLSearchParams({ host: activeHost?.id ?? "local", path: tab.path, line: String(startLine) });
                if (activeRepo) q.set("repo", activeRepo);
                void api<{ url: string }>(`/api/git/web-url?${q.toString()}`)
                  .then((res) => copyText(res.url, `已复制 ${res.url}`))
                  .catch((err) => toast(apiMessage(err), "error"));
              },
            },
            {
              label: "在远程仓库中打开",
              onClick: () => {
                const q = new URLSearchParams({ host: activeHost?.id ?? "local", path: tab.path, line: String(startLine) });
                if (activeRepo) q.set("repo", activeRepo);
                void api<{ url: string }>(`/api/git/web-url?${q.toString()}`)
                  .then((res) => window.open(res.url, "_blank", "noopener"))
                  .catch((err) => toast(apiMessage(err), "error"));
              },
            },
            { separator: true },
            { label: "显示当前文件的历史", onClick: showFileHistory },
            {
              label: "显示所选代码的历史",
              disabled: !hasSelection,
              onClick: showFileHistory,
            },
            {
              label: tab.blameGutter ? "隐藏逐行追溯" : "逐行追溯",
              onClick: () => toggleBlameGutter(tab.id),
            },
          ]
        : []),
    ]);
  };

  return (
    <div
      className="editor-cm-wrap winc-caret-host"
      style={{ position: "relative" }}
      onContextMenu={openEditorContextMenu}
    >
      {tab.externalConflict && (
        <div
          style={{
            padding: "5px 12px",
            background: "color-mix(in srgb, var(--warning) 16%, transparent)",
            borderBottom: "1px solid var(--separator)",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            fontSize: 12,
          }}
        >
          <span>文件已在磁盘上被修改</span>
          <span style={{ display: "inline-flex", gap: 6 }}>
            <button
              type="button"
              className="winc-btn"
              style={{ height: 22 }}
              onClick={() => void useEditorStore.getState().reloadTab(tab.id)}
            >
              重新加载
            </button>
          </span>
        </div>
      )}

      {findOpen && (
        <div className="find-bar">
          <div className="find-bar-row">
            <button
              type="button"
              className="icon-btn"
              style={{ width: 20, height: 20 }}
              onClick={() => setFindOpen(true, !findReplaceOpen)}
              title="切换替换"
            >
              <IconChevron size={11} dir={findReplaceOpen ? "down" : "right"} />
            </button>
            <input
              autoFocus
              className="winc-input"
              style={{ flex: 1, height: 24 }}
              placeholder="查找…"
              value={findText}
              onChange={(e) => setFindText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") findNext(e.shiftKey);
                else if (e.key === "Escape") setFindOpen(false);
              }}
            />
            <button
              type="button"
              className={`search-opt-btn${caseSens ? " active" : ""}`}
              onClick={() => setCaseSens(!caseSens)}
              title="区分大小写"
            >
              Aa
            </button>
            <button type="button" className="icon-btn" style={{ width: 22, height: 22 }} onClick={() => findNext(true)} title="上一个">
              ↑
            </button>
            <button type="button" className="icon-btn" style={{ width: 22, height: 22 }} onClick={() => findNext(false)} title="下一个">
              ↓
            </button>
            <button type="button" className="icon-btn" style={{ width: 22, height: 22 }} onClick={() => void formatCurrent()} title="格式化">
              {"{}"}
            </button>
            <button type="button" className="icon-btn" style={{ width: 22, height: 22 }} onClick={() => setFindOpen(false)} title="关闭">
              <IconClose size={12} />
            </button>
          </div>
          {findReplaceOpen && (
            <div className="find-bar-row" style={{ paddingLeft: 24 }}>
              <input
                className="winc-input"
                style={{ flex: 1, height: 24 }}
                placeholder="替换为…"
                value={replaceText}
                onChange={(e) => setReplaceText(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") replaceCurrent();
                  else if (e.key === "Escape") setFindOpen(false);
                }}
              />
              <button type="button" className="winc-btn" style={{ height: 24, padding: "0 8px" }} onClick={replaceCurrent}>
                替换
              </button>
              <button type="button" className="winc-btn" style={{ height: 24, padding: "0 8px" }} onClick={replaceAll}>
                全部
              </button>
            </div>
          )}
        </div>
      )}

      <div ref={containerRef} style={{ flex: 1, minHeight: 0, overflow: "hidden" }} />
    </div>
  );
};
