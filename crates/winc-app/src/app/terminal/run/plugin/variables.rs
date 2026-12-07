//! 展开插件命令的设置值、文件路径和项目路径。

use super::*;

pub(super) fn resolve<'a, 'b>(
    run: &RunConfig,
    base: &Path,
    kind: ShellKind,
    mut get: impl FnMut(Reference<'_>) -> Option<String>,
    (file_dir, root): (Option<&Path>, Option<&Path>),
    targets: impl Iterator<Item = &'b Path> + Clone,
    mut input_folder: impl FnMut(&str) -> Option<&'a Path>,
) -> Option<RunConfig> {
    let mut config = run.clone();
    config.command = shell_command(&run.command, kind, &mut get, targets.clone())?;
    config.args.clear();
    for argument in &run.args {
        let variable = match argument.as_str() {
            "${files:paths}" => Some(ContextVariable::FilesPaths),
            "${files:names}" => Some(ContextVariable::FilesNames),
            _ => None,
        };
        if let Some(variable) = variable {
            config
                .args
                .extend(target_values(variable, targets.clone())?);
        } else {
            config.args.push(substitute(argument, &mut get)?);
        }
    }
    if kind == ShellKind::Cmd
        && !config
            .args
            .iter()
            .all(|argument| safe_cmd_argument(argument))
    {
        return None;
    }
    for (_, value) in &mut config.env {
        *value = substitute(value, &mut get)?;
    }
    if let Some(cwd) = &run.cwd {
        let (anchor, tail) = if let Some(tail) = cwd.strip_prefix("${file:dir}") {
            (file_dir?, anchored_tail(tail)?)
        } else if let Some(tail) = cwd.strip_prefix("${project:root}") {
            (root?, anchored_tail(tail)?)
        } else if let Some((folder, tail)) = input_cwd_anchor(cwd, &mut input_folder) {
            (folder, anchored_tail(tail)?)
        } else {
            (base, cwd.as_str())
        };
        let tail = substitute(tail, &mut get)?;
        let dir = if tail == "." {
            anchor.to_path_buf()
        } else {
            anchor.join(relative_path(&tail)?)
        };
        config.cwd = Some(dir.to_str()?.to_owned());
    }
    Some(config)
}

fn input_cwd_anchor<'a, 'b>(
    cwd: &'b str,
    input_folder: &mut impl FnMut(&str) -> Option<&'a Path>,
) -> Option<(&'a Path, &'b str)> {
    let rest = cwd.strip_prefix("${input:")?;
    let (key, tail) = rest.split_once('}')?;
    let folder = input_folder(key)?;
    Some((folder, tail))
}

fn anchored_tail(tail: &str) -> Option<&str> {
    if tail.is_empty() {
        Some(".")
    } else {
        tail.strip_prefix('/')
    }
}

fn safe_cmd_argument(text: &str) -> bool {
    !text.contains(['%', '!', '"', '\r', '\n'])
}

fn target_values<'a>(
    variable: ContextVariable,
    targets: impl Iterator<Item = &'a Path>,
) -> Option<Vec<String>> {
    let values: Vec<_> = match variable {
        ContextVariable::FilesPaths => targets.map(native_path).collect::<Option<_>>()?,
        ContextVariable::FilesNames => targets
            .map(|path| winc_editor::file_name(path).map(std::borrow::Cow::into_owned))
            .collect::<Option<_>>()?,
        _ => return None,
    };
    (!values.is_empty()).then_some(values)
}

fn shell_command<'a>(
    text: &str,
    kind: ShellKind,
    mut get: impl FnMut(Reference<'_>) -> Option<String>,
    targets: impl Iterator<Item = &'a Path> + Clone,
) -> Option<String> {
    let mut result = String::with_capacity(text.len());
    let mut delimiter = None;
    let mut escaped = false;
    for (before, reference) in winc_config::plugin::references(text) {
        result.push_str(before);
        for c in before.chars() {
            if escaped {
                escaped = false;
            } else if match kind {
                ShellKind::PowerShell => c == '`' && delimiter != Some('\''),
                ShellKind::Posix | ShellKind::Wsl => c == '\\' && delimiter != Some('\''),
                ShellKind::Fish => c == '\\',
                ShellKind::Nu => c == '\\' && delimiter == Some('"'),
                ShellKind::Cmd => c == '^' && delimiter.is_none(),
            } {
                escaped = true;
            } else if delimiter == Some(c) {
                delimiter = None;
            } else if delimiter.is_none()
                && (c == '"'
                    || c == '\'' && kind != ShellKind::Cmd
                    || c == '`' && kind == ShellKind::Nu)
            {
                delimiter = Some(c);
            }
        }
        if let Some(reference) = reference {
            if escaped {
                return None;
            }
            if let Reference::Context(
                variable @ (ContextVariable::FilesPaths | ContextVariable::FilesNames),
            ) = reference
            {
                for (index, value) in target_values(variable, targets.clone())?.iter().enumerate() {
                    if index != 0 {
                        result.extend(delimiter);
                        result.push(' ');
                        result.extend(delimiter);
                    }
                    push_shell_value(&mut result, value, kind, delimiter)?;
                }
            } else {
                push_shell_value(&mut result, &get(reference)?, kind, delimiter)?;
            }
        }
    }
    // PowerShell 和 Nushell 中以引号开头的第一个词前加调用运算符（`&`、`^`），使它作为程序运行。
    let head = result.trim_start();
    let call = match head.chars().next() {
        Some('\'' | '"' | '\u{2018}'..='\u{201e}') if kind == ShellKind::PowerShell => "& ",
        Some('\'' | '"') if kind == ShellKind::Nu => "^",
        _ => "",
    };
    result.insert_str(result.len() - head.len(), call);
    Some(result)
}

fn push_shell_value(
    result: &mut String,
    value: &str,
    kind: ShellKind,
    delimiter: Option<char>,
) -> Option<()> {
    match (kind, delimiter) {
        (ShellKind::Cmd, _) if !safe_cmd_argument(value) => return None,
        (ShellKind::Cmd, Some(_)) => result.push_str(value),
        (ShellKind::Cmd, None) => {
            result.push('"');
            result.push_str(value);
            result.push('"');
        }
        (ShellKind::Nu, Some('"')) => result.push_str(&nu_double(value)),
        (ShellKind::Nu, Some(delimiter)) if value.contains(delimiter) => return None,
        (ShellKind::Nu, Some(_)) => result.push_str(value),
        (_, Some('"')) => {
            let escape = if kind == ShellKind::PowerShell {
                '`'
            } else {
                '\\'
            };
            for c in value.chars() {
                if c == escape
                    || matches!(c, '"' | '$')
                    || c == '`' && kind != ShellKind::Fish
                    || kind == ShellKind::PowerShell && matches!(c, '\u{201c}'..='\u{201f}')
                {
                    result.push(escape);
                }
                result.push(c);
            }
        }
        (ShellKind::PowerShell, Some('\'')) => result.push_str(&powershell_single(value)),
        (ShellKind::Fish, Some('\'')) => result.push_str(&fish_single(value)),
        (_, Some('\'')) => result.push_str(&value.replace('\'', r"'\''")),
        _ => result.push_str(&quoted(value, kind)),
    }
    Some(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_and_file_variables_preserve_arguments() {
        let setting = "a \"quote\" 'back' \\slash";
        let file = "/work/with space/o'brien.md";
        let get = |reference: Reference<'_>| match reference {
            Reference::Setting("label") => Some(setting.to_owned()),
            Reference::Context(ContextVariable::FilePath) => Some(file.to_owned()),
            _ => None,
        };
        let source = r#"tool --label=${setting:label} ${file:path} ${HOME}"#;
        let shell = shell_command(source, ShellKind::Posix, get, std::iter::empty()).unwrap();
        let expected = format!(
            "tool --label={} {} ${{HOME}}",
            quoted(setting, ShellKind::Posix),
            quoted(file, ShellKind::Posix)
        );
        assert_eq!(shell, expected);
        assert!(
            shell_command(
                source,
                ShellKind::Posix,
                |reference| {
                    if matches!(reference, Reference::Context(_)) {
                        None
                    } else {
                        get(reference)
                    }
                },
                std::iter::empty()
            )
            .is_none()
        );
        let original = r#"tool --label="${setting:label}""#;
        let tool =
            winc_config::plugin::tool_command(original, |_| Some(setting.to_owned())).unwrap();
        assert_eq!(
            winc_config::split_tool_command(&tool, None).unwrap(),
            ["tool", &format!("--label={setting}")]
        );

        let base = Path::new("/project");
        let run = RunConfig {
            name: "Export".into(),
            command: source.into(),
            args: vec!["${file:path}".into()],
            cwd: Some("${file:dir}/out".into()),
            env: vec![("LABEL".into(), "${setting:label}".into())],
        };
        let dir = Path::new("/work/with space");
        let resolved = resolve(
            &run,
            base,
            ShellKind::Posix,
            get,
            (Some(dir), Some(base)),
            std::iter::empty(),
            |_| None,
        )
        .unwrap();
        assert_eq!(resolved.args, [file]);
        assert_eq!(resolved.env, [("LABEL".to_owned(), setting.to_owned())]);
        assert_eq!(resolved.cwd.as_deref(), dir.join("out").to_str());
        let run = RunConfig {
            cwd: Some("${file:dir}/../out".into()),
            ..run
        };
        assert!(
            resolve(
                &run,
                base,
                ShellKind::Posix,
                get,
                (Some(dir), Some(base)),
                std::iter::empty(),
                |_| None
            )
            .is_none()
        );
    }

    #[test]
    fn powershell_runs_a_quoted_first_word_as_a_program() {
        let get = |_: Reference<'_>| Some("/opt/my tool".to_owned());
        let run = |text| shell_command(text, ShellKind::PowerShell, get, std::iter::empty());
        assert_eq!(run("${setting:p} -x").unwrap(), "& '/opt/my tool' -x");
        assert_eq!(
            run(r#" "${setting:p}" -x"#).unwrap(),
            r#" & "/opt/my tool" -x"#
        );
        assert_eq!(run("'/opt/b c' -x").unwrap(), "& '/opt/b c' -x");
        assert_eq!(run("tool '${setting:p}'").unwrap(), "tool '/opt/my tool'");
    }

    #[test]
    fn fish_and_nushell_receive_the_exact_value() {
        let get = |_: Reference<'_>| Some(r#"it's "a\b$"#.to_owned());
        let run = |text, kind| shell_command(text, kind, get, std::iter::empty());
        let fish = |text| run(text, ShellKind::Fish).unwrap();
        assert_eq!(fish("t ${file:path}"), r#"t 'it\'s "a\\b$'"#);
        assert_eq!(fish(r#"t "${file:path}""#), r#"t "it's \"a\\b\$""#);
        assert_eq!(fish("t '${file:path}'"), r#"t 'it\'s "a\\b$'"#);
        let nu = |text| run(text, ShellKind::Nu);
        assert_eq!(nu("t ${file:path}").unwrap(), r#"t "it's \"a\\b$""#);
        assert_eq!(nu(r#"t "${file:path}""#).unwrap(), r#"t "it's \"a\\b$""#);
        assert!(nu("t '${file:path}'").is_none());
        assert_eq!(nu("${file:path} -x").unwrap(), r#"^"it's \"a\\b$" -x"#);
    }

    #[test]
    fn file_targets_expand_as_separate_shell_words_and_arguments() {
        let run = RunConfig {
            name: "Export".into(),
            command: "tool ${files:paths} \"${files:names}\"".into(),
            args: vec!["before".into(), "${files:paths}".into(), "after".into()],
            cwd: None,
            env: Vec::new(),
        };
        let paths = [
            Path::new("/work/a file.txt"),
            Path::new("/work/o'brien.txt"),
        ];
        let resolved = resolve(
            &run,
            Path::new("/work"),
            ShellKind::Posix,
            |_| None,
            (None, None),
            paths.into_iter(),
            |_| None,
        )
        .unwrap();
        assert_eq!(
            resolved.command,
            "tool '/work/a file.txt' '/work/o'\\''brien.txt' \"a file.txt\" \"o'brien.txt\""
        );
        assert_eq!(
            resolved.args,
            ["before", "/work/a file.txt", "/work/o'brien.txt", "after"]
        );
    }
}
