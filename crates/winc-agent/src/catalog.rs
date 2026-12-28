//! 内置的 agent 目录：每个 agent 的名称、启动命令、登录命令和主页。
//!
//! 前三项经过实测。其余照 `OpenIDEA` 的目录列入，其中的命令尚未实测。经 `npx` 启动的适配器固定版本：
//! 会话进行到一半时协议不随适配器的更新而改变。

use std::collections::BTreeMap;

/// 目录中的一个 agent。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// 目录中的标识。
    pub id: &'static str,
    /// 名称。
    pub name: &'static str,
    /// 启动 ACP 进程的命令行，第一项是程序。
    pub command: &'static [&'static str],
    /// 在终端里登录的命令行，没有时为空。
    pub login: &'static [&'static str],
    /// 主页，没有时为 `None`。
    pub url: Option<&'static str>,
}

/// 返回目录中的一个条目。
const fn agent(
    id: &'static str,
    name: &'static str,
    command: &'static [&'static str],
    login: &'static [&'static str],
    url: Option<&'static str>,
) -> Agent {
    Agent {
        id,
        name,
        command,
        login,
        url,
    }
}

/// 内置目录。
const BUILTIN: &[Agent] = &[
    agent(
        "claude",
        "Claude Code",
        &["npx", "-y", "@agentclientprotocol/claude-agent-acp@0.120.1"],
        &["claude", "auth", "login"],
        Some("https://code.claude.com/docs/en/setup"),
    ),
    agent(
        "codex",
        "Codex",
        &["npx", "-y", "@agentclientprotocol/codex-acp@2.18.0"],
        &["codex", "login"],
        Some("https://github.com/openai/codex"),
    ),
    agent(
        "opencode",
        "OpenCode",
        &["opencode", "acp"],
        &["opencode", "auth", "login"],
        Some("https://opencode.ai/docs/"),
    ),
    agent(
        "gemini",
        "Gemini CLI",
        &["gemini", "--experimental-acp"],
        &["gemini"],
        Some("https://github.com/google-gemini/gemini-cli"),
    ),
    agent(
        "cursor",
        "Cursor",
        &["cursor-agent", "acp"],
        &["cursor-agent", "login"],
        Some("https://cursor.com/docs/cli/acp"),
    ),
    agent(
        "qwen",
        "Qwen Code",
        &["qwen", "--experimental-acp"],
        &["qwen"],
        Some("https://github.com/QwenLM/qwen-code"),
    ),
    agent(
        "qoder",
        "Qoder",
        &["qodercli", "--acp"],
        &["qodercli", "login"],
        None,
    ),
    agent(
        "qodercn",
        "Qoder CN",
        &["qoderclicn", "--acp"],
        &["qoderclicn", "login"],
        None,
    ),
    agent(
        "codebuddy",
        "CodeBuddy Code",
        &["codebuddy", "--acp"],
        &["codebuddy"],
        None,
    ),
    agent(
        "kimi",
        "Kimi CLI",
        &["kimi", "acp"],
        &["kimi"],
        Some("https://github.com/MoonshotAI/kimi-cli"),
    ),
    agent(
        "trae",
        "TRAE CLI",
        &["traecli", "acp", "serve"],
        &["traecli"],
        None,
    ),
    agent(
        "goose",
        "Goose",
        &["goose", "acp"],
        &["goose", "configure"],
        Some("https://block.github.io/goose/"),
    ),
    agent(
        "auggie",
        "Auggie",
        &["auggie", "--acp"],
        &["auggie", "login"],
        None,
    ),
    agent(
        "kiro",
        "Kiro",
        &["kiro-cli", "acp"],
        &["kiro-cli", "login"],
        None,
    ),
    agent("vibe", "Mistral Vibe", &["vibe-acp"], &["vibe"], None),
    agent("omp", "OMP", &["omp", "acp"], &["omp"], None),
    agent(
        "hermes",
        "Hermes Agent",
        &["hermes", "acp"],
        &["hermes", "model"],
        None,
    ),
    agent(
        "antigravity-acp",
        "Google Antigravity",
        &["agy", "acp"],
        &["agy", "login"],
        None,
    ),
    agent(
        "jcode",
        "Jcode",
        &["jcode", "acp"],
        &["jcode", "login"],
        None,
    ),
    agent(
        "deepseek-harness",
        "DeepSeek Harness",
        &["dsh", "--profile", "acp"],
        &["dsh", "--profile", "web"],
        None,
    ),
];

/// 内置目录，按列出的顺序排列。
pub fn builtin() -> &'static [Agent] {
    BUILTIN
}

/// 返回标识为 `id` 的条目。
pub fn find(id: &str) -> Option<&'static Agent> {
    BUILTIN.iter().find(|agent| agent.id == id)
}

/// 一个 agent 在本机的启动方式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    /// 目录中的条目。
    pub agent: &'static Agent,
    /// 实际使用的命令行，第一项是程序。
    pub command: Vec<String>,
}

/// 返回各个 agent 的启动方式。`overrides` 是设置里按 agent 标识给出的命令行，为空的条目不采用。
pub fn starts(overrides: &BTreeMap<String, Vec<String>>) -> Vec<Start> {
    BUILTIN
        .iter()
        .map(|agent| {
            let command = overrides
                .get(agent.id)
                .filter(|words| !words.is_empty())
                .cloned()
                .unwrap_or_else(|| {
                    agent
                        .command
                        .iter()
                        .map(|word| (*word).to_owned())
                        .collect()
                });
            Start { agent, command }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 目录里的标识各不相同，命令行都不为空。
    #[test]
    fn ids_are_unique_and_commands_are_not_empty() {
        for (at, agent) in BUILTIN.iter().enumerate() {
            assert!(!agent.command.is_empty(), "{}", agent.id);
            assert!(
                !BUILTIN[..at].iter().any(|other| other.id == agent.id),
                "{}",
                agent.id
            );
        }
        assert!(find("claude").is_some());
        assert!(find("nope").is_none());
    }

    /// 设置里的命令行只替换给出的那一项。
    #[test]
    fn overrides_replace_only_their_own_agent() {
        let overrides = BTreeMap::from([("opencode".to_owned(), vec!["my-opencode".to_owned()])]);
        let all = starts(&overrides);
        let opencode = all
            .iter()
            .find(|launch| launch.agent.id == "opencode")
            .unwrap();
        assert_eq!(opencode.command, ["my-opencode"]);
        let claude = all
            .iter()
            .find(|launch| launch.agent.id == "claude")
            .unwrap();
        assert_eq!(claude.command[0], "npx");
    }
}
