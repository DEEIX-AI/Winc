//! ASCII 图解析的测试：方框、文字、横向与竖向连线、语言识别和不能当作图的文本。

use super::*;

#[test]
fn parses_boxes_arrows_and_vertical_chain() {
    let source = "[高压电网] ===> [ PT（恒压源）] ===> ⚡ 短路（电阻 ≈ 0）\n                      |\n                      ▼\n          电流瞬间变得极大（I = U / R）\n                      |\n                      ▼\n          🔥 线圈过热烧毁、引发火灾";
    let diagram = parse(source).expect("应当解析成图");
    assert_eq!(diagram.rows.len(), 3);
    let first = &diagram.rows[0];
    assert_eq!(first.nodes.len(), 3);
    assert_eq!(first.nodes[0].text, "高压电网");
    assert!(first.nodes[0].boxed);
    assert_eq!(first.nodes[0].cols, 0..9);
    assert_eq!(first.nodes[1].text, "PT（恒压源）");
    assert!(first.nodes[1].boxed);
    assert_eq!(first.nodes[1].cols, 16..30);
    assert_eq!(first.nodes[2].text, "⚡ 短路（电阻 ≈ 0）");
    assert!(!first.nodes[2].boxed);
    assert_eq!(first.nodes[2].cols, 37..55);
    assert_eq!(
        first.links,
        vec![
            Some(Link {
                double: true,
                left: false,
                right: true
            }),
            Some(Link {
                double: true,
                left: false,
                right: true
            }),
        ]
    );
    assert_eq!(diagram.rows[1].nodes.len(), 1);
    assert_eq!(
        diagram.rows[1].nodes[0].text,
        "电流瞬间变得极大（I = U / R）"
    );
    assert_eq!(diagram.rows[2].nodes.len(), 1);
    assert_eq!(diagram.rows[2].nodes[0].text, "🔥 线圈过热烧毁、引发火灾");
    assert_eq!(
        diagram.edges,
        vec![
            Edge {
                from: 0,
                to: 1,
                col: 22,
                end: End::Down
            },
            Edge {
                from: 1,
                to: 2,
                col: 22,
                end: End::Down
            },
        ]
    );
}

#[test]
fn links_and_vertical_connectors_take_their_style_from_the_source() {
    let row = |line: &str| parse(line).and_then(|d| d.rows.into_iter().next());
    // 单线、双线、双向、只有横线以及 Unicode 箭头；方框和箭头可以紧挨着。
    let single = row("[A]-->[B]").unwrap();
    assert_eq!(single.nodes[1].text, "B");
    assert_eq!(
        single.links,
        vec![Some(Link {
            double: false,
            left: false,
            right: true
        })]
    );
    let both = row("[A] <==> [B]").unwrap();
    assert_eq!(
        both.links,
        vec![Some(Link {
            double: true,
            left: true,
            right: true
        })]
    );
    let left = row("[A] <-- [B]").unwrap();
    assert_eq!(
        left.links,
        vec![Some(Link {
            double: false,
            left: true,
            right: false
        })]
    );
    let plain = row("[A] --- [B]").unwrap();
    assert_eq!(
        plain.links,
        vec![Some(Link {
            double: false,
            left: false,
            right: false
        })]
    );
    let unicode = row("[A] ──▶ [B]").unwrap();
    assert_eq!(
        unicode.links,
        vec![Some(Link {
            double: false,
            left: false,
            right: true
        })]
    );
    assert!(row("[A] ══▶ [B]").unwrap().links[0].unwrap().double);
    assert!(row("甲 → 乙").unwrap().links[0].unwrap().right);
    // 竖向连线的箭头取自任意一行，没有箭头时只画线；同一行里没有连线的节点之间留空。
    let up = parse("[A]\n │\n ↑\n[B]").unwrap();
    assert_eq!(up.edges[0].end, End::Up);
    assert_eq!(parse("[A]\n |\n[B]").unwrap().edges[0].end, End::None);
    assert_eq!(parse("[A]\n v\n[B]").unwrap().edges[0].end, End::Down);
    let columns = parse("[A]    [B]\n |      |\n ▼      ▼\n[C]    [D]").unwrap();
    assert_eq!(columns.rows.len(), 2);
    assert_eq!(columns.edges.len(), 2);
    assert!(columns.edges[0].col < columns.edges[1].col);
    assert_eq!((columns.edges[0].from, columns.edges[0].to), (0, 1));
    assert_eq!(columns.rows[0].links, vec![None]);
}

#[test]
fn text_that_is_not_a_diagram_is_left_as_source() {
    assert_eq!(parse("hello\nworld"), None);
    assert_eq!(parse("| a | b |\n| --- | --- |\n| c | d |"), None);
    assert_eq!(parse("+---+\n| A |\n+---+"), None);
    assert_eq!(parse("┌───┐\n│ A │\n└───┘"), None);
    // 只有横线、没有方框和箭头的普通文字。
    assert_eq!(parse("a === b\nc === d"), None);
    assert_eq!(parse("x <- 1\ny <- 2"), None);
    // 连线没有对应的行。
    assert_eq!(parse(" |\n[A]"), None);
    assert_eq!(parse("[A]\n |"), None);
    assert_eq!(parse("[A]"), None);
    // 过大的图不当作图处理。
    let rows: String = (0..=MAX_ROWS)
        .map(|i| format!("[A{i}] --> [B{i}]\n"))
        .collect();
    assert_eq!(parse(&rows), None);
    let wide: String = (0..=MAX_NODES)
        .map(|i| format!("[N{i}]"))
        .collect::<Vec<_>>()
        .join(" --> ");
    assert_eq!(parse(&wide), None);
}

#[test]
fn languages_are_recognized_case_insensitively() {
    assert!(is_ascii_lang("ascii"));
    assert!(is_ascii_lang("ASCII"));
    assert!(!is_ascii_lang("rust"));
    for lang in ["", "text", "TXT", "plain", "PlainText"] {
        assert!(is_plain_lang(lang), "{lang:?}");
    }
    assert!(!is_plain_lang("python"));
    assert!(is_diagram_lang("ascii"));
    assert!(is_diagram_lang(""));
    assert!(!is_diagram_lang("rust"));
}
