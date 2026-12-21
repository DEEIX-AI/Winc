//! AI conversations and model protocol encoding for Winc.
//!
//! Callers execute prepared requests and pass HTTP responses to the decoder.
//! The UI module owns the reusable conversation composer.

pub mod history;
pub mod ui;

use std::collections::BTreeMap;

use winc_config::{AiProtocol, Config, Json};

/// Messages 协议必填的输出上限（token）。
///
/// 取自调参：为推理留出余量；部分兼容接口不接受大于 8192 的值。
const MAX_TOKENS: f64 = 8192.0;

/// Messages 协议的版本。
const ANTHROPIC_VERSION: &str = "2026-10-21";

/// 调用模型所需的设置。
#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// 接口协议。
    pub protocol: AiProtocol,
    /// 接口地址，包含版本路径，末尾没有 `/`。
    pub base_url: String,
    /// 模型名。
    pub model: String,
    /// 推理强度（`ai.reasoningEffort`）；为 `None` 时请求中不包含。
    pub effort: Option<String>,
    /// 密钥；为 `None` 时不发送认证请求头。
    pub api_key: Option<String>,
    /// 一次请求最长的等待时间（秒），同时作为 `curl` 的 `--max-time`。
    pub timeout: u64,
    /// 是否验证模型服务的证书。
    pub verify_certificate: bool,
    /// 配置的请求头（`ai.headers`）。
    pub headers: BTreeMap<String, String>,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("protocol", &self.protocol)
            .field("base_url", &"<redacted>")
            .field("model", &self.model)
            .field("effort", &self.effort)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("timeout", &self.timeout)
            .field("verify_certificate", &self.verify_certificate)
            .field("header_names", &self.headers.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl Endpoint {
    /// Return the normalized service address, even before a model is configured.
    pub fn base_url(config: &Config) -> String {
        let protocol = config.ai_protocol.unwrap_or_default();
        let base_url = (config.ai_base_url.as_deref()).unwrap_or(protocol.default_base_url());
        let base_url = base_url.trim().trim_end_matches('/');
        // 没写协议时按 HTTPS：`curl` 对没有协议的地址默认用 HTTP，密钥会以明文发送。
        match base_url.contains("://") {
            true => base_url.to_owned(),
            false => format!("https://{base_url}"),
        }
    }

    /// 由配置 `config` 创建；未设置模型时返回 `None`。
    pub fn from_config(config: &Config) -> Option<Endpoint> {
        let protocol = config.ai_protocol.unwrap_or_default();
        Some(Endpoint {
            protocol,
            base_url: Self::base_url(config),
            model: config.ai_model.as_deref()?.trim().to_owned(),
            effort: (config.ai_reasoning_effort.as_deref())
                .map(|effort| effort.trim().to_owned())
                .filter(|effort| !effort.is_empty()),
            api_key: (config.ai_api_key.as_deref()).map(|key| key.trim().to_owned()),
            timeout: config.ai_timeout.unwrap_or(Config::AI_TIMEOUT),
            verify_certificate: config.ai_verify_certificate != Some(false),
            headers: config.ai_headers.clone(),
        })
    }
}

/// A role in a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A message from the user.
    User,
    /// A response from the model.
    Assistant,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// One conversation message.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// Who wrote the message.
    pub role: Role,
    /// Message text.
    pub text: String,
    // Interactions requires model-generated steps to be returned unchanged.
    interaction: Option<InteractionHistory>,
}

#[derive(Debug, Clone, PartialEq)]
struct InteractionHistory {
    base_url: String,
    model: String,
    steps: Vec<Json>,
}

impl Message {
    /// Create a message from the user.
    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            text: text.into(),
            interaction: None,
        }
    }

    /// Create a response from the model.
    pub fn assistant(text: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            text: text.into(),
            interaction: None,
        }
    }
}

/// Messages in a conversation, in the order they were sent.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Conversation {
    messages: Vec<Message>,
}

impl Conversation {
    /// Return the messages in chronological order.
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// Append a message.
    pub fn push(&mut self, message: Message) {
        self.messages.push(message);
    }

    /// Remove all messages.
    pub fn clear(&mut self) {
        self.messages.clear();
    }
}

/// A model response could not be interpreted.
#[derive(Debug, PartialEq, Eq)]
pub enum ResponseError {
    /// The server returned an unsuccessful HTTP status.
    Status(u16, Option<String>),
    /// The response did not contain generated text.
    Empty,
}

/// Decode a response body from the configured model protocol.
///
/// # Errors
/// Returns an HTTP status error or an empty response error.
pub fn decode_response(
    endpoint: &Endpoint,
    status: u16,
    body: &[u8],
) -> Result<String, ResponseError> {
    let reply = Json::parse(&String::from_utf8_lossy(body));
    if !(200..300).contains(&status) {
        return Err(ResponseError::Status(
            status,
            reply.as_ref().and_then(error_message),
        ));
    }
    let text = reply
        .as_ref()
        .and_then(|r| reply_text(endpoint.protocol, r));
    let text = without_thinking(&text.unwrap_or_default())
        .trim()
        .to_owned();
    if text.is_empty() {
        return Err(ResponseError::Empty);
    }
    Ok(text)
}

/// Decode a model response as an assistant message, retaining any protocol
/// metadata needed to continue the conversation.
///
/// # Errors
/// Returns an HTTP status error or an empty response error.
pub fn decode_message(
    endpoint: &Endpoint,
    status: u16,
    body: &[u8],
) -> Result<Message, ResponseError> {
    let text = decode_response(endpoint, status, body)?;
    let mut message = Message::assistant(text);
    if endpoint.protocol == AiProtocol::Interactions
        && let Some(steps) = Json::parse(&String::from_utf8_lossy(body)).and_then(|json| {
            json.get("steps")
                .and_then(Json::as_array)
                .map(<[Json]>::to_vec)
        })
    {
        message.interaction = Some(InteractionHistory {
            base_url: endpoint.base_url.clone(),
            model: endpoint.model.clone(),
            steps,
        });
    }
    Ok(message)
}

/// Build a curl configuration for a conversation. It contains credentials and
/// must be passed through standard input rather than command-line arguments.
pub fn prepare_request(endpoint: &Endpoint, system: &str, messages: &[Message]) -> String {
    curl_config(endpoint, system, messages)
}

/// 构造经标准输入传给 `curl` 的请求选项。配置的请求头代替同名（不分大小写）的内置请求头。
fn curl_config(endpoint: &Endpoint, system: &str, messages: &[Message]) -> String {
    let (path, body) = request_messages(endpoint, system, messages);
    let mut config = String::new();
    if !endpoint.verify_certificate {
        config.push_str("insecure\n");
    }
    option(&mut config, "url", &format!("{}{path}", endpoint.base_url));
    let configured = |name: &str| {
        endpoint
            .headers
            .keys()
            .any(|n| n.eq_ignore_ascii_case(name))
    };
    let builtin = [("Content-Type", "application/json".to_owned())]
        .into_iter()
        .chain(headers(endpoint))
        .filter(|(name, _)| !configured(name));
    let custom = (endpoint.headers.iter()).map(|(name, value)| (name.as_str(), value.clone()));
    for (name, value) in builtin.chain(custom) {
        option(&mut config, "header", &format!("{name}: {value}"));
    }
    option(&mut config, "data-binary", &body.compact());
    config
}

fn request_messages(
    endpoint: &Endpoint,
    system: &str,
    messages: &[Message],
) -> (&'static str, Json) {
    if endpoint.protocol != AiProtocol::Interactions
        && let [
            Message {
                role: Role::User,
                text,
                ..
            },
        ] = messages
    {
        return request(endpoint, system, text);
    }
    let text = |s: &str| Json::String(s.to_owned());
    let model = ("model", text(&endpoint.model));
    let message = |role: &str, content: &str| {
        Json::object([("role", text(role)), ("content", text(content))])
    };
    let history = || messages.iter().map(|m| message(m.role.name(), &m.text));
    let effort = |outer, inner| {
        endpoint
            .effort
            .as_deref()
            .map(|v| (outer, Json::object([(inner, text(v))])))
    };
    let instruction = |name| (!system.is_empty()).then(|| (name, text(system)));
    match endpoint.protocol {
        AiProtocol::ChatCompletions => {
            let system = (!system.is_empty()).then(|| message("system", system));
            let messages = Json::Array(system.into_iter().chain(history()).collect());
            let effort = endpoint
                .effort
                .as_deref()
                .map(|v| ("reasoning_effort", text(v)));
            (
                "/chat/completions",
                Json::object([model, ("messages", messages)].into_iter().chain(effort)),
            )
        }
        AiProtocol::Responses => {
            let input = Json::Array(history().collect());
            (
                "/responses",
                Json::object(
                    [model, ("input", input), ("store", Json::Bool(false))]
                        .into_iter()
                        .chain(instruction("instructions"))
                        .chain(effort("reasoning", "effort")),
                ),
            )
        }
        AiProtocol::Messages => {
            let messages = Json::Array(history().collect());
            (
                "/messages",
                Json::object(
                    [
                        model,
                        ("max_tokens", Json::Number(MAX_TOKENS)),
                        ("messages", messages),
                    ]
                    .into_iter()
                    .chain(instruction("system"))
                    .chain(effort("output_config", "effort")),
                ),
            )
        }
        AiProtocol::Interactions => {
            let mut steps = Vec::new();
            for message in messages {
                if let Some(history) = &message.interaction
                    && history.base_url == endpoint.base_url
                    && history.model == endpoint.model
                {
                    steps.extend(history.steps.iter().cloned());
                    continue;
                }
                let kind = match message.role {
                    Role::User => "user_input",
                    Role::Assistant => "model_output",
                };
                steps.push(Json::object([
                    ("type", text(kind)),
                    (
                        "content",
                        Json::Array(vec![Json::object([
                            ("type", text("text")),
                            ("text", text(&message.text)),
                        ])]),
                    ),
                ]));
            }
            (
                "/interactions",
                Json::object(
                    [
                        model,
                        ("input", Json::Array(steps)),
                        ("store", Json::Bool(false)),
                    ]
                    .into_iter()
                    .chain(instruction("system_instruction"))
                    .chain(effort("generation_config", "thinking_level")),
                ),
            )
        }
    }
}

/// 返回请求的路径（接在接口地址之后）和正文；`system` 为空时不带系统指示。
fn request(endpoint: &Endpoint, system: &str, input: &str) -> (&'static str, Json) {
    let text = |s: &str| Json::String(s.to_owned());
    let model = ("model", text(&endpoint.model));
    let message = |role: &str, content: &str| {
        Json::object([("role", text(role)), ("content", text(content))])
    };
    let instructed = !system.is_empty();
    // 推理强度在各协议中的字段名和层级不同；值原样发送，由服务器校验。
    let nested = |outer, inner| {
        let value = endpoint.effort.as_deref()?;
        Some((outer, Json::object([(inner, text(value))])))
    };
    match endpoint.protocol {
        AiProtocol::ChatCompletions => {
            let system = instructed.then(|| message("system", system));
            let messages =
                Json::Array(system.into_iter().chain([message("user", input)]).collect());
            let effort = (endpoint.effort.as_deref()).map(|v| ("reasoning_effort", text(v)));
            let fields = [model, ("messages", messages)];
            (
                "/chat/completions",
                Json::object(fields.into_iter().chain(effort)),
            )
        }
        AiProtocol::Responses => {
            // 不要求服务器保存对话：只请求一次，保存的内容只有仓库的改动。
            let system = instructed.then(|| ("instructions", text(system)));
            let fields = [model, ("input", text(input)), ("store", Json::Bool(false))];
            let fields = fields.into_iter().chain(system);
            let fields = fields.chain(nested("reasoning", "effort"));
            ("/responses", Json::object(fields))
        }
        AiProtocol::Messages => {
            let system = instructed.then(|| ("system", text(system)));
            let fields = [
                model,
                ("max_tokens", Json::Number(MAX_TOKENS)),
                ("messages", Json::Array(vec![message("user", input)])),
            ];
            let fields = fields.into_iter().chain(system);
            let fields = fields.chain(nested("output_config", "effort"));
            ("/messages", Json::object(fields))
        }
        AiProtocol::Interactions => {
            let system = instructed.then(|| ("system_instruction", text(system)));
            let fields = [model, ("input", text(input))];
            let fields = fields.into_iter().chain(system);
            let fields = fields.chain(nested("generation_config", "thinking_level"));
            ("/interactions", Json::object(fields))
        }
    }
}

/// 返回随协议而定的请求头；没有密钥时不包含认证请求头。
fn headers(endpoint: &Endpoint) -> Vec<(&'static str, String)> {
    let key = endpoint.api_key.clone().filter(|key| !key.is_empty());
    match endpoint.protocol {
        AiProtocol::ChatCompletions | AiProtocol::Responses => key
            .map(|key| ("Authorization", format!("Bearer {key}")))
            .into_iter()
            .collect(),
        AiProtocol::Messages => {
            let version = ("anthropic-version", ANTHROPIC_VERSION.to_owned());
            key.map(|key| ("x-api-key", key))
                .into_iter()
                .chain([version])
                .collect()
        }
        AiProtocol::Interactions => key.map(|key| ("x-goog-api-key", key)).into_iter().collect(),
    }
}

/// 从成功的响应中取出生成的文本；分为多段时按顺序拼接。
fn reply_text(protocol: AiProtocol, reply: &Json) -> Option<String> {
    let parts: Vec<&str> = match protocol {
        // 内容通常是字符串，部分兼容接口以分段的数组返回。
        AiProtocol::ChatCompletions => {
            let choice = reply.get("choices")?.as_array()?.first()?;
            let content = choice.get("message")?.get("content")?;
            match content.as_str() {
                Some(text) => vec![text],
                None => items(choice.get("message")?, "content", "text")
                    .filter_map(|part| part.get("text")?.as_str())
                    .collect(),
            }
        }
        AiProtocol::Responses => items(reply, "output", "message")
            .flat_map(|message| items(message, "content", "output_text"))
            .filter_map(|part| part.get("text")?.as_str())
            .collect(),
        AiProtocol::Messages => items(reply, "content", "text")
            .filter_map(|part| part.get("text")?.as_str())
            .collect(),
        // 文本在 `model_output` 步骤的内容中；早期版本的响应直接放在 `outputs` 中。
        AiProtocol::Interactions => items(reply, "steps", "model_output")
            .flat_map(|step| items(step, "content", "text"))
            .chain(items(reply, "outputs", "text"))
            .filter_map(|part| part.get("text")?.as_str())
            .collect(),
    };
    Some(parts.concat())
}

/// 返回 `json` 的数组 `key` 中 `type` 为 `kind` 的各项。
fn items<'a>(json: &'a Json, key: &str, kind: &'a str) -> impl Iterator<Item = &'a Json> {
    let list = json.get(key).and_then(Json::as_array).unwrap_or_default();
    list.iter()
        .filter(move |item| item.get("type").and_then(Json::as_str) == Some(kind))
}

/// 返回错误响应中的说明：四种协议都写在 `error.message`，部分兼容接口写在顶层的 `message`。
fn error_message(reply: &Json) -> Option<String> {
    let message = (reply.get("error").and_then(|e| e.get("message")))
        .or_else(|| reply.get("message"))?
        .as_str()?
        .trim();
    (!message.is_empty()).then(|| message.to_owned())
}

/// 去掉推理模型写在正文开头的 `<think>…</think>` 段。
fn without_thinking(text: &str) -> &str {
    let trimmed = text.trim_start();
    match trimmed.strip_prefix("<think>") {
        Some(rest) => rest
            .find("</think>")
            .map_or("", |end| &rest[end + "</think>".len()..]),
        None => text,
    }
}

/// 在 `curl` 配置 `out` 的末尾写入一行选项 `name = "value"`：值中的 `\`、`"` 和换行按配置文件
/// 的规则转义。
fn option(out: &mut String, name: &str, value: &str) {
    out.push_str(name);
    out.push_str(" = \"");
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push_str("\"\n");
}

#[cfg(test)]
mod tests;
