# 设计：blame 行标注与提交底色

## 总体结构

绘制仍集中在一处：`view/editor/area/gutter.rs::draw_blame_cell`。四个调用方（编辑区、差异两侧、
三栏审阅、单栏合并）只把「这次画哪一行、y 是多少、有没有第一段」告诉它，底色槽位与文字格式由
上层算好、由它统一画。这样行为在所有追溯栏中天然一致。

```
Blame { commits, lines }
        │  app::git::blame::band_slots 逐行算好槽位（同提交同槽、相邻撞槽换下一个）
        ▼
Entry { blame, bands: Arc<[u8]> }        ← 随追溯结果缓存，O(1) 取用
        │
        ▼
draw_blame_cell
  ├─ 底色：bands[line] == UNCOMMITTED ? palette.diff_modified.word
  │                                   : palette.blame_bands[slot]
  ├─ 悬停：hover == index 时叠 palette.hover
  └─ 文字：date_text(time, offset) + " " + author，过长截短
```

## 配色（`theme.rs`）

- `Palette` 新增字段：

  ```rust
  /// 逐行追溯一栏里各提交的底色，按提交号散列取一项；深色主题叠得浓一些。
  pub blame_bands: [Color; BLAME_BANDS],
  ```

- 在 `Palette::build(tokens)` 中推算，`pub(crate) const BLAME_BANDS: usize = 8`：

  ```rust
  const BLAME_BAND_HUES: [u32; BLAME_BANDS] = [
      0x3B82F6, 0x22A06B, 0xC08A1E, 0x8B5CF6, 0x0E8FB8, 0xD4574F, 0xC04A8E, 0x7D8C2A,
  ];
  const fn blame_bands(card: Color, dark: bool) -> [Color; BLAME_BANDS] {
      let t = if dark { 0.18 } else { 0.12 };
      // 逐个 mix(hue, card, t)，不透明
  }
  ```

  色相取蓝、绿、琥珀、紫、青、砖红、品红、橄榄八个方向，彼此不重叠；按主题深浅以 0.18 / 0.12
  的比例叠在 `t.card` 上。走 `build` 的好处是内置主题与用户自定义主题都自动得到同一套逻辑，且
  `theme/tests.rs` 的 `build(tokens) == palette` 断言继续成立。

- 散列只负责「提交 → 基础槽位」：

  ```rust
  pub(crate) fn blame_slot(oid: &str) -> usize // (FNV-1a(oid) >> 32) % BLAME_BANDS
  ```

  取散列高位：FNV-1a 的低位对「只有一处字符不同」的提交号分布很差（实测 254 个这类提交号全落在
  同一个槽位）。

## 相邻不同色：`band_slots`（`app/git/blame.rs`）

散列只能保证「同一提交同色」，不能保证相邻两块不同色。因此在追溯结果到达（或按改动原地平移后）
时逐行算一次槽位，随结果缓存在 `Entry.bands: Arc<[u8]>`：

```rust
pub(crate) const UNCOMMITTED_BAND: u8 = u8::MAX;
fn band_slots(blame: &Blame) -> Vec<u8>
```

- 连续且提交号相同的行共享一个槽位；
- 新的一块取 `blame_slot(oid)`；若它与**上面一块实际用的槽位**相同，就换到下一个槽位；
- 未提交的行记 `UNCOMMITTED_BAND`，并把「上面一块」清空：下面的提交不必再为它让色；
- 比较上一块用的是它**实际**的槽位而不是基础槽位，避免「A、B 撞槽时 B 让色，A 又按 B 的基础槽位
  再让一次」的连锁错误。

O(行数) 计算一次；绘制时每行 O(1)。坏处是同一提交若在两块里分别与不同提交相撞，两块可能不同色
（很少见）。这比「相邻两块同色」可接受：每块内部仍然一致，块的边界始终分得开。

## 日期与文字（`app/git/log/time.rs`、`gutter.rs`）

- 新增 `pub(crate) fn date_text(time: i64, offset: i64) -> String`：把 `time + offset` 换算成公历
  日期，输出 `yyyy/mm/dd`（与本地化无关，沿用 `civil_from_days`）。
- 一行的文字：

  ```
  已提交：{date_text(time, offset)} {author}
  未提交：t!("editor-blame-uncommitted")        // 「未提交」/「Uncommitted」
  ```

- 字号仍用 `ui_small`；日期先画、作者在其后 4px 处另画，作者用
  `crate::view::truncate_end` 截短到栏内可用宽度（以 `…` 结尾）。内边距从原来的 `x+14` 改为
  `x+10`（旧色条去掉后不需要为它让位），右侧留 10。
- 颜色：整行统一 `text_muted`，悬停的提交 `text`；未提交的行同样（在浓一档的蓝色上仍清晰）。
- 未提交行的底色是 `palette.diff_modified.word`（与差异里「改动的字」同一档；浅色主题 `#BDCEEF`，
  深色主题约 `#3A4F6C`）。8 种提交底色都比它淡，未提交的行因此一眼可辨。

## 绘制调用点

| 位置 | 文件 | 变化 |
| --- | --- | --- |
| 编辑区 | `view/editor/area/gutter.rs` | 去掉 `blame_ages`、`self.now`；从 `Screen.bands` 取槽位 |
| 差异两侧 / 未提交的更改 | `view/diff/blame.rs` | 去掉 `ages` 与 `now`；按侧取 `blame_of_key` + `blame_bands_of_key` |
| 三栏审阅 | `view/git/merge.rs` | 同上 |
| 编辑区上下文 | `view/editor/area.rs` | `Screen` 去掉 `ages`、`now`，加 `bands`；`now` 只留给行尾当前行追溯 |
| 追溯结果缓存 | `app/git/blame.rs` | `Entry` 加 `bands`；新增 `blame_bands` / `blame_bands_of_key` |

`draw_blame_cell` 的新参数：

```rust
pub(in crate::view) fn draw_blame_cell(
    app: &App,
    frame: &mut Frame<'_>,
    (blame, bands, hover): (&Blame, &[u8], Option<u32>),
    line: usize,
    column: Rect,
    (top, height, label_y): (f32, f32, Option<f32>),
)
```

- `top`/`height`：底色矩形（自动换行时跨若干显示行）。
- `label_y`：这一显示行是整行的第一段时给出，文字画在这里；后几段为 `None`（避免折行重复写）。
- 旧的 3px 色条与 `strength`（按 `blame_ages` 新旧取色）整体删除，`blame_ages` 不再导出。

## 宽度

- `REVIEW_BLAME_W`：120 → 150。`yyyy/mm/dd` 约 62 逻辑像素，120 减去两侧内边距只剩约 36 给作者，
  几乎没有可用名字；150 后有约 66。
- `BLAME_W = 176`、`DIFF_BLAME_W = 160` 不变。

## 测试

- `time.rs`：`date_text` 的世界时、东八区、西八区跨日、闰年样例。
- `theme/tests.rs`：8 个槽位的颜色互不相同、都看得出与编辑区底色不同；`blame_slot` 稳定且在范围内。
- `app/git/blame/tests.rs`：构造散列撞槽的两个提交，`band_slots` 让相邻块换槽；同一提交隔着别的
  块仍同槽；未提交的行是 `UNCOMMITTED_BAND`。
- `app/snapshot/git/blame.rs`（离屏渲染，cfg(unix)）：
  - 同一提交连续两行（现有 `blame_repo` 的第 0、1 行）在追溯栏中**都有文字像素**（回归：不得只在
    首行写）；
  - 逐行检查：同提交的相邻行像素相同、不同提交的相邻行像素不同；
  - 改成未提交的行底色为 `diff_modified.word`，且有「未提交」文字；
  - 现有断言（栏宽、悬停提示、点击跳日志、diff 三处开关）保持通过。
- 人工核对：`WINC_SNAPSHOT_DIR=… cargo test -p winc-app --lib shoot_blame -- --ignored` 生成
  `blame-light.png`、`blame-dark.png`，检查可读性与色板。

## 取舍

- **缓存槽位 vs 每帧扫描**：块序编号要保证任意相邻块不同色就得知道前面有几块；逐帧从文件开头数
  在长文件上会很慢。改为在追溯结果到达时算一次、随结果缓存，绘制 O(1)。
- **散列 + 上一块实际槽位规避**：不能 100% 保证「同一提交在所有块里同色」，但能 100% 保证相邻
  两块不同色（视觉上最要紧的一条），且不需要跨块回溯。
- **不透明底色**：与 `theme::shade` 的差异底色一致，像素断言稳定；主题背景图（「幕」系列）在
  编辑区本来就由卡片色覆盖，不会因此丢失层次。
- **不加设置项**：按用户要求一次改到位，不引入新的配置分支。
