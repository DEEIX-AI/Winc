//! Agent Client Protocol（ACP）：客户端发给 agent 的请求、agent 发来的消息，以及归一化后的事件。
//!
//! 按 v1 实现，实测的三个 agent（Claude Code、Codex、OpenCode）都这样应答。客户端不提供文件与
//! 终端能力，agent 自己读写文件、运行命令；需要用户决定的操作由 agent 以 `session/request_permission`
//! 请求，这里把它归成一个事件，由引擎交给用户应答。

mod decode;
mod encode;
mod persist;
mod types;

pub use decode::{Meaning, auth_required, meaning, negotiated, session, sign_in_words, stop};
pub use types::*;

pub(crate) use encode::{
    cancel, config, fork_session, initialize, load_session, mode, model, new_session, permission,
    prompt,
};

/// `initialize` 请求。
pub const INITIALIZE: &str = "initialize";
/// `session/new` 请求。
pub const NEW_SESSION: &str = "session/new";
/// `session/load` 请求。
pub const LOAD_SESSION: &str = "session/load";
/// `session/fork` 请求（实验性）。
pub const FORK_SESSION: &str = "session/fork";
/// `session/prompt` 请求。
pub const PROMPT: &str = "session/prompt";
/// `session/cancel` 通知。
pub const CANCEL: &str = "session/cancel";
/// `session/set_config_option` 请求。
pub const SET_CONFIG: &str = "session/set_config_option";
/// `session/set_model` 请求，旧写法。
pub const SET_MODEL: &str = "session/set_model";
/// `session/set_mode` 请求，旧写法。
pub const SET_MODE: &str = "session/set_mode";
/// `session/update` 通知。
pub const UPDATE: &str = "session/update";
/// `session/request_permission` 请求。
pub const REQUEST_PERMISSION: &str = "session/request_permission";

#[cfg(test)]
mod tests {
    use winc_config::Json;

    use super::*;

    /// 发出的请求按协议的写法：v1 的初始化、一条文字消息、权限请求的两种应答。
    #[test]
    fn requests_follow_the_protocol() {
        let hello = initialize("winc", "1.0");
        assert_eq!(hello.get("protocolVersion"), Some(&Json::Number(1.0)));
        assert_eq!(
            hello
                .get("clientCapabilities")
                .and_then(|caps| caps.get("terminal")),
            Some(&Json::Bool(false))
        );
        assert_eq!(hello.get("info"), None, "只按 v1 的写法初始化");

        let prompt = prompt("ses_1", "你好");
        assert_eq!(
            prompt,
            Json::parse(r#"{"sessionId":"ses_1","prompt":[{"type":"text","text":"你好"}]}"#)
                .unwrap()
        );
        assert_eq!(
            load_session("C:/work", "ses_1")
                .get("sessionId")
                .and_then(Json::as_str),
            Some("ses_1")
        );
        assert_eq!(new_session("C:/work").get("sessionId"), None);
        let fork = fork_session("C:/work", "ses_1");
        assert_eq!(fork.get("cwd").and_then(Json::as_str), Some("C:/work"));
        assert_eq!(fork.get("sessionId").and_then(Json::as_str), Some("ses_1"));

        assert_eq!(
            permission(Some("allow")),
            Json::parse(r#"{"outcome":{"outcome":"selected","optionId":"allow"}}"#).unwrap()
        );
        assert_eq!(
            permission(None),
            Json::parse(r#"{"outcome":{"outcome":"cancelled"}}"#).unwrap()
        );
    }

    /// 工具调用与配置选项写进会话文件后读回不变。
    #[test]
    fn tools_and_options_survive_a_save() {
        let tool = Tool {
            title: "修改 a.rs".to_owned(),
            kind: ToolKind::Edit,
            status: Status::Cancelled,
            content: vec![
                Content::Text("完成".to_owned()),
                Content::Diff {
                    path: "/w/a.rs".to_owned(),
                    old: None,
                    new: "fn main() {}".to_owned(),
                },
            ],
            locations: vec![Location {
                path: "/w/a.rs".to_owned(),
                line: Some(3),
            }],
            mcp: true,
        };
        assert_eq!(Tool::load(&tool.save()), Some(tool));

        let option = ConfigOption {
            id: "model".to_owned(),
            name: "Model".to_owned(),
            category: Some("model".to_owned()),
            current: Some("a".to_owned()),
            legacy: true,
            values: vec![Choice {
                value: "a".to_owned(),
                name: "A".to_owned(),
                description: None,
            }],
        };
        assert_eq!(ConfigOption::load(&option.save()), option);

        let choice = PermissionOption {
            id: "allow".to_owned(),
            name: "允许".to_owned(),
            kind: PermissionKind::AllowAlways,
        };
        assert_eq!(PermissionOption::load(&choice.save()), Some(choice));
    }
}
