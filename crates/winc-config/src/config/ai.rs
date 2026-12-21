//! Model API protocols and their default service addresses.

/// 调用模型的接口协议：请求的路径、认证的请求头、请求和响应的写法都随协议而定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AiProtocol {
    /// `POST /chat/completions`，`Authorization: Bearer` 认证。
    #[default]
    ChatCompletions,
    /// `POST /responses`，`Authorization: Bearer` 认证。
    Responses,
    /// `POST /messages`，`x-api-key` 认证。
    Messages,
    /// `POST /interactions`，`x-goog-api-key` 认证。
    Interactions,
}

impl AiProtocol {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 4] = [
        Self::ChatCompletions,
        Self::Responses,
        Self::Messages,
        Self::Interactions,
    ];

    /// 返回配置文件中的写法。
    pub fn key(self) -> &'static str {
        match self {
            Self::ChatCompletions => "chatCompletions",
            Self::Responses => "responses",
            Self::Messages => "messages",
            Self::Interactions => "interactions",
        }
    }

    /// 返回协议的名称，用于设置中的显示。
    pub fn name(self) -> &'static str {
        match self {
            Self::ChatCompletions => "Chat Completions",
            Self::Responses => "Responses",
            Self::Messages => "Messages",
            Self::Interactions => "Interactions",
        }
    }

    /// 返回未设置接口地址时使用的官方地址。
    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::ChatCompletions | Self::Responses => "https://api.openai.com/v1",
            Self::Messages => "https://api.anthropic.com/v1",
            Self::Interactions => "https://generativelanguage.googleapis.com/v1beta",
        }
    }
}
