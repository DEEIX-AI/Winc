//! 各插件后台命令的输出记录：每次运行的开始时间、标准输出与标准错误、结束时间与结束方式。
//! 每个插件的记录有字节数上限，超出时删去最早的内容。

use std::time::{SystemTime, UNIX_EPOCH};

use winc_editor::shell::BackgroundExit;

use super::running::installed_id;
use super::*;

/// 每个插件保留的记录字节数上限（256 KiB）。
pub(crate) const LOG_LIMIT: usize = 256 << 10;

/// 一个插件的记录。
#[derive(Debug, Default)]
struct PluginLog {
    /// 各次运行的记录，按时间先后排列，相邻两次之间空一行。
    text: String,
    /// 是否因超出上限删去过最早的内容。
    trimmed: bool,
    /// 记录过几次运行，包括已删去的。
    runs: usize,
}

/// 本窗口中各插件后台命令的输出记录，按插件标识区分。
#[derive(Debug, Default)]
pub(crate) struct PluginLogs(BTreeMap<String, PluginLog>);

/// 追加记录后打开着的记录标签的更新方式。
#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) enum LogChange {
    /// 新的记录接在末尾。
    Appended(String),
    /// 删去了最早的内容，整个记录需要重新显示。
    Replaced,
}

impl PluginLogs {
    /// 在插件 `plugin` 的记录末尾追加一次运行的记录 `entry`，超出 [`LOG_LIMIT`] 时从开头删去
    /// 整行，返回打开着的记录标签的更新方式。
    pub(in crate::app) fn append(&mut self, plugin: &str, entry: &str) -> LogChange {
        let log = self.0.entry(plugin.to_owned()).or_default();
        log.runs += 1;
        let mut more = String::new();
        if !log.text.is_empty() {
            more.push_str("\n\n");
        }
        more.push_str(entry);
        log.text.push_str(&more);
        let excess = log.text.len().saturating_sub(LOG_LIMIT);
        if excess == 0 {
            return LogChange::Appended(more);
        }
        let cut = (log.text[excess..].find('\n')).map_or(log.text.len(), |at| excess + at + 1);
        log.text.drain(..cut);
        log.trimmed = true;
        LogChange::Replaced
    }

    /// 返回插件 `plugin` 记录过几次运行。
    pub(in crate::app) fn runs(&self, plugin: &str) -> usize {
        self.0.get(plugin).map_or(0, |log| log.runs)
    }

    /// 返回插件 `plugin` 的全部记录，删去过最早的内容时开头说明这一点。没有记录时为 `None`。
    pub(in crate::app) fn text(&self, plugin: &str) -> Option<String> {
        let log = self.0.get(plugin).filter(|log| !log.text.is_empty())?;
        Some(match log.trimmed {
            true => format!("{}\n\n{}", t!("plugin-log-trimmed"), log.text),
            false => log.text.clone(),
        })
    }
}

/// 返回时间 `time` 的本地日期和时间，写作 `2026-12-08 09:30:05`。
fn date_time(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let (y, mo, d, h, mi, s) = crate::system::local_time_at(secs);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
}

/// 返回结束方式 `exit` 的说明。
fn exit_text(exit: &BackgroundExit) -> String {
    match exit {
        BackgroundExit::Code(code) => t!("plugin-log-exit-code", code = *code),
        BackgroundExit::Signal(signal) => t!("plugin-log-signal", signal = *signal),
        BackgroundExit::Cancelled => t!("plugin-log-stopped").to_owned(),
        BackgroundExit::Failed(reason) => t!("plugin-log-failed", reason = reason.as_str()),
    }
}

/// 返回一次运行的记录：首行为开始时间和命令标题，其后为标准输出和标准错误，末行为结束时间和
/// 结束方式。输出中的机密值 `mask` 换成圆点。两路输出合计超过 [`LOG_LIMIT`] 的一半时只保留
/// 末尾，并在前面说明省略了多少字节。
pub(in crate::app) fn entry_text(
    title: &str,
    (started, ended): (SystemTime, SystemTime),
    output: &winc_editor::shell::BackgroundOutput,
    mask: &[String],
) -> String {
    let mut text = format!("[{}] {title}\n", date_time(started));
    let mut body = String::new();
    for part in [output.stdout.trim_end(), output.stderr.trim_end()] {
        if !part.is_empty() {
            body.push_str(part);
            body.push('\n');
        }
    }
    super::secrets::mask(&mut body, mask, false);
    let room = LOG_LIMIT / 2;
    if body.len() > room {
        let mut start = body.len() - room;
        while !body.is_char_boundary(start) {
            start += 1;
        }
        text.push_str(&t!("plugin-log-omitted", bytes = start));
        text.push('\n');
        text.push_str(&body[start..]);
    } else {
        text.push_str(&body);
    }
    text.push_str(&format!(
        "[{}] {}",
        date_time(ended),
        exit_text(&output.exit)
    ));
    text
}

impl App {
    /// 返回插件 `plugin` 的显示名称，插件已不在列表中时为其标识。
    fn plugin_display_name(&self, plugin: &str) -> String {
        let catalog = self
            .plugins
            .as_ref()
            .and_then(|plugins| plugins.catalog.as_ref());
        let found = catalog.and_then(|catalog| {
            (catalog.plugins.iter()).find(|installed| installed_id(installed) == Some(plugin))
        });
        found.map_or_else(
            || plugin.to_owned(),
            |installed| installed.name().to_owned(),
        )
    }

    /// 在插件 `plugin` 的输出记录末尾追加一次运行的记录 `entry`，记录标签开着时随即更新。
    pub(in crate::app) fn append_plugin_log(&mut self, plugin: &str, entry: &str) {
        if plugin.is_empty() {
            return;
        }
        let change = self.plugin_command_runs.logs.append(plugin, entry);
        let title = t!("plugin-log-title", name = self.plugin_display_name(plugin));
        let refreshed = match change {
            LogChange::Appended(more) => self.editor.refresh_output(&title, Some(&more), ""),
            LogChange::Replaced => {
                let text = self
                    .plugin_command_runs
                    .logs
                    .text(plugin)
                    .unwrap_or_default();
                self.editor.refresh_output(&title, None, &text)
            }
        };
        if refreshed {
            self.relayout();
        }
    }

    /// 在只读标签中打开插件 `plugin` 的输出记录，没有记录时说明尚未运行。
    pub(in crate::app) fn show_plugin_log(&mut self, plugin: &str) {
        let title = t!("plugin-log-title", name = self.plugin_display_name(plugin));
        let text = (self.plugin_command_runs.logs.text(plugin))
            .unwrap_or_else(|| t!("plugin-log-empty").to_owned());
        self.editor.show_output(&title, &text);
        self.focus = Focus::Editor;
        self.close_settings();
        self.relayout();
        self.request_redraw();
    }

    /// 插件设置页「输出记录」一行的「查看」：打开第 `index` 个插件的输出记录。
    pub(in crate::app) fn show_plugin_page_log(&mut self, index: usize) {
        if self.settings.listed.plugin_logged(index) == 0 {
            return;
        }
        if let Some(plugin) = self.plugin_id_at(index) {
            self.show_plugin_log(&plugin);
        }
    }
}
