//! 插件清单中 `winc:<name>` 内置图标对应的线条图标。

use crate::icons::Icon;

/// 思考用的大脑图标：比通用线条图标更醒目，笔画范围与 CPUI 图标一致（约 2..22 格）。
const THINK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><g transform="translate(12 12) scale(0.9) translate(-12 -12)"><path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z"/><path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z"/><path d="M15 13a4.5 4.5 0 0 1-3-4 4.5 4.5 0 0 1-3 4"/><path d="M17.599 6.5a3 3 0 0 0 .399-1.375"/><path d="M6.003 5.125A3 3 0 0 0 6.401 6.5"/><path d="M3.477 10.896a4 4 0 0 1 .585-.396"/><path d="M19.938 10.5a4 4 0 0 1 .585.396"/><path d="M6 18a4 4 0 0 1-1.967-.516"/><path d="M19.967 17.484A4 4 0 0 1 18 18"/></g></svg>"#;

/// 取消归档的图标：与归档箱（带盖的盒子）是同一个轮廓，盒里换成一个向上的箭头。笔画与 CPUI
/// 的线条图标一致，和旁边的归档、删除图标放在一起不分家。
const UNARCHIVE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="5" y1="4" x2="19" y2="4"/><line x1="21" y1="6" x2="21" y2="7"/><line x1="19" y1="9" x2="5" y2="9"/><line x1="3" y1="7" x2="3" y2="6"/><path d="M3 6A2 2 0 0 1 5 4"/><path d="M19 4A2 2 0 0 1 21 6"/><path d="M21 7A2 2 0 0 1 19 9"/><path d="M5 9A2 2 0 0 1 3 7"/><line x1="5" y1="9" x2="5" y2="18"/><path d="M7 20A2 2 0 0 1 5 18"/><line x1="7" y1="20" x2="17" y2="20"/><path d="M19 18A2 2 0 0 1 17 20"/><line x1="19" y1="18" x2="19" y2="9"/><path d="M12 18v-6"/><path d="m9 15 3-3 3 3"/></svg>"#;

/// 返回内置图标 `name` 在页面中使用的专用 SVG；没有时为 `None`。
pub(in crate::app) fn custom_icon(name: &str) -> Option<&'static str> {
    match name {
        "think" => Some(THINK_SVG),
        "unarchive" => Some(UNARCHIVE_SVG),
        _ => None,
    }
}

/// 返回内置图标名称 `name` 对应的图标。
pub(in crate::app) fn builtin_icon(name: &str) -> Option<Icon> {
    Some(match name {
        "run" => Icon::Play,
        "launch" => Icon::PlaySquare,
        "stop" => Icon::Stop,
        "pause" => Icon::Pause,
        "restart" => Icon::RotateCcw,
        "refresh" => Icon::Refresh,
        "sync" => Icon::Sync,
        "debug" => Icon::Bug,
        "test" => Icon::Flask,
        "check" => Icon::Check,
        "task" => Icon::SquareCheck,
        "checklist" => Icon::Checklist,
        "build" => Icon::Wrench,
        "hammer" => Icon::Hammer,
        "settings" => Icon::Settings,
        "configure" => Icon::Gear,
        "package" => Icon::Package,
        "deploy" => Icon::Rocket,
        "terminal" => Icon::Terminal,
        "script" => Icon::Prompt,
        "export" => Icon::ExternalLink,
        "upload" => Icon::UploadLine,
        "download" => Icon::DownloadLine,
        "format" => Icon::Format,
        "lint" => Icon::ShieldCheck,
        "diff" => Icon::Compare,
        "search" => Icon::Search,
        "filter" => Icon::Filter,
        "clean" => Icon::Eraser,
        "delete" => Icon::Trash,
        "history" => Icon::History,
        "clock" => Icon::Clock,
        "info" => Icon::Info,
        "warning" => Icon::Warning,
        "error" => Icon::Error,
        "help" => Icon::Help,
        "code" => Icon::Code,
        "file" => Icon::File,
        "file-code" => Icon::FileCode,
        "image" => Icon::Image,
        "document" => Icon::FileText,
        "folder" => Icon::Folder,
        "open" => Icon::FolderOpen,
        "preview" => Icon::Eye,
        "markdown" => Icon::Markdown,
        "server" => Icon::Server,
        "cloud" => Icon::Cloud,
        "globe" => Icon::Globe,
        "database" => Icon::Database,
        "git-branch" => Icon::GitBranch,
        "git-commit" => Icon::GitCommit,
        "tag" => Icon::Tag,
        "link" => Icon::Link,
        "copy" => Icon::Copy,
        "save" => Icon::Save,
        "key" => Icon::Key,
        "lock" => Icon::Lock,
        "list" => Icon::List,
        "layers" => Icon::Layers,
        "cpu" => Icon::Cpu,
        "archive" | "unarchive" => Icon::Archive,
        "container" => Icon::Containers,
        "send" => Icon::Send,
        "share" => Icon::Share,
        "generate" => Icon::Sparkle,
        "print" => Icon::Printer,
        "add" => Icon::Plus,
        "edit" => Icon::Edit,
        "fork" => Icon::GitFork,
        "mcp" => Icon::Plug,
        "think" => Icon::Lightbulb,
        "move" => Icon::Move,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 清单里列出的每个内置图标都能解析成图标形状，包括页面使用的专用 SVG。
    #[test]
    fn every_builtin_icon_has_a_glyph() {
        for name in winc_config::plugin::BUILTIN_ICONS {
            assert!(builtin_icon(name).is_some(), "{name}");
            let icon = super::super::Icon::of(
                std::path::Path::new(""),
                &winc_config::plugin::ButtonIcon::Builtin(name),
            );
            assert!(icon.is_some(), "{name}");
        }
    }
}
