import React from "react";
import { baseName } from "../../api/client";
import { languageNameFor } from "../../editor/wincTheme";
import {
  IconBell,
  IconBranch,
  IconChevron,
  IconFolder,
  IconHistory,
  IconLock,
  IconRemoteBox,
  IconSettings,
  IconTerminal,
  IconUnlock,
} from "../../icons/Icons";
import { useEditorStore } from "../../stores/editorStore";
import { useGitStore } from "../../stores/gitStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useTerminalStore } from "../../stores/terminalStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { useMenuStore } from "./ContextMenu";

export const StatusBar: React.FC<{
  gitPanelOpen: boolean;
  onToggleGitPanel: () => void;
  onOpenSettings: () => void;
  onOpenFolderPicker: () => void;
}> = ({ gitPanelOpen, onToggleGitPanel, onOpenSettings, onOpenFolderPicker }) => {
  const { activeHost, hosts, notice, toasts, openHostPath, connectHost, setTreeFilterOpen, setActiveView } =
    useWorkspaceStore();
  const activeTab = useEditorStore((s) => s.tabs.find((tab) => tab.id === s.activeTabId));
  const toggleReadonly = useEditorStore((s) => s.toggleReadonly);
  const toggleHexMode = useEditorStore((s) => s.toggleHexMode);
  const setTabEol = useEditorStore((s) => s.setTabEol);
  const { isRepo, status, branches, repos, activeRepo, repoName, runAction, refreshAll } = useGitStore();
  const { open: termOpen, setOpen: setTermOpen } = useTerminalStore();
  const { prefs, update: updatePrefs } = usePrefsStore();
  const showMenu = useMenuStore((s) => s.show);

  const host = activeHost();
  const rootPath = host?.rootReal ?? host?.root ?? "";
  const projectName = rootPath ? baseName(rootPath) || "/" : "";
  const envLabel = host
    ? host.id === "local"
      ? "本机: Linux"
      : `SSH: ${host.label}`
    : "未连接";

  const branchLabel = status?.headBranch ?? (status?.headDetached ? `(${status.headDetached})` : "");
  const isTextTab = Boolean(activeTab && activeTab.kind === "file" && !activeTab.binary && !activeTab.tooLarge);

  // Build breadcrumb parts: project > dir1 > dir2 > filename
  const crumbs: { label: string; relPath: string; isDir: boolean }[] = [];
  if (activeTab && projectName && !activeTab.id.startsWith("untitled:")) {
    crumbs.push({ label: projectName, relPath: "", isDir: true });
    const parts = activeTab.path.split("/").filter(Boolean);
    let acc = "";
    parts.forEach((seg, idx) => {
      acc = acc ? `${acc}/${seg}` : seg;
      crumbs.push({ label: seg, relPath: acc, isDir: idx < parts.length - 1 });
    });
  } else if (activeTab) {
    crumbs.push({ label: activeTab.name, relPath: "", isDir: false });
  }

  const openHostMenu = (e: React.MouseEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    showMenu(r.left, Math.max(8, r.top - Math.min(hosts.length * 28 + 50, 260)), [
      { label: "打开服务器目录…", onClick: onOpenFolderPicker },
      { separator: true },
      ...hosts.map((h) => ({
        label: `${h.id === host?.id ? "✓ " : ""}${h.label} (${h.id}) · ${h.state}`,
        onClick: () => {
          if (h.state === "connected") void openHostPath(h.rootReal ?? h.root, h.id);
          else void connectHost(h.id);
        },
      })),
    ]);
  };

  const openRepoMenu = (e: React.MouseEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    if (repos.length <= 1) {
      onToggleGitPanel();
      return;
    }
    showMenu(r.left, Math.max(8, r.top - Math.min(repos.length * 26 + 20, 260)), repos.map((repo) => ({
      label: `${repo.rel === activeRepo ? "✓ " : ""}${repo.name}`,
      onClick: () => {
        useGitStore.setState({ activeRepo: repo.rel, repoName: repo.name });
        void refreshAll();
      },
    })));
  };

  const openBranchMenu = (e: React.MouseEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    const list = (branches?.branches ?? []).filter((b) => !b.remote);
    showMenu(Math.max(8, r.left - 60), Math.max(8, r.top - Math.min(list.length * 26 + 60, 320)), [
      {
        label: "新建分支…",
        onClick: () => {
          const name = window.prompt("新分支名：");
          if (name?.trim()) void runAction("/api/git/branch", { name: name.trim() });
        },
      },
      { separator: true },
      ...list.slice(0, 40).map((b) => ({
        label: `${b.current ? "✓ " : ""}${b.name}`,
        onClick: () => {
          if (!b.current) void runAction("/api/git/checkout", { name: b.name });
        },
      })),
    ]);
  };

  const openEolMenu = (e: React.MouseEvent) => {
    if (!activeTab) return;
    const r = e.currentTarget.getBoundingClientRect();
    showMenu(r.left, Math.max(8, r.top - 64), [
      { label: `${activeTab.eol === "lf" ? "✓ " : ""}LF`, onClick: () => setTabEol(activeTab.id, "lf") },
      { label: `${activeTab.eol === "crlf" ? "✓ " : ""}CRLF`, onClick: () => setTabEol(activeTab.id, "crlf") },
    ]);
  };

  const openIndentMenu = (e: React.MouseEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    showMenu(r.left, Math.max(8, r.top - 90), [
      { label: `${prefs.tabWidth === 2 ? "✓ " : ""}空格: 2`, onClick: () => updatePrefs({ tabWidth: 2 }) },
      { label: `${prefs.tabWidth === 4 ? "✓ " : ""}空格: 4`, onClick: () => updatePrefs({ tabWidth: 4 }) },
      { label: `${prefs.tabWidth === 8 ? "✓ " : ""}空格: 8`, onClick: () => updatePrefs({ tabWidth: 8 }) },
    ]);
  };

  const openNoticesMenu = (e: React.MouseEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    const items = toasts.length > 0
      ? toasts.map((toast) => ({ label: toast.text, onClick: () => {} }))
      : notice
        ? [{ label: notice, onClick: () => {} }]
        : [{ label: "暂无最近通知", disabled: true, onClick: () => {} }];
    showMenu(Math.max(8, r.right - 220), Math.max(8, r.top - Math.min(items.length * 26 + 16, 200)), items);
  };

  const revealCrumb = (crumb: { relPath: string; isDir: boolean }) => {
    setActiveView("files");
    updatePrefs({ sidebarOpen: true });
    if (crumb.relPath) {
      const parts = crumb.relPath.split("/");
      const next = new Set(useWorkspaceStore.getState().expandedDirs);
      let acc = "";
      const limit = crumb.isDir ? parts.length : parts.length - 1;
      for (let i = 0; i < limit; i++) {
        acc = acc ? `${acc}/${parts[i]}` : parts[i];
        next.add(acc);
      }
      useWorkspaceStore.setState({
        expandedDirs: next,
        selectedTreePath: crumb.relPath,
        selectedTreeKind: crumb.isDir ? "dir" : "file",
      });
      void Promise.all([...next].map((d) => useWorkspaceStore.getState().loadDir(d, false).catch(() => [])));
    } else {
      setTreeFilterOpen(false);
    }
  };

  const langLabel = activeTab ? languageNameFor(activeTab.name) : "";

  return (
    <footer className="winc-statusbar">
      <div className="status-left">
        <button
          type="button"
          className="status-remote-pill"
          onClick={openHostMenu}
          title="切换主机或打开目录"
        >
          <IconRemoteBox size={11.5} />
          <span>{envLabel}</span>
        </button>

        {crumbs.length > 0 && (
          <nav className="status-crumbs" aria-label="文件路径">
            {crumbs.map((c, idx) => (
              <React.Fragment key={`${idx}-${c.relPath}`}>
                {idx > 0 && (
                  <IconChevron size={10} dir="right" color="var(--text-dim)" className="status-crumb-sep" />
                )}
                <button
                  type="button"
                  className={`status-pill status-crumb${idx === crumbs.length - 1 ? " current" : ""}`}
                  onClick={() => revealCrumb(c)}
                  title={c.relPath || rootPath}
                >
                  {c.label}
                </button>
              </React.Fragment>
            ))}
          </nav>
        )}

        {notice && <span className="status-notice">{notice}</span>}
      </div>

      <div className="status-right">
        {isTextTab && activeTab && (
          <>
            <span className="status-pill status-text">
              {activeTab.cursorCount > 1
                ? `${activeTab.cursorCount} 个选区${activeTab.selectionLen > 0 ? ` (${activeTab.selectionLen})` : ""}`
                : `${activeTab.cursorLine + 1}:${activeTab.cursorCol + 1}${activeTab.selectionLen > 0 ? ` (${activeTab.selectionLen})` : ""}`}
            </span>
            <button type="button" className="status-pill" onClick={openEolMenu} title="行尾序列">
              {activeTab.eol.toUpperCase()}
            </button>
            <button
              type="button"
              className="status-pill"
              onClick={() => toggleHexMode(activeTab.id)}
              title="切换文本 / 十六进制视图"
            >
              {activeTab.hexMode ? "十六进制" : `UTF-8${activeTab.bom ? " BOM" : ""}`}
            </button>
            <button type="button" className="status-pill" onClick={openIndentMenu} title="缩进">
              空格: {prefs.tabWidth}
            </button>
            <span className="status-pill status-text">{langLabel}</span>
          </>
        )}

        {isRepo && repoName && (
          <button type="button" className="status-pill status-picker" onClick={openRepoMenu} title="仓库">
            <IconFolder size={12} color="var(--text-muted)" />
            <span>{repoName}</span>
            <IconChevron size={9} dir="down" color="var(--text-dim)" />
          </button>
        )}

        {isRepo && branchLabel && (
          <button type="button" className="status-pill status-picker" onClick={openBranchMenu} title="切换分支">
            <IconBranch size={12} color="var(--text-muted)" />
            <span>{branchLabel}</span>
            {status && (status.ahead > 0 || status.behind > 0) && (
              <span className="status-branch-counts">
                {status.behind > 0 && <span style={{ color: "var(--accent)" }}>↓{status.behind}</span>}
                {status.ahead > 0 && <span style={{ color: "var(--git-added)" }}>↑{status.ahead}</span>}
              </span>
            )}
            <IconChevron size={9} dir="down" color="var(--text-dim)" />
          </button>
        )}

        {isTextTab && activeTab && (
          <button
            type="button"
            className={`status-icon-btn${activeTab.readonly ? " active" : ""}`}
            title={activeTab.readonly ? "取消只读" : "设为只读"}
            onClick={() => toggleReadonly(activeTab.id)}
          >
            {activeTab.readonly ? <IconLock size={13} /> : <IconUnlock size={13} />}
          </button>
        )}

        <button
          type="button"
          className="status-icon-btn"
          title="通知"
          onClick={openNoticesMenu}
        >
          <IconBell size={13} />
        </button>

        <button
          type="button"
          className={`status-icon-btn${gitPanelOpen ? " active" : ""}`}
          title={gitPanelOpen ? "隐藏 Git 日志" : "显示 Git 日志"}
          onClick={onToggleGitPanel}
        >
          <IconHistory size={13} />
        </button>

        <button
          type="button"
          className={`status-icon-btn${termOpen ? " active" : ""}`}
          title="显示/隐藏终端 (Ctrl+`)"
          onClick={() => setTermOpen(!termOpen)}
        >
          <IconTerminal size={13} />
        </button>

        <button
          type="button"
          className="status-icon-btn"
          title="设置 (Ctrl+Alt+S)"
          onClick={onOpenSettings}
        >
          <IconSettings size={13} />
        </button>
      </div>
    </footer>
  );
};
