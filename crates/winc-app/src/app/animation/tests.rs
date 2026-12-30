//! 动画测试所用的固定时钟，以及过渡曲线的取值。

use super::*;

impl Clock {
    /// 创建已用时间固定为 `at` 的时钟，仅用于测试。
    pub(in crate::app) fn frozen(at: Duration, duration: Duration) -> Clock {
        Clock {
            frozen: Some(at),
            ..Clock::new(duration)
        }
    }
}

/// 按钮更换图标：开始时只有旧图标，结束时只有新图标且回到原大；途中旧图标只剩小半个时新
/// 图标已经露出来，交接处两者不透明度之和不为零；新图标放大时略微过冲。
#[test]
fn icon_swap_hands_over_without_a_blank_moment() {
    let close = |a: f32, b: f32| (a - b).abs() < 0.001;
    let start = icon_swap(0.0);
    assert!(close(start[0].0, 1.0) && close(start[0].1, 1.0));
    assert!(close(start[1].0, 0.0) && close(start[1].1, 0.6));
    let end = icon_swap(1.0);
    assert!(close(end[0].0, 0.0));
    assert!(close(end[1].0, 1.0) && close(end[1].1, 1.0));
    let mut faded = false;
    let mut peak = 0.0_f32;
    let mut step = 0;
    while step <= 100 {
        let t = step as f32 / 100.0;
        let [(was, was_zoom), (now, now_zoom)] = icon_swap(t);
        for (opacity, zoom) in [(was, was_zoom), (now, now_zoom)] {
            assert!((0.0..=1.0).contains(&opacity), "{t}");
            assert!((0.3..=1.1).contains(&zoom), "{t}");
        }
        if t <= 0.4 {
            assert!(was + now > 0.2, "交接处不留空白：{t}");
        }
        faded |= t >= 0.45 && was == 0.0;
        peak = peak.max(now_zoom);
        step += 1;
    }
    assert!(faded, "旧图标淡出后不再出现");
    assert!((1.02..1.06).contains(&peak), "新图标略微过冲：{peak}");
}
