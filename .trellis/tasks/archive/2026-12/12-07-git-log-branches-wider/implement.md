# 实施：Git 日志分支面板放宽拖动上限

## 执行记录（2026-12-07）

- 第一版按「放宽上限」把 `BRANCHES_RANGE` 由 `(140.0, 480.0)` 改为 `(140.0, 640.0)`；用户反馈 640 仍不够，改为 `(140.0, 1000.0)`，注释同步写明上限的来由（留出各层缩进后仍写得下很长的远程分支名；实际可见上限还受列表、详情最小宽度限制）。
- `crates/winc-app/src/app/git/log/tests.rs`：新增 `the_branch_panel_can_be_dragged_past_its_default_width`，断言 1600 宽编辑区里详情收起时请求 1000 得到 1000、请求 1400 仍是 1000；详情并排时请求 1400 得到 940（1600−360−300）；1200 宽且详情并排时得到 540。
- 验证：`cargo test -p winc-app --lib` → 1492 passed / 0 failed / 35 ignored；`cargo fmt --check` 通过。

## 有序清单

1. 改 `BRANCHES_RANGE` 上限并补注释（`app/git/log/parts.rs`）。
2. 补几何单测（`app/git/log/tests.rs`）。
3. `cargo test -p winc-app --lib`、`cargo fmt --check`。

## 验证命令

```sh
cargo test -p winc-app --lib
cargo fmt --check
```

## 遗留

- 实际能到的宽度是 `min(1000, 编辑区宽度 − 660)`（详情并排）或 `min(1000, 编辑区宽度 − 360)`（详情收起）：窗口约 1970 / 1670 宽以下时，先撞到的是列表和详情的最小宽度，不是 1000。要在这之下的窗口里也拖到 1000，需要改并排布局（详情在分支面板占宽时排到列表下方），本次未做。
