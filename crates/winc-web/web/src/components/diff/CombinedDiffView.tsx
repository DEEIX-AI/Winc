import React, { useEffect, useState } from "react";
import { api, apiMessage } from "../../api/client";
import { useEditorStore } from "../../stores/editorStore";
import { useGitStore } from "../../stores/gitStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import type { GitDiffResponse } from "../../types";

export const CombinedDiffView: React.FC = () => {
  const hostId = useWorkspaceStore((s) => s.activeHostId);
  const activeRepo = useGitStore((s) => s.activeRepo);
  const openDiff = useEditorStore((s) => s.openDiff);
  const [files, setFiles] = useState<GitDiffResponse[]>([]);
  const [truncated, setTruncated] = useState(false);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState("");

  useEffect(() => {
    if (!hostId) return;
    let cancelled = false;
    setLoading(true);
    const q = new URLSearchParams({ host: hostId });
    if (activeRepo) q.set("repo", activeRepo);
    api<{ files: GitDiffResponse[]; truncated: boolean }>(`/api/git/combined-diff?${q.toString()}`)
      .then((res) => {
        if (!cancelled) {
          setFiles(res.files);
          setTruncated(res.truncated);
          setLoading(false);
        }
      })
      .catch((e) => {
        if (!cancelled) {
          setErr(apiMessage(e));
          setLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [hostId, activeRepo]);

  if (loading) return <div className="tree-empty" style={{ padding: 20 }}>正在汇总未提交的更改…</div>;
  if (err) return <div className="tree-empty" style={{ padding: 20, color: "var(--error)" }}>{err}</div>;
  if (files.length === 0) return <div className="tree-empty" style={{ padding: 20 }}>没有未提交的文本更改</div>;

  return (
    <div className="diff-view" style={{ overflowY: "auto" }}>
      <div className="diff-header">
        <span style={{ fontWeight: 500 }}>未提交的更改</span>
        <span style={{ color: "var(--text-dim)" }}>
          {files.length} 个文件{truncated ? "（已展示前 40 个）" : ""}
        </span>
      </div>
      <div style={{ flex: 1, minHeight: 0, padding: 12, display: "flex", flexDirection: "column", gap: 14, overflowY: "auto" }}>
        {files.map((f) => {
          const oldLines = f.leftContent.split("\n");
          const newLines = f.rightContent.split("\n");
          return (
            <div key={f.path} style={{ flex: "none", border: "1px solid var(--border)", borderRadius: 8, overflow: "hidden" }}>
              <div
                style={{
                  padding: "6px 12px",
                  background: "var(--group-bg)",
                  display: "flex",
                  alignItems: "center",
                  gap: 8,
                  fontSize: 12,
                  cursor: "pointer",
                }}
                onClick={() => openDiff({ mode: "unstaged", path: f.path, label: `${f.path}` })}
              >
                <span style={{ fontWeight: 500, fontFamily: "var(--font-mono)" }}>{f.path}</span>
                <span className="git-stat" style={{ marginLeft: "auto" }}>
                  <span className="git-stat-add">+{f.added}</span>
                  <span className="git-stat-del">−{f.removed}</span>
                </span>
              </div>
              <div style={{ fontFamily: "var(--font-mono)", fontSize: 12, lineHeight: 1.5, overflowX: "auto" }}>
                {f.hunks.slice(0, 8).map((h, hi) => (
                  <div key={hi}>
                    <div style={{ padding: "2px 10px", background: "var(--hover)", color: "var(--text-dim)", fontSize: 11 }}>
                      @@ -{h.oldStart + 1},{h.oldEnd - h.oldStart} +{h.newStart + 1},{h.newEnd - h.newStart} @@
                    </div>
                    {oldLines.slice(h.oldStart, h.oldEnd).map((line, li) => (
                      <div key={`o-${li}`} className="diff-cell-deleted" style={{ padding: "0 10px", whiteSpace: "pre" }}>
                        − {line}
                      </div>
                    ))}
                    {newLines.slice(h.newStart, h.newEnd).map((line, li) => (
                      <div key={`n-${li}`} className="diff-cell-added" style={{ padding: "0 10px", whiteSpace: "pre" }}>
                        + {line}
                      </div>
                    ))}
                  </div>
                ))}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
};
