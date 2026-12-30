//! 解码 agent 的应答、通知与请求。
//!
//! 字段缺失或类型不对时整条忽略：协议允许 agent 省略可选字段，也不保证将来不新增字段。

use winc_config::Json;

use super::{
    Choice, ConfigOption, Content, Location, Negotiated, PermissionKind, PermissionOption,
    PlanEntry, PlanStatus, REQUEST_PERMISSION, Status, StopReason, ToolKind, ToolUpdate, UPDATE,
    Update,
};
use crate::json::{count, list, text};
use crate::rpc::{Message, RpcError};

/// 需要登录的错误码。
const AUTH_REQUIRED: i64 = -32000;
/// 标题最多保留的字符数。
const MAX_TITLE: usize = 2000;

/// 斜杠命令最多保留的条数。
const MAX_COMMANDS: usize = 500;

/// 一条消息对一个任务意味着什么。
#[derive(Debug, Clone, PartialEq)]
pub enum Meaning {
    /// 与这个任务无关，或者不需要处理。
    Ignored,
    /// 会话的更新。
    Update(Update),
    /// agent 请求执行一次操作的许可。
    Permission {
        /// 请求的编号，应答时原样带回。
        id: Json,
        /// 请求执行的那次调用。
        tool: ToolUpdate,
        /// 可以选择的选项。
        options: Vec<PermissionOption>,
    },
    /// 客户端不支持的请求，需要拒绝。
    Unsupported {
        /// 请求的编号。
        id: Json,
        /// 方法名。
        method: String,
    },
}

/// 判断一条请求或通知对会话 `session` 意味着什么。没有写会话编号的消息当作发给它的。
pub fn meaning(message: &Message, session: Option<&str>) -> Meaning {
    let belongs = |params: &Json| {
        text(params, "sessionId").is_none_or(|id| session.is_none_or(|own| own == id))
    };
    match message {
        Message::Request { id, method, params }
            if method == REQUEST_PERMISSION && belongs(params) =>
        {
            match permission(params) {
                Some((tool, options)) => Meaning::Permission {
                    id: id.clone(),
                    tool,
                    options,
                },
                None => Meaning::Unsupported {
                    id: id.clone(),
                    method: method.clone(),
                },
            }
        }
        Message::Request { id, method, .. } => Meaning::Unsupported {
            id: id.clone(),
            method: method.clone(),
        },
        Message::Notice { method, params } if method == UPDATE && belongs(params) => params
            .get("update")
            .and_then(update)
            .map(Meaning::Update)
            .unwrap_or(Meaning::Ignored),
        Message::Notice { .. } | Message::Response { .. } => Meaning::Ignored,
    }
}

/// 读取 `session/update` 的 `update` 对象。
pub fn update(value: &Json) -> Option<Update> {
    let chunk = || {
        let content = value.get("content")?;
        (text(content, "type") == Some("text"))
            .then(|| text(content, "text").unwrap_or_default())
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    Some(match text(value, "sessionUpdate")? {
        "user_message_chunk" => Update::User(chunk()?),
        "agent_message_chunk" => Update::Agent {
            text: chunk()?,
            message: text(value, "messageId").map(str::to_owned),
        },
        "agent_thought_chunk" => Update::Thought(chunk()?),
        "tool_call" | "tool_call_update" => Update::Tool(tool(value)?),
        "plan" => Update::Plan(
            list(value, "entries")
                .iter()
                .filter_map(plan_entry)
                .collect(),
        ),
        "config_option_update" => Update::Config(
            list(value, "configOptions")
                .iter()
                .filter_map(option)
                .collect(),
        ),
        "available_commands_update" => Update::Commands(
            list(value, "availableCommands")
                .iter()
                .filter_map(|command| {
                    let name = text(command, "name")?.trim_start_matches('/');
                    if name.is_empty()
                        || name.len() > 128
                        || name.contains(['/', '@'])
                        || name.contains(char::is_whitespace)
                        || name.contains(char::is_control)
                    {
                        return None;
                    }
                    let brief = |s: &str| {
                        s.split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(160)
                            .collect()
                    };
                    Some(super::SlashCommand {
                        name: name.to_owned(),
                        description: brief(text(command, "description").unwrap_or_default()),
                        hint: brief(
                            command
                                .get("input")
                                .and_then(|v| text(v, "hint"))
                                .unwrap_or_default(),
                        ),
                    })
                })
                .take(MAX_COMMANDS)
                .collect(),
        ),
        "usage_update" => Update::Usage {
            used: count(value, "used")?,
            size: count(value, "size")?,
        },
        _ => return None,
    })
}

/// 读取初始化的应答。只按 v2 应答的 agent 没有 `agentCapabilities`，返回 `None`。
pub fn negotiated(result: &Json) -> Option<Negotiated> {
    let capabilities = result.get("agentCapabilities")?;
    let about = result.get("agentInfo").and_then(|info| {
        let name = text(info, "title").or_else(|| text(info, "name"))?;
        Some(match text(info, "version") {
            Some(version) => format!("{name} {version}"),
            None => name.to_owned(),
        })
    });
    Some(Negotiated {
        load_session: capabilities.get("loadSession").and_then(Json::as_bool) == Some(true),
        fork_session: capabilities
            .get("sessionCapabilities")
            .and_then(|caps| caps.get("fork"))
            .is_some_and(|fork| matches!(fork, Json::Object(_)) || fork.as_bool() == Some(true)),
        logins: list(result, "authMethods")
            .iter()
            .filter_map(|method| text(method, "name").map(str::to_owned))
            .collect(),
        about,
    })
}

/// 读取新建或恢复会话的应答：会话编号与配置选项。
pub fn session(result: &Json) -> Option<(String, Vec<ConfigOption>)> {
    let id = text(result, "sessionId")?.to_owned();
    let options: Vec<ConfigOption> = list(result, "configOptions")
        .iter()
        .filter_map(option)
        .collect();
    // 旧写法：模型与模式各是一个字段。
    let options = if options.is_empty() {
        legacy(result)
    } else {
        options
    };
    Some((id, options))
}

/// 读取旧写法的 `models` 与 `modes`。
fn legacy(result: &Json) -> Vec<ConfigOption> {
    let mut options = Vec::new();
    for (key, label, category, current) in [
        ("models", "Model", "model", "currentModelId"),
        ("modes", "Mode", "mode", "currentModeId"),
    ] {
        let Some(field) = result.get(key) else {
            continue;
        };
        let values: Vec<Choice> = list(
            field,
            if key == "models" {
                "availableModels"
            } else {
                "availableModes"
            },
        )
        .iter()
        .filter_map(|item| {
            Some(Choice {
                value: text(item, if key == "models" { "modelId" } else { "id" })?.to_owned(),
                name: text(item, "name").map(clip_title).unwrap_or_default(),
                description: text(item, "description").map(clip_title),
            })
        })
        .collect();
        options.push(ConfigOption {
            id: category.to_owned(),
            name: label.to_owned(),
            category: Some(category.to_owned()),
            current: text(field, current).map(str::to_owned),
            legacy: true,
            values,
        });
    }
    options
}

/// 读取一个配置选项：模型、推理档位、权限模式等。
fn option(value: &Json) -> Option<ConfigOption> {
    let id = text(value, "id")?;
    let values = list(value, "options")
        .iter()
        .filter_map(|item| {
            Some(Choice {
                value: text(item, "value")?.to_owned(),
                name: text(item, "name")
                    .map(clip_title)
                    .unwrap_or_else(|| id.to_owned()),
                description: text(item, "description").map(clip_title),
            })
        })
        .collect();
    Some(ConfigOption {
        id: id.to_owned(),
        name: text(value, "name")
            .map(clip_title)
            .unwrap_or_else(|| id.to_owned()),
        category: text(value, "category").map(str::to_owned),
        current: text(value, "currentValue")
            .or_else(|| text(value, "current"))
            .map(str::to_owned),
        legacy: false,
        values,
    })
}

/// 读取一轮结束的原因；没有给出时按正常结束。
pub fn stop(result: &Json) -> StopReason {
    text(result, "stopReason")
        .map(StopReason::parse)
        .unwrap_or(StopReason::EndTurn)
}

/// 错误是否表示需要先登录：协议规定的错误码，或说明文字里的登录字样。
pub fn auth_required(error: &RpcError) -> bool {
    error.code == AUTH_REQUIRED || sign_in_words(&error.message)
}

/// 文字里是否有登录、授权的字样。agent 不都在协议里报告没登录：有的直接退出，只在标准错误的末尾
/// 提一句。
pub fn sign_in_words(text: &str) -> bool {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    words.iter().any(|word| {
        word == "auth"
            || word.starts_with("authenticat")
            || word.starts_with("authoriz")
            || word.starts_with("unauthenticat")
            || word.starts_with("unauthoriz")
            || word.starts_with("oauth")
            || word == "login"
            || word == "signin"
    }) || words.windows(2).any(|pair| {
        pair == ["logged", "out"]
            || pair == ["sign", "in"]
            || pair == ["log", "in"]
            || pair == ["login", "required"]
    }) || words
        .windows(3)
        .any(|triple| triple == ["not", "logged", "in"])
}

/// 读取权限请求：它涉及的调用与各个选项。
fn permission(params: &Json) -> Option<(ToolUpdate, Vec<PermissionOption>)> {
    let tool = params.get("toolCall").and_then(tool).unwrap_or_default();
    let options = list(params, "options")
        .iter()
        .filter_map(|item| {
            Some(PermissionOption {
                id: text(item, "optionId")?.to_owned(),
                name: text(item, "name").map(clip_title).unwrap_or_default(),
                kind: PermissionKind::parse(text(item, "kind")),
            })
        })
        .collect();
    Some((tool, options))
}

/// 读取一次工具调用或对它的更新。
pub fn tool(value: &Json) -> Option<ToolUpdate> {
    let input = match value.get("rawInput") {
        None | Some(Json::Null) => None,
        Some(input) => Some(input.compact()),
    };
    let title = text(value, "title").map(clip_title);
    Some(ToolUpdate {
        id: text(value, "toolCallId")?.to_owned(),
        mcp: mcp_tool(value, title.as_deref()),
        title,
        kind: text(value, "kind").map(|kind| ToolKind::parse(Some(kind))),
        status: Status::parse(text(value, "status")),
        content: value
            .get("content")
            .filter(|content| **content != Json::Null)
            .map(|parts| {
                parts
                    .as_array()
                    .map(|items| items.iter().filter_map(content).collect())
                    .unwrap_or_default()
            }),
        locations: value
            .get("locations")
            .filter(|locations| **locations != Json::Null)
            .map(|locations| {
                locations
                    .as_array()
                    .map(|items| items.iter().filter_map(location).collect())
                    .unwrap_or_default()
            }),
        input,
    })
}

/// 工具调用是否来自 MCP：适配器在 `_meta` 或名称里标出，或者标题以 `MCP ` 开头。
fn mcp_tool(value: &Json, title: Option<&str>) -> Option<bool> {
    let meta = value.get("_meta");
    let flagged = meta.is_some_and(|meta| {
        meta.get("is_mcp_tool_call").and_then(Json::as_bool) == Some(true)
            || meta
                .get("jetbrains")
                .and_then(|jetbrains| jetbrains.get("air"))
                .is_some_and(|air| {
                    air.get("is_mcp_tool_call").and_then(Json::as_bool) == Some(true)
                        || air.get("mcp").is_some()
                })
            || meta
                .get("claudeCode")
                .and_then(|code| code.get("toolName"))
                .and_then(Json::as_str)
                .is_some_and(|name| name.starts_with("mcp__"))
    });
    let named = value
        .get("name")
        .and_then(Json::as_str)
        .is_some_and(|name| name.starts_with("mcp__"));
    let titled = title.is_some_and(|title| title.starts_with("MCP "));
    (flagged || named || titled).then_some(true)
}

/// 读取工具调用的一段内容。
fn content(item: &Json) -> Option<Content> {
    match text(item, "type")? {
        "content" => {
            let block = item.get("content")?;
            (text(block, "type") == Some("text"))
                .then(|| Content::Text(text(block, "text").unwrap_or_default().to_owned()))
        }
        "diff" => Some(Content::Diff {
            path: text(item, "path")?.to_owned(),
            old: text(item, "oldText").map(str::to_owned),
            new: text(item, "newText").unwrap_or_default().to_owned(),
        }),
        _ => Some(Content::Other),
    }
}

/// 读取工具调用涉及的一个文件位置。
fn location(value: &Json) -> Option<Location> {
    Some(Location {
        path: text(value, "path")?.to_owned(),
        line: count(value, "line").map(|line| u32::try_from(line).unwrap_or(u32::MAX)),
    })
}

/// 读取计划中的一项。
fn plan_entry(value: &Json) -> Option<PlanEntry> {
    let status = match text(value, "status") {
        Some("in_progress") => PlanStatus::InProgress,
        Some("completed") => PlanStatus::Completed,
        _ => PlanStatus::Pending,
    };
    Some(PlanEntry {
        content: text(value, "content").map(clip_title)?.to_owned(),
        status,
    })
}

/// 截到标题的上限。
fn clip_title(value: &str) -> String {
    clip(value, MAX_TITLE).to_owned()
}

/// 截到 `max` 个字符。
fn clip(value: &str, max: usize) -> &str {
    match value.char_indices().nth(max) {
        Some((end, _)) => &value[..end],
        None => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 通知按种类归一化；别的会话的消息与认不出的通知被忽略。
    #[test]
    fn updates_are_normalized_and_foreign_messages_are_ignored() {
        let notice = |params: &str, session: Option<&str>| {
            meaning(
                &Message::Notice {
                    method: UPDATE.to_owned(),
                    params: Json::parse(params).unwrap(),
                },
                session,
            )
        };
        assert_eq!(
            notice(
                r#"{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"c1","title":"读取 README.md","kind":"read","status":"pending"}}"#,
                Some("s")
            ),
            Meaning::Update(Update::Tool(ToolUpdate {
                id: "c1".to_owned(),
                title: Some("读取 README.md".to_owned()),
                kind: Some(ToolKind::Read),
                status: Some(Status::Pending),
                ..ToolUpdate::default()
            }))
        );
        assert_eq!(
            notice(
                r#"{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"你好"}}}"#,
                Some("s")
            ),
            Meaning::Update(Update::Agent {
                text: "你好".to_owned(),
                message: None,
            })
        );
        assert_eq!(
            notice(
                r#"{"sessionId":"other","update":{"sessionUpdate":"plan","entries":[]}}"#,
                Some("s")
            ),
            Meaning::Ignored
        );
        assert_eq!(
            notice(
                r#"{"sessionId":"s","update":{"sessionUpdate":"future_thing"}}"#,
                Some("s")
            ),
            Meaning::Ignored
        );
    }

    /// 权限请求读出调用与选项；不支持的请求留给引擎拒绝。
    #[test]
    fn permission_requests_and_unsupported_requests_are_told_apart() {
        let id = Json::Number(5.0);
        let request = Message::Request {
            id: id.clone(),
            method: REQUEST_PERMISSION.to_owned(),
            params: Json::parse(
                r#"{"sessionId":"s","toolCall":{"toolCallId":"c2","title":"运行测试","kind":"execute","rawInput":{"command":"cargo test"}},"options":[{"optionId":"allow","name":"Allow once","kind":"allow_once"},{"optionId":"reject","name":"Reject","kind":"reject_once"}]}"#,
            )
            .unwrap(),
        };
        let Meaning::Permission { tool, options, .. } = meaning(&request, Some("s")) else {
            panic!("应当是权限请求");
        };
        assert_eq!(tool.id, "c2");
        assert_eq!(tool.kind, Some(ToolKind::Execute));
        assert_eq!(tool.input.as_deref(), Some(r#"{"command":"cargo test"}"#));
        assert_eq!(options[0].kind, PermissionKind::AllowOnce);
        assert_eq!(options[1].kind, PermissionKind::RejectOnce);

        let other = Message::Request {
            id: id.clone(),
            method: "fs/read_text_file".to_owned(),
            params: Json::Null,
        };
        assert_eq!(
            meaning(&other, Some("s")),
            Meaning::Unsupported {
                id,
                method: "fs/read_text_file".to_owned(),
            }
        );
    }

    /// 新写法优先；只有旧写法时读出模型与模式，并标成旧写法。
    #[test]
    fn session_options_come_from_config_options_or_the_legacy_fields() {
        let (id, options) = session(&Json::parse(
            r#"{"sessionId":"ses_1","configOptions":[{"id":"model","name":"Model","category":"model","currentValue":"a","options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]},{"id":"effort","category":"thought_level","current":"high","options":[{"value":"high","name":"High"}]}]}"#,
        )
        .unwrap())
        .unwrap();
        assert_eq!(id, "ses_1");
        assert_eq!(options.len(), 2);
        assert_eq!(options[0].current.as_deref(), Some("a"));
        assert_eq!(options[1].name, "effort");
        assert!(!options[0].legacy);

        let (_, options) = session(&Json::parse(
            r#"{"sessionId":"01a2","models":{"availableModels":[{"modelId":"m1","name":"M1"}],"currentModelId":"m1"},"modes":{"availableModes":[{"id":"plan","name":"Plan"}],"currentModeId":"plan"}}"#,
        )
        .unwrap())
        .unwrap();
        assert_eq!(options.len(), 2);
        assert_eq!(options[0].id, "model");
        assert_eq!(options[0].values[0].value, "m1");
        assert!(options[0].legacy);
        assert_eq!(options[1].current.as_deref(), Some("plan"));
    }

    /// 初始化的应答读出能否恢复会话；只按 v2 应答的 agent 读不出。需要登录的错误按错误码或
    /// 说明文字认出。
    #[test]
    fn negotiation_and_sign_in_errors_are_recognized() {
        let negotiated = negotiated(&Json::parse(
            r#"{"protocolVersion":1,"agentCapabilities":{"loadSession":true},"authMethods":[{"id":"a","name":"Login"}],"agentInfo":{"name":"acp","title":"Agent","version":"1.0"}}"#,
        )
        .unwrap())
        .unwrap();
        assert!(negotiated.load_session);
        assert!(!negotiated.fork_session);
        assert_eq!(negotiated.logins, ["Login"]);
        assert_eq!(negotiated.about.as_deref(), Some("Agent 1.0"));
        let forked = self::negotiated(
            &Json::parse(
                r#"{"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"fork":{}}}}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert!(forked.fork_session);
        assert!(
            self::negotiated(&Json::parse(r#"{"protocolVersion":2,"info":{}}"#).unwrap()).is_none()
        );

        let error = |code, message: &str| RpcError {
            code,
            message: message.to_owned(),
        };
        assert!(auth_required(&error(-32000, "")));
        assert!(auth_required(&error(-32603, "Not logged in")));
        assert!(auth_required(&error(-32603, "Sign in required")));
        assert!(!auth_required(&error(-32603, "file not found")));

        assert!(sign_in_words(
            "Error: please run `claude auth login` before using ACP mode"
        ));
        assert!(!sign_in_words("command not found: claude"));
    }

    /// MCP 工具调用从适配器标记、工具名称或标题认出。
    #[test]
    fn mcp_tool_calls_are_recognized() {
        let read = |json: &str| tool(&Json::parse(json).unwrap()).unwrap();
        assert_eq!(
            read(r#"{"toolCallId":"c","title":"Magpie: Find tools","_meta":{"is_mcp_tool_call":true}}"#).mcp,
            Some(true)
        );
        assert_eq!(
            read(r#"{"toolCallId":"c","title":"Find tools","_meta":{"claudeCode":{"toolName":"mcp__magpie__find"}}}"#).mcp,
            Some(true)
        );
        assert_eq!(
            read(r#"{"toolCallId":"c","name":"mcp__magpie__find","title":"Find tools"}"#).mcp,
            Some(true)
        );
        assert_eq!(
            read(r#"{"toolCallId":"c","title":"MCP Magpie Find tools"}"#).mcp,
            Some(true)
        );
        assert_eq!(
            read(r#"{"toolCallId":"c","title":"Run tests","kind":"execute"}"#).mcp,
            None
        );
    }
}
