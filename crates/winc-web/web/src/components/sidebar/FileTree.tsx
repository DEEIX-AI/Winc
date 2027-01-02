import React, { useMemo, useRef, useState } from "react";
import { api, apiMessage, baseName, joinPath, parentDir, withBase } from "../../api/client";
import {
  IconChevron,
  IconClose,
  IconCollapseAll,
  IconExpandAll,
  IconFilePlus,
  IconFolder,
  IconFolderPlus,
  IconLocate,
  IconMore,
  IconRefresh,
  IconSearch,
  FileIcon,
} from "../../icons/Icons";
import { useEditorStore } from "../../stores/editorStore";
import { useGitStore } from "../../stores/gitStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import type { GitChangeKind, ListEntry, OutlineSymbol } from "../../types";
import { useMenuStore } from "../layout/ContextMenu";
import { HoverOverflowPortal, type OverflowBandState } from "../layout/HoverOverflowPortal";
import { t } from "../../i18n/strings";

interface FlatRow {
  key: string;
  path: string;
  displayName: string;
  entry: ListEntry;
  depth: number;
  expanded: boolean;
  git?: GitChangeKind;
  ignored: boolean;
}

function buildRows(
  parentPath: string,
  depth: number,
  dirCache: Record<string, ListEntry[]>,
  expandedDirs: Set<string>,
  decorations: Record<string, GitChangeKind>,
  ignoredSet: Set<string>,
  filterLower: string,
  compactFolders: boolean,
  sortOrder: "name" | "type" | "foldersFirst",
  out: FlatRow[],
): void {
  const raw = dirCache[parentPath];
  if (!raw) return;
  const entries = [...raw].sort((a, b) => {
    if (sortOrder === "foldersFirst") {
      const ad = a.kind === "dir" ? 0 : 1;
      const bd = b.kind === "dir" ? 0 : 1;
      if (ad !== bd) return ad - bd;
      return a.name.localeCompare(b.name);
    }
    if (sortOrder === "type") {
      const ad = a.kind === "dir" ? 0 : 1;
      const bd = b.kind === "dir" ? 0 : 1;
      if (ad !== bd) return ad - bd;
      const ae = a.name.includes(".") ? a.name.slice(a.name.lastIndexOf(".")) : "";
      const be = b.name.includes(".") ? b.name.slice(b.name.lastIndexOf(".")) : "";
      if (ae !== be) return ae.localeCompare(be);
      return a.name.localeCompare(b.name);
    }
    return a.name.localeCompare(b.name);
  });
  for (const entry of entries) {
    let fullPath = joinPath(parentPath, entry.name);
    let displayName = entry.name;
    let isDir = entry.kind === "dir";

    if (isDir && compactFolders && !filterLower) {
      while (true) {
        const children = dirCache[fullPath];
        if (children && children.length === 1 && children[0].kind === "dir") {
          displayName = `${displayName}/${children[0].name}`;
          fullPath = joinPath(fullPath, children[0].name);
        } else {
          break;
        }
      }
    }

    const ignored =
      ignoredSet.has(fullPath) ||
      entry.name.startsWith(".") && ignoredSet.has(entry.name);
    const matches =
      !filterLower ||
      displayName.toLowerCase().includes(filterLower) ||
      fullPath.toLowerCase().includes(filterLower);
    const expanded = expandedDirs.has(fullPath);

    if (matches || (isDir && expanded)) {
      out.push({
        key: fullPath,
        path: fullPath,
        displayName,
        entry,
        depth,
        expanded,
        git: decorations[fullPath],
        ignored,
      });
    }
    if (isDir && expanded) {
      buildRows(fullPath, depth + 1, dirCache, expandedDirs, decorations, ignoredSet, filterLower, compactFolders, sortOrder, out);
    }
  }
}

function gitColorVar(kind: GitChangeKind): string {
  switch (kind) {
    case "modified":
    case "renamed":
      return "var(--git-modified)";
    case "added":
      return "var(--git-added)";
    case "untracked":
      return "var(--git-untracked)";
    case "deleted":
      return "var(--git-deleted)";
    case "conflicted":
      return "var(--git-conflict)";
  }
}

function gitLetter(kind: GitChangeKind): string {
  switch (kind) {
    case "modified": return "M";
    case "added": return "A";
    case "deleted": return "D";
    case "renamed": return "R";
    case "untracked": return "U";
    case "conflicted": return "!";
  }
}

export const FileTree: React.FC<{
  creatingKind: "file" | "dir" | null;
  onCancelCreate: () => void;
  onRequestCreate: (kind: "file" | "dir", parent?: string) => void;
  onOpenGitLogFile: (relPath: string) => void;
}> = ({ creatingKind, onCancelCreate, onRequestCreate, onOpenGitLogFile }) => {
  const {
    activeHostId,
    dirCache,
    expandedDirs,
    selectedTreePath,
    selectedTreeKind,
    treeFilterOpen,
    treeFilter,
    toggleDir,
    setSelectedTree,
    setTreeFilter,
    refreshTree,
    toast,
  } = useWorkspaceStore();
  const { tabs, activeTabId, openFile, closeTab, setActiveTab, outlineSymbols } = useEditorStore();
  const status = useGitStore((s) => s.status);
  const dark = useThemeStore((s) => s.activeTheme?.palette.dark ?? false);
  const { prefs, update: updatePrefs } = usePrefsStore();
  const showMenu = useMenuStore((s) => s.show);
  const [renamingPath, setRenamingPath] = useState<string | null>(null);
  const [inlineVal, setInlineVal] = useState("");
  const [focused, setFocused] = useState(false);
  const [clipEntry, setClipEntry] = useState<{ mode: "cut" | "copy"; path: string; kind: string } | null>(null);
  const [overflowBand, setOverflowBand] = useState<OverflowBandState | null>(null);
  const leaveTimerRef = useRef<number | null>(null);

  const clearLeaveTimer = () => {
    if (leaveTimerRef.current !== null) {
      window.clearTimeout(leaveTimerRef.current);
      leaveTimerRef.current = null;
    }
  };

  const scheduleHideOverflow = () => {
    clearLeaveTimer();
    leaveTimerRef.current = window.setTimeout(() => setOverflowBand(null), 60);
  };

  const showRowOverflow = (el: HTMLElement, row: FlatRow) => {
    const label = el.querySelector<HTMLElement>(".tree-label");
    if (!label || label.scrollWidth <= label.clientWidth + 1) {
      scheduleHideOverflow();
      return;
    }
    clearLeaveTimer();
    const rr = el.getBoundingClientRect();
    const lr = label.getBoundingClientRect();
    const sidebarRight = el.closest(".winc-sidebar")?.getBoundingClientRect().right ?? rr.right;
    const isDir = row.entry.kind === "dir";
    const isSelected = selectedTreePath === row.path;
    setOverflowBand({
      key: row.key,
      left: Math.min(lr.left, sidebarRight - 14),
      top: rr.top + 1,
      height: rr.height - 2,
      maxWidth: window.innerWidth - Math.min(lr.left, sidebarRight - 14) - 8,
      selected: isSelected,
      content: (
        <span
          className={`winc-overflow-label${isDir ? " folder" : ""}${row.ignored ? " ignored" : row.git ? ` git-${row.git}` : ""}`}
          style={{ paddingLeft: Math.max(0, lr.left - Math.min(lr.left, sidebarRight - 14)) }}
          onClick={() => {
            if (row.entry.unrepresentable) return;
            setSelectedTree(row.path, row.entry.kind);
            if (isDir) void toggleDir(row.path);
            else void openFile(row.path);
          }}
        >
          {row.displayName}
        </span>
      ),
    });
  };

  const ignoredSet = useMemo(() => new Set(status?.ignored ?? []), [status?.ignored]);
  const decorations = status?.decorations ?? {};
  const activeTabPath = tabs.find((tab) => tab.id === activeTabId)?.path ?? null;

  const rows = useMemo(() => {
    const out: FlatRow[] = [];
    buildRows(
      "",
      0,
      dirCache,
      expandedDirs,
      decorations,
      ignoredSet,
      treeFilter.trim().toLowerCase(),
      prefs.compactFolders,
      prefs.treeSortOrder,
      out,
    );
    return out;
  }, [dirCache, expandedDirs, decorations, ignoredSet, treeFilter, prefs.compactFolders, prefs.treeSortOrder]);

  const submitCreate = async () => {
    const name = inlineVal.trim();
    if (!name || !activeHostId || !creatingKind) {
      setInlineVal("");
      onCancelCreate();
      return;
    }
    const baseDir =
      selectedTreeKind === "dir" && selectedTreePath
        ? selectedTreePath
        : selectedTreePath
          ? parentDir(selectedTreePath)
          : "";
    const target = joinPath(baseDir, name);
    try {
      await api(creatingKind === "dir" ? "/api/fs/mkdir" : "/api/fs/new", {
        method: "POST",
        body: JSON.stringify({ host: activeHostId, path: target }),
      });
      await refreshTree();
      void useGitStore.getState().refreshStatus();
      if (creatingKind === "file") {
        void openFile(target);
      }
    } catch (e) {
      toast(apiMessage(e), "error");
    } finally {
      setInlineVal("");
      onCancelCreate();
    }
  };

  const submitRename = async (oldPath: string) => {
    const name = inlineVal.trim();
    setRenamingPath(null);
    if (!name || !activeHostId || name === baseName(oldPath)) {
      setInlineVal("");
      return;
    }
    const to = joinPath(parentDir(oldPath), name);
    try {
      await api("/api/fs/rename", {
        method: "POST",
        body: JSON.stringify({ host: activeHostId, from: oldPath, to }),
      });
      await refreshTree();
      void useGitStore.getState().refreshStatus();
    } catch (e) {
      toast(apiMessage(e), "error");
    } finally {
      setInlineVal("");
    }
  };

  const deleteEntry = async (row: FlatRow) => {
    if (!activeHostId) return;
    if (!window.confirm(`确定删除「${row.entry.name}」吗？`)) return;
    try {
      await api("/api/fs/delete", {
        method: "POST",
        body: JSON.stringify({
          host: activeHostId,
          path: row.path,
          recursive: row.entry.kind === "dir",
        }),
      });
      await refreshTree();
      void useGitStore.getState().refreshStatus();
    } catch (e) {
      toast(apiMessage(e), "error");
    }
  };

  const pasteInto = async (dirPath: string) => {
    if (!clipEntry || !activeHostId) return;
    const targetName = baseName(clipEntry.path);
    const dest = joinPath(dirPath, targetName);
    try {
      if (clipEntry.mode === "cut") {
        await api("/api/fs/rename", {
          method: "POST",
          body: JSON.stringify({ host: activeHostId, from: clipEntry.path, to: dest }),
        });
        setClipEntry(null);
      } else {
        const read = await api<{ kind: string; content?: string }>(
          `/api/fs/read?host=${encodeURIComponent(activeHostId)}&path=${encodeURIComponent(clipEntry.path)}`,
        );
        if (read.kind !== "text") {
          toast("仅支持复制文本文件", "error");
          return;
        }
        const copyDest = dest === clipEntry.path ? joinPath(dirPath, `copy-${targetName}`) : dest;
        await api("/api/fs/write", {
          method: "PUT",
          body: JSON.stringify({ host: activeHostId, path: copyDest, content: read.content ?? "" }),
        });
      }
      await refreshTree();
      void useGitStore.getState().refreshStatus();
    } catch (e) {
      toast(apiMessage(e), "error");
    }
  };

  const openRowMenu = (e: React.MouseEvent, row: FlatRow) => {
    e.preventDefault();
    e.stopPropagation();
    setSelectedTree(row.path, row.entry.kind);
    const targetDir = row.entry.kind === "dir" ? row.path : parentDir(row.path);
    showMenu(e.clientX, e.clientY, [
      ...(row.entry.kind !== "dir"
        ? [
            { label: "打开", onClick: () => void openFile(row.path) },
            { label: "查看文件 Git 历史", onClick: () => onOpenGitLogFile(row.path) },
            {
              label: "下载到本机",
              onClick: () => {
                if (!activeHostId) return;
                const url = withBase(`/api/fs/raw?host=${encodeURIComponent(activeHostId)}&path=${encodeURIComponent(row.path)}`);
                const a = document.createElement("a");
                a.href = url;
                a.download = row.entry.name;
                a.click();
              },
            },
            { separator: true },
          ]
        : [
            { label: t(prefs.locale, "newFile"), onClick: () => onRequestCreate("file", row.path) },
            { label: t(prefs.locale, "newFolder"), onClick: () => onRequestCreate("dir", row.path) },
            { separator: true },
          ]),
      {
        label: "剪切",
        onClick: () => setClipEntry({ mode: "cut", path: row.path, kind: row.entry.kind }),
      },
      ...(row.entry.kind !== "dir"
        ? [
            {
              label: "复制",
              onClick: () => setClipEntry({ mode: "copy", path: row.path, kind: row.entry.kind }),
            },
          ]
        : []),
      {
        label: "粘贴",
        disabled: !clipEntry,
        onClick: () => void pasteInto(targetDir),
      },
      { separator: true },
      {
        label: t(prefs.locale, "rename"),
        onClick: () => {
          setRenamingPath(row.path);
          setInlineVal(row.entry.name);
        },
      },
      {
        label: "复制相对路径",
        onClick: () => void navigator.clipboard?.writeText(row.path),
      },
      { label: "复制文件名", onClick: () => void navigator.clipboard?.writeText(row.entry.name) },
      { separator: true },
      { label: t(prefs.locale, "delete"), danger: true, onClick: () => void deleteEntry(row) },
    ]);
  };

  const renderSymbol = (sym: OutlineSymbol, depth: number): React.ReactNode => (
    <React.Fragment key={`${sym.kind}-${sym.name}-${sym.line}`}>
      <div
        className="tree-row"
        style={{ paddingLeft: 12 + depth * 14 }}
        onClick={() => {
          if (activeTabPath) void openFile(activeTabPath, sym.line, 0);
        }}
      >
        <span
          style={{
            width: 14,
            height: 14,
            borderRadius: 3,
            fontSize: 9,
            fontWeight: 700,
            display: "inline-flex",
            alignItems: "center",
            justifyContent: "center",
            background: "var(--hover)",
            color:
              sym.kind === "function" || sym.kind === "method"
                ? "var(--accent)"
                : sym.kind === "heading"
                  ? "var(--git-modified)"
                  : "var(--warning)",
            flex: "none",
          }}
        >
          {sym.kind[0].toUpperCase()}
        </span>
        <span className="tree-label">{sym.name}</span>
        <span style={{ fontSize: 10.5, color: "var(--text-dim)" }}>{sym.line + 1}</span>
      </div>
      {sym.children.map((c) => renderSymbol(c, depth + 1))}
    </React.Fragment>
  );

  return (
    <>
      {treeFilterOpen && (
        <div className="tree-filter-bar">
          <input
            autoFocus
            className="winc-input"
            placeholder="过滤文件…"
            value={treeFilter}
            onChange={(e) => setTreeFilter(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                useWorkspaceStore.getState().setTreeFilterOpen(false);
              }
            }}
          />
        </div>
      )}

      {prefs.openEditorsOpen && (
        <>
          <div
            className="sidebar-section-header top"
            onClick={() => updatePrefs({ openEditorsOpen: false })}
          >
            <span className="sidebar-section-title">
              <IconChevron size={12} dir="down" />
              <span>{t(prefs.locale, "openEditors")}</span>
              <span className="count-pill" style={{ marginLeft: 4 }}>
                {tabs.length}
              </span>
            </span>
          </div>
          <div className="sidebar-section-body" style={{ maxHeight: 160 }}>
            {tabs.map((tab) => (
              <div
                key={tab.id}
                className={`tree-row${tab.id === activeTabId ? " current" : ""}`}
                style={{ paddingLeft: 12 }}
                onClick={() => setActiveTab(tab.id)}
              >
                <FileIcon name={tab.name} dark={dark} size={13} />
                <span className="tree-label">{tab.name}</span>
                {tab.dirty && <span className="tree-git-dot" style={{ background: "var(--modified-dot)" }} />}
                <button
                  type="button"
                  className="editor-tab-close"
                  onClick={(e) => {
                    e.stopPropagation();
                    closeTab(tab.id);
                  }}
                >
                  <IconClose size={11} />
                </button>
              </div>
            ))}
          </div>
        </>
      )}

      <div
        className="tree-scroll"
        tabIndex={0}
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          const ws = useWorkspaceStore.getState();
          const host = ws.activeHost();
          const root = host?.rootReal ?? host?.root ?? "";
          showMenu(e.clientX, e.clientY, [
            { label: t(prefs.locale, "newFile"), onClick: () => onRequestCreate("file") },
            { label: t(prefs.locale, "newFolder"), onClick: () => onRequestCreate("dir") },
            { separator: true },
            {
              label: ws.treeFilterOpen ? "隐藏过滤框" : "显示过滤框",
              onClick: () => ws.setTreeFilterOpen(!ws.treeFilterOpen),
            },
            { label: t(prefs.locale, "collapseAll"), onClick: ws.collapseAllDirs },
            { label: t(prefs.locale, "expandAll"), onClick: () => void ws.expandAllDirs() },
            { label: t(prefs.locale, "refresh"), onClick: () => void refreshTree() },
            ...(root
              ? [
                  { separator: true },
                  { label: "复制根目录路径", onClick: () => void navigator.clipboard?.writeText(root) },
                ]
              : []),
          ]);
        }}
      >
        {creatingKind && (
          <div className="tree-row" style={{ paddingLeft: 28 }}>
            <span className="tree-icon-slot">
              {creatingKind === "dir" ? (
                <IconFolder size={14} color="var(--text-muted)" />
              ) : (
                <IconFilePlus size={14} color="var(--text-muted)" />
              )}
            </span>
            <input
              autoFocus
              className="tree-inline-input"
              placeholder={
                creatingKind === "dir"
                  ? t(prefs.locale, "newFolderPlaceholder")
                  : t(prefs.locale, "newFilePlaceholder")
              }
              value={inlineVal}
              onChange={(e) => setInlineVal(e.target.value)}
              onBlur={() => void submitCreate()}
              onKeyDown={(e) => {
                if (e.key === "Enter") void submitCreate();
                else if (e.key === "Escape") {
                  setInlineVal("");
                  onCancelCreate();
                }
              }}
            />
          </div>
        )}

        {rows.length === 0 && !creatingKind ? (
          <div className="tree-empty">{t(prefs.locale, "emptyDir")}</div>
        ) : (
          rows.map((row) => {
            const isDir = row.entry.kind === "dir";
            const isSelected = selectedTreePath === row.path;
            const isCurrent = activeTabPath === row.path;
            const gitClass = row.git ? ` git-${row.git}` : "";
            return (
              <div
                key={row.key}
                className={`tree-row${isCurrent ? " current" : ""}${isSelected ? " selected" : ""}${focused ? " focused" : ""}${row.ignored ? " ignored" : ""}${row.entry.unrepresentable ? " unrepresentable" : ""}`}
                style={{ paddingLeft: 6 + row.depth * 16 }}
                onClick={() => {
                  if (row.entry.unrepresentable) return;
                  setSelectedTree(row.path, row.entry.kind);
                  if (isDir) void toggleDir(row.path);
                  else void openFile(row.path);
                }}
                onMouseEnter={(e) => {
                  if (renamingPath !== row.path) showRowOverflow(e.currentTarget, row);
                }}
                onMouseLeave={scheduleHideOverflow}
                onContextMenu={(e) => openRowMenu(e, row)}
                title={row.path}
              >
                {prefs.showIndentGuides &&
                  Array.from({ length: row.depth }).map((_, lvl) => (
                    <span
                      key={lvl}
                      className="tree-indent-guide"
                      style={{ left: 13 + lvl * 16 }}
                    />
                  ))}
                <span className="tree-arrow">
                  {isDir && (
                    <IconChevron size={11} dir={row.expanded ? "down" : "right"} />
                  )}
                </span>
                <span className="tree-icon-slot">
                  {isDir ? (
                    <IconFolder
                      size={14}
                      open={row.expanded}
                      color={row.ignored ? "var(--text-dim)" : row.git ? gitColorVar(row.git) : "var(--text-muted)"}
                    />
                  ) : (
                    <FileIcon name={row.entry.name} dark={dark} dim={row.ignored} size={13.5} />
                  )}
                </span>
                {renamingPath === row.path ? (
                  <input
                    autoFocus
                    className="tree-inline-input"
                    value={inlineVal}
                    onChange={(e) => setInlineVal(e.target.value)}
                    onClick={(e) => e.stopPropagation()}
                    onBlur={() => void submitRename(row.path)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") void submitRename(row.path);
                      else if (e.key === "Escape") {
                        setRenamingPath(null);
                        setInlineVal("");
                      }
                    }}
                  />
                ) : (
                  <span className={`tree-label${isDir ? " folder" : ""}${row.ignored ? "" : gitClass}`}>
                    {row.displayName}
                  </span>
                )}
                {row.git && !row.ignored && (
                  isDir ? (
                    <span
                      className="tree-git-dot"
                      style={{ background: gitColorVar(row.git) }}
                    />
                  ) : (
                    <span
                      className="tree-git-letter"
                      style={{ color: gitColorVar(row.git) }}
                    >
                      {gitLetter(row.git)}
                    </span>
                  )
                )}
              </div>
            );
          })
        )}
      </div>

      {/* Bottom collapsible Outline drawer (exact match to screenshot) */}
      <div
        className="sidebar-section-header"
        onClick={() => updatePrefs({ outlineOpen: !prefs.outlineOpen })}
      >
        <span className="sidebar-section-title">
          <IconChevron size={11} dir={prefs.outlineOpen ? "down" : "right"} />
          <span>{t(prefs.locale, "outline")}</span>
        </span>
      </div>
      {prefs.outlineOpen && (
        <div
          className="sidebar-section-body"
          style={{ height: prefs.outlineHeight, padding: "2px 0 6px" }}
        >
          {outlineSymbols.length === 0 ? (
            <div className="tree-empty">{t(prefs.locale, "noSymbols")}</div>
          ) : (
            outlineSymbols.map((s) => renderSymbol(s, 0))
          )}
        </div>
      )}
      <HoverOverflowPortal
        band={overflowBand}
        onMouseEnter={clearLeaveTimer}
        onMouseLeave={scheduleHideOverflow}
      />
    </>
  );
};

export const FileTreeTools: React.FC<{
  keptTools: number;
  onNewFile: () => void;
  onNewFolder: () => void;
  onOpenFolder: () => void;
}> = ({ keptTools, onNewFile, onNewFolder, onOpenFolder }) => {
  const { refreshTree, collapseAllDirs, expandAllDirs, setTreeFilterOpen, treeFilterOpen, expandedDirs } =
    useWorkspaceStore();
  const { prefs, update: updatePrefs } = usePrefsStore();
  const showMenu = useMenuStore((s) => s.show);
  const activeTabPath = useEditorStore((s) => s.tabs.find((tab) => tab.id === s.activeTabId)?.path);

  const revealActive = async () => {
    if (!activeTabPath) return;
    const parts = activeTabPath.split("/");
    const next = new Set(expandedDirs);
    let cur = "";
    for (let i = 0; i < parts.length - 1; i++) {
      cur = cur ? `${cur}/${parts[i]}` : parts[i];
      next.add(cur);
    }
    useWorkspaceStore.setState({ expandedDirs: next, selectedTreePath: activeTabPath, selectedTreeKind: "file" });
    await Promise.all([...next].map((d) => useWorkspaceStore.getState().loadDir(d, false).catch(() => [])));
  };

  const anyExpanded = expandedDirs.size > 0;
  const allTools: { id: string; label: string; icon: React.ReactNode; onClick: () => void }[] = [
    { id: "newFile", label: t(prefs.locale, "newFile"), icon: <IconFilePlus size={14} />, onClick: onNewFile },
    { id: "newFolder", label: t(prefs.locale, "newFolder"), icon: <IconFolderPlus size={14} />, onClick: onNewFolder },
    { id: "refresh", label: t(prefs.locale, "refresh"), icon: <IconRefresh size={13.5} />, onClick: () => void refreshTree() },
    {
      id: "foldAll",
      label: anyExpanded ? t(prefs.locale, "collapseAll") : t(prefs.locale, "expandAll"),
      icon: anyExpanded ? <IconCollapseAll size={14} /> : <IconExpandAll size={14} />,
      onClick: () => {
        if (anyExpanded) collapseAllDirs();
        else void expandAllDirs();
      },
    },
    { id: "locate", label: t(prefs.locale, "locate"), icon: <IconLocate size={13.5} />, onClick: () => void revealActive() },
  ];

  return (
    <div className="sidebar-tools">
      {allTools.map((tool, i) => {
        const shown = i < keptTools;
        return (
          <div key={tool.id} className={`sidebar-tool-slot${shown ? " shown" : ""}`}>
            <button
              type="button"
              className="icon-btn"
              title={tool.label}
              tabIndex={shown ? 0 : -1}
              onClick={tool.onClick}
            >
              {tool.icon}
            </button>
          </div>
        );
      })}
      <button
        type="button"
        className="icon-btn"
        title="更多选项"
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          const folded = allTools.slice(keptTools);
          showMenu(r.left, r.bottom + 4, [
            ...(folded.length > 0
              ? [
                  ...folded.map((tool) => ({ label: tool.label, onClick: tool.onClick })),
                  { separator: true },
                ]
              : []),
            { label: t(prefs.locale, "openFolder"), onClick: onOpenFolder },
            { label: t(prefs.locale, "locate"), onClick: () => void revealActive() },
            { label: t(prefs.locale, "collapseAll"), onClick: collapseAllDirs },
            { label: t(prefs.locale, "expandAll"), onClick: () => void expandAllDirs() },
            { label: treeFilterOpen ? "隐藏过滤框" : "显示过滤框", onClick: () => setTreeFilterOpen(!treeFilterOpen) },
            { separator: true },
            {
              label: `${prefs.openEditorsOpen ? "✓ " : ""}显示已打开的编辑器`,
              onClick: () => updatePrefs({ openEditorsOpen: !prefs.openEditorsOpen }),
            },
            {
              label: `${prefs.compactFolders ? "✓ " : ""}折叠单子目录链`,
              onClick: () => updatePrefs({ compactFolders: !prefs.compactFolders }),
            },
            {
              label: `${prefs.showIndentGuides ? "✓ " : ""}显示缩进参考线`,
              onClick: () => updatePrefs({ showIndentGuides: !prefs.showIndentGuides }),
            },
            { separator: true },
            {
              label: "排序方式",
              children: [
                {
                  label: `${prefs.treeSortOrder === "foldersFirst" ? "✓ " : ""}目录优先`,
                  onClick: () => updatePrefs({ treeSortOrder: "foldersFirst" }),
                },
                {
                  label: `${prefs.treeSortOrder === "name" ? "✓ " : ""}按名称`,
                  onClick: () => updatePrefs({ treeSortOrder: "name" }),
                },
                {
                  label: `${prefs.treeSortOrder === "type" ? "✓ " : ""}按类型`,
                  onClick: () => updatePrefs({ treeSortOrder: "type" }),
                },
              ],
            },
          ]);
        }}
      >
        <IconMore size={14} />
      </button>
    </div>
  );
};

export { IconSearch };
