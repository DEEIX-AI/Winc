# 设计：书签面板右侧显示代码预览

## 总体思路

把「搜索」面板已经有的「左列表 + 右预览」拆成可复用的两件东西，让两个面板共用：

1. **预览内容**：把 `search_dialog.rs` 里 `search_dialog_context` 的读取与缓存抽到新模块
   `crates/winc-app/src/app/workspace/context.rs`：`Context { at, taken, first, lines, state }` +
   `Context::cached(path, line, count)` + `read(documents, path, line, count) -> (first, lines, state)`。
   已有文档用内存文本（行首状态按 `highlight_state`/`approx_highlight_state` 推），没打开的文件才读磁盘
   （超过 `LARGE_FILE` 不读）。`CONTEXT_STATE_BUDGET` 留在 `search_dialog.rs`（`search_dialog/rows.rs`
   也在用），`context.rs` 只引用。
2. **预览绘制**：`view/workspace/search_dialog.rs` 的 `draw_context` 放开为 `pub(in crate::view)`，
   并把横向滚动量从「读 `app.search_dialog.preview_x`」改成参数 `scroll_x: Option<f32>`：搜索传自己的
   `preview_x`，书签传 `None`（不横向滚动，超长行按右边界截断）。

## 书签面板的改动

| 位置 | 变化 |
| --- | --- |
| `app/workspace/bookmark_dock.rs` | `BookmarkDock` 增加 `context: Option<context::Context>`；`BookmarkDockParts` 增加 `preview: Rect`，列表宽度改为卡片宽度的 55%；新增 `bookmark_dock_context()`（按 `(path, line, count)` 缓存，与搜索同一套）和 `bookmark_dock_preview_lines()`（按 `preview.h` 与 `PREVIEW_PAD`、`fonts.line_height` 算行数）；`sync_bookmark_dock` 重建列表时清掉 `context`；`close_docked_bookmarks` 一并清掉 |
| `view/workspace/bookmark_dock.rs` | `draw_dock` 改成 `&mut App`（要先读预览）；标题行之后先调 `bookmark_dock_context()`，再画左边 `draw_rows`；右边画分隔线并用 `places_draw_context(..., (place, None), None)` 画预览（`len = None` → 不铺琥珀色底，只给选中行铺底色）；列表为空时仍只画空状态提示 |
| `app/workspace/search_dialog.rs` | `search_dialog_context` 改为调用共用 `context::read`；`Context` 结构移到共用模块，`SearchDialog::context` 的类型跟着换 |
| `view/workspace/search_dialog.rs` | `draw_context` 增加 `scroll_x` 参数；两处调用点（对话框、底部面板）传 `app.search_dialog.preview_x` |

## 关键决策

- **共用读取而不是复制**：两份「读已打开文档/读磁盘/推算高亮状态」的实现必然漂移；共用后搜索与书签的上下文完全相同，书签只是不画匹配底、不横向滚动。
- **`scroll_x` 作为参数**：`draw_context` 原来直接读搜索的 `preview_x`，书签没有这份状态；改成参数后两个调用方各自决定，搜索行为零变化。
- **书签不做横向滚动**：书签没有要露出的匹配，长行截断即可；需要时再加（本期范围外）。
- **预览区不参与命中**：`bookmark_dock_part_at` 只在列表与标题行上给部位，预览落在 `Body`，点击只把焦点给列表、滚轮只滚列表，与要求一致。

## 风险与取舍

| 风险 | 处置 |
| --- | --- |
| 搜索预览行为回归 | `draw_context` 只把滚动来源改成参数，两个调用点传原来的 `preview_x`；`snapshot/workspace/search_dialog.rs` 的既有用例兜底 |
| 预览每帧读文件 | 与搜索同一套缓存：`(path, line, taken >= count)` 命中直接返回；`sync_bookmark_dock` 重建时清缓存 |
| 预览行数与列表高度不一致 | 与搜索同一算法（`(h - 2*PREVIEW_PAD)/line_height` 向上取整，最后一行可露出部分），列表第一行与预览第一行用同一个 `lead` 对齐 |
| 面板很窄时预览放不下 | 沿用搜索的 55% 分栏；`preview.w` 取 `max(0.0)`，`draw_context` 内部对 `area.w <= 0` 会画不出内容但不 panic |

## 验证

见 `prd.md` 的「验证结果」：新增 `the_bookmark_panel_shows_the_lines_around_the_selected_one`，其余既有用例（含搜索面板）全绿。
