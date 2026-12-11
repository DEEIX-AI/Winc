//! 项目的运行配置：`root` 下的 `.winc/run.json`，由用户编辑，可以随仓库共享。
//!
//! 文件内容来自项目仓库，不可信：这里只负责解析和校验，运行前是否询问用户由调用方决定（见
//! [`RunConfig::approval`]）。

use std::path::{Path, PathBuf};

use winc_i18n::t;

use crate::json::Json;

mod detect;

use detect::detect_commands;
pub use detect::python_tool;

/// 一个运行配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunConfig {
    /// 名字，在同一个文件中唯一。
    pub name: String,
    /// 交给 shell 执行的命令行。
    pub command: String,
    /// 追加在命令行之后的参数，每项按原样传给程序。
    pub args: Vec<String>,
    /// 工作目录，相对路径相对于打开的目录；`None` 表示打开的目录。
    pub cwd: Option<String>,
    /// 额外的环境变量，每项是（键，值），按键排序。
    pub env: Vec<(String, String)>,
}

impl RunConfig {
    /// 返回运行内容的原文：用户同意运行后记下，命令、参数、目录或环境变量改变时重新询问。
    ///
    /// 名字不在其中。各部分前面记有种类和个数，每项前面记有长度：内容在相邻的项、参数与环境
    /// 变量之间移动时原文不同。
    pub fn approval(&self) -> String {
        let mut text = String::new();
        let mut add = |item: &str| {
            text.push_str(&item.len().to_string());
            text.push(':');
            text.push_str(item);
        };
        add(&self.command);
        add(self.cwd.as_deref().unwrap_or_default());
        add(&format!("args {}", self.args.len()));
        self.args.iter().for_each(|arg| add(arg));
        add(&format!("env {}", self.env.len()));
        for (key, value) in &self.env {
            add(key);
            add(value);
        }
        text
    }
}

/// 返回运行配置文件的路径。
pub fn run_configs_path(root: &Path) -> PathBuf {
    root.join(".winc").join("run.json")
}

/// 读取 `root` 的运行配置，返回可用的配置和遇到的问题。
///
/// 文件不存在时两者都为空。单项无效时跳过该项，其余仍可使用。`root` 可以在远端主机上，这时读取
/// 那台主机上的文件，要等待网络。
pub fn load_run_configs(root: &Path) -> (Vec<RunConfig>, Vec<String>) {
    match winc_backend::fs::read_to_string(run_configs_path(root)) {
        Ok(text) => parse(&text),
        Err(e) if winc_backend::fs::is_absent(&e) => (Vec::new(), Vec::new()),
        Err(e) => {
            let problem = t!("config-run-read-failed", error = e.to_string());
            (Vec::new(), vec![problem])
        }
    }
}

/// `path` 变化时是否要重新识别项目的命令：它是项目根目录 `root` 下的标记文件。只比较路径，不
/// 访问文件。
pub fn affects_detected_configs(root: &Path, path: &Path) -> bool {
    detect::is_marker(root, path)
}

/// 返回从项目文件识别出的配置：没有配置文件时直接提供，不往项目里写文件。`root` 在远端主机上时
/// 读取那台主机上的项目文件，要等待网络。
pub fn detected_run_configs(root: &Path) -> Vec<RunConfig> {
    let commands = detect_commands(root).into_iter();
    commands
        .map(|(name, command)| RunConfig {
            name,
            command,
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
        })
        .collect()
}

/// 配置文件不存在时新建，内容按项目类型生成；已存在时不改动。返回是否新建了文件。
///
/// `root` 在远端主机上时在那台主机上新建，要等待网络：文件由那台主机以不覆盖的方式创建，期间
/// 有别处建好同名文件时同样不改动。
///
/// # Errors
///
/// 无法创建目录或写入文件时返回对应的 `std::io::Error`。`root` 在远端主机上时还有连接的错误。
pub fn create_run_configs(root: &Path) -> std::io::Result<bool> {
    let path = run_configs_path(root);
    if winc_backend::fs::exists(&path) {
        return Ok(false);
    }
    if winc_backend::is_remote(root) {
        if let Some(dir) = path.parent() {
            winc_backend::fs::create_dir_all(dir)?;
        }
        return match winc_backend::fs::create_new(&path, template(root).as_bytes()) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::files::write_atomic(&path, &template(root))?;
    Ok(true)
}

/// 返回新建配置文件的内容，每项都写明全部字段，便于修改。
///
/// 认出项目类型时列出常用命令，否则是一个各 shell 都能运行的示例，不冒充项目的命令。
fn template(root: &Path) -> String {
    let string = |text: &str| Json::String(text.to_owned()).compact();
    let note = t!("config-run-template-note");
    let mut commands = detect_commands(root);
    if commands.is_empty() {
        commands.push(("example".to_owned(), "echo \"Hello from Winc\"".to_owned()));
    }
    let items = commands.iter().map(|(name, command)| {
        let (name, command) = (string(name), string(command));
        [
            format!("    {{\n      \"name\": {name},\n"),
            format!("      \"command\": {command},\n"),
            "      \"args\": [],\n      \"cwd\": \".\",\n".to_owned(),
            "      \"env\": {}\n    }".to_owned(),
        ]
        .concat()
    });
    let items = items.collect::<Vec<_>>().join(",\n");
    format!("{{\n  // {note}\n  \"configurations\": [\n{items}\n  ]\n}}\n")
}

fn parse(text: &str) -> (Vec<RunConfig>, Vec<String>) {
    let root = Json::parse_jsonc(text);
    let Some(object) = root.as_ref().and_then(|(root, _)| root.as_object()) else {
        return (Vec::new(), vec![t!("config-run-invalid-json").to_owned()]);
    };
    let mut problems = Vec::new();
    let mut configs: Vec<RunConfig> = Vec::new();
    for (key, value) in object {
        if key != "configurations" {
            problems.push(t!("config-run-unsupported-key", key = key.as_str()));
            continue;
        }
        let Some(items) = value.as_array() else {
            problems.push(t!("config-run-invalid-json").to_owned());
            continue;
        };
        for (index, item) in items.iter().enumerate() {
            match config(item, &mut problems) {
                None => problems.push(t!("config-run-invalid-entry", index = index + 1)),
                Some(config) if configs.iter().any(|c| c.name == config.name) => {
                    problems.push(t!("config-run-duplicate-name", name = config.name.as_str()));
                }
                Some(config) => configs.push(config),
            }
        }
    }
    (configs, problems)
}

/// 解析一项配置；缺少名字或命令、字段类型不对时返回 `None`。
fn config(item: &Json, problems: &mut Vec<String>) -> Option<RunConfig> {
    let name = text(item.get("name")?).filter(|s| !s.trim().is_empty())?;
    parse_fields(item, name, false, problems)
}

pub(crate) fn parse_fields(
    item: &Json,
    name: String,
    plugin: bool,
    problems: &mut Vec<String>,
) -> Option<RunConfig> {
    let object = item.as_object()?;
    let mut config = RunConfig {
        name,
        command: text(object.get("command")?).filter(|s| !s.trim().is_empty())?,
        args: Vec::new(),
        cwd: None,
        env: Vec::new(),
    };
    for (key, value) in object {
        match key.as_str() {
            "name" | "command" => {}
            "id" | "title" | "in" | "platforms" | "stdin" | "output" | "save"
            | "problemPattern" | "runOnSave"
                if plugin => {}
            "cwd" if plugin && *value == Json::Null => {}
            "args" => {
                let args = value.as_array()?.iter().map(text);
                config.args = args.collect::<Option<_>>()?;
            }
            "cwd" => config.cwd = Some(text(value)?),
            "env" => {
                for (name, value) in value.as_object()? {
                    if name.is_empty() || name.contains(['=', '\0']) {
                        return None;
                    }
                    config.env.push((name.clone(), text(value)?));
                }
            }
            _ => problems.push(t!("config-run-unsupported-key", key = key.as_str())),
        }
    }
    Some(config)
}

/// 返回字符串的内容；不是字符串或含 NUL（无法传给操作系统）时返回 `None`。
pub(crate) fn text(value: &Json) -> Option<String> {
    value
        .as_str()
        .filter(|s| !s.contains('\0'))
        .map(str::to_owned)
}

mod command;
pub use command::split_tool_command;

#[cfg(test)]
mod tests;
