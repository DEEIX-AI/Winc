//! 公式解析的测试：上下标、分式与根号、环境与多行公式排成的表格。

use super::*;

fn sym(text: &str, class: Class, font: Font) -> Node {
    Node::Sym(text.into(), class, font)
}

#[test]
fn modulo_commands_keep_their_operands_inside_the_modulus() {
    let expected = vec![
        Node::Space(8),
        sym("(", Class::Open, Font::Roman),
        sym("mod", Class::Ord, Font::Roman),
        Node::Space(6),
        sym("n", Class::Ord, Font::Italic),
        sym(")", Class::Close, Font::Roman),
    ];
    assert_eq!(parse(r"\pmod n"), Node::Row(expected.clone()));
    assert_eq!(
        parse(r"\pmod{n}"),
        Node::Row(vec![
            Node::Space(8),
            sym("(", Class::Open, Font::Roman),
            sym("mod", Class::Ord, Font::Roman),
            Node::Space(6),
            Node::Row(vec![sym("n", Class::Ord, Font::Italic)]),
            sym(")", Class::Close, Font::Roman),
        ])
    );

    assert_eq!(
        parse(r"\mod n"),
        Node::Row(vec![
            Node::Space(12),
            sym("mod", Class::Ord, Font::Roman),
            Node::Space(6),
            sym("n", Class::Ord, Font::Italic),
        ])
    );
    assert_eq!(
        parse(r"\pod n"),
        Node::Row(vec![
            Node::Space(8),
            sym("(", Class::Open, Font::Roman),
            sym("n", Class::Ord, Font::Italic),
            sym(")", Class::Close, Font::Roman),
        ])
    );
    let bmod = Node::Class(Class::Bin, Box::new(sym("mod", Class::Ord, Font::Roman)));
    assert_eq!(parse(r"\bmod"), bmod);
}

/// 在与后台线程相同大小（2 MB）的栈上解析并释放公式，返回最内层无法解析的原文。
///
/// 栈大小取后台解析线程的配置，用于复现深嵌套引起的栈溢出。
fn parse_on_small_stack(tex: String) -> Option<String> {
    fn error(node: &Node) -> Option<String> {
        match node {
            Node::Error(text) => Some(text.clone()),
            Node::Row(nodes) => nodes.iter().find_map(error),
            Node::Frac(a, b, ..) => error(a).or_else(|| error(b)),
            Node::Accent(_, n) | Node::Fenced(_, n, _) | Node::Style(_, n) => error(n),
            _ => None,
        }
    }
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || error(&parse(&tex)))
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn deep_nesting_stops_and_shows_the_rest_as_is() {
    // 回归：数万层 `{`、`\hat`、`\left(`、`\frac` 在解析和释放时栈溢出、进程中止。
    // 超过上限后必须返回错误节点，而不是继续下行递归。
    for tex in [
        format!("{}x", "{".repeat(50_000)),
        format!("{} x", "\\hat".repeat(50_000)),
        "\\left(".repeat(50_000),
        "\\frac{".repeat(50_000),
    ] {
        assert!(parse_on_small_stack(tex).is_some());
    }
    // 超过上限的部分原样显示为红色文字，未超过上限的部分正常解析。
    // 断言里的 50 来自 `MAX_DEPTH`：第 51 层起未解析，原文保留第 51 至 150 层的反括号。
    let rest = parse_on_small_stack(format!("{}x{}", "{".repeat(150), "}".repeat(150))).unwrap();
    assert_eq!(rest, format!("{}x{}", "{".repeat(50), "}".repeat(150)));
    assert_eq!(
        parse_on_small_stack(format!("{}x{}", "{".repeat(90), "}".repeat(90))),
        None
    );
}
