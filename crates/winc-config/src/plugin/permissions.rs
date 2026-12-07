//! 声明式插件的进程权限。

use std::borrow::Cow;
use std::path::Path;

use winc_i18n::t;

use crate::{Json, split_tool_command};

use super::issue::{Issue, Reason};
use super::keys::{PERMISSION_FIELDS, PERMISSION_KINDS};
use super::references;

/// 可以启动的程序范围。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Permission {
    /// 可以启动任意程序。
    Process,
    /// 只允许启动指定名称的程序。
    Program(String),
}

impl Permission {
    /// 读取清单或状态文件中的权限条目。
    pub fn from_json(value: &Json) -> Option<Self> {
        Self::parse(value).ok()
    }

    /// 读取清单中的权限条目，无效时返回原因。
    pub(super) fn parse(value: &Json) -> Result<Self, Issue> {
        if value
            .as_str()
            .is_some_and(|kind| PERMISSION_KINDS.contains(&kind))
        {
            return Ok(Self::Process);
        }
        let invalid = || Issue::from(Reason::BadPermission(value.compact()));
        let Some(object) = value.as_object() else {
            return Err(invalid());
        };
        let kind = value.get("kind").and_then(Json::as_str);
        if object.len() != 2
            || object
                .keys()
                .any(|field| !PERMISSION_FIELDS.contains(&field.as_str()))
            || !kind.is_some_and(|kind| PERMISSION_KINDS.contains(&kind))
        {
            return Err(invalid());
        }
        let name = value
            .get("command")
            .and_then(Json::as_str)
            .unwrap_or_default();
        if !name.is_empty()
            && !matches!(name, "." | "..")
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || "._-+".contains(c))
        {
            Ok(Self::Program(name.to_owned()))
        } else if name.split_whitespace().nth(1).is_some() {
            Err(Issue::from(Reason::ProgramArguments(name.to_owned())).at("command"))
        } else {
            Err(invalid())
        }
    }

    /// 返回可写回状态文件的权限条目。
    pub fn to_json(&self) -> Json {
        match self {
            Self::Process => Json::String("process".into()),
            Self::Program(command) => Json::object([
                ("kind", Json::String("process".into())),
                ("command", Json::String(command.clone())),
            ]),
        }
    }

    /// 返回确认框中权限的名称。
    pub fn label(&self) -> String {
        match self {
            Self::Process => t!("settings-plugin-permission-process").to_owned(),
            Self::Program(name) => t!("settings-plugin-permission-program", name = name.as_str()),
        }
    }
}

/// 命令行是否只包含一个程序和普通参数。
///
/// 引号可包住空白。引用的设置值在执行时作为文字处理，不能构成程序名。
pub fn plain_program(line: &str) -> Option<String> {
    let (mut program, mut quote) = (String::new(), None);
    let (mut first, mut started) = (true, false);
    let safe = super::substitute(line, |reference| match reference {
        super::Reference::Unknown(_) => None,
        _ => Some("\u{1}".to_owned()),
    })?;
    let mut rest = safe.as_str();
    let mut word_start = true;
    while let Some(c) = rest.chars().next() {
        if c == '\u{1}' {
            if first {
                return None;
            }
            rest = &rest[1..];
            word_start = false;
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if quote.is_none() && word_start && c == '@' {
            return None;
        }
        word_start = quote.is_none() && matches!(c, ' ' | '\t');
        match c {
            '\r'
            | '\n'
            | '\0'
            | '$'
            | '`'
            | '%'
            | '!'
            | '\u{2018}'..='\u{201f}'
            | '&'
            | '|'
            | ';'
            | '<'
            | '>'
            | '^' => return None,
            '\\' if quote != Some('\'') && rest.starts_with(['\'', '"']) => return None,
            '\'' | '"' if quote == Some(c) => quote = None,
            '\'' | '"' if quote.is_none() => {
                started = true;
                quote = Some(c);
            }
            ' ' | '\t' if quote.is_none() => {
                if started {
                    first = false;
                }
            }
            c if quote.is_none() && !c.is_alphanumeric() && !"._-+/\\:=,@".contains(c) => {
                return None;
            }
            c => {
                started = true;
                if first {
                    program.push(c);
                }
            }
        }
    }
    (quote.is_none() && !program.is_empty()).then_some(program)
}

fn program_name(program: &str, windows: bool) -> &str {
    if windows {
        let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
        match name.as_bytes() {
            [drive, b':', ..] if name == program && drive.is_ascii_alphabetic() => &name[2..],
            _ => name,
        }
    } else {
        program.rsplit('/').next().unwrap_or(program)
    }
}

/// 按 Windows 插件规则补全程序名，纯数字后缀视为版本号的一部分。
pub fn windows_program(program: &str) -> Cow<'_, str> {
    let name = program_name(program, true);
    if Path::new(name).extension().is_some_and(|suffix| {
        suffix
            .as_encoded_bytes()
            .iter()
            .any(|byte| !byte.is_ascii_digit())
    }) {
        Cow::Borrowed(program)
    } else {
        Cow::Owned(format!("{}.exe", program.trim_end_matches(['.', ' '])))
    }
}

/// 是否有权限通过 shell 执行该命令行。
pub fn permits(permissions: &[Permission], line: &str, windows: bool) -> bool {
    covered(permissions, windows, || plain_program(line))
}

/// 是否有权限直接启动工具命令。占位符在拆分后仍是普通参数。
pub fn permits_tool(permissions: &[Permission], line: &str, windows: bool) -> bool {
    covered(permissions, windows, || {
        let program = split_tool_command(line, None).ok()?.into_iter().next()?;
        (!program.is_empty() && references(&program).all(|(_, reference)| reference.is_none()))
            .then_some(program)
    })
}

/// 是否有权限不经 shell 直接启动程序 `program`。程序含变量时只有 `process` 权限能覆盖。
pub fn permits_direct(permissions: &[Permission], program: &str, windows: bool) -> bool {
    covered(permissions, windows, || {
        (!program.is_empty() && references(program).all(|(_, reference)| reference.is_none()))
            .then(|| program.to_owned())
    })
}

fn covered(
    permissions: &[Permission],
    windows: bool,
    program: impl FnOnce() -> Option<String>,
) -> bool {
    if permissions.contains(&Permission::Process) {
        return true;
    }
    let Some(program) = program() else {
        return false;
    };
    let program = program_name(&program, windows);
    if windows && (program.is_empty() || program.contains(':')) {
        return false;
    }
    permissions.iter().any(|permission| {
        let Permission::Program(name) = permission else {
            return false;
        };
        let name = program_name(name, windows);
        if windows {
            windows_program(program).eq_ignore_ascii_case(&windows_program(name))
        } else {
            program == name
        }
    })
}
