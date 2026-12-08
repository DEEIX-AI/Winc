# 实施计划：blame 行标注与提交底色

## 顺序

1. **主题**（`crates/winc-app/src/theme.rs`）
   - 加 `pub(crate) const BLAME_BANDS = 8`、`BLAME_BAND_HUES`、`const fn blame_bands(card, dark)`；
   - `Palette` 加 `blame_bands`，`build` 中填值；
   - 加 `pub(crate) fn blame_slot(oid)` 与私有的 FNV-1a（取散列高位取模）。
2. **槽位缓存**（`crates/winc-app/src/app/git/blame.rs`）
   - `Entry` 加 `bands: Arc<[u8]>`、`pub(crate) const UNCOMMITTED_BAND`；
   - `fn band_slots(blame)`：同提交同槽、相邻块撞槽换下一个、未提交用哨兵；随结果缓存；
   - 追溯结果到达与按改动平移后都重算；加 `blame_bands` / `blame_bands_of_key` 访问器。
3. **日期**（`crates/winc-app/src/app/git/log/time.rs`）
   - 加 `pub(crate) fn date_text(time, offset) -> String`（`yyyy/mm/dd`），附单元测试。
4. **绘制**（`crates/winc-app/src/view/editor/area/gutter.rs`）
   - 重写 `draw_blame_cell`：底色槽位、悬停、每行文字；参数改为 `(blame, bands, hover)` 与
     `(top, height, label_y)`；
   - `draw_blame` 去掉 ages，从 `Screen.bands` 取槽位；
   - 删 `blame_ages`。
5. **调用方**
   - `view/editor/area.rs`：`Screen` 去掉 `ages`、`now`，加 `bands`；
   - `view/diff/blame.rs`、`view/git/merge.rs`：按侧取追溯结果与槽位，按新签名传参；
   - `view/editor.rs` 的再导出更新。
6. **宽度**：`REVIEW_BLAME_W` 120 → 150；同步注释。
7. **测试**
   - `theme/tests.rs`：槽位颜色互不相同、`blame_slot` 稳定且在范围内；
   - `app/git/blame/tests.rs`：撞槽的相邻块换槽、同提交隔着别的块同槽、未提交哨兵；
   - `app/snapshot/git/blame.rs`：每行有文字、同提交相邻行同色、不同提交相邻行不同色、未提交色；
   - 更新受签名 / 宽度影响的既有断言。
8. **验证**
   - `cargo fmt --all --check`
   - `cargo check -p winc-app`
   - `cargo clippy -p winc-app --all-targets -- -D warnings`（见下方工具链说明）
   - `cargo test -p winc-app --lib`（首次编译测试二进制较久；本机约 27 秒跑完）
   - `WINC_SNAPSHOT_DIR=/tmp/winc-blame cargo test -p winc-app --lib shoot_blame -- --ignored --nocapture`
     后查看 `blame-light.png`、`blame-dark.png`。

## 验证命令

```bash
cd /mnt/_disk1/code/Winc.worktrees/dev_blame

cargo fmt --all --check
cargo check -p winc-app
cargo test -p winc-app --lib
cargo test -p winc-app --lib -- blame theme::tests

WINC_SNAPSHOT_DIR=/tmp/winc-blame \
  cargo test -p winc-app --lib shoot_blame -- --ignored --nocapture
```

**工具链说明**：本机是系统 rustc 1.100.1，仓库 `rust-toolchain.toml` 钉的 1.99.1 未安装（无
rustup），新版 clippy 会在**未改动**的 `winc-preview/src/markdown.rs` 上报
`clippy::needless_range_loop`。这是环境差异不是本次改动。跑本次改动的 lint 时：

```bash
cargo clippy -p winc-app --all-targets -- -D warnings -A clippy::needless_range_loop
```

## 风险文件与回滚点

- `crates/winc-app/src/view/editor/area/gutter.rs`：三条绘制路径共用，签名改动要一次改全，
  否则 `winc-app` 编译失败。回滚点：改动前的 `draw_blame_cell`。
- `crates/winc-app/src/theme.rs`：`Palette::build` 是 const fn，新增数组必须能在 const 中构造
  （只用 `Color::hex` / 本地 `mix`），不能引入运行时调用。
- `crates/winc-app/src/app/snapshot/git/diff.rs`：断言 `DIFF_BLAME_W` 的几何，本次不改该常量，
  预期不改；若改动该常量需同步这里与 `merge.rs`。
- 截图测试依赖系统字体与 `git`；缺少时测试会自行跳过（`git_app` 返回 `None`），不能当成通过。

## 提交前检查

- [x] 所有追溯栏都改了，没有残留 `blame_ages` / 旧 `now` 参数
- [x] `theme/tests.rs` 的 `build(tokens) == palette` 仍通过
- [x] 离屏测试覆盖 R1/R2 的回归点（含逐行相邻色检查）
- [x] 深/浅主题截图人工看过
- [ ] task 目录三件套齐备，收尾归档
