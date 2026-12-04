# 设计：书签列表可固定在终端面板

## 总体思路

照抄「在文件中查找」的双形态骨架，状态独立，不碰快速打开与位置浮窗的状态机：

- 新增一份底部面板状态 `BookmarkDock`（`docked` / `in_panel` / 列表 / 选中 / 滚动 / 依据的文档与版本），与 `SearchDialog` 并列，**不复用** `Picker`（`relayout` 会因换标签关掉 `Picker`，见 `crates/winc-app/src/app/lifecycle/window.rs:330`）。
- 浮窗那一侧只加一个按钮与一个快捷键分支，不动 `Picker` 的既有路径；点击/命中按几何算（同搜索的 `docked_parts`），不新增记录式 hit 列表。
- 绘制复用 `PlacesView` + `draw_rows`（`crates/winc-app/src/view/editor/places.rs:47`、`:244`），面板只多画一条标题行与空状态。
- 面板标签与终端标签共用同一条标签栏：`crates/winc-app/src/view/terminal/tabs.rs:22` 的 `draw_search_tab` 之后画「书签」标签；谁在显示由 `docked_panel()` 统一给出，终端内容是否绘制、头部按钮怎么让位都看它。

## 状态与不变量

```rust
/// 底部面板「书签」标签的状态；关掉标签后保留，下次打开沿用选中项。
#[derive(Default)]
pub struct BookmarkDock {
    /// 标签留着（点了终端标签后仍可点回来）。
    pub(crate) docked: bool,
    /// 底部面板此刻显示的是「书签」而不是终端。
    pub(crate) in_panel: bool,
    /// 当前文档的书签；`docked` 为假时为 `None`。
    places: Option<Places>,
    /// 列表全部条目的序号（`places.items` 的下标），供 `PlacesView::of` 使用。
    hits: Vec<usize>,
    pub(crate) selected: usize,
    pub(crate) scroll: f32,
    /// 列表依据的文档。
    doc: Option<DocumentId>,
    /// 列表依据的文档版本与书签行：`(document.revision, bookmark_lines)`。
    stamp: Option<(u64, Vec<usize>)>,
}
```

不变量：

1. `docked == false` ⇒ `in_panel == false`、`places == None`。
2. `in_panel == true` 时 `search_dialog.in_panel` 必为假（两者互斥，见 `show_docked_search` / `show_docked_bookmarks`）。
3. `docked_bookmark_shown() == docked && in_panel && terminal.dock_visible(Dock::Primary)`，与 `docked_search_shown`（`crates/winc-app/src/app/workspace/search_dialog.rs:490`）同构。
4. 列表条目的行号与内容始终来自当前文档（`sync_bookmark_dock` 保证）。

## 数据流

1. **放入面板**：浮窗按钮 / `⌘↩` → `App::dock_bookmarks()`：
   `close_picker()`（浮窗只保留淡出的影子）→ `reveal_terminal_dock(Dock::Primary)` → `ensure_terminal_panel_group()` → `focus_terminal_group(第一个 Primary 栏)` → `bookmark_dock.docked = true; in_panel = true; search_dialog.in_panel = false` → 没开面板时 `set_terminal_open(true)` 并保证高度 → `sync_bookmark_dock()` → `focus = Focus::BookmarkDock` → `relayout()`。
   与 `dock_search_results`（`:427`）逐行对应。
2. **切回列表**：点标签 → `show_docked_bookmarks()`：`reveal_terminal_dock` + 保证分栏 + `in_panel = true` + `search_dialog.in_panel = false` + `focus = Focus::BookmarkDock`。
3. **关闭**：标签的关闭按钮 → `close_docked_bookmarks()`：`docked = false; in_panel = false; places = None`；焦点在面板里时交回 `Focus::Editor`；面板里没有终端标签时 `set_terminal_open(false)`；`relayout()`。
4. **切到终端**：点击终端标签或「+」的既有分支（`crates/winc-app/src/app/input/mouse/click.rs:531`）在清 `search_dialog.in_panel` 的同时清 `bookmark_dock.in_panel`；`terminal.rs:550`、`:761`、`terminal/run.rs:469`、`terminal/docks.rs:308` 同样是清两处。
5. **同步列表**：`sync_bookmark_dock()` 幂等，签名未变时直接返回；由 `relayout()`（换标签、焦点变化、布局变化都在这里）与 `apply_bookmark`/`clear_bookmarks`（`crates/winc-app/src/app/editor/bookmarks.rs:28`、`:99`）调用，另在 `view::terminal::draw_panel` 开头调一次兜住"编辑让书签行移动"（`revision` 变了、但没有 `relayout`）。重建内容与 `list_bookmarks` 完全同源：
   - 没有活动文档、文档不显示文本、或 `title.is_some()`（输出标签）⇒ 空列表；
   - 否则 `items = bookmark_lines().map(|line| Place { path, relative: doc.name(), line, col: None, protocol_range: None, preview: bookmark_preview(line), marks: vec![] })`，`kind = Bookmarks`、`name = ""`、`origin = relative_name()`（与 `show_places` 一致）、`anchor = 0`（面板不用锚点）。
   - `hits = 0..items.len()`；`selected` 截到范围内；`scroll` 与 `PICKER_ROW` 对齐并可被列表高度截断。
6. **跳转**：`bookmark_dock_accept()` 取 `items[hits[selected]]`，`jump_to(line, 0, 0)`（与 `places_accept` 的书签分支一致，不选文字），面板不关、焦点不变。

## 几何

`App::bookmark_dock_parts(&self) -> Option<BookmarkDockParts>`，`docked_bookmark_shown()` 为假时返回 `None`：

```
card   = self.layout.terminal                       // 与 docked_parts 同一张卡片
top    = card.y + terminal::header_height(card)
body   = Rect(card.x, top, card.w, card.bottom()-top)
header = Rect(body.x, body.y, body.w, BAR_HEIGHT)   // 「书签」+ 文件 + 数量
list   = PickerParts::new(Rect(body.x, body.y+BAR_HEIGHT, body.w, body.h-BAR_HEIGHT)).list 位置，
         行数为整数行、上下各留 PICKER_PAD（与 docked_parts 的列表算法一致）
```

只暴露 `header: Rect` 与 `list: PickerParts`（`PickerParts` 复用 `crates/winc-app/src/layout/overlays.rs:105`，`row_at`/`row`/`visible` 都已有）。空列表时不画行，居中画提示。

## 交互接线

| 位置 | 改动 |
| --- | --- |
| `crates/winc-app/src/app.rs:441` | `Focus` 新增 `BookmarkDock`（列表焦点） |
| `crates/winc-app/src/app/fields.rs:18` | 新焦点归入"没有输入框"的 `None` 分支 |
| `crates/winc-app/src/app/input/keyboard.rs:198` | 分派到 `on_key_bookmark_dock`：`↑`/`↓`/`PageUp`/`PageDown`/`↩`/`Esc`（`Esc` 交回编辑区），其余忽略 |
| `crates/winc-app/src/app/input/keyboard.rs:1063` | `on_key_picker` 开头：`⌘↩` 且 `places.kind == Bookmarks` ⇒ `dock_bookmarks()`；其余不变 |
| `crates/winc-app/src/app/terminal.rs:123` | `HeaderHit` 新增 `BookmarkTab`、`BookmarkClose`、`BookmarkPopup`（面板头部「在浮窗中打开」） |
| `crates/winc-app/src/app/input/mouse/click.rs:531` | 清两处 `in_panel`；`BookmarkTab` → `show_docked_bookmarks`、`BookmarkClose` → `close_docked_bookmarks`、`BookmarkPopup` → `list_bookmarks`（浮窗，面板保持） |
| `crates/winc-app/src/app/input/mouse/target.rs:661` | `docked_part_at` 之后加 `bookmark_dock_part_at`（行命中）；`:1074` 的右键遮挡加 `Target::BookmarkDock(_)`；`:1171` 光标按行给默认箭头 |
| `crates/winc-app/src/app/input/mouse.rs:183` | 滚轮先看 `bookmark_dock_part_at`，命中时 `scroll_bookmarks_dock(dy)` |
| 浮窗按钮 | `App::places_dock_button()` 按 `layout.picker` 的 `PickerParts::places(...).footer` 右端算出矩形（只在 `kind == Bookmarks && picker.open` 时给）；`target.rs` 的 `Target::Picker` 分支与 `hover_at` 先看它，命中时执行 `dock_bookmarks()`；`Hover::PlacesDock` 加进 `crates/winc-app/src/app/hover.rs` 的工具提示清单与 `view/tooltip.rs` 的文案 |
| `crates/winc-app/src/view/editor/places.rs:178` | 底栏文字右侧留出按钮宽度；书签浮窗时画按钮图标 `icons::panel` |

## 绘制

- 新文件 `crates/winc-app/src/view/workspace/bookmark_dock.rs`：
  `draw_dock(app, frame)`：标题行（`t!("editor-places-bookmarks")`、`places.origin`、`view.places.kind.count(total)`）→ 分隔线 → `PlacesView::of(places, hits, selected, hover, scroll)` + `draw_rows`；空列表居中 `t!("editor-bookmark-none")`。
- `crates/winc-app/src/view/terminal.rs:105` 的 `draw_panel`：把 `search = app.docked_search_shown()` 换成 `let panel = app.docked_panel()`（`enum PanelDock { Search, Bookmarks }`）；
  `panel_group` 的过滤、`search_group == Some(at)` 时只画 `draw_header`、末尾按 `panel` 调 `draw_dock` 的分支全部按 `panel` 泛化。
  面板头部（`:695`、`:726`、`:798`）用 `panel` 决定让位的一个按钮槽、图标（Search 用 `icons::external`、Bookmarks 用 `icons::float_window`）与 `HeaderHit`；`docked` 为真时禁用「移到编辑器标签」。
- `crates/winc-app/src/view/terminal/tabs.rs`：新增 `draw_bookmark_tab`（与 `draw_search_tab` 同构，label 用 `t!("workspace-bookmarks-dock-tab")`），在 `draw_header_tabs` 里紧接其后绘制，返回剩余区域；激活态看 `docked_bookmark_shown()`，关闭按钮的命中计入 `HeaderHit::BookmarkClose`。

## 文案（zh-CN 与 en-US 同步）

| 键 | zh-CN | en-US |
| --- | --- | --- |
| `workspace-bookmarks-dock-tab` | 书签 | Bookmarks |
| `workspace-bookmarks-dock-button` | 在底部显示 | Show at Bottom |
| `workspace-bookmarks-popup-button` | 在浮窗中打开 | Show in Floating Window |

空状态复用 `editor-bookmark-none`、数量复用 `editor-places-bookmarks-count`、标题复用 `editor-places-bookmarks`。

## 关键决策与取舍

1. **状态独立，不复用 `Picker`**：`relayout` 在换标签时关浮窗（`window.rs:330`），而本需求恰恰要跟随换标签；复用会让两套语义打架，也会把 `places.is_some()` 的十几处既有判断（浮窗几何、右键、滚动）全部改写。代价是多一份小结构，收益是浮窗与定义/用法零回归。
2. **列表按当前文档派生，不存快照**：用户已确认要跟随当前标签。用 `(doc.id, doc.revision, bookmark_lines)` 做签名，既覆盖换标签、增删书签，也覆盖编辑导致的行移动与该行内容变化；签名没变时不重建，`Places::widest_label` 的测量缓存仍然有效。
3. **按钮放浮窗底栏而不是标题行**：标题行已有数量与小字文件名的排版，再塞按钮会挤压；底栏只有一行路径，右侧留出按钮最省事，且只在书签浮窗出现，不会让定义/用法的底栏变形。
4. **标签固定排在「搜索」之后**：保持既有「搜索」标签的位置不变，避免回归；两者互斥显示，但可同时处于 docked 状态。
5. **只在 Primary 第一栏**：与搜索一致（`crates/winc-app/src/view/terminal.rs:105` 只处理第一个 Primary 分栏）；分栏、右侧面板里的书签标签不在本期范围。
6. **`Esc` 只交回焦点、不关标签**：与 `on_key_search_dock` 一致（`crates/winc-app/src/app/input/keyboard.rs:695`），关标签走标签上的关闭按钮，避免误触把钉住的面板关掉。
7. **不持久化**：与搜索的 `docked` 一致（`SearchDialog` 的 `Default`，不进配置）。

## 兼容与风险

| 风险 | 处置 |
| --- | --- |
| 面板标签与终端标签栏挤在一起，窄面板下放不下 | 沿用 `draw_search_tab` 的 `TAB_SQUEEZED` 与 `0.4 * area.w` 上限；两个面板标签各自独立收缩，终端标签仍可横向滚动 |
| `draw_panel` 的分栏过滤改动可能影响搜索 | 以 `docked_panel()` 返回值分流，Search 分支保持原样；`search_dialog.docked` 的相关测试（`crates/winc-app/src/app/snapshot/workspace/search_dialog.rs:136`、`:433`）继续跑 |
| `in_panel` 有 5 处清理点，漏一处会出现"点了终端但书签还盖着" | 把两处清理收进 `App::terminal_tab_show()` 之类的小函数，5 个调用点都改调它；A5 用例覆盖 |
| `sync_bookmark_dock` 在绘制里调用，可能每帧重算 | 先比签名，再重建；书签数量是个位到几十条 |
| 新 `Focus` 变体漏进某个穷尽 `match` | 编译期会报；注意 `fields.rs:18`、`keyboard.rs:198`、`ime.rs` |
| 浮窗底栏按钮与既有行命中冲突 | 按钮矩形只在书签浮窗且底栏内给，命中先于行判断；`places` 其它种类返回 `None` |

## 验证

- 新增 `crates/winc-app/src/app/snapshot/workspace/bookmark_dock.rs`（8 项，覆盖 A1–A8），在 `crates/winc-app/src/app/snapshot/workspace.rs` 注册 `mod bookmark_dock;`。
- 既有回归：`snapshot/editor/editing.rs:489`（书签增删/跳转/会话）、`snapshot/workspace/search_dialog.rs:136`（搜索 dock）、`snapshot/terminal/tabs.rs` 一类的标签栏用例。
- 结果见 `prd.md` 的「验证结果」：`winc-app` 1406 项通过，fmt 通过，clippy 对本 crate 通过（本机 clippy 版本差异导致的两处既有告警已在 PRD 里说明），workspace 全量只剩 `winc-pty --test shells` 的 3 个既有 Python 环境用例失败。

## 实施结果与设计的差异（落地后补记）

| 设计 | 落地 |
| --- | --- |
| `sync_bookmark_dock` 重建 `Places` | 在 `crates/winc-app/src/app/editor/definition.rs` 加了 `Places::bookmarks(origin, items)` 构造函数；`relative_name` 放宽为 `pub(in crate::app)` |
| 面板内的命中类型 | 用 `BookmarkDockPart { Header, Row(usize), Body }`（`Target::BookmarkDock` / `Hover::BookmarkDock`），比原计划的"只有行"多一个标题行，用于把焦点给列表 |
| 浮窗按钮几何 | 抽成自由函数 `dock_button(footer)`，绘制（`view/editor/places.rs`）与命中（`places_dock_button`）共用，淡出中的影子也能画出按钮 |
| 5 处 `in_panel` 清理 | 收成 `App::show_terminal_content()`，4 个调用点改调它；另在 `show_docked_search` 里补上对书签面板的互斥 |
| 两个面板标签的绘制 | `view/terminal/tabs.rs` 抽成 `PanelTab { Search, Bookmarks }` + `draw_panel_tab`，避免重复也避开 9 参数的 clippy 告警 |
| 关闭一个面板标签 | 面板是否一起收起改为"既没有终端、也没有另一个面板标签"才收起（`close_docked_search` / `close_docked_bookmarks` 各加一条判断） |
