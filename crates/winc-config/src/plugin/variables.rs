//! 插件命令和工具命令中的变量。

/// 插件命令可使用的当前文件与项目变量。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextVariable {
    /// 文件的绝对路径。
    FilePath,
    /// 文件所在目录。
    FileDir,
    /// 文件名。
    FileName,
    /// 去掉最后一个扩展名的文件名。
    FileStem,
    /// 主光标的行号，从一开始。
    FileLine,
    /// 各目标的绝对路径。
    FilesPaths,
    /// 各目标的名称。
    FilesNames,
    /// 当前项目的根目录。
    ProjectRoot,
    /// 当前编辑器的主选区文本。
    SelectionText,
    /// 运行命令的主机的系统，取值为 `macos`、`linux` 或 `windows`。
    HostOs,
    /// 运行命令的主机的处理器架构，写法与 `std::env::consts::ARCH` 相同。
    HostArch,
    /// 插件所在的目录。
    PluginDir,
}

/// 插件贡献中的引用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reference<'a> {
    /// 插件设置的标识。
    Setting(&'a str),
    /// 插件运行时输入的标识。
    Input(&'a str),
    /// 当前文件或项目的值。
    Context(ContextVariable),
    /// 当前文件的上级目录中，最近一个含有该名称的目录。
    Nearest(&'a str),
    /// 插件变量的名称无法识别。
    Unknown(&'a str),
}

/// 按出现顺序返回插件变量，并保留变量之前的原文。
pub fn references(mut text: &str) -> impl Iterator<Item = (&str, Option<Reference<'_>>)> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        for (start, _) in text.match_indices("${") {
            let Some((name, tail)) = text[start + 2..].split_once('}') else {
                break;
            };
            let variable = match name {
                "file:path" => ContextVariable::FilePath,
                "file:dir" => ContextVariable::FileDir,
                "file:name" => ContextVariable::FileName,
                "file:stem" => ContextVariable::FileStem,
                "file:line" => ContextVariable::FileLine,
                "files:paths" => ContextVariable::FilesPaths,
                "files:names" => ContextVariable::FilesNames,
                "project:root" => ContextVariable::ProjectRoot,
                "selection:text" => ContextVariable::SelectionText,
                "host:os" => ContextVariable::HostOs,
                "host:arch" => ContextVariable::HostArch,
                "plugin:dir" => ContextVariable::PluginDir,
                _ => {
                    let reference = if let Some(key) = name.strip_prefix("setting:") {
                        Reference::Setting(key)
                    } else if let Some(marker) = name.strip_prefix("file:nearest:") {
                        Reference::Nearest(marker)
                    } else if let Some(key) = name.strip_prefix("input:") {
                        Reference::Input(key)
                    } else if name.starts_with("file:")
                        || name.starts_with("files:")
                        || name.starts_with("project:")
                        || name.starts_with("selection:")
                        || name.starts_with("host:")
                        || name.starts_with("plugin:")
                    {
                        Reference::Unknown(name)
                    } else {
                        continue;
                    };
                    let before = &text[..start];
                    text = tail;
                    return Some((before, Some(reference)));
                }
            };
            let before = &text[..start];
            text = tail;
            return Some((before, Some(Reference::Context(variable))));
        }
        Some((std::mem::take(&mut text), None))
    })
}

/// 替换引用，其他文字保持原样。任一变量没有值时返回 `None`。
pub fn substitute(
    text: &str,
    mut value: impl FnMut(Reference<'_>) -> Option<String>,
) -> Option<String> {
    let mut output = String::with_capacity(text.len());
    for (before, reference) in references(text) {
        output.push_str(before);
        if let Some(reference) = reference {
            output.push_str(&value(reference)?);
        }
    }
    Some(output)
}

/// 返回文字恰为一个引用时的该引用。
pub fn whole_reference(text: &str) -> Option<Reference<'_>> {
    let mut found = references(text);
    match (found.next(), found.next()) {
        (Some(("", Some(reference))), None) if text == written(reference) => Some(reference),
        _ => None,
    }
}

/// 按出现顺序返回 shell 命令行中各引用是否单独构成一个词：前后是空白或行首行尾，不在引号之内，
/// 也没有被反斜线转义。引号与转义按 POSIX shell 的写法识别。
pub fn shell_words(text: &str) -> Vec<bool> {
    let mut words = Vec::new();
    let (mut quote, mut escaped, mut offset) = (None, false, 0);
    for (before, reference) in references(text) {
        for c in before.chars() {
            if escaped {
                escaped = false;
            } else if c == '\\' && quote != Some('\'') {
                escaped = true;
            } else if quote == Some(c) {
                quote = None;
            } else if quote.is_none() && matches!(c, '"' | '\'') {
                quote = Some(c);
            }
        }
        offset += before.len();
        let Some(reference) = reference else {
            continue;
        };
        let end = offset + written(reference).len();
        let spaced = |c: Option<char>| c.is_none_or(char::is_whitespace);
        words.push(
            quote.is_none()
                && !escaped
                && spaced(text[..offset].chars().next_back())
                && spaced(text[end..].chars().next()),
        );
        (escaped, offset) = (false, end);
    }
    words
}

/// 返回文本中是否包含运行时输入引用。
pub(super) fn has_input_reference(text: &str) -> bool {
    references(text).any(|(_, reference)| matches!(reference, Some(Reference::Input(_))))
}

/// 返回引用在清单文字中的写法，例如 `${file:path}`。
pub fn written(reference: Reference<'_>) -> String {
    match reference {
        Reference::Setting(key) => format!("${{setting:{key}}}"),
        Reference::Input(key) => format!("${{input:{key}}}"),
        Reference::Context(variable) => format!("${{{}}}", variable_name(variable)),
        Reference::Nearest(name) => format!("${{file:nearest:{name}}}"),
        Reference::Unknown(name) => format!("${{{name}}}"),
    }
}

/// 返回引用的原始名称。
pub(super) fn variable_name(variable: ContextVariable) -> &'static str {
    match variable {
        ContextVariable::FilePath => "file:path",
        ContextVariable::FileDir => "file:dir",
        ContextVariable::FileName => "file:name",
        ContextVariable::FileStem => "file:stem",
        ContextVariable::FileLine => "file:line",
        ContextVariable::FilesPaths => "files:paths",
        ContextVariable::FilesNames => "files:names",
        ContextVariable::ProjectRoot => "project:root",
        ContextVariable::SelectionText => "selection:text",
        ContextVariable::HostOs => "host:os",
        ContextVariable::HostArch => "host:arch",
        ContextVariable::PluginDir => "plugin:dir",
    }
}

/// 为工具命令替换设置值，保持参数边界及原有引号。
pub fn tool_command(text: &str, mut value: impl FnMut(&str) -> Option<String>) -> Option<String> {
    let mut output = String::with_capacity(text.len());
    let mut quote = None;
    for (before, reference) in references(text) {
        output.push_str(before);
        let mut chars = before.chars().peekable();
        while let Some(c) = chars.next() {
            match quote {
                Some('"') if c == '\\' && matches!(chars.peek(), Some('"' | '\\')) => {
                    chars.next();
                }
                Some(end) if c == end => quote = None,
                None if matches!(c, '"' | '\'') => quote = Some(c),
                _ => {}
            }
        }
        if let Some(Reference::Setting(key)) = reference {
            let value = value(key)?;
            if let Some(end) = quote {
                output.push(end);
                // 双引号末尾的反斜线不能吞掉这里的结束引号。
                if end == '"' && before.ends_with('\\') {
                    let slashes = before.chars().rev().take_while(|&c| c == '\\').count();
                    if slashes % 2 != 0 {
                        output.pop();
                        output.push('\\');
                        output.push(end);
                    }
                }
            }
            output.push('"');
            for c in value.chars() {
                if matches!(c, '"' | '\\') {
                    output.push('\\');
                }
                output.push(c);
            }
            output.push('"');
            if let Some(start) = quote {
                output.push(start);
            }
        } else if reference.is_some() {
            return None;
        }
    }
    Some(output)
}
