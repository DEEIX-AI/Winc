//! 运行模式对话框底部预览的命令行。

use winc_config::plugin::{
    InputType, Reference, references, shell_words, whole_reference, written,
};

use super::{PluginInputDialog, PluginInputMode, validate_raw};
use crate::app::plugins::program_platform;
use crate::app::plugins::secrets::DOTS;

/// 参数为空或含有空白、引号时加上双引号，使预览中的参数边界清楚。
///
/// 加上双引号时，内部的双引号前加反斜杠，紧挨双引号和结尾的反斜杠加倍，其余反斜杠不变。
fn quoted(argument: String) -> String {
    let plain = !argument.is_empty()
        && !(argument.chars()).any(|c| c.is_whitespace() || c == '"' || c == '\'');
    if plain {
        return argument;
    }
    let mut output = String::with_capacity(argument.len() + 2);
    output.push('"');
    let mut slashes = 0;
    for c in argument.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        let count = if c == '"' { slashes * 2 + 1 } else { slashes };
        output.extend(std::iter::repeat_n('\\', count));
        output.push(c);
        slashes = 0;
    }
    output.extend(std::iter::repeat_n('\\', slashes * 2));
    output.push('"');
    output
}

impl PluginInputDialog {
    /// 返回运行模式下将要运行的命令行，其他模式为 `None`。
    ///
    /// 运行时输入按各字段当前的值代入，路径字段和值无效的字段代入输入框中的文字。秘密输入与
    /// 秘密设置显示为圆点，文件与项目等其余变量保持原文。参数以及直接启动的程序为空或含有空白、
    /// 引号时加上双引号。经 shell 运行的命令中代入的每个值按同样的规则加引号。单独构成 `args`
    /// 中一项或 shell 命令行中一个词的布尔开关与多选展开为各个参数，每个参数按同样的规则加引号，
    /// 选中空选项的单选去掉这一项或这个词。写了 `discover.auto` 的单选为空时代入基准目录所在
    /// 主机的系统上的 `auto`。
    pub(crate) fn command_preview(&self) -> Option<String> {
        let PluginInputMode::Run { command, .. } = &self.mode else {
            return None;
        };
        let current = |key: &str| {
            let field = self.fields.iter().find(|field| field.spec.key == key)?;
            let (text, checked) = (field.text.text(), field.checked);
            let base = self.base_dir.as_deref();
            Some((
                field,
                validate_raw(
                    &field.spec,
                    text,
                    checked,
                    &field.choice,
                    &field.picked,
                    base,
                ),
            ))
        };
        let platform = program_platform(self.base_dir.as_deref());
        let auto = |reference: Reference<'_>| match reference {
            Reference::Input(key) => {
                let (field, resolved) = current(key)?;
                let empty = resolved.ok()?.json.as_str().is_some_and(str::is_empty);
                let discover = field.spec.discover.as_ref().filter(|_| empty)?;
                discover.auto_on(platform).map(str::to_owned)
            }
            _ => (command.auto(reference, &Default::default(), platform)).map(str::to_owned),
        };
        let value = |reference: Reference<'_>| -> Option<String> {
            if let Some(auto) = auto(reference) {
                return Some(auto);
            }
            match reference {
                Reference::Setting(key) if command.secret_settings.contains(key) => {
                    Some(DOTS.to_owned())
                }
                Reference::Setting(key) => command.values.get(key).cloned(),
                Reference::Input(key) => {
                    let (field, resolved) = current(key)?;
                    let text = field.text.text();
                    match field.spec.kind {
                        InputType::Secret if text.is_empty() => return Some(String::new()),
                        InputType::Secret => return Some(DOTS.to_owned()),
                        InputType::File | InputType::Folder | InputType::SaveFile => {
                            return Some(text.to_owned());
                        }
                        _ => {}
                    }
                    Some(resolved.map_or_else(|_| text.to_owned(), |item| item.substituted))
                }
                Reference::Context(_) | Reference::Nearest(_) | Reference::Unknown(_) => None,
            }
        };
        let items = |reference: Reference<'_>| -> Option<Vec<String>> {
            if auto(reference).is_some() {
                return None;
            }
            match reference {
                Reference::Setting(key) => command.setting_arguments.get(key).cloned(),
                Reference::Input(key) => {
                    let (field, resolved) = current(key)?;
                    field.spec.arguments(&resolved.ok()?.json)
                }
                _ => None,
            }
        };
        let render = |text: &str| {
            let mut output = String::with_capacity(text.len());
            for (before, reference) in references(text) {
                output.push_str(before);
                if let Some(reference) = reference {
                    output.push_str(&value(reference).unwrap_or_else(|| written(reference)));
                }
            }
            output
        };
        let run = &command.command.run;
        let mut line = if command.command.shell {
            let mut line = String::with_capacity(run.command.len());
            let mut words = shell_words(&run.command).into_iter();
            for (before, reference) in references(&run.command) {
                line.push_str(before);
                let Some(reference) = reference else {
                    continue;
                };
                let word = words.next().unwrap_or(false);
                match items(reference).filter(|_| word) {
                    // 展开为空的词连同它前面的一个空白一起去掉。
                    Some(values) if values.is_empty() => {
                        if line.ends_with(char::is_whitespace) {
                            line.pop();
                        }
                    }
                    Some(values) => {
                        let values: Vec<String> = values.into_iter().map(quoted).collect();
                        line.push_str(&values.join(" "));
                    }
                    None => match value(reference) {
                        Some(value) => line.push_str(&quoted(value)),
                        None => line.push_str(&written(reference)),
                    },
                }
            }
            line.trim_start().to_owned()
        } else {
            // 直接启动的程序是一个词，路径中的空白与参数之间的空白要能分清。
            quoted(render(&run.command))
        };
        for argument in &run.args {
            if let Some(values) = whole_reference(argument).and_then(items) {
                for value in values {
                    line.push(' ');
                    line.push_str(&quoted(value));
                }
                continue;
            }
            line.push(' ');
            line.push_str(&quoted(render(argument)));
        }
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn quoted_arguments_escape_inner_quotes_and_the_backslashes_before_them() {
        assert_eq!(quoted("plain".into()), "plain");
        assert_eq!(quoted(r#"a"b"#.into()), r#""a\"b""#);
        assert_eq!(quoted(r#"a\"b c"#.into()), r#""a\\\"b c""#);
        assert_eq!(quoted(r"C:\My Tools\".into()), r#""C:\My Tools\\""#);
    }
}
