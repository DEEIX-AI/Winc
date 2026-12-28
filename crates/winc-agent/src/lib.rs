//! 编码 agent 的客户端：经 Agent Client Protocol（ACP）驱动本机安装的 agent 程序，例如 Claude Code、
//! Codex、OpenCode。
//!
//! 一个任务是一次 agent 会话：agent 作为子进程运行，标准输入输出上是按行分隔的 JSON-RPC。这里只有
//! 协议与状态，不画界面，也不依赖窗口。
//!
//! - [`catalog`]：内置的 agent 目录；[`locate`]：在本机查找它们的程序。
//! - [`rpc`]：到 agent 的连接；[`acp`]：协议的编码、解码与归一化。
//! - [`timeline`]：会话记录；[`task`]：一个任务的全部状态；[`engine`]：驱动任务随协议事件变化。
//! - [`store`]：任务落盘；[`git`]：改动统计与工作树。
//! - [`supervise`]：看护进程，winc-agent 被强行结束时带走 agent（仅 macOS 与 Linux）。

pub mod acp;
pub mod catalog;
pub mod engine;
#[cfg(test)]
mod fake;
pub mod git;
pub mod host;
mod json;
pub mod locate;
pub mod paths;
pub mod rpc;
pub mod store;
#[cfg(unix)]
pub mod supervise;
pub mod task;
pub mod timeline;
