//! 主光标的移动动画：光标从上一位置滑到新位置。
//!
//! Elastic 四角弹簧的物理常数和追踪策略改编自 Zed 的 `cursor_animation.rs`，
//! Copyright 2022-2025 Zed Industries, Inc.，Apache-2.0；详见仓库根目录 NOTICE。
//!
//! Snappy 和 Gliding 对整体矩形做缓动；Elastic 让四个角分别以阻尼弹簧追随目标，产生类似 Zed 的
//! 拉伸和拖尾。位置由绘制时算出的光标矩形给出（见 `view::editor`），本模块只负责状态和插值。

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

/// 弹性光标单帧最多推进的时间，避免唤醒或卡顿后弹簧瞬移。
const MAX_FRAME_DURATION: Duration = Duration::from_millis(33);
const SPRING_RESET_EPSILON: f32 = 0.001;
const SPRING_ACTIVE_EPSILON: f32 = 0.01;
const CORNER_ACTIVE_DISTANCE: f32 = 0.5;
const SHORT_MOVE_THRESHOLD: f32 = 8.0;
const LEADING_SNAP_THRESHOLD: f32 = 0.5;
const ANIMATION_LENGTH_SECONDS: f32 = 0.125;
const SHORT_ANIMATION_LENGTH_SECONDS: f32 = 0.05;
const SNAP_ANIMATION_LENGTH_SECONDS: f32 = 0.02;
const ANIMATION_RESET_THRESHOLD_SECONDS: f32 = 0.075;
const MAX_TRAIL_DISTANCE_FACTOR: f32 = 100.0;
const RANK_TRAIL_FACTORS: [f32; 4] = [1.0, 0.9, 0.5, 0.3];
const RELATIVE_CORNERS: [(f32, f32); 4] = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct CaretPoint {
    x: f32,
    y: f32,
}

impl CaretPoint {
    fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    fn normalized(self) -> Self {
        let length = self.length();
        if length == 0.0 || !length.is_finite() {
            return Self::default();
        }
        Self {
            x: self.x / length,
            y: self.y / length,
        }
    }

    fn plus(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }

    fn minus(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct DampedSpring {
    position: f32,
    velocity: f32,
}

impl DampedSpring {
    fn update(&mut self, elapsed_seconds: f32, animation_length: f32) -> bool {
        if !elapsed_seconds.is_finite()
            || elapsed_seconds < 0.0
            || !animation_length.is_finite()
            || animation_length <= elapsed_seconds
            || self.position.abs() < SPRING_RESET_EPSILON
        {
            self.reset();
            return false;
        }
        if elapsed_seconds == 0.0 {
            return self.position.abs() >= SPRING_ACTIVE_EPSILON;
        }

        let angular_frequency = 4.0 / animation_length;
        let initial_position = self.position;
        let combined_velocity = self.position * angular_frequency + self.velocity;
        let decay = (-angular_frequency * elapsed_seconds).exp();
        self.position = (initial_position + combined_velocity * elapsed_seconds) * decay;
        self.velocity = decay
            * (-initial_position * angular_frequency
                - combined_velocity * elapsed_seconds * angular_frequency
                + combined_velocity);

        if !self.position.is_finite()
            || !self.velocity.is_finite()
            || self.position.abs() < SPRING_RESET_EPSILON
        {
            self.reset();
            return false;
        }
        self.position.abs() >= SPRING_ACTIVE_EPSILON
    }

    fn reset(&mut self) {
        self.position = 0.0;
        self.velocity = 0.0;
    }
}

#[derive(Debug, Clone, Copy)]
struct ElasticCorner {
    relative: CaretPoint,
    current: CaretPoint,
    target: CaretPoint,
    horizontal: DampedSpring,
    vertical: DampedSpring,
    animation_length: f32,
}

impl ElasticCorner {
    fn new(x: f32, y: f32) -> Self {
        Self {
            relative: CaretPoint { x, y },
            current: CaretPoint::default(),
            target: CaretPoint::default(),
            horizontal: DampedSpring::default(),
            vertical: DampedSpring::default(),
            animation_length: 0.0,
        }
    }

    fn destination(self, rect: Rect) -> CaretPoint {
        let center = CaretPoint {
            x: rect.x + rect.w / 2.0,
            y: rect.y + rect.h / 2.0,
        };
        CaretPoint {
            x: center.x + self.relative.x * rect.w,
            y: center.y + self.relative.y * rect.h,
        }
    }

    fn direction_alignment(self, rect: Rect) -> f32 {
        let travel = self.destination(rect).minus(self.current).normalized();
        let corner = self.relative.normalized();
        travel.x * corner.x + travel.y * corner.y
    }

    fn snap(&mut self, rect: Rect) {
        let destination = self.destination(rect);
        self.current = destination;
        self.target = destination;
        self.horizontal.reset();
        self.vertical.reset();
    }

    fn retarget(&mut self, rect: Rect, rank: usize) {
        let destination = self.destination(rect);
        let horizontal_jump = (destination.x - self.target.x) / rect.w.max(f32::EPSILON);
        let vertical_jump = (destination.y - self.target.y) / rect.h.max(f32::EPSILON);
        let jump = CaretPoint {
            x: horizontal_jump,
            y: vertical_jump,
        }
        .normalized();
        let corner = self.relative.normalized();
        let leading_alignment = jump.x * corner.x + jump.y * corner.y;
        let is_short_jump = horizontal_jump.abs() <= SHORT_MOVE_THRESHOLD
            && vertical_jump.abs() <= SPRING_RESET_EPSILON;
        let base_animation_length = if is_short_jump {
            ANIMATION_LENGTH_SECONDS.min(SHORT_ANIMATION_LENGTH_SECONDS)
        } else {
            ANIMATION_LENGTH_SECONDS
        };
        let reference_animation_length = if leading_alignment > LEADING_SNAP_THRESHOLD {
            SNAP_ANIMATION_LENGTH_SECONDS
        } else {
            base_animation_length * RANK_TRAIL_FACTORS[rank.min(3)]
        };
        self.animation_length = reference_animation_length;
        if self.animation_length > ANIMATION_RESET_THRESHOLD_SECONDS {
            self.horizontal.reset();
            self.vertical.reset();
        }
        self.target = destination;
        self.horizontal.position = destination.x - self.current.x;
        self.vertical.position = destination.y - self.current.y;
    }

    fn update(&mut self, elapsed_seconds: f32, max_trail_distance: f32) -> bool {
        if elapsed_seconds == 0.0 {
            return self.horizontal.position.abs() > CORNER_ACTIVE_DISTANCE
                || self.vertical.position.abs() > CORNER_ACTIVE_DISTANCE;
        }
        self.horizontal
            .update(elapsed_seconds, self.animation_length);
        self.vertical.update(elapsed_seconds, self.animation_length);
        self.horizontal.position = self
            .horizontal
            .position
            .clamp(-max_trail_distance, max_trail_distance);
        self.vertical.position = self
            .vertical
            .position
            .clamp(-max_trail_distance, max_trail_distance);
        self.current = CaretPoint {
            x: self.target.x - self.horizontal.position,
            y: self.target.y - self.vertical.position,
        };
        self.horizontal.position.abs() > CORNER_ACTIVE_DISTANCE
            || self.vertical.position.abs() > CORNER_ACTIVE_DISTANCE
    }
}

#[derive(Debug, Clone, Copy)]
struct ElasticMotion {
    key: CaretKey,
    corners: [ElasticCorner; 4],
    target_rect: Rect,
    last_frame_at: Instant,
    active: bool,
}

impl ElasticMotion {
    fn at(target: CaretTarget) -> Self {
        let rect = target.visual;
        let mut motion = Self {
            key: target.key,
            corners: RELATIVE_CORNERS.map(|(x, y)| ElasticCorner::new(x, y)),
            target_rect: rect,
            last_frame_at: Instant::now(),
            active: false,
        };
        motion.snap(rect);
        motion
    }

    fn moving(&self) -> bool {
        self.active
    }

    /// 从当前四角位置继续追踪新目标，不先跳回目标矩形。
    fn retarget_at(&mut self, target: CaretTarget) {
        let rect = target.visual;
        self.key = target.key;
        self.target_rect = rect;
        self.retarget(rect);
    }

    fn advance(&mut self, target: CaretTarget, follow_scroll: bool) {
        self.advance_at(target, follow_scroll, Instant::now());
    }

    fn advance_at(&mut self, target: CaretTarget, follow_scroll: bool, now: Instant) {
        let rect = target.visual;
        let elapsed = if self.active {
            now.checked_duration_since(self.last_frame_at)
                .unwrap_or_default()
                .min(MAX_FRAME_DURATION)
        } else {
            Duration::ZERO
        };
        self.last_frame_at = now;

        if (self.key.doc, self.key.pane) != (target.key.doc, target.key.pane) {
            *self = Self::at(target);
            return;
        }

        if self.key == target.key {
            if same_spot(self.target_rect, rect) {
                if self.active {
                    self.advance_corners(elapsed);
                }
                return;
            }
            if self.active && follow_scroll {
                let delta = CaretPoint {
                    x: rect.x - self.target_rect.x,
                    y: rect.y - self.target_rect.y,
                };
                if delta.length() > SAME_SPOT {
                    self.translate(delta);
                }
                self.target_rect = rect;
                self.advance_corners(elapsed);
                return;
            }
            *self = Self::at(target);
            return;
        }

        self.retarget_at(target);
        self.advance_corners(elapsed);
    }

    fn retarget(&mut self, rect: Rect) {
        let mut alignments: [(usize, f32); 4] =
            std::array::from_fn(|index| (index, self.corners[index].direction_alignment(rect)));
        alignments.sort_by(|left, right| left.1.total_cmp(&right.1));
        let mut ranks = [0; 4];
        for (rank, (index, _)) in alignments.into_iter().enumerate() {
            ranks[index] = rank;
        }
        for (index, corner) in self.corners.iter_mut().enumerate() {
            corner.retarget(rect, ranks[index]);
        }
        self.active = self
            .corners
            .iter()
            .any(|corner| corner.horizontal.position != 0.0 || corner.vertical.position != 0.0);
    }

    fn translate(&mut self, delta: CaretPoint) {
        for corner in &mut self.corners {
            corner.current = corner.current.plus(delta);
            corner.target = corner.target.plus(delta);
        }
    }

    fn advance_corners(&mut self, elapsed: Duration) {
        let max_trail_distance =
            self.target_rect.w.max(self.target_rect.h) * MAX_TRAIL_DISTANCE_FACTOR;
        let elapsed_seconds = elapsed.as_secs_f32();
        let mut active = false;
        for corner in &mut self.corners {
            active |= corner.update(elapsed_seconds, max_trail_distance);
        }
        self.active = active;
        if !self.active {
            self.snap(self.target_rect);
        }
    }

    fn snap(&mut self, rect: Rect) {
        for corner in &mut self.corners {
            corner.snap(rect);
        }
        self.target_rect = rect;
        self.active = false;
    }

    fn settle(&mut self) {
        if !self.active {
            self.snap(self.target_rect);
        }
    }

    fn corners(&self) -> [(f32, f32); 4] {
        self.corners
            .map(|corner| (corner.current.x, corner.current.y))
    }
}

/// 主光标所在的文档和位置；它改变时开始一次新的移动。
///
/// 位置在编辑区是字符偏移，在 Markdown 预览中是原文的字节偏移。两者不会同时绘制，切换显示
/// 方式时清除动画状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CaretKey {
    doc: DocumentId,
    /// 差异视图中光标所在的一侧和一段，其他视图中为 0。
    pane: usize,
    pos: usize,
}

/// 光标在屏幕上的位置，以及它所在的文档和位置（见 [`CaretKey`]）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct CaretTarget {
    key: CaretKey,
    rect: Rect,
    /// 光标竖线实际绘制矩形；Elastic 用四个角追随它，避免结束动画时跳动。
    visual: Rect,
    /// 视口是否正随这次光标移动平滑滚动（跳转、居中光标）：目标会逐帧移动，移动中的
    /// 光标应跟着它走，而不是直接跳到目标。
    follow_scroll: bool,
}

/// 本帧要绘制的光标。`corners` 仅在 Elastic 动画进行中有值。
#[derive(Debug, Clone, Copy)]
pub(crate) struct CaretShape {
    pub(crate) rect: Rect,
    pub(crate) corners: Option<[(f32, f32); 4]>,
}

impl CaretShape {
    fn rect(rect: Rect) -> Self {
        Self {
            rect,
            corners: None,
        }
    }
}

impl CaretTarget {
    /// 返回文档 `doc` 中位置 `pos`（见 [`CaretKey`]）处的光标矩形 `rect`。
    pub(crate) fn new(doc: DocumentId, pos: usize, rect: Rect, follow_scroll: bool) -> Self {
        Self {
            key: CaretKey { doc, pane: 0, pos },
            rect,
            visual: rect,
            follow_scroll,
        }
    }

    /// 指定实际绘制的竖线矩形；与 `rect` 不同时，`rect` 仅用于原有整体矩形动画。
    pub(crate) fn with_visual(mut self, visual: Rect) -> Self {
        self.visual = visual;
        self
    }

    /// 光标位于差异视图的 `pane`（见 [`CaretKey`]）：换到另一处时直接跳到目标。
    pub(crate) fn in_pane(mut self, pane: usize) -> Self {
        self.key.pane = pane;
        self
    }
}

/// 主光标的移动动画。
#[derive(Debug, Clone, Copy)]
pub(crate) struct CaretMotion {
    /// 光标所在的文档和位置。
    key: CaretKey,
    /// Elastic 模式下四角的弹簧状态；其他模式为 `None`。
    elastic: Option<ElasticMotion>,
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
            elastic: None,
            from: target.rect,
            to: target.rect,
            clock: Clock::new(CARET_MOVE),
            run: None,
            urgency: 1.0,
            moving: false,
        }
    }

    /// 返回以 `style` 显示的静止状态；Elastic 从当前实际绘制的竖线矩形开始。
    fn at_style(target: CaretTarget, style: SmoothCaret) -> Self {
        let mut motion = Self::at(target);
        if style == SmoothCaret::Elastic {
            motion.elastic = Some(ElasticMotion::at(target));
        }
        motion
    }

    /// 是否正在移动。
    pub(super) fn moving(&self) -> bool {
        self.elastic
            .as_ref()
            .map_or(self.moving && !self.clock.done(), ElasticMotion::moving)
    }

    /// 按本帧的光标目标推进，返回本帧要绘制的光标形状。
    ///
    /// 位置改变时从当前画面上的位置开始新的移动；同一光标的目标随跳转的平滑滚动移动时保持
    /// 进度跟过去，光标没动而视口滚动（滚轮、滚动条）或布局变化时直接画在新位置；换了文档
    /// 时直接跳到目标。
    fn advance(&mut self, target: CaretTarget, style: SmoothCaret) -> CaretShape {
        if style == SmoothCaret::Elastic {
            if self.elastic.is_none() {
                *self = Self::at_style(target, style);
                return CaretShape::rect(target.rect);
            }
            return self.advance_elastic(target, target.follow_scroll);
        }
        if self.elastic.is_some() {
            *self = Self::at(target);
            return CaretShape::rect(target.rect);
        }
        self.settle();
        if self.key == target.key {
            if same_spot(self.to, target.rect) {
                return CaretShape::rect(self.painted(style));
            }
            if self.moving && target.follow_scroll {
                // 跳转的平滑滚动带着目标走：保持进度跟过去，不重新计时。
                self.to = target.rect;
                return CaretShape::rect(self.painted(style));
            }
            // 光标没动，或只是滚轮滚动、换行、布局变化：直接画在新位置。
            *self = CaretMotion::at(target);
            return CaretShape::rect(target.rect);
        }
        if (self.key.doc, self.key.pane) != (target.key.doc, target.key.pane) {
            // 换了文档或差异的一侧、一段：直接到新位置。
            *self = CaretMotion::at(target);
            return CaretShape::rect(target.rect);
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
            return CaretShape::rect(target.rect);
        }
        self.from = from;
        self.clock = Clock::new(CARET_MOVE.mul_f32(urgency));
        self.moving = true;
        CaretShape::rect(from)
    }

    fn advance_elastic(&mut self, target: CaretTarget, follow_scroll: bool) -> CaretShape {
        let elastic = self
            .elastic
            .as_mut()
            .expect("调用方保证已初始化 Elastic 状态");
        elastic.advance(target, follow_scroll);
        let corners = elastic.moving().then(|| elastic.corners());
        self.key = target.key;
        self.to = target.rect;
        CaretShape {
            rect: target.rect,
            corners,
        }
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
        if let Some(elastic) = &mut self.elastic {
            elastic.settle();
            return;
        }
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
        SmoothCaret::Elastic => t,
    };
    // 近似曲线在端点上的舍入误差不应让光标越过终点。
    eased.clamp(0.0, 1.0)
}

/// 返回两个光标位置是否画在同一处。
fn same_spot(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() <= SAME_SPOT && (a.y - b.y).abs() <= SAME_SPOT
}

impl App {
    /// 返回光标移动的动画方式；`editor.smoothCaretMovement` 没写时不播放动画。
    pub(crate) fn smooth_caret(&self) -> SmoothCaret {
        self.config.smooth_caret_movement.unwrap_or_default()
    }

    /// 按本帧的光标目标推进移动动画，返回本帧要绘制的光标形状。
    ///
    /// `target` 是绘制时算出的光标位置。位置改变时从当前画面上的位置开始新的移动；同一位置
    /// 的目标随视口滚动时，移动中的光标保持进度跟过去，停下的光标直接画在新位置；换了文档或
    /// 光标不在屏幕上（状态已被清除）时直接跳到目标。
    pub(crate) fn advance_caret(&mut self, target: CaretTarget) -> CaretShape {
        let style = self.smooth_caret();
        if style == SmoothCaret::Off {
            self.motion.caret_motion = None;
            return CaretShape::rect(target.rect);
        }
        let Some(motion) = &mut self.motion.caret_motion else {
            self.motion.caret_motion = Some(CaretMotion::at_style(target, style));
            return CaretShape::rect(target.rect);
        };
        motion.advance(target, style)
    }

    /// 本帧没有画出主光标：清除移动动画，下一次移动直接出现在新位置。
    pub(crate) fn caret_hidden(&mut self) {
        self.motion.caret_motion = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elastic_animation_starts_from_current_caret_retargets_and_settles() {
        let start = Rect::new(10.0, 20.0, 2.0, 18.0);
        let start_bar = Rect::new(10.0, 21.0, 2.0, 16.0);
        let middle = Rect::new(60.0, 20.0, 2.0, 18.0);
        let middle_bar = Rect::new(60.0, 21.0, 2.0, 16.0);
        let end = Rect::new(120.0, 90.0, 2.0, 18.0);
        let end_bar = Rect::new(120.0, 91.0, 2.0, 16.0);
        let target = |pos, cell, bar| {
            CaretTarget::new(winc_editor::DocumentId(1), pos, cell, false).with_visual(bar)
        };

        let mut motion = CaretMotion::at_style(target(0, start, start_bar), SmoothCaret::Elastic);
        let first = motion.advance(target(1, middle, middle_bar), SmoothCaret::Elastic);
        assert_eq!(first.rect, middle);
        assert_eq!(
            first.corners,
            Some([(10.0, 21.0), (12.0, 21.0), (12.0, 37.0), (10.0, 37.0)])
        );

        let motion = motion.elastic.as_mut().unwrap();
        let now = Instant::now();
        motion.advance_at(target(1, middle, middle_bar), false, now);
        motion.advance_at(
            target(1, middle, middle_bar),
            false,
            now + Duration::from_millis(16),
        );
        let before = motion.corners();
        motion.advance_at(
            target(2, end, end_bar),
            false,
            now + Duration::from_millis(16),
        );
        assert_eq!(before, motion.corners());

        for frame in 2..120 {
            motion.advance_at(
                target(2, end, end_bar),
                false,
                now + Duration::from_millis(frame * 16),
            );
            if !motion.moving() {
                break;
            }
        }
        assert!(!motion.moving());
        assert_eq!(
            motion.corners(),
            [(120.0, 91.0), (122.0, 91.0), (122.0, 107.0), (120.0, 107.0)]
        );
    }

    #[test]
    fn elastic_style_round_trips_config_value() {
        assert_eq!(
            SmoothCaret::from_value("elastic"),
            Some(SmoothCaret::Elastic)
        );
        assert_eq!(SmoothCaret::Elastic.as_str(), "elastic");
        assert!(SmoothCaret::ALL.contains(&SmoothCaret::Elastic));
    }
}
