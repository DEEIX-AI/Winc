//! 远端终端的环境变量：用户为那台主机设置的变量（见 `winc_backend::remote::env`）写进交给 `ssh`
//! 的远端命令，由那里的 shell 设置。运行配置自己的变量接在其后，同名时后者生效。

use winc_backend::Target;
use winc_backend::remote::{self, PATH_REFERENCE};
use winc_pty::scripts::single_quoted;

/// 在远端终端的启动命令 `start`（以 `exec ` 开头，由 POSIX 写法的 shell 或 csh、fish 解释）中
/// 加上主机 `target` 的变量。SSH 主机上的终端在 `COLORTERM` 未设置时声明支持真彩色。
pub(in crate::app::terminal) fn with_posix_env(start: String, target: &Target) -> String {
    posix_start(start, &remote::env(target), target.is_ssh())
}

/// 对于 SSH 终端，由 `sh` 补上缺失的真彩色声明，不依赖登录 shell 的语法或 SSH 服务端的环境
/// 变量转发设置。随后经 `env` 设置主机的变量：用户设置的值（含空值）优先，也不会被 `sh` 过滤。
fn posix_start(start: String, host: &[(String, String)], ssh: bool) -> String {
    const TRUECOLOR: &str = r#": "${COLORTERM=truecolor}"; export COLORTERM; exec "$@""#;
    let Some(rest) = start.strip_prefix("exec ") else {
        return start;
    };
    let mut command = match ssh {
        true => format!("exec /bin/sh -c {} winc ", single_quoted(TRUECOLOR)),
        false => "exec ".to_owned(),
    };
    let words = posix_words(host, &[]);
    if !words.is_empty() {
        command.push_str("env");
        command.push_str(&words);
        command.push(' ');
    }
    command.push_str(rest);
    command
}

/// 返回交给 `env` 的各个 `名=值` 参数，每个前面有一个空格：先是主机 `target` 的变量，再是
/// `extra` 中的变量（每项是变量名和值），`env` 按顺序设置，同名时后者生效。没有变量时为空。
///
/// 每个变量写成一个单引号括起的 `名=值`。主机的 `PATH` 的值中的 `$PATH` 留在引号之外的双引号
/// 里，由那台主机的 shell 展开为它原有的 `PATH`。`extra` 的值按字面传递。以 `-` 开头的变量名
/// 会被 `env` 当作选项，略过。
pub(in crate::app::terminal) fn posix_env_words(
    target: &Target,
    extra: &[(String, String)],
) -> String {
    posix_words(&remote::env(target), extra)
}

/// 同 [`posix_env_words`]，主机的变量由 `host` 给出。
pub(in crate::app::terminal) fn posix_words(
    host: &[(String, String)],
    extra: &[(String, String)],
) -> String {
    let mut words = String::new();
    for (name, value) in host {
        if name.starts_with('-') {
            continue;
        }
        let text = format!("{name}={value}");
        let quoted: Vec<String> = match name.as_str() {
            "PATH" => text.split(PATH_REFERENCE).map(single_quoted).collect(),
            _ => vec![single_quoted(&text)],
        };
        words.push(' ');
        words.push_str(&quoted.join("\"$PATH\""));
    }
    for (name, value) in extra.iter().filter(|(name, _)| !name.starts_with('-')) {
        words.push(' ');
        words.push_str(&single_quoted(&format!("{name}={value}")));
    }
    words
}

/// 返回在登录 shell 为 PowerShell 的 Windows 主机 `target` 上设置变量的语句，接在远端命令之前：
/// 先是主机的变量，再是 `extra` 中的变量（变量名和值），同名时后者生效。没有变量时为空。
///
/// 值包在单引号里，其中的单引号写成两个。主机的 `PATH` 中的 `$PATH` 换成 `$env:PATH`，主机的
/// 变量名只接受字母、数字和 `_`。`extra` 的变量名写成 `${env:名}`，其中的 `{`、`}` 和反引号前
/// 加反引号。
pub(in crate::app::terminal) fn powershell_env(
    target: &Target,
    extra: &[(String, String)],
) -> String {
    let quote = |text: &str| format!("'{}'", text.replace('\'', "''"));
    let mut line = String::new();
    for (name, value) in remote::env(target) {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let value = match name.eq_ignore_ascii_case("PATH") {
            true => (value.split(PATH_REFERENCE).map(quote))
                .collect::<Vec<_>>()
                .join(" + $env:PATH + "),
            false => quote(&value),
        };
        line.push_str(&format!("$env:{name} = {value}; "));
    }
    for (name, value) in extra {
        let mut escaped = String::new();
        for c in name.chars() {
            if matches!(c, '{' | '}' | '`') {
                escaped.push('`');
            }
            escaped.push(c);
        }
        line.push_str(&format!("${{env:{escaped}}} = {}; ", quote(value)));
    }
    line
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// SSH 声明支持真彩色，但不覆盖远端已有的值或用户为主机设置的值。
    #[test]
    fn ssh_terminal_advertises_truecolor_only_when_unset() {
        let start =
            String::from(r#"exec /bin/sh -c 'printf "%s|%s|" "${COLORTERM-unset}" "$TERM"'"#);
        for (ssh, inherited, configured, expected) in [
            (true, None, None, "truecolor"),
            (true, Some("24bit"), None, "24bit"),
            (true, Some(""), None, ""),
            (true, Some("24bit"), Some(""), ""),
            (true, Some("truecolor"), Some("x'y $HOME"), "x'y $HOME"),
            (false, None, None, "unset"),
        ] {
            let host = configured
                .map(|value| vec![("COLORTERM".to_owned(), value.to_owned())])
                .unwrap_or_default();
            let command = posix_start(start.clone(), &host, ssh);
            let mut shell = std::process::Command::new("/bin/sh");
            shell
                .args(["-c", &command])
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("TERM", "xterm-256color");
            if let Some(value) = inherited {
                shell.env("COLORTERM", value);
            }
            let output = shell.output().unwrap();
            assert!(output.status.success(), "{command}: {:?}", output.stderr);
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                format!("{expected}|xterm-256color|"),
            );
        }
    }

    /// 不符合 shell 变量名规则的设置也必须按原文交给终端中的程序。
    #[test]
    fn ssh_terminal_preserves_host_environment() {
        let host = [
            ("foo-bar".to_owned(), "x'y $HOME".to_owned()),
            ("hello.world".to_owned(), String::new()),
            ("PATH".to_owned(), "/custom/bin".to_owned()),
        ];
        let command = posix_start("exec /usr/bin/env".to_owned(), &host, true);
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &command])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert!(output.status.success(), "{command}: {:?}", output.stderr);
        let text = String::from_utf8_lossy(&output.stdout);
        for expected in [
            "foo-bar=x'y $HOME",
            "hello.world=",
            "PATH=/custom/bin",
            "COLORTERM=truecolor",
        ] {
            assert!(text.lines().any(|line| line == expected), "{text}");
        }
    }
}
