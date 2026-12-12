//! 编辑器与终端之间命令的测试：路径的引号处理，以及拖进终端时插入的路径。

use super::*;

#[test]
fn paths_are_quoted_only_when_needed() {
    assert_eq!(shell_quote(Path::new("/a/b-c_d.rs")), "/a/b-c_d.rs");
    assert_eq!(shell_quote(Path::new("/a b/c")), "'/a b/c'");
    assert_eq!(shell_quote(Path::new("it's")), r"'it'\''s'");
    assert_eq!(shell_quote(Path::new("$HOME;rm")), "'$HOME;rm'");
    // Windows 的路径：反斜杠和盘符不需要引号，空格、括号、`&` 需要，用双引号。
    assert_eq!(windows_quote(r"C:\a\b-c_d.png"), r"C:\a\b-c_d.png");
    assert_eq!(
        windows_quote(r"C:\Users\A B\x.png"),
        r#""C:\Users\A B\x.png""#
    );
    assert_eq!(windows_quote(r"C:\a&b (1)\x"), r#""C:\a&b (1)\x""#);
    assert_eq!(windows_quote("截图.png"), "截图.png");
}

/// 没有选中文字时的一条语句（#1207）：Python 包括缩进的块、`else` 这类子句和装饰器下的定义，
/// 块中间的空行算在内、末尾的不算；其他语言到括号闭合为止。
#[test]
fn a_statement_spans_its_block_or_brackets() {
    let python = "@cache\ndef f(x):\n    if x:\n\n        return 1\n    else:\n        return 2\n\nprint(f(\n    1))\nprint(3)\n";
    let lines: Vec<&str> = python.lines().collect();
    let at = |n: usize| lines.get(n).map(|l| (*l).to_owned());
    assert_eq!(statement::statement(at, 0, true), 0..7);
    assert_eq!(statement::statement(at, 2, true), 2..7);
    assert_eq!(statement::statement(at, 8, true), 8..10);
    assert_eq!(statement::statement(at, 10, true), 10..11);
    assert_eq!(statement::next_code_line(at, 7), Some(8));

    let js = ["call(a, \"(\",", "  b);", "next();"];
    let at = |n: usize| js.get(n).map(|l| (*l).to_owned());
    assert_eq!(statement::statement(at, 0, false), 0..2);
}

/// Python 代码发给解释器（#1206）：开着括号粘贴时整段粘贴，复合语句多补一个回车结束输入；
/// 没有时逐行输入，去掉空行，块结束处和末尾补空行。
#[test]
fn python_code_finishes_its_input_in_the_interpreter() {
    let code = "for i in range(2):\n\n    print(i)\nprint('done')";
    let mut bracketed = Modes::default();
    bracketed.set(Modes::BRACKETED_PASTE, true);
    // 开启括号粘贴时回车放入延后段：Python 3.14 会将紧接粘贴序列到达的回车并入粘贴内容。
    let sent = |code: &str, modes| {
        let input = statement::python_bytes(code, modes);
        (input.now, input.later)
    };
    assert_eq!(
        sent(code, bracketed),
        (
            b"\x1b[200~for i in range(2):\r    print(i)\rprint('done')\x1b[201~".to_vec(),
            b"\r\r".to_vec()
        )
    );
    assert_eq!(
        sent(code, Modes::default()),
        (
            b"for i in range(2):\r    print(i)\r\rprint('done')\r".to_vec(),
            Vec::new()
        )
    );
    assert_eq!(
        sent("x = 1", bracketed),
        (b"\x1b[200~x = 1\x1b[201~".to_vec(), b"\r".to_vec())
    );
}
