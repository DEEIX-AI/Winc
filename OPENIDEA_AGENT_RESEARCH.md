# OpenIdea Agent 输入交互调研

调研仓库为 `https://github.com/l0ng-ai/openidea`，采样提交为 `4cdf902dea6aaad72e9959caa8f2c837252fedf8`。以下引用均指向该提交的源码或文档，便于复核。

## 结论摘要

OpenIdea 的核心做法是把输入框拆成一个稳定的通用壳和由 agent 能力驱动的配置、动作、状态插槽。Claude Code、Codex、OpenCode 可以表现出不同的输入行为，但交互组件无需复制三套。差异来自初始化协商的 capabilities、session config、命令清单和运行状态。

最值得移植到 Mojarra 的部分有四点。

1. 输入框同时承担文本编辑、上下文引用、命令补全、附件、历史和运行中消息控制，功能入口围绕当前光标工作。
2. 发送语义由 `queue`、`steer`、`send now` 三种状态明确表达，并将快捷键、按钮文案、占位符绑定到同一决策函数。
3. 权限、计划、改动、子智能体、后台任务和队列都放在输入框上方的 Activity Bar 中，按优先级呈现，避免把输入框本身变成状态面板。
4. 会话事件是可增量更新的类型化时间线。文本和工具输出用 append 事件追加，工具条目按 id 就地更新，前端不需要每次重建整段会话。

## OpenIdea 的输入框设计

### 1. 通用 Composer 的能力边界

`src/features/agents/Composer.tsx` 的文件头直接列出输入能力，包括 `@` 文件和文件夹引用、`/` agent 命令、`>` 引用块、上下键历史、图片粘贴和拖放、外部文件附件、链接转换、Shift+Tab 模式切换，以及按 task id 保存草稿。见 [Composer.tsx#L1-L8](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L1-L8)。

组件通过 `ComposerProps` 接收运行时能力，而不是写死某个 agent。props 包括命令、历史、配置选项、`onSubmit(now)`、建议、toolbar、actions、footer、MCP/Skills/Memory 打开回调和 agent capabilities。见 [Composer.tsx#L288-L343](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L288-L343)。

实现细节如下。

- CodeMirror 作为消息编辑器，启用历史、行换行、IME、引用和图片扩展，并把 placeholder、readOnly、aria 属性放在 Compartment 中动态重配。见 [Composer.tsx#L545-L626](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L545-L626)。
- `@` 补全同时覆盖项目文件、打开的编辑器、符号、上下文来源、其他 session、成员、agent 和机器。结果按 section 分组，查询采用延迟 60–100ms 的异步查找。见 [Composer.tsx#L786-L877](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L786-L877) 和 [Composer.tsx#L943-L1075](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L943-L1075)。
- `/` 命令是 agent 提供的命令和 IDE 内置命令的合并列表。命令可以有参数候选，`/mcp`、`/skills`、`/memory` 直接打开 session picker。见 [Composer.tsx#L1015-L1047](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L1015-L1047) 和 [SessionComposer.tsx#L799-L833](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/session/SessionComposer.tsx#L799-L833)。
- 粘贴路径、编辑器复制内容、终端输出、GitHub 文件链接和长文本会按上下文变成引用或 fenced block，异步解析完成后只在原始选区未变化时替换。见 [Composer.tsx#L1498-L1545](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L1498-L1545) 和 [Composer.tsx#L1547-L1682](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L1547-L1682)。
- 草稿、附件和 inline image 通过 store 与编辑器扩展同步，编辑器实例只创建一次，外部状态变化以 transaction 注入。见 [Composer.tsx#L692-L714](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L692-L714)。

### 2. Claude Code、Codex、OpenCode 的差异抽象

OpenIdea 的用户文档说明三类 agent 的启动方式不同。Claude Code 使用 `claude`，Codex 使用 `codex app-server`，OpenCode 使用 `opencode acp`。见 [agents.mdx#L10-L36](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/docs/en/guide/agents.mdx#L10-L36)。Claude Code 和 Codex 有自己的协议适配层，OpenCode 走 ACP。这个事实说明输入框要允许协议适配层提供不同的能力集合。

通用组件读取 `task.capabilities` 决定是否能在运行中 steering、是否支持图片、后台任务、上下文用量、fork 和 rollback。能力定义见 [bindings.ts#L4883-L4937](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/bindings.ts#L4883-L4937)。

每个 session 的模型、模式、思考档位和 agent 特有设置统一为 `AgentConfigOption`，配置通过 `session/set_config_option`、`session/set_mode` 或 `session/set_model` 更新。见 [bindings.ts#L5122-L5161](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/bindings.ts#L5122-L5161)。

输入框的 agent 切换采用“下一条消息使用新 agent”的 handoff 语义。用户可以先选择 incoming agent 的模型和设置，当前 turn 结束后发送，目标 agent 收到首条请求、近期消息、工具名称和工具结果。见 [agents.mdx#L96-L112](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/docs/en/guide/agents.mdx#L96-L112)，以及 [SessionComposer.tsx#L732-L783](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/session/SessionComposer.tsx#L732-L783)。

建议把三个 agent 的差异建模为以下 profile，由协议协商结果填充。

| Agent | 输入差异应该由什么驱动 | 可优先实现的行为 |
| --- | --- | --- |
| Claude Code | `steer` 能力、模式配置、prompt suggestions、后台任务 | 空输入框显示下一条建议，Tab 接受。运行中主按钮为 Steer，后台命令显示在输入框上方。 |
| Codex | app-server 的 mode/model/config、权限选项、plan、上下文用量 | 强化 plan 状态、reasoning/effort 选择、权限卡片和 context meter。允许在下一条消息切换模型。 |
| OpenCode | ACP config options、slash commands、permission/tool updates | 以命令补全、model/mode picker 和工具权限卡片为主。没有 steering 能力时自动退化为 queue/send now。 |

这张表是对 OpenIdea capabilities 和文档的产品化归纳。具体可用性仍需在 Mojarra 连接本机三种 CLI 后以真实握手结果为准。

### 3. 发送、队列和 steering

`sendKeyAction` 将 Enter、Mod+Enter、Shift 和 `whileRunning` 设置归一化为 `queue` 或 `now`，避免按钮和键盘各自实现一套规则。见 [Composer.tsx#L345-L372](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/Composer.tsx#L345-L372)。

SessionComposer 根据 task 是否 busy、是否已经结束、是否支持 steering 和用户偏好计算 `canSteer`、`effectiveNow`、按钮文案和 tooltip。见 [SessionComposer.tsx#L835-L899](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/session/SessionComposer.tsx#L835-L899)。输入框的 placeholder 也随状态变化，例如 `Reply to the agent`、`Send into the agent's turn`、`Queue a message…`。见 [SessionComposer.tsx#L1055-L1084](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/session/SessionComposer.tsx#L1055-L1084)。

文档对用户可见的语义做了明确说明。普通发送在 turn 结束时交付，Mod+Enter 立即发送。支持 steering 的 agent 显示 Steer 并保持当前 turn，其他 agent 显示 Send now 并结束当前 turn。见 [agents.mdx#L82-L91](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/docs/en/guide/agents.mdx#L82-L91)。

### 4. Activity Bar 和权限确认

`ActivityBar` 固定在 composer 之上，优先展示待处理权限，其次是未完成 plan 与改动摘要，再展示工作中的 subagents、后台任务、schedule 和 queued messages。见 [SessionComposer.tsx#L313-L393](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/session/SessionComposer.tsx#L313-L393)。plan 和改动支持展开 drawer，改动可直接 Review、Accept 或 Rollback。见 [SessionComposer.tsx#L395-L631](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/session/SessionComposer.tsx#L395-L631)。

权限卡片有三层设计。

- 状态层面将任务标为 `needsInput`，并把请求放在 Activity Bar 首位。权限模型包含标题、命令、原因、选项、问题、表单和 URL elicitation。见 [bindings.ts#L5276-L5300](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/bindings.ts#L5276-L5300)。
- 交互层面允许 1–9 数字键选择对应选项，且只在当前 session 获得焦点时生效。见 [SessionComposer.tsx#L648-L670](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/session/SessionComposer.tsx#L648-L670)。
- 结果层面保存 chosen 结果，并在卡片销毁后把焦点还给 composer。见 [SessionComposer.tsx#L671-L686](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/session/SessionComposer.tsx#L671-L686)。

用户文档把 Allow Once、Allow for This Session、Always Allow、Decline、Always Decline 等选项直接解释给用户，并提醒不同 agent 的权限模式含义不同。见 [agents.mdx#L114-L118](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/docs/en/guide/agents.mdx#L114-L118)。

### 5. 流式输出和时间线

`AgentEntry` 是类型化联合。它覆盖 user、agent、question、thought、tool、plan、subagent、message、permission、notice 和 error。tool entry 保留工具种类、状态、位置、输出、diff、命令、描述、归因和 compaction 信息。见 [bindings.ts#L5196-L5308](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/bindings.ts#L5196-L5308)。

事件流把整条 task、单个 entry、文本 append 和 toolOutput append 分开。`entry` 用于新建或替换条目，`append` 只追加 agent/thought 文本，`toolOutput` 只追加工具输出。见 [bindings.ts#L5310-L5336](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/bindings.ts#L5310-L5336)。隐藏 tab 通过 `useAgentsWhileShown` 暂停会话树渲染，显示时一次追上最新 revision。见 [SessionEditor.tsx#L82-L99](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/src/features/agents/SessionEditor.tsx#L82-L99)。

这一设计可避免长会话中每个 token 都重建 header、composer 和整个消息列表。对于 Mojarra，事件层至少应区分 task 状态、timeline append、tool output append 和权限状态。

## 对 Mojarra 当前实现的适配建议

Mojarra 当前已经有一条可复用的基础链路，因此建议增量演进。

| 目标层 | 当前 Mojarra 入口 | 建议吸收 OpenIdea 的实现 |
| --- | --- | --- |
| ACP 解码与能力 | `crates/winc-agent/src/acp/decode.rs`、`acp/types.rs` | 将 handshake capability、steering、images、fork、rollback、background、usage 统一放入 `Negotiated` 或新增 `Capabilities`。不要在 UI 里根据 agent 名称猜能力。 |
| 会话驱动 | `crates/winc-agent/src/engine/drive.rs`、`engine/mod.rs` | 保留当前单一驱动入口，增加 queue 与 steering 两条明确路径，并在 task 状态中记录 `needs_input`、`turn_ended` 和 pending permission。 |
| 时间线 | `crates/winc-agent/src/timeline.rs` | 维持 `Entry` 类型化设计，增加稳定 entry id、append 事件和 tool output append，供宿主只替换变化节点。 |
| Composer 状态 | `crates/winc-agent/src/host/compose.rs` | 把草稿、路径引用、命令补全、附件和队列抽成明确状态机。当前已有 250ms 草稿持久化、`@` 路径和 `/` 命令补全，可先补全光标级 completion 和 history。 |
| UI 节点渲染 | `crates/winc-agent/src/host/pages.rs` | 在输入框上方增加优先级 Activity Bar。复用现有 `card`、`banner`、`fold`、`toolbar` 和局部节点替换，避免流式更新整页。 |
| 宿主事件与交互 | `crates/winc-agent/src/host/events.rs`、`host/wire.rs` | 将按钮、键盘、焦点和 popup 事件收敛为 action id，保证 Enter/Mod+Enter、数字权限选择和 focus composer 可测试。 |
| 插件分发 | `plugins/winc-agents/plugin.json`、`plugins/winc-agents/README.md` | 把 agent profile、capabilities、命令和权限模式作为版本化协议数据，不把三家 UI 差异散落在插件条件分支中。 |

Mojarra 当前实现已经具备几个与 OpenIdea 一致的基础能力。

- `timeline.rs` 已将连续 agent 文本合并、工具按编号更新、权限请求保存为卡片，并保留 plan 和 turn end。见 `crates/winc-agent/src/timeline.rs#L1-L4`、`#L89-L143`。
- `acp/decode.rs` 已解析 agent message、thought、tool、plan、config、commands 和 usage，并将 `session/request_permission` 分离为 Permission。见 `crates/winc-agent/src/acp/decode.rs#L23-L79`、`#L82-L152`。
- `host/compose.rs` 已有草稿持久化、`@` 路径插入、`/` 命令过滤、文字队列、图片限制、发送和队列推进。见 `crates/winc-agent/src/host/compose.rs#L1-L103`、`#L161-L306`。
- `host/pages.rs` 已有卡片、折叠、局部 id 替换、流式回复截断和工具图标映射，适合直接承载 Activity Bar。见 `crates/winc-agent/src/host/pages.rs#L21-L63`、`#L108-L119`。

## 落地优先级

### P0 统一状态契约

1. 在 `acp/types.rs` 增加 `Capabilities`，由 `initialize` 和 ACP metadata 填充。
2. 将 task 的 `queue`、`steering`、`pending_permission`、`turn_ended` 和 `status` 输出给宿主。
3. 定义 `ComposerState` 和 `ComposerAction`，覆盖 draft、attachments、references、completion、queue、send mode。
4. 把 Enter、Mod+Enter、Shift、Stop、Queue、Steer 的决策写成纯函数并补单元测试。

验收重点是三家 agent 在真实握手后能力不同，输入框能够自动显现合理的按钮、placeholder 和 picker，不依赖 provider id 的条件分支。

### P1 输入体验

1. 在现有 `host/compose.rs` 上补 `@` 分组搜索、`/` 参数候选、上下键历史和 Tab 接受建议。
2. 支持编辑器/终端复制内容转为文件引用或 fenced block，保持异步解析期间原文可编辑。
3. 统一附件模型，区分图片、项目内文件和项目外上传文件，展示可移除 chip 和大小错误。
4. 增加 Focus Agent Input、Cycle Agent Effort 两个 action。OpenIdea 默认快捷键是 macOS `⌘L`、`Option+T`，Windows/Linux `Ctrl+L`、`Alt+T`。见 [agents.mdx#L102-L108](https://github.com/l0ng-ai/openidea/blob/4cdf902dea6aaad72e9959caa8f2c837252fedf8/docs/en/guide/agents.mdx#L102-L108)。Mojarra 是否采用相同按键需结合 Winc 现有 keymap 冲突做决定。

### P1 运行中状态和权限

1. 在 composer 上方实现 Activity Bar，顺序固定为 permission、plan/changes、subagents、background、queue。
2. 权限卡支持一次允许、会话允许、始终允许、拒绝和拒绝并停止，并用数字键选择。
3. 权限卡消失后恢复 composer 焦点，后台任务输出可展开且结束后仍可读。
4. 支持 Queue 中的编辑、删除和 Send now。输入框为空时，主快捷键可以发送最早一条队列消息。

### P2 三家 agent 的差异化交互

1. Claude Code profile 先接入 prompt suggestions、steering 和 background tasks。
2. Codex profile 先接入 plan、effort/context picker、permission mode 和 context meter。
3. OpenCode profile 先接入 ACP commands、model/mode picker、tool permission 和无 steering 时的 queue/send now fallback。
4. 三个 profile 共用 Composer 壳，只提供 `toolbar`、`actions`、`placeholder`、`config options`、`commands` 和 `capabilities`。

### P2 流式性能和长会话

1. 将宿主事件分为 `TaskChanged`、`EntryAddedOrReplaced`、`TextAppended`、`ToolOutputAppended`、`PermissionChanged`。
2. 以 task/session 为粒度订阅，隐藏 tab 暂停渲染，恢复时按 revision 追平。
3. 对 250k 字符以上回复保留截断或虚拟化策略，折叠工具输出和 thought，保证 composer 不因流式 token 抖动。

## 风险与明确的取舍

- OpenIdea 的 Composer 基于 React + CodeMirror，Mojarra 当前宿主是 Rust 生成节点树。不能直接复制组件，应该复制状态契约、优先级和事件模型。
- OpenIdea 的 ACP 与 Claude/Codex 专用协议适配层已经演进多年。Mojarra 当前 `acp/decode.rs` 只读取一部分能力字段，三家 CLI 的实际握手结果可能与文档不同。P0 必须用真实 CLI fixture 验证。
- 文档中的 `⌘L`、`Option+T` 等快捷键是 OpenIdea 的默认值，Mojarra 需要先检查现有编辑器、终端和 Vim keymap 冲突，再决定是否采用。
- OpenIdea 支持完整的 diff review、worktree、session fork、model refresh 和跨 agent handoff。Mojarra 当前优先级应放在输入状态契约、队列/steering 和权限卡，diff review 与跨 agent handoff 可在 P2 之后接入。
