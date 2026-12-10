//! 常见工具输出中的报错位置、级别和说明。

use super::*;

/// 返回 `rows`（文字，是否软换行到下一行）中认出的各处：行号（从 1 起）、级别和说明。
fn found(rows: &[(&str, bool)]) -> Vec<(usize, Severity, Option<String>)> {
    let lines: Vec<Line> = rows
        .iter()
        .map(|&(text, wrapped)| Line {
            text: text.into(),
            wrapped,
            ..Line::default()
        })
        .collect();
    let rows: Vec<&Line> = lines.iter().collect();
    let found = scan(&rows, Some(Path::new("/p")), Some);
    (found.into_iter())
        .map(|f| (f.line + 1, f.severity, f.message))
        .collect()
}

#[test]
fn messages_come_from_the_output_that_belongs_to_each_location() {
    use Severity::{Error, Warning};
    let one = |line, severity, message: &str| (line, severity, Some(message.to_owned()));
    // 级别行只管它所在的段落；`panicked at` 的说明在下一行。
    let cargo = [
        ("warning: unused variable: `x`", false),
        (" --> src/lib.rs:2:9", false),
        ("", false),
        ("thread 't' panicked at src/lib.rs:40:5:", false),
        ("assertion failed", false),
    ];
    assert_eq!(
        found(&cargo),
        [
            one(2, Warning, "unused variable: `x`"),
            one(40, Error, "assertion failed"),
        ]
    );
    let wrapped = [
        ("a.c:3:5: error: incompatible type 'in", true),
        ("t' from 'char'", false),
    ];
    assert_eq!(
        found(&wrapped),
        [one(3, Error, "incompatible type 'int' from 'char'")]
    );
    // 收尾的括号不是说明；同一行先出现的无说明位置让给带说明的。
    let node = [
        ("/p/a.js:10", false),
        ("", false),
        ("TypeError: x is not a function", false),
        ("    at run (/p/a.js:10:3)", false),
    ];
    assert_eq!(
        found(&node),
        [one(10, Error, "TypeError: x is not a function")]
    );
    // 编译器自己换行的续行接回说明。
    let clang = [
        ("a.c:2:9: error: incompatible conversion of type", false),
        ("      'char[2]' [-Wint-conversion]", false),
        ("    2 |     int x = \"s\";", false),
    ];
    assert_eq!(
        found(&clang),
        [one(
            2,
            Error,
            "incompatible conversion of type 'char[2]' [-Wint-conversion]"
        )]
    );
    // 回显源代码的工具：缩进的源代码行不接进说明。
    let javac = [
        ("A.java:3: error: incompatible types", false),
        ("        int x = \"a\";", false),
        ("                ^", false),
    ];
    assert_eq!(found(&javac), [one(3, Error, "incompatible types")]);
    let ruby = [
        (
            "a.rb:2:in 'run': undefined method 'upcase' for nil (NoMethodError)",
            false,
        ),
        ("", false),
        ("\tfrom a.rb:4:in '<main>'", false),
    ];
    let raised = "undefined method 'upcase' for nil (NoMethodError)";
    assert_eq!(found(&ruby), [one(2, Error, raised), one(4, Error, raised)]);
    // 隔开空白的引号属于说明。
    let go = [("a.go:3:2: \"os\" imported and not used", false)];
    assert_eq!(found(&go), [one(3, Error, "\"os\" imported and not used")]);
    // Python 的每一层取它之后的异常行。
    let python = [
        ("  File \"a.py\", line 3, in <module>", false),
        ("KeyError: 'a'", false),
        ("  File \"a.py\", line 8, in <module>", false),
        ("ValueError: b", false),
    ];
    assert_eq!(
        found(&python),
        [
            one(3, Error, "KeyError: 'a'"),
            one(8, Error, "ValueError: b")
        ]
    );
}
