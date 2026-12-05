//! 命令参数和 PowerShell 字符串的引号规则。

pub(super) fn safe_cmd_argument(text: &str) -> bool {
    !text.contains(['%', '!', '"', '\r', '\n'])
}

pub(super) fn powershell_single(text: &str) -> String {
    let mut literal = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            literal.push(c);
        }
        literal.push(c);
    }
    literal
}
