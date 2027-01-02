import React, { useMemo, useState } from "react";
import {
  IconBug,
  IconChevron,
  IconClose,
  IconCode,
  IconContrast,
  IconCpu,
  IconFiles,
  IconFormat,
  IconGit,
  IconInfo,
  IconKeyboard,
  IconMarkdown,
  IconModules,
  IconPackage,
  IconRemoteBox,
  IconSearch,
  IconSettings,
  IconSliders,
  IconTerminal,
} from "../../icons/Icons";
import { useEditorStore } from "../../stores/editorStore";
import { usePrefsStore } from "../../stores/prefsStore";
import { useThemeStore } from "../../stores/themeStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import type { ColorMode, KeymapPreset, Locale, Prefs, ThemeEntry } from "../../types";

type PageId =
  | "general"
  | "appearance"
  | "editor"
  | "files"
  | "markdown"
  | "format"
  | "lsp"
  | "git"
  | "terminal"
  | "debug"
  | "remote"
  | "plugins"
  | "modules"
  | "keys"
  | "advanced"
  | "about";

interface SettingDef {
  page: PageId;
  group: string;
  label: string;
  desc?: string;
  keywords?: string;
  render: () => React.ReactNode;
}

const Switch: React.FC<{ on: boolean; disabled?: boolean; onToggle: () => void }> = ({
  on,
  disabled,
  onToggle,
}) => (
  <button
    type="button"
    role="switch"
    aria-checked={on}
    disabled={disabled}
    className={`winc-switch${on ? " on" : ""}`}
    onClick={onToggle}
  />
);

const Row: React.FC<{ label: string; desc?: string; control: React.ReactNode }> = ({
  label,
  desc,
  control,
}) => (
  <div className="settings-row">
    <div style={{ minWidth: 0 }}>
      <div className="settings-row-title">{label}</div>
      {desc && <div className="settings-row-desc">{desc}</div>}
    </div>
    <div className="settings-row-control">{control}</div>
  </div>
);

const NAV_ITEMS: { id: PageId; label: string; icon: React.ReactNode }[] = [
  { id: "general", label: "通用", icon: <IconSliders size={14} /> },
  { id: "appearance", label: "外观", icon: <IconContrast size={14} /> },
  { id: "editor", label: "编辑器", icon: <IconCode size={14} /> },
  { id: "files", label: "文件", icon: <IconFiles size={14} /> },
  { id: "markdown", label: "Markdown", icon: <IconMarkdown size={14} /> },
  { id: "format", label: "格式化", icon: <IconFormat size={14} /> },
  { id: "lsp", label: "语言服务器", icon: <IconCpu size={14} /> },
  { id: "git", label: "Git", icon: <IconGit size={14} /> },
  { id: "terminal", label: "终端", icon: <IconTerminal size={14} /> },
  { id: "debug", label: "调试", icon: <IconBug size={14} /> },
  { id: "remote", label: "远程", icon: <IconRemoteBox size={14} /> },
  { id: "plugins", label: "插件", icon: <IconPackage size={14} /> },
  { id: "modules", label: "模块", icon: <IconModules size={14} /> },
  { id: "keys", label: "快捷键", icon: <IconKeyboard size={14} /> },
  { id: "advanced", label: "高级", icon: <IconSettings size={14} /> },
  { id: "about", label: "关于", icon: <IconInfo size={14} /> },
];

const ShortcutRecorder: React.FC<{
  actionId: string;
  fallback: string;
  value: string;
  onSave: (combo: string) => void;
}> = ({ fallback, value, onSave }) => {
  const [recording, setRecording] = useState(false);
  return (
    <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
      <button
        type="button"
        data-shortcut-recorder={recording ? "true" : undefined}
        className={`winc-keycap${recording ? " recording" : ""}`}
        style={{
          cursor: "pointer",
          borderColor: recording ? "var(--accent)" : undefined,
          color: recording ? "var(--accent)" : undefined,
        }}
        title="点击后按下新快捷键组合"
        onClick={() => setRecording(true)}
        onBlur={() => setRecording(false)}
        onKeyDown={(e) => {
          if (!recording) return;
          e.preventDefault();
          e.stopPropagation();
          if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
          if (e.key === "Escape") {
            setRecording(false);
            return;
          }
          const parts: string[] = [];
          if (e.ctrlKey || e.metaKey) parts.push("Ctrl");
          if (e.altKey) parts.push("Alt");
          if (e.shiftKey) parts.push("Shift");
          parts.push(e.key.length === 1 ? e.key.toUpperCase() : e.key);
          onSave(parts.join("+"));
          setRecording(false);
        }}
      >
        {recording ? "请按键…" : value || fallback}
      </button>
      {value && (
        <button
          type="button"
          className="icon-btn"
          style={{ width: 18, height: 18 }}
          title="恢复默认"
          onClick={() => onSave("")}
        >
          <IconClose size={10} />
        </button>
      )}
    </span>
  );
};

export const SettingsModal: React.FC<{ onClose: () => void }> = ({ onClose }) => {
  const [page, setPage] = useState<PageId>("appearance");
  const [search, setSearch] = useState("");

  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && (document.activeElement as HTMLElement | null)?.dataset?.shortcutRecorder !== "true") {
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  const { prefs, update } = usePrefsStore();
  const { themes, activeTheme, importCustomTheme } = useThemeStore();
  const { gatewayVersion, authMode, activeHost, hosts, connectHost, openHostPath, toast } = useWorkspaceStore();
  const diagnostics = useEditorStore((s) => s.diagnostics);
  const host = activeHost();

  const lightThemes = themes.filter((th) => !th.dark);
  const darkThemes = themes.filter((th) => th.dark);

  const toggle = (key: keyof Prefs) => update({ [key]: !prefs[key] } as Partial<Prefs>);

  const allSettings: SettingDef[] = useMemo(
    () => [
      // 通用
      {
        page: "general",
        group: "语言与会话",
        label: "界面语言",
        desc: "切换界面文案的显示语言",
        render: () => (
          <select
            className="winc-input"
            value={prefs.locale}
            onChange={(e) => update({ locale: e.target.value as Locale })}
          >
            <option value="zh-CN">简体中文</option>
            <option value="en-US">English</option>
          </select>
        ),
      },
      {
        page: "general",
        group: "保存",
        label: "自动保存",
        desc: "编辑停止后自动将修改写入磁盘",
        render: () => <Switch on={prefs.autoSave} onToggle={() => toggle("autoSave")} />,
      },
      // 外观
      {
        page: "appearance",
        group: "外观与语言",
        label: "颜色模式",
        desc: "在浅色、深色或跟随系统外观之间切换",
        render: () => (
          <div className="preview-segments">
            {(["system", "light", "dark"] as ColorMode[]).map((mode) => (
              <button
                key={mode}
                type="button"
                className={`preview-seg${prefs.colorMode === mode ? " active" : ""}`}
                onClick={() => update({ colorMode: mode })}
              >
                {mode === "system" ? "跟随系统" : mode === "light" ? "浅色" : "深色"}
              </button>
            ))}
          </div>
        ),
      },
      {
        page: "appearance",
        group: "外观与语言",
        label: "界面字号",
        desc: "侧栏、标签栏、弹窗等界面文字的像素大小",
        render: () => (
          <input
            type="number"
            className="winc-input"
            style={{ width: 68 }}
            min={11}
            max={18}
            value={prefs.uiFontSize}
            onChange={(e) => update({ uiFontSize: Number(e.target.value) || 13 })}
          />
        ),
      },
      {
        page: "appearance",
        group: "外观与语言",
        label: "界面缩放",
        desc: "调整整个工作区界面的显示缩放比例",
        render: () => (
          <select
            className="winc-input"
            value={String(prefs.uiScale)}
            onChange={(e) => {
              const scale = Number(e.target.value) || 1;
              update({ uiScale: scale });
              document.documentElement.style.zoom = scale === 1 ? "" : String(scale);
            }}
          >
            <option value="0.9">90%</option>
            <option value="1">100%</option>
            <option value="1.1">110%</option>
            <option value="1.25">125%</option>
          </select>
        ),
      },
      {
        page: "appearance",
        group: "字体与背景",
        label: "代码字体",
        desc: "覆盖编辑区等宽字体栈（留空使用系统默认）",
        render: () => (
          <select
            className="winc-input"
            value={prefs.codeFontFamily}
            onChange={(e) => update({ codeFontFamily: e.target.value })}
          >
            <option value="">系统默认</option>
            <option value="'JetBrains Mono', monospace">JetBrains Mono</option>
            <option value="'Fira Code', monospace">Fira Code</option>
            <option value="'Cascadia Code', monospace">Cascadia Code</option>
            <option value="'SF Mono', Menlo, monospace">SF Mono</option>
            <option value="Consolas, monospace">Consolas</option>
          </select>
        ),
      },
      {
        page: "appearance",
        group: "字体与背景",
        label: "背景图片 URL",
        desc: "填写本地 data: URL 或同源图片路径（留空关闭背景图）",
        render: () => (
          <input
            type="text"
            className="winc-input"
            style={{ width: 210 }}
            placeholder="例如 data:image/... 或 /bg.png"
            value={prefs.backgroundImageUrl}
            onChange={(e) => update({ backgroundImageUrl: e.target.value })}
          />
        ),
      },
      {
        page: "appearance",
        group: "字体与背景",
        label: "背景透明度",
        desc: "调整背景图片的不透明度，保证代码可读性",
        render: () => (
          <span style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
            <input
              type="range"
              min={0}
              max={0.45}
              step={0.02}
              value={prefs.backgroundOpacity}
              onChange={(e) => update({ backgroundOpacity: Number(e.target.value) })}
            />
            <span className="settings-row-value">{Math.round(prefs.backgroundOpacity * 100)}%</span>
          </span>
        ),
      },
      {
        page: "appearance",
        group: "自定义主题",
        label: "导入 / 导出主题 JSON",
        desc: "导入自定义 Winc 调色板 JSON 或导出当前主题作为模板",
        render: () => (
          <span style={{ display: "inline-flex", gap: 6 }}>
            <button
              type="button"
              className="winc-btn"
              style={{ height: 24, padding: "0 10px" }}
              onClick={() => {
                const raw = window.prompt("粘贴主题 JSON（包含 id、names、palette）：");
                if (!raw?.trim()) return;
                try {
                  const parsed = JSON.parse(raw) as ThemeEntry;
                  if (!parsed.id || !parsed.palette) throw new Error("缺少 id 或 palette 字段");
                  importCustomTheme(parsed);
                  update({
                    colorMode: parsed.dark ? "dark" : "light",
                    ...(parsed.dark ? { darkTheme: parsed.id } : { lightTheme: parsed.id }),
                  });
                  toast(`已导入主题「${parsed.id}」`, "ok");
                } catch (err) {
                  toast(`主题 JSON 无效：${String(err)}`, "error");
                }
              }}
            >
              导入 JSON
            </button>
            <button
              type="button"
              className="winc-btn"
              style={{ height: 24, padding: "0 10px" }}
              onClick={() => {
                if (!activeTheme) return;
                void navigator.clipboard?.writeText(JSON.stringify(activeTheme, null, 2));
                toast("已复制当前主题 JSON", "ok");
              }}
            >
              导出当前
            </button>
          </span>
        ),
      },
      // 编辑器
      {
        page: "editor",
        group: "字体与缩进",
        label: "代码字号",
        desc: "编辑区与差异视图中代码的像素字号",
        render: () => (
          <input
            type="number"
            className="winc-input"
            style={{ width: 68 }}
            min={10}
            max={24}
            value={prefs.codeFontSize}
            onChange={(e) => update({ codeFontSize: Number(e.target.value) || 13 })}
          />
        ),
      },
      {
        page: "editor",
        group: "字体与缩进",
        label: "缩进宽度",
        desc: "按 Tab 键或自动缩进使用的空格数量",
        render: () => (
          <select
            className="winc-input"
            value={prefs.tabWidth}
            onChange={(e) => update({ tabWidth: Number(e.target.value) })}
          >
            <option value={2}>2 空格</option>
            <option value={4}>4 空格</option>
            <option value={8}>8 空格</option>
          </select>
        ),
      },
      {
        page: "editor",
        group: "显示与行为",
        label: "自动折行",
        desc: "超出视口宽度的长行自动折到下一行显示",
        render: () => <Switch on={prefs.wordWrap} onToggle={() => toggle("wordWrap")} />,
      },
      {
        page: "editor",
        group: "显示与行为",
        label: "显示行号",
        desc: "在编辑区左侧显示行号栏",
        render: () => <Switch on={prefs.showLineNumbers} onToggle={() => toggle("showLineNumbers")} />,
      },
      {
        page: "editor",
        group: "显示与行为",
        label: "显示空白字符",
        desc: "以淡色记号显示空格与制表符",
        render: () => <Switch on={prefs.renderWhitespace} onToggle={() => toggle("renderWhitespace")} />,
      },
      {
        page: "editor",
        group: "显示与行为",
        label: "Vim 模式",
        desc: "在编辑器中启用 Vim 键位与普通/插入模式",
        render: () => <Switch on={prefs.vimMode} onToggle={() => toggle("vimMode")} />,
      },
      {
        page: "editor",
        group: "显示与行为",
        label: "行尾 Git 归属信息",
        desc: "在当前光标行末尾以淡色显示最近修改的作者与说明",
        render: () => <Switch on={prefs.inlineBlame} onToggle={() => toggle("inlineBlame")} />,
      },
      // 文件
      {
        page: "files",
        group: "标签页与文件树",
        label: "完整显示标签名",
        desc: "不在标签栏中截断较长的文件名",
        render: () => <Switch on={prefs.fullTabNames} onToggle={() => toggle("fullTabNames")} />,
      },
      {
        page: "files",
        group: "标签页与文件树",
        label: "折叠单子目录链",
        desc: "将仅含一个子目录的路径合并为 a/b/c 显示",
        render: () => <Switch on={prefs.compactFolders} onToggle={() => toggle("compactFolders")} />,
      },
      {
        page: "files",
        group: "标签页与文件树",
        label: "显示缩进参考线",
        desc: "在文件树的展开层级处绘制细竖参考线",
        render: () => <Switch on={prefs.showIndentGuides} onToggle={() => toggle("showIndentGuides")} />,
      },
      {
        page: "files",
        group: "标签页与文件树",
        label: "文件树排序",
        desc: "选择文件与目录在侧栏中的排序规则",
        render: () => (
          <select
            className="winc-input"
            value={prefs.treeSortOrder}
            onChange={(e) => update({ treeSortOrder: e.target.value as "foldersFirst" | "name" | "type" })}
          >
            <option value="foldersFirst">目录优先</option>
            <option value="name">按名称</option>
            <option value="type">按类型</option>
          </select>
        ),
      },
      {
        page: "files",
        group: "标签页与文件树",
        label: "显示已打开的编辑器",
        desc: "在文件树上方列出当前所有打开的标签页",
        render: () => <Switch on={prefs.openEditorsOpen} onToggle={() => toggle("openEditorsOpen")} />,
      },
      // Markdown
      {
        page: "markdown",
        group: "预览",
        label: "Markdown 数学公式渲染",
        desc: "使用内置 KaTeX 离线渲染行内与块级 LaTeX 公式",
        render: () => <span className="settings-row-value">已内置</span>,
      },
      {
        page: "markdown",
        group: "预览",
        label: "表格与文档预览",
        desc: "支持 CSV、TSV、XLSX、SQLite、DOCX 与 EPUB 直接预览",
        render: () => <span className="settings-row-value">已启用</span>,
      },
      // 格式化
      {
        page: "format",
        group: "保存时",
        label: "保存时格式化",
        desc: "保存前调用后端工具（rustfmt / gofmt / ruff / prettier）自动排版",
        render: () => <Switch on={prefs.formatOnSave} onToggle={() => toggle("formatOnSave")} />,
      },
      {
        page: "format",
        group: "保存时",
        label: "保存时修复问题",
        desc: "保存时尽可能应用代码检查工具的安全自动修复",
        render: () => <Switch on={prefs.formatOnSaveFix} onToggle={() => toggle("formatOnSaveFix")} />,
      },
      ...([
        ["rs", "Rust (.rs)", ["", "rustfmt"]],
        ["py", "Python (.py)", ["", "ruff", "black"]],
        ["go", "Go (.go)", ["", "gofmt"]],
        ["ts", "TypeScript (.ts/.tsx)", ["", "prettier"]],
        ["js", "JavaScript (.js/.jsx)", ["", "prettier"]],
        ["json", "JSON (.json)", ["", "prettier", "jq"]],
        ["sh", "Shell (.sh/.bash)", ["", "shfmt"]],
        ["cpp", "C/C++ (.c/.cpp)", ["", "clang-format"]],
      ] as [string, string, string[]][]).map(([ext, label, opts]) => ({
        page: "format" as PageId,
        group: "按语言格式化工具",
        label,
        desc: "覆盖该扩展名的后端默认格式化工具（仅允许白名单命令）",
        render: () => (
          <select
            className="winc-input"
            value={prefs.customFormatters[ext] ?? ""}
            onChange={(e) => {
              const next = { ...prefs.customFormatters };
              if (e.target.value) next[ext] = e.target.value;
              else delete next[ext];
              update({ customFormatters: next });
            }}
          >
            {opts.map((o) => (
              <option key={o || "auto"} value={o}>
                {o || "默认自动"}
              </option>
            ))}
          </select>
        ),
      })),
      // 语言服务器
      {
        page: "lsp",
        group: "连接状态",
        label: "已检测语言服务",
        desc: "当前主机通过网关 WebSocket 转发的 LSP 能力",
        render: () => (
          <span className="settings-row-value" style={{ display: "inline-flex", gap: 4, flexWrap: "wrap" }}>
            {host?.lsp && host.lsp.length > 0
              ? host.lsp.map((srv) => (
                  <span key={srv} className="git-badge branch">{srv}</span>
                ))
              : "无"}
          </span>
        ),
      },
      {
        page: "lsp",
        group: "连接状态",
        label: "当前诊断统计",
        desc: "来自已打开文件语言服务的错误与警告总数",
        render: () => {
          const errs = diagnostics.filter((d) => d.severity === "error").length;
          const warns = diagnostics.filter((d) => d.severity === "warning").length;
          return <span className="settings-row-value">{errs} 错误 · {warns} 警告</span>;
        },
      },
      // Git
      {
        page: "git",
        group: "Git 日志与提交",
        label: "固定主干泳道",
        desc: "将 main / master / HEAD 固定在提交图最左侧车道 0",
        render: () => <Switch on={prefs.gitLogPinTrunk} onToggle={() => toggle("gitLogPinTrunk")} />,
      },
      {
        page: "git",
        group: "Git 日志与提交",
        label: "显示分支面板",
        desc: "在 Git 日志面板左侧展示本地、远程分支与标签树",
        render: () => <Switch on={prefs.gitLogShowBranches} onToggle={() => toggle("gitLogShowBranches")} />,
      },
      {
        page: "git",
        group: "Git 日志与提交",
        label: "显示提交详情栏",
        desc: "在 Git 日志面板右侧展示改动文件列表与提交说明",
        render: () => <Switch on={prefs.gitLogShowDetails} onToggle={() => toggle("gitLogShowDetails")} />,
      },
      {
        page: "git",
        group: "Git 日志与提交",
        label: "显示作者头像",
        desc: "在提交列表行中显示首字母彩色头像圆标",
        render: () => <Switch on={prefs.gitLogShowAvatar} onToggle={() => toggle("gitLogShowAvatar")} />,
      },
      {
        page: "git",
        group: "Git 日志与提交",
        label: "显示作者名",
        desc: "在提交列表行中展示提交作者",
        render: () => <Switch on={prefs.gitLogShowAuthor} onToggle={() => toggle("gitLogShowAuthor")} />,
      },
      {
        page: "git",
        group: "Git 日志与提交",
        label: "显示提交时间",
        desc: "在提交列表行右侧展示提交日期与时间",
        render: () => <Switch on={prefs.gitLogShowDate} onToggle={() => toggle("gitLogShowDate")} />,
      },
      // 终端
      {
        page: "terminal",
        group: "内置终端",
        label: "跟随界面主题",
        desc: "浅色主题自动使用与编辑区一致的清爽白底终端",
        render: () => <Switch on={prefs.terminalFollowTheme} onToggle={() => toggle("terminalFollowTheme")} />,
      },
      {
        page: "terminal",
        group: "内置终端",
        label: "停靠位置",
        desc: "选择终端面板停靠在编辑区下方还是右侧",
        render: () => (
          <select
            className="winc-input"
            value={prefs.terminalDock}
            onChange={(e) => update({ terminalDock: e.target.value as "bottom" | "right" })}
          >
            <option value="bottom">编辑区下方</option>
            <option value="right">编辑区右侧</option>
          </select>
        ),
      },
      {
        page: "terminal",
        group: "内置终端",
        label: "终端字号",
        desc: "终端输出与命令行的等宽字号",
        render: () => (
          <input
            type="number"
            className="winc-input"
            style={{ width: 68 }}
            min={10}
            max={24}
            value={prefs.terminalFontSize}
            onChange={(e) => update({ terminalFontSize: Number(e.target.value) || 13 })}
          />
        ),
      },
      // 调试
      {
        page: "debug",
        group: "状态",
        label: "桌面调试适配器",
        desc: "Web 网关暂未集成原生 DAP 调试会话，请在终端运行调试器",
        render: () => <span className="settings-row-value">仅桌面端</span>,
      },
      // 远程
      {
        page: "remote",
        group: "主机连接",
        label: "当前主机",
        desc: "当前浏览器标签页所连接的工作区主机",
        render: () => (
          <span className="settings-row-value">
            {host ? `${host.label} (${host.id})` : "无"}
          </span>
        ),
      },
      {
        page: "remote",
        group: "主机连接",
        label: "已配置主机",
        desc: "网关 config.toml 中加载的全部本地与 SSH 主机",
        render: () => <span className="settings-row-value">{hosts.length} 台</span>,
      },
      ...hosts.map((h) => ({
        page: "remote" as PageId,
        group: "主机与端口转发",
        label: `${h.label} (${h.id})`,
        desc:
          h.forwards && h.forwards.length > 0
            ? `端口转发：${h.forwards.map((f) => `${f.local}→${f.host}:${f.port}`).join(", ")}`
            : `根目录：${h.rootReal ?? h.root}`,
        render: () => (
          <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            <span className={`git-badge ${h.state === "connected" ? "head" : "remote"}`}>
              {h.state === "connected" ? "已连接" : h.state}
            </span>
            <button
              type="button"
              className="winc-btn"
              style={{ height: 22, padding: "0 8px", fontSize: 11 }}
              onClick={() => {
                if (h.state === "connected") {
                  void openHostPath(h.rootReal ?? h.root, h.id);
                  onClose();
                } else {
                  void connectHost(h.id);
                }
              }}
            >
              {h.state === "connected" ? "打开" : "连接"}
            </button>
          </span>
        ),
      })),
      // 插件
      {
        page: "plugins",
        group: "扩展",
        label: "插件系统",
        desc: "Web 端采用内置精简模块，暂不加载本地桌面插件",
        render: () => <span className="settings-row-value">仅桌面端</span>,
      },
      // 模块
      {
        page: "modules",
        group: "功能面板",
        label: "Git 日志面板",
        desc: "在窗口底部显示完整的提交图与详情面板",
        render: () => <Switch on={prefs.gitPanelOpen} onToggle={() => toggle("gitPanelOpen")} />,
      },
      {
        page: "modules",
        group: "功能面板",
        label: "侧栏",
        desc: "显示或隐藏左侧的文件、搜索与提交视图卡片",
        render: () => <Switch on={prefs.sidebarOpen} onToggle={() => toggle("sidebarOpen")} />,
      },
      // 快捷键
      {
        page: "keys",
        group: "键位方案",
        label: "预设方案",
        desc: "选择与常用编辑器一致的默认快捷键映射",
        render: () => (
          <select
            className="winc-input"
            value={prefs.keymapPreset}
            onChange={(e) => update({ keymapPreset: e.target.value as KeymapPreset })}
          >
            <option value="winc">Winc（默认）</option>
            <option value="vscode">VS Code</option>
            <option value="idea">IntelliJ IDEA</option>
          </select>
        ),
      },
      ...([
        ["newFile", "新建文件", "Alt+Insert"],
        ["quickOpen", "转到文件 / 命令面板", "Ctrl+Shift+N / Ctrl+P"],
        ["findInFiles", "在文件中查找", "Ctrl+Shift+F"],
        ["toggleSidebar", "显示或隐藏侧栏", "Ctrl+Shift+F12"],
        ["toggleTerminal", "切换终端面板", "Ctrl+`"],
        ["openSettings", "打开设置", "Ctrl+Alt+S"],
        ["openFolder", "打开目录", "Ctrl+O"],
      ] as [string, string, string][]).map(([id, label, fallback]) => ({
        page: "keys" as PageId,
        group: "常用快捷键（点击录制自定义按键）",
        label,
        render: () => (
          <ShortcutRecorder
            actionId={id}
            fallback={fallback}
            value={prefs.customShortcuts[id] ?? ""}
            onSave={(combo) => {
              const next = { ...prefs.customShortcuts };
              if (combo) next[id] = combo;
              else delete next[id];
              update({ customShortcuts: next });
            }}
          />
        ),
      })),
      // 高级 (exact alignment with Windows Winc screenshot 1!)
      {
        page: "advanced",
        group: "编辑行为",
        label: "拖放编辑",
        desc: "拖动所选文字以移动，按住 Ctrl（macOS 上为 ⌥）则复制",
        render: () => <Switch on={prefs.dragAndDropEditing} onToggle={() => toggle("dragAndDropEditing")} />,
      },
      {
        page: "advanced",
        group: "编辑行为",
        label: "粘贴时识别语言",
        desc: "向空白的未命名文件粘贴时按内容识别语言",
        render: () => <Switch on={prefs.detectLanguageOnPaste} onToggle={() => toggle("detectLanguageOnPaste")} />,
      },
      {
        page: "advanced",
        group: "编辑行为",
        label: "分词符",
        desc: "按词移动和双击选词时作为词边界的字符集合；留空使用内置规则",
        render: () => <span className="settings-row-value mono">{"`~!@#$%^&*()-=+[{]}\\|;:'\",.<>/?"}</span>,
      },
      {
        page: "advanced",
        group: "文本显示",
        label: "编辑器字体特性",
        desc: "用逗号分隔 OpenType 特性，如 ss01, -calt",
        render: () => <span className="settings-row-value">系统默认</span>,
      },
      {
        page: "advanced",
        group: "文本显示",
        label: "换行符",
        desc: "在行尾标出换行符：↓ LF、↵ CRLF、← CR",
        render: () => <Switch on={prefs.showNewlineMarks} onToggle={() => toggle("showNewlineMarks")} />,
      },
      {
        page: "advanced",
        group: "文本显示",
        label: "控制字符",
        desc: "用标签标出不可见的控制字符（如 VT、FS、STX）",
        render: () => <Switch on={prefs.showControlChars} onToggle={() => toggle("showControlChars")} />,
      },
      // 关于
      {
        page: "about",
        group: "网关信息",
        label: "版本",
        render: () => <span className="settings-row-value">{gatewayVersion}</span>,
      },
      {
        page: "about",
        group: "网关信息",
        label: "当前主题",
        render: () => <span className="settings-row-value">{activeTheme?.names["zh-CN"] ?? activeTheme?.id}</span>,
      },
      {
        page: "about",
        group: "网关信息",
        label: "登录方式",
        render: () => <span className="settings-row-value">{authMode === "none" ? "免密登录" : "密码登录"}</span>,
      },
      {
        page: "about",
        group: "网关信息",
        label: "当前目录",
        render: () => <span className="settings-row-value mono">{host?.rootReal ?? host?.root ?? "—"}</span>,
      },
    ],
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [prefs, activeTheme, gatewayVersion, authMode, host, hosts, diagnostics],
  );

  const query = search.trim().toLowerCase();
  const visibleGroups = useMemo(() => {
    const items = query
      ? allSettings.filter(
          (s) =>
            s.label.toLowerCase().includes(query) ||
            (s.desc ?? "").toLowerCase().includes(query) ||
            s.group.toLowerCase().includes(query) ||
            (s.keywords ?? "").toLowerCase().includes(query),
        )
      : allSettings.filter((s) => s.page === page);
    const map = new Map<string, SettingDef[]>();
    for (const item of items) {
      const key = query
        ? `${NAV_ITEMS.find((n) => n.id === item.page)?.label ?? ""} · ${item.group}`
        : item.group;
      const list = map.get(key) ?? [];
      list.push(item);
      map.set(key, list);
    }
    return [...map.entries()];
  }, [allSettings, page, query]);

  const currentNav = NAV_ITEMS.find((n) => n.id === page);

  return (
    <div
      className="modal-scrim settings-scrim"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="settings-modal" role="dialog" aria-label="设置">
        <aside className="settings-nav">
          <div className="settings-search-box">
            <IconSearch size={13} color="var(--text-dim)" />
            <input
              type="text"
              placeholder="搜索设置"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            {search && (
              <button
                type="button"
                className="icon-btn"
                style={{ width: 18, height: 18 }}
                onClick={() => setSearch("")}
                title="清空"
              >
                <IconClose size={11} />
              </button>
            )}
          </div>
          <div className="settings-nav-list">
            {NAV_ITEMS.map((item) => {
              const active = !query && page === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  className={`settings-nav-item${active ? " active" : ""}`}
                  onClick={() => {
                    setSearch("");
                    setPage(item.id);
                  }}
                >
                  <span className="settings-nav-icon">{item.icon}</span>
                  <span>{item.label}</span>
                </button>
              );
            })}
          </div>
        </aside>

        <section className="settings-main">
          <div className="settings-header">
            <div className="settings-breadcrumb">
              <span className="settings-bc-root">设置</span>
              <IconChevron size={11} dir="right" color="var(--text-dim)" />
              <span className="settings-bc-page">{query ? "搜索结果" : currentNav?.label}</span>
            </div>
            <button type="button" className="icon-btn lg" onClick={onClose} title="关闭 (Esc)">
              <IconClose size={14} />
            </button>
          </div>

          <div className="settings-scroll">
            {visibleGroups.map(([groupTitle, items]) => (
              <div key={groupTitle}>
                <div className="settings-group-title">{groupTitle}</div>
                <div className="settings-group">
                  {items.map((item) => (
                    <Row
                      key={`${item.page}-${item.label}`}
                      label={item.label}
                      desc={item.desc}
                      control={item.render()}
                    />
                  ))}
                </div>
              </div>
            ))}

            {query && visibleGroups.length === 0 && (
              <div className="tree-empty" style={{ padding: "24px 4px" }}>
                没有找到与「{search}」匹配的设置项
              </div>
            )}

            {!query && page === "appearance" && (
              <>
                <div>
                  <div className="settings-group-title">浅色主题</div>
                  <div className="theme-grid">
                    {lightThemes.map((th) => (
                      <button
                        key={th.id}
                        type="button"
                        className={`theme-card${prefs.lightTheme === th.id ? " active" : ""}`}
                        onClick={() => update({ lightTheme: th.id, colorMode: "light" })}
                      >
                        <div className="theme-preview" style={{ background: th.palette.frameBg }}>
                          <div className="theme-preview-side" style={{ background: th.palette.sidebarBg }} />
                          <div className="theme-preview-main" style={{ background: th.palette.editorBg }}>
                            <div className="theme-preview-line" style={{ width: "65%", background: th.palette.syntaxKeyword }} />
                            <div className="theme-preview-line" style={{ width: "85%", background: th.palette.syntaxFunction }} />
                            <div className="theme-preview-line" style={{ width: "50%", background: th.palette.syntaxString }} />
                          </div>
                        </div>
                        <div className="theme-card-name">
                          {th.names[prefs.locale] ?? th.names["zh-CN"] ?? th.id}
                        </div>
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <div className="settings-group-title">深色主题</div>
                  <div className="theme-grid">
                    {darkThemes.map((th) => (
                      <button
                        key={th.id}
                        type="button"
                        className={`theme-card${prefs.darkTheme === th.id ? " active" : ""}`}
                        onClick={() => update({ darkTheme: th.id, colorMode: "dark" })}
                      >
                        <div className="theme-preview" style={{ background: th.palette.frameBg }}>
                          <div className="theme-preview-side" style={{ background: th.palette.sidebarBg }} />
                          <div className="theme-preview-main" style={{ background: th.palette.editorBg }}>
                            <div className="theme-preview-line" style={{ width: "65%", background: th.palette.syntaxKeyword }} />
                            <div className="theme-preview-line" style={{ width: "85%", background: th.palette.syntaxFunction }} />
                            <div className="theme-preview-line" style={{ width: "50%", background: th.palette.syntaxString }} />
                          </div>
                        </div>
                        <div className="theme-card-name">
                          {th.names[prefs.locale] ?? th.names["zh-CN"] ?? th.id}
                        </div>
                      </button>
                    ))}
                  </div>
                </div>
              </>
            )}
          </div>
        </section>
      </div>
    </div>
  );
};
