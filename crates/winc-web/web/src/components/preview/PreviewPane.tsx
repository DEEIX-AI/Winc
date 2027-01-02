import React, { useEffect, useMemo, useState } from "react";
import { marked } from "marked";
import DOMPurify from "dompurify";
import katex from "katex";
import "katex/dist/katex.min.css";
import { api, apiMessage, withBase } from "../../api/client";
import { IconPin } from "../../icons/Icons";
import { isPreviewable, useEditorStore, type EditorTab } from "../../stores/editorStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import type { TablePreviewResponse } from "../../types";

function renderMarkdownWithKatex(src: string): string {
  // Mask fenced and inline code spans so `$` inside code isn't parsed as LaTeX math
  const placeholders: string[] = [];
  const mask = (seg: string) => {
    const token = `@@WINC_CODE_${placeholders.length}@@`;
    placeholders.push(seg);
    return token;
  };
  const masked = src
    .replace(/```[\s\S]*?```/g, mask)
    .replace(/`[^`\n]+`/g, mask);
  const withMath = masked
    .replace(/\$\$([\s\S]+?)\$\$/g, (_m, expr) => {
      try {
        return `<div class="katex-block">${katex.renderToString(expr.trim(), { displayMode: true, throwOnError: false })}</div>`;
      } catch {
        return expr;
      }
    })
    .replace(/(^|[^\\$])\$([^$\n]+?)\$/g, (_m, pre, expr) => {
      try {
        return `${pre}${katex.renderToString(expr.trim(), { displayMode: false, throwOnError: false })}`;
      } catch {
        return `${pre}$${expr}$`;
      }
    })
    .replace(/@@WINC_CODE_(\d+)@@/g, (_m, i) => placeholders[Number(i)] ?? "");
  const html = marked.parse(withMath, { async: false }) as string;
  return DOMPurify.sanitize(html);
}

const ImagePreview: React.FC<{ url: string; name: string }> = ({ url, name }) => {
  const [scale, setScale] = useState(1);
  return (
    <div
      className="preview-image-wrap"
      onWheel={(e) => {
        if (e.ctrlKey || e.metaKey) {
          e.preventDefault();
          setScale((s) => Math.max(0.1, Math.min(8, s * (e.deltaY < 0 ? 1.15 : 0.87))));
        }
      }}
      onDoubleClick={() => setScale(1)}
      title="Ctrl+滚轮缩放，双击重置"
    >
      <img
        src={url}
        alt={name}
        style={{
          maxWidth: scale === 1 ? "92%" : "none",
          maxHeight: scale === 1 ? "92%" : "none",
          transform: scale === 1 ? undefined : `scale(${scale})`,
          transition: "transform 80ms ease",
        }}
      />
    </div>
  );
};

const TablePreview: React.FC<{ hostId: string; path: string }> = ({ hostId, path }) => {
  const [data, setData] = useState<TablePreviewResponse | null>(null);
  const [sheetIdx, setSheetIdx] = useState(0);
  const [err, setErr] = useState("");

  useEffect(() => {
    setErr("");
    api<TablePreviewResponse>(
      `/api/preview/table?host=${encodeURIComponent(hostId)}&path=${encodeURIComponent(path)}&sheet=${sheetIdx}`,
    )
      .then(setData)
      .catch((e) => setErr(apiMessage(e)));
  }, [hostId, path, sheetIdx]);

  if (err) return <div className="tree-empty" style={{ padding: 20, color: "var(--error)" }}>{err}</div>;
  if (!data) return <div className="tree-empty" style={{ padding: 20 }}>正在解析表格…</div>;

  return (
    <div style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      {data.sheets.length > 1 && (
        <div style={{ display: "flex", gap: 4, padding: "6px 10px", borderBottom: "1px solid var(--separator)" }}>
          {data.sheets.map((s, i) => (
            <button
              key={s}
              type="button"
              className={`git-filter-pill${i === data.activeSheet ? " active" : ""}`}
              onClick={() => setSheetIdx(i)}
            >
              {s}
            </button>
          ))}
        </div>
      )}
      <div className="preview-table-wrap">
        <table className="preview-table">
          <thead>
            <tr>
              <th style={{ width: 40, color: "var(--text-dim)" }}>#</th>
              {data.headers.map((h, i) => (
                <th key={i}>{h}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {data.rows.map((row, ri) => (
              <tr key={ri}>
                <td style={{ color: "var(--text-dim)" }}>{ri + 1}</td>
                {data.headers.map((_h, ci) => (
                  <td key={ci}>{row[ci] ?? ""}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
};

const DocPreview: React.FC<{ hostId: string; path: string }> = ({ hostId, path }) => {
  const [md, setMd] = useState<string | null>(null);
  const [err, setErr] = useState("");
  useEffect(() => {
    api<{ markdown: string }>(
      `/api/preview/doc?host=${encodeURIComponent(hostId)}&path=${encodeURIComponent(path)}`,
    )
      .then((res) => setMd(res.markdown))
      .catch((e) => setErr(apiMessage(e)));
  }, [hostId, path]);

  if (err) return <div className="tree-empty" style={{ padding: 20, color: "var(--error)" }}>{err}</div>;
  if (md === null) return <div className="tree-empty" style={{ padding: 20 }}>正在转换文档…</div>;
  return (
    <div
      className="preview-md"
      dangerouslySetInnerHTML={{ __html: renderMarkdownWithKatex(md) }}
    />
  );
};

function toggleMarkdownTask(src: string, targetIdx: number): string | null {
  const lines = src.split("\n");
  let inFence = false;
  let seen = 0;
  for (let i = 0; i < lines.length; i++) {
    if (/^\s*```/.test(lines[i])) {
      inFence = !inFence;
      continue;
    }
    if (inFence) continue;
    const m = lines[i].match(/^(\s*(?:[-*+]|\d+\.)\s+\[)([ xX])(\]\s+.*)$/);
    if (m) {
      if (seen === targetIdx) {
        const nextMark = m[2] === " " ? "x" : " ";
        lines[i] = `${m[1]}${nextMark}${m[3]}`;
        return lines.join("\n");
      }
      seen++;
    }
  }
  return null;
}

const MarkdownPreview: React.FC<{ content: string; tabId?: string }> = ({ content, tabId }) => {
  const [tocPinned, setTocPinned] = useState(false);
  const [tocHovered, setTocHovered] = useState(false);
  const containerRef = React.useRef<HTMLDivElement>(null);
  const mdBodyRef = React.useRef<HTMLDivElement>(null);
  const updateContent = useEditorStore((s) => s.updateContent);
  const toast = useWorkspaceStore((s) => s.toast);

  const headings = useMemo(() => {
    const out: { level: number; text: string; id: string }[] = [];
    const lines = content.split("\n");
    let inFence = false;
    lines.forEach((line, idx) => {
      if (/^```/.test(line.trim())) {
        inFence = !inFence;
        return;
      }
      if (inFence) return;
      const m = line.match(/^(#{1,4})\s+(.+?)\s*#*$/);
      if (m) out.push({ level: m[1].length, text: m[2], id: `md-h-${idx}` });
    });
    return out;
  }, [content]);

  const html = useMemo(() => {
    let hIdx = 0;
    const raw = renderMarkdownWithKatex(content);
    return raw.replace(/<h([1-4])>/g, (_m, lvl) => {
      const id = headings[hIdx++]?.id ?? `md-h-auto-${hIdx}`;
      return `<h${lvl} id="${id}">`;
    });
  }, [content, headings]);

  // Enhance rendered markdown: enable clickable task checkboxes + fenced code Copy buttons
  useEffect(() => {
    const body = mdBodyRef.current;
    if (!body) return;
    const checkboxes = body.querySelectorAll<HTMLInputElement>('input[type="checkbox"]');
    checkboxes.forEach((cb, idx) => {
      cb.disabled = !tabId;
      cb.dataset.taskIdx = String(idx);
      cb.style.cursor = tabId ? "pointer" : "default";
    });
    const pres = body.querySelectorAll("pre");
    pres.forEach((pre) => {
      if (pre.querySelector(".md-code-copy")) return;
      pre.style.position = "relative";
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "md-code-copy";
      btn.textContent = "复制";
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const code = pre.querySelector("code")?.textContent ?? pre.textContent ?? "";
        void navigator.clipboard?.writeText(code).then(() => {
          btn.textContent = "已复制";
          toast("已复制代码块", "ok");
          window.setTimeout(() => { btn.textContent = "复制"; }, 1200);
        });
      });
      pre.appendChild(btn);
    });
  }, [html, tabId, toast]);

  const handleMdClick = (e: React.MouseEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement | null;
    if (target && target.tagName === "INPUT" && (target as HTMLInputElement).type === "checkbox" && tabId) {
      const idx = parseInt(target.dataset.taskIdx ?? "-1", 10);
      if (idx >= 0) {
        const next = toggleMarkdownTask(content, idx);
        if (next !== null) updateContent(tabId, next);
      }
    }
  };

  const jumpTo = (id: string) => {
    const el = containerRef.current?.querySelector(`#${CSS.escape(id)}`);
    if (!el) return;
    el.scrollIntoView({ behavior: "smooth", block: "start" });
    el.classList.remove("diff-pulse");
    void (el as HTMLElement).offsetWidth;
    el.classList.add("diff-pulse");
  };

  const showToc = headings.length >= 2 && (tocPinned || tocHovered);

  return (
    <div style={{ display: "flex", height: "100%", width: "100%", position: "relative", minWidth: 0 }}>
      {tocPinned && headings.length >= 2 && (
        <aside className="md-toc-pinned">
          <div className="md-toc-head">
            <span>目录</span>
            <button
              type="button"
              className="icon-btn active"
              style={{ width: 20, height: 20 }}
              title="取消钉住"
              onClick={() => setTocPinned(false)}
            >
              <IconPin size={11.5} />
            </button>
          </div>
          {headings.map((h) => (
            <button
              key={h.id}
              type="button"
              className="md-toc-item"
              style={{ paddingLeft: 8 + (h.level - 1) * 10 }}
              onClick={() => jumpTo(h.id)}
            >
              {h.text}
            </button>
          ))}
        </aside>
      )}
      <div className="preview-pane" ref={containerRef}>
        {!tocPinned && headings.length >= 2 && (
          <div
            className="md-toc-hover-zone"
            onMouseEnter={() => setTocHovered(true)}
            onMouseLeave={() => setTocHovered(false)}
          >
            <div className="md-toc-bars">
              {headings.slice(0, 14).map((h) => (
                <span key={h.id} style={{ width: h.level === 1 ? 16 : h.level === 2 ? 12 : 8 }} />
              ))}
            </div>
            {showToc && (
              <div className="md-toc-card">
                <div className="md-toc-head">
                  <span>目录</span>
                  <button
                    type="button"
                    className="icon-btn"
                    style={{ width: 20, height: 20 }}
                    title="钉住目录"
                    onClick={() => setTocPinned(true)}
                  >
                    <IconPin size={11.5} />
                  </button>
                </div>
                {headings.map((h) => (
                  <button
                    key={h.id}
                    type="button"
                    className="md-toc-item"
                    style={{ paddingLeft: 8 + (h.level - 1) * 10 }}
                    onClick={() => jumpTo(h.id)}
                  >
                    {h.text}
                  </button>
                ))}
              </div>
            )}
          </div>
        )}
        <div
          ref={mdBodyRef}
          className="preview-md"
          onClick={handleMdClick}
          dangerouslySetInnerHTML={{ __html: html }}
        />
      </div>
    </div>
  );
};

const PdfPreview: React.FC<{ url: string; name: string }> = ({ url, name }) => {
  const [zoom, setZoom] = useState("page-width");
  const src = `${url}#zoom=${zoom}`;
  return (
    <div style={{ display: "flex", flexDirection: "column", height: "100%", width: "100%" }}>
      <div className="diff-header">
        <span style={{ fontWeight: 500 }}>{name}</span>
        <span style={{ flex: 1 }} />
        <select
          className="winc-input"
          style={{ height: 22 }}
          value={zoom}
          onChange={(e) => setZoom(e.target.value)}
        >
          <option value="page-width">适合宽度</option>
          <option value="page-fit">适合整页</option>
          <option value="100">100%</option>
          <option value="125">125%</option>
          <option value="150">150%</option>
        </select>
        <a className="winc-btn" style={{ height: 22, padding: "0 8px", textDecoration: "none", display: "inline-flex", alignItems: "center" }} href={url} download={name}>
          下载
        </a>
        <a className="winc-btn" style={{ height: 22, padding: "0 8px", textDecoration: "none", display: "inline-flex", alignItems: "center" }} href={url} target="_blank" rel="noopener">
          新标签页打开
        </a>
      </div>
      <iframe key={zoom} src={src} title={name} style={{ flex: 1, width: "100%", border: "none" }} />
    </div>
  );
};

export const PreviewPane: React.FC<{ tab: EditorTab }> = ({ tab }) => {
  const hostId = useWorkspaceStore((s) => s.activeHostId) ?? "";
  const kind = isPreviewable(tab.name);
  const rawUrl = withBase(`/api/fs/raw?host=${encodeURIComponent(hostId)}&path=${encodeURIComponent(tab.path)}`);

  if (kind === "markdown") {
    return <MarkdownPreview content={tab.content} tabId={tab.id} />;
  }
  if (kind === "image") {
    return (
      <div className="preview-pane">
        <ImagePreview url={rawUrl} name={tab.name} />
      </div>
    );
  }
  if (kind === "table") {
    return (
      <div className="preview-pane">
        <TablePreview hostId={hostId} path={tab.path} />
      </div>
    );
  }
  if (kind === "doc") {
    return (
      <div className="preview-pane">
        <DocPreview hostId={hostId} path={tab.path} />
      </div>
    );
  }
  if (kind === "pdf") {
    return (
      <div className="preview-pane" style={{ overflow: "hidden" }}>
        <PdfPreview url={rawUrl} name={tab.name} />
      </div>
    );
  }
  return <div className="tree-empty" style={{ padding: 20 }}>暂不支持预览该文件格式</div>;
};
