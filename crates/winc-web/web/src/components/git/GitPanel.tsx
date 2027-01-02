import React, { useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { api, apiMessage, baseName } from "../../api/client";
import {
  IconBranch,
  IconCherry,
  IconChevron,
  IconClose,
  IconCollapseAll,
  IconCompare,
  IconDetailsPanel,
  IconDownload,
  IconExpand,
  IconExpandAll,
  IconExternal,
  IconGit,
  IconLocate,
  IconMore,
  IconRefresh,
  IconRemote,
  IconSearch,
  IconShrink,
  IconSidebar,
  IconTag,
} from "../../icons/Icons";
import { useEditorStore } from "../../stores/editorStore";
import { useGitStore } from "../../stores/gitStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import type { GitCommitDto } from "../../types";
import { authorAvatar, formatGitListTime } from "../../utils/badge";
import { useMenuStore } from "../layout/ContextMenu";
import { BranchTree } from "./BranchTree";
import { CommitDetails } from "./CommitDetails";
import { CommitGraphSvg } from "./CommitGraphSvg";
import { t } from "../../i18n/strings";

const ROW_H = 22;

function renderBadges(commit: GitCommitDto): React.ReactNode {
  if (commit.refs.length === 0) return null;
  const shown = commit.refs.slice(0, 3);
  const rest = commit.refs.length - shown.length;
  return (
    <span className="git-badges">
      {shown.map((r, i) => {
        const cls =
          r.kind === "head" || r.kind === "detached"
            ? "head"
            : r.kind === "branch"
              ? "branch"
              : r.kind === "tag"
                ? "tag"
                : "remote";
        const label = r.mergedRemote ? `${r.name} · ${r.mergedRemote}` : r.name;
        return (
          <span key={`${r.kind}-${r.name}-${i}`} className={`git-badge ${cls}`} title={label}>
            {r.kind === "tag" ? (
              <IconTag size={10} />
            ) : r.kind === "remote" ? (
              <IconRemote size={10} />
            ) : (
              <IconBranch size={10} />
            )}
            <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>{label}</span>
          </span>
        );
      })}
      {rest > 0 && <span className="git-badge remote">+{rest}</span>}
    </span>
  );
}

export const GitPanel: React.FC<{
  height: number;
  onHide: () => void;
}> = ({ height, onHide }) => {
  const {
    isRepo,
    commits,
    complete,
    hasMore,
    graphless,
    loadingLog,
    refreshing,
    query,
    authors,
    paths,
    selectedOid,
    fileHistoryPath,
    fileHistoryTabs,
    maximized,
    refreshAll,
    loadLog,
    selectCommit,
    setQuery,
    clearFilters,
    openFileHistory,
    closeFileHistoryTab,
    setMaximized,
    runAction,
  } = useGitStore();
  const { prefs, update: updatePrefs } = usePrefsStore();
  const palette = useThemeStore((s) => s.activeTheme?.palette ?? null);
  const toast = useWorkspaceStore((s) => s.toast);
  const showMenu = useMenuStore((s) => s.show);

  const [textDraft, setTextDraft] = useState(query.text ?? "");
  const [expandedGroups, setExpandedGroups] = useState<Record<string, boolean>>({
    local: true,
    remote: false,
    tags: false,
  });
  const scrollRef = useRef<HTMLDivElement>(null);

  const maxLanes = useMemo(() => {
    let max = 1;
    for (const c of commits) {
      if (c.graph && c.graph.width > max) max = c.graph.width;
    }
    return Math.min(max, 10);
  }, [commits]);

  const selectedLine = useMemo(() => {
    if (!selectedOid) return null;
    const hit = commits.find((c) => c.oid === selectedOid);
    return hit?.graph?.line ?? null;
  }, [commits, selectedOid]);

  const virtualizer = useVirtualizer({
    count: commits.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_H,
    overscan: 16,
  });

  const handleScroll = () => {
    const el = scrollRef.current;
    if (!el || loadingLog || !hasMore) return;
    if (el.scrollTop + el.clientHeight >= el.scrollHeight - 400) {
      void loadLog(false);
    }
  };

  const locateHead = () => {
    const idx = commits.findIndex((c) => c.isHead);
    if (idx >= 0) {
      virtualizer.scrollToIndex(idx, { align: "center" });
      void selectCommit(commits[idx].oid);
    }
  };

  const dragColumn = (which: "branches" | "details", startX: number, startW: number) => {
    const onMove = (e: PointerEvent) => {
      const dx = e.clientX - startX;
      if (which === "branches") {
        updatePrefs({ gitLogBranchesWidth: Math.max(150, Math.min(420, startW + dx)) });
      } else {
        updatePrefs({ gitLogDetailsWidth: Math.max(240, Math.min(620, startW - dx)) });
      }
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const laneColors = palette?.gitLanes ?? [
    "#4767db", "#3e9c58", "#d9475d", "#8454d4", "#1f948c",
    "#de7333", "#c14596", "#2e86c7", "#b98618", "#637189",
  ];
  const bgColor = palette?.editorBg ?? "#fbfbfc";

  const hasFilter =
    Boolean(query.text?.trim()) ||
    (query.branches?.length ?? 0) > 0 ||
    (query.branchScope && query.branchScope !== "all") ||
    (query.authors?.length ?? 0) > 0 ||
    Boolean(query.sinceDays) ||
    (query.paths?.length ?? 0) > 0;

  return (
    <section
      className={`winc-island git-panel${maximized ? " maximized" : ""}`}
      style={maximized ? undefined : { height }}
    >
      {/* Header (32px) matching crates/winc-app/src/view/git/panel.rs */}
      <div className="git-panel-header">
        <div className="git-panel-tabs">
          <button
            type="button"
            className={`git-panel-tab${!fileHistoryPath ? " active" : ""}`}
            onClick={() => void openFileHistory(null)}
          >
            <IconGit size={13.5} color="var(--text-muted)" />
            <span>{t(prefs.locale, "gitLog")}</span>
          </button>
          {fileHistoryTabs.map((hp) => {
            const active = fileHistoryPath === hp;
            return (
              <div
                key={hp}
                className={`git-panel-tab${active ? " active" : ""}`}
                onClick={() => void openFileHistory(hp)}
                title={hp}
              >
                <IconGit size={13} color="var(--text-muted)" />
                <span>{baseName(hp)} · 历史</span>
                <button
                  type="button"
                  className="editor-tab-close"
                  onClick={(e) => {
                    e.stopPropagation();
                    void closeFileHistoryTab(hp);
                  }}
                >
                  <IconClose size={10} />
                </button>
              </div>
            );
          })}
        </div>

        <div style={{ display: "inline-flex", alignItems: "center", gap: 4 }}>
          <button
            type="button"
            className="icon-btn"
            title={t(prefs.locale, "moveToEditor")}
            onClick={() => setMaximized(!maximized)}
          >
            <IconExternal size={13} />
          </button>
          <button
            type="button"
            className="icon-btn"
            title={maximized ? t(prefs.locale, "restore") : t(prefs.locale, "maximize")}
            onClick={() => setMaximized(!maximized)}
          >
            {maximized ? <IconShrink size={13} /> : <IconExpand size={13} />}
          </button>
          <button
            type="button"
            className="icon-btn"
            title={t(prefs.locale, "hide")}
            onClick={onHide}
          >
            <IconChevron size={13} dir="down" />
          </button>
        </div>
      </div>

      {!isRepo ? (
        <div className="tree-empty" style={{ padding: 18 }}>
          当前工作区不是 Git 仓库。打开一个包含 `.git` 的目录即可查看完整提交图与日志。
        </div>
      ) : (
        <div className="git-log-body">
          {/* Leftmost Vertical Tool Rail (matching draw_rail in view/git/log.rs) */}
          <div className="git-log-rail">
            <button
              type="button"
              className="icon-btn"
              title={t(prefs.locale, "refresh")}
              onClick={() => void refreshAll()}
            >
              <IconRefresh size={13} spin={refreshing} />
            </button>
            <button
              type="button"
              className="icon-btn"
              title={t(prefs.locale, "fetch")}
              onClick={() => void runAction("/api/git/sync", { op: "fetch" })}
            >
              <IconDownload size={13} />
            </button>
            <button
              type="button"
              className="icon-btn"
              title="查看全部未提交更改"
              onClick={() => useEditorStore.getState().openCombinedDiff()}
            >
              <IconCompare size={13} />
            </button>
            <button
              type="button"
              className="icon-btn"
              title="撤销上次提交 (Undo Commit)"
              onClick={() => {
                if (window.confirm("撤销上次提交并将改动保留在暂存区 (soft reset HEAD~1)？")) {
                  void runAction("/api/git/undo-commit", {});
                }
              }}
            >
              <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round">
                <path d="M4 6H10.5A3.5 3.5 0 1 1 10.5 13H6" />
                <path d="M6.5 3.5L3.5 6L6.5 8.5" />
              </svg>
            </button>
            <button
              type="button"
              className="icon-btn"
              title="拣选 (Cherry-pick)"
              disabled={!selectedOid}
              onClick={() => {
                if (selectedOid && window.confirm(`拣选提交 ${selectedOid.slice(0, 7)} 到当前分支？`)) {
                  void runAction("/api/git/cherry-pick", { name: selectedOid });
                }
              }}
            >
              <IconCherry size={13} />
            </button>
            <button
              type="button"
              className="icon-btn"
              title="更多列选项"
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                showMenu(r.right + 4, r.top, [
                  {
                    label: `${prefs.gitLogPinTrunk ? "✓ " : ""}固定主干在最左侧车道`,
                    onClick: () => {
                      const next = !prefs.gitLogPinTrunk;
                      updatePrefs({ gitLogPinTrunk: next });
                      void setQuery({ pinTrunk: next });
                    },
                  },
                  {
                    label: `${query.firstParent ? "✓ " : ""}仅显示第一父提交`,
                    onClick: () => void setQuery({ firstParent: !query.firstParent }),
                  },
                  { separator: true },
                  {
                    label: `${prefs.gitLogShowAvatar ? "✓ " : ""}显示作者头像`,
                    onClick: () => updatePrefs({ gitLogShowAvatar: !prefs.gitLogShowAvatar }),
                  },
                  {
                    label: `${prefs.gitLogShowAuthor ? "✓ " : ""}显示作者名`,
                    onClick: () => updatePrefs({ gitLogShowAuthor: !prefs.gitLogShowAuthor }),
                  },
                  {
                    label: `${prefs.gitLogShowDate ? "✓ " : ""}显示时间`,
                    onClick: () => updatePrefs({ gitLogShowDate: !prefs.gitLogShowDate }),
                  },
                ]);
              }}
            >
              <IconMore size={13} />
            </button>

            <div className="git-rail-sep" />

            <button
              type="button"
              className={`icon-btn${prefs.gitLogShowBranches ? " active" : ""}`}
              title="显示/隐藏分支面板"
              onClick={() => updatePrefs({ gitLogShowBranches: !prefs.gitLogShowBranches })}
            >
              <IconSidebar size={13} open={prefs.gitLogShowBranches} />
            </button>
            <button
              type="button"
              className={`icon-btn${prefs.gitLogShowDetails ? " active" : ""}`}
              title="显示/隐藏提交详情"
              onClick={() => updatePrefs({ gitLogShowDetails: !prefs.gitLogShowDetails })}
            >
              <IconDetailsPanel size={13} open={prefs.gitLogShowDetails} />
            </button>

            <div className="git-rail-sep" />

            <button
              type="button"
              className="icon-btn"
              title="定位 HEAD"
              onClick={locateHead}
            >
              <IconLocate size={13} />
            </button>
            <button
              type="button"
              className="icon-btn"
              title={t(prefs.locale, "expandAll")}
              onClick={() => setExpandedGroups({ local: true, remote: true, tags: true })}
            >
              <IconExpandAll size={13} />
            </button>
            <button
              type="button"
              className="icon-btn"
              title={t(prefs.locale, "collapseAll")}
              onClick={() => setExpandedGroups({ local: false, remote: false, tags: false })}
            >
              <IconCollapseAll size={13} />
            </button>
          </div>

          {/* Left Branch Tree */}
          {prefs.gitLogShowBranches && (
            <>
              <BranchTree
                width={prefs.gitLogBranchesWidth}
                expandedGroups={expandedGroups}
                setExpandedGroups={setExpandedGroups}
              />
              <div
                className="splitter-inner-v"
                onPointerDown={(e) => dragColumn("branches", e.clientX, prefs.gitLogBranchesWidth)}
              />
            </>
          )}

          {/* Center Commit Graph & Virtualized List */}
          <div className="git-list-col">
            <div className="git-col-header" style={{ gap: 4 }}>
              <div className="git-search-box" style={{ maxWidth: 280 }}>
                <IconSearch size={12} color="var(--text-dim)" />
                <input
                  placeholder={t(prefs.locale, "filterCommits")}
                  value={textDraft}
                  onChange={(e) => setTextDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") void setQuery({ text: textDraft });
                    else if (e.key === "Escape") {
                      setTextDraft("");
                      void setQuery({ text: "" });
                    }
                  }}
                />
              </div>

              <button
                type="button"
                className={`git-filter-pill${(query.branchScope ?? "all") !== "all" || (query.branches?.length ?? 0) > 0 ? " active" : ""}`}
                onClick={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  showMenu(r.left, r.bottom + 4, [
                    { label: "全部", onClick: () => void setQuery({ branchScope: "all", branches: [] }) },
                    { label: "仅本地", onClick: () => void setQuery({ branchScope: "local", branches: [] }) },
                    { label: "仅远程", onClick: () => void setQuery({ branchScope: "remote", branches: [] }) },
                  ]);
                }}
              >
                <span>{t(prefs.locale, "branch")}</span>
                <span className="pill-value">
                  {query.branches?.length
                    ? query.branches.length === 1
                      ? query.branches[0]
                      : `${query.branches.length}`
                    : query.branchScope === "local"
                      ? "本地"
                      : query.branchScope === "remote"
                        ? "远程"
                        : t(prefs.locale, "all")}
                </span>
                <IconChevron size={10} dir="down" />
              </button>

              <button
                type="button"
                className={`git-filter-pill${query.authors?.length ? " active" : ""}`}
                onClick={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  showMenu(r.left, r.bottom + 4, [
                    { label: "全部", onClick: () => void setQuery({ authors: [] }) },
                    { separator: true },
                    ...authors.slice(0, 40).map((a) => ({
                      label: a,
                      onClick: () => void setQuery({ authors: [a.split(" <")[0]] }),
                    })),
                  ]);
                }}
              >
                <span>{t(prefs.locale, "author")}</span>
                <span className="pill-value">
                  {query.authors?.length ? query.authors[0] : t(prefs.locale, "all")}
                </span>
                <IconChevron size={10} dir="down" />
              </button>

              <button
                type="button"
                className={`git-filter-pill${query.sinceDays ? " active" : ""}`}
                onClick={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  showMenu(r.left, r.bottom + 4, [
                    { label: "全部", onClick: () => void setQuery({ sinceDays: undefined }) },
                    { label: "最近 1 天", onClick: () => void setQuery({ sinceDays: 1 }) },
                    { label: "最近 7 天", onClick: () => void setQuery({ sinceDays: 7 }) },
                    { label: "最近 30 天", onClick: () => void setQuery({ sinceDays: 30 }) },
                    { label: "最近 90 天", onClick: () => void setQuery({ sinceDays: 90 }) },
                    { label: "最近 1 年", onClick: () => void setQuery({ sinceDays: 365 }) },
                  ]);
                }}
              >
                <span>{t(prefs.locale, "date")}</span>
                <span className="pill-value">
                  {query.sinceDays ? `${query.sinceDays} 天` : t(prefs.locale, "all")}
                </span>
                <IconChevron size={10} dir="down" />
              </button>

              <button
                type="button"
                className={`git-filter-pill${query.paths?.length ? " active" : ""}`}
                onClick={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  showMenu(r.left, r.bottom + 4, [
                    { label: "全部", onClick: () => void setQuery({ paths: [] }) },
                    {
                      label: "输入路径过滤…",
                      onClick: () => {
                        const p = window.prompt("输入相对仓库的路径或 glob：");
                        if (p?.trim()) void setQuery({ paths: [p.trim()] });
                      },
                    },
                    { separator: true },
                    ...paths.slice(0, 30).map((p) => ({
                      label: p,
                      onClick: () => void setQuery({ paths: [p] }),
                    })),
                  ]);
                }}
              >
                <span>{t(prefs.locale, "path")}</span>
                <span className="pill-value">
                  {query.paths?.length ? query.paths[0] : t(prefs.locale, "all")}
                </span>
                <IconChevron size={10} dir="down" />
              </button>

              {hasFilter && (
                <button
                  type="button"
                  style={{ fontSize: 11.5, color: "var(--accent)", padding: "0 6px" }}
                  onClick={() => {
                    setTextDraft("");
                    void clearFilters();
                  }}
                >
                  {t(prefs.locale, "clearFilter")}
                </button>
              )}

              <span className="git-commits-count">
                {loadingLog && commits.length === 0
                  ? t(prefs.locale, "loading")
                  : t(prefs.locale, "commitsCount", {
                      count: commits.length,
                      more: complete ? "" : "+",
                    })}
              </span>
            </div>

            <div className="git-commits-scroll" ref={scrollRef} onScroll={handleScroll}>
              <div
                style={{
                  height: virtualizer.getTotalSize(),
                  width: "100%",
                  position: "relative",
                }}
              >
                {virtualizer.getVirtualItems().map((vRow) => {
                  const commit = commits[vRow.index];
                  const selected = selectedOid === commit.oid;
                  const avatar = authorAvatar(commit.author, commit.email, palette);
                  return (
                    <div
                      key={commit.oid}
                      className={`git-commit-row${selected ? " selected" : ""}`}
                      style={{
                        height: ROW_H,
                        transform: `translateY(${vRow.start}px)`,
                      }}
                      onClick={() => void selectCommit(commit.oid)}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        void selectCommit(commit.oid);
                        const hostId = useWorkspaceStore.getState().activeHostId ?? "local";
                        const activeRepo = useGitStore.getState().activeRepo;
                        const openWeb = async (copyOnly: boolean) => {
                          try {
                            const q = new URLSearchParams({ host: hostId, oid: commit.oid });
                            if (activeRepo) q.set("repo", activeRepo);
                            const data = await api<{ url: string }>(`/api/git/web-url?${q.toString()}`);
                            if (copyOnly) {
                              await navigator.clipboard?.writeText(data.url);
                              toast(`已复制 ${data.url}`, "ok");
                            } else {
                              window.open(data.url, "_blank", "noopener");
                            }
                          } catch (err) {
                            toast(String(err), "error");
                          }
                        };
                        const copyPatch = async () => {
                          try {
                            const data = await api<{ patch: string }>("/api/git/patch", {
                              method: "POST",
                              body: JSON.stringify({ host: hostId, repo: activeRepo || undefined, oid: commit.oid }),
                            });
                            if (data.patch) {
                              await navigator.clipboard?.writeText(data.patch);
                              toast("已复制补丁", "ok");
                            }
                          } catch {
                            toast("生成补丁失败", "error");
                          }
                        };
                        showMenu(e.clientX, e.clientY, [
                          {
                            label: "签出此提交",
                            onClick: () => void runAction("/api/git/checkout", { name: commit.oid }),
                          },
                          {
                            label: "拣选到当前分支 (Cherry-pick)",
                            onClick: () => void runAction("/api/git/cherry-pick", { name: commit.oid }),
                          },
                          { separator: true },
                          {
                            label: "复制提交号",
                            onClick: () => {
                              void navigator.clipboard?.writeText(commit.oid);
                              toast(`已复制 ${commit.shortOid}`, "ok");
                            },
                          },
                          {
                            label: "复制",
                            children: [
                              {
                                label: "复制短提交号",
                                onClick: () => {
                                  void navigator.clipboard?.writeText(commit.shortOid);
                                  toast(`已复制 ${commit.shortOid}`, "ok");
                                },
                              },
                              {
                                label: "复制提交说明",
                                onClick: () => void navigator.clipboard?.writeText(commit.subject),
                              },
                              { label: "复制补丁", onClick: () => void copyPatch() },
                              { separator: true },
                              { label: "在远程仓库中打开", onClick: () => void openWeb(false) },
                              { label: "复制仓库网页链接", onClick: () => void openWeb(true) },
                            ],
                          },
                          { separator: true },
                          {
                            label: "编辑历史",
                            children: [
                              {
                                label: "修改提交说明 (Reword)…",
                                disabled: !commit.isHead,
                                onClick: () => {
                                  const msg = window.prompt("新的提交说明：", commit.subject);
                                  if (msg?.trim()) {
                                    void runAction("/api/git/reword", { oid: commit.oid, message: msg.trim() });
                                  }
                                },
                              },
                              {
                                label: "撤销上次提交 (Undo HEAD)",
                                disabled: !commit.isHead,
                                onClick: () => {
                                  if (window.confirm("撤销上次提交并将改动保留在暂存区？")) {
                                    void runAction("/api/git/undo-commit", {});
                                  }
                                },
                              },
                              {
                                label: "丢弃此提交 (Drop)",
                                danger: true,
                                onClick: () => {
                                  if (window.confirm(`确定丢弃提交 ${commit.shortOid}（rebase --onto）？此操作会重写分支历史！`)) {
                                    void runAction("/api/git/drop-commit", { oid: commit.oid });
                                  }
                                },
                              },
                            ],
                          },
                          {
                            label: "重置当前分支到此提交",
                            children: [
                              {
                                label: "Soft（保留暂存与更改）",
                                onClick: () => void runAction("/api/git/reset", { mode: "soft", oid: commit.oid }),
                              },
                              {
                                label: "Mixed（保留工作区更改）",
                                onClick: () => void runAction("/api/git/reset", { mode: "mixed", oid: commit.oid }),
                              },
                              { separator: true },
                              {
                                label: "Hard（丢弃所有未提交更改）",
                                danger: true,
                                onClick: () => {
                                  if (window.confirm(`确定 Hard Reset 到 ${commit.shortOid}？所有未提交修改将丢失！`)) {
                                    void runAction("/api/git/reset", { mode: "hard", oid: commit.oid });
                                  }
                                },
                              },
                            ],
                          },
                          {
                            label: "还原此提交 (Revert)",
                            onClick: () => {
                              if (window.confirm(`确定创建一个新提交来还原 ${commit.shortOid}？`)) {
                                void runAction("/api/git/revert", { oid: commit.oid });
                              }
                            },
                          },
                          { separator: true },
                          {
                            label: "新建分支…",
                            onClick: () => {
                              const name = window.prompt(`基于 ${commit.shortOid} 创建分支：`);
                              if (name?.trim()) {
                                void runAction("/api/git/branch", { name: name.trim(), base: commit.oid });
                              }
                            },
                          },
                          {
                            label: "新建标签…",
                            onClick: () => {
                              const name = window.prompt(`在 ${commit.shortOid} 创建标签：`);
                              if (name?.trim()) {
                                void runAction("/api/git/tag", { op: "create", name: name.trim(), target: commit.oid });
                              }
                            },
                          },
                          {
                            label: "新建工作树…",
                            onClick: () => {
                              const branch = window.prompt(`创建工作树所用分支名（基于 ${commit.shortOid}）：`);
                              if (branch?.trim()) {
                                void runAction("/api/git/worktree", {
                                  op: "add",
                                  branch: branch.trim(),
                                  createBranch: true,
                                });
                              }
                            },
                          },
                        ]);
                      }}
                    >
                      {!graphless && commit.graph && (
                        <CommitGraphSvg
                          row={commit.graph}
                          widthLanes={maxLanes}
                          height={ROW_H}
                          isHead={commit.isHead}
                          isMerge={commit.parents.length > 1}
                          selectedLine={selectedLine}
                          laneColors={laneColors}
                          bgColor={selected ? palette?.selected ?? bgColor : bgColor}
                        />
                      )}
                      <div className="git-commit-main">
                        <span className="git-commit-subject" title={commit.subject}>
                          {commit.subject}
                        </span>
                        {renderBadges(commit)}
                      </div>
                      {(prefs.gitLogShowAvatar || prefs.gitLogShowAuthor) && (
                        <span className="git-commit-author" title={`${commit.author} <${commit.email}>`}>
                          {prefs.gitLogShowAvatar && (
                            <span
                              className="git-avatar"
                              style={{ background: avatar.bg, color: avatar.fg }}
                            >
                              {avatar.letter}
                            </span>
                          )}
                          {prefs.gitLogShowAuthor && (
                            <span className="git-commit-author-name">{commit.author}</span>
                          )}
                        </span>
                      )}
                      {prefs.gitLogShowDate && (
                        <span className="git-commit-date" title={commit.local}>
                          {formatGitListTime(commit.time, commit.local)}
                        </span>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>
          </div>

          {/* Right Commit Details */}
          {prefs.gitLogShowDetails && (
            <>
              <div
                className="splitter-inner-v"
                onPointerDown={(e) => dragColumn("details", e.clientX, prefs.gitLogDetailsWidth)}
              />
              <CommitDetails width={prefs.gitLogDetailsWidth} />
            </>
          )}
        </div>
      )}
    </section>
  );
};
