# Git 日志分支面板放宽拖动上限

## Goal

Git 面板（提交历史）左侧分支面板写得下长分支名：默认 200 宽、拖动右边缘最多到 480。分支按 `/` 排成树后，缩进两三层（每层 `TREE_INDENT`＝16）再加图标与留白，`origin/dev_expand_and_collapse_git` 这类远程分支名在默认宽度下只能看到十几字，拖到上限也只写得下 40 字出头。把拖动上限放宽到 1000（按用户要求，先做了 640 一版，反馈仍不够宽后改为 1000），长名字拖宽后能完整写出。

## 已确认事实（仓库取证）

- 面板宽度上下限：`crates/winc-app/src/app/git/log/parts.rs:52` 的默认宽度 `BRANCHES_W = 200.0`，`:58` 的 `BRANCHES_RANGE = (140.0, 1000.0)`（原 `(140.0, 480.0)`）；排版在 `log_parts`（`:204`）里 `clamp(min, max)` 后再按 `editor.w - LIST_MIN - details_need` 收窄。
- 拖右边缘改宽度：`Drag::LogBranches`（`crates/winc-app/src/app/input/mouse/drag.rs:302`）把鼠标位移累加到 `git.log.branches_w`，随后回读 `log_parts().branches_w` 保存，所以存下来的宽度就是排版允许的宽度；双击右边缘恢复默认（`crates/winc-app/src/app/input/mouse/click.rs:438`）。
- 行内文字起算点：`arrow_x`（`crates/winc-app/src/view/git/log/files.rs:325`）＋图标与 `LABEL`（同文件 `:330`，20），再加 `ROW_PAD` 与面板右侧留白；缩进与图标占掉约 70~90 宽。名字放不下时在截断处淡出，鼠标停着展开全名（`crates/winc-app/src/view/git/log/branches.rs:44`）。
- 有效上限还受最小宽度约束：详情栏并排时留 `LIST_MIN = 360` 与 `DETAILS_MIN = 300`（同文件 `:30`、`:17`）。编辑区 1600 宽时最多到 940，1200 宽时只剩 540。

## Requirements

- **R1 上限**：拖动后分支面板的最大宽度由 480 放宽到 1000；最小宽度 140 与默认宽度 200 不变。
- **R2 不越界**：1000 仍是硬上限，请求更宽时按上限收住；提交列表、详情栏的最小宽度继续优先生效（`log_parts` 的 `.min(...)` 不变），因此宽窗口里实际可能落在 1000 以内的 `编辑区宽度 − 660`。
- **R3 回归**：几何单测固定四种情形（详情收起时按请求、超上限收住、详情并排时 940、窄编辑区 540），防止上限被改回去。

## Acceptance Criteria

- [x] AC1 `BRANCHES_RANGE` 的上限为 1000，`BRANCHES_W` 仍为 200、下限仍为 140。
- [x] AC2 编辑区宽 1600、详情收起时，请求 1000 得到 1000 宽的面板；请求 1400 仍得到 1000。
- [x] AC3 编辑区宽 1600、详情并排时，请求 1400 得到 940（＝1600−360−300），未被 1000 覆盖。
- [x] AC4 编辑区宽 1200、详情并排时，请求 1400 得到 540（＝1200−360−300）。
- [x] AC5 `cargo test -p winc-app --lib` 全绿，`cargo fmt --check` 通过。

## Out of Scope

- 默认宽度（200）不变，也不做成「按最长分支名自动适配」：只放宽上限。
- 详情栏在分支面板占宽时改到列表下方（会进一步抬高窄窗口下的有效上限）：未改动，需要时另行提出。
- 分支面板宽度的持久化：仍是本次会话内的状态（`git.log.branches_w`），未写入 `winc-config`。

## Open Questions

无。
