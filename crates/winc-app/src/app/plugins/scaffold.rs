//! 新建插件：对话框中的标识、名称和位置，生成插件目录，再登记为开发插件并打开清单。
//!
//! 生成的插件含一条在终端中回显当前文件名的示例命令，清单只申请该命令所需的权限，名称和
//! 命令标题写在 `locales/en-US.json` 中，清单以 `%键%` 引用。

use winc_config::Json;
use winc_config::files::canonicalize;
use winc_config::plugin::authoring::{MANIFEST_FILE, SCHEMA_URL};

use super::install::{PluginOperation, io_problem};
use super::*;
use crate::app::git::clone::home_dir;
use crate::app::git::form::{FormDialog, FormKind, FormPlan};
use crate::layout::DialogPart;

/// 生成的语言文件相对插件目录的路径。
const LOCALE_FILE: &str = "locales/en-US.json";

impl App {
    /// 打开新建插件对话框：标识、名称和位置三行，键盘焦点在标识上。
    pub(in crate::app) fn open_new_plugin_dialog(&mut self) {
        if !self.plugins_enabled() || self.overlays.form_dialog.is_some() {
            return;
        }
        self.show_form_dialog(
            FormKind::NewPlugin,
            TextField::default(),
            DialogPart::Branch,
        );
        if let Some(dialog) = &mut self.overlays.form_dialog {
            dialog.second = TextField::default();
        }
    }

    /// 按对话框当前填写的内容，说明新建的结果。
    ///
    /// 位置默认是主目录。标识有效时 [`FormPlan::dir`] 是新插件目录 `<位置>/<标识>`，否则是位置。
    pub(in crate::app) fn new_plugin_plan(&self, dialog: &FormDialog) -> FormPlan {
        let id = dialog.name.text().trim();
        let valid = winc_config::plugin::valid_id(id);
        let parent = dialog.folder.clone().or_else(home_dir);
        let named = !dialog.second.text().trim().is_empty();
        let problem = !id.is_empty() && !valid;
        FormPlan {
            problem: problem.then(|| t!("settings-plugin-new-invalid-id").to_owned()),
            problem_in: None,
            confirm: t!("settings-plugin-new-create"),
            enabled: valid && named && parent.is_some(),
            base: String::new(),
            base_enabled: false,
            dir: parent.map(|parent| if valid { parent.join(id) } else { parent }),
        }
    }

    /// 按「创建」：在后台生成插件目录，结果由 [`App::new_plugin_created`] 处理。
    pub(in crate::app) fn submit_new_plugin(&mut self) {
        let Some(dialog) = &self.overlays.form_dialog else {
            return;
        };
        if !self.plugins_enabled() {
            return;
        }
        let Some(folder) = self.new_plugin_plan(dialog).dir else {
            return;
        };
        let id = dialog.name.text().trim().to_owned();
        let name = dialog.second.text().trim().to_owned();
        if let Some(dialog) = &mut self.overlays.form_dialog {
            // git 操作的编号从 1 开始，0 只表示正在生成插件目录。
            dialog.running = Some(0);
            dialog.error = None;
        }
        self.request_redraw();
        self.run_plugin_operation(move || {
            Ok(PluginOperation::Created(create(&folder, &id, &name)))
        });
    }

    /// 处理生成插件目录的结果。
    ///
    /// 成功时关闭对话框，把目录登记为开发插件并打开其中的清单。失败时原因写在对话框按钮左侧，
    /// 对话框已关闭时改为通知。
    pub(super) fn new_plugin_created(&mut self, result: Result<PathBuf, String>) {
        let waiting = (self.overlays.form_dialog.as_ref())
            .is_some_and(|d| d.running.is_some() && matches!(d.kind, FormKind::NewPlugin));
        match result {
            Ok(folder) => {
                if waiting {
                    self.close_form_dialog();
                }
                self.register_plugin_folder(folder.clone());
                self.open_path(&folder.join(MANIFEST_FILE));
            }
            Err(error) if waiting => {
                if let Some(dialog) = &mut self.overlays.form_dialog {
                    dialog.running = None;
                    dialog.error = Some(error);
                    dialog.focus = DialogPart::Branch;
                }
                self.request_redraw();
            }
            Err(error) => self.notify(NoticeKind::Error, error),
        }
    }
}

/// 在 `folder` 中生成标识为 `id`、名称为 `name` 的插件，返回规范化后的目录。
///
/// `folder` 已存在且不为空、或不是目录时拒绝，不写入任何文件。写入中途失败时删除已写入的内容，
/// 修正问题后可以重试。
fn create(folder: &Path, id: &str, name: &str) -> Result<PathBuf, String> {
    let occupied = || {
        t!(
            "settings-plugin-new-occupied",
            path = folder.display().to_string()
        )
    };
    // 读不了目录时，路径上的文件或指向不存在之处的链接也算占用。
    match fs::read_dir(folder).map(|mut entries| entries.next().is_some()) {
        Ok(false) => {}
        Ok(true) => return Err(occupied()),
        Err(_) if fs::symlink_metadata(folder).is_ok_and(|m| !m.is_dir()) => {
            return Err(occupied());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_problem(error)),
    }
    let existed = fs::symlink_metadata(folder).is_ok();
    let written = (|| {
        fs::create_dir_all(folder.join("locales"))?;
        fs::create_new(folder.join(MANIFEST_FILE), manifest(id).as_bytes())?;
        fs::create_new(folder.join(LOCALE_FILE), locale(name).as_bytes())
    })();
    if let Err(error) = written {
        // 目录原本为空，其中的内容都是这次写入的。
        if existed {
            let _ = fs::remove_file(folder.join(MANIFEST_FILE));
            let _ = fs::remove_all(folder.join("locales"));
        } else {
            let _ = fs::remove_all(folder);
        }
        return Err(io_problem(error));
    }
    Ok(canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf()))
}

/// 新插件的清单。`id` 已通过 [`winc_config::plugin::valid_id`]，无需转义。
fn manifest(id: &str) -> String {
    let version = winc_version::VERSION;
    format!(
        r#"{{
  "$schema": "{SCHEMA_URL}",
  "id": "{id}",
  "name": "%plugin.name%",
  "version": "0.1.0",
  "winc": ">={version}",
  "permissions": [{{ "kind": "process", "command": "echo" }}],
  "contributes": {{
    "commands": [
      {{
        "id": "echo-file-name",
        "title": "%command.echo-file-name%",
        "command": "echo",
        "args": ["${{file:name}}"],
        "in": "terminal"
      }}
    ]
  }}
}}
"#
    )
}

/// 新插件的英文语言文件：插件名称和示例命令的标题。
fn locale(name: &str) -> String {
    let name = Json::String(name.to_owned()).compact();
    format!(
        r#"{{
  "plugin.name": {name},
  "command.echo-file-name": "Echo File Name"
}}
"#
    )
}
