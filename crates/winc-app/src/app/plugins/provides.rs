//! 插件提供的内容摘要：插件设置页「提供」一组与社区插件确认框列出的各类贡献及插件启动的程序。

use winc_config::plugin::{self, KeybindingTarget, Menu, Permission, Platform, Platforms, Tool};

use super::*;
use crate::keymap::{self, Action, Context, Keys, Os, When};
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

/// 快捷键 `binding` 在本机占用了另一个命令的键时，返回键的写法和原来的命令。`user` 是用户自定义
/// 的键，它们优先于插件的键。代码片段只在编辑区中插入，其余目标在各区域生效。
fn replaced_binding(binding: &plugin::Keybinding, user: &[Keys]) -> Option<(String, Action)> {
    if !binding.platforms.contains(Platform::LOCAL) {
        return None;
    }
    let keys = keymap::parse_spec(&binding.key)?;
    if user.iter().any(|&own| keymap::clashes(keys, own)) {
        return None;
    }
    let (own, snippet) = match &binding.target {
        KeybindingTarget::Command(id) => (Action::from_id(id), false),
        KeybindingTarget::Dialog(_) => (None, false),
        KeybindingTarget::NamedSnippet(_) | KeybindingTarget::InlineSnippet(_) => (None, true),
    };
    let table = keymap::current();
    let taken = table.iter().find(|taken| {
        let scoped = match snippet {
            true => taken.when.covers(Context::Editor),
            false => taken.when.overlaps(When::Global),
        };
        scoped && keymap::clashes(keys, (taken.first, taken.second)) && Some(taken.action) != own
    })?;
    Some((keymap::keys_label(keys, Os::CURRENT), taken.action))
}

/// 返回工具命令启动的程序名，不含目录。
fn program(tool: &Tool) -> String {
    let words = winc_config::split_tool_command(&tool.command, None).unwrap_or_default();
    let first = words.into_iter().next().unwrap_or_default();
    let name = first.rsplit(['/', '\\']).next().unwrap_or_default();
    name.to_owned()
}

/// 查找插件条目所引用目标的显示名称：先查本插件的清单与资源，再查插件目录中的其他插件。
struct Names<'a> {
    plugin: &'a Plugin,
    assets: &'a CatalogAssets,
    others: &'a [InstalledPlugin],
}

impl Names<'_> {
    /// 依次返回本插件和插件目录中清单可读的其他插件，以及各自载入的资源。
    fn plugins(&self) -> impl Iterator<Item = (&Plugin, &CatalogAssets)> {
        let others = (self.others.iter())
            .filter_map(|installed| Some((installed.manifest.as_ref().ok()?, &*installed.assets)));
        std::iter::once((self.plugin, self.assets)).chain(others)
    }

    /// 在标识以 `<插件标识>.` 开头的插件中查找目标 `id`：`find` 收到插件、资源和去掉前缀后
    /// 的部分，返回第一个找到的结果。
    fn owned<T>(
        &self,
        id: &str,
        find: impl Fn(&Plugin, &CatalogAssets, &str) -> Option<T>,
    ) -> Option<T> {
        self.plugins().find_map(|(plugin, assets)| {
            let own = id.strip_prefix(plugin.id.as_str())?.strip_prefix('.')?;
            find(plugin, assets, own)
        })
    }

    /// 返回语言 `id` 的名称：依次查本插件定义的语言、内置语言和其他插件定义的语言。都找不到
    /// 时为标识本身，这样的语言在读取清单时已作为问题报告。
    fn language(&self, id: &str) -> String {
        let defined = |plugin: &Plugin| {
            let spec = (plugin.definitions.iter()).find(|spec| spec.definition.id == id)?;
            Some(spec.definition.name.clone())
        };
        defined(self.plugin)
            .or_else(|| winc_syntax::by_id(id).map(|language| language.name.to_owned()))
            .or_else(|| self.plugins().find_map(|(plugin, _)| defined(plugin)))
            .unwrap_or_else(|| id.to_owned())
    }

    /// 返回菜单项 `menu` 在菜单中显示的文字：自身的标题，或所运行的目标的标题。目标不存在时为
    /// `None`，菜单中这一项同样没有文字。
    fn menu(&self, menu: &Menu) -> Option<String> {
        match &menu.title {
            Some(title) => Some(title.clone()),
            None => self.target(&menu.target),
        }
    }

    /// 返回命令、片段或对话框 `target` 的标题。目标不存在或是内联片段时为 `None`。
    fn target(&self, target: &KeybindingTarget) -> Option<String> {
        match target {
            KeybindingTarget::Command(id) => self
                .owned(id, |plugin, _, own| {
                    let command = plugin.commands.iter().find(|command| command.id == own)?;
                    Some(command.run.name.clone())
                })
                .or_else(|| {
                    crate::keymap::Action::from_id(id).map(|action| action.title().to_owned())
                }),
            KeybindingTarget::NamedSnippet(id) => {
                let id = id.strip_prefix("snippet:")?;
                self.owned(id, |_, assets, name| {
                    assets.snippets.contains(name).then(|| name.to_owned())
                })
            }
            KeybindingTarget::Dialog(id) => {
                let id = id.strip_prefix("dialog:")?;
                self.owned(id, |plugin, _, own| {
                    let dialog = plugin.dialogs.iter().find(|dialog| dialog.id == own)?;
                    Some(dialog.title.clone())
                })
            }
            KeybindingTarget::InlineSnippet(_) => None,
        }
    }

    /// 返回各语言的工具，写作「语言（程序）」，取不到程序名时只写语言。
    fn tools(&self, tools: &[Tool]) -> Vec<String> {
        (tools.iter())
            .map(|tool| {
                let (language, program) = (self.language(&tool.language), program(tool));
                match program.is_empty() {
                    true => language,
                    false => t!(
                        "settings-plugin-provides-tool",
                        language = language,
                        program = program
                    ),
                }
            })
            .collect()
    }
}

/// 返回插件 `plugin` 提供的各类贡献，没有的种类不列出，一类中没有可显示的名称时只给出种类和
/// 数目。启动的程序见 [`programs`]。`assets` 是读取插件目录时载入的主题与片段，`others` 是插件
/// 目录中的全部插件，用于查找其他插件提供的目标。`user` 是用户自定义的键。
pub(in crate::app) fn provides(
    plugin: &Plugin,
    assets: &CatalogAssets,
    others: &[InstalledPlugin],
    user: &[Keys],
) -> Vec<ProvidesLine> {
    let lookup = Names {
        plugin,
        assets,
        others,
    };
    let language = |id: &str| lookup.language(id);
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
    // 目标不存在的菜单项不显示，已作为问题报告，不计入。
    let menus: Vec<String> = (plugin.menus.iter())
        .filter_map(|menu| lookup.menu(menu))
        .collect();
    let count = menus.len();
    push(
        count,
        t!("settings-plugin-provides-menus", count = count),
        listed(menus.iter().map(String::as_str)),
    );
    let count = plugin.keybindings.len();
    // 每个键后写出它运行的目标，内联片段只写键。
    let keys: Vec<String> = (plugin.keybindings.iter())
        .map(|binding| {
            let key = match crate::keymap::parse_spec(&binding.key) {
                Some(keys) => crate::keymap::keys_label(keys, crate::keymap::Os::CURRENT),
                None => binding.key.clone(),
            };
            match lookup.target(&binding.target) {
                Some(title) => t!("settings-plugin-provides-key", key = key, title = title),
                None => key,
            }
        })
        .collect();
    let keys = keys.iter().map(String::as_str);
    push(
        count,
        t!("settings-plugin-provides-keys", count = count),
        listed(keys),
    );
    // 改变现有快捷键作用的项逐一列出，不按 [`NAMES`] 省略。
    let replaced: Vec<String> = (plugin.keybindings.iter())
        .filter_map(|binding| {
            let (key, action) = replaced_binding(binding, user)?;
            let title = action.title();
            Some(t!(
                "settings-plugin-provides-replaced-key",
                key = key,
                title = title
            ))
        })
        .collect();
    push(
        replaced.len(),
        t!("settings-plugin-provides-replaced", count = replaced.len()),
        replaced.join(t!("settings-list-separator")),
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
        let tools = lookup.tools(entries);
        push(
            entries.len(),
            label,
            listed(tools.iter().map(String::as_str)),
        );
    }
    // 插件为语言给出的编辑器默认值，以及默认在保存时运行的格式化。
    let mut editor: Vec<String> = Vec::new();
    let own = (plugin.definitions.iter())
        .filter(|spec| !spec.editor.is_empty())
        .map(|spec| spec.definition.name.clone());
    let added = (plugin.languages.iter())
        .filter(|files| !files.editor.is_empty())
        .map(|files| language(&files.language));
    for name in own.chain(added) {
        if !editor.contains(&name) {
            editor.push(name);
        }
    }
    push(
        editor.len(),
        t!("settings-plugin-provides-editor", count = editor.len()),
        listed(editor.iter().map(String::as_str)),
    );
    let mut saved: Vec<String> = Vec::new();
    let on_save = (plugin.formatters.iter())
        .filter(|tool| {
            tool.platforms.contains(Platform::LOCAL) && tool.format_on_save == Some(true)
        })
        .map(|tool| language(&tool.language));
    for name in on_save {
        if !saved.contains(&name) {
            saved.push(name);
        }
    }
    push(
        saved.len(),
        t!(
            "settings-plugin-provides-format-on-save",
            count = saved.len()
        ),
        listed(saved.iter().map(String::as_str)),
    );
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
    lines
}

/// 返回插件 `plugin` 可以启动的程序的说明，每个权限一项。插件不启动程序时为空。
pub(in crate::app) fn programs(plugin: &Plugin) -> Vec<String> {
    match runs_programs(&plugin.permissions) {
        true => (plugin.permissions.iter())
            .map(|permission| program_label(plugin, permission))
            .collect(),
        false => Vec::new(),
    }
}

/// 返回插件设置页「提供」一组中启动的程序一行。不启动程序时写「无」。
fn programs_line(programs: &[String]) -> ProvidesLine {
    ProvidesLine {
        label: t!("settings-plugin-provides-programs").to_owned(),
        value: match programs.is_empty() {
            true => t!("settings-plugin-provides-no-programs").to_owned(),
            false => programs.join(t!("settings-list-separator")),
        },
    }
}

/// 返回权限 `permission` 覆盖的命令和工具适用的系统，没有覆盖任何命令和工具时为空。
fn covered_platforms(plugin: &Plugin, permission: &Permission) -> Platforms {
    let grants = std::slice::from_ref(permission);
    let mut found = Platforms::default();
    for command in &plugin.commands {
        for platform in command.platforms.iter() {
            let windows = platform == Platform::Windows;
            let (program, args) = (&command.run.command, &command.run.args);
            let covered = match command.shell {
                true => plugin::permits(grants, program, windows),
                false => plugin::permits_direct(grants, program, args, windows),
            };
            if covered {
                found = found.union(platform.into());
            }
        }
    }
    let tools = (plugin.language_servers.iter())
        .chain(&plugin.formatters)
        .chain(&plugin.fixers);
    for tool in tools {
        for platform in tool.platforms.iter() {
            if plugin::permits_tool(grants, &tool.command, platform == Platform::Windows) {
                found = found.union(platform.into());
            }
        }
    }
    found
}

/// 返回权限 `permission` 允许启动的程序。它覆盖的命令和工具只在插件支持的一部分系统上运行时，
/// 在后面写出这些系统。
fn program_label(plugin: &Plugin, permission: &Permission) -> String {
    let label = permission.program();
    let platforms = covered_platforms(plugin, permission);
    if platforms.is_empty() || platforms.includes(plugin.platforms) {
        return label;
    }
    let names: Vec<&str> = platforms.iter().map(Platform::name).collect();
    let names = names.join(t!("settings-list-separator"));
    t!(
        "settings-plugin-provides-program-platforms",
        program = label,
        platforms = names
    )
}

/// 返回社区插件确认框的说明：风险提示、来源、插件可以启动的程序 `programs` 与插件提供的内容
/// `lines`。程序列在提供的内容之前，每个程序占一行，便于逐项查看。`runs` 为插件是否启动程序，
/// `source` 为安装来源的地址。
pub(in crate::app) fn consent_detail(
    runs: bool,
    source: Option<&str>,
    (programs, lines): (&[String], &[ProvidesLine]),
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
    detail.push_str("\n\n");
    if programs.is_empty() {
        detail.push_str(&t!(
            "settings-plugin-provides-line",
            label = t!("settings-plugin-provides-programs"),
            value = t!("settings-plugin-provides-no-programs")
        ));
    } else {
        detail.push_str(t!("settings-plugin-consent-programs"));
        for program in programs {
            detail.push('\n');
            detail.push_str(&t!(
                "settings-plugin-consent-program",
                program = program.as_str()
            ));
        }
    }
    if !lines.is_empty() {
        detail.push('\n');
    }
    for line in lines {
        detail.push('\n');
        let (label, value) = (line.label.as_str(), line.value.as_str());
        if value.is_empty() {
            detail.push_str(label);
            continue;
        }
        detail.push_str(&t!(
            "settings-plugin-provides-line",
            label = label,
            value = value
        ));
    }
    detail
}

impl App {
    /// 返回已安装插件 `installed` 提供的内容和可以启动的程序，插件设置页与社区插件确认框共用。
    /// 清单无法读取时都为空。
    pub(super) fn plugin_provides_parts(
        &self,
        installed: &InstalledPlugin,
    ) -> (Vec<ProvidesLine>, Vec<String>) {
        let others = (self.plugins.as_ref())
            .and_then(|plugins| plugins.catalog.as_ref())
            .map_or(&[][..], |catalog| catalog.plugins.as_slice());
        let user: Vec<Keys> = (self.config.shortcuts.values().flatten())
            .filter_map(|spec| keymap::parse_spec(spec))
            .collect();
        match &installed.manifest {
            Ok(plugin) => (
                provides(plugin, &installed.assets, others, &user),
                programs(plugin),
            ),
            Err(_) => (Vec::new(), Vec::new()),
        }
    }

    /// 返回插件设置页「提供」一组的各行：提供的内容，最后一行为可以启动的程序。清单无法读取时
    /// 为空。
    fn plugin_provides_lines(&self, installed: &InstalledPlugin) -> Vec<ProvidesLine> {
        if installed.manifest.is_err() {
            return Vec::new();
        }
        let (mut lines, programs) = self.plugin_provides_parts(installed);
        lines.push(programs_line(&programs));
        lines
    }

    /// 按插件清单重新列出各插件设置页「提供」一组的内容。
    pub(super) fn refresh_plugin_provides(&mut self) {
        let provides = (self.plugins.as_ref())
            .and_then(|plugins| plugins.catalog.as_ref())
            .map(|catalog| {
                (catalog.plugins.iter())
                    .map(|installed| self.plugin_provides_lines(installed))
                    .collect()
            })
            .unwrap_or_default();
        self.settings.listed.plugin_provides = provides;
    }
}
