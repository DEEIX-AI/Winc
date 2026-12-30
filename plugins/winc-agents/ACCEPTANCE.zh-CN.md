# Winc Agents v0.2.0 本地验收报告

2026 年 12 月 29 日，在 macOS 上基于 `dev` 的 `e8e786d58` 验证。编辑器和插件已完成本地调试构建。测试使用模拟智能体，未向模型发送真实任务。没有改动已安装的插件，也没有发布或推送。

## 试用入口

在仓库根目录运行 `./target/debug/winc --new-instance .`。待旧插件的运行任务结束后，在设置的插件页选择从文件夹安装或更新，选中 `plugins/winc-agents`。本机辅助程序位于其中的 `.winc-bin/winc-agent`。使用本次配套构建的编辑器验证圆环、嵌套滚动修复、安全撤销、消息编辑、复制反馈和标题改名。详见 [使用说明](README.md)。

## 验收清单

| 项目 | 操作及预期结果 | 验证方式 |
| --- | --- | --- |
| 输入框 | 缩放任务页，模型名优先收缩，发送或停止按钮与输入框右边缘对齐 | 在 310、390、480、940 四档宽度分别渲染运行、空闲和编辑消息三种状态，验证 12 组位置和图标像素 |
| 上下文用量 | 悬停或点击百分比显示已用和总 Token。无数据、总量为零或宽度小于 380 时隐藏 | 模拟 3% 和 38.4% 用量，检查比例、提示、显隐及按钮间距 |
| 全项目搜索 | 输入 `@wdwp` 跨目录匹配 `modules/ui/src/WindowPanel.rs` | 检查后台搜索、快速换词、工作树切换、忽略目录和文件、符号链接 |
| 路径附件 | 选择文件和目录或拖入路径，点击标签可移除 | 检查带空格路径的引号，确认模拟请求只包含文字和路径 |
| 消息队列 | 在运行中连续提交，取消中间项，其他项按顺序各发送一次 | 验证重复回车、旧回调、停止、失败、手动恢复以及重启后不自动发送 |
| 消息操作 | 悬浮自己的消息气泡显示复制和编辑图标，离开后收起；复制写剪贴板，按钮换成绿色对勾并提示「已复制」，一秒半后换回。点编辑后输入区顶部出现细提示条，主输入区换成这条消息并取得焦点；发送或取消后草稿回来并取得焦点；编辑更早的消息时说明随之变化，离开气泡后收起 | 检查图标、文字提示、剪贴板内容；复制后只替换这一个按钮，快照与页面一致，再点一次只延长停留，复制另一条时前一个换回，停留结束换回且不再改动；在 310、940 和深色 940 下渲染空闲、过渡中途、已复制和换回四个状态，核对按钮位置不变、对勾用成功色。另检查提示条高度与铅笔图标、原始消息、输入区切换时的焦点与回车提交、当前草稿和路径原样恢复 |
| 回复操作 | 一轮结束后显示复制、分叉图标和结果时间；复制助手回复，按钮同样换成对勾；分叉从最新一轮复制对话并继续 `session/fork` 会话 | 检查图标、时间格式、复制文字，以及新任务的记录、会话号和不重发旧消息 |
| 思考与工具 | 思考、命令执行和 MCP 调用显示对应图标，图标左沿与正文左沿对齐 | 检查折叠标题图标、对齐和展开箭头 |
| 流式更新 | 手动上滚后保持阅读位置，回到底部恢复跟随。拖动工具输出时后续回复增长不带动轨道 | 20 步连续拖动，交替替换完整列表和增高回复，另测上滚与回到底部 |
| 标题管理 | 顶部显示会话名称，后面是归档和删除图标，悬停有提示。点名称就地改名，回车或失焦保存，Esc 放弃；删除再点一次确认 | 在 310、390、480、940 四档宽度和深色配色下渲染空闲、改名、确认删除、已归档、新任务五种状态，验证位置、提示文字和改名过程的消息顺序 |
| 任务管理 | 按标题、项目、智能体或用户消息搜索，归档、恢复、确认删除 | 核对持久化、取消删除、改名时关标签、运行中及第二窗口保护、待发队列、项目文件不变 |
| 草稿 | 连续输入后立即切换任务或重启，原草稿与附件恢复，待发队列暂停 | 定时写入、切换立即保存、跨项目与跨任务隔离、发送后清理 |
| 构建和回归 | 执行下方检查 | 格式、Clippy、差异空白、二进制副本比对均通过。已有任务差异和安全撤销测试通过 |

## 测试结果

| 默认测试范围 | 通过 | 失败 | 跳过 |
| --- | ---: | ---: | ---: |
| 智能体核心与宿主 | 59 | 0 | 2 |
| 智能体进程管理 | 5 | 0 | 0 |
| 编辑器 | 825 | 0 | 16 |
| 配置 | 79 | 0 | 0 |
| LSP | 39 | 0 | 0 |
| 合计 | 1007 | 0 | 18 |

默认跳过的三个跨模块布局测试 `agent_composer_fixtures`、`agent_title_fixtures` 和 `agent_copy_fixtures` 已提供数据并单独运行通过。其余 15 项未运行，包括真实 CLI 握手和付费模型测试。复制反馈在 macOS 上用真实指针点击核对过：剪贴板立即写入，按钮随即换成绿色对勾，约 1.5 秒后带过渡换回复制图标。除此之外未做真人桌面交互，也未做 Windows 或 Linux 实机验收。

## 长对话对比

在相同的 macOS 调试环境中，先准备 4,000 条工具记录，再连续处理 30 次模拟文本更新。记录插件处理更新和序列化输出的时间与 JSON 总字节数。首次加入该测试时对照版本耗时 99.22 毫秒，传输 470,565 字节。最终版本本次耗时 2.01 毫秒，传输 24,023 字节，字节数下降约 94.9%。单次计时会随机器负载变化，范围不含模型响应、编辑器排版与屏幕绘制。测试对输出内容和传输量设有断言。

## 复现命令

在仓库根目录运行，离线模式需要本地已有依赖缓存。布局测试使用临时文件夹保存模拟任务数据和五十四张截图（浅色三十九张、深色十五张）。

```sh
cargo fmt --check -p winc-config -p winc-agent -p winc-app
cargo clippy --locked --offline -p winc-config -p winc-agent -p winc-app --all-targets -- -D warnings
cargo build --offline --locked -p winc
cargo xtask agents
cmp target/debug/winc-agent plugins/winc-agents/.winc-bin/winc-agent
git diff --check
cargo test --offline --locked -p winc-config -p winc-agent -p winc-lsp -p winc-app --quiet -- --test-threads=2
cargo test --offline --locked -p winc-agent --lib long_conversation_stream_updates -- --nocapture
export WINC_AGENT_FIXTURES="$(mktemp -d)"
export WINC_SNAPSHOT_DIR="$WINC_AGENT_FIXTURES/screens"
cargo test --offline --locked -p winc-agent --lib composer_states_for_wide_and_narrow_windows
cargo test --offline --locked -p winc-agent --lib title_states_for_wide_and_narrow_windows
cargo test --offline --locked -p winc-app --lib agent_composer_fixtures -- --ignored --nocapture
cargo test --offline --locked -p winc-app --lib agent_title_fixtures -- --ignored --nocapture
cargo test --offline --locked -p winc-app --lib agent_copy_fixtures -- --ignored --nocapture
printf '%s\n' "$WINC_SNAPSHOT_DIR"
```

## 使用边界

草稿、引用路径和待发文字以明文保存在本地。历史编辑副本、图片和自动允许选项不跨重启恢复。队列限 10 条文字消息，恢复后需要手动继续。每条消息最多附加 32 个路径。候选列表最多 6 项，索引缓存 10 秒。按文件撤销仍依赖可校验的完整 ACP 文本差异和当前进程内的审查记录，不会删除新文件。外部命令产生的改动请另行查看工作区差异。
