//! 直角走线的测试：连线只有横线和竖线，上下对着的节点之间是一条直线。

use winc_preview::markdown::mermaid::{self, Diagram};

use super::super::rank::layout;
use super::*;

/// 排好 `source` 的布局并走线，返回各条连线经过的拐角之间的线段（屏幕坐标）。节点宽高取
/// 60 × 24 逻辑像素，字号 14。
fn lines(source: &str, ports: Ports) -> Vec<Vec<Point>> {
    let Some(Diagram::Flow(flow)) = mermaid::parse(source) else {
        panic!("不是流程图");
    };
    let sizes = vec![(60.0, 24.0); flow.nodes.len()];
    let titles = vec![12.0; flow.groups.len()];
    let mut plan = layout(&flow, &sizes, &[], &titles, 14.0, flow.dir, &[]);
    let (mut squared, room) = square_routes(&plan, &flow, &sizes, 14.0, ports);
    if room.iter().any(|&more| more > 0.5) {
        plan = layout(&flow, &sizes, &[], &titles, 14.0, flow.dir, &room);
        (squared, _) = square_routes(&plan, &flow, &sizes, 14.0, ports);
    }
    squared.into_iter().flatten().map(|line| line.0).collect()
}

#[test]
fn spread_ports_give_each_edge_its_own_place_on_a_side() {
    let lines = lines(
        "flowchart TB\n a --> b\n a --> c\n a --> d\n",
        Ports::Spread,
    );
    let mut starts: Vec<f32> = lines.iter().map(|line| line[0].0).collect();
    starts.sort_by(f32::total_cmp);
    assert!(starts.windows(2).all(|w| w[1] - w[0] > 4.0), "{starts:?}");
    // 共用接点时三条线从同一点出发。
    let shared = self::lines(
        "flowchart TB\n a --> b\n a --> c\n a --> d\n",
        Ports::Shared,
    );
    assert!(
        shared
            .iter()
            .all(|line| (line[0].0 - shared[0][0].0).abs() < 0.5)
    );
}
