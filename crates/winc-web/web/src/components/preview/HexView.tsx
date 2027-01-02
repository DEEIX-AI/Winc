import React, { useEffect, useState } from "react";
import { withBase } from "../../api/client";
import { useWorkspaceStore } from "../../stores/workspaceStore";

export const HexView: React.FC<{ path: string; name: string }> = ({ path, name }) => {
  const hostId = useWorkspaceStore((s) => s.activeHostId) ?? "local";
  const toast = useWorkspaceStore((s) => s.toast);
  const [bytes, setBytes] = useState<Uint8Array | null>(null);
  const [err, setErr] = useState("");
  const [offsetInput, setOffsetInput] = useState("");
  const [selectedByte, setSelectedByte] = useState<number | null>(null);

  useEffect(() => {
    let cancelled = false;
    setErr("");
    setBytes(null);
    fetch(withBase(`/api/fs/raw?host=${encodeURIComponent(hostId)}&path=${encodeURIComponent(path)}`))
      .then(async (r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        const buf = await r.arrayBuffer();
        if (!cancelled) setBytes(new Uint8Array(buf.slice(0, 256 * 1024)));
      })
      .catch((e) => {
        if (!cancelled) setErr(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [hostId, path]);

  if (err) return <div className="tree-empty" style={{ padding: 20, color: "var(--error)" }}>{err}</div>;
  if (!bytes) return <div className="tree-empty" style={{ padding: 20 }}>正在读取字节流…</div>;

  const rowCount = Math.ceil(bytes.length / 16);
  const shownRows = Math.min(rowCount, 4096);

  const jumpOffset = () => {
    const raw = offsetInput.trim().replace(/^0x/i, "");
    const val = parseInt(raw, 16);
    if (!Number.isFinite(val) || val < 0 || val >= bytes.length) {
      toast("偏移超出范围", "error");
      return;
    }
    setSelectedByte(val);
    const rowEl = document.querySelector(`[data-hex-row="${Math.floor(val / 16)}"]`);
    rowEl?.scrollIntoView({ behavior: "smooth", block: "center" });
  };

  return (
    <div className="hex-view">
      <div className="diff-header">
        <span style={{ fontWeight: 500 }}>{name}</span>
        <span style={{ color: "var(--text-dim)" }}>
          十六进制视图 · {bytes.length.toLocaleString()} 字节{bytes.length >= 256 * 1024 ? "（已截断前 256 KiB）" : ""}
        </span>
        <span style={{ flex: 1 }} />
        <input
          className="winc-input"
          style={{ width: 110, height: 22, fontFamily: "var(--font-mono)" }}
          placeholder="0x0000…"
          value={offsetInput}
          onChange={(e) => setOffsetInput(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter") jumpOffset(); }}
        />
        <button type="button" className="winc-btn" style={{ height: 22, padding: "0 8px" }} onClick={jumpOffset}>
          跳转
        </button>
      </div>
      <div className="hex-scroll">
        {Array.from({ length: shownRows }).map((_, r) => {
          const base = r * 16;
          const slice = bytes.subarray(base, Math.min(base + 16, bytes.length));
          const hexParts: React.ReactNode[] = [];
          let ascii = "";
          for (let i = 0; i < 16; i++) {
            const idx = base + i;
            if (i < slice.length) {
              const b = slice[i];
              hexParts.push(
                <span
                  key={i}
                  className={`hex-byte${i === 7 ? " mid-gap" : ""}${selectedByte === idx ? " selected" : ""}`}
                  onClick={() => setSelectedByte(idx)}
                >
                  {b.toString(16).toUpperCase().padStart(2, "0")}
                </span>,
              );
              ascii += b >= 32 && b <= 126 ? String.fromCharCode(b) : ".";
            } else {
              hexParts.push(<span key={i} className={`hex-byte empty${i === 7 ? " mid-gap" : ""}`}>  </span>);
              ascii += " ";
            }
          }
          return (
            <div key={r} data-hex-row={r} className="hex-row">
              <span className="hex-offset">{base.toString(16).toUpperCase().padStart(8, "0")}</span>
              <span className="hex-bytes">{hexParts}</span>
              <span className="hex-ascii">{ascii}</span>
            </div>
          );
        })}
      </div>
    </div>
  );
};
