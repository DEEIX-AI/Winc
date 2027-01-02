import DOMPurify from "dompurify";
import {
  LSPClient,
  languageServerExtensions,
  type Transport,
} from "@codemirror/lsp-client";
import type { Extension } from "@codemirror/state";

/** 主机的 LSP 相关字段（来自 /api/hosts）。 */
export interface LspHost {
  id: string;
  rootReal?: string;
  lsp?: string[];
}

/** 文件扩展名 → 候选 LSP 语言 id（按配置中实际存在的第一个命中）。 */
const LANGUAGE_CANDIDATES: Record<string, string[]> = {
  ts: ["typescript", "typescriptreact", "ts"],
  mts: ["typescript", "ts"],
  cts: ["typescript", "ts"],
  tsx: ["typescriptreact", "typescript", "tsx"],
  js: ["javascript", "javascriptreact", "js"],
  mjs: ["javascript", "js"],
  cjs: ["javascript", "js"],
  jsx: ["javascriptreact", "javascript", "jsx"],
  py: ["python", "py"],
  pyi: ["python", "py"],
  rs: ["rust", "rs"],
  go: ["go", "golang"],
  c: ["c"],
  h: ["c", "cpp"],
  cpp: ["cpp", "c++"],
  cc: ["cpp", "c++"],
  cxx: ["cpp", "c++"],
  hpp: ["cpp", "c++"],
  json: ["json", "jsonc"],
  jsonc: ["jsonc", "json"],
  md: ["markdown"],
  markdown: ["markdown"],
  html: ["html"],
  htm: ["html"],
  css: ["css"],
  scss: ["scss", "css"],
  less: ["less", "css"],
  sh: ["shellscript", "bash", "sh"],
  bash: ["shellscript", "bash"],
  zsh: ["shellscript", "zsh"],
  yaml: ["yaml"],
  yml: ["yaml"],
  toml: ["toml"],
  java: ["java"],
  kt: ["kotlin"],
  lua: ["lua"],
  php: ["php"],
  rb: ["ruby"],
  swift: ["swift"],
  zig: ["zig"],
  vue: ["vue", "html"],
  svelte: ["svelte", "html"],
};

/** 根据文件名和主机配置的语言服务器白名单，选出对应的语言 id。 */
export function detectLanguage(host: LspHost, fileName: string): string | null {
  const configured = host.lsp ?? [];
  if (configured.length === 0) return null;
  const idx = fileName.lastIndexOf(".");
  const ext = idx >= 0 ? fileName.slice(idx + 1).toLowerCase() : "";
  if (!ext) return null;
  const candidates = LANGUAGE_CANDIDATES[ext] ?? [ext];
  for (const candidate of candidates) {
    const found = configured.find((id) => id.toLowerCase() === candidate.toLowerCase());
    if (found) return found;
  }
  const direct = configured.find((id) => id.toLowerCase() === ext);
  return direct ?? null;
}

function encodePath(path: string): string {
  return path
    .split("/")
    .map((segment) => encodeURIComponent(segment))
    .join("/");
}

/** 远端真实根目录对应的 `file://` URI。 */
export function rootUri(remoteRoot: string): string {
  const clean = remoteRoot.replace(/\/+$/, "");
  if (clean === "") return "file:///";
  return `file://${encodePath(clean.startsWith("/") ? clean : `/${clean}`)}`;
}

/** 远端相对路径对应的 `file://` URI（与服务器看到的一致）。 */
export function fileUri(remoteRoot: string, relativePath: string): string {
  const clean = remoteRoot.replace(/\/+$/, "");
  const full = clean === "" || clean === "/" ? `/${relativePath}` : `${clean}/${relativePath}`;
  return `file://${encodePath(full.startsWith("/") ? full : `/${full}`)}`;
}

/** 清理语言服务器返回的 Markdown HTML（复用 DOMPurify 防御 XSS）。 */
export function sanitizeLspHtml(html: string): string {
  return DOMPurify.sanitize(html, {
    FORBID_TAGS: ["script", "style", "iframe", "object", "embed", "link", "meta", "form", "base"],
  });
}

/** 一条到远端语言服务器的 WebSocket LSP 会话。 */
export class LspSession {
  readonly client: LSPClient;
  private readonly socket: WebSocket;
  private disposed = false;

  constructor(
    readonly hostId: string,
    readonly language: string,
    readonly rootUri: string,
    url: string,
    onExit: (message: string) => void,
    onClosed: () => void,
  ) {
    const socket = new WebSocket(url);
    this.socket = socket;
    const pending: string[] = [];
    let handlers: ((value: string) => void)[] = [];
    const transport: Transport = {
      send(message: string) {
        if (socket.readyState === WebSocket.OPEN) socket.send(message);
        else if (socket.readyState === WebSocket.CONNECTING) pending.push(message);
        else throw new Error("LSP 连接已断开");
      },
      subscribe(handler: (value: string) => void) {
        handlers.push(handler);
      },
      unsubscribe(handler: (value: string) => void) {
        handlers = handlers.filter((h) => h !== handler);
      },
    };
    this.client = new LSPClient({
      rootUri: this.rootUri,
      extensions: languageServerExtensions(),
      timeout: 15000,
      sanitizeHTML: sanitizeLspHtml,
      notificationHandlers: {
        "winc/exit": (_client, params: { code?: number; message?: string }) => {
          const message =
            params?.message ?? `语言服务器已退出（退出码 ${params?.code ?? "?"}）`;
          onExit(String(message));
          return true;
        },
      },
    });
    socket.onopen = () => {
      for (const message of pending.splice(0)) {
        try {
          socket.send(message);
        } catch {
          break;
        }
      }
    };
    socket.onmessage = (event) => {
      const text = typeof event.data === "string" ? event.data : "";
      if (!text) return;
      for (const handler of [...handlers]) handler(text);
    };
    socket.onerror = () => {
      if (!this.disposed) onExit(`无法连接语言服务器（${language}）`);
    };
    socket.onclose = () => {
      if (this.disposed) return;
      this.disposed = true;
      this.client.disconnect();
      onClosed();
    };
    this.client.connect(transport);
  }

  /** 为某个远端文件 URI 生成 CodeMirror 扩展（诊断、补全、悬停、跳转等）。 */
  plugin(uri: string): Extension {
    return this.client.plugin(uri, this.language);
  }

  /** 断开并关闭底层 WebSocket。 */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    try {
      this.client.disconnect();
    } catch {
      // 忽略
    }
    try {
      this.socket.close();
    } catch {
      // 忽略
    }
  }
}

/** 管理每个 (host, language) 的 LSP 会话。 */
export class LspManager {
  private sessions = new Map<string, LspSession>();

  constructor(private readonly onNotice: (text: string) => void) {}

  /** 取得（或创建）到指定主机与语言的会话。 */
  get(host: LspHost, language: string, wsBase: string): LspSession | null {
    if (!host.rootReal) return null;
    if (!(host.lsp ?? []).includes(language)) return null;
    const key = `${host.id}\u0000${language}`;
    const existing = this.sessions.get(key);
    if (existing) return existing;
    const url = `${wsBase}/ws/lsp/${encodeURIComponent(host.id)}/${encodeURIComponent(language)}`;
    const session = new LspSession(
      host.id,
      language,
      rootUri(host.rootReal),
      url,
      (message) => this.onNotice(`${language}：${message}`),
      () => {
        if (this.sessions.get(key) === session) this.sessions.delete(key);
      },
    );
    this.sessions.set(key, session);
    return session;
  }

  /** 关闭所有会话（切换主机或退出登录时）。 */
  disposeAll(): void {
    for (const session of this.sessions.values()) session.dispose();
    this.sessions.clear();
  }
}
