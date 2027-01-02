import React, { useState } from "react";
import { baseName, parentDir } from "../../api/client";
import {
  FileIcon,
  IconChevron,
  IconCopy,
  IconList,
  IconTree,
} from "../../icons/Icons";
import { useEditorStore } from "../../stores/editorStore";
import { useGitStore } from "../../stores/gitStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { useMenuStore } from "../layout/ContextMenu";
import type { GitCommitFileDto } from "../../types";
import { authorAvatar } from "../../utils/badge";
import { t } from "../../i18n/strings";

function gitColorVar(change: string): string {
  switch (change) {
    case "modified":
    case "renamed":
      return "var(--git-modified)";
    case "added":
      return "var(--git-added)";
    case "deleted":
      return "var(--git-deleted)";
    case "untracked":
      return "var(--git-untracked)";
    case "conflicted":
      return "var(--git-conflict)";
    default:
      return "var(--text)";
  }
}

/** Exact 5 rounded squares diffbar matching crates/winc-app/src/view/git/log/files.rs draw_stat */
export const DiffDots: React.FC<{ added: number; removed: number }> = ({ added, removed }) => {
  const total = added + removed;
  const green = total === 0 ? 0 : Math.round((added / total) * 5);
  const red = total === 0 ? 0 : 5 - green;
  return (
    <span className="git-diff-dots" aria-hidden="true">
      {[0, 1, 2, 3, 4].map((k) => (
        <span
          key={k}
          className="git-diff-dot"
          style={{
            background:
              k < green
                ? "var(--git-added)"
                : k < green + red
                  ? "var(--git-deleted)"
                  : "var(--separator)",
          }}
        />
      ))}
    </span>
  );
};

export const CommitDetails: React.FC<{ width: number }> = ({ width }) => {
  const { details, loadingDetails, selectCommit } = useGitStore();
  const openDiff = useEditorStore((s) => s.openDiff);
  const { prefs, update: updatePrefs } = usePrefsStore();
  const palette = useThemeStore((s) => s.activeTheme?.palette ?? null);
  const dark = palette?.dark ?? false;
  const toast = useWorkspaceStore((s) => s.toast);
  const [selectedFile, setSelectedFile] = useState<string | null>(null);

  if (!details) {
    return (
      <div className="git-details-col" style={{ width }}>
        <div className="git-col-header" style={{ color: "var(--text-dim)", fontSize: 12 }}>
          {loadingDetails ? t(prefs.locale, "loading") : "选择一个提交查看详情"}
        </div>
      </div>
    );
  }

  const avatar = authorAvatar(details.author, details.email, palette);

  const openFileDiff = (file: GitCommitFileDto) => {
    setSelectedFile(file.rel);
    openDiff({
      mode: "commit",
      path: file.rel,
      from: file.from,
      left: details.parents[0] ?? "",
      right: details.oid,
      label: `${baseName(file.rel)} (${details.shortOid})`,
    });
  };

  return (
    <div className="git-details-col" style={{ width }}>
      <div key={details.oid} className="git-details-fade">
      <div className="git-col-header">
        <span style={{ color: "var(--text-dim)", fontSize: 12 }}>{t(prefs.locale, "commitDetails")}</span>
        <span className="git-details-oid">{details.shortOid}</span>
        <button
          type="button"
          className="icon-btn"
          style={{ width: 20, height: 20 }}
          title="复制完整提交号"
          onClick={() => {
            void navigator.clipboard?.writeText(details.oid);
            toast(`已复制 ${details.shortOid}`, "ok");
          }}
        >
          <IconCopy size={12} />
        </button>
        <span style={{ color: "var(--text-dim)", fontSize: 11.5, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
          {details.repoName}
        </span>
      </div>

      <div className="git-details-files-head">
        <span>{t(prefs.locale, "changedFiles", { count: details.files.length })}</span>
        <span className="git-stat">
          <span className="git-stat-add">+{details.totalAdded}</span>
          <span className="git-stat-del">−{details.totalRemoved}</span>
        </span>
        <span style={{ flex: 1 }} />
        <button
          type="button"
          className="icon-btn"
          style={{ width: 22, height: 22 }}
          title={prefs.gitLogFlatFiles ? "切换为树形" : "切换为平铺"}
          onClick={() => updatePrefs({ gitLogFlatFiles: !prefs.gitLogFlatFiles })}
        >
          {prefs.gitLogFlatFiles ? <IconTree size={13} /> : <IconList size={13} />}
        </button>
      </div>

      <div className="git-details-files-scroll">
        {details.files.map((file) => {
          const name = baseName(file.rel);
          const dir = file.from ? `← ${baseName(file.from)}` : parentDir(file.rel);
          return (
            <div
              key={`${file.change}-${file.rel}`}
              className={`git-detail-file-row${selectedFile === file.rel ? " selected" : ""}`}
              onClick={() => openFileDiff(file)}
              onContextMenu={(e) => {
                e.preventDefault();
                e.stopPropagation();
                useMenuStore.getState().show(e.clientX, e.clientY, [
                  { label: "显示差异", onClick: () => openFileDiff(file) },
                  { label: "打开工作区文件", onClick: () => void useEditorStore.getState().openFile(file.rel) },
                  {
                    label: "查看文件历史",
                    onClick: () => void useGitStore.getState().openFileHistory(file.rel),
                  },
                  { separator: true },
                  {
                    label: "在文件树中显示",
                    onClick: () => {
                      usePrefsStore.getState().update({ sidebarOpen: true });
                      useWorkspaceStore.getState().setActiveView("files");
                      const parts = file.rel.split("/");
                      const next = new Set(useWorkspaceStore.getState().expandedDirs);
                      let acc = "";
                      for (let i = 0; i < parts.length - 1; i++) {
                        acc = acc ? `${acc}/${parts[i]}` : parts[i];
                        next.add(acc);
                      }
                      useWorkspaceStore.setState({ expandedDirs: next, selectedTreePath: file.rel, selectedTreeKind: "file" });
                      void Promise.all([...next].map((d) => useWorkspaceStore.getState().loadDir(d, false).catch(() => [])));
                    },
                  },
                  { separator: true },
                  { label: "复制相对路径", onClick: () => void navigator.clipboard?.writeText(file.rel) },
                  { label: "复制文件名", onClick: () => void navigator.clipboard?.writeText(name) },
                ]);
              }}
              title={file.rel}
            >
              <FileIcon name={name} dark={dark} size={13.5} />
              <span
                style={{
                  color: gitColorVar(file.change),
                  maxWidth: "56%",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                  flex: "none",
                }}
              >
                {name}
              </span>
              <span className="git-detail-file-dir">{dir}</span>
              {file.binary ? (
                <span style={{ fontSize: 11, color: "var(--text-dim)" }}>
                  {t(prefs.locale, "binary")}
                </span>
              ) : (
                <>
                  <span className="git-stat">
                    <span className="git-stat-add">+{file.added ?? 0}</span>
                    <span className="git-stat-del">−{file.removed ?? 0}</span>
                  </span>
                  <DiffDots added={file.added ?? 0} removed={file.removed ?? 0} />
                </>
              )}
            </div>
          );
        })}
      </div>

      <div className="git-info-drawer">
        <div
          className="git-info-header"
          onClick={() => updatePrefs({ gitLogInfoOpen: !prefs.gitLogInfoOpen })}
        >
          <IconChevron size={11} dir={prefs.gitLogInfoOpen ? "down" : "right"} />
          <span>{t(prefs.locale, "commitMessage")}</span>
        </div>
        {prefs.gitLogInfoOpen && (
          <div className="git-info-body">
            <div className="git-info-message">{details.message}</div>
            <div className="git-info-meta">
              <span
                className="git-avatar"
                style={{ background: avatar.bg, color: avatar.fg }}
              >
                {avatar.letter}
              </span>
              <strong style={{ color: "var(--text)", fontWeight: 500 }}>{details.author}</strong>
              <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                {details.email}
              </span>
            </div>
            <div style={{ marginTop: 6, fontSize: 11, color: "var(--text-dim)", display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
              <span>{details.local}</span>
              {details.parents.map((p) => (
                <button
                  key={p}
                  type="button"
                  style={{ color: "var(--accent)", fontFamily: "var(--font-mono)", fontSize: 11 }}
                  onClick={() => void selectCommit(p)}
                >
                  ↑ {p.slice(0, 7)}
                </button>
              ))}
            </div>
          </div>
        )}
      </div>
      </div>
    </div>
  );
};
