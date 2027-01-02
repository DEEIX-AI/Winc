import { create } from "zustand";
import { api, apiMessage, baseName } from "../api/client";
import type { DiagnosticItem, OutlineSymbol, ReadResponse, WriteResponse } from "../types";
import { useWorkspaceStore } from "./workspaceStore";
import { usePrefsStore } from "./prefsStore";

export type TabKind = "file" | "diff" | "large" | "combined";
export type ViewMode = "source" | "split" | "preview";

export interface DiffSpec {
  mode: "worktree" | "staged" | "unstaged" | "commit" | "range" | "memory";
  path: string;
  from?: string;
  left?: string;
  right?: string;
  leftContent?: string;
  rightContent?: string;
  leftTitle?: string;
  rightTitle?: string;
  label: string;
}

export interface EditorTab {
  id: string;
  kind: TabKind;
  path: string;
  name: string;
  content: string;
  original: string;
  version: string | null;
  bom: boolean;
  eol: "lf" | "crlf" | "mixed";
  size: number;
  dirty: boolean;
  externalConflict: boolean;
  binary: boolean;
  tooLarge: boolean;
  readonly: boolean;
  pinned: boolean;
  hexMode: boolean;
  blameGutter: boolean;
  bookmarks: number[];
  viewMode: ViewMode;
  diff?: DiffSpec;
  cursorLine: number;
  cursorCol: number;
  cursorCount: number;
  selectionLen: number;
  jumpTarget?: { line: number; col: number; nonce: number };
}

interface NavEntry {
  tabId: string;
  line: number;
  col: number;
}

interface EditorStore {
  tabs: EditorTab[];
  activeTabId: string | null;
  splitTabId: string | null;
  splitAxis: "row" | "column";
  history: NavEntry[];
  historyIndex: number;
  findOpen: boolean;
  findReplaceOpen: boolean;
  outlineSymbols: OutlineSymbol[];
  diagnostics: DiagnosticItem[];
  openFile: (path: string, line?: number, col?: number) => Promise<void>;
  openDiff: (spec: DiffSpec) => void;
  openCombinedDiff: () => void;
  newUntitled: () => void;
  closeTab: (id: string) => void;
  closeOtherTabs: (id: string) => void;
  closeAllTabs: () => void;
  setActiveTab: (id: string | null) => void;
  setSplitTab: (id: string | null, axis?: "row" | "column") => void;
  togglePinTab: (id: string) => void;
  updateContent: (id: string, content: string) => void;
  updateCursor: (id: string, line: number, col: number, selectionLen: number, cursorCount?: number) => void;
  setViewMode: (id: string, mode: ViewMode) => void;
  toggleReadonly: (id: string) => void;
  toggleHexMode: (id: string) => void;
  toggleBlameGutter: (id: string) => void;
  toggleBookmark: (id: string, line: number) => void;
  reorderTabs: (fromId: string, toId: string) => void;
  setTabEol: (id: string, eol: "lf" | "crlf" | "mixed") => void;
  saveTab: (id?: string, forceVersion?: string) => Promise<void>;
  reloadTab: (id: string) => Promise<void>;
  markExternalChange: (paths: string[]) => Promise<void>;
  goBack: () => void;
  goForward: () => void;
  setFindOpen: (open: boolean, replace?: boolean) => void;
  setOutlineSymbols: (symbols: OutlineSymbol[]) => void;
  setDiagnostics: (items: DiagnosticItem[]) => void;
  resetAll: () => void;
  activeTab: () => EditorTab | undefined;
}

let untitledSeq = 0;
let jumpNonce = 0;

export function isPreviewable(name: string): "markdown" | "image" | "table" | "pdf" | "doc" | null {
  const lower = name.toLowerCase();
  const dot = lower.lastIndexOf(".");
  const ext = dot >= 0 ? lower.slice(dot + 1) : "";
  if (["md", "markdown", "mdx"].includes(ext)) return "markdown";
  if (["png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "bmp", "avif"].includes(ext)) return "image";
  if (["csv", "tsv", "xlsx", "xls", "ods", "sqlite", "sqlite3", "db"].includes(ext)) return "table";
  if (ext === "pdf") return "pdf";
  if (["docx", "epub"].includes(ext)) return "doc";
  return null;
}

export const useEditorStore = create<EditorStore>((set, get) => ({
  tabs: [],
  activeTabId: null,
  splitTabId: null,
  splitAxis: "row",
  history: [],
  historyIndex: -1,
  findOpen: false,
  findReplaceOpen: false,
  outlineSymbols: [],
  diagnostics: [],
  activeTab: () => get().tabs.find((t) => t.id === get().activeTabId),
  openFile: async (path, line, col) => {
    const hostId = useWorkspaceStore.getState().activeHostId;
    if (!hostId) return;
    const id = `file:${path}`;
    const existing = get().tabs.find((t) => t.id === id);
    if (existing) {
      set((s) => ({
        activeTabId: id,
        tabs:
          line !== undefined
            ? s.tabs.map((t) =>
                t.id === id
                  ? { ...t, jumpTarget: { line, col: col ?? 0, nonce: ++jumpNonce } }
                  : t,
              )
            : s.tabs,
        history: [...s.history.slice(0, s.historyIndex + 1), { tabId: id, line: line ?? existing.cursorLine, col: col ?? existing.cursorCol }],
        historyIndex: s.historyIndex + 1,
      }));
      return;
    }

    const previewKind = isPreviewable(baseName(path));
    if (previewKind === "image" || previewKind === "pdf" || previewKind === "doc") {
      const tab: EditorTab = {
        id,
        kind: "file",
        path,
        name: baseName(path),
        content: "",
        original: "",
        version: null,
        bom: false,
        eol: "lf",
        size: 0,
        dirty: false,
        externalConflict: false,
        binary: previewKind !== "doc",
        tooLarge: false,
        readonly: false,
        pinned: false,
        hexMode: false,
        blameGutter: false,
        bookmarks: [],
        viewMode: "preview",
        cursorLine: 0,
        cursorCol: 0,
        cursorCount: 1,
        selectionLen: 0,
      };
      set((s) => ({
        tabs: [...s.tabs, tab],
        activeTabId: id,
        history: [...s.history.slice(0, s.historyIndex + 1), { tabId: id, line: 0, col: 0 }],
        historyIndex: s.historyIndex + 1,
      }));
      return;
    }

    try {
      const resp = await api<ReadResponse>(
        `/api/fs/read?host=${encodeURIComponent(hostId)}&path=${encodeURIComponent(path)}`,
      );
      let tab: EditorTab;
      if (resp.kind === "text") {
        tab = {
          id,
          kind: "file",
          path,
          name: baseName(path),
          content: resp.content,
          original: resp.content,
          version: resp.version,
          bom: resp.bom,
          eol: resp.eol,
          size: resp.size,
          dirty: false,
          externalConflict: false,
          binary: false,
          tooLarge: false,
          readonly: false,
          pinned: false,
          hexMode: false,
          blameGutter: false,
          bookmarks: usePrefsStore.getState().prefs.bookmarks[`${hostId}:${path}`] ?? [],
          viewMode: previewKind === "table" ? "preview" : "source",
          cursorLine: line ?? 0,
          cursorCol: col ?? 0,
          cursorCount: 1,
          selectionLen: 0,
          jumpTarget: line !== undefined ? { line, col: col ?? 0, nonce: ++jumpNonce } : undefined,
        };
      } else if (resp.kind === "binary") {
        tab = {
          id,
          kind: "file",
          path,
          name: baseName(path),
          content: "",
          original: "",
          version: null,
          bom: false,
          eol: "lf",
          size: resp.size,
          dirty: false,
          externalConflict: false,
          binary: true,
          tooLarge: false,
          readonly: false,
          pinned: false,
          hexMode: previewKind === null,
          blameGutter: false,
          bookmarks: [],
          viewMode: previewKind ? "preview" : "source",
          cursorLine: 0,
          cursorCol: 0,
          cursorCount: 1,
          selectionLen: 0,
        };
      } else {
        tab = {
          id,
          kind: "large",
          path,
          name: baseName(path),
          content: "",
          original: "",
          version: null,
          bom: false,
          eol: "lf",
          size: resp.size,
          dirty: false,
          externalConflict: false,
          binary: false,
          tooLarge: true,
          readonly: true,
          pinned: false,
          hexMode: false,
          blameGutter: false,
          bookmarks: [],
          viewMode: "source",
          cursorLine: 0,
          cursorCol: 0,
          cursorCount: 1,
          selectionLen: 0,
        };
      }
      set((s) => ({
        tabs: [...s.tabs.filter((t) => t.id !== id), tab],
        activeTabId: id,
        history: [...s.history.slice(0, s.historyIndex + 1), { tabId: id, line: line ?? 0, col: col ?? 0 }],
        historyIndex: s.historyIndex + 1,
      }));
    } catch (e) {
      useWorkspaceStore.getState().toast(`打开失败：${apiMessage(e)}`, "error");
    }
  },
  openDiff: (spec) => {
    const id = `diff:${spec.mode}:${spec.left ?? ""}:${spec.right ?? ""}:${spec.path}`;
    const existing = get().tabs.find((t) => t.id === id);
    if (existing) {
      set({ activeTabId: id });
      return;
    }
    const tab: EditorTab = {
      id,
      kind: "diff",
      path: spec.path,
      name: spec.label,
      content: "",
      original: "",
      version: null,
      bom: false,
      eol: "lf",
      size: 0,
      dirty: false,
      externalConflict: false,
      binary: false,
      tooLarge: false,
      readonly: true,
      pinned: false,
      hexMode: false,
      blameGutter: false,
      bookmarks: [],
      viewMode: "source",
      diff: spec,
      cursorLine: 0,
      cursorCol: 0,
      cursorCount: 1,
      selectionLen: 0,
    };
    set((s) => ({ tabs: [...s.tabs, tab], activeTabId: id }));
  },
  openCombinedDiff: () => {
    const id = "combined:uncommitted";
    if (get().tabs.some((t) => t.id === id)) {
      set({ activeTabId: id });
      return;
    }
    const tab: EditorTab = {
      id,
      kind: "combined",
      path: "未提交的更改",
      name: "未提交的更改",
      content: "",
      original: "",
      version: null,
      bom: false,
      eol: "lf",
      size: 0,
      dirty: false,
      externalConflict: false,
      binary: false,
      tooLarge: false,
      readonly: true,
      pinned: false,
      hexMode: false,
      blameGutter: false,
      bookmarks: [],
      viewMode: "source",
      cursorLine: 0,
      cursorCol: 0,
      cursorCount: 1,
      selectionLen: 0,
    };
    set((s) => ({ tabs: [...s.tabs, tab], activeTabId: id }));
  },
  newUntitled: () => {
    const idx = ++untitledSeq;
    const id = `untitled:${idx}`;
    const tab: EditorTab = {
      id,
      kind: "file",
      path: `Untitled-${idx}`,
      name: `Untitled-${idx}`,
      content: "",
      original: "",
      version: null,
      bom: false,
      eol: "lf",
      size: 0,
      dirty: false,
      externalConflict: false,
      binary: false,
      tooLarge: false,
      readonly: false,
      pinned: false,
      hexMode: false,
      blameGutter: false,
      bookmarks: [],
      viewMode: "source",
      cursorLine: 0,
      cursorCol: 0,
      cursorCount: 1,
      selectionLen: 0,
    };
    set((s) => ({ tabs: [...s.tabs, tab], activeTabId: id }));
  },
  closeTab: (id) => {
    const { tabs, activeTabId, splitTabId } = get();
    const idx = tabs.findIndex((t) => t.id === id);
    if (idx < 0) return;
    const tab = tabs[idx];
    if (tab.dirty && !window.confirm(`「${tab.name}」有未保存的修改，确定关闭？`)) return;
    const next = tabs.filter((t) => t.id !== id);
    let nextActive = activeTabId;
    if (activeTabId === id) {
      nextActive = next[idx]?.id ?? next[idx - 1]?.id ?? null;
    }
    set({
      tabs: next,
      activeTabId: nextActive,
      splitTabId: splitTabId === id ? null : splitTabId,
    });
  },
  closeOtherTabs: (id) => {
    const keep = get().tabs.filter((t) => t.id === id || t.dirty);
    set({ tabs: keep, activeTabId: id });
  },
  closeAllTabs: () => {
    const dirty = get().tabs.some((t) => t.dirty);
    if (dirty && !window.confirm("存在未保存的修改，确定关闭全部标签页？")) return;
    set({ tabs: [], activeTabId: null, splitTabId: null });
  },
  setActiveTab: (activeTabId) => set({ activeTabId }),
  setSplitTab: (splitTabId, axis) =>
    set((s) => ({ splitTabId, splitAxis: axis ?? s.splitAxis })),
  togglePinTab: (id) =>
    set((s) => {
      const next = s.tabs.map((t) => (t.id === id ? { ...t, pinned: !t.pinned } : t));
      next.sort((a, b) => Number(b.pinned) - Number(a.pinned));
      return { tabs: next };
    }),
  updateContent: (id, content) =>
    set((s) => ({
      tabs: s.tabs.map((t) =>
        t.id === id ? { ...t, content, dirty: content !== t.original } : t,
      ),
    })),
  updateCursor: (id, cursorLine, cursorCol, selectionLen, cursorCount = 1) =>
    set((s) => ({
      tabs: s.tabs.map((t) =>
        t.id === id ? { ...t, cursorLine, cursorCol, selectionLen, cursorCount } : t,
      ),
    })),
  setViewMode: (id, viewMode) =>
    set((s) => ({
      tabs: s.tabs.map((t) => (t.id === id ? { ...t, viewMode } : t)),
    })),
  toggleReadonly: (id) =>
    set((s) => ({
      tabs: s.tabs.map((t) => (t.id === id ? { ...t, readonly: !t.readonly } : t)),
    })),
  toggleHexMode: (id) =>
    set((s) => ({
      tabs: s.tabs.map((t) => (t.id === id ? { ...t, hexMode: !t.hexMode } : t)),
    })),
  toggleBlameGutter: (id) =>
    set((s) => ({
      tabs: s.tabs.map((t) => (t.id === id ? { ...t, blameGutter: !t.blameGutter } : t)),
    })),
  toggleBookmark: (id, line) =>
    set((s) => {
      const hostId = useWorkspaceStore.getState().activeHostId ?? "local";
      let savedKey: string | null = null;
      let savedMarks: number[] = [];
      const tabs = s.tabs.map((t) => {
        if (t.id !== id) return t;
        const has = t.bookmarks.includes(line);
        const bookmarks = has
          ? t.bookmarks.filter((l) => l !== line)
          : [...t.bookmarks, line].sort((a, b) => a - b);
        if (t.kind === "file" && !t.id.startsWith("untitled:")) {
          savedKey = `${hostId}:${t.path}`;
          savedMarks = bookmarks;
        }
        return { ...t, bookmarks };
      });
      if (savedKey) {
        const cur = { ...usePrefsStore.getState().prefs.bookmarks };
        if (savedMarks.length > 0) cur[savedKey] = savedMarks;
        else delete cur[savedKey];
        usePrefsStore.getState().update({ bookmarks: cur });
      }
      return { tabs };
    }),
  reorderTabs: (fromId, toId) =>
    set((s) => {
      if (fromId === toId) return s;
      const from = s.tabs.findIndex((t) => t.id === fromId);
      const to = s.tabs.findIndex((t) => t.id === toId);
      if (from < 0 || to < 0) return s;
      const next = [...s.tabs];
      const [moved] = next.splice(from, 1);
      next.splice(to, 0, moved);
      return { tabs: next };
    }),
  setTabEol: (id, eol) =>
    set((s) => ({
      tabs: s.tabs.map((t) =>
        t.id === id ? { ...t, eol, dirty: true } : t,
      ),
    })),
  saveTab: async (targetId, forceVersion) => {
    const hostId = useWorkspaceStore.getState().activeHostId;
    const id = targetId ?? get().activeTabId;
    if (!hostId || !id) return;
    const tab = get().tabs.find((t) => t.id === id);
    if (!tab || tab.kind !== "file" || tab.binary || tab.tooLarge) return;

    let path = tab.path;
    let version = forceVersion ?? tab.version;
    if (tab.id.startsWith("untitled:")) {
      const name = window.prompt("保存为（相对当前工作区根路径）", tab.name);
      if (!name) return;
      path = name.trim();
      version = null;
    }
    try {
      const resp = await api<WriteResponse>("/api/fs/write", {
        method: "PUT",
        body: JSON.stringify({ host: hostId, path, content: tab.content, version }),
      });
      set((s) => ({
        tabs: s.tabs.map((t) =>
          t.id === id
            ? {
                ...t,
                id: `file:${path}`,
                path,
                name: baseName(path),
                original: t.content,
                version: resp.version,
                dirty: false,
                externalConflict: false,
              }
            : t,
        ),
        activeTabId: s.activeTabId === id ? `file:${path}` : s.activeTabId,
      }));
      useWorkspaceStore.getState().setNotice(`已保存 ${path}`);
    } catch (e: unknown) {
      const err = e as { code?: string; version?: string };
      if (err.code === "conflict" && err.version) {
        const overwrite = window.confirm(
          `「${tab.name}」已被外部修改。\n点击「确定」覆盖磁盘版本，点击「取消」重新加载磁盘内容。`,
        );
        if (overwrite) {
          await get().saveTab(id, err.version);
        } else {
          await get().reloadTab(id);
        }
        return;
      }
      useWorkspaceStore.getState().toast(`保存失败：${apiMessage(e)}`, "error");
    }
  },
  reloadTab: async (id) => {
    const hostId = useWorkspaceStore.getState().activeHostId;
    const tab = get().tabs.find((t) => t.id === id);
    if (!hostId || !tab || tab.kind !== "file") return;
    const resp = await api<ReadResponse>(
      `/api/fs/read?host=${encodeURIComponent(hostId)}&path=${encodeURIComponent(tab.path)}`,
    );
    if (resp.kind === "text") {
      set((s) => ({
        tabs: s.tabs.map((t) =>
          t.id === id
            ? {
                ...t,
                content: resp.content,
                original: resp.content,
                version: resp.version,
                bom: resp.bom,
                eol: resp.eol,
                size: resp.size,
                dirty: false,
                externalConflict: false,
              }
            : t,
        ),
      }));
    }
  },
  markExternalChange: async (paths) => {
    const setPaths = new Set(paths);
    for (const tab of get().tabs) {
      if (tab.kind !== "file" || !setPaths.has(tab.path)) continue;
      if (tab.dirty) {
        set((s) => ({
          tabs: s.tabs.map((t) => (t.id === tab.id ? { ...t, externalConflict: true } : t)),
        }));
      } else {
        await get().reloadTab(tab.id).catch(() => {});
      }
    }
  },
  goBack: () => {
    const { history, historyIndex } = get();
    if (historyIndex <= 0) return;
    const nextIdx = historyIndex - 1;
    const entry = history[nextIdx];
    set({ activeTabId: entry.tabId, historyIndex: nextIdx });
  },
  goForward: () => {
    const { history, historyIndex } = get();
    if (historyIndex >= history.length - 1) return;
    const nextIdx = historyIndex + 1;
    const entry = history[nextIdx];
    set({ activeTabId: entry.tabId, historyIndex: nextIdx });
  },
  setFindOpen: (findOpen, replace) =>
    set((s) => ({
      findOpen,
      findReplaceOpen: replace !== undefined ? replace : findOpen ? s.findReplaceOpen : false,
    })),
  setOutlineSymbols: (outlineSymbols) => set({ outlineSymbols }),
  setDiagnostics: (diagnostics) => set({ diagnostics }),
  resetAll: () =>
    set({
      tabs: [],
      activeTabId: null,
      splitTabId: null,
      history: [],
      historyIndex: -1,
      outlineSymbols: [],
      diagnostics: [],
    }),
}));
