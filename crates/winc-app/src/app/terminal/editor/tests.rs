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

/// Python 代码发给解释器（#1206、#1536）：逐行输入，每行带回车，不用括号粘贴（解释器
/// 收到粘贴内容后不会自动执行）；去掉空行，块结束处和末尾补空行结束输入。
#[test]
fn python_code_finishes_its_input_in_the_interpreter() {
    let code = "for i in range(2):\n\n    print(i)\nprint('done')";
    assert_eq!(
        statement::python_bytes(code),
        b"for i in range(2):\r    print(i)\r\rprint('done')\r"
    );
    // 单行：直接一行带回车，不会多出 `...`。
    assert_eq!(
        statement::python_bytes("print('Hello')"),
        b"print('Hello')\r"
    );
    // 末尾是缩进块：补一个空行结束块。
    assert_eq!(
        statement::python_bytes("def f():\n    return 1"),
        b"def f():\r    return 1\r\r"
    );
}
