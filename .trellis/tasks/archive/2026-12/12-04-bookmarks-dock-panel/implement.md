# 实施计划：书签列表可固定在终端面板

## 顺序

1. **状态骨架**（先能编译、无行为）
   - `crates/winc-app/src/app/workspace/bookmark_dock.rs`：`BookmarkDock` 结构、`docked_bookmark_shown()`、`docked_panel()`（`enum PanelDock { Search, Bookmarks }`）、`bookmark_dock_parts()`、`bookmark_dock_part_at()`。
   - `crates/winc-app/src/app.rs`：`App` 加字段 `bookmark_dock`；`Focus` 加 `BookmarkDock`；在 `fields.rs:18` 的 `None` 分支、`keyboard.rs:198` 的分派里补上。
   - 跑 `cargo check -p winc-app`，把新 `Focus` 变体带出的穷尽匹配补完。

2. **同步与命令**
   - `sync_bookmark_dock()`、`bookmark_dock_select()`、`scroll_bookmarks_dock()`、`bookmark_dock_accept()`、`bookmark_dock_page()`。
   - `dock_bookmarks()` / `show_docked_bookmarks()` / `close_docked_bookmarks()`，照 `search_dialog.rs:427`/`:456`/`:472` 的结构写。
   - 在 `relayout()` 与 `crates/winc-app/src/app/editor/bookmarks.rs:28`/`:99` 调用 `sync_bookmark_dock()`。
   - 在 `on_key_picker`（`keyboard.rs:1063`）开头加 `⌘↩`（仅 `PlacesKind::Bookmarks`）。

3. **浮窗按钮**
   - `places_dock_button()`（几何）＋ `view/tooltip.rs` 的提示文案、`app/hover.rs` 的 `Hover::PlacesDock` 与工具提示清单。
   - `crates/winc-app/src/app/input/mouse/target.rs`：`Target::Picker` 命中先看按钮；`hover_at` 同理；`on_mouse_down` 的 `Target::Picker` 分支命中按钮时 `dock_bookmarks()`。
   - `crates/winc-app/src/view/editor/places.rs:178`：底栏文字按按钮宽度留边、书签浮窗画 `icons::panel` 图标。

4. **面板标签与面板头部**
   - `crates/winc-app/src/app/terminal.rs:123`：`HeaderHit` 加 `BookmarkTab` / `BookmarkClose` / `BookmarkPopup`。
   - `crates/winc-app/src/view/terminal/tabs.rs`：`draw_bookmark_tab` + `draw_header_tabs` 里接上。
   - `crates/winc-app/src/view/terminal.rs:105`：`draw_panel` 改走 `docked_panel()`；`:695`/`:726`/`:798` 的按钮与禁用条件按面板种类泛化。
   - `crates/winc-app/src/app/input/mouse/click.rs:531`：三个新命中分支 + 清理两处 `in_panel`；同时改 `terminal.rs:550`/`:761`、`terminal/run.rs:469`、`terminal/docks.rs:308`。

5. **面板绘制**
   - `crates/winc-app/src/view/workspace/bookmark_dock.rs`：标题行 + 分隔线 + 行列表 + 空状态；在 `crates/winc-app/src/view/workspace.rs` 注册 `mod bookmark_dock;`。
   - `crates/winc-app/src/app/input/mouse/target.rs:661`/`:1074`/`:1171`、`crates/winc-app/src/app/input/mouse.rs:183` 接上命中、右键遮挡、滚轮。

6. **文案**：`crates/winc-i18n/locales/{zh-CN,en-US}/workspace.ftl` 加三个键（见 design.md 的表）。

7. **测试**：新增 `crates/winc-app/src/app/snapshot/workspace/bookmark_dock.rs`（A1–A8），在 `snapshot/workspace.rs` 注册；复用 `snapshot` 的 `app_with` / `paint` / `search_folder` 与 `run_action(Action::ListBookmarks)` 等既有写法。

## 验证命令

```bash
cd /mnt/_disk1/code/Winc
cargo fmt --all
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p winc-app --locked
cargo test --workspace --locked --no-fail-fast   # 收尾前跑一次
```

已知环境差异：本机 `winc-pty --test shells` 的 3 个 Python 环境用例会失败（bash 5.3 的转义写法与期望不同，与本改动无关，见 `.trellis/tasks/archive/2026-12/12-03-merge-commit-three-pane/prd.md` 的记录）。

## 风险文件与回滚点

| 文件 | 风险 | 回滚 |
| --- | --- | --- |
| `crates/winc-app/src/view/terminal.rs`（`draw_panel`/`draw_header`） | 分栏与「搜索」面板的既有行为被泛化改坏 | 先把 `docked_panel()` 写成"只在没有书签面板时退化为原 `docked_search_shown()`"的两步提交，`search_dialog` 测试全绿后再接书签分支 |
| `crates/winc-app/src/app/input/mouse/click.rs`、`terminal.rs`、`terminal/run.rs`、`terminal/docks.rs` | 漏清 `in_panel` | 收成一个小函数统一调用；A5 覆盖"点终端标签后面板不再盖着" |
| `crates/winc-app/src/app/workspace/bookmark_dock.rs` | 同步逻辑每帧重建 | 先比签名；A4 里断言"编辑前后行号更新"而不是每帧都变 |
| `crates/winc-app/src/app.rs`（新增 `Focus`） | 穷尽匹配漏改 | 编译期报错；逐个补 `fields.rs` / `keyboard.rs` / `ime.rs` |

整个改动是新增分支：把 `App::bookmark_dock` 字段、`Focus::BookmarkDock`、三个 `HeaderHit` 与 `docked_panel()` 的 Bookmarks 分支删掉即回到现状；浮窗侧只多一个按钮与一个 `⌘↩` 分支，删掉后与现在完全一致。

## 开工前再确认

- `task.py start` 之后才改产品代码；本文件与 `design.md` 在开工前定稿。
- 分支保持 `dev`（用户未要求新分支）；提交走 `trellis-commit`。
- 不写配置项、不改 `.trellis/spec`（本任务没有新约定需要沉淀，按钮/同步的取舍已在 `design.md`）。
