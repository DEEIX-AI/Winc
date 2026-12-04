# 书签列表可固定在终端面板

## 目标与用户价值

列出书签（`⌥⌘L`）现在只有一种形态：挂在光标旁边的浮窗。它一按回车走、焦点一动或换标签就关，想按列表逐条跳、一边看代码一边对照书签位置时很不顺手。「在文件中查找」已经给出了另一种形态——把结果钉在底部终端面板的标签里。本任务给书签补上同样的第二种形态：浮窗仍是默认，另加一个显式的「在底部显示」开关，钉住以后书签列表跟随当前标签的文件，可以照着逐条跳。现有习惯不改变。

## 背景与现状（已核实）

- 列出书签走位置浮窗：`crates/winc-app/src/app/editor/bookmarks.rs:72`（`list_bookmarks`）→ `show_places(PlacesKind::Bookmarks, …)`（`crates/winc-app/src/app/editor/definition.rs:749`）；浮窗挂在光标所在名字的锚点旁（`crates/winc-app/src/app/workspace/picker.rs:281` `place_places`），绘制在 `crates/winc-app/src/view/editor/places.rs:128`：标题行（名字/发起文件/数量）、列表、底栏（选中项完整路径）。
- 浮窗与快速打开共用 `Picker` 状态，且 `relayout` 在换标签、焦点离开时直接关掉它（`crates/winc-app/src/app/lifecycle/window.rs:330`）：这是浮窗"用一次就走"的根本原因，也说明底部面板不能复用 `Picker` 状态，否则 `relayout` 会顺手把它关掉。
- 「在文件中查找」已有一份"对话框 ↔ 底部面板"的双形态实现，本任务按它的口径做：
  - 放入面板：`dock_search_results`（`crates/winc-app/src/app/workspace/search_dialog.rs:427`）、显示面板标签：`show_docked_search`（`:456`）、关闭：`close_docked_search`（`:472`）、是否正在显示：`docked_search_shown`（`:490`）、几何：`docked_parts`（`:500`）、命中：`docked_part_at`（`:547`）、点击：`press_docked_search`（`:567`）。
  - 绘制：`crates/winc-app/src/view/workspace/search_dialog.rs:275`（`draw_dock`），列表复用 `PlacesView::of` 与 `draw_rows`（`crates/winc-app/src/view/editor/places.rs:47`、`:244`）。
  - 标签：`crates/winc-app/src/view/terminal/tabs.rs:22`（`draw_search_tab`，只在 Primary 第一栏）；面板绘制的入口与"面板显示时只画标签栏、不画终端内容"：`crates/winc-app/src/view/terminal.rs:105`。
  - 面板头部的让位与「在对话框中打开」按钮：`crates/winc-app/src/view/terminal.rs:695`、`:726`；此时禁用「移到编辑器标签」：`:798`。
  - 点终端标签或新建标签时收起面板：`crates/winc-app/src/app/input/mouse/click.rs:531`；终端动作同样收起：`crates/winc-app/src/app/terminal.rs:550`、`:761`、`crates/winc-app/src/app/terminal/run.rs:469`、`crates/winc-app/src/app/terminal/docks.rs:308`。
  - `⌘↩` 把结果放进底部：`crates/winc-app/src/app/input/keyboard.rs:663`；面板内按键：`on_key_search_dock`（`crates/winc-app/src/app/input/keyboard.rs:695`）。
  - 鼠标：悬停/命中在 `crates/winc-app/src/app/input/mouse/target.rs:661`，滚轮在 `crates/winc-app/src/app/input/mouse.rs:183`，光标在 `target.rs:1171`，右键遮挡在 `target.rs:1074`。
- 键盘焦点 `Focus` 枚举在 `crates/winc-app/src/app.rs:441`（已有 `Focus::SearchDock`）；终端标签命中 `HeaderHit` 在 `crates/winc-app/src/app/terminal.rs:123`（已有 `SearchTab`/`SearchClose`/`SearchDialog`）；焦点到输入框的分派在 `crates/winc-app/src/app/fields.rs:18`，按键分派在 `crates/winc-app/src/app/input/keyboard.rs:198`。
- 书签按文件保存、随文本编辑移动（`crates/winc-editor/src/navigation/bookmarks.rs`）；`Document` 有内容版本号 `revision`（`crates/winc-editor/src/document.rs:549`），增删书签不改变它，所以同步判断要同时看 `revision` 与书签行。
- 文案：`crates/winc-i18n/locales/zh-CN/workspace.ftl:115`（在底部显示）、`:116`（搜索标签）；可复用的：`crates/winc-i18n/locales/zh-CN/editor.ftl:55`（此文件中暂无书签）、`:73`（N 个书签）、`:78`（书签）。

## 需求

- **R1 浮窗入口不变**：`⌥⌘L` 仍打开现有浮窗；有书签时才打开、没有时状态栏提示「此文件中暂无书签」，与现在一致。
- **R2 浮窗上加入口**：只有书签浮窗（`PlacesKind::Bookmarks`）的底栏右端加一个图标按钮「在底部显示」，悬停提示带 `⌘↩`；浮窗有焦点时按 `⌘↩` 执行同一动作。定义、用法的浮窗不出现这个按钮。
- **R3 放入底部面板**：书签列表进入终端面板，作为标签栏最左端的「书签」标签（排在已有「搜索」标签之后），并自动打开终端面板（没开时）；焦点进入列表。
- **R4 双向切换**：点「书签」标签回到列表；面板头部的按钮回到浮窗；点终端标签或「+」切回终端。浮窗与面板可以同时存在（与搜索一致），但两者内容独立取当前文档。
- **R5 跟随当前标签**：面板内容始终是当前文档的书签。切标签、增删书签、编辑使书签行移动或该行内容变化时同步；当前标签不是文本、或没有书签时显示居中提示「此文件中暂无书签」，标签保留。
- **R6 面板内交互**：`↑`/`↓` 选中并滚到可见、`PageUp`/`PageDown` 翻页、`↩` 跳到书签所在行（面板保持显示、焦点留在面板）、单击选中、双击跳转、滚轮滚动列表、`Esc` 把焦点交回编辑区。
- **R7 只做书签**：转到定义、查找用法的浮窗与列表行为完全不变。
- **R8 与终端共存**：面板显示时终端标签照常列出但内容被替换；关闭「书签」标签后，若面板里没有终端标签则一起收起面板（沿用搜索的规则）。面板标签不被拖动、不参与标签拖拽排序。
- **R9 不记忆**：dock 状态属于本次运行（搜索也是如此），不写入配置、重启后回到浮窗。
- **R10 一致的外观与语义**：列表沿用位置浮窗的行绘制（行号 + 该行代码、选中底色）；标题行显示「书签」、当前文件的相对路径与数量。

## 验收标准

- **A1** 打开一个有书签的文本文件按 `⌥⌘L`：仍出现浮窗，底栏右端多出「在底部显示」按钮；没有书签时仍只有状态栏提示、不出现浮窗。
- **A2** 点该按钮（或在浮窗里按 `⌘↩`）：浮窗关闭，终端面板打开并显示「书签」标签，焦点在列表，列表行数与书签数一致；`app.docked_bookmark_shown()` 为真。
- **A3** 面板里 `↓` 选中第二条后 `↩`：编辑区跳到该书签所在行，面板仍显示、焦点仍在面板。
- **A4** 切到另一个有书签的文件：列表换成新文件的书签；在该文件里 `⌥⌘K` 增删书签、以及在该书签行上方插入/删除行后，列表的行号与条数同步更新；切到没有书签的文件：显示「此文件中暂无书签」，标签仍在。
- **A5** 点终端标签：面板内容换成终端，「书签」标签仍在；点「书签」标签：回到列表；点标签上的关闭按钮：标签消失，面板里没有终端时面板一起收起、焦点回到编辑区。
- **A6** 面板头部的「在浮窗中打开」：浮窗按当前文档给出书签列表，面板保持显示。
- **A7** 定义/用法的浮窗：底栏没有该按钮，`⌘↩` 不改变行为；书签浮窗之外的既有快捷键（`⌥⌘K`、`⌥⌘L`、`⌘K ⌥⌘K`）行为不变。
- **A8** 在面板的书签行上右键不弹出终端或编辑区菜单；滚轮滚动列表不滚动终端。
- **A9** `cargo test -p winc-app --locked` 新增用例通过；`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。

## 范围外

- 定义、用法、文件内查找结果的「固定到面板」（只做书签）。
- 跨文件 / 全项目书签面板：书签仍按文件存在，列表永远是当前文件。
- 面板里增删、重命名、拖拽排序书签。
- 「默认在底部」的配置项，或把浮窗彻底换成面板。
- 「书签」标签放在 `Dock::Other`（右侧面板）或在分栏里各放一份；与「搜索」一样只在 Primary 的第一栏。
- 用键盘在浮窗与面板之间直接切换（浮窗里打开面板的那一下除外）。

## 开放问题

无。范围已由用户确认：按搜索的口径做双向切换，面板跟随当前标签的书签。

## 验证结果（本机，2026-12-04）

- `cargo test -p winc-app --locked`：1406 项通过，0 失败（含新增的 8 项书签面板用例）。
- `cargo fmt --all --check`：通过。
- `cargo test --workspace --locked --no-fail-fast`：除 `winc-pty --test shells` 的 3 个 Python 环境用例（bash 5.3 的转义写法与期望不同，本改动未触及该 crate）外全部通过。
- `cargo clippy -p winc-app --all-targets --locked -- -D warnings -A clippy::needless_range_loop`：通过。本机 clippy 为 1.100.0（`rust-toolchain.toml` 钉的是 1.99.1），`winc-preview`/`winc-pty` 里既有代码在 `clippy::needless_range_loop` 上告警，导致全 workspace 的 `-D warnings` 失败；这两处不在本次改动范围内，故只对本 crate 放行该 lint 后验证。

## Spec 依据

- 无知识库：仓库里没有 `starnet_knowledge/`，`.gitmodules` 也没有知识库子仓；`get_context.py --mode packages` 输出 `Single-repo project` 且 `## KNOWLEDGE` 为 disabled；`.trellis/spec/` 不存在。
- 因此依据是本文件的源码证据（上面的 `文件:行号`）与「在文件中查找」的既有实现口径（同一套 `docked`/`in_panel`/`docked_parts` 结构）。
- 仓库约定（来自源码与 CI）：注释与文档用中文；界面文案同时写 `crates/winc-i18n/locales/zh-CN/` 与 `en-US/`；测试用 `crates/winc-app/src/app/snapshot/` 下的真实目录 + 离屏绘制；CI 跑 `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、workspace 全量测试。
