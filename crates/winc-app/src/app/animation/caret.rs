//! 主光标的移动动画：光标从上一位置滑到新位置。
//!
//! 曲线和时长分两种样式：Snappy 在开始的一小段时间里走过大半距离，之后缓缓停住；Gliding 沿整段距离
//! 平滑移动。移动途中再次移动时，从当前画面上的位置继续走向新目标；接连的移动逐次缩短时长。
//!
//! 位置由绘制时算出的光标矩形给出（见 `view::editor`），本模块只负责状态和插值。视口滚动、换行或布
//! 局变化时目标随之改变：光标停在原处时随文字直接移动；移动途中的目标跟着视口走。
//!
//! 普通编辑区和 Markdown 预览的输入另有 [`InputCaretGlide`]：目标随打字、输入法组字和提交不断
//! 改变，光标以指数阻尼追过去，不与这里的固定时长移动混用。

use std::time::{Duration, Instant};

use cpui_render::Rect;
use winc_config::SmoothCaret;
use winc_editor::DocumentId;

use super::*;

/// 一次光标移动的时长（毫秒）。
///
/// 取 120 ms：短于侧栏等过渡，
/// 连续按键时不会明显滞后。
pub(in crate::app) const CARET_MOVE: Duration = Duration::from_millis(120);

/// 接连的移动依次缩短时长，最少缩到完整时长的这一比例。
const MIN_URGENCY: f32 = 0.2;

/// 接连的移动中每一次的时长乘以这一比例。
const URGENCY_DECAY: f32 = 0.8;

/// 判断两个光标位置是否画在同一处（逻辑像素）。
///
/// 小于一个像素的差别看不出来；目标每帧重新计算，不能因此把动画当成被滚动打断。
const SAME_SPOT: f32 = 0.1;

/// 主光标所在的文档和位置；它改变时开始一次新的移动。
///
/// 位置在编辑区是字符偏移，在 Markdown 预览中是原文的字节偏移。两者不会同时绘制，切换显示
/// 方式时清除动画状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CaretKey {
    doc: DocumentId,
    pos: usize,
}

/// 光标在屏幕上的位置，以及它所在的文档和位置（见 [`CaretKey`]）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct CaretTarget {
    key: CaretKey,
    rect: Rect,
    /// 视口是否正随这次光标移动平滑滚动（跳转、居中光标）：目标会逐帧移动，移动中的
    /// 光标应跟着它走，而不是直接跳到目标。
    follow_scroll: bool,
}

impl CaretTarget {
    /// 返回文档 `doc` 中位置 `pos`（见 [`CaretKey`]）处的光标矩形 `rect`。
    pub(crate) fn new(doc: DocumentId, pos: usize, rect: Rect, follow_scroll: bool) -> Self {
        Self {
            key: CaretKey { doc, pos },
            rect,
            follow_scroll,
        }
    }
}

/// 主光标的移动动画。
#[derive(Debug, Clone, Copy)]
pub(crate) struct CaretMotion {
    /// 光标所在的文档和位置。
    key: CaretKey,
    /// 动画起点和当前目标（逻辑像素）。
    from: Rect,
    to: Rect,
    /// 动画时钟。
    clock: Clock,
    /// 上一次移动开始后的一段完整时长：其间开始的移动算作接连的移动。
    run: Option<Clock>,
    /// 接连移动时缩短的时长比例；隔了一段完整时长后再移动时恢复为 1。
    urgency: f32,
    /// 是否正在移动。
    moving: bool,
}

impl CaretMotion {
    /// 返回停在 `target` 处的状态。
    fn at(target: CaretTarget) -> Self {
        Self {
            key: target.key,
            from: target.rect,
            to: target.rect,
            clock: Clock::new(CARET_MOVE),
            run: None,
            urgency: 1.0,
            moving: false,
        }
    }

    /// 是否正在移动。
    pub(super) fn moving(&self) -> bool {
        self.moving && !self.clock.done()
    }

    /// 按本帧的光标目标推进，返回本帧要绘制的矩形。
    ///
    /// 位置改变时从当前画面上的位置开始新的移动；同一光标的目标随跳转的平滑滚动移动时保持
    /// 进度跟过去，光标没动而视口滚动（滚轮、滚动条）或布局变化时直接画在新位置；换了文档
    /// 时直接跳到目标。
    fn advance(&mut self, target: CaretTarget, style: SmoothCaret) -> Rect {
        self.settle();
        if self.key == target.key {
            if same_spot(self.to, target.rect) {
                return self.painted(style);
            }
            if self.moving && target.follow_scroll {
                // 跳转的平滑滚动带着目标走：保持进度跟过去，不重新计时。
                self.to = target.rect;
                return self.painted(style);
            }
            // 光标没动，或只是滚轮滚动、换行、布局变化：直接画在新位置。
            *self = CaretMotion::at(target);
            return target.rect;
        }
        if self.key.doc != target.key.doc {
            // 换了文档：直接到新位置。
            *self = CaretMotion::at(target);
            return target.rect;
        }

        // 光标移动到了新的位置：从当前画面上的位置继续滑过去。即使视口同时滚动（跳到视野之外
        // 的行），也从原来的位置滑向新位置。上一次移动开始后一段完整时长之内的移动一次比
        // 一次短，按住按键时不会一直追不上输入，也不会走完一次就回到完整时长。
        let from = self.painted(style);
        let urgency = match self.run.filter(|run| !run.done()) {
            Some(_) => (self.urgency * URGENCY_DECAY).max(MIN_URGENCY),
            None => 1.0,
        };
        self.key = target.key;
        self.to = target.rect;
        self.run = Some(Clock::new(CARET_MOVE));
        self.urgency = urgency;
        if same_spot(from, target.rect) {
            // 画面上的位置没有变（光标之前的文字变了）：不必滑动。
            self.from = target.rect;
            self.moving = false;
            return target.rect;
        }
        self.from = from;
        self.clock = Clock::new(CARET_MOVE.mul_f32(urgency));
        self.moving = true;
        from
    }

    /// 返回当前画面上的光标矩形。
    fn painted(&self, style: SmoothCaret) -> Rect {
        let t = ease(style, self.clock.linear());
        Rect::new(
            self.from.x + (self.to.x - self.from.x) * t,
            self.from.y + (self.to.y - self.from.y) * t,
            self.to.w,
            self.to.h,
        )
    }

    /// 动画已经结束时把光标停在目标处。
    pub(super) fn settle(&mut self) {
        if self.clock.done() {
            self.moving = false;
            self.from = self.to;
        }
    }
}

/// 返回时间曲线在 `progress`（0 到 1）处的进度。
///
/// 曲线：Snappy 是先快后慢的解析曲线，Gliding 是
/// `cubic-bezier(0.25, 0.1, 0.25, 1.0)` 的近似。`Off` 不播放动画，因此直接到终点。
pub(in crate::app) fn ease(style: SmoothCaret, progress: f32) -> f32 {
    let t = progress.clamp(0.0, 1.0);
    let eased = match style {
        SmoothCaret::Off => 1.0,
        SmoothCaret::Snappy => {
            let root = t.cbrt();
            3.0 * root - 3.0 * root * root + t
        }
        SmoothCaret::Gliding => t * ((((-5.4 * t + 17.6) * t - 20.6) * t + 9.0) * t + 0.4),
    };
    // 近似曲线在端点上的舍入误差不应让光标越过终点。
    eased.clamp(0.0, 1.0)
}

/// 返回两个光标位置是否画在同一处。
fn same_spot(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() <= SAME_SPOT && (a.y - b.y).abs() <= SAME_SPOT
}

/// 输入滑行的时间常数（秒）：Gliding 为 36 ms，约 108 ms 到达 95%。
const INPUT_GLIDE_TAU: f32 = 0.036;

/// Snappy 的输入滑行时间常数（秒）：比 Gliding 快，与两种样式的差别一致。
const INPUT_GLIDE_TAU_SNAPPY: f32 = 0.024;

/// 每一帧最多按这么久推进输入滑行（秒）：界面停顿后重新绘制时不会一次走完。
const INPUT_GLIDE_MAX_DT: f32 = 0.25;

/// 与目标相差小于这个距离（逻辑像素）时直接吸附，结束滑行。
const INPUT_GLIDE_SNAP: f32 = 0.2;

/// 目标跳得比这个距离（逻辑像素）更远时直接到位，不滑过整段距离。
const INPUT_GLIDE_JUMP: f32 = 640.0;

/// 输入光标的滑行：竖线从画面上的位置追向最新的输入目标。
///
/// 普通编辑区和 Markdown 预览共用核心，各自保存状态；目标每帧重新计算，指数趋近，连续打字、
/// 输入法组字和提交都在同一份状态上继续，不重新计时。只跟随竖线，文字、组字和块仍在排版
/// 位置绘制。
#[derive(Debug, Clone, Copy)]
pub(crate) struct InputCaretGlide {
    /// 光标所在的文档和字符/字节位置；换文档或换光标位置时不再继续输入。
    doc: DocumentId,
    pos: usize,
    /// 画面上的位置和这一帧的目标（逻辑像素）。
    current: Rect,
    target: Rect,
    /// 上一次推进的时刻。
    at: Instant,
    /// 是否还需要继续追目标；吸附后为假。
    moving: bool,
}

impl InputCaretGlide {
    /// 从画面位置 `from` 开始，追向 `target`。
    ///
    /// 第一次推进（`dt` 为 0）保持 `from` 不动，下一帧才开始移动；两者本来就在一处或相距超过
    /// [`INPUT_GLIDE_JUMP`] 时直接停在目标处。
    fn at(doc: DocumentId, pos: usize, target: Rect, from: Rect, now: Instant) -> Self {
        let moving = Self::moves(from, target);
        Self {
            doc,
            pos,
            current: if moving { from } else { target },
            target,
            at: now,
            moving,
        }
    }

    /// 按 `now` 和目标 `target` 推进一帧，返回本帧要画的位置。
    ///
    /// 换了文档、样式为 `Off` 或目标相距超过 [`INPUT_GLIDE_JUMP`] 时直接停在目标处；否则按
    /// 指数阻尼趋近，高度同样趋近，宽度直接取目标宽度。与目标相差小于 [`INPUT_GLIDE_SNAP`]
    /// 时吸附并结束。
    fn advance_at(
        &mut self,
        doc: DocumentId,
        pos: usize,
        target: Rect,
        style: SmoothCaret,
        now: Instant,
    ) -> Rect {
        let jumped = doc != self.doc
            || style == SmoothCaret::Off
            || distance(self.current, target) > INPUT_GLIDE_JUMP;
        if jumped {
            *self = Self::at(doc, pos, target, target, now);
            return target;
        }
        self.pos = pos;
        // 只有在滑行中的状态才累计时间。已吸附的状态会保留到下一帧被普通动画清掉；如果
        // 两次输入之间隔着一段空闲，这段空闲不能算进下一次输入，否则第一帧就会跳过去。
        let dt = if self.moving {
            now.saturating_duration_since(self.at)
                .as_secs_f32()
                .min(INPUT_GLIDE_MAX_DT)
        } else {
            0.0
        };
        self.at = now;
        self.target = target;
        if dt > 0.0 {
            let tau = match style {
                SmoothCaret::Snappy => INPUT_GLIDE_TAU_SNAPPY,
                SmoothCaret::Gliding | SmoothCaret::Off => INPUT_GLIDE_TAU,
            };
            let alpha = 1.0 - (-dt / tau).exp();
            self.current.x += (target.x - self.current.x) * alpha;
            self.current.y += (target.y - self.current.y) * alpha;
            self.current.h += (target.h - self.current.h) * alpha;
            // 竖线宽度固定，直接取目标，避免动画中途变宽、变窄。
            self.current.w = target.w;
        }
        if settled(self.current, target) {
            self.current = target;
            self.moving = false;
        } else {
            self.moving = true;
        }
        self.current
    }

    /// 返回从 `from` 到 `target` 是否值得滑行：不在吸附范围内，也没有远到直接跳过去。
    pub(crate) fn moves(from: Rect, target: Rect) -> bool {
        !settled(from, target) && distance(from, target) <= INPUT_GLIDE_JUMP
    }

    /// 返回滑行状态所属的文档。
    pub(crate) fn document(&self) -> DocumentId {
        self.doc
    }

    /// 是否还在追目标。
    pub(crate) fn moving(&self) -> bool {
        self.moving
    }

    /// 返回这一帧的目标矩形。
    #[cfg(test)]
    pub(crate) fn target(&self) -> Rect {
        self.target
    }

    /// 返回画面上的矩形。
    pub(crate) fn current(&self) -> Rect {
        self.current
    }

    /// 返回滑行状态是否仍属于文档 `doc` 中的光标 `pos`。
    ///
    /// 输入期间视口滚动或块过渡会让目标矩形移动，但光标位置不变；这种目标漂移应继续
    /// 跟随。方向键和点击会改变 `pos`，此时交回普通移动动画。
    pub(crate) fn same_caret(&self, doc: DocumentId, pos: usize) -> bool {
        self.doc == doc && self.pos == pos
    }

    /// 把计时拨到距当前 `elapsed` 之前，测试中不等待实际时间。
    #[cfg(test)]
    pub(in crate::app) fn seek(&mut self, elapsed: Duration) {
        self.at = Instant::now()
            .checked_sub(elapsed)
            .unwrap_or_else(Instant::now);
    }
}

/// 返回两个矩形左上角的距离（逻辑像素）。
fn distance(a: Rect, b: Rect) -> f32 {
    (b.x - a.x).hypot(b.y - a.y)
}

/// 返回两个矩形是否已经近到可以直接吸附（逻辑像素）。
fn settled(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() < INPUT_GLIDE_SNAP
        && (a.y - b.y).abs() < INPUT_GLIDE_SNAP
        && (a.h - b.h).abs() < INPUT_GLIDE_SNAP
}

impl App {
    /// 返回光标移动的动画方式；`editor.smoothCaretMovement` 没写时不播放动画。
    pub(crate) fn smooth_caret(&self) -> SmoothCaret {
        self.config.smooth_caret_movement.unwrap_or_default()
    }

    /// 按本帧的光标目标推进移动动画，返回本帧要绘制的光标矩形。
    ///
    /// `target` 是绘制时算出的光标位置。位置改变时从当前画面上的位置开始新的移动；同一位置
    /// 的目标随视口滚动时，移动中的光标保持进度跟过去，停下的光标直接画在新位置；换了文档或
    /// 光标不在屏幕上（状态已被清除）时直接跳到目标。
    pub(crate) fn advance_caret(&mut self, target: CaretTarget) -> Rect {
        let style = self.smooth_caret();
        if style == SmoothCaret::Off {
            self.motion.caret_motion = None;
            return target.rect;
        }
        let Some(motion) = &mut self.motion.caret_motion else {
            self.motion.caret_motion = Some(CaretMotion::at(target));
            return target.rect;
        };
        motion.advance(target, style)
    }

    /// 按本帧的预览输入目标推进输入滑行，返回本帧要绘制的光标矩形。
    ///
    /// 输入开始时从上一帧画出的光标位置接上（见 `Motions` 的 `preview_caret_last`），之后每帧
    /// 计算目标，连续输入在同一个状态上继续。样式为 Off 或关闭了动态效果时清除状态，直接画在
    /// 目标处；已在目标处时不保留状态。
    pub(crate) fn advance_preview_input_caret(&mut self, target: CaretTarget) -> Rect {
        let style = self.smooth_caret();
        if style == SmoothCaret::Off || !self.animations_on() {
            self.motion.preview_input_caret = None;
            return target.rect;
        }
        let now = Instant::now();
        if let Some(glide) = self.motion.preview_input_caret.as_mut() {
            return glide.advance_at(target.key.doc, target.key.pos, target.rect, style, now);
        }
        let from = self.motion.preview_caret_last.unwrap_or(target.rect);
        let glide = InputCaretGlide::at(target.key.doc, target.key.pos, target.rect, from, now);
        let rect = glide.current();
        // 已在目标处或跳得太远时不必保留状态，下一帧直接按目标绘制。
        self.motion.preview_input_caret = glide.moving().then_some(glide);
        rect
    }

    /// 按本帧的编辑区输入目标推进输入滑行，返回本帧要绘制的光标矩形。
    ///
    /// 与预览版本相同，但上一帧位置带文档：换文档时不接着旧文档的位置滑。状态与预览分开，
    /// 分栏时编辑区与预览可能同时绘制。
    pub(crate) fn advance_editor_input_caret(&mut self, target: CaretTarget) -> Rect {
        let style = self.smooth_caret();
        if style == SmoothCaret::Off || !self.animations_on() {
            self.motion.editor_input_caret = None;
            return target.rect;
        }
        let now = Instant::now();
        if let Some(glide) = self.motion.editor_input_caret.as_mut() {
            return glide.advance_at(target.key.doc, target.key.pos, target.rect, style, now);
        }
        let from = self
            .motion
            .editor_caret_last
            .filter(|(doc, _)| *doc == target.key.doc)
            .map_or(target.rect, |(_, rect)| rect);
        let glide = InputCaretGlide::at(target.key.doc, target.key.pos, target.rect, from, now);
        let rect = glide.current();
        // 已在目标处或跳得太远时不必保留状态，下一帧直接按目标绘制。
        self.motion.editor_input_caret = glide.moving().then_some(glide);
        rect
    }

    /// 本帧没有继续绘制预览的输入滑行：清除预览的输入状态、版本缓存和上一帧位置。
    pub(crate) fn preview_input_hidden(&mut self) {
        self.motion.preview_input_caret = None;
        self.motion.preview_input_revision = None;
        self.motion.preview_caret_last = None;
    }

    /// 本帧没有画出主光标：清除移动动画、输入滑行和上一帧的位置，下一次出现在新位置。
    pub(crate) fn caret_hidden(&mut self) {
        self.motion.caret_motion = None;
        self.motion.editor_input_caret = None;
        self.motion.editor_caret_last = None;
        self.preview_input_hidden();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(n: u64) -> DocumentId {
        DocumentId(n)
    }

    fn caret(x: f32, y: f32) -> Rect {
        Rect::new(x, y, 2.0, 16.0)
    }

    /// 从 `now` 开始，先按 dt=0 推进一步：这一帧保持原位，之后才开始移动。
    fn started(target: Rect, from: Rect, style: SmoothCaret, now: Instant) -> InputCaretGlide {
        let mut glide = InputCaretGlide::at(document(1), 0, target, from, now);
        glide.advance_at(document(1), 0, target, style, now);
        glide
    }

    #[test]
    fn the_input_glide_continues_only_for_the_same_caret() {
        let now = Instant::now();
        let glide = InputCaretGlide::at(document(1), 7, caret(10.0, 20.0), caret(0.0, 20.0), now);
        assert!(glide.same_caret(document(1), 7));
        assert!(!glide.same_caret(document(2), 7));
        assert!(!glide.same_caret(document(1), 8));

        // 视口滚动或块过渡只移动目标，不改变光标位置：继续滑行。
        let mut glide = glide;
        glide.advance_at(
            document(1),
            7,
            caret(30.0, 40.0),
            SmoothCaret::Gliding,
            now + Duration::from_millis(16),
        );
        assert!(glide.same_caret(document(1), 7));
    }

    #[test]
    fn the_input_glide_follows_the_exponential_curve() {
        let now = Instant::now();
        let from = caret(0.0, 20.0);
        let target = caret(600.0, 20.0);
        let mut glide = InputCaretGlide::at(document(1), 0, target, from, now);
        // 第一次推进 dt=0：仍是画面上的旧位置。
        assert_eq!(
            glide.advance_at(document(1), 0, target, SmoothCaret::Gliding, now),
            from
        );
        let at16 = glide.advance_at(
            document(1),
            0,
            target,
            SmoothCaret::Gliding,
            now + Duration::from_millis(16),
        );
        let share16 = at16.x / target.x;
        assert!((0.30..0.42).contains(&share16), "{share16}");
        let at36 = glide.advance_at(
            document(1),
            0,
            target,
            SmoothCaret::Gliding,
            now + Duration::from_millis(36),
        );
        let share36 = at36.x / target.x;
        assert!((0.57..0.69).contains(&share36), "{share36}");
        let at108 = glide.advance_at(
            document(1),
            0,
            target,
            SmoothCaret::Gliding,
            now + Duration::from_millis(108),
        );
        let share108 = at108.x / target.x;
        assert!((0.90..0.98).contains(&share108), "{share108}");
        assert!(at108.x < target.x);
    }

    #[test]
    fn snappy_input_glide_is_faster_than_gliding() {
        let now = Instant::now();
        let from = caret(0.0, 20.0);
        let target = caret(600.0, 20.0);
        let mut snappy = started(target, from, SmoothCaret::Snappy, now);
        let mut gliding = started(target, from, SmoothCaret::Gliding, now);
        let at = now + Duration::from_millis(16);
        let snappy = snappy.advance_at(document(1), 0, target, SmoothCaret::Snappy, at);
        let gliding = gliding.advance_at(document(1), 0, target, SmoothCaret::Gliding, at);
        assert!(snappy.x > gliding.x, "{snappy:?} {gliding:?}");
    }

    #[test]
    fn a_new_document_or_a_far_target_lands_immediately() {
        let now = Instant::now();
        let mut glide = started(
            caret(100.0, 20.0),
            caret(0.0, 20.0),
            SmoothCaret::Snappy,
            now,
        );
        let moved = glide.advance_at(
            document(2),
            0,
            caret(300.0, 20.0),
            SmoothCaret::Snappy,
            now + Duration::from_millis(16),
        );
        assert_eq!(moved, caret(300.0, 20.0));
        assert!(!glide.moving());

        // 目标跳得比 640 逻辑像素更远：不滑过整段距离。
        let far = InputCaretGlide::at(document(1), 0, caret(700.0, 20.0), caret(0.0, 20.0), now);
        assert!(!far.moving());
        assert_eq!(far.current(), caret(700.0, 20.0));
        // 正好 640 仍然滑行。
        let near = InputCaretGlide::at(document(1), 0, caret(640.0, 20.0), caret(0.0, 20.0), now);
        assert!(near.moving());
    }

    #[test]
    fn a_changed_target_continues_from_the_painted_position() {
        let now = Instant::now();
        let first = caret(100.0, 20.0);
        let second = caret(300.0, 20.0);
        let mut glide = started(first, caret(0.0, 20.0), SmoothCaret::Gliding, now);
        let mid = glide.advance_at(
            document(1),
            0,
            first,
            SmoothCaret::Gliding,
            now + Duration::from_millis(16),
        );
        assert!(mid.x > 0.0 && mid.x < first.x);
        let next = glide.advance_at(
            document(1),
            0,
            second,
            SmoothCaret::Gliding,
            now + Duration::from_millis(20),
        );
        assert!(next.x > mid.x && next.x < second.x, "{next:?} {mid:?}");
        assert_eq!(glide.target(), second);
    }

    #[test]
    fn the_input_glide_snaps_to_the_target() {
        let now = Instant::now();
        let target = caret(40.0, 20.0);
        let mut glide = started(target, caret(0.0, 20.0), SmoothCaret::Snappy, now);
        for step in 1..=60 {
            glide.advance_at(
                document(1),
                0,
                target,
                SmoothCaret::Snappy,
                now + Duration::from_millis(step * 16),
            );
        }
        assert!(!glide.moving());
        assert_eq!(glide.current(), target);

        // 相差不到 0.2 逻辑像素：直接停在目标处。
        let tiny = InputCaretGlide::at(
            document(1),
            0,
            Rect::new(0.15, 0.0, 2.0, 16.0),
            Rect::new(0.0, 0.0, 2.0, 16.0),
            now,
        );
        assert!(!tiny.moving());
        assert_eq!(tiny.current(), Rect::new(0.15, 0.0, 2.0, 16.0));
    }

    #[test]
    fn a_pause_after_settling_does_not_jump_on_the_next_input() {
        let now = Instant::now();
        let first = caret(40.0, 20.0);
        let mut glide = started(first, caret(0.0, 20.0), SmoothCaret::Gliding, now);
        for step in 1..=60 {
            glide.advance_at(
                document(1),
                0,
                first,
                SmoothCaret::Gliding,
                now + Duration::from_millis(step * 16),
            );
        }
        assert!(!glide.moving());
        assert_eq!(glide.current(), first);

        // 停顿一段时间后再次输入：下一帧保持上一帧位置，不能把空闲时间算进第一帧。
        let second = caret(80.0, 20.0);
        let at = now + Duration::from_millis(500);
        assert_eq!(
            glide.advance_at(document(1), 0, second, SmoothCaret::Gliding, at),
            first
        );
        assert!(glide.moving());
        let next = glide.advance_at(
            document(1),
            0,
            second,
            SmoothCaret::Gliding,
            at + Duration::from_millis(16),
        );
        assert!(next.x > first.x && next.x < second.x, "{next:?}");
    }

    #[test]
    fn a_long_pause_is_capped_at_a_quarter_second() {
        let now = Instant::now();
        let target = caret(600.0, 20.0);
        let mut glide = started(target, caret(0.0, 20.0), SmoothCaret::Gliding, now);
        // 10 秒只按 0.25 秒推进：还差约 0.6 逻辑像素，尚未吸附。
        let painted = glide.advance_at(
            document(1),
            0,
            target,
            SmoothCaret::Gliding,
            now + Duration::from_secs(10),
        );
        assert!(painted.x > 590.0 && painted.x < target.x, "{painted:?}");
        assert!(glide.moving());
    }
}
