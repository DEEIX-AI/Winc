//! 读取和校验声明式插件清单。

use std::path::{Path, PathBuf};

use winc_i18n::t;

use crate::{Json, compare_versions, run};

pub mod authoring;
mod command;
mod constraints;
mod dialogs;
mod git;
mod inputs;
mod interface;
pub mod keys;
mod languages;
mod locales;
mod permissions;
mod platforms;
mod problem_pattern;
mod settings;
mod snippets;
mod variables;
mod when;

pub use command::{Command, CommandOutput, CommandSave, CommandStdin, MAX_CONFIRM_CHARS};
pub use constraints::{Constraints, TextPattern, Violation, check_global_path};
pub use dialogs::{
    Dialog, DialogButtonRow, DialogField, DialogFooter, DialogFooterButton, MAX_DIALOG_FIELDS,
    MAX_DIALOG_FOOTER_RIGHT, MAX_DIALOGS,
};
pub use git::{PluginGitUrlError, valid_git_url, validate_git_url};
pub use inputs::{Input, InputType, MAX_DEFAULT_CANDIDATES, MAX_INPUTS, matches_extension};
pub use interface::{Button, ButtonLocation, Menu, MenuLocation};
pub use languages::{EditorDefaults, PluginLanguage};
pub use locales::{
    LocaleTable, LocaleTables, MAX_LOCALE_BYTES, MAX_LOCALE_FILES, locale_reference,
    locale_tag_from_file_name, parse_locale_table, parse_locale_tag,
};
pub use permissions::{Permission, permits, permits_tool, plain_program, windows_program};
pub use platforms::{Platform, Platforms};
pub use problem_pattern::{ProblemMatch, ProblemPattern};
pub(crate) use settings::valid_key;
pub use settings::{Setting, SettingType, expand_home, setting_text};
pub use snippets::{
    Keybinding, KeybindingTarget, SnippetEdit, SnippetFile, SnippetOverride, SnippetSpec,
    add_snippet, parse_snippet_overrides, parse_snippets,
};
pub use variables::{ContextVariable, Reference, references, substitute, tool_command};
pub use when::{MAX_PROJECT_FILE_SEGMENTS, When, git_host_setting, segment_matches};

/// 插件清单及其中可以使用的贡献。
#[derive(Debug, Clone)]
pub struct Plugin {
    /// 插件标识。
    pub id: String,
    /// 显示名称。
    pub name: String,
    /// 插件版本。
    pub version: String,
    /// 支持的 Winc 版本范围。
    pub winc: String,
    /// 插件说明。
    pub description: String,
    /// 声明的权限。
    pub permissions: Vec<Permission>,
    /// 当前 Winc 版本是否满足要求。
    pub compatible: bool,
    /// 需要匹配的默认运行平台。
    pub platforms: Platforms,
    /// 相对于插件目录的主题文件。
    pub themes: Vec<PathBuf>,
    /// 语言新增的文件类型。
    pub languages: Vec<FileTypes>,
    /// 新增语言的声明。
    pub definitions: Vec<PluginLanguage>,
    /// 相对于插件目录的共用语法片段文件。
    pub grammar_fragments: Vec<PathBuf>,
    /// 插件声明的设置。
    pub settings: Vec<Setting>,
    /// 插件声明的运行时输入。
    pub inputs: Vec<Input>,
    /// 语言服务器命令。
    pub language_servers: Vec<Tool>,
    /// 格式化命令。
    pub formatters: Vec<Tool>,
    /// 修复命令。
    pub fixers: Vec<Tool>,
    /// 代码片段文件。
    pub snippets: Vec<SnippetFile>,
    /// 快捷键声明。
    pub keybindings: Vec<Keybinding>,
    /// 右键菜单项。
    pub menus: Vec<Menu>,
    /// 栏上的按钮。
    pub buttons: Vec<Button>,
    /// 可运行的命令。
    pub commands: Vec<Command>,
    /// 插件声明的模态对话框。
    pub dialogs: Vec<Dialog>,
    /// 被忽略的清单项及其原因。
    pub problems: Vec<String>,
}

/// 一种语言可识别的扩展名和文件名。
#[derive(Debug, Clone)]
pub struct FileTypes {
    /// 语言标识。
    pub language: String,
    /// 无点号的扩展名。
    pub extensions: Vec<String>,
    /// 完整文件名。
    pub file_names: Vec<String>,
    /// 条目为该语言给出的编辑器默认值。
    pub editor: EditorDefaults,
}

/// 一种语言使用的工具命令。
#[derive(Debug, Clone)]
pub struct Tool {
    /// 语言标识。
    pub language: String,
    /// 工具命令行。
    pub command: String,
    /// 工具可运行的系统。
    pub platforms: Platforms,
}

impl Plugin {
    /// 解析 JSONC 清单，按 `winc_version` 判断兼容性。逐项报告无效贡献。
    ///
    /// # Errors
    ///
    /// 清单不是对象，或标识、名称、版本范围、权限等公共字段不合法时返回错误。
    pub fn parse(text: &str, winc_version: &str) -> Result<Self, String> {
        let (root, _) = Json::parse_jsonc_detailed(text).map_err(|error| {
            t!(
                "config-plugin-syntax",
                reason = error.kind.text(),
                line = error.line,
                column = error.column
            )
        })?;
        Self::from_json(&root, winc_version)
    }

    /// 按 `winc_version` 解析已读成 JSON 的清单，错误与 [`Plugin::parse`] 相同。
    fn from_json(root: &Json, winc_version: &str) -> Result<Self, String> {
        let invalid = |field| t!("config-plugin-invalid", field = field);
        let field = |name| text_field(root, name).ok_or_else(|| invalid(name));
        let id =
            field("id").and_then(|id| valid_id(&id).then_some(id).ok_or_else(|| invalid("id")))?;
        let name = field("name")?;
        let version = field("version")?;
        if !valid_version(&version) {
            return Err(invalid("version"));
        }
        let winc = field("winc")?;
        let compatible = in_range(winc_version, &winc).ok_or_else(|| invalid("winc"))?;
        let platforms =
            Platforms::read(root, Platforms::ALL).ok_or_else(|| invalid("platforms"))?;
        let description = match root.get("description") {
            Some(value) => run::text(value).ok_or_else(|| invalid("description"))?,
            None => String::new(),
        };
        let mut permissions = Vec::new();
        if let Some(value) = root.get("permissions") {
            for item in value.as_array().ok_or_else(|| invalid("permissions"))? {
                let permission = Permission::from_json(item).ok_or_else(|| {
                    t!(
                        "config-plugin-unknown-permission",
                        permission = item.compact()
                    )
                })?;
                permissions.push(permission);
            }
        }
        permissions.sort_unstable();
        permissions.dedup();
        let mut plugin = Self {
            id,
            name,
            version,
            winc,
            description,
            permissions,
            compatible,
            platforms,
            themes: Vec::new(),
            languages: Vec::new(),
            definitions: Vec::new(),
            grammar_fragments: Vec::new(),
            settings: Vec::new(),
            inputs: Vec::new(),
            language_servers: Vec::new(),
            formatters: Vec::new(),
            fixers: Vec::new(),
            snippets: Vec::new(),
            keybindings: Vec::new(),
            commands: Vec::new(),
            menus: Vec::new(),
            buttons: Vec::new(),
            dialogs: Vec::new(),
            problems: Vec::new(),
        };
        if let Some(contributes) = root.get("contributes") {
            if let Some(fields) = contributes.as_object() {
                for field in fields.keys() {
                    if !keys::CONTRIBUTION_FIELDS.contains(&field.as_str()) {
                        plugin.problems.push(invalid(field));
                    }
                }
                plugin.themes = items(contributes, "themes", &mut plugin.problems, |item| {
                    Some(relative_path(item.as_str()?)?.to_path_buf())
                });
                plugin.grammar_fragments = items(
                    contributes,
                    "grammarFragments",
                    &mut plugin.problems,
                    |item| Some(relative_path(item.as_str()?)?.to_path_buf()),
                );
                for entry in items(
                    contributes,
                    "languages",
                    &mut plugin.problems,
                    languages::parse,
                ) {
                    match entry {
                        languages::Entry::Files(files) => plugin.languages.push(files),
                        languages::Entry::Definition(definition) => {
                            plugin.definitions.push(*definition)
                        }
                    }
                }
                let mut setting_keys = std::collections::BTreeSet::new();
                plugin.settings = items(contributes, "settings", &mut plugin.problems, |item| {
                    let setting = Setting::parse(item)?;
                    setting_keys.insert(setting.key.clone()).then_some(setting)
                });
                if let Some(value) = contributes.get("inputs") {
                    if let Some(entries) = value.as_array() {
                        let mut input_keys = std::collections::BTreeSet::new();
                        for (index, item) in entries.iter().enumerate() {
                            if plugin.inputs.len() >= MAX_INPUTS {
                                plugin.problems.push(t!(
                                    "config-plugin-input-limit",
                                    field = "inputs",
                                    index = index + 1,
                                    limit = MAX_INPUTS
                                ));
                                continue;
                            }
                            let parsed = Input::parse(item, &plugin.settings).filter(|input| {
                                !setting_keys.contains(&input.key)
                                    && input_keys.insert(input.key.clone())
                            });
                            if let Some(input) = parsed {
                                plugin.inputs.push(input);
                            } else {
                                let problem = inputs::candidate_problem(item, "inputs", index + 1);
                                plugin.problems.push(problem.unwrap_or_else(|| {
                                    t!(
                                        "config-plugin-invalid-entry",
                                        field = "inputs",
                                        index = index + 1
                                    )
                                }));
                            }
                        }
                    } else {
                        plugin.problems.push(invalid("inputs"));
                    }
                }
                let tool = |item: &Json| tool(item, platforms);
                plugin.language_servers =
                    items(contributes, "languageServers", &mut plugin.problems, tool);
                plugin.formatters = items(contributes, "formatters", &mut plugin.problems, tool);
                plugin.fixers = items(contributes, "fixers", &mut plugin.problems, tool);
                plugin.snippets = items(
                    contributes,
                    "snippets",
                    &mut plugin.problems,
                    SnippetFile::parse,
                );
                plugin.keybindings =
                    items(contributes, "keybindings", &mut plugin.problems, |item| {
                        Keybinding::parse(item, platforms)
                    });
                plugin.commands = command::parse_all(contributes, platforms, &mut plugin.problems);
                plugin.menus = items(contributes, "menus", &mut plugin.problems, Menu::parse);
                plugin.buttons = items(contributes, "buttons", &mut plugin.problems, Button::parse);
                plugin.dialogs = dialogs::parse_all(
                    contributes,
                    &plugin.settings,
                    &plugin.inputs,
                    platforms,
                    &mut plugin.problems,
                );
                plugin.validate_secret_references();
                plugin.validate_when_settings();
                plugin.validate_programs();
            } else {
                plugin.problems.push(invalid("contributes"));
            }
        }
        Ok(plugin)
    }

    /// 返回快捷键、菜单、按钮、命令、保存时运行与对话框行的全部显示条件。
    pub fn conditions(&self) -> impl Iterator<Item = &When> {
        let keys = self.keybindings.iter().map(|binding| &binding.when);
        let menus = self.menus.iter().map(|menu| &menu.when);
        let buttons = self.buttons.iter().map(|button| &button.when);
        let commands = self
            .commands
            .iter()
            .flat_map(|command| std::iter::once(&command.when).chain(command.run_on_save.as_ref()));
        let rows =
            (self.dialogs.iter()).flat_map(|dialog| dialog.fields.iter().map(DialogField::when));
        keys.chain(menus).chain(buttons).chain(commands).chain(rows)
    }

    /// 按界面语言 `locale` 和翻译表集合解析清单中的全部可本地化字段。
    ///
    /// 找不到的引用键保留原文字，并按每个缺失键向问题列表报告一次。
    pub fn apply_locales(&mut self, locales: &LocaleTables, locale: winc_i18n::Locale) {
        locales::apply(self, locales, locale);
    }
}

impl Plugin {
    /// 机密设置与机密输入只能出现在命令的 `env` 值中，其他位置的引用使条目无效。
    fn validate_secret_references(&mut self) {
        let settings = &self.settings;
        let inputs = &self.inputs;
        let secret = |text: &str| {
            references(text).any(|(_, reference)| match reference {
                Some(Reference::Setting(key)) => settings
                    .iter()
                    .any(|setting| setting.key == key && setting.is_secret()),
                Some(Reference::Input(key)) => inputs
                    .iter()
                    .any(|input| input.key == key && input.is_secret()),
                _ => false,
            })
        };
        let problems = &mut self.problems;
        for (field, tools) in [
            ("languageServers", &mut self.language_servers),
            ("formatters", &mut self.formatters),
            ("fixers", &mut self.fixers),
        ] {
            tools.retain(|tool| {
                let keep = !secret(&tool.command);
                if !keep {
                    problems.push(t!(
                        "config-plugin-secret-reference",
                        field = field,
                        command = tool.command.as_str()
                    ));
                }
                keep
            });
        }
        self.commands.retain(|command| {
            let output_path = match &command.output {
                CommandOutput::Open { path } => Some(path.as_str()),
                _ => None,
            };
            let field = if secret(&command.run.command) {
                "command"
            } else if command.run.args.iter().any(|arg| secret(arg)) {
                "args"
            } else if command.run.cwd.as_deref().is_some_and(secret) {
                "cwd"
            } else if output_path.is_some_and(secret) {
                "output"
            } else {
                return true;
            };
            problems.push(t!(
                "config-plugin-secret-reference",
                field = field,
                command = command.id.as_str()
            ));
            false
        });
    }

    fn validate_when_settings(&mut self) {
        let settings = &self.settings;
        let problems = &mut self.problems;
        let mut check = |field: &str, entry: &str, when: &When| {
            let valid = when.settings_valid(settings);
            if !valid {
                problems.push(t!(
                    "config-plugin-when-setting",
                    field = field,
                    entry = entry
                ));
            }
            valid
        };
        self.menus
            .retain(|menu| check("menus", menu.target.id(), &menu.when));
        self.buttons
            .retain(|button| check("buttons", button.target.id(), &button.when));
        self.keybindings
            .retain(|binding| check("keybindings", &binding.key, &binding.when));
        self.commands.retain(|command| {
            check("commands", &command.id, &command.when)
                && command
                    .run_on_save
                    .as_ref()
                    .is_none_or(|when| check("commands", &command.id, when))
        });
    }

    fn validate_programs(&mut self) {
        let keep = |field: &str,
                    line: &str,
                    extra: &[&str],
                    shell: bool,
                    platforms: Platforms,
                    problems: &mut Vec<String>| {
            for reference in std::iter::once(line)
                .chain(extra.iter().copied())
                .flat_map(references)
                .filter_map(|(_, reference)| reference)
            {
                let invalid = match reference {
                    Reference::Setting(key) => {
                        if !self.settings.iter().any(|setting| setting.key == key) {
                            problems.push(t!(
                                "config-plugin-unknown-setting",
                                field = field,
                                key = key
                            ));
                            return false;
                        }
                        continue;
                    }
                    Reference::Input(key) if shell => {
                        if !self.inputs.iter().any(|input| input.key == key) {
                            problems.push(t!(
                                "config-plugin-unknown-input",
                                field = field,
                                key = key
                            ));
                            return false;
                        }
                        continue;
                    }
                    Reference::Input(key) => {
                        let name = format!("input:{key}");
                        problems.push(t!(
                            "config-plugin-unknown-variable",
                            field = field,
                            name = name.as_str()
                        ));
                        return false;
                    }
                    Reference::Context(_) if shell => continue,
                    Reference::Context(variable) => variables::variable_name(variable),
                    Reference::Unknown(name) => name,
                };
                problems.push(t!(
                    "config-plugin-unknown-variable",
                    field = field,
                    name = invalid
                ));
                return false;
            }
            let permit = if shell { permits } else { permits_tool };
            if !platforms
                .iter()
                .all(|platform| permit(&self.permissions, line, platform == Platform::Windows))
            {
                problems.push(t!(
                    "config-plugin-uncovered-command",
                    field = field,
                    command = line
                ));
                return false;
            }
            true
        };
        for (field, tools) in [
            ("languageServers", &mut self.language_servers),
            ("formatters", &mut self.formatters),
            ("fixers", &mut self.fixers),
        ] {
            tools.retain(|tool| {
                keep(
                    field,
                    &tool.command,
                    &[],
                    false,
                    tool.platforms,
                    &mut self.problems,
                )
            });
        }
        self.commands.retain(|item| {
            let extra: Vec<_> = item.fields().skip(1).collect();
            keep(
                "commands",
                &item.run.command,
                &extra,
                true,
                item.platforms,
                &mut self.problems,
            )
        });
    }
}

/// 校验插件标识：小写字母、数字、`.`、`-` 与 `_`，不以点号结尾，也不是 Windows 保留名。
///
/// 插件标识也是安装目录的名称，因此须符合相对路径的规则。
pub fn valid_id(id: &str) -> bool {
    valid_language_id(id) && relative_path(id).is_some()
}

/// 校验命令与对话框的标识：非空，只含小写字母、数字、`-` 与 `_`。
///
/// 完整标识由插件标识、点号和该标识组成，不含点号保证完整标识只有一种拆分方式。
pub fn valid_local_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b))
}

/// 校验语言标识：非空，只含小写字母、数字、`.`、`-` 与 `_`，不以点号结尾。
pub(crate) fn valid_language_id(id: &str) -> bool {
    !id.is_empty()
        && !id.ends_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-_".contains(&b))
}

/// 校验可在各平台使用的相对路径。
pub fn relative_path(text: &str) -> Option<&Path> {
    let valid = text.split('/').all(|part| {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part
                .chars()
                .any(|c| c.is_control() || r#"\:<>"|?*"#.contains(c))
            && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            && !["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix).is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
            })
    });
    valid.then(|| Path::new(text))
}

fn valid_version(version: &str) -> bool {
    let identifier = |part: &str| {
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    let number = |part: &str| {
        !part.is_empty()
            && (part.len() == 1 || !part.starts_with('0'))
            && part.bytes().all(|b| b.is_ascii_digit())
            && part.parse::<u64>().is_ok()
    };
    let (value, build) = version
        .split_once('+')
        .map_or((version, None), |(a, b)| (a, Some(b)));
    let (core, pre) = value
        .split_once('-')
        .map_or((value, None), |(a, b)| (a, Some(b)));
    core.split('.').count() == 3
        && core.split('.').all(number)
        && build.is_none_or(|build| build.split('.').all(identifier))
        && pre.is_none_or(|pre| {
            pre.split('.').all(|part| {
                identifier(part)
                    && (!part.bytes().all(|b| b.is_ascii_digit())
                        || part.len() == 1
                        || !part.starts_with('0'))
            })
        })
}

fn in_range(version: &str, range: &str) -> Option<bool> {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let mut compatible = true;
    for part in range.split(',') {
        let part = part.trim();
        let (op, bound) = [">=", "<=", ">", "<", "="]
            .into_iter()
            .find_map(|op| part.strip_prefix(op).map(|bound| (op, bound.trim())))
            .unwrap_or(("=", part));
        if !valid_version(bound) {
            return None;
        }
        let order = compare_versions(version, bound);
        compatible &= match op {
            ">=" => order != Less,
            "<=" => order != Greater,
            ">" => order == Greater,
            "<" => order == Less,
            _ => order == Equal,
        };
    }
    Some(compatible)
}

fn items<T>(
    root: &Json,
    field: &str,
    problems: &mut Vec<String>,
    mut parse: impl FnMut(&Json) -> Option<T>,
) -> Vec<T> {
    let Some(value) = root.get(field) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        problems.push(t!("config-plugin-invalid", field = field));
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            parse(item).or_else(|| {
                problems.push(t!(
                    "config-plugin-invalid-entry",
                    field = field,
                    index = index + 1
                ));
                None
            })
        })
        .collect()
}

fn strings(item: &Json, field: &str) -> Option<Vec<String>> {
    match item.get(field) {
        Some(value) => value.as_array()?.iter().map(run::text).collect(),
        None => Some(Vec::new()),
    }
}

fn text_field(item: &Json, field: &str) -> Option<String> {
    run::text(item.get(field)?).filter(|text| !text.trim().is_empty())
}

fn language(item: &Json) -> Option<String> {
    text_field(item, "language").filter(|id| valid_language_id(id))
}

fn file_types(item: &Json, language: String) -> Option<FileTypes> {
    let extensions = strings(item, "extensions")?;
    let file_names = strings(item, "fileNames")?;
    let name = |name: &String| !name.contains('/') && relative_path(name).is_some();
    if !extensions.iter().all(|ext| valid_extension(ext)) || !file_names.iter().all(name) {
        return None;
    }
    let editor = match item.get("editor") {
        Some(value) => EditorDefaults::parse(value)?,
        None => EditorDefaults::default(),
    };
    Some(FileTypes {
        language,
        extensions,
        file_names,
        editor,
    })
}

/// 扩展名不含点号与路径分隔符，没有 Windows 文件名中不允许的字符，也不以空格结尾。
pub(crate) fn valid_extension(ext: &str) -> bool {
    !ext.is_empty()
        && !ext.ends_with(' ')
        && !ext
            .chars()
            .any(|c| c.is_control() || r#"./\:<>"|?*"#.contains(c))
}

fn tool(item: &Json, default: Platforms) -> Option<Tool> {
    Some(Tool {
        language: language(item)?,
        command: text_field(item, "command")?,
        platforms: Platforms::read(item, default)?,
    })
}

#[cfg(test)]
mod tests;
