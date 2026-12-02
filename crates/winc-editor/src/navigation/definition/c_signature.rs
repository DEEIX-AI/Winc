//! C/C++ 内置返回类型的折行函数声明。类型名来自用户时，仅凭文本无法区分类型与表达式。
//! 项目搜索只标记带有声明开头的文件；打开文件复核时再检查参数结尾及真实词法状态。

use std::ops::{ControlFlow, Range};
use std::sync::LazyLock;

use regex::Regex;
use winc_core::Lines;
use winc_syntax::{Highlighter, Language};

use super::super::symbols::{C_SIGNATURE_BYTES, C_SIGNATURE_LINES, CSignature, SignatureEnd};
use super::is_text;

const TYPE: &str = r"(?:void|bool|_Bool|char|short|int|long|float|double|signed|unsigned|auto)";
const QUALIFIER: &str = r"(?:const|volatile|static|extern|inline|virtual|constexpr)";
const GAP: &str = r"(?:[ \t\r\n]|//[^\r\n]*(?:\r\n?|\n)|/\*[^*]*\*+(?:[^/*][^*]*\*+)*/)*";

// 单行的类型开头也用于跳过已完整的无关声明，避免为它们读取后面的行。
static TYPE_HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(&type_head()).unwrap());

fn type_head() -> String {
    format!(r"^[ \t]*(?P<ty>(?:{QUALIFIER}[ \t]+)*{TYPE}\b(?:[ \t]+(?:{TYPE}|{QUALIFIER})\b)*)")
}

pub(in crate::navigation) fn enabled(language: &Language) -> bool {
    matches!(language.id, "c" | "cpp")
}

pub(super) fn pattern(name: &str) -> String {
    format!(
        r"(?mR){}{GAP}[*&]*{GAP}\b(?P<name>{})\b{GAP}\(",
        type_head(),
        regex::escape(name)
    )
}

/// `text` 是复核时打开的同一份内容，行、列及词法状态都由它得出。
pub(super) fn visit(
    text: &impl Lines,
    language: &'static Language,
    name: &str,
    head: &Regex,
    mut hit: impl FnMut(usize, &str, Range<usize>) -> ControlFlow<()>,
) {
    let mut highlighter = Highlighter::new(language);
    let mut tokens = Vec::new();
    let mut window = String::new();
    text.visit_short_lines(0, C_SIGNATURE_BYTES, |first, _, line| {
        let Some(line) = line else {
            return ControlFlow::Continue(());
        };
        let Some(ty) = TYPE_HEAD.find(line) else {
            return ControlFlow::Continue(());
        };
        let rest = line[ty.end()..].trim_start_matches([' ', '\t', '*', '&']);
        if !(rest.is_empty() || rest.starts_with('/') || rest.starts_with(name)) {
            return ControlFlow::Continue(());
        }

        window.clear();
        window.push_str(line);
        // 行间统一为 LF；最多复制一个有界窗口，保持原行内字节位置。
        for row in first + 1..text.line_count().min(first + C_SIGNATURE_LINES + 1) {
            let remaining = C_SIGNATURE_BYTES.saturating_sub(window.len() + 1);
            if remaining == 0 {
                break;
            }
            let next = text.line_prefix(row, remaining);
            let slice = next.slice();
            let chars = slice.byte_to_char(remaining.min(slice.len_bytes()));
            window.push('\n');
            window.extend(slice.slice(..chars).chunks());
            if slice.len_bytes() >= remaining {
                break;
            }
        }
        let Some(caps) = head.captures(&window) else {
            return ControlFlow::Continue(());
        };
        let matched = caps.get(0).unwrap();
        if matched.start() != 0 {
            return ControlFlow::Continue(());
        }
        let mut signature = CSignature::default();
        let after = &window[matched.end()..];
        let end = after
            .split('\n')
            .enumerate()
            .find_map(|(i, line)| Some((i, signature.scan(line)?)));
        let Some((extra, SignatureEnd::Body | SignatureEnd::Declaration)) = end else {
            return ControlFlow::Continue(());
        };
        if extra == 0 && !matched.as_str().contains('\n') {
            return ControlFlow::Continue(());
        }
        let target = caps.name("name").unwrap();
        let prefix = &window[..target.start()];
        let row = first + prefix.bytes().filter(|&b| b == b'\n').count();
        let byte = prefix.rsplit('\n').next().unwrap().len();
        let name_line = window[target.start() - byte..].split('\n').next().unwrap();
        let col = name_line[..byte].chars().count();
        let type_col = window[..caps.name("ty").unwrap().start()].chars().count();
        let mut in_code = |row, line: &str, col| {
            let Some(state) = highlighter.state_at(text, row, usize::MAX) else {
                return false;
            };
            winc_syntax::highlight_text(language, line, state, &mut tokens);
            !tokens
                .iter()
                .any(|t| (t.start..t.end).contains(&col) && is_text(t.kind))
        };
        if in_code(first, line, type_col) && in_code(row, name_line, col) {
            return hit(row, name_line, byte..byte + name.len());
        }
        ControlFlow::Continue(())
    });
}
