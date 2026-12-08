# blame 行标注与提交底色

## Goal

把逐行追溯（Git blame）一栏改成 IntelliJ IDEA annotate 的样子：**每一行**都写出
`yyyy/mm/dd 作者`，并用**按提交区分的底色**把同一提交的连续行归成一块，使一屏之内能直接看出
每一行是谁、什么时候改的，以及相邻的改动段落在哪里。

## 背景与已确认事实

- 追溯一栏由 `crates/winc-app/src/view/editor/area/gutter.rs` 的 `draw_blame_cell` 统一绘制，
  编辑区行号栏、差异两侧（`view/diff/blame.rs`）、三栏审阅（`view/git/merge.rs`）共用。
- 现状（`draw_blame_cell`）：同一次提交连续的多行**只在第一行**写作者和相对时间（`blame_time`：
  「今天」「N 分钟前」「10月20日」），其余行只有左侧一条 3px 色条，按提交新旧取强调色的深浅；
  鼠标指着的提交整块铺一层 `p.hover`。
- 每行的归属在 `Blame { commits, lines }` 中：`lines[行号]` 是 `commits` 的下标；尚未提交的行是
  单独的 `uncommitted` 提交（`app/git/blame.rs::shifted`）。
- `BlameCommit` 带 `author`、`time`（Unix 秒）、`offset`（作者时区与 UTC 的差）、`oid`。
- 追溯一栏的宽度是常量：编辑区 `BLAME_W = 176`（`app/git/blame.rs`）、差异两侧
  `DIFF_BLAME_W = 160`（`app/diff.rs`）、三栏审阅 `REVIEW_BLAME_W = 120`（`app/git/blame.rs`）。
- 颜色都来自 `Palette`（`theme.rs`），由 `Palette::build(tokens)` 从每个主题的 `Tokens` 推算；
  `theme/tests.rs` 断言 `build(tokens)` 与预编译的 `palette` 一致。
- 离屏渲染测试在 `app/snapshot/`：`paint()` 绘制一帧，`pixel()` 取像素，`near()` 比色，
  `shoot()`/`WINC_SNAPSHOT_DIR` 可导出 PNG；`git/blame.rs` 已有 `blame_annotates_lines_...` 和
  忽略的 `shoot_blame` 截图测试。
- 仓库没有知识库子仓库（`starnet_knowledge/`、`.gitmodules` 均不存在），规范以 `.trellis/spec`
  与仓库既有代码风格为准。

## 需求

- **R1 每行标注**：追溯一栏的每一行都写 `yyyy/mm/dd 作者`，不再只在同一提交的第一行写。
  - 日期用提交作者时区（`commit.time + commit.offset`）的日历日，固定 `yyyy/mm/dd`，不随界面语言
    变成「2024年12月1日」。
  - 作者名过长时按可用宽度截短并以 `…` 结尾；日期优先完整显示。
- **R2 提交底色**：同一次提交的行（连续或分散出现）用同一种底色；不同提交用不同底色，相邻两块
  的提交不同时**必须**不同色。
  - 底色要淡，不压过语法高亮；深色、浅色主题各自取合适的浓度，自定义主题同样生效。
  - 尚未提交的行用「已修改」颜色里更浓的一档（`diff_modified.word`），文字为「未提交」；这一档与
    8 种提交底色在深浅上区分得开（实测浅色主题 `#BDCEEF`、深色主题约 `#3A4F6C`）。
- **R3 悬停**：指着一个提交时，它所有的行底色略提亮、文字加深；悬停提示内容与点击跳转到日志
  的行为不变。
- **R4 去掉旧色条**：删除左侧 3px 的新旧深浅色条及其 `blame_ages` 计算（与 R2 的底色重复）。
- **R5 覆盖所有追溯栏**：编辑区、差异两侧、三栏审阅、「未提交的更改」中的追溯栏行为一致；
  三栏审阅追溯栏从 120 加宽到 150，放得下日期，编辑区 176、差异 160 不变。
- **R6 不改动**：行尾「当前行追溯」说明、悬停提示正文、`git blame` 的取数与重算策略、配置项。

## 验收标准

- [x] 打开一个多提交文件，追溯栏的**每一行**都能看到 `yyyy/mm/dd 作者`；同一次提交的连续行都
      有文字（不是只有首行）。
- [x] 相邻两行来自不同提交时，两行的底色不同；同一提交的所有行底色相同。
- [x] 未提交的行写「未提交」，底色与已提交的提交底色明显不同。
- [x] 深色、浅色主题下文字在底色上都清晰可读，底色不盖过语法高亮。
- [x] 悬停某提交时该提交所有行提亮/文字加深，提示仍显示提交号、说明、作者与时间；点击仍跳到日志。
- [x] 差异标签两侧、三栏审阅、「未提交的更改」的追溯栏同样生效；三栏审阅加宽后仍放得下日期。
- [x] `cargo fmt --all --check`、`cargo check -p winc-app`、`cargo clippy -p winc-app --all-targets`
      通过（clippy 需 `-A clippy::needless_range_loop`：本机 rustc 1.100 比仓库钉的 1.99 新，该告警
      在未改动的 `winc-preview` 上）；相关离屏测试与单元测试通过。

## 不在范围内

- 行尾「当前行追溯」（`git.inlineBlame`）的样式与内容。
- 悬停提示的排版与内容。
- 追溯结果的获取、缓存、停止输入后重算的策略。
- 新增设置项（例如开关底色）。
- 自动按文件名/作者名调整追溯栏宽度。

## 关键决策

- **按提交着色**，不是按行交替着色，也不是按提交新旧取深浅：用户要的是 IDEA annotate 的块感，
  新旧信息已在悬停提示与日志中。
- **底色由主题推算**：在 `Palette::build` 中从固定色相表按主题深/浅叠在编辑区底色上，得到不透明
  底色，既保证自定义主题一致，又避免半透明叠色在像素断言里不稳定。
- **去掉旧色条**，避免与底色表达同一件事。
- **三栏审阅加宽到 150**：`yyyy/mm/dd` 约占 62 逻辑像素，120 的栏在日期之后几乎没有作者名的位置。

## 风险

- 悬停与滚动时每帧逐行绘制，底色查找必须 O(1)：槽位在追溯结果到达时算一次并缓存，绘制只查表。
- 底色是主题的一部分：新增 `Palette` 字段会让所有主题重新推算，`theme/tests.rs` 的一致性测试
  必须仍然通过。
- 「相邻两块不同色」靠缓存里逐块比较上一块实际用的槽位来保证；代价是同一提交若在两块里分别与
  不同提交撞槽，两块可能不同色（很少见，块内部仍一致）。

## Spec 依据

- 规范根：`.trellis/spec`（仓库目前没有该目录）与仓库既有约定；没有知识库子仓库。
- 已探测：`starnet_knowledge/` 不存在；`git config -f .gitmodules --get-regexp path` 无输出；
  `get_context.py --mode packages` 报 `Single-repo project`、`Status: disabled`。
- 产品/模块事实以仓库代码为准（见「背景与已确认事实」）。
