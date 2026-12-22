//! 解析 `contributes.pickerProviders`：插件向快速打开面板提供的候选列表。
//!
//! 每个选取器声明一条加载或查询命令，以及选中后运行的接受命令。交互、权限与变量规则见
//! `crates/winc-config/src/plugin/keys.rs` 与插件手册。

use std::collections::BTreeSet;

use super::issue::{
    Expected, Issue, Reason, optional_choice, optional_text, required, text_field, unknown_keys,
};
use super::scope::PickerScope;
use super::{Command, ContextVariable, Json, Platform, Reference, Scope, references, written};

/// 单个插件最多声明的选取器数量。
pub const MAX_PICKER_PROVIDERS: usize = 32;

/// 选取器触发前缀的最大字符数。
const MAX_TRIGGER_CHARS: usize = 8;

/// 选取器候选来源的模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerProviderMode {
    /// 打开时运行一次命令取回全部候选，由 Winc 本地过滤。
    Load,
    /// 每次输入变化时以 `${picker:query}` 查询当前候选，由插件过滤排序。
    Query,
}

/// 插件声明的一个快速打开选取器。
#[derive(Debug, Clone)]
pub struct PickerProvider {
    /// 插件内唯一标识，目标写法为 `picker:<插件标识>.<id>`。
    pub id: String,
    /// 显示标题与命令标题。
    pub title: String,
    /// `QuickOpen` 中输入的前缀，例如 `?` 或 `api:`。
    pub trigger: Option<String>,
    /// 候选来源模式。
    pub mode: PickerProviderMode,
    /// 加载或查询候选的命令。
    pub commands: Vec<Command>,
    /// 选中后运行的接受命令。
    pub accept_commands: Vec<Command>,
}

impl PickerProvider {
    /// 返回在系统 `platform` 上加载/查询候选的命令。系统未知且有多项时返回 `None`。
    pub fn command_on(&self, platform: Option<Platform>) -> Option<&Command> {
        pick_command(&self.commands, platform)
    }

    /// 返回在系统 `platform` 上运行接受命令的命令。
    pub fn accept_on(&self, platform: Option<Platform>) -> Option<&Command> {
        pick_command(&self.accept_commands, platform)
    }
}

fn pick_command(commands: &[Command], platform: Option<Platform>) -> Option<&Command> {
    match platform {
        Some(platform) => commands
            .iter()
            .find(|item| item.platforms.contains(platform)),
        None if commands.len() == 1 => commands.first(),
        None => None,
    }
}

/// 解析 `contributes.pickerProviders` 的全部有效条目。
pub(super) fn parse_all(
    contributes: &Json,
    scope: &Scope<'_>,
    report: &mut super::issue::Report,
) -> Vec<PickerProvider> {
    let mut ids = BTreeSet::new();
    let mut triggers = BTreeSet::new();
    let mut count = 0;
    super::items(contributes, "pickerProviders", report, |item, notes| {
        count += 1;
        if count > MAX_PICKER_PROVIDERS {
            return Err(Reason::Limit(MAX_PICKER_PROVIDERS).into());
        }
        let provider = PickerProvider::parse(item, scope, notes)?;
        if !ids.insert(provider.id.clone()) {
            return Err(Issue::from(Reason::PickerTaken(provider.id)).at("id"));
        }
        if let Some(trigger) = &provider.trigger
            && !triggers.insert(trigger.clone())
        {
            return Err(Issue::from(Reason::Duplicate(trigger.clone())).at("trigger"));
        }
        Ok(provider)
    })
}

impl PickerProvider {
    fn parse(item: &Json, scope: &Scope<'_>, notes: &mut Vec<Issue>) -> Result<Self, Issue> {
        if item.as_object().is_none() {
            return Err(Reason::Type(Expected::Object).into());
        }
        notes.extend(unknown_keys(item, super::keys::PICKER_PROVIDER_FIELDS));
        let id = super::local_id(item)?;
        let title = text_field(item, "title")?;
        let trigger = optional_text(item, "trigger")?;
        if let Some(trigger) = &trigger
            && !valid_trigger(trigger)
        {
            return Err(Issue::from(Reason::BadTrigger(trigger.clone())).at("trigger"));
        }
        let mode = match optional_choice(item, "mode", super::keys::PICKER_PROVIDER_MODES)?
            .unwrap_or("load")
        {
            "load" => PickerProviderMode::Load,
            _ => PickerProviderMode::Query,
        };
        let command_raw = required(item, "command")?;
        let command_scope = match mode {
            PickerProviderMode::Load => PickerScope::None,
            PickerProviderMode::Query => PickerScope::Query,
        };
        let commands = parse_provider_command(
            command_raw,
            scope,
            command_scope,
            &id,
            &title,
            "load",
            notes,
        )
        .map_err(|issue| issue.at("command"))?;
        let accept_raw = required(item, "accept")?;
        let accept_commands = parse_provider_command(
            accept_raw,
            scope,
            PickerScope::Accept,
            &id,
            &title,
            "accept",
            notes,
        )
        .map_err(|issue| issue.at("accept"))?;
        Ok(Self {
            id,
            title,
            trigger,
            mode,
            commands,
            accept_commands,
        })
    }
}

/// 判断触发前缀是否有效：1 至 8 个字符，不含空白与控制字符，不以内置前缀 `>`、`@`、`#`、`:` 开头。
fn valid_trigger(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() || chars.len() > MAX_TRIGGER_CHARS {
        return false;
    }
    if chars.iter().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    !matches!(chars[0], '>' | '@' | '#' | ':')
}

/// 把 `raw` 当作一条后台插件命令解析。`scope_kind` 决定可以使用哪些选取器变量：
/// `PickerScope::Query` 的候选命令可用 `${picker:query}`，`PickerScope::Accept` 的接受命令
/// 可用 `${picker:value}`、`${picker:label}` 与 `${picker:detail}`，`PickerScope::None` 不允许
/// 选取器变量。
fn parse_provider_command(
    raw: &Json,
    scope: &Scope<'_>,
    scope_kind: PickerScope,
    provider_id: &str,
    title: &str,
    suffix: &str,
    notes: &mut Vec<Issue>,
) -> Result<Vec<Command>, Issue> {
    if raw.as_object().is_none() {
        return Err(Reason::Type(Expected::Object).into());
    }
    if let Some(issue) = unknown_keys(raw, super::keys::DISCOVER_COMMAND_FIELDS)
        .into_iter()
        .next()
    {
        return Err(issue);
    }
    check_variables(raw, scope, scope_kind)?;
    let mut item = raw.clone();
    if let Json::Object(object) = &mut item {
        for (key, value) in [
            ("id", format!("{provider_id}-{suffix}")),
            ("title", title.to_owned()),
            ("in", "background".to_owned()),
        ] {
            object.insert(key.to_owned(), Json::String(value));
        }
    }
    let mut command_scope = *scope;
    command_scope.picker = scope_kind;
    Command::parse(&item, &command_scope, notes)
}

/// 收集 `value` 中的全部字符串。
fn strings_in<'a>(value: &'a Json, out: &mut Vec<&'a str>) {
    match value {
        Json::String(text) => out.push(text),
        Json::Array(items) => items.iter().for_each(|item| strings_in(item, out)),
        Json::Object(object) => object.values().for_each(|item| strings_in(item, out)),
        _ => {}
    }
}

/// 检查选取器命令可以引用的变量：非机密设置、项目根目录、插件目录、主机系统与架构；查询模式
/// 的候选命令可以额外引用 `${picker:query}`，接受命令可以引用 `${picker:value}` 等选中项变量。
fn check_variables(raw: &Json, scope: &Scope<'_>, scope_kind: PickerScope) -> Result<(), Issue> {
    let mut texts = Vec::new();
    strings_in(raw, &mut texts);
    for reference in texts.iter().flat_map(|text| references(text)) {
        let allowed = match reference.1 {
            Some(Reference::Setting(key)) => !scope.setting(key).is_some_and(|s| s.is_secret()),
            Some(Reference::Context(variable)) => match variable {
                ContextVariable::ProjectRoot
                | ContextVariable::PluginDir
                | ContextVariable::HostOs
                | ContextVariable::HostArch => true,
                ContextVariable::PickerQuery => scope_kind == PickerScope::Query,
                ContextVariable::PickerValue
                | ContextVariable::PickerLabel
                | ContextVariable::PickerDetail => scope_kind == PickerScope::Accept,
                _ => false,
            },
            Some(Reference::Input(_) | Reference::Nearest(_)) => false,
            Some(Reference::Unknown(_)) | None => true,
        };
        if let Some(reference) = reference.1.filter(|_| !allowed) {
            let name = written(reference);
            return Err(Issue::from(Reason::PickerVariable(name.clone())).marking(&name));
        }
    }
    Ok(())
}
