//! 插件提供的内容摘要：插件设置页「提供」一组与社区插件确认框列出的各类贡献及插件启动的程序。

use winc_config::plugin::{KeybindingTarget, Permission, Tool};

use super::*;
use crate::layout::ProvidesLine;

/// 一类贡献最多列出的名称数，其余只给出数目。
const NAMES: usize = 6;

/// 插件是否启动程序：声明了任何进程权限。没有权限的插件只提供主题、语言、快捷键、片段这类
/// 声明式内容，命令与工具在读取清单时就因没有权限覆盖而无效。
pub(in crate::app) fn runs_programs(permissions: &[Permission]) -> bool {
    !permissions.is_empty()
}

/// 依次列出 `names` 中不重复的项，超过 [`NAMES`] 项时只列前几项并给出其余的数目。
fn listed<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let mut unique: Vec<&str> = Vec::new();
    for name in names {
        if !name.is_empty() && !unique.contains(&name) {
            unique.push(name);
        }
    }
    let separator = t!("settings-list-separator");
    let shown = unique[..unique.len().min(NAMES)].join(separator);
    match unique.len().checked_sub(NAMES).filter(|&rest| rest > 0) {
        Some(rest) => t!("settings-plugin-provides-more", names = shown, count = rest),
        None => shown,
    }
}

/// 返回工具命令启动的程序名，不含目录。
fn program(tool: &Tool) -> String {
    let words = winc_config::split_tool_command(&tool.command, None).unwrap_or_default();
    let first = words.into_iter().next().unwrap_or_default();
    let name = first.rsplit(['/', '\\']).next().unwrap_or_default();
    name.to_owned()
}

/// 返回各语言的工具，写作「语言（程序）」。
fn tools(tools: &[Tool], language: &dyn Fn(&str) -> String) -> Vec<String> {
    (tools.iter())
        .map(|tool| {
            let name = language(&tool.language);
            t!(
                "settings-plugin-provides-tool",
                language = name,
                program = program(tool)
            )
        })
        .collect()
}

/// 返回插件 `plugin` 提供的各类贡献及启动的程序，没有的种类不列出。启动的程序总是列出，没有
/// 权限时说明插件不启动程序。`assets` 是读取插件目录时载入的主题与片段。
pub(in crate::app) fn provides(plugin: &Plugin, assets: &CatalogAssets) -> Vec<ProvidesLine> {
    let language = |id: &str| {
        let own = (plugin.definitions.iter()).find(|spec| spec.definition.id == id);
        match (own, winc_syntax::by_id(id)) {
            (Some(spec), _) => spec.definition.name.clone(),
            (None, Some(language)) => language.name.to_owned(),
            (None, None) => id.to_owned(),
        }
    };
    let mut lines = Vec::new();
    let mut push = |count: usize, label: String, value: String| {
        if count > 0 {
            lines.push(ProvidesLine { label, value });
        }
    };
    let ids = plugin.commands.iter().map(|command| command.id.as_str());
    let count = ids.collect::<std::collections::BTreeSet<_>>().len();
    let titles = plugin
        .commands
        .iter()
        .map(|command| command.run.name.as_str());
    push(
        count,
        t!("settings-plugin-provides-commands", count = count),
        listed(titles),
    );
    let count = plugin.buttons.len();
    let buttons = plugin.buttons.iter().map(|button| button.title.as_str());
    push(
        count,
        t!("settings-plugin-provides-buttons", count = count),
        listed(buttons),
    );
    let count = plugin.menus.len();
    let menus = (plugin.menus.iter()).map(|menu| match (&menu.title, &menu.target) {
        (Some(title), _) => title.as_str(),
        (None, KeybindingTarget::Command(id)) => {
            let own = id
                .strip_prefix(plugin.id.as_str())
                .and_then(|id| id.strip_prefix('.'));
            let own = own.and_then(|own| plugin.commands.iter().find(|command| command.id == own));
            match (own, crate::keymap::Action::from_id(id)) {
                (Some(command), _) => command.run.name.as_str(),
                (None, Some(action)) => action.title(),
                (None, None) => id.as_str(),
            }
        }
        (None, target) => target.id(),
    });
    push(
        count,
        t!("settings-plugin-provides-menus", count = count),
        listed(menus),
    );
    let count = plugin.keybindings.len();
    let keys: Vec<String> = (plugin.keybindings.iter())
        .map(|binding| match crate::keymap::parse_spec(&binding.key) {
            Some(keys) => crate::keymap::keys_label(keys, crate::keymap::Os::CURRENT),
            None => binding.key.clone(),
        })
        .collect();
    let keys = keys.iter().map(String::as_str);
    push(
        count,
        t!("settings-plugin-provides-keys", count = count),
        listed(keys),
    );
    let inline = (plugin.keybindings.iter())
        .filter(|binding| matches!(binding.target, KeybindingTarget::InlineSnippet(_)))
        .count();
    let snippet_languages: Vec<String> = (assets.snippets.languages().into_iter())
        .map(|id| match id {
            "*" => t!("settings-plugin-provides-all-languages").to_owned(),
            id => language(id),
        })
        .collect();
    let count = assets.snippets.count() + inline;
    let names = snippet_languages.iter().map(String::as_str);
    push(
        count,
        t!("settings-plugin-provides-snippets", count = count),
        listed(names),
    );
    let count = plugin.dialogs.len();
    let dialogs = plugin.dialogs.iter().map(|dialog| dialog.title.as_str());
    push(
        count,
        t!("settings-plugin-provides-dialogs", count = count),
        listed(dialogs),
    );
    for (entries, label) in [
        (
            &plugin.language_servers,
            t!(
                "settings-plugin-provides-servers",
                count = plugin.language_servers.len()
            ),
        ),
        (
            &plugin.formatters,
            t!(
                "settings-plugin-provides-formatters",
                count = plugin.formatters.len()
            ),
        ),
        (
            &plugin.fixers,
            t!(
                "settings-plugin-provides-fixers",
                count = plugin.fixers.len()
            ),
        ),
    ] {
        let names = tools(entries, &language);
        push(
            entries.len(),
            label,
            listed(names.iter().map(String::as_str)),
        );
    }
    let defined: Vec<&str> = (plugin.definitions.iter())
        .map(|spec| spec.definition.name.as_str())
        .collect();
    let count = defined.len();
    push(
        count,
        t!("settings-plugin-provides-languages", count = count),
        listed(defined),
    );
    let mut types = Vec::new();
    let own = (plugin.definitions.iter())
        .map(|spec| (&spec.definition.extensions, &spec.definition.file_names));
    let added = (plugin.languages.iter()).map(|files| (&files.extensions, &files.file_names));
    for (extensions, names) in own.chain(added) {
        types.extend(extensions.iter().map(|extension| format!(".{extension}")));
        types.extend(names.iter().cloned());
    }
    let count = types.len();
    let names = types.iter().map(String::as_str);
    push(
        count,
        t!("settings-plugin-provides-types", count = count),
        listed(names),
    );
    let count = assets.themes.len();
    let themes = assets.themes.iter().map(|theme| theme.name());
    push(
        count,
        t!("settings-plugin-provides-themes", count = count),
        listed(themes),
    );
    let count = plugin.settings.len();
    let settings = plugin.settings.iter().map(|setting| setting.title.as_str());
    push(
        count,
        t!("settings-plugin-provides-settings", count = count),
        listed(settings),
    );
    // 打开选项菜单时查找候选值的设置与运行时输入。
    let discovered: Vec<&str> = (plugin.settings.iter())
        .filter(|setting| setting.discover.is_some())
        .map(|setting| setting.title.as_str())
        .chain(
            (plugin.inputs.iter())
                .filter(|input| input.discover.is_some())
                .map(|input| input.title.as_str()),
        )
        .collect();
    let count = discovered.len();
    push(
        count,
        t!("settings-plugin-provides-discover", count = count),
        listed(discovered),
    );
    let permissions: Vec<String> = plugin.permissions.iter().map(Permission::label).collect();
    lines.push(ProvidesLine {
        label: t!("settings-plugin-provides-programs").to_owned(),
        value: if runs_programs(&plugin.permissions) {
            permissions.join(t!("settings-list-separator"))
        } else {
            t!("settings-plugin-provides-no-programs").to_owned()
        },
    });
    lines
}

/// 返回社区插件确认框的说明：风险提示、来源与插件提供的内容。`runs` 为插件是否启动程序，
/// `source` 为安装来源的地址。
pub(in crate::app) fn consent_detail(
    runs: bool,
    source: Option<&str>,
    lines: &[ProvidesLine],
) -> String {
    let mut detail = match runs {
        true => t!("settings-plugin-consent-body"),
        false => t!("settings-plugin-consent-declarative"),
    }
    .to_owned();
    if let Some(url) = source {
        detail.push_str("\n\n");
        detail.push_str(&t!("settings-plugin-consent-source", url = url));
    }
    if !lines.is_empty() {
        detail.push('\n');
    }
    for line in lines {
        detail.push('\n');
        let (label, value) = (line.label.as_str(), line.value.as_str());
        detail.push_str(&t!(
            "settings-plugin-provides-line",
            label = label,
            value = value
        ));
    }
    detail
}

impl App {
    /// 按插件清单重新列出各插件设置页「提供」一组的内容。
    pub(super) fn refresh_plugin_provides(&mut self) {
        let provides = (self.plugins.as_ref())
            .and_then(|plugins| plugins.catalog.as_ref())
            .map(|catalog| {
                (catalog.plugins.iter())
                    .map(|installed| match &installed.manifest {
                        Ok(plugin) => provides(plugin, &installed.assets),
                        Err(_) => Vec::new(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.settings.listed.plugin_provides = provides;
    }
}
