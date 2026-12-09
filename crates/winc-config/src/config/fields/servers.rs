//! 各语言服务器的设置（`lsp.servers`）：按服务器的程序名给出设置、初始化选项和环境变量。

use super::*;

/// 把「服务器 → 设置」的对象读入 `out`，无法理解的地方记入 `problems`，文案中用 `name` 指代
/// 这一项。
///
/// 每一项可以写 `settings`（对象）、`initializationOptions`（任意值）和 `env`（值为字符串的
/// 对象）；写错的部分略过，其余部分照常生效。空对象也保留，表示用户为这个服务器留了位置。
pub(super) fn read_servers(
    value: &Json,
    name: &str,
    out: &mut BTreeMap<String, LspServer>,
    problems: &mut Vec<String>,
) {
    let Some(servers) = value.as_object() else {
        problems.push(t!("config-not-object", name = name));
        return;
    };
    for (server, value) in servers {
        let entry = format!("{name}.{server}");
        let Some(fields) = value.as_object().filter(|_| !server.trim().is_empty()) else {
            problems.push(t!("config-not-object", name = entry));
            continue;
        };
        let mut read = LspServer::default();
        for (key, value) in fields {
            let item = format!("{entry}.{key}");
            match key.as_str() {
                "settings" if value.as_object().is_some() => read.settings = Some(value.clone()),
                "settings" => problems.push(t!("config-not-object", name = item)),
                "initializationOptions" => read.initialization_options = Some(value.clone()),
                "env" => match string_map(value) {
                    Some(env) => read.env = env,
                    None => problems.push(t!("config-not-string-map", name = item)),
                },
                _ => problems.push(t!("config-unknown-key", key = item)),
            }
        }
        out.insert(server.clone(), read);
    }
}

/// 值都是字符串的对象转成映射；不是这样的对象时返回 `None`。
pub(super) fn string_map(value: &Json) -> Option<BTreeMap<String, String>> {
    (value.as_object()?.iter())
        .map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
        .collect()
}

/// 返回 `lsp.servers` 要写出的值；没有任何一项时不写出。
pub(super) fn servers_json(servers: &BTreeMap<String, LspServer>) -> Option<Json> {
    let entry = |server: &LspServer| {
        let env = (!server.env.is_empty()).then(|| {
            let pairs = server
                .env
                .iter()
                .map(|(k, v)| (k.as_str(), Json::String(v.clone())));
            ("env", Json::object(pairs))
        });
        let fields = [
            server.settings.clone().map(|value| ("settings", value)),
            (server.initialization_options.clone()).map(|value| ("initializationOptions", value)),
            env,
        ];
        Json::object(fields.into_iter().flatten())
    };
    let pairs = servers
        .iter()
        .map(|(name, server)| (name.as_str(), entry(server)));
    (!servers.is_empty()).then(|| Json::object(pairs))
}
