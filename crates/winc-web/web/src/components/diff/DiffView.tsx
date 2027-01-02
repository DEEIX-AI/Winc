import React, { useEffect, useRef, useState } from "react";
import { Compartment, EditorState } from "@codemirror/state";
import {
  drawSelection,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { bracketMatching, indentUnit } from "@codemirror/language";
import { api, apiMessage, baseName } from "../../api/client";
import { buildWincCmTheme, languageExtensionFor } from "../../editor/wincTheme";
import type { DiffSpec } from "../../stores/editorStore";
import { useEditorStore } from "../../stores/editorStore";
import { useGitStore } from "../../stores/gitStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { useMenuStore } from "../layout/ContextMenu";
import type { DiffHunkDto, GitDiffResponse, ReadResponse, WriteResponse } from "../../types";

const DiffRightEditor: React.FC<{
  filePath: string;
  initialValue: string;
  onChange: (next: string) => void;
  onSave: (content: string) => void;
}> = ({ filePath, initialValue, onChange, onSave }) => {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const themeComp = useRef(new Compartment()).current;
  const wrapComp = useRef(new Compartment()).current;
  const tabComp = useRef(new Compartment()).current;
  const onChangeRef = useRef(onChange);
  const onSaveRef = useRef(onSave);
  onChangeRef.current = onChange;
  onSaveRef.current = onSave;
  const palette = useThemeStore((s) => s.activeTheme?.palette ?? null);
  const prefs = usePrefsStore((s) => s.prefs);

  useEffect(() => {
    if (!hostRef.current) return;
    const state = EditorState.create({
      doc: initialValue,
      extensions: [
        lineNumbers(),
        highlightActiveLine(),
        highlightActiveLineGutter(),
        drawSelection(),
        history(),
        bracketMatching(),
        languageExtensionFor(baseName(filePath)),
        tabComp.of(indentUnit.of(" ".repeat(prefs.tabWidth))),
        wrapComp.of(prefs.wordWrap ? EditorView.lineWrapping : []),
        themeComp.of(palette ? buildWincCmTheme(palette) : []),
        keymap.of([
          {
            key: "Mod-s",
            run: (view) => {
              onSaveRef.current(view.state.doc.toString());
              return true;
            },
          },
          indentWithTab,
          ...defaultKeymap,
          ...historyKeymap,
        ]),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            onChangeRef.current(update.state.doc.toString());
          }
        }),
      ],
    });
    const view = new EditorView({ state, parent: hostRef.current });
    viewRef.current = view;
    view.focus();
    return () => {
      view.destroy();
      viewRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filePath]);

  useEffect(() => {
    if (viewRef.current && palette) {
      viewRef.current.dispatch({
        effects: themeComp.reconfigure(buildWincCmTheme(palette)),
      });
    }
  }, [palette, themeComp]);

  useEffect(() => {
    if (!viewRef.current) return;
    viewRef.current.dispatch({
      effects: [
        wrapComp.reconfigure(prefs.wordWrap ? EditorView.lineWrapping : []),
        tabComp.reconfigure(indentUnit.of(" ".repeat(prefs.tabWidth))),
      ],
    });
  }, [prefs.wordWrap, prefs.tabWidth, wrapComp, tabComp]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const cur = view.state.doc.toString();
    if (cur !== initialValue) {
      view.dispatch({ changes: { from: 0, to: cur.length, insert: initialValue } });
    }
  }, [initialValue]);

  return (
    <div
      ref={hostRef}
      data-diff-cm="true"
      className="editor-cm-wrap"
      style={{ flex: 1, minWidth: 0, minHeight: 0, height: "100%" }}
    />
  );
};

interface DiffRowPair {
  leftNo?: number;
  leftText: string;
  leftKind?: "deleted" | "modified";
  leftHighlights?: [number, number][];
  rightNo?: number;
  rightText: string;
  rightKind?: "added" | "modified";
  rightHighlights?: [number, number][];
}

function sliceLineHighlights(
  hunkRanges: [number, number][],
  lineStartChar: number,
  lineEndChar: number,
): [number, number][] {
  const out: [number, number][] = [];
  for (const [s, e] of hunkRanges) {
    const a = Math.max(s, lineStartChar);
    const b = Math.min(e, lineEndChar);
    if (b > a) out.push([a - lineStartChar, b - lineStartChar]);
  }
  return out;
}

function renderWithHighlights(
  text: string,
  kind: "added" | "deleted" | "modified" | undefined,
  ranges: [number, number][] | undefined,
): React.ReactNode {
  if (!kind || !ranges || ranges.length === 0) return text;
  const chars = [...text];
  const parts: React.ReactNode[] = [];
  let cursor = 0;
  for (let i = 0; i < ranges.length; i++) {
    const [s, e] = ranges[i];
    if (s > cursor) parts.push(chars.slice(cursor, s).join(""));
    parts.push(
      <span key={i} className={`diff-word-${kind}`}>
        {chars.slice(s, e).join("")}
      </span>,
    );
    cursor = e;
  }
  if (cursor < chars.length) parts.push(chars.slice(cursor).join(""));
  return parts;
}

function buildPairs(data: GitDiffResponse): DiffRowPair[] {
  const leftLines = data.leftContent ? data.leftContent.split("\n") : [];
  const rightLines = data.rightContent ? data.rightContent.split("\n") : [];
  const pairs: DiffRowPair[] = [];
  let li = 0;
  let ri = 0;

  for (const h of data.hunks as DiffHunkDto[]) {
    while (li < h.oldStart && ri < h.newStart) {
      pairs.push({
        leftNo: li + 1,
        leftText: leftLines[li] ?? "",
        rightNo: ri + 1,
        rightText: rightLines[ri] ?? "",
      });
      li++;
      ri++;
    }
    const oldLen = h.oldEnd - h.oldStart;
    const newLen = h.newEnd - h.newStart;
    const maxLen = Math.max(oldLen, newLen);
    let oldCharOffset = 0;
    let newCharOffset = 0;
    for (let k = 0; k < maxLen; k++) {
      const hasL = k < oldLen;
      const hasR = k < newLen;
      const lt = hasL ? leftLines[h.oldStart + k] ?? "" : "";
      const rt = hasR ? rightLines[h.newStart + k] ?? "" : "";
      const ltLen = [...lt].length;
      const rtLen = [...rt].length;
      const leftHighlights = hasL && h.oldInline.length > 0
        ? sliceLineHighlights(h.oldInline, oldCharOffset, oldCharOffset + ltLen)
        : undefined;
      const rightHighlights = hasR && h.newInline.length > 0
        ? sliceLineHighlights(h.newInline, newCharOffset, newCharOffset + rtLen)
        : undefined;
      if (hasL) oldCharOffset += ltLen + 1;
      if (hasR) newCharOffset += rtLen + 1;
      pairs.push({
        leftNo: hasL ? h.oldStart + k + 1 : undefined,
        leftText: lt,
        leftKind: hasL ? (h.kind === "modified" ? "modified" : "deleted") : undefined,
        leftHighlights,
        rightNo: hasR ? h.newStart + k + 1 : undefined,
        rightText: rt,
        rightKind: hasR ? (h.kind === "modified" ? "modified" : "added") : undefined,
        rightHighlights,
      });
    }
    li = h.oldEnd;
    ri = h.newEnd;
  }

  while (li < leftLines.length || ri < rightLines.length) {
    const hasL = li < leftLines.length;
    const hasR = ri < rightLines.length;
    pairs.push({
      leftNo: hasL ? li + 1 : undefined,
      leftText: hasL ? leftLines[li] : "",
      rightNo: hasR ? ri + 1 : undefined,
      rightText: hasR ? rightLines[ri] : "",
    });
    if (hasL) li++;
    if (hasR) ri++;
  }
  return pairs;
}

function resolveConflicts(content: string, mode: "ours" | "theirs" | "both"): string {
  const lines = content.split("\n");
  const out: string[] = [];
  let i = 0;
  while (i < lines.length) {
    if (lines[i].startsWith("<<<<<<<")) {
      const ours: string[] = [];
      const theirs: string[] = [];
      let section: "ours" | "theirs" = "ours";
      i++;
      while (i < lines.length && !lines[i].startsWith(">>>>>>>")) {
        if (lines[i].startsWith("=======")) {
          section = "theirs";
        } else if (section === "ours") {
          ours.push(lines[i]);
        } else {
          theirs.push(lines[i]);
        }
        i++;
      }
      if (mode === "ours") out.push(...ours);
      else if (mode === "theirs") out.push(...theirs);
      else out.push(...ours, ...theirs);
      i++;
    } else {
      out.push(lines[i]);
      i++;
    }
  }
  return out.join("\n");
}

export const DiffView: React.FC<{ spec: DiffSpec }> = ({ spec }) => {
  const hostId = useWorkspaceStore((s) => s.activeHostId);
  const activeRepo = useGitStore((s) => s.activeRepo);
  const toast = useWorkspaceStore((s) => s.toast);
  const [data, setData] = useState<GitDiffResponse | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [hunkIdx, setHunkIdx] = useState(0);
  const [pulseLine, setPulseLine] = useState<number | null>(null);
  const [editingRight, setEditingRight] = useState(false);
  const [rightDraft, setRightDraft] = useState("");
  const [savingRight, setSavingRight] = useState(false);
  const [reloadNonce, setReloadNonce] = useState(0);

  // Reset edit mode whenever switching between different diff specs/files
  useEffect(() => {
    setEditingRight(false);
  }, [spec.mode, spec.path, spec.left, spec.right]);

  useEffect(() => {
    if (spec.mode === "memory") {
      const leftContent = spec.leftContent ?? "";
      const rightContent = spec.rightContent ?? "";
      const lLines = leftContent.split("\n");
      const rLines = rightContent.split("\n");
      const hunks: DiffHunkDto[] = [];
      let added = 0;
      let removed = 0;
      const maxLen = Math.max(lLines.length, rLines.length);
      let i = 0;
      while (i < maxLen) {
        if (lLines[i] !== rLines[i]) {
          const start = i;
          while (i < maxLen && lLines[i] !== rLines[i]) i++;
          const oldEnd = Math.min(i, lLines.length);
          const newEnd = Math.min(i, rLines.length);
          hunks.push({
            oldStart: start,
            oldEnd,
            newStart: start,
            newEnd,
            kind: start >= lLines.length ? "added" : start >= rLines.length ? "deleted" : "modified",
            oldInline: [],
            newInline: [],
          });
          removed += Math.max(0, oldEnd - start);
          added += Math.max(0, newEnd - start);
        } else {
          i++;
        }
      }
      setData({
        leftTitle: spec.leftTitle ?? "剪贴板",
        rightTitle: spec.rightTitle ?? spec.path,
        leftContent,
        rightContent,
        leftBinary: false,
        rightBinary: false,
        hunks,
        added,
        removed,
        editableRight: false,
        path: spec.path,
      });
      setLoading(false);
      setError("");
      return;
    }
    if (!hostId) return;
    let cancelled = false;
    setLoading(true);
    setError("");
    const q = new URLSearchParams({
      host: hostId,
      mode: spec.mode,
      path: spec.path,
    });
    if (activeRepo) q.set("repo", activeRepo);
    if (spec.from) q.set("from", spec.from);
    if (spec.left) q.set("left", spec.left);
    if (spec.right) q.set("right", spec.right);
    api<GitDiffResponse>(`/api/git/diff?${q.toString()}`)
      .then((res) => {
        if (!cancelled) {
          setData(res);
          setRightDraft(res.rightContent);
          setLoading(false);
        }
      })
      .catch((e) => {
        if (!cancelled) {
          setError(apiMessage(e));
          setLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [hostId, activeRepo, spec.mode, spec.path, spec.from, spec.left, spec.right, spec.leftContent, spec.rightContent, spec.leftTitle, spec.rightTitle, reloadNonce]);

  if (loading) {
    return <div className="tree-empty" style={{ padding: 20 }}>正在计算差异…</div>;
  }
  if (error || !data) {
    return <div className="tree-empty" style={{ padding: 20, color: "var(--error)" }}>{error || "无法加载差异"}</div>;
  }
  if (data.leftBinary || data.rightBinary) {
    return <div className="tree-empty" style={{ padding: 20 }}>二进制文件，暂不支持文本并排差异</div>;
  }

  const pairs = buildPairs(data);
  const openDiffMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const sel = window.getSelection()?.toString() ?? "";
    useMenuStore.getState().show(e.clientX, e.clientY, [
      {
        label: "复制",
        shortcut: "Ctrl+C",
        disabled: !sel,
        onClick: () => void navigator.clipboard?.writeText(sel),
      },
      {
        label: "复制代码引用",
        onClick: () => {
          void navigator.clipboard?.writeText(spec.path);
          useWorkspaceStore.getState().toast(`已复制 ${spec.path}`, "ok");
        },
      },
      { separator: true },
      {
        label: "打开文件",
        onClick: () => void useEditorStore.getState().openFile(spec.path),
      },
      {
        label: "显示文件历史",
        onClick: () => {
          usePrefsStore.getState().update({ gitPanelOpen: true });
          void useGitStore.getState().openFileHistory(spec.path);
        },
      },
    ]);
  };

  const jumpHunk = (delta: number) => {
    if (!data || data.hunks.length === 0) return;
    const next = (hunkIdx + delta + data.hunks.length) % data.hunks.length;
    setHunkIdx(next);
    const target = data.hunks[next];
    setPulseLine(target.newStart);
    window.setTimeout(() => setPulseLine(null), 650);
    const el = document.querySelector(`[data-diff-line="${target.newStart}"]`);
    el?.scrollIntoView({ behavior: "smooth", block: "center" });
  };

  const saveRightContent = async (nextContent: string, okMsg: string) => {
    if (!hostId) return;
    setSavingRight(true);
    try {
      const readRes = await api<ReadResponse>(
        `/api/fs/read?host=${encodeURIComponent(hostId)}&path=${encodeURIComponent(spec.path)}`,
      );
      const version = readRes.kind === "text" ? readRes.version : null;
      const diskContent =
        readRes.kind === "text" && readRes.eol === "crlf"
          ? nextContent.replace(/\r?\n/g, "\r\n")
          : nextContent;
      await api<WriteResponse>("/api/fs/write", {
        method: "PUT",
        body: JSON.stringify({ host: hostId, path: spec.path, content: diskContent, version }),
      });
      toast(okMsg, "ok");
      setReloadNonce((n) => n + 1);
      void useGitStore.getState().refreshStatus(hostId);
      const openTab = useEditorStore.getState().tabs.find((t) => t.id === `file:${spec.path}`);
      if (openTab) void useEditorStore.getState().reloadTab(openTab.id);
    } catch (e) {
      toast(`保存失败：${apiMessage(e)}`, "error");
    } finally {
      setSavingRight(false);
    }
  };

  const revertHunk = (h: DiffHunkDto) => {
    const leftLines = data.leftContent ? data.leftContent.split("\n") : [];
    const rightLines = data.rightContent ? data.rightContent.split("\n") : [];
    const oldSlice = leftLines.slice(h.oldStart, h.oldEnd);
    const nextLines = [...rightLines];
    nextLines.splice(h.newStart, h.newEnd - h.newStart, ...oldSlice);
    void saveRightContent(nextLines.join("\n"), "已回滚此改动块");
  };

  const hasConflict = data.editableRight && data.rightContent.includes("<<<<<<<");
  const hunkByNewStart = new Map<number, DiffHunkDto>();
  for (const h of data.hunks) {
    hunkByNewStart.set(h.newStart + 1, h);
  }

  return (
    <div className="diff-view" onContextMenu={openDiffMenu}>
      <div className="diff-header">
        <span style={{ fontWeight: 500 }}>{spec.path}</span>
        <span style={{ color: "var(--text-dim)" }}>
          {data.leftTitle} → {data.rightTitle}
        </span>
        <span style={{ flex: 1 }} />
        {data.hunks.length > 0 && (
          <span style={{ display: "inline-flex", alignItems: "center", gap: 4 }}>
            <span style={{ fontSize: 11, color: "var(--text-dim)" }}>
              {hunkIdx + 1}/{data.hunks.length}
            </span>
            <button type="button" className="icon-btn" style={{ width: 22, height: 22 }} title="上一处改动" onClick={() => jumpHunk(-1)}>↑</button>
            <button type="button" className="icon-btn" style={{ width: 22, height: 22 }} title="下一处改动" onClick={() => jumpHunk(1)}>↓</button>
          </span>
        )}
        {data.editableRight && (
          <>
            <button
              type="button"
              className={`winc-btn${editingRight ? " primary" : ""}`}
              style={{ height: 22, padding: "0 8px", fontSize: 11 }}
              onClick={() => {
                if (!editingRight) setRightDraft(data.rightContent);
                setEditingRight(!editingRight);
              }}
            >
              {editingRight ? "完成编辑" : "编辑右侧"}
            </button>
            {editingRight && (
              <button
                type="button"
                className="winc-btn primary"
                style={{ height: 22, padding: "0 8px", fontSize: 11 }}
                disabled={savingRight}
                onClick={() => void saveRightContent(rightDraft, `已保存 ${spec.path}`)}
              >
                {savingRight ? "保存中…" : "保存"}
              </button>
            )}
          </>
        )}
        {spec.mode === "unstaged" && (
          <button
            type="button"
            className="winc-btn"
            style={{ height: 22, padding: "0 8px", fontSize: 11 }}
            onClick={() => {
              if (window.confirm(`确定放弃「${spec.path}」的全部未暂存改动吗？`)) {
                void useGitStore.getState().runAction("/api/git/discard", { paths: [spec.path] });
              }
            }}
          >
            回滚文件改动
          </button>
        )}
        <span className="git-stat" style={{ marginLeft: "auto" }}>
          <span style={{ color: "var(--text-muted)" }}>{data.hunks.length} 处改动</span>
          <span className="git-stat-add">+{data.added}</span>
          <span className="git-stat-del">−{data.removed}</span>
        </span>
      </div>

      {hasConflict && (
        <div
          style={{
            padding: "5px 12px",
            display: "flex",
            alignItems: "center",
            gap: 8,
            fontSize: 12,
            background: "color-mix(in srgb, var(--git-conflict) 14%, transparent)",
            borderBottom: "1px solid var(--separator)",
          }}
        >
          <span>检测到合并冲突标记</span>
          <button type="button" className="winc-btn" style={{ height: 22, padding: "0 8px", fontSize: 11 }} onClick={() => void saveRightContent(resolveConflicts(data.rightContent, "ours"), "已采用当前更改")}>
            采用当前
          </button>
          <button type="button" className="winc-btn" style={{ height: 22, padding: "0 8px", fontSize: 11 }} onClick={() => void saveRightContent(resolveConflicts(data.rightContent, "theirs"), "已采用传入更改")}>
            采用传入
          </button>
          <button type="button" className="winc-btn" style={{ height: 22, padding: "0 8px", fontSize: 11 }} onClick={() => void saveRightContent(resolveConflicts(data.rightContent, "both"), "已保留双方更改")}>
            两者保留
          </button>
        </div>
      )}

      {editingRight ? (
        <div style={{ flex: 1, minHeight: 0, display: "grid", gridTemplateColumns: "1fr 1fr", overflow: "hidden" }}>
          <pre
            style={{
              margin: 0,
              padding: "6px 12px",
              overflow: "auto",
              fontFamily: "var(--font-mono)",
              fontSize: "var(--code-font-size)",
              lineHeight: "var(--code-line-height)",
              background: "var(--group-bg)",
              borderRight: "1px solid var(--separator)",
              whiteSpace: "pre",
            }}
          >
            {data.leftContent}
          </pre>
          <DiffRightEditor
            filePath={spec.path}
            initialValue={rightDraft}
            onChange={setRightDraft}
            onSave={(content) => void saveRightContent(content, `已保存 ${spec.path}`)}
          />
        </div>
      ) : (
        <div className="diff-panes">
          <div className="diff-grid">
            {pairs.map((p, i) => {
              const isPulsing = p.rightNo !== undefined && pulseLine === p.rightNo - 1;
              const hunkAtLine =
                data.editableRight && (spec.mode === "unstaged" || spec.mode === "worktree") && p.rightNo !== undefined
                  ? hunkByNewStart.get(p.rightNo)
                  : undefined;
              return (
                <React.Fragment key={i}>
                  <div
                    data-diff-line={p.rightNo !== undefined ? p.rightNo - 1 : undefined}
                    className={`diff-row-cell${p.leftKind ? ` diff-cell-${p.leftKind}` : ""}${isPulsing ? " diff-pulse" : ""}`}
                  >
                    <span className="diff-gutter">{p.leftNo ?? ""}</span>
                    <span className="diff-code" title={p.leftText}>
                      {renderWithHighlights(p.leftText, p.leftKind, p.leftHighlights)}
                    </span>
                  </div>
                  <div className="diff-bridge">
                    {hunkAtLine ? (
                      <button
                        type="button"
                        className="diff-hunk-revert"
                        title="回滚此改动块"
                        onClick={() => revertHunk(hunkAtLine)}
                      >
                        ↩
                      </button>
                    ) : p.leftKind || p.rightKind ? (
                      "•"
                    ) : (
                      ""
                    )}
                  </div>
                  <div className={`diff-row-cell${p.rightKind ? ` diff-cell-${p.rightKind}` : ""}${isPulsing ? " diff-pulse" : ""}`}>
                    <span className="diff-gutter">{p.rightNo ?? ""}</span>
                    <span className="diff-code" title={p.rightText}>
                      {renderWithHighlights(p.rightText, p.rightKind, p.rightHighlights)}
                    </span>
                  </div>
                </React.Fragment>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
};
