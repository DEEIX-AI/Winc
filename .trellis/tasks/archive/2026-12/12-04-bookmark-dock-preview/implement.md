# 实施计划：书签面板右侧显示代码预览

## 顺序

1. `crates/winc-app/src/app/workspace/context.rs`：搬入 `Context`、`cached`、`read`；`app/workspace.rs` 注册 `pub(super) mod context;`。
2. `crates/winc-app/src/app/workspace/search_dialog.rs`：`search_dialog_context` 改调共用实现，删掉本地的 `Context` 与读盘逻辑，字段类型跟着换。
3. `crates/winc-app/src/view/workspace/search_dialog.rs`：`draw_context` 开放可见性、补 `scroll_x` 参数，两个调用点传 `app.search_dialog.preview_x`。
4. `crates/winc-app/src/app/workspace/bookmark_dock.rs`：`BookmarkDockParts` 加 `preview`、列表改 55%；`BookmarkDock` 加 `context`；新增 `bookmark_dock_context` / `bookmark_dock_preview_lines`；`sync`/`close` 清缓存。
5. `crates/winc-app/src/view/workspace/bookmark_dock.rs`：`draw_dock` 改 `&mut App`，先取预览再画；右边画分隔线与预览，空列表仍只画提示。
6. 测试：`crates/winc-app/src/app/snapshot/workspace/bookmark_dock.rs` 增加 `the_bookmark_panel_shows_the_lines_around_the_selected_one`（A1/A2）；其余用例作 A3/A4 兜底。

## 验证命令

```bash
cd /mnt/_disk1/code/Winc
cargo fmt --all --check
cargo clippy -p winc-app --all-targets --locked -- -D warnings -A clippy::needless_range_loop
cargo test -p winc-app --locked
```

## 风险文件与回滚

- `view/workspace/search_dialog.rs` 的 `draw_context` 签名变化：编译期会发现两处调用点，改动只加一个参数。
- `bookmark_dock_parts` 的几何变化：列表宽度变窄，行命中与滚动沿用 `PickerParts`，无需改命中逻辑。
- 回滚：删掉 `context` 缓存与预览绘制、把 `BookmarkDockParts.preview` 去掉、`draw_context` 收回去即可回到上一版。
