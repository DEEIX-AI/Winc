import React, { useEffect, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import "@xterm/xterm/css/xterm.css";
import { api, apiMessage, wsBaseUrl } from "../../api/client";
import {
  IconChevron,
  IconClose,
  IconExpand,
  IconMore,
  IconPlus,
  IconShrink,
  IconSplit,
  IconTerminal,
  IconWarn,
} from "../../icons/Icons";
import { useEditorStore } from "../../stores/editorStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useTerminalStore } from "../../stores/terminalStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import type { Palette, TerminalCreateResponse } from "../../types";
import { useMenuStore } from "../layout/ContextMenu";
import { t } from "../../i18n/strings";

function buildXtermTheme(palette: Palette | null, forceDark: boolean | null) {
  const dark = forceDark !== null ? forceDark : palette?.dark ?? false;
  if (palette && (forceDark === null || forceDark === palette.dark)) {
    const a = palette.ansi;
    return {
      background: palette.terminalBg,
      foreground: palette.terminalFg,
      cursor: palette.terminalCursor,
      cursorAccent: palette.terminalCursorText,
      selectionBackground: palette.terminalSelection,
      black: a[0], red: a[1], green: a[2], yellow: a[3],
      blue: a[4], magenta: a[5], cyan: a[6], white: a[7],
      brightBlack: a[8], brightRed: a[9], brightGreen: a[10], brightYellow: a[11],
      brightBlue: a[12], brightMagenta: a[13], brightCyan: a[14], brightWhite: a[15],
    };
  }
  return dark
    ? { background: "#1b1e24", foreground: "#d4d8df", cursor: "#ffffff", selectionBackground: "#2c4468" }
    : { background: "#fbfbfc", foreground: "#24272e", cursor: "#000000", selectionBackground: "#c9dcfa" };
}

interface CommandBlock {
  id: number;
  command: string;
  startedAt: number;
  durationMs?: number;
  exitCode?: number;
  done: boolean;
}

const SingleTerminal: React.FC<{ id: string; hostId: string; visible: boolean; shell?: string }> = ({
  id,
  hostId,
  visible,
  shell,
}) => {
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const palette = useThemeStore((s) => s.activeTheme?.palette ?? null);
  const prefs = usePrefsStore((s) => s.prefs);
  const updateTitle = useTerminalStore((s) => s.updateTitle);
  const pendingCommand = useTerminalStore((s) => s.pendingCommand);
  const consumePendingCommand = useTerminalStore((s) => s.consumePendingCommand);
  const showMenu = useMenuStore((s) => s.show);
  const activeHost = useWorkspaceStore((s) => s.activeHost());
  const [findOpen, setFindOpen] = useState(false);
  const [findText, setFindText] = useState("");
  const [blocks, setBlocks] = useState<CommandBlock[]>([]);
  const blockSeqRef = useRef(0);
  const lineBufRef = useRef("");
  const idleTimerRef = useRef<number | null>(null);
  const oscActiveRef = useRef(false);

  useEffect(() => {
    if (!hostRef.current) return;
    let disposed = false;
    let ws: WebSocket | null = null;

    const term = new Terminal({
      cursorBlink: true,
      fontSize: prefs.terminalFontSize,
      lineHeight: prefs.terminalLineHeight,
      fontFamily: "var(--font-mono)",
      scrollback: 5000,
      theme: buildXtermTheme(palette, prefs.terminalFollowTheme ? null : prefs.terminalDark),
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(new WebLinksAddon());
    term.open(hostRef.current);
    termRef.current = term;
    fitRef.current = fit;

    term.onTitleChange((title) => {
      if (title.trim()) updateTitle(id, title.trim());
    });

    // OSC 133 Shell Integration (A=prompt, B=command start, C=exec start, D;code=done)
    term.parser.registerOscHandler(133, (payload) => {
      oscActiveRef.current = true;
      const parts = payload.split(";");
      const marker = parts[0];
      if (marker === "C") {
        const cmd = lineBufRef.current.trim();
        lineBufRef.current = "";
        if (cmd) {
          const bid = ++blockSeqRef.current;
          setBlocks((prev) => [...prev.slice(-11), { id: bid, command: cmd, startedAt: Date.now(), done: false }]);
        }
      } else if (marker === "D") {
        const code = parts[1] !== undefined ? parseInt(parts[1], 10) : 0;
        setBlocks((prev) => {
          if (prev.length === 0) return prev;
          const last = prev[prev.length - 1];
          if (last.done) return prev;
          return [
            ...prev.slice(0, -1),
            {
              ...last,
              done: true,
              exitCode: Number.isFinite(code) ? code : 0,
              durationMs: Date.now() - last.startedAt,
            },
          ];
        });
      }
      return true;
    });

    const resizeObs = new ResizeObserver(() => {
      if (disposed || !hostRef.current || hostRef.current.clientWidth === 0) return;
      try {
        fit.fit();
        if (ws && ws.readyState === WebSocket.OPEN) {
          ws.send(JSON.stringify({ type: "resize", cols: term.cols, rows: term.rows }));
        }
      } catch {
        // ignore resize race
      }
    });
    resizeObs.observe(hostRef.current);

    void (async () => {
      try {
        fit.fit();
        const created = await api<TerminalCreateResponse>("/api/terminal", {
          method: "POST",
          body: JSON.stringify({
            host: hostId,
            path: "",
            cols: term.cols || 80,
            rows: term.rows || 24,
            shell: shell && shell !== "default" ? shell : undefined,
          }),
        });
        if (disposed) return;
        ws = new WebSocket(`${wsBaseUrl()}/ws/terminal/${encodeURIComponent(created.id)}`);
        wsRef.current = ws;
        ws.binaryType = "arraybuffer";
        ws.onmessage = (event) => {
          if (typeof event.data === "string") {
            try {
              const msg = JSON.parse(event.data) as { type?: string; message?: string; code?: number };
              if (msg.type === "terminal.exit") {
                term.writeln(`\r\n[进程已退出${msg.code !== undefined ? ` (${msg.code})` : ""}]`);
              } else if (msg.type === "terminal.error") {
                term.writeln(`\r\n[终端错误: ${msg.message ?? ""}]`);
              }
            } catch {
              // ignore
            }
          } else {
            term.write(new Uint8Array(event.data as ArrayBuffer));
            if (!oscActiveRef.current) {
              if (idleTimerRef.current !== null) window.clearTimeout(idleTimerRef.current);
              idleTimerRef.current = window.setTimeout(() => {
                setBlocks((prev) => {
                  if (prev.length === 0) return prev;
                  const last = prev[prev.length - 1];
                  if (last.done) return prev;
                  return [...prev.slice(0, -1), { ...last, done: true, durationMs: Date.now() - last.startedAt }];
                });
              }, 1400);
            }
          }
        };
        term.onData((data) => {
          if (ws && ws.readyState === WebSocket.OPEN) {
            ws.send(new TextEncoder().encode(data));
          }
          for (const ch of data) {
            if (ch === "\r" || ch === "\n") {
              const cmd = lineBufRef.current.trim();
              if (!oscActiveRef.current && cmd) {
                const bid = ++blockSeqRef.current;
                setBlocks((prev) => [...prev.slice(-11), { id: bid, command: cmd, startedAt: Date.now(), done: false }]);
              }
              lineBufRef.current = "";
            } else if (ch === "\x7f" || ch === "\b") {
              lineBufRef.current = lineBufRef.current.slice(0, -1);
            } else if (ch === "\x03" || ch === "\x15") {
              lineBufRef.current = "";
            } else if (ch >= " " && ch <= "~") {
              lineBufRef.current += ch;
            }
          }
        });
        ws.onopen = () => {
          fit.fit();
          ws?.send(JSON.stringify({ type: "resize", cols: term.cols, rows: term.rows }));
          const queued = useTerminalStore.getState().consumePendingCommand(id);
          if (queued) {
            const bid = ++blockSeqRef.current;
            setBlocks((prev) => [...prev.slice(-11), { id: bid, command: queued, startedAt: Date.now(), done: false }]);
            ws?.send(new TextEncoder().encode(`${queued}\r`));
          }
        };
      } catch (e) {
        term.writeln(`无法启动终端：${apiMessage(e)}`);
      }
    })();

    return () => {
      disposed = true;
      if (idleTimerRef.current !== null) window.clearTimeout(idleTimerRef.current);
      resizeObs.disconnect();
      try { ws?.close(); } catch { /* ignore */ }
      if (wsRef.current === ws) wsRef.current = null;
      term.dispose();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, hostId]);

  // Execute queued Run-File commands once WS is open
  useEffect(() => {
    if (!pendingCommand || pendingCommand.id !== id) return;
    if (wsRef.current && wsRef.current.readyState === WebSocket.OPEN) {
      const cmd = consumePendingCommand(id);
      if (cmd) {
        const bid = ++blockSeqRef.current;
        setBlocks((prev) => [...prev.slice(-11), { id: bid, command: cmd, startedAt: Date.now(), done: false }]);
        wsRef.current.send(new TextEncoder().encode(`${cmd}\r`));
        termRef.current?.focus();
      }
    }
  }, [pendingCommand, id, consumePendingCommand]);

  // Live update theme when Winc palette changes
  useEffect(() => {
    if (!termRef.current) return;
    termRef.current.options.theme = buildXtermTheme(
      palette,
      prefs.terminalFollowTheme ? null : prefs.terminalDark,
    );
    termRef.current.options.fontSize = prefs.terminalFontSize;
    termRef.current.options.lineHeight = prefs.terminalLineHeight;
    try { fitRef.current?.fit(); } catch { /* ignore */ }
  }, [palette, prefs.terminalFollowTheme, prefs.terminalDark, prefs.terminalFontSize, prefs.terminalLineHeight]);

  useEffect(() => {
    if (visible) {
      requestAnimationFrame(() => {
        try {
          fitRef.current?.fit();
          termRef.current?.focus();
        } catch { /* ignore */ }
      });
    }
  }, [visible]);

  const openTerminalMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const term = termRef.current;
    if (!term) return;
    const store = useTerminalStore.getState();
    const prefsStore = usePrefsStore.getState();
    const isRight = prefsStore.prefs.terminalDock === "right";
    const selection = term.getSelection();
    showMenu(e.clientX, e.clientY, [
      {
        label: "复制",
        shortcut: "Ctrl+Shift+C",
        disabled: !selection,
        onClick: () => void navigator.clipboard?.writeText(selection),
      },
      {
        label: "粘贴",
        shortcut: "Ctrl+Shift+V",
        onClick: () => {
          void navigator.clipboard?.readText().then((txt) => {
            if (wsRef.current?.readyState === WebSocket.OPEN) {
              wsRef.current.send(new TextEncoder().encode(txt));
            }
          });
        },
      },
      { label: "全选", onClick: () => term.selectAll() },
      { label: "查找", shortcut: "Ctrl+F", onClick: () => setFindOpen(true) },
      { separator: true },
      { label: "清屏", onClick: () => term.clear() },
      { separator: true },
      {
        label: store.maximized ? "还原面板" : "最大化面板",
        onClick: () => store.setMaximized(!store.maximized),
      },
      {
        label: isRight ? "停靠在底部" : "停靠在右侧",
        onClick: () => prefsStore.update({ terminalDock: isRight ? "bottom" : "right" }),
      },
      { separator: true },
      { label: "新建终端", onClick: () => store.addTerminal(activeHost?.rootReal ?? undefined) },
      { label: "拆分终端", onClick: () => store.addTerminal(activeHost?.rootReal ?? undefined, true) },
      { label: "关闭终端", onClick: () => store.closeTerminal(id) },
    ]);
  };

  const runTerminalFind = () => {
    const term = termRef.current;
    const needle = findText.trim().toLowerCase();
    if (!term || !needle) return;
    const buf = term.buffer.active;
    for (let row = buf.length - 1; row >= 0; row--) {
      const line = buf.getLine(row)?.translateToString(true) ?? "";
      if (line.toLowerCase().includes(needle)) {
        term.scrollToLine(Math.max(0, row - 2));
        return;
      }
    }
    useWorkspaceStore.getState().toast(`终端中未找到「${findText}」`, "info");
  };

  const rerunCommand = (cmd: string) => {
    if (wsRef.current?.readyState === WebSocket.OPEN) {
      const bid = ++blockSeqRef.current;
      setBlocks((prev) => [...prev.slice(-11), { id: bid, command: cmd, startedAt: Date.now(), done: false }]);
      wsRef.current.send(new TextEncoder().encode(`${cmd}\r`));
      termRef.current?.focus();
    }
  };

  return (
    <div
      className="terminal-pane-wrap"
      style={{ display: visible ? "flex" : "none", flexDirection: "column", position: "relative", flex: 1, minHeight: 0, minWidth: 0 }}
      onContextMenu={openTerminalMenu}
    >
      {blocks.length > 0 && (
        <div className="term-blocks-strip">
          {blocks.map((b) => {
            const err = b.exitCode !== undefined && b.exitCode !== 0;
            const dur = b.durationMs !== undefined ? (b.durationMs < 1000 ? `${b.durationMs}ms` : `${(b.durationMs / 1000).toFixed(1)}s`) : "…";
            return (
              <div
                key={b.id}
                className={`term-block-chip${err ? " err" : b.done ? " ok" : " running"}`}
                title={`${b.command}\n点击重新运行，右键复制命令`}
                onClick={() => rerunCommand(b.command)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  showMenu(e.clientX, e.clientY, [
                    { label: "重新运行", onClick: () => rerunCommand(b.command) },
                    { label: "复制命令", onClick: () => void navigator.clipboard?.writeText(b.command) },
                    { label: "清空命令块", onClick: () => setBlocks([]) },
                  ]);
                }}
              >
                <span className="term-block-cmd">{b.command}</span>
                {err && <span className="term-block-code">×{b.exitCode}</span>}
                <span className="term-block-dur">{dur}</span>
              </div>
            );
          })}
        </div>
      )}
      <div className="terminal-pane" style={{ flex: 1, minHeight: 0, position: "relative" }} ref={hostRef} />
      {findOpen && (
        <div
          style={{
            position: "absolute",
            top: 6,
            right: 12,
            zIndex: 10,
            display: "inline-flex",
            alignItems: "center",
            gap: 4,
            background: "var(--popup-bg)",
            border: "1px solid var(--border)",
            borderRadius: 6,
            padding: "3px 6px",
            boxShadow: "var(--popup-shadow)",
          }}
        >
          <input
            autoFocus
            className="winc-input"
            style={{ width: 160, height: 22 }}
            placeholder="查找终端输出…"
            value={findText}
            onChange={(e) => setFindText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") runTerminalFind();
              else if (e.key === "Escape") setFindOpen(false);
            }}
          />
          <button type="button" className="icon-btn" style={{ width: 20, height: 20 }} onClick={runTerminalFind}>
            ↓
          </button>
          <button type="button" className="icon-btn" style={{ width: 20, height: 20 }} onClick={() => setFindOpen(false)}>
            <IconClose size={11} />
          </button>
        </div>
      )}
    </div>
  );
};

export const TerminalPanel: React.FC<{
  height?: number;
  width?: number;
}> = ({ height, width }) => {
  const {
    open,
    maximized,
    activeMode,
    tabs,
    activeTabId,
    splitIds,
    setOpen,
    setMaximized,
    setActiveMode,
    addTerminal,
    closeTerminal,
    setActiveTab,
  } = useTerminalStore();
  const activeHost = useWorkspaceStore((s) => s.activeHost());
  const { prefs, update: updatePrefs } = usePrefsStore();
  const diagnostics = useEditorStore((s) => s.diagnostics);
  const openFile = useEditorStore((s) => s.openFile);
  const showMenu = useMenuStore((s) => s.show);

  useEffect(() => {
    if (open && activeHost?.state === "connected" && tabs.length === 0) {
      addTerminal(activeHost.id === "local" ? activeHost.rootReal : `${activeHost.id}`);
    }
  }, [open, activeHost, tabs.length, addTerminal]);

  if (!open) return null;

  const isRight = prefs.terminalDock === "right";
  const shownIds = splitIds.length >= 2 ? splitIds : activeTabId ? [activeTabId] : [];

  return (
    <section
      className={`terminal-panel${isRight ? " dock-right" : ""}${maximized ? " maximized" : ""}`}
      style={
        maximized
          ? undefined
          : isRight
            ? { width: width ?? prefs.terminalWidth }
            : { height: height ?? prefs.terminalHeight }
      }
    >
      <div className="terminal-header">
        <div className="terminal-tabs">
          {tabs.map((tab) => {
            const active = activeMode === "terminal" && tab.id === activeTabId;
            return (
              <div
                key={tab.id}
                className={`terminal-tab${active ? " active" : ""}`}
                onClick={() => setActiveTab(tab.id)}
                title={tab.title}
              >
                <IconTerminal size={13} color="var(--text-muted)" />
                <span className="terminal-tab-label">{tab.title}</span>
                <button
                  type="button"
                  className="editor-tab-close"
                  onClick={(e) => {
                    e.stopPropagation();
                    closeTerminal(tab.id);
                  }}
                >
                  <IconClose size={11} />
                </button>
              </div>
            );
          })}
          <button
            type="button"
            className="icon-btn"
            style={{ width: 22, height: 22 }}
            title={t(prefs.locale, "newTerminal")}
            onClick={() => addTerminal(activeHost?.rootReal ?? undefined)}
          >
            <IconPlus size={13} />
          </button>
          <button
            type="button"
            className="icon-btn"
            style={{ width: 16, height: 22 }}
            title="选择 Shell 启动终端"
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              showMenu(r.left, r.bottom + 4, [
                { label: "bash", onClick: () => addTerminal("bash", false, "bash") },
                { label: "zsh", onClick: () => addTerminal("zsh", false, "zsh") },
                { label: "sh", onClick: () => addTerminal("sh", false, "sh") },
                { separator: true },
                { label: "Python REPL (python3)", onClick: () => addTerminal("python3", false, "python3") },
              ]);
            }}
          >
            <IconChevron size={9} dir="down" />
          </button>
          {diagnostics.length > 0 && (
            <div
              className={`terminal-tab${activeMode === "problems" ? " active" : ""}`}
              onClick={() => setActiveMode("problems")}
            >
              <IconWarn size={12} color="var(--warning)" />
              <span>{t(prefs.locale, "problems")}</span>
              <span className="count-pill">{diagnostics.length}</span>
            </div>
          )}
        </div>

        <div className="terminal-header-actions">
          <button
            type="button"
            className="icon-btn"
            title={t(prefs.locale, "splitTerminal")}
            onClick={() => addTerminal(activeHost?.rootReal ?? undefined, true)}
          >
            <IconSplit size={13} />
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
            title="更多"
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              showMenu(r.left - 120, r.bottom + 4, [
                {
                  label: isRight ? "停靠在底部" : "停靠在右侧",
                  onClick: () => updatePrefs({ terminalDock: isRight ? "bottom" : "right" }),
                },
                {
                  label: maximized ? "还原面板" : "移至编辑区（最大化）",
                  onClick: () => setMaximized(!maximized),
                },
                {
                  label: `${prefs.terminalFollowTheme ? "✓ " : ""}终端跟随界面主题`,
                  onClick: () => updatePrefs({ terminalFollowTheme: !prefs.terminalFollowTheme }),
                },
                {
                  label: "切换独立终端浅/深色",
                  onClick: () =>
                    updatePrefs({
                      terminalFollowTheme: false,
                      terminalDark: !prefs.terminalDark,
                    }),
                },
                { separator: true },
                {
                  label: t(prefs.locale, "problems"),
                  onClick: () => setActiveMode("problems"),
                },
              ]);
            }}
          >
            <IconMore size={13} />
          </button>
          <button
            type="button"
            className="icon-btn"
            title={t(prefs.locale, "hide")}
            onClick={() => setOpen(false)}
          >
            <IconChevron size={13} dir="down" />
          </button>
        </div>
      </div>

      {activeMode === "terminal" ? (
        <div className="terminal-body">
          {activeHost?.state === "connected" ? (
            tabs.map((tab) => (
              <SingleTerminal
                key={tab.id}
                id={tab.id}
                hostId={activeHost.id}
                visible={shownIds.includes(tab.id)}
                shell={tab.shell}
              />
            ))
          ) : (
            <div className="tree-empty">请先连接主机后再启动终端</div>
          )}
        </div>
      ) : (
        <div className="problems-list">
          {diagnostics.length === 0 ? (
            <div className="tree-empty">{t(prefs.locale, "noProblems")}</div>
          ) : (
            diagnostics.map((d, idx) => (
              <div
                key={`${d.file}-${d.line}-${idx}`}
                className="problem-row"
                onClick={() => void openFile(d.file, d.line, d.col)}
              >
                <span style={{ color: d.severity === "error" ? "var(--error)" : "var(--warning)" }}>●</span>
                <span style={{ flex: 1, overflow: "hidden", textOverflow: "ellipsis" }}>{d.message}</span>
                <span style={{ color: "var(--text-dim)" }}>
                  {d.file}:{d.line + 1}:{d.col + 1}
                </span>
              </div>
            ))
          )}
        </div>
      )}
    </section>
  );
};
