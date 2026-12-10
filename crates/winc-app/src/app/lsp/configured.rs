//! 用户为各语言服务器写的设置（`lsp.servers`），按服务器的程序名取用：初始化选项和环境变量在
//! 启动时交给服务器，改变后重新启动；设置在运行中查询，改变后通知服务器。

use std::collections::BTreeMap;
use std::path::Path;

use winc_config::{Json, LspServer};

use super::*;

/// 各服务器的设置，键是程序名（见 [`server_name`]）。
pub(super) type Servers = BTreeMap<String, LspServer>;

/// 返回程序 `program` 在 `lsp.servers` 中的名字：文件名去掉 Windows 的可执行扩展名，例如
/// `clangd.exe` 为 `clangd`。
pub(super) fn server_name(program: &Path) -> String {
    let name = program.file_name().unwrap_or(program.as_os_str());
    let name = name.to_string_lossy();
    let stem = name.rsplit_once('.').and_then(|(stem, extension)| {
        ["exe", "cmd", "bat"]
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
            .then_some(stem)
    });
    stem.unwrap_or(&name).to_owned()
}

/// 返回设置 `servers` 中给程序 `program` 的初始化选项（JSON 原文）和环境变量。
fn launch_of(servers: &Servers, program: &Path) -> (Option<String>, Vec<(String, String)>) {
    let Some(server) = servers.get(&server_name(program)) else {
        return (None, Vec::new());
    };
    let options = server.initialization_options.as_ref().map(Json::compact);
    let env = server.env.iter().map(|(k, v)| (k.clone(), v.clone()));
    (options, env.collect())
}

/// 返回设置 `servers` 中给服务器 `key` 的 `settings`（JSON 原文）。
pub(super) fn settings_of(servers: &Servers, key: &ServerKey) -> Option<String> {
    let server = servers.get(&server_name(&key.program))?;
    server.settings.as_ref().map(Json::compact)
}

impl ServerKey {
    /// 按设置 `servers` 填入用户的初始化选项和环境变量。
    pub(super) fn configured(mut self, servers: &Servers) -> Self {
        (self.user_options, self.env) = launch_of(servers, &self.program);
        self
    }

    /// 是否按设置 `servers` 启动：初始化选项和环境变量与设置中的相同。
    pub(super) fn launches_with(&self, servers: &Servers) -> bool {
        let (options, env) = launch_of(servers, &self.program);
        self.user_options == options && self.env == env
    }

    /// 返回初始化请求中的选项（JSON 原文）：用户的选项加上 Winc 自己的（如 Vue 插件）。
    ///
    /// 两边都写了的键用用户的值；都是数组时合在一起，用户的在前，使用户加的插件与 Vue 插件
    /// 同时加载。
    pub(super) fn initialization_options(&self) -> Option<String> {
        let (own, user) = match (&self.options, &self.user_options) {
            (Some(own), Some(user)) => (own, user),
            (own, user) => return user.clone().or_else(|| own.clone()),
        };
        let (Some(Json::Object(own)), Some(Json::Object(mut merged))) =
            (Json::parse(own), Json::parse(user))
        else {
            return Some(user.clone());
        };
        for (name, value) in own {
            match (merged.get_mut(&name), value) {
                (Some(Json::Array(items)), Json::Array(added)) => items.extend(added),
                (Some(_), _) => {}
                (None, value) => {
                    merged.insert(name, value);
                }
            }
        }
        Some(Json::Object(merged).compact())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// 程序为 `program`、带有 Winc 自己的选项 `own` 的服务器。
    fn key(program: &str, own: Option<&str>) -> ServerKey {
        ServerKey {
            root: PathBuf::from("/work"),
            program: PathBuf::from(program),
            args: Vec::new(),
            options: own.map(str::to_owned),
            user_options: None,
            env: Vec::new(),
        }
    }

    #[test]
    fn servers_are_named_by_program_without_windows_extensions() {
        assert_eq!(
            server_name(Path::new("/usr/bin/rust-analyzer")),
            "rust-analyzer"
        );
        assert_eq!(server_name(Path::new("C:/llvm/clangd.EXE")), "clangd");
        assert_eq!(
            server_name(Path::new("/npm/pyright-langserver.cmd")),
            "pyright-langserver"
        );
        assert_eq!(server_name(Path::new("/opt/lsp/server.py")), "server.py");
    }

    #[test]
    fn launch_follows_the_settings_of_the_same_server() {
        let mut servers = Servers::new();
        let clangd = LspServer {
            initialization_options: Some(Json::object([("fallbackFlags", Json::Null)])),
            env: BTreeMap::from([("CC".to_owned(), "clang".to_owned())]),
            ..LspServer::default()
        };
        servers.insert("clangd".into(), clangd);
        let configured = key("/bin/clangd", None).configured(&servers);
        assert_eq!(
            configured.user_options.as_deref(),
            Some(r#"{"fallbackFlags":null}"#)
        );
        assert_eq!(configured.env, [("CC".to_owned(), "clang".to_owned())]);
        assert!(configured.launches_with(&servers));
        assert!(!key("/bin/clangd", None).launches_with(&servers));
        assert!(key("/bin/gopls", None).launches_with(&servers));
        servers.get_mut("clangd").unwrap().env.clear();
        assert!(!configured.launches_with(&servers));
    }

    #[test]
    fn user_options_are_merged_with_the_vue_plugin() {
        let own = r#"{"plugins":[{"name":"vue"}],"hostInfo":"winc"}"#;
        let mut key = key("/bin/typescript-language-server", Some(own));
        assert_eq!(key.initialization_options().as_deref(), Some(own));
        key.user_options = Some(r#"{"plugins":[{"name":"user"}],"hostInfo":"mine"}"#.into());
        assert_eq!(
            key.initialization_options().as_deref(),
            Some(r#"{"hostInfo":"mine","plugins":[{"name":"user"},{"name":"vue"}]}"#)
        );
    }
}
