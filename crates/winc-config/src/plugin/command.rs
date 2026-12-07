//! 解析插件进程命令及其执行选项。

use winc_i18n::t;

use crate::{Json, RunConfig, run};

use super::keys::{COMMAND_LOCATIONS, COMMAND_SAVE, COMMAND_STDIN, OUTPUT_FIELDS, OUTPUT_TARGETS};
use super::{
    ContextVariable, Platforms, ProblemPattern, Reference, When, references, relative_path,
    substitute, text_field, valid_language_id, valid_local_id,
};

/// 命令 `confirm` 文字的字符数上限，按翻译前后的文字分别检查。
pub const MAX_CONFIRM_CHARS: usize = 500;

/// 插件提供的程序命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// 插件内的命令标识。
    pub id: String,
    /// 运行配置，名称用于显示。
    pub run: RunConfig,
    /// 是否优先在终端里运行。
    pub terminal: bool,
    /// 命令可运行的系统。
    pub platforms: Platforms,
    /// 标准输入的来源。
    pub stdin: CommandStdin,
    /// 标准输出的去向。
    pub output: CommandOutput,
    /// 启动进程前的保存范围。
    pub save: CommandSave,
    /// 从进程输出中提取问题位置的模式。
    pub problem_patterns: Vec<ProblemPattern>,
    /// 文档保存后运行命令的条件，未声明时不自动运行。
    pub run_on_save: Option<When>,
    /// 命令可用的条件，不成立时命令不出现在命令面板中，快捷键也不起作用。
    pub when: When,
    /// 运行前请用户确认时显示的文字，未声明时直接运行。
    pub confirm: Option<String>,
}

/// 插件命令标准输入的来源。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum CommandStdin {
    /// 不发送文本。
    #[default]
    None,
    /// 当前文档的主选区。
    Selection,
    /// 当前文档的全部文本。
    Document,
}

/// 插件命令成功退出后标准输出的去向。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum CommandOutput {
    /// 显示通知。
    #[default]
    Notify,
    /// 替换主选区。
    ReplaceSelection,
    /// 在主光标处插入。
    Insert,
    /// 替换整个文档。
    ReplaceDocument,
    /// 新建未命名文档。
    NewDocument {
        /// 新文档的语言标识。
        language: Option<String>,
    },
    /// 写入剪贴板。
    Clipboard,
    /// 打开命令生成的文件。
    Open {
        /// 相对于基准目录的路径模板。
        path: String,
    },
}

/// 插件命令启动前保存的文档范围。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum CommandSave {
    /// 不保存文档。
    #[default]
    None,
    /// 保存当前有路径的文档。
    File,
    /// 保存所有有路径的文档。
    All,
}

enum ParseError {
    Entry,
    Field(&'static str),
    ConfirmLimit(String),
}

pub(super) fn parse_all(
    contributes: &Json,
    platforms: Platforms,
    problems: &mut Vec<String>,
) -> Vec<Command> {
    let Some(value) = contributes.get("commands") else {
        return Vec::new();
    };
    let Some(entries) = value.as_array() else {
        problems.push(t!("config-plugin-invalid", field = "commands"));
        return Vec::new();
    };
    entries
        .iter()
        .enumerate()
        .filter_map(|(index, item)| match Command::parse(item, platforms) {
            Ok(command) => {
                if command.confirm.is_some() && run_on_save(item).is_some() {
                    problems.push(t!(
                        "config-plugin-confirm-run-on-save",
                        field = "commands",
                        command = command.id.as_str()
                    ));
                }
                Some(command)
            }
            Err(error) => {
                let index = index + 1;
                problems.push(match error {
                    ParseError::Entry => t!(
                        "config-plugin-invalid-entry",
                        field = "commands",
                        index = index
                    ),
                    ParseError::Field(field) => t!(
                        "config-plugin-invalid-command-field",
                        field = field,
                        index = index
                    ),
                    ParseError::ConfirmLimit(id) => t!(
                        "config-plugin-confirm-limit",
                        field = "commands",
                        command = id.as_str(),
                        limit = MAX_CONFIRM_CHARS
                    ),
                });
                None
            }
        })
        .collect()
}

impl Command {
    /// 返回命令中可以引用变量的执行字段。
    pub fn fields(&self) -> impl Iterator<Item = &str> {
        let output_path = match &self.output {
            CommandOutput::Open { path } => Some(path.as_str()),
            _ => None,
        };
        std::iter::once(self.run.command.as_str())
            .chain(self.run.args.iter().map(String::as_str))
            .chain(self.run.cwd.as_deref())
            .chain(self.run.env.iter().map(|(_, value)| value.as_str()))
            .chain(output_path)
    }

    fn parse(item: &Json, default: Platforms) -> Result<Self, ParseError> {
        use ParseError::{Entry, Field};

        let id = text_field(item, "id")
            .filter(|id| valid_local_id(id))
            .ok_or(Entry)?;
        let title = text_field(item, "title").ok_or(Entry)?;
        let location = item
            .get("in")
            .and_then(Json::as_str)
            .filter(|value| COMMAND_LOCATIONS.contains(value));
        let terminal = match location {
            Some("terminal") => true,
            Some("background") => false,
            _ => return Err(Entry),
        };
        let run = run::parse_fields(item, title, true, &mut Vec::new()).ok_or(Entry)?;
        if run.cwd.as_deref().is_some_and(|cwd| !valid_cwd(cwd)) {
            return Err(Entry);
        }
        if run.cwd.as_deref().is_some_and(has_files_reference) {
            return Err(Field("cwd"));
        }
        if run.env.iter().any(|(_, text)| has_files_reference(text)) {
            return Err(Field("env"));
        }
        if run.args.iter().any(|arg| {
            !matches!(arg.as_str(), "${files:paths}" | "${files:names}") && has_files_reference(arg)
        }) {
            return Err(Field("args"));
        }
        // 终端中运行的命令只接受默认的 `stdin` 与 `output`。
        let stdin = match item.get("stdin") {
            None => CommandStdin::None,
            Some(value) => match value.as_str().filter(|v| COMMAND_STDIN.contains(v)) {
                Some("none") => CommandStdin::None,
                Some("selection") if !terminal => CommandStdin::Selection,
                Some("document") if !terminal => CommandStdin::Document,
                _ => return Err(Field("stdin")),
            },
        };
        let output = match item.get("output") {
            None => CommandOutput::Notify,
            Some(value) => match CommandOutput::parse(value).ok_or(Field("output"))? {
                CommandOutput::Notify => CommandOutput::Notify,
                _ if terminal => return Err(Field("output")),
                output => output,
            },
        };
        let save = match item.get("save") {
            None => CommandSave::None,
            Some(value) => match value.as_str().filter(|v| COMMAND_SAVE.contains(v)) {
                Some("none") => CommandSave::None,
                Some("file") => CommandSave::File,
                Some("all") => CommandSave::All,
                _ => return Err(Field("save")),
            },
        };
        let problem_patterns = item
            .get("problemPattern")
            .map_or_else(|| Some(Vec::new()), ProblemPattern::parse_list)
            .ok_or(Field("problemPattern"))?;
        let confirm = match item.get("confirm") {
            None => None,
            Some(_) => Some(text_field(item, "confirm").ok_or(Field("confirm"))?),
        };
        if confirm
            .as_deref()
            .is_some_and(|text| text.chars().count() > MAX_CONFIRM_CHARS)
        {
            return Err(ParseError::ConfirmLimit(id));
        }
        let mut command = Self {
            id,
            run,
            terminal,
            platforms: Platforms::read(item, default).ok_or(Entry)?,
            stdin,
            output,
            save,
            problem_patterns,
            run_on_save: None,
            when: When::parse(item).ok_or(Field("when"))?,
            confirm,
        };
        // 需要确认的命令不在保存后自动运行，`runOnSave` 由调用方报告后忽略。
        if command.confirm.is_none()
            && let Some(value) = run_on_save(item)
        {
            if terminal
                || command.output != CommandOutput::Notify
                || command.stdin == CommandStdin::Selection
                || command.fields().any(|text| {
                    references(text).any(|(_, reference)| {
                        matches!(
                            reference,
                            Some(
                                Reference::Input(_)
                                    | Reference::Context(ContextVariable::SelectionText)
                            )
                        )
                    })
                })
            {
                return Err(Field("runOnSave"));
            }
            let condition = if value.as_bool() == Some(true) {
                When::default()
            } else {
                When::parse_object(value).ok_or(Field("runOnSave"))?
            };
            command.run_on_save = Some(condition);
        }
        Ok(command)
    }
}

/// 返回 `runOnSave` 的值，没有写或写作 `false` 时返回 `None`。
fn run_on_save(item: &Json) -> Option<&Json> {
    item.get("runOnSave")
        .filter(|value| **value != Json::Bool(false))
}

impl CommandOutput {
    fn parse(value: &Json) -> Option<Self> {
        let target = value.as_str().or_else(|| value.get("to")?.as_str())?;
        if !OUTPUT_TARGETS.contains(&target) {
            return None;
        }
        if value.as_object().is_some_and(|object| {
            object.keys().any(|field| match field.as_str() {
                "path" => target != "open",
                "language" => target != "newDocument",
                field => !OUTPUT_FIELDS.contains(&field),
            })
        }) {
            return None;
        }
        Some(match target {
            "notify" => Self::Notify,
            "replaceSelection" => Self::ReplaceSelection,
            "insert" => Self::Insert,
            "replaceDocument" => Self::ReplaceDocument,
            "newDocument" => Self::NewDocument {
                language: match value.get("language") {
                    Some(_) => {
                        Some(text_field(value, "language").filter(|id| valid_language_id(id))?)
                    }
                    None => None,
                },
            },
            "clipboard" => Self::Clipboard,
            "open" => {
                let path = text_field(value, "path").filter(|path| !has_files_reference(path))?;
                relative_path(&substitute(&path, |_| Some("value".to_owned()))?)?;
                Self::Open { path }
            }
            _ => return None,
        })
    }
}

fn has_files_reference(text: &str) -> bool {
    references(text).any(|(_, reference)| {
        matches!(
            reference,
            Some(Reference::Context(
                ContextVariable::FilesPaths | ContextVariable::FilesNames
            ))
        )
    })
}

fn valid_cwd(cwd: &str) -> bool {
    let candidate = if let Some(tail) = cwd
        .strip_prefix("${file:dir}")
        .or_else(|| cwd.strip_prefix("${project:root}"))
    {
        if tail.is_empty() {
            return true;
        }
        let Some(tail) = tail.strip_prefix('/') else {
            return false;
        };
        tail
    } else {
        cwd
    };
    let replaced = substitute(candidate, |_| Some("value".to_owned()));
    replaced.is_some_and(|path| path == "." || relative_path(&path).is_some())
}
