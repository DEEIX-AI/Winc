//! 快速打开面板中的插件选取器：候选取回、解析与选中后的接受命令。
//!
//! 每个已启用的插件可在清单的 `contributes.pickerProviders` 中声明选取器。`load` 模式在面板
//! 打开或切换选取器时运行一次命令取回全部候选，由 Winc 本地过滤；`query` 模式每次输入变化
//! 时以 `${picker:query}` 查询当前候选。选中后运行该选取器声明的接受命令，选中项的 `value`、
//! `label`、`detail` 通过 `${picker:value}`、`${picker:label}`、`${picker:detail}` 传入。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use winc_config::plugin::{ContextVariable, PickerProviderMode, Platform};
use winc_editor::format::Cancel;
use winc_editor::shell::{PICKER_LISTING_LIMIT, capture_listing_with_limit};

use super::*;
use crate::app::terminal::run::{Halt, background_process};

/// 单个选取器最多列出的候选项数。
pub(in crate::app) const MAX_PROVIDER_ITEMS: usize = 5000;

/// 候选项的 `value`、`label`、`detail` 各自允许的最大字符数。
const MAX_ITEM_FIELD_CHARS: usize = 4096;

/// 选取器命令的最长运行时间（10 秒）。
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(10);

/// 一个已启用插件声明的快速打开选取器。
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) struct PluginPickerProvider {
    /// 所属插件标识。
    pub plugin_id: String,
    /// 插件显示名称。
    pub source: Arc<str>,
    /// 选取器在插件内的标识。
    pub id: String,
    /// 显示标题。
    pub title: String,
    /// `QuickOpen` 中进入该选取器的前缀。
    pub trigger: Option<String>,
    /// 候选来源模式。
    pub mode: PickerProviderMode,
    /// `picker:<插件标识>.<id>` 形式的目标。
    pub full_id: String,
    /// 加载或查询候选的命令，每个可用系统一个条目。
    pub commands: Vec<PluginCommand>,
    /// 选中后运行的接受命令，每个可用系统一个条目。
    pub accept_commands: Vec<PluginCommand>,
}

impl PluginPickerProvider {
    /// 返回在系统 `platform` 上加载/查询候选的命令。
    pub(in crate::app) fn command_for(&self, platform: Option<Platform>) -> Option<&PluginCommand> {
        pick_command(&self.commands, platform)
    }

    /// 返回在系统 `platform` 上运行接受命令的命令。
    pub(in crate::app) fn accept_for(&self, platform: Option<Platform>) -> Option<&PluginCommand> {
        pick_command(&self.accept_commands, platform)
    }
}

fn pick_command(commands: &[PluginCommand], platform: Option<Platform>) -> Option<&PluginCommand> {
    match platform {
        Some(platform) => commands
            .iter()
            .find(|item| item.command.platforms.contains(platform)),
        None if commands.len() == 1 => commands.first(),
        None => None,
    }
}

/// 选取器列出的一项候选。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProviderItem {
    /// 选中后传给 `${picker:value}` 的值。
    pub value: String,
    /// 列表中显示的主文字，空时使用 `value`。
    pub label: String,
    /// 列表中显示的次要说明。
    pub detail: String,
}

/// 后台选取器命令的结果。
#[derive(Debug)]
pub(crate) struct ProviderFound {
    /// 所属选取器的目标 `picker:<plugin>.<id>`。
    pub target: String,
    /// 本次查找的轮次。
    pub round: u64,
    /// 取回的候选项，或失败原因。
    pub items: Result<Vec<ProviderItem>, ProviderFailure>,
}

/// 选取器命令无法完成的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProviderFailure {
    /// 命令当前不可用（例如需要的程序不满足，或命令平台不符）。
    Unavailable,
    /// 命令未能准备好运行，值为原因说明。
    Failed(String),
}

/// 一次后台选取器查找。
pub(in crate::app) type ProviderWork = Box<dyn FnOnce() -> ProviderFound + Send>;

/// 解析选取器命令的标准输出：每行 `value`、`value<TAB>label` 或
/// `value<TAB>label<TAB>detail`。
pub(in crate::app) fn parse_provider_items(output: &[u8]) -> Vec<ProviderItem> {
    let text = String::from_utf8_lossy(output);
    let mut seen = BTreeSet::new();
    let mut items = Vec::new();
    for line in text.lines() {
        if items.len() >= MAX_PROVIDER_ITEMS {
            break;
        }
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(3, '\t');
        let value = parts.next().unwrap_or_default().trim();
        if value.is_empty()
            || value.chars().count() > MAX_ITEM_FIELD_CHARS
            || value.chars().any(char::is_control)
            || !seen.insert(value.to_owned())
        {
            continue;
        }
        let label = parts
            .next()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_owned);
        let detail = parts
            .next()
            .map(str::trim)
            .filter(|detail| !detail.is_empty())
            .map(str::to_owned);
        let label = label.filter(|text| {
            text.chars().count() <= MAX_ITEM_FIELD_CHARS && !text.chars().any(char::is_control)
        });
        let detail = detail.filter(|text| {
            text.chars().count() <= MAX_ITEM_FIELD_CHARS && !text.chars().any(char::is_control)
        });
        items.push(ProviderItem {
            label: label.unwrap_or_else(|| value.to_owned()),
            detail: detail.unwrap_or_default(),
            value: value.to_owned(),
        });
    }
    items
}

impl App {
    /// 准备在后台运行选取器 `provider` 的加载/查询命令。`query` 为 `Some` 时向
    /// `${picker:query}` 传入该文字。命令当前不可用或无法准备时返回一个给出原因的后台任务。
    pub(in crate::app) fn prepare_provider_work(
        &mut self,
        provider: &PluginPickerProvider,
        query: Option<&str>,
        round: u64,
        cancel: &Cancel,
    ) -> ProviderWork {
        let target = provider.full_id.clone();
        let platform = self.plugin_command_context().platform();
        let Some(base) = provider.command_for(platform) else {
            return Box::new(move || ProviderFound {
                target,
                round,
                items: Err(ProviderFailure::Unavailable),
            });
        };
        let mut command = base.clone();
        if let Some(query) = query {
            command
                .runtime_context
                .push((ContextVariable::PickerQuery, query.to_owned()));
        }
        let no_inputs = BTreeMap::new();
        let (run, background) =
            match self.prepare_plugin_run(&command, PluginTarget::Active, &no_inputs, false) {
                Ok(prepared) => prepared,
                Err(Halt::Stopped(_)) => {
                    return Box::new(move || ProviderFound {
                        target,
                        round,
                        items: Err(ProviderFailure::Unavailable),
                    });
                }
                Err(Halt::Failed(message)) => {
                    return Box::new(move || ProviderFound {
                        target,
                        round,
                        items: Err(ProviderFailure::Failed(message)),
                    });
                }
            };
        let program = background.and_then(|background| background.program);
        let tools = self.format.formatter.shell().clone();
        let cancel = cancel.clone();
        Box::new(move || {
            let (mut process, feed) = background_process(&tools, &run, program, Vec::new());
            let output = capture_listing_with_limit(
                &mut process,
                feed,
                PROVIDER_TIMEOUT,
                &cancel,
                PICKER_LISTING_LIMIT,
            );
            ProviderFound {
                target,
                round,
                items: Ok(parse_provider_items(&output)),
            }
        })
    }

    /// 运行选取器 `provider` 的接受命令，把选中项的值、标题与说明作为 `${picker:*}` 传入。
    pub(in crate::app) fn run_provider_accept(
        &mut self,
        provider: &PluginPickerProvider,
        item: &ProviderItem,
    ) {
        let platform = self.plugin_command_context().platform();
        let Some(base) = provider.accept_for(platform) else {
            self.notify(
                NoticeKind::Error,
                t!(
                    "settings-plugin-command-gone",
                    title = provider.title.as_str()
                )
                .to_owned(),
            );
            return;
        };
        let mut command = base.clone();
        command.runtime_context = vec![
            (ContextVariable::PickerValue, item.value.clone()),
            (ContextVariable::PickerLabel, item.label.clone()),
            (ContextVariable::PickerDetail, item.detail.clone()),
        ];
        let inputs = BTreeMap::new();
        self.execute_plugin_command_now(&command, PluginTarget::Active, &inputs, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_provider_items_with_optional_fields() {
        let output = b"one\tFirst\tDetail here\r\none\tDuplicate\n\ntwo\nthree\tThird\t\n";
        let items = parse_provider_items(output);
        assert_eq!(
            items,
            [
                ProviderItem {
                    value: "one".to_owned(),
                    label: "First".to_owned(),
                    detail: "Detail here".to_owned(),
                },
                ProviderItem {
                    value: "two".to_owned(),
                    label: "two".to_owned(),
                    detail: String::new(),
                },
                ProviderItem {
                    value: "three".to_owned(),
                    label: "Third".to_owned(),
                    detail: String::new(),
                },
            ]
        );
    }

    #[test]
    fn rejects_empty_values_and_stops_at_the_item_limit() {
        let mut output = String::new();
        for index in 0..MAX_PROVIDER_ITEMS + 10 {
            output.push_str(&format!("v{index}\tItem {index}\n"));
        }
        output.push_str("\tNo value\n");
        let items = parse_provider_items(output.as_bytes());
        assert_eq!(items.len(), MAX_PROVIDER_ITEMS);
        assert_eq!(items[0].value, "v0");
        assert_eq!(
            items[MAX_PROVIDER_ITEMS - 1].value,
            format!("v{}", MAX_PROVIDER_ITEMS - 1)
        );
    }
}
