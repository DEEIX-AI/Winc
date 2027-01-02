import React, { useRef, useState } from "react";
import { baseName, parentDir } from "../../api/client";
import {
  FileIcon,
  IconBranch,
  IconChevron,
  IconList,
  IconLock,
  IconPlus,
  IconRefresh,
  IconTree,
  IconUndo,
  IconWorktree,
} from "../../icons/Icons";
import { useEditorStore } from "../../stores/editorStore";
import { useGitStore } from "../../stores/gitStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { useMenuStore } from "../layout/ContextMenu";
import { HoverOverflowPortal, type OverflowBandState } from "../layout/HoverOverflowPortal";
import type { GitStatusEntry } from "../../types";
import { t } from "../../i18n/strings";

function colorFor(kind: string): string {
  switch (kind) {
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

function sumStats(entries: GitStatusEntry[]): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const e of entries) {
    added += e.added ?? 0;
    removed += e.removed ?? 0;
  }
  return { added, removed };
}

function formatStashTitle(message: string): string {
  const idx = message.indexOf(":");
  return idx >= 0 ? message.slice(idx + 1).trim() || message : message;
}

function formatStashBranch(message: string): string | null {
  const m = message.match(/^(?:WIP )?[Oo]n ([^:]+):/);
  return m ? m[1] : null;
}

export const CommitView: React.FC = () => {
  const { isRepo, status, branches, refreshing, refreshAll, runAction } = useGitStore();
  const openDiff = useEditorStore((s) => s.openDiff);
  const dark = useThemeStore((s) => s.activeTheme?.palette.dark ?? false);
  const { prefs, update: updatePrefs } = usePrefsStore();
  const locale = prefs.locale;
  const showMenu = useMenuStore((s) => s.show);
  const openHostPath = useWorkspaceStore((s) => s.openHostPath);
  const activeHostId = useWorkspaceStore((s) => s.activeHostId);

  const [message, setMessage] = useState("");
  const [amend, setAmend] = useState(false);
  const [stagedOpen, setStagedOpen] = useState(true);
  const [changesOpen, setChangesOpen] = useState(true);
  const [untrackedOpen, setUntrackedOpen] = useState(false);
  const [worktreesOpen, setWorktreesOpen] = useState(true);
  const [stashesOpen, setStashesOpen] = useState(true);
  const [committing, setCommitting] = useState(false);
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

  const showCommitOverflow = (el: HTMLElement, entry: GitStatusEntry, isStaged: boolean) => {
    const nameEl = el.querySelector<HTMLElement>(".commit-file-name");
    const dirEl = el.querySelector<HTMLElement>(".git-detail-file-dir");
    const overflows =
      (nameEl && nameEl.scrollWidth > nameEl.clientWidth + 1) ||
      (dirEl && dirEl.scrollWidth > dirEl.clientWidth + 1);
    if (!overflows) {
      scheduleHideOverflow();
      return;
    }
    clearLeaveTimer();
    const rr = el.getBoundingClientRect();
    const nr = nameEl?.getBoundingClientRect();
    const sidebarRight = el.closest(".winc-sidebar")?.getBoundingClientRect().right ?? rr.right;
    const kind = isStaged ? entry.staged! : entry.unstaged!;
    const anchorLeft = nr ? Math.min(nr.left, sidebarRight - 14) : rr.left + 20;
    const padLeft = Math.max(0, (nr?.left ?? anchorLeft) - anchorLeft);

    setOverflowBand({
      key: `${isStaged ? "s" : "u"}-${entry.rel}`,
      left: anchorLeft,
      top: rr.top + 1,
      height: rr.height - 2,
      maxWidth: window.innerWidth - anchorLeft - 8,
      content: (
        <div
          className="winc-overflow-commit"
          style={{ paddingLeft: padLeft }}
          onClick={() =>
            openDiff({
              mode: isStaged ? "staged" : entry.shown === "untracked" ? "worktree" : "unstaged",
              path: entry.rel,
              from: entry.from,
              label: `${baseName(entry.rel)} (${isStaged ? "已暂存" : "工作区"})`,
            })
          }
        >
          <span style={{ color: colorFor(kind), fontWeight: 500, whiteSpace: "nowrap" }}>
            {baseName(entry.rel)}
          </span>
          {parentDir(entry.rel) && (
            <span className="winc-overflow-dir">{parentDir(entry.rel)}</span>
          )}
          <span className="winc-overflow-actions" onClick={(e) => e.stopPropagation()}>
            {!isStaged && kind !== "untracked" && (
              <button
                type="button"
                className="icon-btn"
                style={{ width: 20, height: 20 }}
                title={t(locale, "discard")}
                onClick={() => {
                  if (window.confirm(`确定放弃「${baseName(entry.rel)}」的更改吗？`)) {
                    void runAction("/api/git/discard", { paths: [entry.rel] });
                  }
                }}
              >
                <IconUndo size={12} />
              </button>
            )}
            <button
              type="button"
              className="icon-btn"
              style={{ width: 20, height: 20 }}
              title={isStaged ? t(locale, "unstage") : t(locale, "stage")}
              onClick={() =>
                void runAction(isStaged ? "/api/git/unstage" : "/api/git/stage", {
                  paths: [entry.rel],
                })
              }
            >
              {isStaged ? "−" : <IconPlus size={12} />}
            </button>
          </span>
        </div>
      ),
    });
  };

  if (!isRepo || !status) {
    return (
      <div className="tree-empty" style={{ padding: 16 }}>
        当前工作区不是 Git 仓库。
      </div>
    );
  }

  const staged = status.entries.filter((e) => e.staged);
  const trackedChanges = status.entries.filter((e) => e.unstaged && e.unstaged !== "untracked");
  const untracked = status.entries.filter((e) => e.unstaged === "untracked");

  const stagedStats = sumStats(staged);
  const trackedStats = sumStats(trackedChanges);
  const untrackedStats = sumStats(untracked);

  const worktrees = branches?.worktrees ?? [];
  const stashes = branches?.stashes ?? [];

  const commitCount = staged.length > 0 ? staged.length : trackedChanges.length;
  const canCommit = !committing && (Boolean(message.trim()) || amend) && (staged.length > 0 || trackedChanges.length > 0 || amend);

  const handleCommit = async (andPush = false) => {
    if (!canCommit) return;
    setCommitting(true);
    try {
      // If nothing staged yet, stage tracked changes implicitly? Wait: match safe behavior — only commit staged unless user clicks commit on staged.
      if (staged.length === 0 && trackedChanges.length > 0 && !amend) {
        const stagedOk = await runAction("/api/git/stage", {
          paths: trackedChanges.map((e) => e.rel),
        });
        if (!stagedOk) return;
      }
      const ok = await runAction("/api/git/commit", {
        message: message.trim() || status.lastCommit?.subject || "Update",
        amend,
      });
      if (ok) {
        setMessage("");
        setAmend(false);
        if (andPush) {
          await runAction("/api/git/sync", { op: "push" });
        }
      }
    } finally {
      setCommitting(false);
    }
  };

  const openCommitFileMenu = (e: React.MouseEvent, entry: GitStatusEntry, isStaged: boolean) => {
    e.preventDefault();
    e.stopPropagation();
    const kind = isStaged ? entry.staged! : entry.unstaged!;
    const reveal = () => {
      usePrefsStore.getState().update({ sidebarOpen: true });
      useWorkspaceStore.getState().setActiveView("files");
      const parts = entry.rel.split("/");
      const next = new Set(useWorkspaceStore.getState().expandedDirs);
      let acc = "";
      for (let i = 0; i < parts.length - 1; i++) {
        acc = acc ? `${acc}/${parts[i]}` : parts[i];
        next.add(acc);
      }
      useWorkspaceStore.setState({ expandedDirs: next, selectedTreePath: entry.rel, selectedTreeKind: "file" });
      void Promise.all([...next].map((d) => useWorkspaceStore.getState().loadDir(d, false).catch(() => [])));
    };
    showMenu(e.clientX, e.clientY, [
      {
        label: "显示差异",
        onClick: () =>
          openDiff({
            mode: isStaged ? "staged" : entry.shown === "untracked" ? "worktree" : "unstaged",
            path: entry.rel,
            from: entry.from,
            label: `${baseName(entry.rel)} (${isStaged ? "已暂存" : "工作区"})`,
          }),
      },
      {
        label: "打开文件",
        onClick: () => void useEditorStore.getState().openFile(entry.rel),
      },
      { separator: true },
      {
        label: isStaged ? t(locale, "unstage") : t(locale, "stage"),
        onClick: () => void runAction(isStaged ? "/api/git/unstage" : "/api/git/stage", { paths: [entry.rel] }),
      },
      ...(!isStaged && kind !== "untracked"
        ? [
            {
              label: t(locale, "discard"),
              danger: true,
              onClick: () => {
                if (window.confirm(`确定放弃「${baseName(entry.rel)}」的更改吗？`)) {
                  void runAction("/api/git/discard", { paths: [entry.rel] });
                }
              },
            },
          ]
        : []),
      {
        label: "储藏此文件",
        onClick: () => void runAction("/api/git/stash", { op: "push", paths: [entry.rel] }),
      },
      {
        label: "加入忽略规则",
        children: [
          {
            label: "加入 .gitignore",
            onClick: () => void runAction("/api/git/ignore", { file: "gitignore", pattern: entry.rel }),
          },
          {
            label: "加入 .git/info/exclude",
            onClick: () => void runAction("/api/git/ignore", { file: "exclude", pattern: entry.rel }),
          },
        ],
      },
      { separator: true },
      { label: "在文件树中显示", onClick: reveal },
      {
        label: "查看文件历史",
        onClick: () => {
          usePrefsStore.getState().update({ gitPanelOpen: true });
          void useGitStore.getState().openFileHistory(entry.rel);
        },
      },
      { separator: true },
      { label: "复制相对路径", onClick: () => void navigator.clipboard?.writeText(entry.rel) },
      { label: "复制文件名", onClick: () => void navigator.clipboard?.writeText(baseName(entry.rel)) },
    ]);
  };

  const renderEntry = (entry: GitStatusEntry, isStaged: boolean) => {
    const kind = isStaged ? entry.staged! : entry.unstaged!;
    const letter =
      kind === "modified" ? "M" : kind === "added" ? "A" : kind === "deleted" ? "D" : kind === "renamed" ? "R" : kind === "untracked" ? "U" : "!";
    const rowKey = `${isStaged ? "s" : "u"}-${entry.rel}`;
    const isOverflowing = overflowBand?.key === rowKey;
    return (
      <div
        key={rowKey}
        className={`commit-file-row${isOverflowing ? " overflowing" : ""}`}
        onMouseEnter={(e) => showCommitOverflow(e.currentTarget, entry, isStaged)}
        onMouseLeave={scheduleHideOverflow}
        onContextMenu={(e) => openCommitFileMenu(e, entry, isStaged)}
        onClick={() =>
          openDiff({
            mode: isStaged ? "staged" : entry.shown === "untracked" ? "worktree" : "unstaged",
            path: entry.rel,
            from: entry.from,
            label: `${baseName(entry.rel)} (${isStaged ? "已暂存" : "工作区"})`,
          })
        }
        title={entry.rel}
      >
        <FileIcon name={baseName(entry.rel)} dark={dark} size={13.5} />
        <span
          className="commit-file-name"
          style={{
            color: colorFor(kind),
            fontWeight: 500,
            flex: "0 1 auto",
            minWidth: 0,
            overflow: "hidden",
            textOverflow: "ellipsis",
            whiteSpace: "nowrap",
          }}
        >
          {baseName(entry.rel)}
        </span>
        <span className="git-detail-file-dir">{parentDir(entry.rel)}</span>
        <span className="commit-file-stats">
          {entry.added !== undefined && entry.removed !== undefined && (entry.added > 0 || entry.removed > 0) && (
            <span className="commit-line-stat">
              {entry.added > 0 && <span className="git-stat-add">+{entry.added}</span>}
              {entry.removed > 0 && <span className="git-stat-del">−{entry.removed}</span>}
            </span>
          )}
          <span className="commit-file-letter" style={{ color: colorFor(kind) }}>
            {letter}
          </span>
        </span>
        <span className="commit-file-actions" onClick={(e) => e.stopPropagation()}>
          {!isStaged && kind !== "untracked" && (
            <button
              type="button"
              className="icon-btn"
              style={{ width: 20, height: 20 }}
              title={t(locale, "discard")}
              onClick={() => {
                if (window.confirm(`确定放弃「${baseName(entry.rel)}」的更改吗？`)) {
                  void runAction("/api/git/discard", { paths: [entry.rel] });
                }
              }}
            >
              <IconUndo size={12} />
            </button>
          )}
          <button
            type="button"
            className="icon-btn"
            style={{ width: 20, height: 20 }}
            title={isStaged ? t(locale, "unstage") : t(locale, "stage")}
            onClick={() =>
              void runAction(isStaged ? "/api/git/unstage" : "/api/git/stage", {
                paths: [entry.rel],
              })
            }
          >
            {isStaged ? "−" : <IconPlus size={12} />}
          </button>
        </span>
      </div>
    );
  };

  const renderGroupStats = (stats: { added: number; removed: number }) =>
    stats.added > 0 || stats.removed > 0 ? (
      <span className="commit-group-stats">
        {stats.added > 0 && <span className="git-stat-add">+{stats.added}</span>}
        {stats.removed > 0 && <span className="git-stat-del">−{stats.removed}</span>}
      </span>
    ) : null;

  return (
    <div className="commit-view">
      {/* Git context row: branch + refresh/sync */}
      <div className="commit-branch-bar">
        <div className="commit-context-pill" title={status.headBranch ?? status.headDetached}>
          <IconBranch size={12.5} color="var(--text-muted)" />
          <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
            {status.headBranch ?? (status.headDetached ? `(${status.headDetached})` : "HEAD")}
          </span>
        </div>
        <button
          type="button"
          className="icon-btn"
          title="查看合并差异（全部未提交更改）"
          onClick={() => useEditorStore.getState().openCombinedDiff()}
        >
          <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round">
            <rect x="2.5" y="2.5" width="4.5" height="11" rx="1" />
            <rect x="9" y="2.5" width="4.5" height="11" rx="1" />
          </svg>
        </button>
        <button
          type="button"
          className="icon-btn"
          title={prefs.commitTreeView ? "切换为平铺" : "按目录分组"}
          onClick={() => updatePrefs({ commitTreeView: !prefs.commitTreeView })}
        >
          {prefs.commitTreeView ? <IconList size={13} /> : <IconTree size={13} />}
        </button>
        <button
          type="button"
          className="icon-btn"
          title={t(locale, "refresh")}
          onClick={() => void refreshAll()}
        >
          <IconRefresh size={13} spin={refreshing} />
        </button>
      </div>

      {status.untrusted && status.fingerprint && (
        <div className="trust-banner">
          <div>检测到仓库包含可执行配置或 hooks：{status.risks.slice(0, 3).join(", ")}</div>
          <button
            type="button"
            className="winc-btn primary"
            onClick={() => void runAction("/api/git/trust", { fingerprint: status.fingerprint })}
          >
            {t(locale, "trustRepo")}
          </button>
        </div>
      )}

      {/* Upper scrollable changes groups */}
      <div className="commit-changes-scroll">
        {staged.length > 0 && (
          <>
            <div className="commit-group-header" onClick={() => setStagedOpen(!stagedOpen)}>
              <IconChevron size={10} dir={stagedOpen ? "down" : "right"} color="var(--text-dim)" />
              <span>{t(locale, "stagedChanges")}</span>
              <span className="commit-group-right">
                {renderGroupStats(stagedStats)}
                <span className="commit-group-count">{staged.length}</span>
              </span>
              <span className="commit-group-actions" onClick={(e) => e.stopPropagation()}>
                <button
                  type="button"
                  className="icon-btn"
                  style={{ width: 20, height: 20 }}
                  title={t(locale, "unstageAll")}
                  onClick={() => void runAction("/api/git/unstage", { paths: staged.map((s) => s.rel) })}
                >
                  −
                </button>
              </span>
            </div>
            {stagedOpen && staged.map((e) => renderEntry(e, true))}
          </>
        )}

        <div className="commit-group-header" onClick={() => setChangesOpen(!changesOpen)}>
          <IconChevron size={10} dir={changesOpen ? "down" : "right"} color="var(--text-dim)" />
          <span>{t(locale, "changes")}</span>
          <span className="commit-group-right">
            {renderGroupStats(trackedStats)}
            <span className="commit-group-count">{trackedChanges.length}</span>
          </span>
          {trackedChanges.length > 0 && (
            <span className="commit-group-actions" onClick={(e) => e.stopPropagation()}>
              <button
                type="button"
                className="icon-btn"
                style={{ width: 20, height: 20 }}
                title={t(locale, "stageAll")}
                onClick={() => void runAction("/api/git/stage", { paths: trackedChanges.map((u) => u.rel) })}
              >
                <IconPlus size={12} />
              </button>
            </span>
          )}
        </div>
        {changesOpen &&
          (trackedChanges.length === 0 && staged.length === 0 && untracked.length === 0 ? (
            <div className="tree-empty">{t(locale, "noChanges")}</div>
          ) : prefs.commitTreeView ? (
            [...trackedChanges.reduce((map, entry) => {
              const dir = parentDir(entry.rel) || "/";
              const arr = map.get(dir) ?? [];
              arr.push(entry);
              map.set(dir, arr);
              return map;
            }, new Map<string, GitStatusEntry[]>()).entries()]
              .sort((a, b) => a[0].localeCompare(b[0]))
              .map(([dir, list]) => (
                <div key={dir}>
                  <div style={{ padding: "3px 16px 1px", fontSize: 11, color: "var(--text-dim)" }}>
                    {dir}
                  </div>
                  {list.map((e) => renderEntry(e, false))}
                </div>
              ))
          ) : (
            trackedChanges.map((e) => renderEntry(e, false))
          ))}

        {untracked.length > 0 && (
          <>
            <div className="commit-group-header" onClick={() => setUntrackedOpen(!untrackedOpen)}>
              <IconChevron size={10} dir={untrackedOpen ? "down" : "right"} color="var(--text-dim)" />
              <span>未跟踪的文件</span>
              <span className="commit-group-right">
                {renderGroupStats(untrackedStats)}
                <span className="commit-group-count">{untracked.length}</span>
              </span>
              <span className="commit-group-actions" onClick={(e) => e.stopPropagation()}>
                <button
                  type="button"
                  className="icon-btn"
                  style={{ width: 20, height: 20 }}
                  title={t(locale, "stageAll")}
                  onClick={() => void runAction("/api/git/stage", { paths: untracked.map((u) => u.rel) })}
                >
                  <IconPlus size={12} />
                </button>
              </span>
            </div>
            {untrackedOpen && untracked.map((e) => renderEntry(e, false))}
          </>
        )}
      </div>

      {/* Worktrees Drawer (matches Windows Winc screenshot 1) */}
      {worktrees.length > 0 && (
        <div className="commit-drawer">
          <div className="commit-group-header" onClick={() => setWorktreesOpen(!worktreesOpen)}>
            <IconChevron size={10} dir={worktreesOpen ? "down" : "right"} color="var(--text-dim)" />
            <span>工作树</span>
            <span className="commit-group-right">
              <span className="count-pill">{worktrees.length}</span>
            </span>
          </div>
          {worktreesOpen && (
            <div className="commit-drawer-body">
              {worktrees.map((wt) => (
                <div
                  key={wt.path}
                  className="commit-wt-row"
                  title={wt.path}
                  onClick={() => {
                    if (!wt.current && activeHostId) {
                      void openHostPath(wt.path, activeHostId);
                    }
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    showMenu(e.clientX, e.clientY, [
                      {
                        label: "切换到此工作树",
                        disabled: wt.current,
                        onClick: () => { if (activeHostId) void openHostPath(wt.path, activeHostId); },
                      },
                      {
                        label: wt.locked ? "解锁工作树" : "锁定工作树",
                        disabled: wt.main,
                        onClick: () => void runAction("/api/git/worktree", { op: wt.locked ? "unlock" : "lock", path: wt.path }),
                      },
                      {
                        label: "移除工作树",
                        danger: true,
                        disabled: wt.main || wt.current,
                        onClick: () => {
                          if (window.confirm(`确定移除工作树「${wt.name}」吗？`)) {
                            void runAction("/api/git/worktree", { op: "remove", path: wt.path });
                          }
                        },
                      },
                      { separator: true },
                      { label: "复制路径", onClick: () => void navigator.clipboard?.writeText(wt.path) },
                    ]);
                  }}
                >
                  <IconWorktree size={12} color={wt.current ? "var(--accent)" : "var(--text-muted)"} />
                  <span className="commit-wt-name">{wt.main ? "主工作树" : wt.name}</span>
                  {wt.current ? (
                    <span className="commit-wt-current">当前</span>
                  ) : (wt.branch || wt.detached) ? (
                    <span className="commit-wt-branch">
                      <IconBranch size={10.5} color="var(--text-dim)" />
                      <span>{wt.branch ?? `(${wt.detached})`}</span>
                    </span>
                  ) : null}
                  {wt.locked && <IconLock size={10.5} color="var(--text-dim)" />}
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* Stashes Drawer (matches Windows Winc screenshot 1) */}
      <div className="commit-drawer">
        <div className="commit-group-header" onClick={() => setStashesOpen(!stashesOpen)}>
          <IconChevron size={10} dir={stashesOpen ? "down" : "right"} color="var(--text-dim)" />
          <span>储藏</span>
          <span className="commit-group-right">
            <span className="count-pill">{stashes.length}</span>
          </span>
          <span className="commit-group-actions" onClick={(e) => e.stopPropagation()}>
            <button
              type="button"
              className="icon-btn"
              style={{ width: 20, height: 20 }}
              title="储藏当前更改"
              onClick={() => {
                const m = window.prompt("储藏说明（可留空）：");
                if (m !== null) void runAction("/api/git/stash", { op: "push", message: m });
              }}
            >
              <IconPlus size={12} />
            </button>
          </span>
        </div>
        {stashesOpen && stashes.length > 0 && (
          <div className="commit-drawer-body">
            {stashes.slice(0, 12).map((s) => {
              const br = formatStashBranch(s.message);
              return (
                <div
                  key={s.oid}
                  className="commit-stash-row"
                  title={`${s.name}: ${s.message}`}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    showMenu(e.clientX, e.clientY, [
                      { label: "应用 (Apply)", onClick: () => void runAction("/api/git/stash", { op: "apply", oid: s.oid }) },
                      { label: "应用并删除 (Pop)", onClick: () => void runAction("/api/git/stash", { op: "pop", oid: s.oid }) },
                      { separator: true },
                      {
                        label: "删除此储藏",
                        danger: true,
                        onClick: () => {
                          if (window.confirm(`确定删除 ${s.name}？`)) {
                            void runAction("/api/git/stash", { op: "drop", oid: s.oid });
                          }
                        },
                      },
                    ]);
                  }}
                >
                  <span className="commit-stash-name">{formatStashTitle(s.message)}</span>
                  <span className="commit-stash-meta">
                    {br ? `${br} · ` : ""}
                    {s.local}
                  </span>
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Bottom Commit Card (matches Windows Winc screenshot 1: field_box with amend above textarea) */}
      <div className="commit-card-wrap">
        <div className="commit-card">
          <label className="commit-amend-label">
            <input
              type="checkbox"
              checked={amend}
              onChange={(e) => {
                setAmend(e.target.checked);
                if (e.target.checked && !message && status.lastCommit?.subject) {
                  setMessage(status.lastCommit.subject);
                }
              }}
            />
            <span>{t(locale, "amend")}</span>
          </label>
          <textarea
            className="commit-textarea"
            placeholder="提交信息（Ctrl+Enter 提交）"
            value={message}
            onChange={(e) => setMessage(e.target.value)}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
                e.preventDefault();
                void handleCommit(false);
              }
            }}
          />
          <div className="commit-card-actions">
            <button
              type="button"
              className={`commit-btn-primary${canCommit ? " ready" : ""}`}
              disabled={!canCommit}
              onClick={() => void handleCommit(false)}
            >
              {committing
                ? "正在提交…"
                : amend
                  ? "修改提交"
                  : commitCount > 0
                    ? `提交 ${commitCount} 个文件`
                    : "提交"}
            </button>
            <button
              type="button"
              className="commit-btn-secondary"
              disabled={!canCommit}
              onClick={() => void handleCommit(true)}
            >
              提交并推送…
            </button>
            <button
              type="button"
              className="icon-btn commit-btn-menu"
              title="更多提交操作"
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                showMenu(Math.max(8, r.right - 140), Math.max(8, r.top - 108), [
                  { label: "获取 (Fetch)", onClick: () => void runAction("/api/git/sync", { op: "fetch" }) },
                  { label: "拉取 (Pull)", onClick: () => void runAction("/api/git/sync", { op: "pull" }) },
                  { label: "推送 (Push)", onClick: () => void runAction("/api/git/sync", { op: "push" }) },
                  { label: "同步 (Sync)", onClick: () => void runAction("/api/git/sync", { op: "sync" }) },
                ]);
              }}
            >
              <IconChevron size={10} dir="down" color="var(--text-muted)" />
            </button>
          </div>
        </div>
      </div>
      <HoverOverflowPortal
        band={overflowBand}
        onMouseEnter={clearLeaveTimer}
        onMouseLeave={scheduleHideOverflow}
      />
    </div>
  );
};
