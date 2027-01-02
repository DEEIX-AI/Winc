import React, { useEffect, useMemo, useState } from "react";
import { api, baseName, parentDir } from "../../api/client";
import { FileIcon, IconBookmark, IconChevron, IconCode, IconSearch } from "../../icons/Icons";
import { useEditorStore } from "../../stores/editorStore";
import { useGitStore } from "../../stores/gitStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useTerminalStore } from "../../stores/terminalStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import type { FilesResponse, OutlineSymbol } from "../../types";

interface PaletteItem {
  key: string;
  label: string;
  detail?: string;
  shortcut?: string;
  icon: React.ReactNode;
  run: () => void;
}

function flattenSymbols(list: OutlineSymbol[], prefix = ""): { name: string; kind: string; line: number }[] {
  const out: { name: string; kind: string; line: number }[] = [];
  for (const s of list) {
    out.push({ name: prefix ? `${prefix}.${s.name}` : s.name, kind: s.kind, line: s.line });
    out.push(...flattenSymbols(s.children, s.name));
  }
  return out;
}

export const QuickOpenModal: React.FC<{
  initialQuery?: string;
  onClose: () => void;
  onOpenSettings: () => void;
  onOpenFolderPicker: () => void;
}> = ({ initialQuery = "", onClose, onOpenSettings, onOpenFolderPicker }) => {
  const hostId = useWorkspaceStore((s) => s.activeHostId);
  const { openFile, newUntitled, tabs, activeTabId, outlineSymbols, toggleBlameGutter, setSplitTab } =
    useEditorStore();
  const { prefs, update: updatePrefs } = usePrefsStore();
  const dark = useThemeStore((s) => s.activeTheme?.palette.dark ?? false);
  const [files, setFiles] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [query, setQuery] = useState(initialQuery);
  const [index, setIndex] = useState(0);

  const activeTab = tabs.find((t) => t.id === activeTabId);

  useEffect(() => {
    if (!hostId) {
      setLoading(false);
      return;
    }
    api<FilesResponse>(`/api/fs/files?host=${encodeURIComponent(hostId)}`)
      .then((res) => {
        setFiles(res.files);
        setLoading(false);
      })
      .catch(() => setLoading(false));
  }, [hostId]);

  const commands = useMemo<PaletteItem[]>(
    () => [
      { key: "cmd-new", label: "新建文件", shortcut: "Alt+Insert", icon: <IconCode size={13.5} />, run: newUntitled },
      { key: "cmd-open-dir", label: "打开目录…", shortcut: "Ctrl+O", icon: <IconChevron size={13} />, run: onOpenFolderPicker },
      { key: "cmd-settings", label: "打开设置", shortcut: "Ctrl+Alt+S", icon: <IconSearch size={13} />, run: onOpenSettings },
      { key: "cmd-sidebar", label: "显示或隐藏侧栏", shortcut: "Ctrl+Shift+F12", icon: <IconChevron size={13} />, run: () => updatePrefs({ sidebarOpen: !prefs.sidebarOpen }) },
      { key: "cmd-term", label: "显示或隐藏终端", shortcut: "Ctrl+`", icon: <IconChevron size={13} />, run: () => useTerminalStore.getState().setOpen(!useTerminalStore.getState().open) },
      { key: "cmd-git-panel", label: "显示或隐藏 Git 日志", icon: <IconChevron size={13} />, run: () => updatePrefs({ gitPanelOpen: !prefs.gitPanelOpen }) },
      { key: "cmd-theme", label: "切换浅色/深色主题", icon: <IconChevron size={13} />, run: () => updatePrefs({ colorMode: dark ? "light" : "dark" }) },
      ...(activeTab && activeTab.kind === "file"
        ? [
            {
              key: "cmd-blame",
              label: activeTab.blameGutter ? "隐藏 Git 逐行追溯" : "Git：逐行追溯",
              icon: <IconCode size={13.5} />,
              run: () => toggleBlameGutter(activeTab.id),
            },
            {
              key: "cmd-split-r",
              label: "向右拆分编辑器",
              icon: <IconCode size={13.5} />,
              run: () => setSplitTab(activeTab.id, "row"),
            },
            {
              key: "cmd-split-d",
              label: "向下拆分编辑器",
              icon: <IconCode size={13.5} />,
              run: () => setSplitTab(activeTab.id, "column"),
            },
          ]
        : []),
      { key: "cmd-git-fetch", label: "Git：获取 (Fetch)", icon: <IconChevron size={13} />, run: () => void useGitStore.getState().runAction("/api/git/sync", { op: "fetch" }) },
      { key: "cmd-git-pull", label: "Git：拉取 (Pull)", icon: <IconChevron size={13} />, run: () => void useGitStore.getState().runAction("/api/git/sync", { op: "pull" }) },
      { key: "cmd-git-push", label: "Git：推送 (Push)", icon: <IconChevron size={13} />, run: () => void useGitStore.getState().runAction("/api/git/sync", { op: "push" }) },
      { key: "cmd-git-sync", label: "Git：同步 (Sync)", icon: <IconChevron size={13} />, run: () => void useGitStore.getState().runAction("/api/git/sync", { op: "sync" }) },
      { key: "cmd-collapse", label: "文件树：全部折叠", icon: <IconChevron size={13} />, run: () => useWorkspaceStore.getState().collapseAllDirs() },
      { key: "cmd-search", label: "在文件中查找", shortcut: "Ctrl+Shift+F", icon: <IconSearch size={13} />, run: () => { updatePrefs({ sidebarOpen: true }); useWorkspaceStore.getState().setActiveView("search"); } },
      { key: "cmd-commit", label: "切换到 Git 提交视图", icon: <IconChevron size={13} />, run: () => { updatePrefs({ sidebarOpen: true }); useWorkspaceStore.getState().setActiveView("commit"); } },
    ],
    [activeTab, dark, newUntitled, onOpenFolderPicker, onOpenSettings, prefs.gitPanelOpen, prefs.sidebarOpen, setSplitTab, toggleBlameGutter, updatePrefs],
  );

  const items = useMemo<PaletteItem[]>(() => {
    const raw = query.trimStart();
    // Mode 1: > Commands
    if (raw.startsWith(">")) {
      const q = raw.slice(1).trim().toLowerCase();
      return commands.filter((c) => !q || c.label.toLowerCase().includes(q));
    }
    // Mode 2: : Go to Line
    if (raw.startsWith(":")) {
      const num = parseInt(raw.slice(1).trim(), 10);
      if (!activeTab) return [];
      const line = Number.isFinite(num) && num > 0 ? num : 1;
      return [
        {
          key: `goto-${line}`,
          label: `跳转到第 ${line} 行`,
          detail: activeTab.name,
          icon: <IconChevron size={13} />,
          run: () => void openFile(activeTab.path, line - 1, 0),
        },
      ];
    }
    // Mode 3: @ Symbols in active document
    if (raw.startsWith("@")) {
      const q = raw.slice(1).trim().toLowerCase();
      if (!activeTab) return [];
      return flattenSymbols(outlineSymbols)
        .filter((s) => !q || s.name.toLowerCase().includes(q))
        .slice(0, 80)
        .map((s) => ({
          key: `sym-${s.name}-${s.line}`,
          label: s.name,
          detail: `${s.kind} · :${s.line + 1}`,
          icon: <IconCode size={13} />,
          run: () => void openFile(activeTab.path, s.line, 0),
        }));
    }
    // Mode 4: ! Workspace Bookmarks
    if (raw.startsWith("!")) {
      const q = raw.slice(1).trim().toLowerCase();
      const entries: PaletteItem[] = [];
      for (const [k, lines] of Object.entries(prefs.bookmarks)) {
        const colon = k.indexOf(":");
        const filePath = colon >= 0 ? k.slice(colon + 1) : k;
        for (const ln of lines) {
          const label = `${baseName(filePath)}:${ln}`;
          if (q && !filePath.toLowerCase().includes(q) && !label.toLowerCase().includes(q)) continue;
          entries.push({
            key: `bm-${k}-${ln}`,
            label,
            detail: parentDir(filePath),
            icon: <IconBookmark size={13} />,
            run: () => void openFile(filePath, ln - 1, 0),
          });
        }
      }
      return entries;
    }
    // Default: Files
    const q = raw.trim().toLowerCase();
    return (q ? files.filter((f) => f.toLowerCase().includes(q)) : files)
      .slice(0, 80)
      .map((file) => ({
        key: `file-${file}`,
        label: baseName(file),
        detail: parentDir(file),
        icon: <FileIcon name={baseName(file)} dark={dark} size={13.5} />,
        run: () => void openFile(file),
      }));
  }, [query, commands, activeTab, outlineSymbols, prefs.bookmarks, files, dark, openFile]);

  useEffect(() => {
    setIndex(0);
  }, [query]);

  return (
    <div
      className="modal-scrim"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="quick-modal" role="dialog" aria-label="快速打开与命令面板">
        <div className="quick-input-wrap">
          <IconSearch size={14} color="var(--text-dim)" />
          <input
            autoFocus
            placeholder="文件 · > 命令 · : 行号 · @ 符号 · ! 书签"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") onClose();
              else if (e.key === "ArrowDown") {
                e.preventDefault();
                setIndex((i) => Math.min(i + 1, Math.max(0, items.length - 1)));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setIndex((i) => Math.max(0, i - 1));
              } else if (e.key === "Enter") {
                const picked = items[index];
                if (picked) {
                  onClose();
                  picked.run();
                }
              }
            }}
          />
        </div>
        <div className="quick-list">
          {loading && !query.startsWith(">") && !query.startsWith(":") && !query.startsWith("@") && !query.startsWith("!") ? (
            <div className="tree-empty">正在索引文件…</div>
          ) : items.length === 0 ? (
            <div className="tree-empty">没有匹配项</div>
          ) : (
            items.map((item, i) => (
              <div
                key={item.key}
                className={`quick-row${i === index ? " selected" : ""}`}
                onMouseEnter={() => setIndex(i)}
                onClick={() => {
                  onClose();
                  item.run();
                }}
              >
                {item.icon}
                <span style={{ color: "var(--text)" }}>{item.label}</span>
                {item.detail && <span className="quick-row-dir">{item.detail}</span>}
                {item.shortcut && <span className="winc-menu-shortcut">{item.shortcut}</span>}
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
