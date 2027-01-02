import React, { useMemo, useState } from "react";
import { api, apiMessage, baseName, parentDir } from "../../api/client";
import {
  FileIcon,
  IconChevron,
  IconClose,
  IconHistory,
  IconList,
  IconRefresh,
  IconTree,
} from "../../icons/Icons";
import { useEditorStore } from "../../stores/editorStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { useMenuStore } from "../layout/ContextMenu";
import type { ReadResponse, SearchFileResult } from "../../types";
import { t } from "../../i18n/strings";

function renderHighlighted(preview: string, range: [number, number]): React.ReactNode {
  const bytes = new TextEncoder().encode(preview);
  const [start, end] = range;
  if (start < 0 || end <= start || end > bytes.length) return preview;
  const dec = new TextDecoder();
  return (
    <>
      {dec.decode(bytes.slice(0, start))}
      <mark>{dec.decode(bytes.slice(start, end))}</mark>
      {dec.decode(bytes.slice(end))}
    </>
  );
}

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function buildSearchRegex(query: string, cs: boolean, word: boolean, rx: boolean): RegExp | null {
  if (!query) return null;
  try {
    let source = rx ? query : escapeRegExp(query);
    if (word) source = `\\b(?:${source})\\b`;
    return new RegExp(source, cs ? "g" : "gi");
  } catch {
    return null;
  }
}

export const SearchView: React.FC<{
  queryText: string;
  setQueryText: (v: string) => void;
  caseSensitive: boolean;
  setCaseSensitive: (v: boolean) => void;
  wholeWord: boolean;
  setWholeWord: (v: boolean) => void;
  regex: boolean;
  setRegex: (v: boolean) => void;
  includeIgnored: boolean;
  setIncludeIgnored: (v: boolean) => void;
  include: string;
  setInclude: (v: string) => void;
  exclude: string;
  setExclude: (v: string) => void;
  running: boolean;
  results: SearchFileResult[];
  truncated: boolean;
  error: string;
  onStart: () => void;
  onCancel: () => void;
  onClear: () => void;
}> = (props) => {
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [replaceOpen, setReplaceOpen] = useState(false);
  const [replaceText, setReplaceText] = useState("");
  const [replacing, setReplacing] = useState(false);
  const [treeMode, setTreeMode] = useState(false);
  const [dismissed, setDismissed] = useState<Set<string>>(new Set());
  const [collapsedFiles, setCollapsedFiles] = useState<Set<string>>(new Set());

  const dark = useThemeStore((s) => s.activeTheme?.palette.dark ?? false);
  const { prefs, update: updatePrefs } = usePrefsStore();
  const openFile = useEditorStore((s) => s.openFile);
  const activeHostId = useWorkspaceStore((s) => s.activeHostId);
  const toast = useWorkspaceStore((s) => s.toast);
  const showMenu = useMenuStore((s) => s.show);

  const visibleResults = useMemo(
    () => props.results.filter((r) => !dismissed.has(r.file)),
    [props.results, dismissed],
  );
  const totalMatches = visibleResults.reduce((acc, r) => acc + r.matches.length, 0);

  const rememberAndStart = () => {
    const q = props.queryText.trim();
    if (q) {
      const next = [q, ...prefs.searchHistory.filter((h) => h !== q)].slice(0, 15);
      updatePrefs({ searchHistory: next });
    }
    setDismissed(new Set());
    props.onStart();
  };

  const toggleFile = (file: string) => {
    const next = new Set(collapsedFiles);
    if (next.has(file)) next.delete(file);
    else next.add(file);
    setCollapsedFiles(next);
  };

  const revealInTree = (file: string) => {
    usePrefsStore.getState().update({ sidebarOpen: true });
    useWorkspaceStore.getState().setActiveView("files");
    const parts = file.split("/");
    const next = new Set(useWorkspaceStore.getState().expandedDirs);
    let acc = "";
    for (let i = 0; i < parts.length - 1; i++) {
      acc = acc ? `${acc}/${parts[i]}` : parts[i];
      next.add(acc);
    }
    useWorkspaceStore.setState({ expandedDirs: next, selectedTreePath: file, selectedTreeKind: "file" });
    void Promise.all([...next].map((d) => useWorkspaceStore.getState().loadDir(d, false).catch(() => [])));
  };

  const replaceInFiles = async (targets: SearchFileResult[]) => {
    if (!activeHostId || targets.length === 0) return;
    const re = buildSearchRegex(props.queryText, props.caseSensitive, props.wholeWord, props.regex);
    if (!re) {
      toast("无效的查找表达式", "error");
      return;
    }
    if (!window.confirm(`确定在 ${targets.length} 个文件中将「${props.queryText}」替换为「${replaceText}」吗？`)) {
      return;
    }
    setReplacing(true);
    let changedFiles = 0;
    let totalReplacements = 0;
    try {
      for (const fileRes of targets) {
        const read = await api<ReadResponse>(
          `/api/fs/read?host=${encodeURIComponent(activeHostId)}&path=${encodeURIComponent(fileRes.file)}`,
        );
        if (read.kind !== "text") continue;
        let count = 0;
        const nextContent = read.content.replace(re, () => {
          count += 1;
          return replaceText;
        });
        if (count > 0 && nextContent !== read.content) {
          await api("/api/fs/write", {
            method: "PUT",
            body: JSON.stringify({
              host: activeHostId,
              path: fileRes.file,
              content: nextContent,
              version: read.version,
            }),
          });
          changedFiles += 1;
          totalReplacements += count;
        }
      }
      toast(`已在 ${changedFiles} 个文件中完成 ${totalReplacements} 处替换`, "ok");
      props.onStart();
    } catch (e) {
      toast(`替换失败：${apiMessage(e)}`, "error");
    } finally {
      setReplacing(false);
    }
  };

  const groupedByDir = useMemo(() => {
    if (!treeMode) return null;
    const map = new Map<string, SearchFileResult[]>();
    for (const r of visibleResults) {
      const d = parentDir(r.file) || "/";
      const arr = map.get(d) ?? [];
      arr.push(r);
      map.set(d, arr);
    }
    return [...map.entries()].sort((a, b) => a[0].localeCompare(b[0]));
  }, [treeMode, visibleResults]);

  const openHistoryMenu = (e: React.MouseEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    const list = prefs.searchHistory;
    showMenu(r.left, r.bottom + 4, list.length > 0
      ? list.map((h) => ({
          label: h,
          onClick: () => {
            props.setQueryText(h);
            window.setTimeout(() => props.onStart(), 20);
          },
        }))
      : [{ label: "暂无搜索历史", disabled: true, onClick: () => {} }]);
  };

  const renderFileItem = (fileRes: SearchFileResult) => {
    const collapsed = collapsedFiles.has(fileRes.file);
    return (
      <div key={fileRes.file}>
        <div
          className="search-file-row"
          onClick={() => toggleFile(fileRes.file)}
          onContextMenu={(e) => {
            e.preventDefault();
            e.stopPropagation();
            showMenu(e.clientX, e.clientY, [
              { label: "打开", onClick: () => void openFile(fileRes.file) },
              ...(replaceOpen
                ? [
                    {
                      label: "替换此文件匹配",
                      onClick: () => void replaceInFiles([fileRes]),
                    },
                  ]
                : []),
              {
                label: "从结果中移除",
                onClick: () => setDismissed((s) => new Set(s).add(fileRes.file)),
              },
              { separator: true },
              { label: "复制相对路径", onClick: () => void navigator.clipboard?.writeText(fileRes.file) },
              { label: "复制文件名", onClick: () => void navigator.clipboard?.writeText(baseName(fileRes.file)) },
              { separator: true },
              { label: "在文件树中显示", onClick: () => revealInTree(fileRes.file) },
            ]);
          }}
        >
          <IconChevron size={11} dir={collapsed ? "right" : "down"} />
          <FileIcon name={baseName(fileRes.file)} dark={dark} size={13} />
          <span className="search-file-name">{baseName(fileRes.file)}</span>
          {!treeMode && <span className="search-file-dir">{parentDir(fileRes.file)}</span>}
          <span className="count-pill">{fileRes.matches.length}</span>
        </div>
        {!collapsed &&
          fileRes.matches.map((m, idx) => (
            <div
              key={`${fileRes.file}-${m.line}-${idx}`}
              className="search-match-row"
              onClick={() => void openFile(fileRes.file, m.line, m.cols[0])}
              onContextMenu={(e) => {
                e.preventDefault();
                e.stopPropagation();
                showMenu(e.clientX, e.clientY, [
                  { label: "打开", onClick: () => void openFile(fileRes.file, m.line, m.cols[0]) },
                  { separator: true },
                  { label: "复制", onClick: () => void navigator.clipboard?.writeText(m.preview) },
                  { label: "复制相对路径", onClick: () => void navigator.clipboard?.writeText(fileRes.file) },
                  { separator: true },
                  { label: "在文件树中显示", onClick: () => revealInTree(fileRes.file) },
                ]);
              }}
              title={`${fileRes.file}:${m.line + 1}`}
            >
              <span style={{ flex: 1, minWidth: 0, overflow: "hidden", textOverflow: "ellipsis" }}>
                {renderHighlighted(m.preview, m.highlight)}
              </span>
              <span style={{ color: "var(--text-dim)", fontSize: 10.5, flex: "none" }}>
                {m.line + 1}
              </span>
            </div>
          ))}
      </div>
    );
  };

  return (
    <div className="search-view">
      <div className="search-field-wrap">
        <button
          type="button"
          className="icon-btn"
          style={{ width: 20, height: 20 }}
          onClick={() => setReplaceOpen(!replaceOpen)}
          title="展开/收起替换"
        >
          <IconChevron size={11} dir={replaceOpen ? "down" : "right"} />
        </button>
        <input
          placeholder={t(prefs.locale, "search") + "…"}
          value={props.queryText}
          onChange={(e) => props.setQueryText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") rememberAndStart();
          }}
        />
        <button
          type="button"
          className={`search-opt-btn${props.caseSensitive ? " active" : ""}`}
          title="区分大小写"
          onClick={() => props.setCaseSensitive(!props.caseSensitive)}
        >
          Aa
        </button>
        <button
          type="button"
          className={`search-opt-btn${props.wholeWord ? " active" : ""}`}
          title="全字匹配"
          onClick={() => props.setWholeWord(!props.wholeWord)}
        >
          ab
        </button>
        <button
          type="button"
          className={`search-opt-btn${props.regex ? " active" : ""}`}
          title="正则表达式"
          onClick={() => props.setRegex(!props.regex)}
        >
          .*
        </button>
        <button
          type="button"
          className="icon-btn"
          style={{ width: 20, height: 20 }}
          title="搜索历史"
          onClick={openHistoryMenu}
        >
          <IconHistory size={11.5} />
        </button>
      </div>

      {replaceOpen && (
        <div className="search-field-wrap">
          <input
            placeholder="替换为…"
            value={replaceText}
            onChange={(e) => setReplaceText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void replaceInFiles(visibleResults);
            }}
          />
          <button
            type="button"
            className="search-opt-btn"
            style={{ padding: "0 6px" }}
            disabled={replacing || visibleResults.length === 0}
            title="全部替换"
            onClick={() => void replaceInFiles(visibleResults)}
          >
            {replacing ? "…" : "全部替换"}
          </button>
        </div>
      )}

      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", padding: "0 2px" }}>
        <button
          type="button"
          className="search-opt-btn"
          style={{ fontSize: 10.5, fontWeight: 400 }}
          onClick={() => setDetailsOpen(!detailsOpen)}
        >
          {detailsOpen ? "收起过滤" : "包含/排除…"}
        </button>
        <span style={{ display: "inline-flex", gap: 2 }}>
          <button
            type="button"
            className={`icon-btn${treeMode ? " active" : ""}`}
            style={{ width: 20, height: 20 }}
            title={treeMode ? "列表显示" : "按目录分组"}
            onClick={() => setTreeMode(!treeMode)}
          >
            {treeMode ? <IconList size={12} /> : <IconTree size={12} />}
          </button>
          <button
            type="button"
            className="icon-btn"
            style={{ width: 20, height: 20 }}
            title="清空结果"
            onClick={() => {
              setDismissed(new Set());
              props.onClear();
            }}
          >
            <IconClose size={11.5} />
          </button>
        </span>
      </div>

      {detailsOpen && (
        <>
          <input
            className="winc-input"
            placeholder="包含（如 src, *.ts）"
            value={props.include}
            onChange={(e) => props.setInclude(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Enter") rememberAndStart(); }}
          />
          <div className="search-field-wrap">
            <input
              placeholder="排除（如 **/*.min.js）"
              value={props.exclude}
              onChange={(e) => props.setExclude(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Enter") rememberAndStart(); }}
            />
            <button
              type="button"
              className={`search-opt-btn${props.includeIgnored ? " active" : ""}`}
              title="包含被忽略文件"
              onClick={() => props.setIncludeIgnored(!props.includeIgnored)}
            >
              .*!
            </button>
          </div>
        </>
      )}

      <div className="search-summary">
        <span>
          {props.error
            ? props.error
            : props.running
              ? `正在搜索… ${totalMatches} 处`
              : visibleResults.length > 0
                ? `${visibleResults.length} 个文件 · ${totalMatches}${props.truncated ? "+" : ""} 处匹配`
                : activeHostId
                  ? "按 Enter 开始搜索"
                  : "未连接主机"}
        </span>
        <span style={{ display: "inline-flex", gap: 2 }}>
          {props.running ? (
            <button type="button" className="icon-btn" title="取消" onClick={props.onCancel}>
              <IconClose size={12} />
            </button>
          ) : (
            <button type="button" className="icon-btn" title={t(prefs.locale, "refresh")} onClick={rememberAndStart}>
              <IconRefresh size={12} />
            </button>
          )}
        </span>
      </div>

      <div className="search-results-scroll">
        {treeMode && groupedByDir
          ? groupedByDir.map(([dir, list]) => (
              <div key={dir}>
                <div style={{ padding: "4px 12px 2px", fontSize: 11, color: "var(--text-dim)" }}>
                  {dir}
                </div>
                {list.map(renderFileItem)}
              </div>
            ))
          : visibleResults.map(renderFileItem)}
      </div>
    </div>
  );
};
