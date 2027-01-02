import React, { useCallback, useEffect, useRef, useState } from "react";
import { api, apiMessage, baseName, setCsrfToken, stripBase, withBase, wsBaseUrl } from "./api/client";
import { LspManager } from "./lsp";
import { useEditorStore, isPreviewable } from "./stores/editorStore";
import { useGitStore } from "./stores/gitStore";
import { usePrefsStore } from "./stores/prefsStore";
import { useTerminalStore } from "./stores/terminalStore";
import { useThemeStore } from "./stores/themeStore";
import { useWorkspaceStore } from "./stores/workspaceStore";
import type { HostInfo, MeResponse, SearchFileResult, SearchMatch } from "./types";
import {
  FileIcon,
  IconArrowLeft,
  IconArrowRight,
  IconClose,
  IconPlus,
  IconSidebar,
} from "./icons/Icons";
import { ContextMenu, useMenuStore } from "./components/layout/ContextMenu";
import { StatusBar } from "./components/layout/StatusBar";
import { Sidebar } from "./components/sidebar/Sidebar";
import { WelcomeView } from "./components/editor/WelcomeView";
import { CodePane } from "./components/editor/CodePane";
import { DiffView } from "./components/diff/DiffView";
import { CombinedDiffView } from "./components/diff/CombinedDiffView";
import { PreviewPane } from "./components/preview/PreviewPane";
import { HexView } from "./components/preview/HexView";
import { TerminalPanel } from "./components/terminal/TerminalPanel";
import { GitPanel } from "./components/git/GitPanel";
import { QuickOpenModal } from "./components/overlays/QuickOpenModal";
import { SettingsModal } from "./components/overlays/SettingsModal";
import { PathPickerModal } from "./components/overlays/PathPickerModal";
import { t } from "./i18n/strings";

function requestedFolderFromUrl(): { folder: string; host?: string } | null {
  const params = new URLSearchParams(location.search);
  const folder = params.get("folder");
  const host = params.get("host") ?? undefined;
  if (folder && folder.trim()) return { folder: folder.trim(), host };
  let pathname = stripBase(location.pathname);
  try {
    pathname = decodeURIComponent(pathname);
  } catch {
    // keep raw
  }
  if (!pathname || pathname === "/" || pathname === "/index.html") return null;
  const trimmed = pathname.replace(/\/+$/, "");
  return { folder: trimmed === "" ? "/" : trimmed, host };
}

const LoginScreen: React.FC<{ onSuccess: () => void }> = ({ onSuccess }) => {
  const [password, setPassword] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      const resp = await api<{ csrfToken: string; auth: "none" | "password" }>("/api/login", {
        method: "POST",
        body: JSON.stringify({ password }),
      });
      setCsrfToken(resp.csrfToken);
      onSuccess();
    } catch (err) {
      setError(apiMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="login-shell">
      <form className="login-card" onSubmit={(e) => void submit(e)}>
        <div className="login-brand">
          <img src={withBase("/icon.svg")} alt="Winc" />
          <h1>Winc</h1>
        </div>
        <div className="login-sub">请登录以连接工作区</div>
        <input
          autoFocus
          type="password"
          className="winc-input"
          style={{ height: 34 }}
          placeholder="密码"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
        />
        <div className="login-error">{error}</div>
        <button type="submit" className="winc-btn primary" style={{ height: 34 }} disabled={busy}>
          登录
        </button>
      </form>
    </div>
  );
};

function matchShortcut(e: KeyboardEvent, combo: string | undefined, fallback: boolean): boolean {
  if (!combo || !combo.trim()) return fallback;
  const parts = combo.toLowerCase().split("+").map((p) => p.trim()).filter(Boolean);
  const wantCtrl = parts.includes("ctrl") || parts.includes("meta") || parts.includes("cmd");
  const wantAlt = parts.includes("alt") || parts.includes("opt");
  const wantShift = parts.includes("shift");
  const keyPart = parts.find((p) => !["ctrl", "meta", "cmd", "alt", "opt", "shift"].includes(p));
  if (!keyPart) return fallback;
  const actualKey = e.key.toLowerCase() === " " ? "space" : e.key.toLowerCase();
  return (
    (e.ctrlKey || e.metaKey) === wantCtrl &&
    e.altKey === wantAlt &&
    e.shiftKey === wantShift &&
    actualKey === keyPart
  );
}

function runnableCommandFor(relPath: string): string | null {
  const lower = relPath.toLowerCase();
  const dot = lower.lastIndexOf(".");
  if (dot < 0) return null;
  const ext = lower.slice(dot + 1);
  const quoted = `'${relPath.replace(/'/g, "'\\''")}'`;
  if (ext === "py") return `python3 ${quoted}`;
  if (ext === "sh" || ext === "bash") return `bash ${quoted}`;
  if (ext === "js" || ext === "mjs" || ext === "cjs") return `node ${quoted}`;
  if (ext === "ts" || ext === "mts") return `npx tsx ${quoted}`;
  if (ext === "go") return `go run ${quoted}`;
  if (ext === "rs") return `cargo run`;
  return null;
}

export const App: React.FC = () => {
  const lspManager = useRef(new LspManager((msg) => useWorkspaceStore.getState().setNotice(msg))).current;
  const wsRef = useRef<WebSocket | null>(null);
  const searchIdRef = useRef("");

  const {
    authChecked,
    loggedIn,
    activeHostId,
    hosts,
    searchRequest,
    setAuth,
    refreshHosts,
    openHostPath,
    setActiveView,
    toasts,
    dismissToast,
  } = useWorkspaceStore();
  const {
    tabs,
    activeTabId,
    splitTabId,
    splitAxis,
    setActiveTab,
    setSplitTab,
    togglePinTab,
    closeTab,
    closeOtherTabs,
    closeAllTabs,
    reorderTabs,
    saveTab,
    newUntitled,
    goBack,
    goForward,
    setViewMode,
    historyIndex,
    history,
  } = useEditorStore();
  const { maximized: gitMaximized, setMaximized: setGitMaximized, refreshAll: refreshGit, openFileHistory } =
    useGitStore();
  const { open: termOpen, maximized: termMaximized, setOpen: setTermOpen } = useTerminalStore();
  const { prefs, update: updatePrefs, load: loadPrefs } = usePrefsStore();
  const { loadThemes, applyTheme, setSystemDark, activeTheme } = useThemeStore();
  const showMenu = useMenuStore((s) => s.show);

  const [quickOpen, setQuickOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [pickerMode, setPickerMode] = useState<"folder" | "file" | null>(null);
  const [dragTabId, setDragTabId] = useState<string | null>(null);
  const [dragOverTabId, setDragOverTabId] = useState<string | null>(null);

  // Search state (lives in App so it survives switching sidebar tabs & uses /ws)
  const [searchQuery, setSearchQuery] = useState("");
  const [searchCase, setSearchCase] = useState(false);
  const [searchWord, setSearchWord] = useState(false);
  const [searchRegex, setSearchRegex] = useState(false);
  const [searchIgnored, setSearchIgnored] = useState(false);
  const [searchInclude, setSearchInclude] = useState("");
  const [searchExclude, setSearchExclude] = useState("");
  const [searchRunning, setSearchRunning] = useState(false);
  const [searchResults, setSearchResults] = useState<SearchFileResult[]>([]);
  const [searchTruncated, setSearchTruncated] = useState(false);
  const [searchError, setSearchError] = useState("");

  const boot = useCallback(async () => {
    try {
      const me = await api<MeResponse>("/api/me");
      setCsrfToken(me.csrfToken);
      setAuth(true, me.auth, me.version);
      await Promise.all([loadThemes(), loadPrefs()]);
      const list: HostInfo[] = await refreshHosts();
      const urlReq = requestedFolderFromUrl();
      if (urlReq) {
        const targetHost = urlReq.host ?? (list.some((h) => h.id === "local") ? "local" : list[0]?.id);
        if (targetHost) {
          const opened = await openHostPath(urlReq.folder, targetHost, false);
          if (opened?.file) void useEditorStore.getState().openFile(opened.file);
          return;
        }
      }
      const connected = list.find((h) => h.state === "connected") ?? list[0];
      if (connected) {
        useWorkspaceStore.setState({ activeHostId: connected.id });
        if (connected.state === "connected") {
          await useWorkspaceStore.getState().loadDir("", true);
        }
      }
    } catch {
      await loadThemes();
      await loadPrefs();
      setAuth(false, "password");
    }
  }, [setAuth, loadThemes, loadPrefs, refreshHosts, openHostPath]);

  useEffect(() => {
    void boot();
  }, [boot]);

  // Listen to OS color scheme changes
  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, [setSystemDark]);

  // Apply UI scale and custom code font family from prefs
  useEffect(() => {
    const scale = prefs.uiScale || 1;
    document.documentElement.style.zoom = scale === 1 ? "" : String(scale);
  }, [prefs.uiScale]);

  useEffect(() => {
    if (prefs.codeFontFamily.trim()) {
      document.documentElement.style.setProperty("--font-mono", prefs.codeFontFamily.trim());
    } else {
      document.documentElement.style.removeProperty("--font-mono");
    }
  }, [prefs.codeFontFamily]);

  // Apply Winc theme whenever prefs/systemDark/themes change
  const systemDark = useThemeStore((s) => s.systemDark);
  const themesLoaded = useThemeStore((s) => s.loaded);
  useEffect(() => {
    if (themesLoaded) {
      applyTheme(prefs.colorMode, prefs.lightTheme, prefs.darkTheme);
    }
  }, [themesLoaded, prefs.colorMode, prefs.lightTheme, prefs.darkTheme, systemDark, applyTheme]);

  // Load Git data & connect WebSocket watcher whenever activeHostId / root changes
  const activeRootReal = hosts.find((h) => h.id === activeHostId)?.rootReal;
  useEffect(() => {
    if (!loggedIn || !activeHostId || !activeRootReal) return;
    void refreshGit(activeHostId);

    const ws = new WebSocket(`${wsBaseUrl()}/ws`);
    wsRef.current = ws;
    let gitTimer: number | undefined;
    let treeTimer: number | undefined;

    ws.onopen = () => {
      ws.send(
        JSON.stringify({
          type: "watch.start",
          id: `watch-${activeHostId}`,
          host: activeHostId,
          root: "",
          recursive: true,
        }),
      );
    };

    ws.onmessage = (event) => {
      try {
        const msg = JSON.parse(String(event.data)) as Record<string, unknown>;
        const type = String(msg.type ?? "");
        if (type === "search.result" && msg.id === searchIdRef.current) {
          const item: SearchFileResult = {
            file: String(msg.file ?? ""),
            matches: (msg.matches as SearchMatch[]) ?? [],
            lossy: Boolean(msg.lossy),
          };
          setSearchResults((prev) => [...prev, item]);
        } else if (type === "search.end" && msg.id === searchIdRef.current) {
          setSearchRunning(false);
          setSearchTruncated(Boolean(msg.truncated));
        } else if (type === "search.error" && msg.id === searchIdRef.current) {
          setSearchRunning(false);
          setSearchError(String(msg.message ?? "搜索失败"));
        } else if (type === "watch.change") {
          const changed = (msg.paths as string[]) ?? [];
          void useEditorStore.getState().markExternalChange(changed);
          if (treeTimer) window.clearTimeout(treeTimer);
          treeTimer = window.setTimeout(() => void useWorkspaceStore.getState().refreshTree(), 200);
          if (gitTimer) window.clearTimeout(gitTimer);
          gitTimer = window.setTimeout(() => void useGitStore.getState().refreshStatus(activeHostId), 400);
        } else if (type === "watch.rescan") {
          void useWorkspaceStore.getState().refreshTree();
          void useGitStore.getState().refreshAll(activeHostId);
        } else if (type === "host.state") {
          void useWorkspaceStore.getState().refreshHosts();
        }
      } catch {
        // ignore invalid json
      }
    };

    return () => {
      if (gitTimer) window.clearTimeout(gitTimer);
      if (treeTimer) window.clearTimeout(treeTimer);
      try { ws.close(); } catch { /* ignore */ }
      if (wsRef.current === ws) wsRef.current = null;
    };
  }, [loggedIn, activeHostId, activeRootReal, refreshGit]);

  const startSearch = useCallback((override?: { text: string; caseSensitive?: boolean; wholeWord?: boolean; regex?: boolean }) => {
    const ws = wsRef.current;
    const text = (override?.text ?? searchQuery).trim();
    if (!ws || ws.readyState !== WebSocket.OPEN || !activeHostId || !text) return;
    const id = `s-${Date.now()}`;
    searchIdRef.current = id;
    setSearchResults([]);
    setSearchError("");
    setSearchTruncated(false);
    setSearchRunning(true);
    ws.send(
      JSON.stringify({
        type: "search.start",
        id,
        host: activeHostId,
        query: {
          text: override?.text ?? searchQuery,
          caseSensitive: override?.caseSensitive ?? searchCase,
          wholeWord: override?.wholeWord ?? searchWord,
          regex: override?.regex ?? searchRegex,
          include: searchInclude,
          exclude: searchExclude,
          includeIgnored: searchIgnored,
          required: "",
        },
      }),
    );
  }, [activeHostId, searchQuery, searchCase, searchWord, searchRegex, searchInclude, searchExclude, searchIgnored]);

  // Execute search immediately when FindReferences / FindInFiles dispatches workspaceStore.requestSearch
  useEffect(() => {
    if (!searchRequest) return;
    const nextCase = searchRequest.caseSensitive ?? searchCase;
    const nextWord = searchRequest.wholeWord ?? searchWord;
    const nextRegex = searchRequest.regex ?? searchRegex;
    setSearchQuery(searchRequest.text);
    setSearchCase(nextCase);
    setSearchWord(nextWord);
    setSearchRegex(nextRegex);
    startSearch({
      text: searchRequest.text,
      caseSensitive: nextCase,
      wholeWord: nextWord,
      regex: nextRegex,
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [searchRequest?.nonce]);

  const cancelSearch = useCallback(() => {
    const ws = wsRef.current;
    if (ws && ws.readyState === WebSocket.OPEN && searchIdRef.current) {
      ws.send(JSON.stringify({ type: "search.cancel", id: searchIdRef.current }));
    }
    setSearchRunning(false);
  }, []);

  // Global keyboard shortcuts matching Winc defaults + customOverrides
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!loggedIn) return;
      const target = e.target as HTMLElement | null;
      if (target?.dataset?.shortcutRecorder === "true") return;
      const mod = e.ctrlKey || e.metaKey;
      const cs = prefs.customShortcuts ?? {};
      if (matchShortcut(e, cs.newFile, e.altKey && e.key === "Insert")) {
        e.preventDefault();
        newUntitled();
      } else if (
        matchShortcut(
          e,
          cs.quickOpen,
          (mod && e.shiftKey && e.key.toLowerCase() === "n") || (mod && !e.shiftKey && e.key.toLowerCase() === "p"),
        )
      ) {
        e.preventDefault();
        setQuickOpen(true);
      } else if (matchShortcut(e, cs.findInFiles, mod && e.shiftKey && e.key.toLowerCase() === "f")) {
        e.preventDefault();
        updatePrefs({ sidebarOpen: true });
        setActiveView("search");
      } else if (matchShortcut(e, cs.toggleSidebar, mod && e.shiftKey && e.key === "F12")) {
        e.preventDefault();
        updatePrefs({ sidebarOpen: !prefs.sidebarOpen });
      } else if (matchShortcut(e, cs.openSettings, mod && e.altKey && e.key.toLowerCase() === "s")) {
        e.preventDefault();
        setSettingsOpen(true);
      } else if (matchShortcut(e, cs.openFolder, mod && !e.shiftKey && e.key.toLowerCase() === "o")) {
        e.preventDefault();
        setPickerMode("folder");
      } else if (matchShortcut(e, cs.toggleTerminal, mod && e.key === "`")) {
        e.preventDefault();
        setTermOpen(!termOpen);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [loggedIn, newUntitled, setActiveView, updatePrefs, prefs.sidebarOpen, prefs.customShortcuts, setTermOpen, termOpen]);

  // Drag splitters
  const startDrag = (
    kind: "sidebar" | "termH" | "termW" | "gitH",
    e: React.PointerEvent,
  ) => {
    e.preventDefault();
    const startX = e.clientX;
    const startY = e.clientY;
    const init = {
      sidebar: prefs.sidebarWidth,
      termH: prefs.terminalHeight,
      termW: prefs.terminalWidth,
      gitH: prefs.gitPanelHeight,
    };
    const onMove = (ev: PointerEvent) => {
      if (kind === "sidebar") {
        updatePrefs({ sidebarWidth: Math.max(170, Math.min(window.innerWidth - 320, init.sidebar + (ev.clientX - startX))) });
      } else if (kind === "termH") {
        updatePrefs({ terminalHeight: Math.max(100, Math.min(window.innerHeight - 220, init.termH - (ev.clientY - startY))) });
      } else if (kind === "termW") {
        updatePrefs({ terminalWidth: Math.max(220, Math.min(window.innerWidth - 400, init.termW - (ev.clientX - startX))) });
      } else if (kind === "gitH") {
        updatePrefs({ gitPanelHeight: Math.max(140, Math.min(window.innerHeight - 160, init.gitH - (ev.clientY - startY))) });
      }
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  if (!authChecked) return null;
  if (!loggedIn) return <LoginScreen onSuccess={() => void boot()} />;

  const activeTab = tabs.find((tab) => tab.id === activeTabId);
  const dark = activeTheme?.palette.dark ?? false;
  const previewKind = activeTab?.kind === "file" ? isPreviewable(activeTab.name) : null;
  const isTermRight = prefs.terminalDock === "right";

  const openTabContextMenu = (e: React.MouseEvent, tabId: string) => {
    e.preventDefault();
    e.stopPropagation();
    const idx = tabs.findIndex((item) => item.id === tabId);
    const tab = tabs[idx];
    if (!tab) return;
    const isFile = tab.kind === "file" && !tab.id.startsWith("untitled:");
    const isRepo = useGitStore.getState().isRepo;
    const closeSubset = (predicate: (i: number, dirty: boolean) => boolean) => {
      const keep = tabs.filter((item, i) => !predicate(i, item.dirty));
      const nextActive = keep.some((item) => item.id === activeTabId)
        ? activeTabId
        : keep[0]?.id ?? null;
      useEditorStore.setState({ tabs: keep, activeTabId: nextActive });
    };
    const revealInTree = () => {
      updatePrefs({ sidebarOpen: true });
      setActiveView("files");
      const parts = tab.path.split("/");
      const next = new Set(useWorkspaceStore.getState().expandedDirs);
      let acc = "";
      for (let i = 0; i < parts.length - 1; i++) {
        acc = acc ? `${acc}/${parts[i]}` : parts[i];
        next.add(acc);
      }
      useWorkspaceStore.setState({ expandedDirs: next, selectedTreePath: tab.path, selectedTreeKind: "file" });
      void Promise.all([...next].map((d) => useWorkspaceStore.getState().loadDir(d, false).catch(() => [])));
    };
    showMenu(e.clientX, e.clientY, [
      { label: "关闭", shortcut: "Ctrl+W", onClick: () => closeTab(tab.id) },
      { label: "关闭其他标签", disabled: tabs.length <= 1, onClick: () => closeOtherTabs(tab.id) },
      { label: "关闭左侧标签", disabled: idx <= 0, onClick: () => closeSubset((i) => i < idx) },
      { label: "关闭右侧标签", disabled: idx >= tabs.length - 1, onClick: () => closeSubset((i) => i > idx) },
      { label: "关闭已保存", disabled: !tabs.some((item) => !item.dirty), onClick: () => closeSubset((_, dirty) => !dirty) },
      { label: "关闭全部", onClick: closeAllTabs },
      { separator: true },
      { label: tab.pinned ? "取消固定标签" : "固定标签", onClick: () => togglePinTab(tab.id) },
      { label: "保存", shortcut: "Ctrl+S", disabled: tab.kind !== "file", onClick: () => void saveTab(tab.id) },
      {
        label: "另存为…",
        disabled: tab.kind !== "file" || tab.binary,
        onClick: () => {
          const target = window.prompt("另存为相对路径：", tab.path);
          if (!target?.trim() || !activeHostId) return;
          void api<{ version: string }>("/api/fs/write", {
            method: "PUT",
            body: JSON.stringify({ host: activeHostId, path: target.trim(), content: tab.content, version: null }),
          })
            .then(() => {
              useWorkspaceStore.getState().toast(`已另存为 ${target.trim()}`, "ok");
              void useEditorStore.getState().openFile(target.trim());
              void useWorkspaceStore.getState().refreshTree();
            })
            .catch((err) => useWorkspaceStore.getState().toast(apiMessage(err), "error"));
        },
      },
      {
        label: "重命名…",
        disabled: !isFile,
        onClick: () => {
          const nextName = window.prompt("输入新的文件名或相对路径：", tab.path);
          if (!nextName?.trim() || nextName.trim() === tab.path || !activeHostId) return;
          void api("/api/fs/rename", {
            method: "POST",
            body: JSON.stringify({ host: activeHostId, from: tab.path, to: nextName.trim() }),
          })
            .then(() => {
              closeTab(tab.id);
              void useEditorStore.getState().openFile(nextName.trim());
              void useWorkspaceStore.getState().refreshTree();
              useWorkspaceStore.getState().toast(`已重命名为 ${nextName.trim()}`, "ok");
            })
            .catch((err) => useWorkspaceStore.getState().toast(apiMessage(err), "error"));
        },
      },
      { separator: true },
      { label: "向右拆分", onClick: () => setSplitTab(tab.id, "row") },
      { label: "向下拆分", onClick: () => setSplitTab(tab.id, "column") },
      ...(splitTabId ? [{ label: "关闭拆分栏", onClick: () => setSplitTab(null) }] : []),
      { separator: true },
      { label: "复制相对路径", disabled: !isFile, onClick: () => void navigator.clipboard?.writeText(tab.path) },
      { label: "复制文件名", onClick: () => void navigator.clipboard?.writeText(baseName(tab.path)) },
      { separator: true },
      { label: "在文件树中显示", disabled: !isFile, onClick: revealInTree },
      ...(isRepo && isFile
        ? [
            {
              label: "查看文件历史",
              onClick: () => {
                updatePrefs({ gitPanelOpen: true });
                void openFileHistory(tab.path);
              },
            },
          ]
        : []),
    ]);
  };

  return (
    <div
      className="winc-shell"
      onContextMenu={(e) => {
        const el = e.target as HTMLElement | null;
        if (el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable || el.closest(".preview-pane"))) {
          return;
        }
        e.preventDefault();
      }}
    >
      {prefs.backgroundImageUrl.trim() && (
        <div
          className="winc-bg-layer"
          style={{
            backgroundImage: `url("${prefs.backgroundImageUrl.trim().replace(/"/g, '\\"')}")`,
            opacity: Math.max(0, Math.min(0.6, prefs.backgroundOpacity)),
          }}
        />
      )}
      {/* Upper Area: Sidebar Card + Editor Column Card */}
      {!gitMaximized && (
        <div className="winc-upper">
          <div
            className={`winc-sidebar-slot${prefs.sidebarOpen ? " open" : ""}`}
            style={{ width: prefs.sidebarOpen ? prefs.sidebarWidth : 0 }}
          >
            <Sidebar
              width={prefs.sidebarWidth}
              onToggleSidebar={() => updatePrefs({ sidebarOpen: false })}
              onOpenFolderPicker={() => setPickerMode("folder")}
              onOpenGitLogFile={(relPath) => {
                updatePrefs({ gitPanelOpen: true });
                void openFileHistory(relPath);
              }}
              searchProps={{
                queryText: searchQuery,
                setQueryText: setSearchQuery,
                caseSensitive: searchCase,
                setCaseSensitive: setSearchCase,
                wholeWord: searchWord,
                setWholeWord: setSearchWord,
                regex: searchRegex,
                setRegex: setSearchRegex,
                includeIgnored: searchIgnored,
                setIncludeIgnored: setSearchIgnored,
                include: searchInclude,
                setInclude: setSearchInclude,
                exclude: searchExclude,
                setExclude: setSearchExclude,
                running: searchRunning,
                results: searchResults,
                truncated: searchTruncated,
                error: searchError,
                onStart: () => startSearch(),
                onCancel: cancelSearch,
                onClear: () => setSearchResults([]),
              }}
            />
          </div>
          {prefs.sidebarOpen && (
            <div className="splitter splitter-v" onPointerDown={(e) => startDrag("sidebar", e)} />
          )}

          <div className="winc-editor-column">
            <div className="winc-editor-row">
              {!termMaximized && (
                <main className="winc-island winc-editor-card">
                  {/* Editor Top Bar (40px): Sidebar button (when closed) + Back/Forward + Tabs + + + Preview switch */}
                  <div className="editor-topbar">
                    {!prefs.sidebarOpen && (
                      <button
                        type="button"
                        className="icon-btn lg"
                        title="显示侧栏 (Ctrl+Shift+F12)"
                        onClick={() => updatePrefs({ sidebarOpen: true })}
                      >
                        <IconSidebar size={16} open={false} />
                      </button>
                    )}

                    <div className="editor-nav">
                      <button
                        type="button"
                        className="icon-btn"
                        disabled={historyIndex <= 0}
                        title="后退"
                        onClick={goBack}
                      >
                        <IconArrowLeft size={14} />
                      </button>
                      <button
                        type="button"
                        className="icon-btn"
                        disabled={historyIndex >= history.length - 1}
                        title="前进"
                        onClick={goForward}
                      >
                        <IconArrowRight size={14} />
                      </button>
                    </div>

                    <div className="tabs-strip" role="tablist">
                      {tabs.map((tab) => {
                        const active = tab.id === activeTabId;
                        const isDragOver = dragOverTabId === tab.id && dragTabId !== tab.id;
                        return (
                          <div
                            key={tab.id}
                            draggable
                            onDragStart={(e) => {
                              setDragTabId(tab.id);
                              e.dataTransfer.effectAllowed = "move";
                              e.dataTransfer.setData("text/plain", tab.id);
                            }}
                            onDragOver={(e) => {
                              e.preventDefault();
                              if (dragTabId && dragTabId !== tab.id) {
                                setDragOverTabId(tab.id);
                              }
                            }}
                            onDragLeave={() => {
                              if (dragOverTabId === tab.id) setDragOverTabId(null);
                            }}
                            onDrop={(e) => {
                              e.preventDefault();
                              const fromId = dragTabId || e.dataTransfer.getData("text/plain");
                              if (fromId && fromId !== tab.id) {
                                reorderTabs(fromId, tab.id);
                              }
                              setDragTabId(null);
                              setDragOverTabId(null);
                            }}
                            onDragEnd={() => {
                              setDragTabId(null);
                              setDragOverTabId(null);
                            }}
                            className={`editor-tab${active ? " active" : ""}${tab.pinned ? " pinned" : ""}${prefs.fullTabNames ? " full-name" : ""}${dragTabId === tab.id ? " dragging" : ""}${isDragOver ? " drag-over" : ""}`}
                            onClick={() => setActiveTab(tab.id)}
                            onContextMenu={(e) => openTabContextMenu(e, tab.id)}
                            onAuxClick={(e) => {
                              if (e.button === 1) closeTab(tab.id);
                            }}
                            title={tab.path}
                          >
                            <FileIcon name={baseName(tab.path)} dark={dark} size={13} />
                            <span className="editor-tab-name">{tab.name}</span>
                            {tab.dirty && <span className="tab-dirty-dot" />}
                            <button
                              type="button"
                              className={`editor-tab-close${tab.dirty ? " is-dirty" : ""}`}
                              onClick={(e) => {
                                e.stopPropagation();
                                closeTab(tab.id);
                              }}
                              title="关闭"
                            >
                              <IconClose size={11} />
                            </button>
                          </div>
                        );
                      })}
                      <button
                        type="button"
                        className="icon-btn"
                        title="新建文件 (Alt+Insert)"
                        onClick={newUntitled}
                      >
                        <IconPlus size={14} />
                      </button>
                    </div>

                    <div className="editor-top-actions">
                      {activeTab && activeTab.kind === "file" && !activeTab.id.startsWith("untitled:") && (() => {
                        const runCmd = runnableCommandFor(activeTab.path);
                        if (!runCmd) return null;
                        return (
                          <button
                            type="button"
                            className="icon-btn"
                            title={`运行当前文件 (${runCmd})`}
                            onClick={() => {
                              useTerminalStore.getState().queueCommand(runCmd);
                            }}
                          >
                            <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round">
                              <path d="M4.5 3L13 8L4.5 13Z" />
                            </svg>
                          </button>
                        );
                      })()}
                      {activeTab && previewKind && (previewKind === "markdown" || previewKind === "table") && (
                        <div className="preview-segments">
                          {(["source", "split", "preview"] as const).map((m) => (
                            <button
                              key={m}
                              type="button"
                              className={`preview-seg${activeTab.viewMode === m ? " active" : ""}`}
                              onClick={() => setViewMode(activeTab.id, m)}
                            >
                              {t(prefs.locale, m)}
                            </button>
                          ))}
                        </div>
                      )}
                    </div>
                  </div>

                  {/* Editor Content / Diff / Preview / Welcome (supports Split Pane!) */}
                  <div
                    className="editor-body"
                    style={
                      splitTabId && splitTabId !== activeTabId && splitAxis === "column"
                        ? { flexDirection: "column" }
                        : undefined
                    }
                  >
                    {!activeTab ? (
                      <WelcomeView
                        onOpenFile={() => setPickerMode("file")}
                        onOpenFolder={() => setPickerMode("folder")}
                        onNewFile={newUntitled}
                        onQuickOpen={() => setQuickOpen(true)}
                        onFindInFiles={() => {
                          updatePrefs({ sidebarOpen: true });
                          setActiveView("search");
                        }}
                        onToggleSidebar={() => updatePrefs({ sidebarOpen: !prefs.sidebarOpen })}
                        onOpenSettings={() => setSettingsOpen(true)}
                      />
                    ) : activeTab.kind === "combined" ? (
                      <CombinedDiffView />
                    ) : activeTab.kind === "diff" && activeTab.diff ? (
                      <DiffView spec={activeTab.diff} />
                    ) : activeTab.hexMode && activeTab.kind === "file" ? (
                      <HexView path={activeTab.path} name={activeTab.name} />
                    ) : activeTab.tooLarge ? (
                      <div className="tree-empty" style={{ padding: 24 }}>
                        文件超过编辑大小上限（{(activeTab.size / 1024 / 1024).toFixed(2)} MiB）。
                      </div>
                    ) : previewKind && activeTab.viewMode === "preview" ? (
                      <PreviewPane tab={activeTab} />
                    ) : previewKind && activeTab.viewMode === "split" ? (
                      <>
                        <CodePane tab={activeTab} lspManager={lspManager} />
                        <div style={{ width: 1, background: "var(--separator)", flex: "none" }} />
                        <PreviewPane tab={activeTab} />
                      </>
                    ) : activeTab.binary ? (
                      <div className="tree-empty" style={{ padding: 24 }}>
                        二进制文件，无法作为文本编辑。
                      </div>
                    ) : (
                      <CodePane tab={activeTab} lspManager={lspManager} />
                    )}
                    {(() => {
                      const second = splitTabId ? tabs.find((t) => t.id === splitTabId) : null;
                      if (!second || !activeTab || second.id === activeTab.id) return null;
                      return (
                        <>
                          <div
                            style={
                              splitAxis === "column"
                                ? { height: 1, background: "var(--separator)", flex: "none" }
                                : { width: 1, background: "var(--separator)", flex: "none" }
                            }
                          />
                          <div style={{ flex: 1, minWidth: 0, minHeight: 0, display: "flex", position: "relative" }}>
                            {second.kind === "combined" ? (
                              <CombinedDiffView />
                            ) : second.kind === "diff" && second.diff ? (
                              <DiffView spec={second.diff} />
                            ) : second.hexMode && second.kind === "file" ? (
                              <HexView path={second.path} name={second.name} />
                            ) : (
                              <CodePane tab={second} lspManager={lspManager} />
                            )}
                          </div>
                        </>
                      );
                    })()}
                  </div>

                  {/* Embedded Bottom Terminal (exact match to screenshot!) */}
                  {termOpen && !isTermRight && (
                    <>
                      <div className="splitter-inner-h" onPointerDown={(e) => startDrag("termH", e)} />
                      <TerminalPanel height={prefs.terminalHeight} />
                    </>
                  )}
                </main>
              )}

              {/* Maximized or Right-Docked Terminal */}
              {termOpen && (termMaximized || isTermRight) && (
                <>
                  {!termMaximized && (
                    <div className="splitter splitter-v" onPointerDown={(e) => startDrag("termW", e)} />
                  )}
                  <TerminalPanel width={prefs.terminalWidth} />
                </>
              )}
            </div>
          </div>
        </div>
      )}

      {/* Full-Width Bottom Git Panel Card */}
      {prefs.gitPanelOpen && (
        <>
          {!gitMaximized && (
            <div className="splitter splitter-h" onPointerDown={(e) => startDrag("gitH", e)} />
          )}
          <GitPanel
            height={prefs.gitPanelHeight}
            onHide={() => {
              setGitMaximized(false);
              updatePrefs({ gitPanelOpen: false });
            }}
          />
        </>
      )}

      {/* Global Bottom Status Bar (26px) */}
      <StatusBar
        gitPanelOpen={prefs.gitPanelOpen}
        onToggleGitPanel={() => {
          setGitMaximized(false);
          updatePrefs({ gitPanelOpen: !prefs.gitPanelOpen });
        }}
        onOpenSettings={() => setSettingsOpen(true)}
        onOpenFolderPicker={() => setPickerMode("folder")}
      />

      {/* Modals & Menus */}
      {quickOpen && (
        <QuickOpenModal
          onClose={() => setQuickOpen(false)}
          onOpenSettings={() => setSettingsOpen(true)}
          onOpenFolderPicker={() => setPickerMode("folder")}
        />
      )}
      {settingsOpen && <SettingsModal onClose={() => setSettingsOpen(false)} />}
      {pickerMode && <PathPickerModal mode={pickerMode} onClose={() => setPickerMode(null)} />}
      <ContextMenu />

      {/* Toasts */}
      {toasts.length > 0 && (
        <div className="winc-toast-stack">
          {toasts.map((toast) => (
            <div
              key={toast.id}
              className={`winc-toast ${toast.kind}`}
              onClick={() => dismissToast(toast.id)}
            >
              {toast.text}
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
