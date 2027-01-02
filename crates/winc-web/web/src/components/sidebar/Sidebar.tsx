import React, { useEffect, useRef, useState } from "react";
import { baseName } from "../../api/client";
import {
  IconChevron,
  IconFiles,
  IconGit,
  IconSearch,
  IconSidebar,
} from "../../icons/Icons";
import { useGitStore } from "../../stores/gitStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { projectBadge } from "../../utils/badge";
import { useMenuStore } from "../layout/ContextMenu";
import { FileTree, FileTreeTools } from "./FileTree";
import { SearchView } from "./SearchView";
import { CommitView } from "./CommitView";
import { t } from "../../i18n/strings";

export const Sidebar: React.FC<{
  width: number;
  onToggleSidebar: () => void;
  onOpenFolderPicker: () => void;
  onOpenGitLogFile: (relPath: string) => void;
  searchProps: React.ComponentProps<typeof SearchView>;
}> = ({ width, onToggleSidebar, onOpenFolderPicker, onOpenGitLogFile, searchProps }) => {
  const { activeView, setActiveView, activeHost, hosts, openHostPath, connectHost } =
    useWorkspaceStore();
  const status = useGitStore((s) => s.status);
  const palette = useThemeStore((s) => s.activeTheme?.palette ?? null);
  const { prefs } = usePrefsStore();
  const showMenu = useMenuStore((s) => s.show);
  const [creatingKind, setCreatingKind] = useState<"file" | "dir" | null>(null);
  const contextRef = useRef<HTMLDivElement>(null);
  const projectBtnRef = useRef<HTMLButtonElement>(null);
  const [keptTools, setKeptTools] = useState<number>(5);

  const host = activeHost();
  const rootPath = host?.rootReal ?? host?.root ?? "";
  const projectName = rootPath ? baseName(rootPath) || "/" : t(prefs.locale, "noFolder");
  const recentMatch = prefs.recentProjects.find(
    (r) => r.hostId === host?.id && r.path === rootPath,
  );
  const badge = projectBadge(projectName, recentMatch?.badgeColor ?? 3, palette);
  const hasChanges = (status?.entries.length ?? 0) > 0;
  const hostTag = host ? (host.id === "local" ? "" : `[SSH]`) : "";

  // Mirror winc_layout::workspace::sidebar::tree_tools: fold tools right-to-left into "⋯" when narrow.
  useEffect(() => {
    const el = contextRef.current;
    if (!el) return;
    const BUTTON_SMALL = 24;
    const compute = () => {
      const totalW = el.clientWidth - 16; // left + right padding (8px each)
      const nameEstimate = projectName.length * 6.9 + 30 + 14 + (hostTag ? 34 : 0);
      const minReserve = Math.min(nameEstimate, totalW - BUTTON_SMALL - 6);
      const avail = Math.max(0, totalW - Math.max(76, minReserve) - 4);
      const slots = Math.floor(avail / BUTTON_SMALL);
      setKeptTools(Math.max(0, Math.min(5, slots - 1)));
    };
    compute();
    const ro = new ResizeObserver(compute);
    ro.observe(el);
    return () => ro.disconnect();
  }, [projectName, hostTag, activeView]);

  const openProjectMenu = (e: React.MouseEvent) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const recentItems = prefs.recentProjects.slice(0, 8).map((r) => ({
      label: `${r.name}  (${r.path})`,
      onClick: () => void openHostPath(r.path, r.hostId),
    }));
    const hostItems = hosts.map((h) => ({
      label: `${h.id === host?.id ? "✓ " : ""}${h.label} (${h.state})`,
      onClick: () => {
        if (h.state === "connected") void openHostPath(h.rootReal ?? h.root, h.id);
        else void connectHost(h.id);
      },
    }));
    showMenu(rect.left, rect.bottom + 4, [
      { label: t(prefs.locale, "openFolder") + "…", onClick: onOpenFolderPicker },
      ...(recentItems.length > 0 ? [{ separator: true }, ...recentItems] : []),
      ...(hostItems.length > 1 ? [{ separator: true }, ...hostItems] : []),
    ]);
  };

  return (
    <aside className="winc-island winc-sidebar" style={{ width }}>
      {/* Top Row (40px): Sidebar Toggle + Segmented View Tabs (Files / Search / Commit) */}
      <div className="sidebar-top">
        <button
          type="button"
          className="icon-btn lg"
          title={`${t(prefs.locale, "toggleSidebar")} (Ctrl+Shift+F12)`}
          onClick={onToggleSidebar}
        >
          <IconSidebar size={16} open />
        </button>

        <div className="view-segments" role="tablist">
          <span
            className="view-seg-thumb"
            style={{
              transform: `translateX(${(activeView === "files" ? 0 : activeView === "search" ? 1 : 2) * 30}px)`,
            }}
            aria-hidden="true"
          />
          <button
            type="button"
            className={`view-seg-btn${activeView === "files" ? " active" : ""}`}
            title={t(prefs.locale, "files")}
            onClick={() => setActiveView("files")}
          >
            <IconFiles size={14} />
          </button>
          <button
            type="button"
            className={`view-seg-btn${activeView === "search" ? " active" : ""}`}
            title={`${t(prefs.locale, "search")} (Ctrl+Shift+F)`}
            onClick={() => setActiveView("search")}
          >
            <IconSearch size={14} />
          </button>
          <button
            type="button"
            className={`view-seg-btn${activeView === "commit" ? " active" : ""}`}
            title={t(prefs.locale, "commit")}
            onClick={() => setActiveView("commit")}
          >
            <IconGit size={14} />
            {hasChanges && <span className="view-seg-dot" />}
          </button>
        </div>
      </div>

      {/* Second Row (32px): Colored Badge + Project Name Dropdown + Adaptive Tools */}
      <div className="sidebar-context" ref={contextRef}>
        <button type="button" className="project-btn" ref={projectBtnRef} onClick={openProjectMenu} title={rootPath}>
          <span
            className="project-badge"
            style={{ background: badge.bg, color: badge.fg }}
          >
            {badge.initials}
          </span>
          <span className="project-name">{projectName}</span>
          {hostTag && <span className="project-tag">{hostTag}</span>}
          <IconChevron size={11} dir="down" color="var(--text-dim)" />
        </button>
        {activeView === "files" && (
          <FileTreeTools
            keptTools={keptTools}
            onNewFile={() => setCreatingKind("file")}
            onNewFolder={() => setCreatingKind("dir")}
            onOpenFolder={onOpenFolderPicker}
          />
        )}
      </div>

      {activeView === "files" && (
        <FileTree
          creatingKind={creatingKind}
          onCancelCreate={() => setCreatingKind(null)}
          onRequestCreate={(kind, parent) => {
            if (parent) useWorkspaceStore.getState().setSelectedTree(parent, "dir");
            setCreatingKind(kind);
          }}
          onOpenGitLogFile={onOpenGitLogFile}
        />
      )}
      {activeView === "search" && <SearchView {...searchProps} />}
      {activeView === "commit" && <CommitView />}
    </aside>
  );
};
