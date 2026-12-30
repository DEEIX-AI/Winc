# Mojarra Agent 输入框差异化交互落地计划

> 目标是让 Claude Code、Codex、OpenCode 在同一个任务页里拥有各自符合习惯的输入交互，同时共享同一套渲染和状态基础设施。
>
> 调研依据见 `OPENIDEA_AGENT_RESEARCH.md`。OpenIdea 采样提交为 [`4cdf902dea6aaad72e9959caa8f2c837252fedf8`](https://github.com/l0ng-ai/openidea/commit/4cdf902dea6aaad72e9959caa8f2c837252fedf8)。

## 1. 目标和边界

### 目标

- 根据 agent 实际上报的能力和配置，显示不同的模型、推理、工作模式、权限和发送控件。
- 保持一个可复用的 Composer 外壳，差异集中在 profile 和能力投影层。
- 让运行中发送、排队、steer、停止、权限确认的语义一致，并能通过按钮、快捷键和 placeholder 表达清楚。
- 将权限、计划、改动、子智能体、后台任务和队列放在输入框上方的状态条，避免输入框承载过多状态。
- 以真实 CLI 握手和可重复 fixture 验证 Claude Code、Codex、OpenCode。

### 暂不纳入第一轮

- 直接复制 OpenIdea 的 React、CodeMirror 或完整 diff review 实现。
- 一次性实现 OpenIdea 的 Swarm、Automation、Memory、Skills、MCP 管理中心。
- 依赖 agent 名称猜测全部能力。名称只用于 profile 的默认文案和兼容性兜底。

## 2. 调研结论

OpenIdea 的关键设计可以归纳为以下几点。

1. `Composer` 是稳定的通用壳，命令、历史、配置、suggestions、toolbar、actions 和 capabilities 由外部注入。源码见 [`Composer.tsx`](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L288-L343)。
2. 发送行为由 `queue`、`steer` 和 `send now` 统一决策，按钮文案、快捷键和 placeholder 共用同一结果。见 [`Composer.tsx`](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L345-L372) 和 [`SessionComposer.tsx`](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/session/SessionComposer.tsx#L835-L899)。
3. 模型、模式、推理档位和 agent 特有设置统一为 `AgentConfigOption`，但布局会根据类别、窗口宽度和当前 agent 自适应。见 [`ConfigPickers.tsx`](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/ConfigPickers.tsx#L419-L730)。
4. 权限请求、计划、改动、子智能体、后台任务和队列优先放在 Activity Bar。见 [`SessionComposer.tsx`](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/session/SessionComposer.tsx#L313-L631)。
5. OpenIdea 的用户文档明确解释了三种 agent 的启动方式、模式含义、steering、模型切换和权限差异。见 [`agents.mdx`](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/docs/en/guide/agents.mdx#L10-L118)。
6. 流式事件区分新增条目、文本追加和工具输出追加，避免每个 token 重建整段会话。见 [`bindings.ts`](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/bindings.ts#L5310-L5336)。

## 3. Mojarra 当前基础和缺口

### 已有基础

- `crates/winc-agent/src/acp/types.rs` 已有 `ConfigOption`、`Choice`、`PlanEntry`、`Tool`、`PermissionOption`。
- `crates/winc-agent/src/engine/drive.rs` 已有发送、停止、配置选择、权限应答和 session 生命周期。
- `crates/winc-agent/src/timeline.rs` 已有用户消息、agent 文本、思考、工具、计划、权限和轮次结束记录。
- `crates/winc-agent/src/host/compose.rs` 已有草稿持久化、`@` 路径引用、`/` 指令过滤、图片、文字队列和发送入口。
- `crates/winc-agent/src/host/pages.rs` 已有响应式 composer、局部节点更新、模型和 thought level 选择、审批方式选择、上下文用量、队列折叠和停止按钮。
- `crates/winc-agent/src/host/events.rs` 已有配置选择、agent 切换、队列处理、路径补全和输入焦点事件。

### 主要缺口

| 能力 | 当前情况 | 影响 |
| --- | --- | --- |
| Agent 能力 | `Negotiated` 只保存少量协商结果，steer、图片、后台任务等能力没有统一模型 | UI 无法可靠决定按钮和发送语义 |
| 模式语义 | 页面按 `category` 显示通用 select，缺少 Claude、Codex、OpenCode 的语义标签、图标和说明 | 截图中的模式菜单无法稳定复现 |
| 权限模式 | `Tab.auto` 是本地临时开关，和 agent 的 mode、permissions、approval 配置没有统一关系 | “Bypass permissions”“Full access”“Build + skip approval”无法正确表达 |
| 运行中发送 | 当前 `submit` 在 `task.turn.is_some()` 时入队，缺少 steer 和 send now 决策 | Claude Code、Codex 的运行中输入体验不一致 |
| 状态条 | 权限、计划、改动和队列分散在任务内容或 composer 内 | 用户无法快速理解当前需要处理的事 |
| 配置持久化 | session option 能保存，但 agent handoff、每模型 effort、刷新和失败回退没有完整契约 | 切换模型或 agent 时容易丢失设置 |
| 真实验证 | 当前主要依靠 fake ACP 和离屏快照 | 三家 CLI 的真实握手差异未被测试覆盖 |

## 4. 目标交互

### 4.1 Claude Code

工具栏主区域显示 agent 图标、模型、推理档位和模式。模式菜单优先使用 agent 上报的配置值，并将语义映射为以下体验。

- Default
- Accept edits
- Plan
- Auto
- Bypass permissions

每个条目显示图标、名称和一句简短说明。Plan 模式使用计划图标，Bypass permissions 使用解锁图标。若 session 未上报某项，隐藏该项，不能伪造可用模式。

运行中若 capability 声明支持 steering，发送按钮显示 `Steer`。主快捷键把消息加入当前 turn，备用快捷键进入队列。若 agent 不支持 steering，按钮显示 `Send now`，并明确当前 turn 会结束后发送下一条。

第一阶段优先接入 prompt suggestions、steering 和权限模式。后台任务放在 Activity Bar，不挤占输入框。

### 4.2 Codex

工具栏显示模型、reasoning/effort、权限模式和上下文用量。模式菜单应支持并展示 Codex 上报的语义。

- Read-only
- Ask
- Workspace access
- Auto review
- Full access

菜单中保留 agent 提供的 description。Auto review 必须明确它仍使用 Workspace access 的工作区边界，由 reviewer agent 处理超出边界的请求。Full access 必须使用高风险视觉提示。

支持在下一条消息发送前选择新 agent、模型和 effort。上下文用量在发送按钮旁显示百分比，点击后展示 used、size 和比例。

### 4.3 OpenCode

工具栏显示模型、模式和审批开关。模式优先使用 OpenCode 上报的 Build、Plan 等值。审批开关使用 OpenCode 自己的“跳过审批”语义，并在关闭时回到逐次询问。

OpenCode 没有 steering 能力时，Composer 自动退化为 Queue 和 Send now。用户仍能在运行中编辑下一条消息，按钮不能伪装成 Steer。

### 4.4 统一输入行为

- 新任务显示任务描述 placeholder，支持 `@` 文件或目录引用和 `/` 指令。
- 空闲任务显示回复 placeholder。
- 运行中显示 Queue、Steer 或 Send now 对应的 placeholder。
- 等待权限时，权限卡优先显示在 composer 上方。选择后恢复输入框焦点。
- 队列可展开、逐条删除、编辑最后一条和手动恢复。
- 归档任务和被其他窗口占用的任务保持只读。
- 小宽度下模型和次要选项进入更多设置菜单，发送、停止和安全模式始终可达。

## 5. 目标架构

### 5.1 能力契约

在 `crates/winc-agent/src/acp/types.rs` 增加可持久化的 `Capabilities`。

```rust
pub struct Capabilities {
    pub steering: bool,
    pub images: bool,
    pub fork: bool,
    pub rollback: bool,
    pub background_tasks: bool,
    pub usage: bool,
}
```

`Negotiated` 保存握手结果，`Session` 保存 session 级配置，`Task` 对外提供有效能力。未知能力默认关闭，不能根据 agent id 直接开启。

`ConfigOption` 保留协议原值，同时增加 UI 需要的可选语义字段，或在独立的 `agent_ui.rs` 中生成投影。

```rust
pub enum ConfigSemantic {
    Model,
    Effort,
    ContextSize,
    PermissionMode,
    Approval,
    Other,
}
```

### 5.2 Agent profile

新增 `crates/winc-agent/src/agent_ui.rs`，只负责将 ACP 配置投影到 UI。profile 不拥有 session 状态，也不直接发 RPC。

```rust
pub struct AgentUiProfile {
    pub id: &'static str,
    pub mode_order: &'static [&'static str],
    pub default_mode_icon: &'static str,
    pub supports_prompt_suggestions: bool,
}
```

解析顺序如下。

1. 优先使用 agent 上报的 `category`、`name`、`description`、`value`。
2. 对 mode、permissions、approval 做语义识别，映射图标、风险等级和简短说明。
3. 对未知 agent 使用通用 ACP profile。
4. 只将 profile 作为显示和交互策略，实际可用性仍以 session config 和 capabilities 为准。

这样可以实现截图中的三种体验，同时避免把所有配置硬编码成三套页面。

### 5.3 Composer 状态机

在 `crates/winc-agent/src/host/compose.rs` 中把现有散落字段投影为明确状态。

```rust
pub enum SendIntent {
    Submit,
    Queue,
    Steer,
    SendNow,
}

pub struct ComposerState {
    pub draft: String,
    pub references: Vec<Reference>,
    pub images: Vec<Image>,
    pub queue: VecDeque<QueuedMessage>,
    pub completion: CompletionState,
    pub send_intent: SendIntent,
}
```

发送意图由一个纯函数决定，输入包括任务状态、agent capabilities、用户偏好、是否有草稿和是否有队列。按钮文案、快捷键、placeholder 和实际 RPC 必须使用同一个结果。

### 5.4 Activity Bar

在 `crates/winc-agent/src/host/pages.rs` 增加 `activity_bar(task, tab)`，固定顺序如下。

1. 权限请求
2. 未完成计划和改动摘要
3. 子智能体
4. 后台任务
5. 队列

复用当前 `card`、`banner`、`fold`、`toolbar` 和局部 `winc/update`。权限卡需要保留 token，避免旧请求按钮误应答。

### 5.5 流式更新

在 `crates/winc-agent/src/engine` 和 `host/wire.rs` 中区分以下事件。

- task 状态变化
- 新增或替换 timeline entry
- agent 文本追加
- tool output 追加
- permission 状态变化
- usage 变化

当前 `stream_reply` 和 `replace` 可以作为基础。长输出继续保留上限和折叠，后续再引入按 entry 的滚动和虚拟化。

## 6. 分阶段实施

### P0 交互契约和真实握手

**目标** 是先让三家 agent 的能力能够被可靠表达。

任务如下。

1. 扩展 `acp/types.rs` 的 `Capabilities` 和配置语义。
2. 在 `acp/decode.rs`、`acp/mod.rs`、`engine/drive.rs` 完成初始化和 session update 的能力归一化。
3. 新增 `agent_ui.rs` profile 投影和通用 fallback。
4. 新增 `SendIntent` 纯函数，覆盖 idle、running、cancelling、waiting permission、archived 和 read-only。
5. 为 Claude Code、Codex、OpenCode 增加握手 fixture，记录实际 mode、model、effort、approval、usage 和 steering 能力。

验收标准如下。

- 三家 agent 的模式值和能力来自 fixture，UI 不通过 provider id 猜测能力。
- 未提供某能力时，相关入口隐藏或降级，不能显示不可用按钮。
- `cargo test -p winc-agent` 覆盖纯函数和 fixture 解析。

### P1 模式菜单和发送语义

**目标** 是实现截图中的差异化输入框。

任务如下。

1. 重构 `pages.rs::composer`，将 agent、model、effort、mode、approval 投影为语义化 picker。
2. 为 mode option 增加图标、description、风险色和当前选中态。
3. Claude 接入 Default、Accept edits、Plan、Auto、Bypass permissions 的动态映射。
4. Codex 接入 Read-only、Ask、Workspace access、Auto review、Full access 的动态映射。
5. OpenCode 接入 Build、Plan 和 skip approval 的动态映射。
6. 在 `events.rs` 中统一处理 `mode`、`approval`、`config-*` 的 change 事件，并处理 RPC 失败回滚。
7. 将 `compose.rs::submit` 和 `advance` 改为使用 `SendIntent`，实现 Queue、Steer、Send now。
8. 增加 agent handoff 草稿状态，切换 agent 后由下一条消息携带最近上下文。

验收标准如下。

- 三个 profile 在宽窗口下与参考截图的控件层级和信息密度一致。
- 窄窗口下模型和次要选项进入更多设置，发送和安全模式仍可操作。
- 运行中支持 steering 的 agent 显示 Steer，不支持的 agent 显示 Queue 或 Send now。
- Enter、Mod+Enter、Shift 和按钮点击对同一状态得到一致结果。

### P1 权限和状态条

**目标** 是让用户先处理阻塞事项，再继续输入。

任务如下。

1. 将 pending permission 置于 composer 上方，显示命令、原因和所有选项。
2. 支持 Allow once、Allow always、Reject once、Reject always、Reject and stop 等协议选项。
3. 支持数字键选择当前权限卡的选项，权限卡消失后把焦点还给 prompt。
4. 将 plan、changes、subagent、background 和 queue 作为可展开的 Activity Bar 项。
5. 为 queue 增加编辑、删除和 Send now。

验收标准如下。

- 任务列表能把 waiting permission 置于最前分组。
- 权限 token 失效后按钮无效，不会误答新的请求。
- 任务页和窄窗口不出现横向溢出。

### P2 输入能力补齐

**目标** 是吸收 OpenIdea 的高频输入效率。

任务如下。

1. `@` 补全增加文件、目录、打开的编辑器、符号和其他任务分组。
2. `/` 补全支持命令参数候选和 inline hint。
3. 增加上下键历史、Tab 接受 suggestion、粘贴路径和 fenced block。
4. 统一图片、项目内文件和项目外文件的附件模型与限制提示。
5. 增加 Focus Agent Input 和 Cycle Agent Effort action。快捷键先检查 Winc 现有 keymap，再决定是否采用 OpenIdea 的默认组合。
6. 增加模型刷新、未缓存模型的加载态、失败重试和 per-model effort 草稿。

验收标准如下。

- 草稿、引用和队列在切换任务和重启后按设计恢复。
- 异步搜索结果返回时不覆盖用户已经改变的文本和光标。
- 触屏、小窗口、中文 IME 和多行输入都有回归测试。

### P2 流式性能和长会话

**目标** 是让长会话中的 composer 保持稳定。

任务如下。

1. 按 entry id 增量更新回复和工具输出。
2. 隐藏 tab 暂停渲染，重新显示时按 revision 追平。
3. 对 thought、tool output 和超长 Markdown 使用折叠或受限滚动。
4. 记录每类事件的 payload 大小和渲染耗时。

验收标准如下。

- 4,000 条工具记录的连续更新不会重建整页。
- 手动上滚时新 token 不改变阅读位置，回到底部后恢复跟随。
- composer 的布局在流式更新期间不抖动。

## 7. 文件级改动清单

| 文件 | 计划改动 |
| --- | --- |
| `crates/winc-agent/src/acp/types.rs` | 增加 capabilities、语义配置和稳定 entry/event 类型 |
| `crates/winc-agent/src/acp/decode.rs` | 归一化 mode、approval、steering、usage 和 commands |
| `crates/winc-agent/src/acp/mod.rs` | 补充能力协商和配置变更协议 |
| `crates/winc-agent/src/engine/drive.rs` | 实现 steer、send now、配置失败回滚和 handoff |
| `crates/winc-agent/src/task.rs` | 保存有效 capabilities、配置快照和等待输入状态 |
| `crates/winc-agent/src/host/compose.rs` | ComposerState、SendIntent、队列和草稿状态机 |
| `crates/winc-agent/src/host/pages.rs` | profile picker、Activity Bar、模式菜单和局部更新 |
| `crates/winc-agent/src/host/events.rs` | 统一 action、键盘、焦点、权限和配置事件 |
| `crates/winc-agent/src/host/wire.rs` | 细粒度事件和 revision |
| `crates/winc-agent/src/host/tests.rs` | 状态机、布局、队列、权限和真实握手 fixture |
| `crates/winc-app/src/app/snapshot/settings/plugins/code_nodes.rs` | 三家 profile 的宽窄窗口快照和交互回归 |
| `plugins/winc-agents/README.md` | 更新三家模式、发送语义和快捷键说明 |
| `plugins/winc-agents/locales/*.json` | 新增模式、权限、steer、queue、send now 文案 |

## 8. 测试矩阵

### 单元测试

- `ConfigOption` 语义识别和未知值 fallback。
- `AgentUiProfile` 的 icon、风险级别、排序和文案投影。
- `SendIntent` 的所有任务状态组合。
- queue 的入队、删除、编辑、暂停、恢复和重复提交保护。
- 权限 token 校验和自动允许策略。

### 集成测试

- Claude、Codex、OpenCode ACP handshake fixture。
- mode、approval、model、effort 的 set config 请求和失败回滚。
- steering agent 的 steer 请求，非 steering agent 的 queue/send now fallback。
- agent handoff 携带最近上下文且不复用旧 session。
- usage、plan、tool output 的增量事件。

### 快照和端到端测试

每个 profile 至少覆盖以下状态。

- 新任务、空闲、运行中、等待权限、失败、归档、只读。
- 310、390、480、940 像素宽度。
- 浅色和深色主题。
- 输入框、模式菜单、权限卡、队列、上下文用量和 Activity Bar。
- Enter、Shift+Enter、Mod+Enter、Escape、Tab、上下键和数字权限选择。

## 9. 风险和决策

1. ACP 适配器的实际上报可能和文档或截图不同。所有 profile 只能把 agent 上报的配置投影为语义，不能凭空添加选项。
2. OpenIdea 使用 React + CodeMirror，Mojarra 使用 Rust 节点树。可移植的是状态契约、优先级、发送决策和测试矩阵，不能直接复制组件实现。
3. 当前仓库的 agent 页面已经有较多未提交的实现。实施时应先以 `git diff` 作为基线，按阶段小步提交，避免覆盖已有的 composer、权限和快照修复。
4. `Tab.auto` 目前是本地临时状态。迁移到 agent mode 或 task-level approval 前，需要明确“单次允许”和“本任务自动允许”的安全边界。
5. 快捷键不能照搬 OpenIdea。必须先检查 Winc 的 Vim、编辑器和终端 keymap 冲突。

## 10. 完成定义

当以下条件全部满足时，第一阶段可以视为完成。

- Claude Code、Codex、OpenCode 的真实握手 fixture 可重复运行。
- 三家 agent 在同一 Composer 外壳中显示各自的模式和权限交互。
- 运行中发送语义由能力驱动，按钮、快捷键、placeholder 和 RPC 一致。
- 权限、计划、改动、队列和上下文用量在输入框上方有清晰状态入口。
- 宽窄窗口、主题、键盘、IME、权限失效和 RPC 失败都有自动化测试。
- `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、相关 `cargo test` 和快照测试通过。
- README 和中文文案准确说明每种 agent 的模式和风险。
