//! 各语言的字面量、跨行字符串与注释。

use super::*;

#[test]
fn language_specific_strings_and_comments() {
    // Lua 的长字符串与长注释。
    let (_, next) = lex("a.lua", "local s = [==[a", FollowingLine::default());
    assert!(next.is_quoted());
    let (_, next) = lex("a.lua", "]] ]==] --[[ c", next);
    assert!(next.is_quoted());
    // CMake 的括号注释。
    let (_, next) = lex("a.cmake", "#[=====[.rst:", FollowingLine::default());
    assert!(next.is_quoted());
    // Ruby 的块注释只在行首开始和结束。
    let (_, next) = lex("a.rb", "=begin", FollowingLine::default());
    assert!(next.is_quoted());
    let (_, next) = lex("a.rb", " =end", next);
    assert!(next.is_quoted());
    let (_, next) = lex("a.rb", "=end", next);
    assert_eq!(next, FollowingLine::default());
    // Ruby 的 here 文档：结束标记之后可以紧跟方法调用；`a << b` 是运算符。
    let (_, next) = lex("a.rb", "sql = <<~SQL.strip", FollowingLine::default());
    let (tokens, next) = lex("a.rb", "    SELECT 1", next);
    assert_eq!(tokens, [("    SELECT 1".into(), TokenKind::String)]);
    let (_, next) = lex("a.rb", "  SQL", next);
    assert_eq!(next, FollowingLine::default());
    let (_, next) = lex("a.rb", "arr << item", FollowingLine::default());
    assert_eq!(next, FollowingLine::default());
    // Ruby 的百分号字面量可以跨行，内部括号配对。
    let source = ropey::Rope::from_str("re = %r{a{2}\n}x\nx");
    let mut highlighter = crate::Highlighter::new(detect("a.rb"));
    assert!(highlighter.prepare(&source, 2, usize::MAX));
    assert_eq!(highlighter.known_quoted(1), Some(true));
    assert_eq!(highlighter.known_quoted(2), Some(false));
    // PHP 的 here 文档：结束行可以缩进，之后紧跟 `;`。
    let (_, next) = lex("a.php", "echo <<<EOT", FollowingLine::default());
    let (_, next) = lex("a.php", "  EOT;", next);
    assert_eq!(next, FollowingLine::default());
    // PowerShell 的转义字符是反引号，here 字符串可以跨行。
    let (_, next) = lex("a.ps1", "$h = @\"", FollowingLine::default());
    assert!(next.is_quoted());
    let (_, next) = lex("a.hs", "{- a {- b -}", FollowingLine::default());
    assert!(next.is_quoted());
}
