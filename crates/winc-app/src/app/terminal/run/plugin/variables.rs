//! 展开插件命令的设置值、文件路径和项目路径。

use super::*;

pub(super) fn resolve<'a>(
    run: &RunConfig,
    base: &Path,
    kind: ShellKind,
    mut get: impl FnMut(Reference<'_>) -> Option<String>,
    file_dir: Option<&Path>,
    root: Option<&Path>,
    mut input_folder: impl FnMut(&str) -> Option<&'a Path>,
) -> Option<RunConfig> {
    let mut config = run.clone();
    config.command = shell_command(&run.command, kind, &mut get)?;
    for argument in &mut config.args {
        *argument = substitute(argument, &mut get)?;
        if kind == ShellKind::Cmd && !safe_cmd_argument(argument) {
            return None;
        }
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

fn shell_command(
    text: &str,
    kind: ShellKind,
    mut get: impl FnMut(Reference<'_>) -> Option<String>,
) -> Option<String> {
    let mut result = String::with_capacity(text.len());
    let mut delimiter = None;
    let mut escaped = false;
    let mut first = true;
    let mut word = false;
    for (before, reference) in winc_config::plugin::references(text) {
        result.push_str(before);
        for c in before.chars() {
            if escaped {
                escaped = false;
            } else if match kind {
                ShellKind::PowerShell => c == '`' && delimiter != Some('\''),
                ShellKind::Posix | ShellKind::Wsl => c == '\\' && delimiter != Some('\''),
                ShellKind::Cmd => c == '^' && delimiter.is_none(),
            } {
                escaped = true;
            } else if delimiter == Some(c) {
                delimiter = None;
            } else if delimiter.is_none() && (c == '"' || c == '\'' && kind != ShellKind::Cmd) {
                delimiter = Some(c);
                word = true;
            } else if delimiter.is_none() && c.is_whitespace() {
                first &= !word;
            } else {
                word = true;
            }
        }
        if let Some(reference) = reference {
            if escaped {
                return None;
            }
            let value = get(reference)?;
            if kind == ShellKind::Cmd {
                if !safe_cmd_argument(&value) {
                    return None;
                }
                if delimiter.is_some() {
                    result.push_str(&value);
                } else {
                    result.push('"');
                    result.push_str(&value);
                    result.push('"');
                }
            } else {
                if first && !word && kind == ShellKind::PowerShell {
                    result.push_str("& ");
                }
                match delimiter {
                    Some('"') => {
                        let escape = if kind == ShellKind::PowerShell {
                            '`'
                        } else {
                            '\\'
                        };
                        for c in value.chars() {
                            if c == escape
                                || matches!(c, '"' | '$' | '`')
                                || kind == ShellKind::PowerShell
                                    && matches!(c, '\u{201c}'..='\u{201f}')
                            {
                                result.push(escape);
                            }
                            result.push(c);
                        }
                    }
                    Some('\'') if kind != ShellKind::PowerShell => {
                        result.push_str(&value.replace('\'', r"'\''"))
                    }
                    Some('\'') => result.push_str(&powershell_single(&value)),
                    _ => result.push_str(&quoted(&value, kind)),
                }
            }
            word = true;
        }
    }
    Some(result)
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
        let shell = shell_command(source, ShellKind::Posix, get).unwrap();
        let expected = format!(
            "tool --label={} {} ${{HOME}}",
            quoted(setting, ShellKind::Posix),
            quoted(file, ShellKind::Posix)
        );
        assert_eq!(shell, expected);
        assert!(
            shell_command(source, ShellKind::Posix, |reference| {
                if matches!(reference, Reference::Context(_)) {
                    None
                } else {
                    get(reference)
                }
            })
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
            Some(dir),
            Some(base),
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
                Some(dir),
                Some(base),
                |_| None
            )
            .is_none()
        );
    }
}
