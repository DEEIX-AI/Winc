//! 各台远端主机的设置（`remote.hosts`）：按主机给出语言服务器和格式化命令、终端的 shell、环境
//! 变量和服务程序的安装目录。

use super::*;

/// 把「主机 → 设置」的对象读入 `out`，无法理解的地方记入 `problems`，文案中用 `name` 指代
/// 这一项。
///
/// 键去掉首尾空白后须是有效的连接目标（见 `winc_backend::Target`），去掉空白后相同的两个键只取
/// 第一个。每一项可以写 `lspCommands`、`formatCommands`（读法同 `lsp.commands`、
/// `format.commands`）、`shell`、`env` 和 `serverDir`。写错的部分略过，其余仍然生效。
pub(super) fn read_hosts(
    value: &Json,
    name: &str,
    out: &mut BTreeMap<String, RemoteHost>,
    problems: &mut Vec<String>,
) {
    let Some(hosts) = value.as_object() else {
        problems.push(t!("config-not-object", name = name));
        return;
    };
    for (host, value) in hosts {
        let entry = format!("{name}.{host}");
        let key = host.trim();
        if winc_backend::Target::new(key).is_none() {
            problems.push(t!("config-remote-host-invalid", name = entry));
            continue;
        }
        let Some(fields) = value.as_object() else {
            problems.push(t!("config-not-object", name = entry));
            continue;
        };
        if out.contains_key(key) {
            problems.push(t!("config-remote-host-duplicate", name = entry));
            continue;
        }
        let mut read = RemoteHost::default();
        for (field, value) in fields {
            let item = format!("{entry}.{field}");
            match field.as_str() {
                "lspCommands" => {
                    read_server_commands(value, &item, &mut read.lsp_commands, problems);
                }
                "formatCommands" => {
                    read_commands(value, &item, &mut read.format_commands, problems);
                }
                "shell" => read.shell = read_trimmed(value, &item, problems),
                "env" => read.env = read_env(value, &item, problems),
                "serverDir" => read.server_dir = read_trimmed(value, &item, problems),
                _ => problems.push(t!("config-unknown-key", key = item)),
            }
        }
        out.insert(key.to_owned(), read);
    }
}

/// 读取字符串设置并去掉首尾空白，规则见 [`read_string`]。
fn read_trimmed(value: &Json, name: &str, problems: &mut Vec<String>) -> Option<String> {
    read_string(value, name, problems).map(|text| text.trim().to_owned())
}

/// 读取环境变量的对象：值须是字符串，变量名不能为空，也不能含 `=` 或空字符。不符合的变量略过，
/// 记入 `problems`。整个值不是这样的对象时返回空的映射。
fn read_env(value: &Json, name: &str, problems: &mut Vec<String>) -> BTreeMap<String, String> {
    let Some(env) = string_map(value) else {
        problems.push(t!("config-not-string-map", name = name));
        return BTreeMap::new();
    };
    (env.into_iter())
        .filter(|(key, _)| {
            let ok = RemoteHost::env_name_valid(key);
            if !ok {
                problems.push(t!(
                    "config-env-name-invalid",
                    name = format!("{name}.{key}")
                ));
            }
            ok
        })
        .collect()
}

/// 返回 `remote.hosts` 要写出的值，没有任何一台主机时不写出。
pub(super) fn hosts_json(hosts: &BTreeMap<String, RemoteHost>) -> Option<Json> {
    let entry = |host: &RemoteHost| {
        let env = (!host.env.is_empty()).then(|| {
            let pairs = (host.env.iter()).map(|(k, v)| (k.as_str(), Json::String(v.clone())));
            Json::object(pairs)
        });
        let fields = [
            server_commands_json(&host.lsp_commands).map(|value| ("lspCommands", value)),
            commands_json(&host.format_commands).map(|value| ("formatCommands", value)),
            (host.shell.clone()).map(|shell| ("shell", Json::String(shell))),
            env.map(|value| ("env", value)),
            (host.server_dir.clone()).map(|dir| ("serverDir", Json::String(dir))),
        ];
        Json::object(fields.into_iter().flatten())
    };
    let pairs = hosts
        .iter()
        .map(|(name, host)| (name.as_str(), entry(host)));
    (!hosts.is_empty()).then(|| Json::object(pairs))
}
