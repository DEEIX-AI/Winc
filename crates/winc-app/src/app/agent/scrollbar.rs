//! Auto-hiding overlay scrollbar reveal state for the Agent panel.
//!
//! Hidden by default so stationary chat reading stays uncluttered; appears on
//! explicit mouse/trackpad scroll, holds for [`SCROLLBAR_HOLD`], then fades out.

use std::time::{Duration, Instant};

/// Duration the scrollbar remains visible after scrolling stops.
pub(super) const SCROLLBAR_HOLD: Duration = Duration::from_millis(800);
/// Fade-in duration when scrolling begins.
pub(super) const SCROLLBAR_SHOW: Duration = Duration::from_millis(150);
/// Fade-out duration after the hold deadline expires.
pub(super) const SCROLLBAR_HIDE: Duration = Duration::from_millis(300);

/// Tracks hold timing and opacity tweening for a macOS-style overlay scrollbar.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ScrollbarReveal {
    hold_until: Option<Instant>,
    from: f32,
    to: f32,
    start: Option<Instant>,
    duration: Duration,
}

impl ScrollbarReveal {
    /// Reveals the scrollbar for [`SCROLLBAR_HOLD`] from `now`.
    pub(super) fn on_scroll(&mut self, now: Instant, animate: bool) {
        self.hold_until = Some(now + SCROLLBAR_HOLD);
        self.retarget(now, 1.0, SCROLLBAR_SHOW, animate);
    }

    /// Advances the hold timer at `now`, returning `(next_wake, needs_redraw)`.
    pub(super) fn tick(&mut self, now: Instant, animate: bool) -> (Option<Instant>, bool) {
        let Some(until) = self.hold_until else {
            return (None, false);
        };
        if now < until {
            return (Some(until), false);
        }
        self.hold_until = None;
        self.retarget(now, 0.0, SCROLLBAR_HIDE, animate);
        (None, true)
    }

    /// Returns current scrollbar opacity in `0.0..=1.0`, settling any expired hold.
    pub(super) fn opacity_at(&mut self, now: Instant, animate: bool) -> f32 {
        self.tick(now, animate);
        if !animate {
            self.start = None;
            self.from = self.to;
            return self.to.clamp(0.0, 1.0);
        }
        let value = self.value_at(now);
        if self
            .start
            .is_some_and(|start| now.saturating_duration_since(start) >= self.duration)
        {
            self.start = None;
            self.from = self.to;
        }
        value
    }

    /// Returns whether an opacity fade tween is still active at `now`.
    pub(super) fn animating_at(&self, now: Instant) -> bool {
        self.start
            .is_some_and(|start| now.saturating_duration_since(start) < self.duration)
    }

    /// Immediately resets the scrollbar back to its hidden state.
    pub(super) fn hide(&mut self) {
        *self = Self::default();
    }

    fn value_at(&self, now: Instant) -> f32 {
        let Some(start) = self.start else {
            return self.to.clamp(0.0, 1.0);
        };
        if self.duration.is_zero() {
            return self.to.clamp(0.0, 1.0);
        }
        let linear = (now.saturating_duration_since(start).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - linear).powi(3);
        (self.from + (self.to - self.from) * eased).clamp(0.0, 1.0)
    }

    fn retarget(&mut self, now: Instant, to: f32, full: Duration, animate: bool) {
        if !animate {
            self.from = to;
            self.to = to;
            self.start = None;
            self.duration = Duration::ZERO;
            return;
        }
        if (self.to - to).abs() < f32::EPSILON {
            return;
        }
        let current = self.value_at(now);
        let distance = (to - current).abs();
        if distance > 0.01 {
            self.from = current;
            self.to = to;
            self.start = Some(now);
            self.duration = full.mul_f32(distance);
        } else {
            self.from = to;
            self.to = to;
            self.start = None;
            self.duration = Duration::ZERO;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_hidden_with_no_pending_timer() {
        let now = Instant::now();
        let mut bar = ScrollbarReveal::default();
        assert_eq!(bar.opacity_at(now, true), 0.0);
        assert!(!bar.animating_at(now));
        assert_eq!(bar.tick(now, true), (None, false));
    }

    #[test]
    fn fades_in_holds_and_fades_out_smoothly() {
        let t0 = Instant::now();
        let mut bar = ScrollbarReveal::default();
        bar.on_scroll(t0, true);
        assert!(bar.animating_at(t0));
        assert_eq!(bar.opacity_at(t0, true), 0.0);

        let mid_in = t0 + Duration::from_millis(75);
        let v_in = bar.opacity_at(mid_in, true);
        assert!(v_in > 0.0 && v_in < 1.0, "expected mid fade-in, got {v_in}");
        assert!(bar.animating_at(mid_in));

        let shown = t0 + SCROLLBAR_SHOW;
        assert_eq!(bar.opacity_at(shown, true), 1.0);
        assert!(!bar.animating_at(shown));
        assert_eq!(bar.tick(shown, true), (Some(t0 + SCROLLBAR_HOLD), false));

        let expired = t0 + SCROLLBAR_HOLD;
        assert_eq!(bar.tick(expired, true), (None, true));
        assert!(bar.animating_at(expired));

        let mid_out = expired + Duration::from_millis(150);
        let v_out = bar.opacity_at(mid_out, true);
        assert!(
            v_out > 0.0 && v_out < 1.0,
            "expected mid fade-out, got {v_out}"
        );
        assert!(bar.animating_at(mid_out));

        let hidden = expired + SCROLLBAR_HIDE;
        assert_eq!(bar.opacity_at(hidden, true), 0.0);
        assert!(!bar.animating_at(hidden));
    }

    #[test]
    fn rescrolling_during_fade_out_reverses_from_current_opacity() {
        let t0 = Instant::now();
        let mut bar = ScrollbarReveal::default();
        bar.on_scroll(t0, true);
        let expired = t0 + SCROLLBAR_HOLD;
        assert_eq!(bar.tick(expired, true), (None, true));

        let mid_out = expired + Duration::from_millis(150);
        let before_rescroll = bar.opacity_at(mid_out, true);
        assert!(before_rescroll > 0.0 && before_rescroll < 1.0);

        bar.on_scroll(mid_out, true);
        let at_rescroll = bar.opacity_at(mid_out, true);
        assert!((at_rescroll - before_rescroll).abs() < 1e-4);
        assert_eq!(
            bar.tick(mid_out, true),
            (Some(mid_out + SCROLLBAR_HOLD), false)
        );
        assert_eq!(bar.opacity_at(mid_out + SCROLLBAR_SHOW, true), 1.0);
    }

    #[test]
    fn hide_and_non_animated_mode_snap_without_tweening() {
        let t0 = Instant::now();
        let mut bar = ScrollbarReveal::default();
        bar.on_scroll(t0, true);
        assert!(bar.animating_at(t0));
        bar.hide();
        assert_eq!(bar.opacity_at(t0, true), 0.0);
        assert!(!bar.animating_at(t0));

        bar.on_scroll(t0, false);
        assert_eq!(bar.opacity_at(t0, false), 1.0);
        assert!(!bar.animating_at(t0));
        assert_eq!(bar.tick(t0 + SCROLLBAR_HOLD, false), (None, true));
        assert_eq!(bar.opacity_at(t0 + SCROLLBAR_HOLD, false), 0.0);
        assert!(!bar.animating_at(t0 + SCROLLBAR_HOLD));
    }
}
