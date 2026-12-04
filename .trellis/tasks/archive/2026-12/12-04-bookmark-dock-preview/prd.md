# 书签面板右侧显示代码预览

## 目标与用户价值

底部面板的「搜索」标签是左边结果列表、右边显示选中项周围的几行代码；「书签」标签却是列表占满整个面板。两边不一致，钉住书签面板在大文件里逐条跳时看不到书签周围的上下文。本任务把「书签」标签改成同样的左右分栏：左边列表、右边预览选中书签周围的几行。

## 背景与现状（已核实）

- 书签面板的状态与几何在 `crates/winc-app/src/app/workspace/bookmark_dock.rs`（`BookmarkDock`、`bookmark_dock_parts`），绘制在 `crates/winc-app/src/view/workspace/bookmark_dock.rs`：标题行（`BAR_HEIGHT`）下面是整宽的列表（`draw_rows`）。
- 搜索面板的预览：几何在 `docked_parts`（`crates/winc-app/src/app/workspace/search_dialog.rs`，列表占 55%、右边是 `preview`），绘制在 `crates/winc-app/src/view/workspace/search_dialog.rs` 的 `draw_dock` → `draw_context`（行号 + 语法着色 + 选中行底色 + 匹配琥珀色底 + 横向滚动）。
- 预览内容由 `search_dialog_context`（`search_dialog.rs`）读取并缓存：已打开的文档用内存里的文本，没打开的文件才读磁盘，过大不读。缓存结构 `Context { at, taken, first, lines, state }`。
- 结论：书签面板需要的正是同一份「选中处周围几行 + 首行行首高亮状态」，两处应共用读取与缓存，避免两份读文件、推算高亮的实现漂移。

## 需求

- **R1 布局**：书签面板主体改成左右分栏，与搜索一致：列表占卡片宽度的 55%，右边是预览，中间一条分隔线；标题行不变。
- **R2 预览内容**：选中书签周围的若干行（行数按预览区高度算，与搜索的算法一致），带行号与语法着色；选中的一行铺选中底色；书签没有匹配范围，不铺琥珀色底、不自动横向滚动（长行按右边界截断）。
- **R3 共用实现**：预览的读取与缓存抽成一份共用实现（`crates/winc-app/src/app/workspace/context.rs`），「搜索」对话框、搜索面板、书签面板都用它；搜索的可见行为（含横向滚动与滑块）不变。
- **R4 跟随**：换标签、增删书签、编辑让书签行移动、换选中项时，预览跟着更新；列表为空时仍显示「此文件中暂无书签」，不画预览。
- **R5 不做新交互**：预览区不可点击、不响应滚轮（滚轮仍滚列表）；点击行、回车、双击的行为不变。

## 验收标准

- **A1** 有书签的文件把列表放进面板后：`bookmark_dock_parts().preview.w > 0`，列表宽度小于面板宽度，预览在列表右边。
- **A2** 选中第一条（第 1 行）时 `bookmark_dock_context()` 的 `at` 等于该行，返回的各行里含书签所在行；选中第二条（第 3 行）时 `at` 跟着变，返回的对应行就是该行的内容。
- **A3** 当前文件没有书签（或标签不是文本）时仍只显示「此文件中暂无书签」，不绘制预览。
- **A4** 搜索面板的对话框与底部面板预览行为不变：既有用例（`snapshot/workspace/search_dialog.rs`）全部通过。
- **A5** `cargo fmt --all --check`、`cargo clippy -p winc-app --all-targets -- -D warnings`（本机对既有 `clippy::needless_range_loop` 放行）、`cargo test -p winc-app` 通过。

## 范围外

- 书签预览的横向滚动条与 `⇧` 滚轮横向滚动（搜索有；书签遇到超长行按右边界截断）。
- 在预览里点击跳转、选择文字。
- 定义/用法浮窗（`PlacesKind::Definitions`、`Usages`）的预览。
- 预览区的缓冲行数、字号等可调项。

## 验证结果（本机，2026-12-04）

- `cargo test -p winc-app --locked`：1407 项通过（含新增的 `the_bookmark_panel_shows_the_lines_around_the_selected_one`），0 失败。
- `cargo fmt --all --check` 通过；`cargo clippy -p winc-app --all-targets --locked -- -D warnings -A clippy::needless_range_loop` 无告警（本机 clippy 1.100 对 `winc-preview`/`winc-pty` 既有代码的 `needless_range_loop` 告警与本次改动无关）。

## Spec 依据

- 无知识库：`get_context.py --mode packages` 输出 `Single-repo project`、`KNOWLEDGE` disabled；无 `starnet_knowledge/`、无 `.gitmodules`、无 `.trellis/spec`。
- 依据是源码证据（上面的 `文件:行号`）与「搜索」面板的既有实现口径：同一份 `draw_context`、同一套「已打开的文档优先、否则读磁盘」的上下文读取。
