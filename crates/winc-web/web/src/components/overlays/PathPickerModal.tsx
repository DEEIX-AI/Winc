import React, { useState } from "react";
import { IconClose, IconFolder } from "../../icons/Icons";
import { useEditorStore } from "../../stores/editorStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";

export const PathPickerModal: React.FC<{
  mode: "folder" | "file";
  onClose: () => void;
}> = ({ mode, onClose }) => {
  const { activeHost, hosts, openHostPath } = useWorkspaceStore();
  const recentProjects = usePrefsStore((s) => s.prefs.recentProjects);
  const host = activeHost() ?? hosts[0];
  const [hostId, setHostId] = useState(host?.id ?? "local");
  const [path, setPath] = useState(mode === "folder" ? host?.rootReal ?? "" : "");
  const [submitting, setSubmitting] = useState(false);

  const submit = async () => {
    const trimmed = path.trim();
    if (!trimmed) return;
    setSubmitting(true);
    try {
      const resp = await openHostPath(trimmed, hostId);
      if (resp) {
        if (resp.file) void useEditorStore.getState().openFile(resp.file);
        onClose();
      }
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      className="modal-scrim"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="quick-modal" role="dialog" aria-label={mode === "folder" ? "打开目录" : "打开文件"}>
        <div className="quick-input-wrap">
          <IconFolder size={15} color="var(--text-muted)" />
          <span style={{ fontWeight: 500, fontSize: 13 }}>
            {mode === "folder" ? "打开服务器目录" : "打开服务器文件"}
          </span>
          <span style={{ flex: 1 }} />
          <button type="button" className="icon-btn" onClick={onClose}>
            <IconClose size={13} />
          </button>
        </div>

        <div style={{ padding: 14, display: "flex", flexDirection: "column", gap: 10 }}>
          {hosts.length > 1 && (
            <select
              className="winc-input"
              value={hostId}
              onChange={(e) => setHostId(e.target.value)}
            >
              {hosts.map((h) => (
                <option key={h.id} value={h.id}>
                  {h.label} ({h.id}) · {h.state}
                </option>
              ))}
            </select>
          )}
          <input
            autoFocus
            className="winc-input"
            style={{ height: 32, fontFamily: "var(--font-mono)" }}
            placeholder={mode === "folder" ? "/home/user/project 或 ~/code/..." : "/path/to/file.ts"}
            value={path}
            onChange={(e) => setPath(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") onClose();
              else if (e.key === "Enter") void submit();
            }}
          />
          <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
            <button type="button" className="winc-btn" onClick={onClose}>
              取消
            </button>
            <button type="button" className="winc-btn primary" disabled={submitting} onClick={() => void submit()}>
              打开
            </button>
          </div>

          {recentProjects.length > 0 && (
            <div style={{ borderTop: "1px solid var(--separator)", paddingTop: 8 }}>
              <div style={{ fontSize: 11, color: "var(--text-dim)", marginBottom: 4 }}>最近打开</div>
              {recentProjects.slice(0, 6).map((r) => (
                <button
                  key={`${r.hostId}:${r.path}`}
                  type="button"
                  className="quick-row"
                  style={{ width: "100%" }}
                  onClick={() => {
                    onClose();
                    void openHostPath(r.path, r.hostId);
                  }}
                >
                  <IconFolder size={13} color="var(--text-muted)" />
                  <span>{r.name}</span>
                  <span className="quick-row-dir">{r.path}</span>
                </button>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
