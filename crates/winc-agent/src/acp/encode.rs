//! 客户端发给 agent 的请求的参数。

use winc_config::Json;

use crate::json::string;

/// 初始化。客户端不提供文件和终端能力：agent 自己读写文件、运行命令。
pub fn initialize(name: &str, version: &str) -> Json {
    Json::object([
        ("protocolVersion", Json::Number(1.0)),
        (
            "clientCapabilities",
            Json::object([
                (
                    "fs",
                    Json::object([
                        ("readTextFile", Json::Bool(false)),
                        ("writeTextFile", Json::Bool(false)),
                    ]),
                ),
                ("terminal", Json::Bool(false)),
            ]),
        ),
        (
            "clientInfo",
            Json::object([("name", string(name)), ("version", string(version))]),
        ),
    ])
}

/// 新建会话。不带入 MCP 服务器：agent 沿用用户自己的配置。
pub fn new_session(cwd: &str) -> Json {
    session(cwd, None)
}

/// 恢复保存的会话。
pub fn load_session(cwd: &str, id: &str) -> Json {
    session(cwd, Some(id))
}

/// 从源会话分叉出新会话。
pub fn fork_session(cwd: &str, id: &str) -> Json {
    Json::object([
        ("cwd", string(cwd)),
        ("mcpServers", Json::Array(Vec::new())),
        ("sessionId", string(id)),
    ])
}

/// 会话请求的参数。
fn session(cwd: &str, id: Option<&str>) -> Json {
    let mut fields = vec![
        ("cwd", string(cwd)),
        ("mcpServers", Json::Array(Vec::new())),
    ];
    if let Some(id) = id {
        fields.push(("sessionId", string(id)));
    }
    Json::object(fields)
}

/// 发送一条文字消息。
pub fn prompt(session: &str, text: &str) -> Json {
    let block = Json::object([("type", string("text")), ("text", string(text))]);
    Json::object([
        ("sessionId", string(session)),
        ("prompt", Json::Array(vec![block])),
    ])
}

/// 取消当前的一轮。
pub fn cancel(session: &str) -> Json {
    Json::object([("sessionId", string(session))])
}

/// 设置会话的一个配置选项。
pub fn config(session: &str, config: &str, value: &str) -> Json {
    Json::object([
        ("sessionId", string(session)),
        ("configId", string(config)),
        ("value", string(value)),
    ])
}

/// 设置会话的模型（旧写法）。
pub fn model(session: &str, model: &str) -> Json {
    Json::object([("sessionId", string(session)), ("modelId", string(model))])
}

/// 设置会话的模式（旧写法）。
pub fn mode(session: &str, mode: &str) -> Json {
    Json::object([("sessionId", string(session)), ("modeId", string(mode))])
}

/// 权限请求的应答：选中选项 `option`；为 `None` 时这一轮已经取消。
pub fn permission(option: Option<&str>) -> Json {
    let mut fields = Vec::new();
    if let Some(option) = option {
        fields.push(("outcome", string("selected")));
        fields.push(("optionId", string(option)));
    } else {
        fields.push(("outcome", string("cancelled")));
    }
    Json::object([("outcome", Json::object(fields))])
}
