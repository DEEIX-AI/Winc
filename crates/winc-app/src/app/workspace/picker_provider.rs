//! 快速打开面板的插件选取器模式：打开选取器、前缀切换、加载/查询候选与接受选中项。

use std::sync::atomic::{AtomicU64, Ordering};

use winc_config::plugin::PickerProviderMode;
use winc_editor::format::Cancel;

use super::picker::PickerMode;
use super::*;
use crate::app::input::palette::{matched, needle, rate};
use crate::app::plugins::picker_providers::{
    PluginPickerProvider, ProviderFailure, ProviderFound, ProviderItem, ProviderWork,
};

/// 已开始的选取器查找数，用作下一次查找的轮次。
static PROVIDER_ROUNDS: AtomicU64 = AtomicU64::new(0);

/// 选取器当前所处阶段。
pub(crate) enum ProviderPhase {
    /// 正在加载或查询。
    Loading,
    /// 已有结果（可能为空）。
    Ready,
    /// 无法取得候选。
    Failed(ProviderFailure),
}

/// 快速打开面板当前使用的插件选取器状态。
pub(crate) struct PickerProviderState {
    /// 所属选取器的目标 `picker:<plugin>.<id>`。
    pub(crate) provider: String,
    /// 选取器标题，用于占位文字与计数提示。
    pub(crate) title: String,
    /// 进入该选取器所用的触发前缀。
    pub(crate) trigger: Option<String>,
    /// 候选来源模式。
    pub(crate) mode: PickerProviderMode,
    /// 由专用目标打开时为真，输入不以 trigger 开头也留在该选取器中。
    pub(crate) sticky: bool,
    /// 上一次加载或查询使用的关键词（已去掉前缀）。
    pub(crate) query: String,
    /// 已取回的候选项。
    pub(crate) items: Vec<ProviderItem>,
    /// 当前阶段。
    pub(crate) phase: ProviderPhase,
    /// 本次查找的轮次，较早的结果送回时丢弃。
    pub(crate) round: u64,
    /// 取消句柄，丢弃时终止还在运行的后台命令。
    pub(crate) cancel: Cancel,
}

impl Drop for PickerProviderState {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl App {
    /// 打开目标为 `picker:<插件标识>.<id>` 的选取器。选取器不存在或已停用时返回 `false`。
    pub(crate) fn open_picker_provider(&mut self, full_id: &str) -> bool {
        let Some(provider) = self
            .contributions()
            .and_then(|all| all.picker_ids.get(full_id).copied())
            .and_then(|index| self.contributions()?.pickers.get(index))
            .cloned()
        else {
            return false;
        };
        if self.overlays.picker.open {
            self.close_picker();
        }
        self.finish_name_input();
        self.reset_picker_modes();
        let picker = &mut self.overlays.picker;
        picker.provider = None;
        picker.open = true;
        picker.doc = self.editor.active().map(|doc| doc.id);
        picker.input.set_text("");
        picker.hits.clear();
        picker.selected = 0;
        picker.scroll = 0.0;
        self.set_focus(Focus::Picker);
        self.start_provider_state(provider, true, String::new());
        self.relayout();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 清空除选取器之外的列表模式，使面板只显示当前选取器或文件列表。
    fn reset_picker_modes(&mut self) {
        let picker = &mut self.overlays.picker;
        picker.mode = PickerMode::Text;
        picker.log_choices = None;
        picker.tab_windows = None;
        picker.compare_file = None;
        picker.provider = None;
    }

    /// 开始一次加载或查询，并更新面板的选取器状态。
    fn start_provider_state(
        &mut self,
        provider: PluginPickerProvider,
        sticky: bool,
        query: String,
    ) {
        let round = PROVIDER_ROUNDS.fetch_add(1, Ordering::Relaxed) + 1;
        let cancel = Cancel::default();
        let query_arg = (provider.mode == PickerProviderMode::Query).then_some(query.as_str());
        let work = self.prepare_provider_work(&provider, query_arg, round, &cancel);
        let state = PickerProviderState {
            provider: provider.full_id.clone(),
            title: provider.title.clone(),
            trigger: provider.trigger.clone(),
            mode: provider.mode,
            sticky,
            query,
            items: Vec::new(),
            phase: ProviderPhase::Loading,
            round,
            cancel,
        };
        self.overlays.picker.provider = Some(state);
        self.overlays.picker.hits.clear();
        self.overlays.picker.selected = 0;
        self.overlays.picker.scroll = 0.0;
        self.start_provider_work(work);
    }

    /// 在后台运行选取器查找，结果送回事件循环；没有事件循环时直接运行。
    fn start_provider_work(&mut self, work: ProviderWork) {
        let Some(proxy) = self.link.proxy.clone() else {
            let found = work();
            self.receive_picker_provider(found);
            return;
        };
        winc_editor::background::spawn_blocking(move || {
            let found = work();
            let _ = proxy.send_event(UserEvent::PickerProviderFound(Box::new(found)));
        });
    }

    /// 按输入框文字查找可以进入的选取器前缀。多个前缀同时匹配时取最长的一个，长度相同取
    /// 先声明的插件与条目。
    fn provider_for_prefix(&self, input: &str) -> Option<PluginPickerProvider> {
        let all = self.contributions()?;
        let mut best: Option<(&PluginPickerProvider, usize)> = None;
        for provider in &all.pickers {
            let Some(trigger) = provider.trigger.as_deref() else {
                continue;
            };
            if !input.starts_with(trigger) {
                continue;
            }
            if best.is_none_or(|(_, len)| trigger.len() > len) {
                best = Some((provider, trigger.len()));
            }
        }
        best.map(|(provider, _)| provider.clone())
    }

    /// 快速打开输入变化时调用：处于选取器模式（或输入以 trigger 开头）时更新候选并返回
    /// `true`；否则清除离开的前缀模式并返回 `false`，由普通文件/命令列表处理。
    pub(in crate::app) fn picker_provider_refresh(&mut self) -> bool {
        let input = self.overlays.picker.input.text().to_owned();
        // 内置前缀（`>` 命令、`@` 符号、`#` 工作区符号、`:` 位置）优先于插件选取器：输入以
        // 其中之一开头时离开选取器，包括经专用目标打开、不随输入切换的选取器。
        if self.overlays.picker.provider.is_some() && builtin_prefix(&input) {
            self.overlays.picker.provider = None;
            return false;
        }
        if let Some(state) = &self.overlays.picker.provider
            && !state.sticky
        {
            let current = state.provider.clone();
            match self.provider_for_prefix(&input) {
                Some(provider) if provider.full_id != current => {
                    let trigger = provider.trigger.clone().unwrap_or_default();
                    let query = input.strip_prefix(&trigger).unwrap_or(&input).to_owned();
                    self.reset_picker_modes();
                    self.start_provider_state(provider, false, query);
                    return true;
                }
                Some(_) => {}
                None => {
                    self.overlays.picker.provider = None;
                    return false;
                }
            }
        }
        if self.overlays.picker.provider.is_none() {
            let Some(provider) = self.provider_for_prefix(&input) else {
                return false;
            };
            let trigger = provider.trigger.clone().unwrap_or_default();
            let query = input.strip_prefix(&trigger).unwrap_or(&input).to_owned();
            self.reset_picker_modes();
            self.start_provider_state(provider, false, query);
            return true;
        }

        let Some(state) = self.overlays.picker.provider.as_ref() else {
            return false;
        };
        let full_id = state.provider.clone();
        let sticky = state.sticky;
        let trigger = state.trigger.clone();
        let mode = state.mode;
        let previous_query = state.query.clone();
        let Some(provider) = self
            .contributions()
            .and_then(|all| all.picker_ids.get(&full_id).copied())
            .and_then(|index| self.contributions()?.pickers.get(index))
            .cloned()
        else {
            self.overlays.picker.provider = None;
            return false;
        };
        let query = match &trigger {
            Some(trigger) if input.starts_with(trigger) => input[trigger.len()..].to_owned(),
            _ => input,
        };
        match mode {
            PickerProviderMode::Load => {
                let query_changed = previous_query != query;
                if let Some(state) = self.overlays.picker.provider.as_mut() {
                    state.query = query.clone();
                }
                if matches!(
                    self.overlays
                        .picker
                        .provider
                        .as_ref()
                        .map(|state| &state.phase),
                    Some(ProviderPhase::Ready)
                ) {
                    let state = self.overlays.picker.provider.as_ref().expect("checked");
                    let hits = filter_provider_items(&state.items, &query);
                    self.overlays.picker.hits = hits;
                    if query_changed
                        || self.overlays.picker.selected >= self.overlays.picker.hits.len()
                    {
                        self.overlays.picker.selected = 0;
                        self.overlays.picker.scroll = 0.0;
                    }
                }
                true
            }
            PickerProviderMode::Query => {
                if previous_query == query {
                    return true;
                }
                self.start_provider_state(provider, sticky, query);
                true
            }
        }
    }

    /// 接收后台选取器命令的结果，更新当前打开的选取器。
    pub(in crate::app) fn receive_picker_provider(&mut self, found: ProviderFound) {
        if !self.overlays.picker.open {
            return;
        }
        let Some(state) = self.overlays.picker.provider.as_mut() else {
            return;
        };
        if state.provider != found.target || state.round != found.round {
            return;
        }
        match found.items {
            Ok(items) => {
                state.phase = ProviderPhase::Ready;
                state.items = items;
                let hits = match state.mode {
                    PickerProviderMode::Load => filter_provider_items(&state.items, &state.query),
                    PickerProviderMode::Query => (0..state.items.len()).collect(),
                };
                self.overlays.picker.hits = hits;
                self.overlays.picker.selected = 0;
                self.overlays.picker.scroll = 0.0;
            }
            Err(failure) => {
                state.phase = ProviderPhase::Failed(failure);
                state.items.clear();
                self.overlays.picker.hits.clear();
                self.overlays.picker.selected = 0;
                self.overlays.picker.scroll = 0.0;
            }
        }
        self.relayout();
        self.request_redraw();
    }

    /// 选中当前项：关闭面板并运行该选取器的接受命令。
    pub(in crate::app) fn picker_provider_accept(&mut self) {
        let Some(state) = self.overlays.picker.provider.as_ref() else {
            return;
        };
        let Some(&hit) = self.overlays.picker.hits.get(self.overlays.picker.selected) else {
            return;
        };
        let Some(item) = state.items.get(hit).cloned() else {
            return;
        };
        let full_id = state.provider.clone();
        let provider = self
            .contributions()
            .and_then(|all| all.picker_ids.get(&full_id).copied())
            .and_then(|index| self.contributions()?.pickers.get(index))
            .cloned();
        self.close_picker();
        if let Some(provider) = provider {
            self.run_provider_accept(&provider, &item);
        }
    }

    /// 选取器当前选中行中命中查询的标题字符下标，用于绘制时标出；query 模式由插件过滤，不标。
    pub(crate) fn picker_provider_matched(&self, row: usize) -> Vec<usize> {
        let Some(state) = &self.overlays.picker.provider else {
            return Vec::new();
        };
        if state.mode != PickerProviderMode::Load {
            return Vec::new();
        }
        let needle = needle(&state.query);
        if needle.is_empty() {
            return Vec::new();
        }
        let Some(&index) = self.overlays.picker.hits.get(row) else {
            return Vec::new();
        };
        let Some(item) = state.items.get(index) else {
            return Vec::new();
        };
        if rate(&needle, &item.label).is_none() {
            return Vec::new();
        }
        matched(&needle, &item.label)
    }
}

/// 输入开头是否为内置前缀：`>` 命令、`@` 符号、`#` 工作区符号、`:` 位置。插件选取器的触发
/// 前缀不能以这些字符开头（见 `valid_trigger`），以其中之一开头的输入属于内置列表，选取器让位。
fn builtin_prefix(input: &str) -> bool {
    matches!(input.chars().next(), Some('>' | '@' | '#' | ':'))
}

/// 按 Winc 快速打开相同的规则过滤 load 模式的候选项：在标题与说明中查找，连续匹配优先，
/// 其次按顺序分散匹配。查询为空时保持原顺序。
fn filter_provider_items(items: &[ProviderItem], query: &str) -> Vec<usize> {
    let needle = needle(query);
    if needle.is_empty() {
        return (0..items.len()).collect();
    }
    let mut ranked: Vec<(u32, usize)> = (items.iter().enumerate())
        .filter_map(|(index, item)| {
            let label = rate(&needle, &item.label);
            let detail = (!item.detail.is_empty())
                .then(|| rate(&needle, &item.detail))
                .flatten();
            let score = match (label, detail) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            }?;
            Some((score, index))
        })
        .collect();
    ranked.sort_unstable();
    ranked.into_iter().map(|(_, index)| index).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(value: &str, label: &str, detail: &str) -> ProviderItem {
        ProviderItem {
            value: value.to_owned(),
            label: label.to_owned(),
            detail: detail.to_owned(),
        }
    }

    #[test]
    fn load_mode_filters_labels_and_details_and_keeps_empty_order() {
        let items = vec![
            item("a", "GET /api/users", "user module"),
            item("b", "GET /api/orders", "order module"),
            item("c", "POST /api/users", "user module"),
        ];
        assert_eq!(filter_provider_items(&items, ""), [0, 1, 2]);
        // 连续匹配排在分散匹配之前；标签和说明都能匹配。
        let hits = filter_provider_items(&items, "api users");
        assert_eq!(hits.len(), 2);
        assert!(hits.contains(&0) && hits.contains(&2));
        let detail_hits = filter_provider_items(&items, "orders");
        assert_eq!(detail_hits, [1]);
        assert!(filter_provider_items(&items, "zzz").is_empty());
    }

    #[test]
    fn builtin_prefixes_take_priority_over_provider_queries() {
        // 四个内置前缀都让选取器让位，包括只有前缀本身。
        for input in [">", ">cmd", "@", "@sym", "#", "#sym", ":", ":12"] {
            assert!(builtin_prefix(input), "{input:?}");
        }
        // 空输入、普通文字和插件触发前缀仍属于选取器（`api:` 的开头是 `a`）。
        for input in ["", "?all", "plain", "api:query"] {
            assert!(!builtin_prefix(input), "{input:?}");
        }
    }
}
