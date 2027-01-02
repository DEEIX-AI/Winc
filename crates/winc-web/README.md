# winc-web

浏览器访问远端或本机工作区的在线编辑器网关。浏览器（React + TypeScript + CodeMirror 6 + xterm.js）→ `winc-web`（Rust 网关）
→ 本机文件系统 / SSH → 远端 `winc-server`；复用 Winc 的 [`winc-backend`](../winc-backend)、[`winc-core`](../winc-core)、
[`winc-editor`](../winc-editor)、[`winc-preview`](../winc-preview)、[`winc-search`](../winc-search)、[`winc-watch`](../winc-watch) 等无界面 crate。

> 非官方 / 衍生说明：本项目基于 [`DEEIX-AI/Winc`](https://github.com/DEEIX-AI/Winc)（`7344c3e`）衍生，新增 `crates/winc-web` 子包，未修改上游 crate；
> 许可证为 `GPL-3.0-or-later`（见仓库根 `LICENSE`、`NOTICE`）。配置示例见 [`config.example.toml`](./config.example.toml)。

## 本地构建与打包

`web/dist/` 和 `assets/agents/` 预编译二进制已从 Git 跟踪中移出（见 [`.github/workflows/winc-web.yml`](../../.github/workflows/winc-web.yml)）：

```bash
# 1. 构建内嵌前端产物（生成 web/dist/{index.html,app.js,app.css}）
cd crates/winc-web/web && npm ci && npm run build && cd -

# 2. 运行单元测试并构建网关二进制
cargo test -p winc-web
cargo build --profile gateway -p winc-web

# 3. （仅连接远端 SSH 主机时需要）构建 musl winc-server 代理并生成 manifest.json
cargo build --release --target x86_64-unknown-linux-musl -p winc-server
cp target/x86_64-unknown-linux-musl/release/winc-server crates/winc-web/assets/agents/winc-server-Linux-x86_64
./target/gateway/winc-web manifest crates/winc-web/assets/agents
```

## 当前实现状态

**界面与登录约定**

- **默认免密登录**：未设置密码哈希时不需要登录（`/api/me` 直接返回 `auth: "none"`）；运行
  `winc-web passwd --config <配置>` 设置密码后才启用登录页（Argon2id + Session Cookie + CSRF）。
  免密模式只允许监听回环地址，绑定非回环地址需先设置密码或显式加 `--allow-insecure-bind`。
- **内置本机主机 `local`**：默认启用，直接编辑网关所在服务器的文件系统（类似 code-server），
  默认根目录 `local.root`（`~` 即用户主目录），可配置 `local.shell` 与 `local.lsp` 白名单。
- **可配置访问路径前缀（`base_path`）**：在 `config.toml` 中设置 `base_path = "/code-server"` 或启动时传 `--base-path /code-server`
  （留空或 `"/"` 表示根路径）。启用后所有页面、API、WebSocket、静态资源、manifest 与 Session Cookie `Path` 均自动挂载到该前缀下，
  访问无末尾斜杠前缀会自动 `308` 跳转并保留查询参数。
- **URL 路径打开目录（参考 code-server/VS Code）**：
  `http://127.0.0.1:8181/home/user/project`（路径即服务器上的绝对路径；启用 `base_path` 时加上前缀）或
  `http://127.0.0.1:8181/?folder=/home/user/project&host=local` 会直接在该目录下打开工作区；
  路径指向文件时以父目录为根并打开该文件。界面左上「打开目录 / 打开文件」与欢迎页操作同样通过
  `POST /api/hosts/{id}/open` 在任意服务器路径上打开。
- **1:1 复刻 Winc 桌面端核心模块**：内嵌 React 19 + Vite 构建的 `{index.html, app.js, app.css}`，完整复刻 16 套 Winc 主题、
  文件树（动态折叠工具栏、悬浮溢出条、排序与剪切复制粘贴）、全局搜索替换、**完整 Git 面板与流程**（泳道提交图、分支/标签/储藏/工作树、
  文件历史、左栏逐行追溯、合并差异、可编辑 CodeMirror 右侧 Diff、逐块回滚、冲突解决、`undo/drop commit`）、**多 Shell 白名单 PTY 终端**
  （`bash`/`zsh`/`sh`/`python3`、命令块条、分屏与停靠）、**多格式预览与十六进制视图**（Markdown TOC/KaTeX/任务勾选/代码复制、表格、文档、PDF 工具栏、图片缩放、HexView）、
  以及 16 分类设置弹窗（缩放、字体、背景图、自定义主题 JSON、按语言格式化器、录制快捷键、远程主机与转发、LSP 状态）。
  说明：原生 DAP 调试会话、本地动态插件运行时、系统文件关联/多 OS 窗口拖出、应用自动更新等桌面独占功能不在 Web 端范围。
  `POST /api/git/ignore` 支持写 `.gitignore` 以及显式白名单 `.git/info/exclude`。

**阶段 1（已实现）**

- 配置（TOML）、单用户 Argon2id 密码认证、内存会话（HttpOnly/SameSite=Strict Cookie）、
  `/api/me` 返回 CSRF token、写请求 `X-CSRF-Token` 校验、登录失败限速、`--auth none`/未设密码时仅允许回环监听。
- 主机白名单（支持多台主机）与单飞连接：`Connecting::begin` 守卫、`Deploy`/`Ssh`（`BatchMode=yes`）、
  `ConnectError::Windows` 重试、`on_close`/`on_stall` 回调（按连接代际隔离）、`register` 登记、
  连接后用 `resolve` 规范化根目录真实路径 `root_real`；连接状态变化会广播 `host.state`。
- 代理资产：运行时从 `agents_dir`（默认可执行文件旁的 `agents/` 或 `/usr/lib/winc-web/agents`）加载 `manifest.json` 与
  `winc-server-*`（由 `winc-web manifest` 生成校验清单；Git 仓库不提交预编译二进制）。
- 文件 API：`list`/`read`/`write`/`mkdir`/`new`/`rename`/`delete`：
  - 文件读走 `FileAccess`（远端按 `root` 校验真实路径、拒绝越界链接），文本按 UTF-8 解码
    （BOM/CRLF 检测，二进制与超限文件返回对应种类）；
  - 版本 token 表为 `token → (host, path, Metadata 快照)`，支持 409 `conflict`
    （附带当前磁盘态新 token 供显式强制覆盖）、409 `exists`、409 `staleVersion`；
  - 目录操作（list/mkdir/new/rename/delete）先经 `resolve` 解析父目录/目标的真实路径并校验严格位于
    `root_real` 内，对真实路径执行，沿用 `.git` 不可修改策略；删除符号链接只删除链接本身；
  - 非 UTF-8 文件名在列表中标记 `unrepresentable` 且不可操作。
- 前端（Vite + TypeScript + CodeMirror 6）：登录、主机选择与连接状态、懒加载文件树、
  新建/重命名/删除、多标签页编辑器、保存（保留 BOM/CRLF）、409 冲突对话框（重新加载/覆盖）、
  二进制/大文件提示；构建产物固定为 `dist/{index.html,app.js,app.css}` 并 `include_bytes!` 内嵌进二进制。

**阶段 2（已实现）**

- **搜索**：`/ws` 的 `search.start` / `search.cancel`，远端 `winc-server search` 流式返回
  `search.result`（`line` 0 基、`cols` Unicode 标量偏移、`highlight` 预览 UTF-8 字节范围、`lossy`）与
  `search.end { truncated, gaveUp, cancelled }` / `search.error`；单连接同时一个活动搜索（新搜索取消旧的），
  每主机并发上限 `limits.max_searches_per_host`，服务端硬上限 `limits.max_search_matches`；
  取消会停止远端进程；慢客户端通过有界队列形成背压。
- **目录监视**：`/ws` 的 `watch.start` / `watch.stop`，远端 `winc-server watch [--shallow] <root>`
  （本机主机用隐藏子命令 `winc-web __watch` 复用 `winc-watch`），
  解析 `S/P/C/R/E/I` NUL 消息，网关按 `(host, 真实根, recursive)` 共享 watcher、按 `limits.watch_debounce_ms`
  去抖合并，推送 `watch.change { paths, arrived }` / `watch.rescan` / `watch.warning` / `watch.error`；
  v1 只支持工作区根（`root: ""`）；前端收到变化自动刷新文件树，未修改的打开文件自动重载、已修改文件提示冲突。
- **终端**：`POST /api/terminal` 校验起始目录并签发一次性会话 id（60 秒有效，受 `limits.max_terminals`
  限制），`/ws/terminal/{id}` 经 `remote::open_terminal` 桥接 Unix PTY：二进制帧双向传输、文本帧
  `resize`/`terminal.ready`/`terminal.exit`/`terminal.error`，`limits`/`shell` 配置生效，单帧输入上限 1 MiB，
  服务端心跳与失联检测，WS 关闭即挂断并回收远端进程；前端使用 xterm.js + FitAddon 终端面板。
- **快速打开**：`GET /api/fs/files?host=` 经 `winc-server files` 按忽略规则列出根目录文件
  （`limits.max_quick_open_files` 超出时按层截断），前端 `Ctrl/Cmd+P` 过滤打开。
- **单调一致的多主机 UI**：主机下拉显示状态，连接/断开/停滞通过 `host.state` 实时更新。

**阶段 3（已实现）**

- **LSP 原始代理**：`/ws/lsp/{host}/{language}`。语言服务器命令来自配置白名单
  `[hosts.lsp.<language>]`（`program`、`args`、`env`），浏览器不能指定任意命令；
  网关在 `Content-Length` 帧与 WS 纯 JSON 文本帧之间互转，双向透传（含服务器 → 浏览器的请求），
  工作目录为 `root_real`；每主机并发上限 `limits.max_lsp_per_host`、单帧 16 MiB、心跳/失联检测；
  WS 关闭即结束远端语言服务器进程；进程退出/启动失败通过 `{"jsonrpc":"2.0","method":"winc/exit",...}` 通知前端。
  前端使用 `@codemirror/lsp-client`（`languageServerExtensions()`：补全、悬停、诊断、跳转、重命名、格式化、
  签名帮助），file URI 使用远端绝对路径，并带 HTML 白名单清理函数降低 XSS 风险。
- **端口转发配置**：`[[hosts.forward_ports]]`（`host`、`port`、`local?`）在连接成功后经
  `remote::forward_manual` 自动建立，本地回环端口在 `/api/hosts` 的 `forwards` 中列出并显示在状态栏；
  连接断开/替换时由 Winc 自动回收。
- **发行打包**：[`.github/workflows/winc-web.yml`](../../.github/workflows/winc-web.yml) 在手动触发或推送
  `winc-web-v*` tag 时构建前端、网关与 `x86_64`/`aarch64` 静态 musl `winc-server` 代理并生成打包 Artifact。

**未包含的桌面独占项**：原生 DAP 调试会话、动态本地插件运行时、系统文件关联/多 OS 窗口拖出、应用自动更新；
另 `format.rs` 当前仅在网关本机运行格式化工具，WSL/Docker 目标未实现。

## 构建

```bash
# 1) 前端（web/dist/ 不入库，构建网关前需生成）
cd crates/winc-web/web
npm ci
npm run typecheck
npm run build

# 2) 网关（gateway profile：release + panic=unwind）
cd ../../..
cargo build --profile gateway -p winc-web
# 静态 musl 二进制（x86_64 / aarch64）：
cargo build --profile gateway --target x86_64-unknown-linux-musl -p winc-web
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo build --profile gateway --target aarch64-unknown-linux-musl -p winc-web

# 3) 远端代理资产（仅连接远端 SSH 主机时需要）
cargo build --release --target x86_64-unknown-linux-musl -p winc-server
cp target/x86_64-unknown-linux-musl/release/winc-server crates/winc-web/assets/agents/winc-server-Linux-x86_64
target/gateway/winc-web manifest crates/winc-web/assets/agents
```

## 快速开始

```bash
target/gateway/winc-web init-config /tmp/winc-web.toml
# 默认免密登录，无需设置密码即可启动（仅监听 127.0.0.1）；需要登录时再执行：
# printf 'your-password\nyour-password\n' | target/gateway/winc-web passwd --config /tmp/winc-web.toml
# 配置示例见 crates/winc-web/config.example.toml
target/gateway/winc-web doctor --config /tmp/winc-web.toml
target/gateway/winc-web --config /tmp/winc-web.toml --listen 127.0.0.1:8181

# 浏览器打开任意服务器目录（code-server 风格）：
#   http://127.0.0.1:8181/home/user/project
#   http://127.0.0.1:8181/?folder=/home/user/project&host=local
# 若设置 --base-path /code-server（或 config.toml 中 base_path = "/code-server"）：
#   http://127.0.0.1:8181/code-server/home/user/project
# 公网须经 HTTPS 反代，配置 public_origin 与 cookie_secure=true，并先执行 winc-web passwd 设置密码。
```

命令行：

```
winc-web [serve] --config <配置文件> [--listen <IP:端口>] [--base-path <前缀>] [--auth password|none] [--allow-insecure-bind]
winc-web passwd [--config <配置文件>]
winc-web doctor [--config <配置文件>]
winc-web init-config [配置文件路径]
winc-web manifest <代理资产目录>
winc-web --version
```

`--auth none` 只允许监听回环地址（供已做认证的反向代理使用）；绑定非回环地址必须显式加
`--allow-insecure-bind` 并会记录告警日志。

## HTTP / WebSocket API 摘要

除 `/api/login` 外都需要会话 Cookie；除 `/api/login`、`/api/logout` 外的写请求需 `X-CSRF-Token`
（值来自 `/api/me`）。错误统一为 `{"error":{"code","message","retryable"},"version"?}`。

| 方法 | 路径 | 说明 |
|---|---|---|
| POST | `/api/login` | `{password}` → `{user, csrfToken, auth}` + Set-Cookie；失败限速 429 |
| POST | `/api/logout` | 吊销会话并清 Cookie |
| GET | `/api/me` | `{user, version, csrfToken, auth}` |
| GET | `/api/hosts` | `[{id, label, root, state, stalled, error?, rootReal?, lsp?, forwards?}]`（含内置 `local` 本机主机） |
| POST | `/api/hosts/{id}/connect` | 后台触发连接/重连，返回 `{state}`（前端轮询 `/api/hosts`；`local` 恒为 connected） |
| POST | `/api/hosts/{id}/open` | `{path}` 在主机上打开绝对路径：目录成为新工作区根，文件以父目录为根并返回 `{host, file?}` |
| GET | `/api/fs/list?host=&path=` | `{path, entries:[{name, kind, unrepresentable?}], truncated}` |
| GET | `/api/fs/read?host=&path=` | `{kind:"text", content, version, eol, bom, size}` 或 `{kind:"binary"\|"tooLarge", size}` |
| PUT | `/api/fs/write` | `{host, path, content, version}`（`version:null` 仅新建）→ `{version}`；409 `conflict`（带新 `version`）/`exists`/`staleVersion` |
| POST | `/api/fs/mkdir` | `{host, path}`；已存在 409 `exists` |
| POST | `/api/fs/new` | `{host, path}` 创建空文件；已存在 409 `exists` |
| POST | `/api/fs/rename` | `{host, from, to, overwrite?}`；目标已存在且未 `overwrite` 时 409 `exists` |
| POST | `/api/fs/delete` | `{host, path, recursive?}`；非空目录未递归 409 `notEmpty`；禁止删除根与 `.git` |
| GET | `/api/fs/files?host=` | 快速打开文件列表 `{files, truncated}` |
| POST | `/api/terminal` | `{host, path?, cols?, rows?}` → `{id, expires}`（一次性终端会话 id） |
| GET | `/ws` | WebSocket：`search.start`/`search.cancel`/`watch.start`/`watch.stop` ⇄ `search.result`/`search.end`/`search.error`/`watch.change`/`watch.rescan`/`watch.warning`/`watch.error`/`host.state`/`error` |
| GET | `/ws/terminal/{id}` | WebSocket：二进制 PTY 字节 + 文本 `resize`/`close` ⇄ `terminal.ready`/`terminal.exit`/`terminal.error` |
| GET | `/ws/lsp/{host}/{language}` | WebSocket：纯 JSON LSP 消息（无 `Content-Length`），网关与远端语言服务器 stdio 互转 |

所有 WebSocket 握手校验 Cookie（`--auth none` 模式跳过）与 `Origin`（须为配置的 `public_origin` 或与 `Host` 一致）。

请求体上限为 `max(32 MiB, max_file_bytes × 6)`（覆盖 JSON 转义最坏倍数），解析后立即按文件上限校验。

## 测试

```bash
cargo test -p winc-web
# 端到端：本机主机（免密登录、local 文件/搜索/监视/终端/LSP、open 路径切换；不需要 sshd）：
crates/winc-web/tests/e2e_local.sh
# 端到端：真实 SSH + WebSocket（需要本机有 sshd 与 x86_64 代理资产）：
crates/winc-web/tests/e2e_ssh.sh
```

- `cargo test -p winc-web`：39 个单元/进程内回环测试（配置与 `base_path`、认证/CSRF、限速、路径校验、版本表、
  文本解码、LSP 帧编解码、终端命令构造与 Shell 白名单、并发限制器、`Connection::over` 回环测试、前缀路由重定向与 manifest）。
- `crates/winc-web/tests/e2e_local.sh`：启动免密网关，校验默认免密、内置 `local` 主机、全部文件/目录 API
  与越界/`.git` 拒绝、本机搜索（`winc-search` 引擎）、本机监视（`winc-web __watch`）、本机终端（portable-pty）、
  本机 LSP、以及 `POST /api/hosts/local/open` 打开目录/文件与任意服务器路径（`/etc`、`~`）。
- `crates/winc-web/tests/e2e_ssh.sh`：以当前用户启动临时 `sshd`（127.0.0.1:2222），经包装 `ssh -F`（不改用户
  `~/.ssh`）走完整 SSH 连接并部署 `winc-server`，逐项校验登录/CSRF、文件树/读写/冲突/越界/`.git`、
  快速打开、WS 认证与 Origin、搜索（结果形状/高亮/取消）、监视（新建文件 `watch.change` 与非法 root 拒绝）、
  `host.state` 广播（第二台失败主机）、端口转发回显、终端（ready + PTY 回显 + resize + 无效 id）、
  LSP（白名单、initialize、服务端→客户端请求透传、通知、诊断、WS 关闭后进程结束）与退出后无残留进程。
- 另用无头 Chromium（Playwright）做过浏览器 UI 冒烟：免密直达、URL 路径打开目录、欢迎页操作、
  编辑器与 LSP 诊断、保存、搜索跳转、快速打开、终端、监视自动重载、打开目录更新 URL、设置与侧栏快捷键。

## 安全要点

- 默认只监听 `127.0.0.1:8080` 且默认免密登录；免密模式只允许回环监听，绑定非回环地址必须先
  `winc-web passwd` 设置密码或显式 `--allow-insecure-bind`（会告警）。公网须经 HTTPS 反代
  （`public_origin` + `cookie_secure = true`）。
- 密码仅以 Argon2id PHC 字符串存于配置文件；`passwd` 新建文件时权限 0600；`doctor` 会提示权限过宽。
- 内置 `local` 主机与 URL 路径打开等价于以网关运行用户身份访问服务器文件与终端（默认仅回环可达）。
- 会话保存在内存中（8 小时滑动过期，最多 64 个）；网关重启后会话与版本 token 均失效。
- 浏览器只提交 `host id + 相对根的 UTF-8 POSIX 路径`；文件读写由 `FileAccess.root` 在远端校验真实路径，
  目录操作与终端起始目录由网关经 `resolve` 校验 `root_real` 边界（残余 TOCTOU 窗口为设计文档 §5.2 的取舍）。
- `.git` 路径不可写、新建、重命名或删除；符号链接越出根目录的读取/列目录/写入/创建/终端起始目录一律 403。
- 终端与 LSP 等于远端代码执行：终端命令只来自配置；LSP 程序/参数/环境变量来自配置白名单。
- WS 握手校验 Cookie 与 Origin；单帧大小有上限（`/ws` 8 MiB、终端输入 1 MiB、LSP 16 MiB）；心跳与失联检测；
  搜索/终端/LSP 有并发上限。
- CSP：默认 `default-src 'self'; connect-src 'self' ws: wss:; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; frame-ancestors 'none'; base-uri 'none'`；`/api/fs/raw` 对 SVG 加 `sandbox; default-src 'none'; img-src 'self' data:`，对 PDF 设 `default-src 'self'; object-src 'self'; frame-ancestors 'self'; base-uri 'none'` 与 `X-Frame-Options: SAMEORIGIN`。

## 目录

```
crates/winc-web/
├─ src/                网关源码（auth/config/files/format/git/http/lsp/paths/prefs/preview/remote/search/terminal/themes/watch/ws 等）
├─ web/                前端源码（Vite + React 19 + TypeScript + CodeMirror 6 + @codemirror/lsp-client + xterm.js）
│                      dist/ 为构建产物（已忽略，构建网关前生成并内嵌）
├─ scripts/            主题与文件图标同步脚本（sync-winc-theme.mjs）
├─ assets/agents/      本地/CI 放置 winc-server-* 与 manifest.json 的目录（预编译二进制已忽略）
├─ tests/              e2e_local.sh / e2e_ssh.sh 端到端冒烟脚本
├─ config.example.toml 配置文件示例
└─ README.md
.github/workflows/winc-web.yml   前端/网关 CI 与 tag 打包 workflow
```

上游 Winc 的其余 crate、`xtask`、`release/` 保持原样；对上游的改动只有新增 `crates/winc-web/`、
`.github/workflows/winc-web.yml`、根 `Cargo.toml` 的 `[profile.gateway]` 与 `Cargo.lock`。
