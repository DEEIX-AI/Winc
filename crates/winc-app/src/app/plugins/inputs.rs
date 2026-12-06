//! 插件运行时输入对话框的状态、校验、交互与执行桥接。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use winc_backend::fs;
use winc_config::Json;
use winc_config::plugin::{self, ContextVariable, Input, InputType, Reference};
use winc_i18n::t;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::contributions::PluginCommand;
use super::interface::PluginTarget;
use super::*;
use crate::app::input::context_menu::{MenuTarget, menu_below};
use crate::app::workspace::files::Pick;
use crate::layout::{PluginInputLayout, PluginInputPart, PluginInputRowSpec};

pub(crate) mod paths;

/// 已校验的单个输入结果，包含保存值和命令替换值。
#[derive(Debug, Clone)]
pub(in crate::app) struct ResolvedInput {
    /// 写入状态文件的原始值，路径字段保持用户输入形式。
    pub(in crate::app) json: Json,
    /// 代入命令行的最终文字，路径字段为目标主机上的绝对路径。
    pub(in crate::app) substituted: String,
    /// 文件夹字段解析出的后端访问路径，供 `cwd` 作为起点使用。
    pub(in crate::app) folder: Option<PathBuf>,
}

/// 独立保存的命令触发目标，在对话框打开期间保留右键点击的对象。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OwnedPluginTarget {
    /// 当前活动文档。
    Active,
    /// 文件树中的文件。
    File(PathBuf),
    /// 文件树中的目录。
    Folder(PathBuf),
    /// 标签栏中的文档标签。
    Tab(DocumentId),
}

impl OwnedPluginTarget {
    pub(in crate::app) fn from_target(target: PluginTarget<'_>) -> Self {
        match target {
            PluginTarget::Active => Self::Active,
            PluginTarget::File(path) => Self::File(path.to_path_buf()),
            PluginTarget::Folder(path) => Self::Folder(path.to_path_buf()),
            PluginTarget::Tab(id) => Self::Tab(id),
        }
    }

    pub(in crate::app) fn as_target(&self) -> PluginTarget<'_> {
        match self {
            Self::Active => PluginTarget::Active,
            Self::File(path) => PluginTarget::File(path),
            Self::Folder(path) => PluginTarget::Folder(path),
            Self::Tab(id) => PluginTarget::Tab(*id),
        }
    }
}

/// 插件输入对话框的工作模式。
#[derive(Debug, Clone)]
pub(crate) enum PluginInputMode {
    /// 运行插件命令。
    Run {
        /// 将要执行的命令。
        command: Box<PluginCommand>,
        /// 触发命令时的目标对象。
        target: OwnedPluginTarget,
    },
    /// 仅编辑并保存当前项目的记住值。
    Save,
    /// 插件声明的模态对话框。
    Dialog(Box<super::dialogs::PluginDialogState>),
}

/// 对话框中一行的来源与用途。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PluginFieldKind {
    /// 运行时输入字段。
    Input,
    /// 全局插件设置项。
    Setting,
    /// 执行命令的按钮行。
    Button {
        /// 按钮上的文字。
        label: String,
        /// 解析后的命令目标。
        target: super::dialogs::DialogCommandTarget,
    },
}

/// 对话框中单个输入字段的编辑状态。
pub(crate) struct PluginInputField {
    /// 该行的来源与控件类型。
    pub(crate) kind: PluginFieldKind,
    /// 清单中的字段声明。
    pub(crate) spec: Input,
    /// 文本、数值与路径类型的单行输入框。
    pub(crate) text: TextField,
    /// 布尔类型的勾选状态。
    pub(crate) checked: bool,
    /// 选项类型的当前取值。
    pub(crate) choice: String,
    /// 当前取值是否通过校验。
    pub(crate) valid: bool,
    /// 最近一次校验失败的原因。
    pub(crate) error: Option<String>,
    /// 是否向用户显示校验错误。
    pub(crate) show_error: bool,
    /// 是否显示路径浏览按钮。
    pub(crate) browse: bool,
    /// 未记住值时字段的初始值，与之相同的值提交时不记住。
    pub(crate) default: Option<Json>,
}

impl PluginInputField {
    /// 用来源、声明与取值构建字段，取值为空时文本、开关与选项保持空白。
    pub(crate) fn new(
        kind: PluginFieldKind,
        spec: Input,
        value: Option<&Json>,
        default: Option<Json>,
        browse: bool,
    ) -> Self {
        let mut field = Self {
            kind,
            spec,
            text: TextField::default(),
            checked: false,
            choice: String::new(),
            valid: true,
            error: None,
            show_error: false,
            browse,
            default,
        };
        field.set_value(value.unwrap_or(&Json::Null));
        field
    }

    /// 把 JSON 值写入与字段类型对应的控件，类型不符时写入空白值。
    pub(super) fn set_value(&mut self, value: &Json) {
        match self.spec.kind {
            InputType::Boolean => self.checked = value.as_bool().unwrap_or(false),
            InputType::Choice => self.choice = value.as_str().unwrap_or_default().to_owned(),
            InputType::Number => {
                let shown = value.as_number().map(|n| n.to_string()).unwrap_or_default();
                self.text.set_text(&shown);
                self.text.set_caret(shown.len(), false);
            }
            InputType::Text | InputType::File | InputType::Folder | InputType::SaveFile => {
                let shown = value.as_str().unwrap_or_default();
                self.text.set_text(shown);
                self.text.set_caret(shown.len(), false);
            }
        }
    }

    /// 返回是否由单行文本输入框编辑。
    pub(crate) fn is_text_input(&self) -> bool {
        !matches!(self.kind, PluginFieldKind::Button { .. })
            && !matches!(self.spec.kind, InputType::Boolean | InputType::Choice)
    }

    /// 返回当前应当在界面上展示的错误提示。
    pub(crate) fn visible_error(&self) -> Option<&str> {
        self.show_error.then_some(self.error.as_deref()).flatten()
    }
}

/// 插件运行时输入模态对话框的状态。
pub(crate) struct PluginInputDialog {
    /// 所属插件标识。
    pub(crate) plugin_id: String,
    /// 显示在副标题行的插件名称。
    pub(crate) plugin_name: String,
    /// 显示在标题行的命令标题或编辑标题。
    pub(crate) title: String,
    /// 运行命令或仅保存记住值。
    pub(crate) mode: PluginInputMode,
    /// 记住值归属的项目根目录，无项目时为 `None`。
    pub(crate) project: Option<PathBuf>,
    /// 相对路径解析基准目录（项目根目录或当前文件所在目录）。
    pub(crate) base_dir: Option<PathBuf>,
    /// 所有展示的输入字段。
    pub(crate) fields: Vec<PluginInputField>,
    /// 是否至少有一个字段支持记住。
    pub(crate) can_remember: bool,
    /// 是否勾选记住选项。
    pub(crate) remember: bool,
    /// 字段区纵向滚动偏移（逻辑像素）。
    pub(crate) scroll: f32,
    /// 当前键盘焦点所在的部件。
    pub(crate) focus: PluginInputPart,
    /// 当前鼠标悬停的部件。
    pub(crate) hover: Option<PluginInputPart>,
    /// 打开对话框前的焦点，关闭时恢复。
    pub(crate) back: Focus,
}

impl PluginInputDialog {
    /// 返回所有字段是否全部有效。
    pub(crate) fn all_valid(&self) -> bool {
        self.fields.iter().all(|field| field.valid)
    }

    /// 返回主按钮文字。
    pub(crate) fn confirm_label(&self) -> &'static str {
        match self.mode {
            PluginInputMode::Run { .. } => t!("settings-plugin-input-run"),
            PluginInputMode::Save => t!("settings-plugin-input-save"),
            PluginInputMode::Dialog(_) => t!("settings-plugin-dialog-apply"),
        }
    }

    /// 切换对话框内部焦点，并在离开文本输入框时收起其选区。
    pub(crate) fn set_focus(&mut self, next: PluginInputPart) {
        if self.focus != next {
            if let PluginInputPart::Field(prev) = self.focus
                && let Some(field) = self.fields.get_mut(prev)
            {
                let caret = field.text.caret();
                field.text.set_caret(caret, false);
            }
            self.focus = next;
        }
    }

    fn focus_order(&self) -> Vec<PluginInputPart> {
        let extra = match &self.mode {
            PluginInputMode::Dialog(state) => state.footer.len() + 1,
            _ => 3,
        };
        let mut order = Vec::with_capacity(self.fields.len() * 2 + extra);
        for (i, field) in self.fields.iter().enumerate() {
            order.push(PluginInputPart::Field(i));
            if field.browse {
                order.push(PluginInputPart::Browse(i));
            }
        }
        if let PluginInputMode::Dialog(state) = &self.mode {
            order.push(PluginInputPart::Cancel);
            for i in 0..state.footer.len() {
                order.push(PluginInputPart::FooterButton(i));
            }
            return order;
        }
        if self.can_remember {
            order.push(PluginInputPart::Remember);
        }
        order.push(PluginInputPart::Cancel);
        order.push(PluginInputPart::Confirm);
        order
    }
}

/// 格式化展示在设置页「记住的值」分组中的值文字。
pub(in crate::app) fn format_remembered_value(spec: &Input, value: &Json) -> String {
    match (spec.kind, value) {
        (InputType::Boolean, Json::Bool(true)) => t!("settings-plugin-remembered-true").to_owned(),
        (InputType::Boolean, Json::Bool(false)) => {
            t!("settings-plugin-remembered-false").to_owned()
        }
        (InputType::Number, Json::Number(number)) => number.to_string(),
        (_, Json::String(text)) => spec.label_for(text).to_owned(),
        _ => plugin::setting_text(value),
    }
}

/// 校验单个文本或布尔值，返回保存值与替换值，失败时返回本地化错误信息。
pub(in crate::app) fn validate_raw(
    spec: &Input,
    text: &str,
    checked: bool,
    choice: &str,
    base_dir: Option<&Path>,
) -> Result<ResolvedInput, String> {
    match spec.kind {
        InputType::Text => {
            if spec.required && text.trim().is_empty() {
                return Err(t!("settings-plugin-input-error-required").to_owned());
            }
            Ok(ResolvedInput {
                json: Json::String(text.to_owned()),
                substituted: text.to_owned(),
                folder: None,
            })
        }
        InputType::Number => {
            let number = text
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| t!("settings-plugin-input-error-number").to_owned())?;
            let below = spec.min.is_some_and(|min| number < min);
            let above = spec.max.is_some_and(|max| number > max);
            if below || above {
                let message = match (spec.min, spec.max) {
                    (Some(min), Some(max)) => t!(
                        "settings-plugin-input-error-range",
                        min = min.to_string(),
                        max = max.to_string()
                    ),
                    (Some(min), None) => {
                        t!("settings-plugin-input-error-min", min = min.to_string())
                    }
                    (None, Some(max)) => {
                        t!("settings-plugin-input-error-max", max = max.to_string())
                    }
                    (None, None) => unreachable!(),
                };
                return Err(message);
            }
            Ok(ResolvedInput {
                json: Json::Number(number),
                substituted: number.to_string(),
                folder: None,
            })
        }
        InputType::Boolean => Ok(ResolvedInput {
            json: Json::Bool(checked),
            substituted: if checked { "true" } else { "false" }.to_owned(),
            folder: None,
        }),
        InputType::Choice => {
            if !spec.options.iter().any(|option| option == choice) {
                return Err(t!("settings-plugin-input-error-choice").to_owned());
            }
            Ok(ResolvedInput {
                json: Json::String(choice.to_owned()),
                substituted: choice.to_owned(),
                folder: None,
            })
        }
        InputType::File | InputType::Folder | InputType::SaveFile => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                if spec.required {
                    return Err(t!("settings-plugin-input-error-required").to_owned());
                }
                return Ok(ResolvedInput {
                    json: Json::String(String::new()),
                    substituted: String::new(),
                    folder: None,
                });
            }
            let Some((fs_path, native)) = paths::resolve_input_path(trimmed, base_dir) else {
                return Err(t!("settings-plugin-input-error-path").to_owned());
            };
            match spec.kind {
                InputType::File => {
                    if !spec.matches_extension(trimmed) {
                        return Err(t!(
                            "settings-plugin-input-error-extension",
                            extensions = spec.extensions.join(", ")
                        ));
                    }
                    if !fs::is_file(&fs_path) {
                        return Err(t!("settings-plugin-input-error-file-missing").to_owned());
                    }
                    Ok(ResolvedInput {
                        json: Json::String(trimmed.to_owned()),
                        substituted: native,
                        folder: None,
                    })
                }
                InputType::Folder => {
                    if !fs::is_dir(&fs_path) {
                        return Err(t!("settings-plugin-input-error-folder-missing").to_owned());
                    }
                    Ok(ResolvedInput {
                        json: Json::String(trimmed.to_owned()),
                        substituted: native,
                        folder: Some(fs_path),
                    })
                }
                InputType::SaveFile => {
                    if trimmed.ends_with(['/', '\\']) || fs::is_dir(&fs_path) {
                        return Err(t!("settings-plugin-input-error-save-folder").to_owned());
                    }
                    if !spec.matches_extension(trimmed) {
                        return Err(t!(
                            "settings-plugin-input-error-extension",
                            extensions = spec.extensions.join(", ")
                        ));
                    }
                    Ok(ResolvedInput {
                        json: Json::String(trimmed.to_owned()),
                        substituted: native,
                        folder: None,
                    })
                }
                _ => unreachable!(),
            }
        }
    }
}

/// 校验来自状态文件的单个 JSON 值。
pub(in crate::app) fn validate_json_input(
    spec: &Input,
    value: &Json,
    base_dir: Option<&Path>,
) -> Result<ResolvedInput, String> {
    if !spec.accepts_type(value) {
        return Err(t!("settings-plugin-invalid-value").to_owned());
    }
    match spec.kind {
        InputType::Boolean => {
            validate_raw(spec, "", value.as_bool().unwrap_or(false), "", base_dir)
        }
        InputType::Choice => validate_raw(spec, "", false, value.as_str().unwrap_or(""), base_dir),
        InputType::Number => {
            let text = value
                .as_number()
                .map_or_else(String::new, |n| n.to_string());
            validate_raw(spec, &text, false, "", base_dir)
        }
        _ => validate_raw(spec, value.as_str().unwrap_or(""), false, "", base_dir),
    }
}

/// 构建运行时输入字段，优先使用已记住且类型相符的值，无效的已填值直接显示错误。
pub(super) fn input_field(
    spec: &Input,
    saved: Option<&BTreeMap<String, Json>>,
    base_dir: Option<&Path>,
    default: Option<Json>,
) -> PluginInputField {
    let remembered = spec
        .remember
        .then(|| saved.and_then(|map| map.get(&spec.key)))
        .flatten()
        .filter(|value| spec.accepts_type(value));
    let from_remembered = remembered.is_some();
    let initial = initial_value(spec, default);
    let value = remembered.cloned().or_else(|| initial.clone());
    let browse = paths::browse_supported(spec.kind, base_dir);
    let mut field = PluginInputField::new(
        PluginFieldKind::Input,
        spec.clone(),
        value.as_ref(),
        initial,
        browse,
    );
    validate_field(&mut field, base_dir);
    if !field.valid && (from_remembered || !field.text.text().is_empty()) {
        field.show_error = true;
    }
    field
}

/// 返回字段当前生效的默认值，文本模板中的设置与上下文变量已展开。
pub(super) fn input_default(
    spec: &Input,
    settings: &BTreeMap<String, String>,
    context: &impl Fn(ContextVariable) -> Option<String>,
) -> Option<Json> {
    spec.resolve_default(
        |key| settings.get(key).cloned(),
        |template| {
            plugin::substitute(template, |reference| match reference {
                Reference::Setting(key) => settings.get(key).cloned(),
                Reference::Context(ContextVariable::SelectionText) => None,
                Reference::Context(variable) => context(variable),
                Reference::Input(_) | Reference::Unknown(_) => None,
            })
            .unwrap_or_default()
        },
    )
}

/// 返回未记住值时字段的初始值。没有默认值时布尔为假，选项为第一项，文本与路径为空。
pub(super) fn initial_value(spec: &Input, default: Option<Json>) -> Option<Json> {
    default.or_else(|| match spec.kind {
        InputType::Boolean => Some(Json::Bool(false)),
        InputType::Choice => spec.options.first().cloned().map(Json::String),
        InputType::Number => None,
        InputType::Text | InputType::File | InputType::Folder | InputType::SaveFile => {
            Some(Json::String(String::new()))
        }
    })
}

/// 返回提交的值是否与字段的初始值相同。路径字段比较去掉首尾空白后的文字。
pub(super) fn same_as_initial(spec: &Input, value: &Json, initial: Option<&Json>) -> bool {
    let Some(initial) = initial else {
        return false;
    };
    if spec.is_path() {
        return value.as_str() == initial.as_str().map(str::trim);
    }
    value == initial
}

pub(super) fn validate_field(field: &mut PluginInputField, base_dir: Option<&Path>) {
    if matches!(field.kind, PluginFieldKind::Button { .. }) {
        field.valid = true;
        field.error = None;
        return;
    }
    match validate_raw(
        &field.spec,
        field.text.text(),
        field.checked,
        &field.choice,
        base_dir,
    ) {
        Ok(_) => {
            field.valid = true;
            field.error = None;
        }
        Err(error) => {
            field.valid = false;
            field.error = Some(error);
        }
    }
}

impl App {
    /// 尝试不打开对话框直接解析命令所需的全部输入。
    ///
    /// 优先采用 `overrides` 中由插件对话框传入的值。其余字段仅当该项目已确认过此插件的输入、
    /// 允许记住且取值有效时直接解析，否则返回 `None`。
    pub(in crate::app) fn try_remembered_command_inputs(
        &self,
        command: &PluginCommand,
        project: Option<&Path>,
        base_dir: Option<&Path>,
        overrides: &BTreeMap<String, ResolvedInput>,
        context: impl Fn(ContextVariable) -> Option<String>,
    ) -> Option<BTreeMap<String, ResolvedInput>> {
        let saved = self.state.plugin_inputs(project, &command.plugin_id);
        let mut resolved = BTreeMap::new();
        for spec in &command.inputs {
            if let Some(item) = overrides.get(&spec.key) {
                resolved.insert(spec.key.clone(), item.clone());
                continue;
            }
            let saved = saved?;
            if !spec.remember {
                return None;
            }
            let value = match saved.get(&spec.key) {
                Some(value) => value.clone(),
                None => initial_value(spec, input_default(spec, &command.values, &context))?,
            };
            let item = validate_json_input(spec, &value, base_dir).ok()?;
            resolved.insert(spec.key.clone(), item);
        }
        Some(resolved)
    }

    /// 打开用于运行插件命令的输入对话框，可预填来自声明式对话框的输入值。
    pub(in crate::app) fn open_plugin_input_run_with_overrides(
        &mut self,
        command: PluginCommand,
        target: PluginTarget<'_>,
        overrides: &BTreeMap<String, ResolvedInput>,
    ) {
        let owned_target = OwnedPluginTarget::from_target(target);
        let context = self.plugin_command_context_at(target);
        let project = context.root().map(Path::to_path_buf);
        let base_dir = context
            .root()
            .or_else(|| context.file_dir())
            .map(Path::to_path_buf);
        let (mut fields, confirmed) = self.build_input_fields(
            &command.plugin_id,
            &command.inputs,
            project.as_deref(),
            base_dir.as_deref(),
            |spec| input_default(spec, &command.values, &|variable| context.value(variable)),
        );
        for field in &mut fields {
            if let Some(item) = overrides.get(&field.spec.key) {
                field.set_value(&item.json);
                validate_field(field, base_dir.as_deref());
            }
        }
        let can_remember = fields.iter().any(|field| field.spec.remember);
        let title = command.command.run.name.clone();
        let plugin_id = command.plugin_id.clone();
        let plugin_name = command.source.to_string();
        let mode = PluginInputMode::Run {
            command: Box::new(command),
            target: owned_target,
        };
        self.show_plugin_input_dialog(
            plugin_id,
            plugin_name,
            title,
            mode,
            project,
            base_dir,
            fields,
            can_remember,
            can_remember && confirmed,
        );
    }

    /// 打开用于编辑并保存某插件全部可记住输入的对话框。
    pub(in crate::app) fn open_plugin_input_save(&mut self, plugin_id: &str) {
        let found = self
            .plugin_input_groups()
            .iter()
            .find(|group| group.plugin_id == plugin_id)
            .map(|group| {
                (
                    group.name.to_string(),
                    group.inputs.clone(),
                    group.settings.clone(),
                )
            })
            .or_else(|| self.catalog_plugin_inputs(plugin_id));
        let Some((plugin_name, inputs, settings)) = found else {
            return;
        };
        if inputs.is_empty() {
            return;
        }
        let context = self.plugin_command_context();
        let project = self.editor.root().map(Path::to_path_buf);
        let base_dir = project
            .clone()
            .or_else(|| context.file_dir().map(Path::to_path_buf));
        let (fields, _) = self.build_input_fields(
            plugin_id,
            &inputs,
            project.as_deref(),
            base_dir.as_deref(),
            |spec| input_default(spec, &settings, &|variable| context.value(variable)),
        );
        self.show_plugin_input_dialog(
            plugin_id.to_owned(),
            plugin_name,
            t!("settings-plugin-remembered-title").to_owned(),
            PluginInputMode::Save,
            project,
            base_dir,
            fields,
            true,
            true,
        );
    }

    fn catalog_plugin_inputs(
        &self,
        plugin_id: &str,
    ) -> Option<(String, Vec<Input>, BTreeMap<String, String>)> {
        let manifest = self.input_plugin_manifest(plugin_id)?;
        let inputs: Vec<Input> = manifest
            .inputs
            .iter()
            .filter(|input| input.remember)
            .cloned()
            .collect();
        if inputs.is_empty() {
            return None;
        }
        let saved = self.config.plugins_settings.get(&manifest.id);
        let settings = manifest
            .settings
            .iter()
            .map(|setting| {
                (
                    setting.key.clone(),
                    plugin::setting_text(setting.value(saved)),
                )
            })
            .collect();
        Some((manifest.name.clone(), inputs, settings))
    }

    pub(super) fn input_plugin_manifest(&self, plugin_id: &str) -> Option<&plugin::Plugin> {
        let catalog = self.plugins.as_ref()?.catalog.as_ref()?;
        let installed = catalog.plugins.iter().find(|installed| {
            installed.owns_values()
                && installed
                    .manifest
                    .as_ref()
                    .is_ok_and(|manifest| manifest.id == plugin_id)
        })?;
        installed.manifest.as_ref().ok()
    }

    /// 构建对话框字段，并返回该项目是否已确认过此插件的输入。
    fn build_input_fields(
        &self,
        plugin_id: &str,
        specs: &[Input],
        project: Option<&Path>,
        base_dir: Option<&Path>,
        default: impl Fn(&Input) -> Option<Json>,
    ) -> (Vec<PluginInputField>, bool) {
        let saved = self.state.plugin_inputs(project, plugin_id);
        let fields = specs
            .iter()
            .map(|spec| input_field(spec, saved, base_dir, default(spec)))
            .collect();
        (fields, saved.is_some())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn show_plugin_input_dialog(
        &mut self,
        plugin_id: String,
        plugin_name: String,
        title: String,
        mode: PluginInputMode,
        project: Option<PathBuf>,
        base_dir: Option<PathBuf>,
        fields: Vec<PluginInputField>,
        can_remember: bool,
        remember: bool,
    ) {
        if self.overlays.picker.open {
            self.close_picker();
        }
        if self.bars.goto_input.is_some() {
            self.close_prompt();
        }
        self.finish_name_input();
        if self.overlays.form_dialog.is_some() {
            self.close_form_dialog();
        }
        let back = match self.focus {
            focus @ (Focus::Editor
            | Focus::Tree
            | Focus::CommitList
            | Focus::Terminal
            | Focus::Settings) => focus,
            _ if self.settings.open => Focus::Settings,
            _ => Focus::Editor,
        };
        let focus = if !fields.is_empty() {
            PluginInputPart::Field(0)
        } else if let PluginInputMode::Dialog(state) = &mode {
            state
                .primary
                .map(PluginInputPart::FooterButton)
                .or_else(|| (!state.footer.is_empty()).then_some(PluginInputPart::FooterButton(0)))
                .unwrap_or(PluginInputPart::Cancel)
        } else {
            PluginInputPart::Confirm
        };
        self.overlays.plugin_input = Some(PluginInputDialog {
            plugin_id,
            plugin_name,
            title,
            mode,
            project,
            base_dir,
            fields,
            can_remember,
            remember,
            scroll: 0.0,
            focus,
            hover: None,
            back,
        });
        self.focus = Focus::PluginInput;
        self.set_hover(Hover::None);
        self.reset_blink();
        self.request_redraw();
    }

    /// 关闭插件输入对话框并恢复先前的键盘焦点。
    pub(in crate::app) fn close_plugin_input(&mut self) {
        if self
            .overlays
            .context_menu
            .as_ref()
            .is_some_and(|menu| matches!(menu.target, MenuTarget::PluginInputChoice(_)))
        {
            self.overlays.context_menu = None;
        }
        let Some(dialog) = self.overlays.plugin_input.take() else {
            return;
        };
        self.ime.field_preedit.clear();
        if self.focus == Focus::PluginInput {
            self.focus = dialog.back;
        }
        self.update_cursor_icon();
        self.request_redraw();
    }

    /// 计算插件输入对话框的布局。
    pub(crate) fn plugin_input_layout(&self) -> PluginInputLayout {
        let size = self.fonts.ui;
        self.plugin_input_layout_with(|text| {
            self.fonts().measure(cpui_render::Font::ui(size), text)
        })
    }

    /// 使用指定的文字测量函数计算插件输入对话框的布局，供绘制阶段复用帧内字体缓存。
    pub(crate) fn plugin_input_layout_with(
        &self,
        measure: impl FnMut(&str) -> f32,
    ) -> PluginInputLayout {
        let Some(dialog) = self.overlays.plugin_input.as_ref() else {
            return PluginInputLayout::default();
        };
        if let PluginInputMode::Dialog(state) = &dialog.mode {
            return self.compute_plugin_dialog_layout(dialog, state, measure);
        }
        let specs: Vec<PluginInputRowSpec> = dialog
            .fields
            .iter()
            .map(|field| PluginInputRowSpec {
                browse: field.browse,
                has_description: !field.spec.description.is_empty(),
                has_error: field.visible_error().is_some(),
                button_width: None,
            })
            .collect();
        PluginInputLayout::compute(
            self.layout.window,
            &specs,
            dialog.can_remember,
            dialog.scroll,
        )
    }

    /// 文本或数值字段修改后重新校验当前焦点字段。
    pub(in crate::app) fn plugin_input_field_changed(&mut self) {
        let Some(dialog) = self.overlays.plugin_input.as_mut() else {
            return;
        };
        if let PluginInputPart::Field(index) = dialog.focus
            && let Some(field) = dialog.fields.get_mut(index)
        {
            field.show_error = true;
            validate_field(field, dialog.base_dir.as_deref());
        }
    }

    /// 提交插件输入对话框，校验通过后保存记住值并执行命令（运行模式）。
    pub(in crate::app) fn submit_plugin_input(&mut self) {
        if self
            .overlays
            .plugin_input
            .as_ref()
            .is_some_and(|dialog| matches!(dialog.mode, PluginInputMode::Dialog(_)))
        {
            self.trigger_plugin_dialog_primary();
            return;
        }
        let Some(dialog) = self.overlays.plugin_input.as_mut() else {
            return;
        };
        let base_dir = dialog.base_dir.clone();
        let mut resolved = BTreeMap::new();
        let mut to_remember = BTreeMap::new();
        let mut asked = Vec::new();
        let mut all_ok = true;
        for field in &mut dialog.fields {
            match validate_raw(
                &field.spec,
                field.text.text(),
                field.checked,
                &field.choice,
                base_dir.as_deref(),
            ) {
                Ok(item) => {
                    field.valid = true;
                    field.error = None;
                    if field.spec.remember {
                        asked.push(field.spec.key.clone());
                        if !same_as_initial(&field.spec, &item.json, field.default.as_ref()) {
                            to_remember.insert(field.spec.key.clone(), item.json.clone());
                        }
                    }
                    resolved.insert(field.spec.key.clone(), item);
                }
                Err(error) => {
                    field.valid = false;
                    field.error = Some(error);
                    field.show_error = true;
                    all_ok = false;
                }
            }
        }
        if !all_ok {
            self.request_redraw();
            return;
        }
        let Some(dialog) = self.overlays.plugin_input.take() else {
            return;
        };
        if self
            .overlays
            .context_menu
            .as_ref()
            .is_some_and(|menu| matches!(menu.target, MenuTarget::PluginInputChoice(_)))
        {
            self.overlays.context_menu = None;
        }
        self.ime.field_preedit.clear();
        if self.focus == Focus::PluginInput {
            self.focus = dialog.back;
        }
        let project = dialog.project.clone();
        let plugin_id = dialog.plugin_id.clone();
        match dialog.mode {
            PluginInputMode::Save => {
                let save = dialog.remember;
                self.update_state(move |state| {
                    if save {
                        state.remember_plugin_inputs(
                            project.as_deref(),
                            &plugin_id,
                            to_remember,
                            true,
                        );
                    } else {
                        state.forget_plugin_inputs(project.as_deref(), &plugin_id);
                    }
                });
                self.refresh_plugin_values();
                if self.settings.open {
                    self.settings.cache = None;
                    self.settings.scroll_base = None;
                }
            }
            PluginInputMode::Run { command, target } => {
                if dialog.remember {
                    let save_project = project.clone();
                    let save_plugin = plugin_id.clone();
                    self.update_state(move |state| {
                        let mut values = state
                            .plugin_inputs(save_project.as_deref(), &save_plugin)
                            .cloned()
                            .unwrap_or_default();
                        values.retain(|key, _| !asked.contains(key));
                        values.extend(to_remember);
                        state.remember_plugin_inputs(
                            save_project.as_deref(),
                            &save_plugin,
                            values,
                            true,
                        );
                    });
                    self.refresh_plugin_values();
                }
                self.execute_plugin_command(&command, target.as_target(), &resolved);
            }
            PluginInputMode::Dialog(_) => {}
        }
        self.update_cursor_icon();
        self.request_redraw();
    }

    /// 清除当前项目下某插件的全部记住值，并刷新设置页。
    pub(in crate::app) fn forget_plugin_remembered_inputs(&mut self, index: usize) {
        let Some(plugin_id) = self
            .plugin_at(index)
            .and_then(|installed| installed.manifest.as_ref().ok())
            .map(|manifest| manifest.id.clone())
        else {
            return;
        };
        let project = self.editor.root().map(Path::to_path_buf);
        self.update_state(move |state| {
            state.forget_plugin_inputs(project.as_deref(), &plugin_id);
        });
        self.refresh_plugin_values();
        if self.settings.open {
            self.settings.cache = None;
            self.settings.scroll_base = None;
        }
        self.request_redraw();
    }

    pub(super) fn plugin_input_still_valid(&self, dialog: &PluginInputDialog) -> bool {
        if !self.plugins_enabled() {
            return false;
        }
        match &dialog.mode {
            PluginInputMode::Run { command, .. } => self
                .contributions()
                .is_some_and(|active| active.commands.iter().any(|item| item == command.as_ref())),
            PluginInputMode::Save => {
                self.input_plugin_manifest(&dialog.plugin_id)
                    .is_some_and(|manifest| {
                        manifest
                            .inputs
                            .iter()
                            .filter(|input| input.remember)
                            .eq(dialog.fields.iter().map(|field| &field.spec))
                    })
            }
            PluginInputMode::Dialog(_) => true,
        }
    }

    /// 当插件停用、移除或贡献变更时，关闭不再有效的输入对话框或重建变更的声明式对话框。
    pub(in crate::app) fn reconcile_plugin_input(&mut self) {
        use super::dialogs::ReconcileDialog;
        if let Some(dialog) = self.overlays.parked_plugin_input.as_ref() {
            match self.reconcile_dialog_instance(dialog) {
                ReconcileDialog::Keep => {}
                ReconcileDialog::Close => self.overlays.parked_plugin_input = None,
                ReconcileDialog::Rebuild(rebuilt) => {
                    self.overlays.parked_plugin_input = Some(*rebuilt);
                }
            }
        }
        if let Some(dialog) = self.overlays.plugin_input.as_ref() {
            match self.reconcile_dialog_instance(dialog) {
                ReconcileDialog::Keep => {}
                ReconcileDialog::Close => self.close_plugin_input(),
                ReconcileDialog::Rebuild(rebuilt) => {
                    self.overlays.plugin_input = Some(*rebuilt);
                    self.request_redraw();
                }
            }
        }
    }

    /// 打开指定路径字段的系统或远端选择器。
    pub(in crate::app) fn browse_plugin_input(&mut self, field_index: usize) {
        let Some(dialog) = self.overlays.plugin_input.as_ref() else {
            return;
        };
        let Some(field) = dialog.fields.get(field_index) else {
            return;
        };
        if !field.browse {
            return;
        }
        let (dir, name) = paths::browse_start(
            field.spec.kind,
            field.text.text(),
            dialog.base_dir.as_deref(),
            dialog.project.as_deref(),
        );
        let extensions: Box<[String]> = field.spec.extensions.clone().into();
        let kind = field.spec.kind;
        if let Some(target) = dir
            .as_deref()
            .or(dialog.base_dir.as_deref())
            .and_then(winc_backend::locate)
        {
            if kind == InputType::Folder {
                let start = String::from_utf8_lossy(&target.path).into_owned();
                if let Some(active) = self.overlays.plugin_input.take() {
                    self.overlays.parked_plugin_input = Some(active);
                }
                self.browse_remote_for_plugin_input(target.target, start, field_index);
            }
            return;
        }
        let pick = match kind {
            InputType::File => Pick::PluginInputFile {
                field: field_index,
                dir,
                extensions,
            },
            InputType::Folder => Pick::PluginInputFolder {
                field: field_index,
                dir,
            },
            InputType::SaveFile => Pick::PluginInputSaveFile {
                field: field_index,
                dir,
                name: name.into(),
                extensions,
            },
            _ => return,
        };
        self.pick(pick);
    }

    /// 接收系统或远端选择器返回的路径并更新对应输入字段。
    pub(in crate::app) fn plugin_input_picked(&mut self, field_index: usize, path: PathBuf) {
        let Some(dialog) = self.overlays.plugin_input.as_mut() else {
            return;
        };
        let text = paths::display_picked_path(&path, dialog.project.as_deref());
        let base_dir = dialog.base_dir.clone();
        if let Some(field) = dialog.fields.get_mut(field_index) {
            field.text.set_text(&text);
            field.text.set_caret(text.len(), false);
            field.show_error = true;
            validate_field(field, base_dir.as_deref());
            dialog.set_focus(PluginInputPart::Field(field_index));
        }
        self.focus = Focus::PluginInput;
        self.reset_blink();
        self.request_redraw();
    }

    /// 从下拉菜单为选项字段选定一项。
    pub(in crate::app) fn choose_plugin_input_option(
        &mut self,
        field_index: usize,
        option_index: usize,
    ) {
        let Some(dialog) = self.overlays.plugin_input.as_mut() else {
            return;
        };
        let base_dir = dialog.base_dir.clone();
        if let Some(field) = dialog.fields.get_mut(field_index)
            && let Some(option) = field.spec.options.get(option_index).cloned()
        {
            field.choice = option;
            field.show_error = true;
            validate_field(field, base_dir.as_deref());
        }
        self.request_redraw();
    }

    fn open_plugin_input_choice_menu(&mut self, field_index: usize) {
        let layout = self.plugin_input_layout();
        let Some(row) = layout.rows.get(field_index) else {
            return;
        };
        self.open_context_menu(
            MenuTarget::PluginInputChoice(field_index),
            menu_below(row.control),
        );
    }

    /// 处理插件输入对话框打开时的键盘按键。
    pub(in crate::app) fn on_key_plugin_input(&mut self, event: &KeyEvent, base: &str, cmd: bool) {
        if self.plugin_input_key(&event.logical_key) {
            return;
        }
        let focus = self.overlays.plugin_input.as_ref().map(|d| d.focus);
        let in_text = match focus {
            Some(PluginInputPart::Field(index)) => self
                .overlays
                .plugin_input
                .as_ref()
                .and_then(|d| d.fields.get(index))
                .is_some_and(PluginInputField::is_text_input),
            _ => false,
        };
        if in_text {
            self.on_key_field(event, base, cmd);
        }
    }

    /// 处理插件输入对话框中的导航与确认按键，已处理时返回 `true`。
    pub(in crate::app) fn plugin_input_key(&mut self, key: &Key) -> bool {
        let shift = self.pointer.modifiers.shift_key();
        match key {
            Key::Named(NamedKey::Escape) => {
                self.close_plugin_input();
                return true;
            }
            Key::Named(NamedKey::Tab) => {
                self.cycle_plugin_input_focus(shift);
                return true;
            }
            Key::Named(NamedKey::Enter) => {
                let focus = self.overlays.plugin_input.as_ref().map(|d| d.focus);
                let is_row_button = match focus {
                    Some(PluginInputPart::Field(index)) => self
                        .overlays
                        .plugin_input
                        .as_ref()
                        .and_then(|d| d.fields.get(index))
                        .is_some_and(|f| matches!(f.kind, PluginFieldKind::Button { .. })),
                    _ => false,
                };
                match focus {
                    Some(PluginInputPart::Cancel) => self.close_plugin_input(),
                    Some(PluginInputPart::Browse(index)) => self.browse_plugin_input(index),
                    Some(PluginInputPart::Field(index)) if is_row_button => {
                        self.trigger_plugin_dialog_row_button(index);
                    }
                    Some(PluginInputPart::FooterButton(index)) => {
                        self.trigger_plugin_dialog_footer(index);
                    }
                    _ => self.submit_plugin_input(),
                }
                return true;
            }
            _ => {}
        }

        let focus = self.overlays.plugin_input.as_ref().map(|d| d.focus);
        let in_text = match focus {
            Some(PluginInputPart::Field(index)) => self
                .overlays
                .plugin_input
                .as_ref()
                .and_then(|d| d.fields.get(index))
                .is_some_and(PluginInputField::is_text_input),
            _ => false,
        };
        if in_text {
            return false;
        }

        if matches!(key, Key::Named(NamedKey::Space)) {
            match focus {
                Some(PluginInputPart::Field(index)) => {
                    let action = self
                        .overlays
                        .plugin_input
                        .as_ref()
                        .and_then(|d| d.fields.get(index))
                        .map(|f| {
                            (
                                matches!(f.kind, PluginFieldKind::Button { .. }),
                                f.spec.kind,
                            )
                        });
                    match action {
                        Some((true, _)) => self.trigger_plugin_dialog_row_button(index),
                        Some((false, InputType::Boolean)) => self.toggle_plugin_input_bool(index),
                        Some((false, InputType::Choice)) => {
                            self.open_plugin_input_choice_menu(index)
                        }
                        _ => {}
                    }
                }
                Some(PluginInputPart::Browse(index)) => self.browse_plugin_input(index),
                Some(PluginInputPart::Remember) => {
                    if let Some(dialog) = self.overlays.plugin_input.as_mut() {
                        dialog.remember = !dialog.remember;
                        self.request_redraw();
                    }
                }
                Some(PluginInputPart::Cancel) => self.close_plugin_input(),
                Some(PluginInputPart::Confirm) => self.submit_plugin_input(),
                Some(PluginInputPart::FooterButton(index)) => {
                    self.trigger_plugin_dialog_footer(index);
                }
                _ => {}
            }
            return true;
        }
        false
    }

    fn toggle_plugin_input_bool(&mut self, index: usize) {
        let Some(dialog) = self.overlays.plugin_input.as_mut() else {
            return;
        };
        let base_dir = dialog.base_dir.clone();
        if let Some(field) = dialog.fields.get_mut(index) {
            field.checked = !field.checked;
            field.show_error = true;
            validate_field(field, base_dir.as_deref());
        }
        self.request_redraw();
    }

    fn cycle_plugin_input_focus(&mut self, backwards: bool) {
        let Some(dialog) = self.overlays.plugin_input.as_ref() else {
            return;
        };
        let order = dialog.focus_order();
        if order.is_empty() {
            return;
        }
        let next = match order.iter().position(|&part| part == dialog.focus) {
            Some(pos) if backwards => order[(pos + order.len() - 1) % order.len()],
            Some(pos) => order[(pos + 1) % order.len()],
            None => order[0],
        };
        if let Some(dialog) = self.overlays.plugin_input.as_mut() {
            dialog.set_focus(next);
        }
        self.ensure_plugin_input_focus_visible();
        self.ime.field_preedit.clear();
        self.reset_blink();
        self.request_redraw();
    }

    fn ensure_plugin_input_focus_visible(&mut self) {
        let focus = self.overlays.plugin_input.as_ref().map(|d| d.focus);
        let index = match focus {
            Some(PluginInputPart::Field(i) | PluginInputPart::Browse(i)) => i,
            _ => return,
        };
        let layout = self.plugin_input_layout();
        let Some(row) = layout.rows.get(index) else {
            return;
        };
        let Some(dialog) = self.overlays.plugin_input.as_mut() else {
            return;
        };
        if row.bounds.y < layout.viewport.y {
            dialog.scroll = (dialog.scroll - (layout.viewport.y - row.bounds.y)).max(0.0);
        } else if row.bounds.bottom() > layout.viewport.bottom() {
            dialog.scroll = (dialog.scroll + (row.bounds.bottom() - layout.viewport.bottom()))
                .min(layout.max_scroll);
        }
    }

    /// 处理插件输入对话框上的鼠标左键点击。
    pub(in crate::app) fn click_plugin_input(&mut self, x: f32, y: f32) {
        let layout = self.plugin_input_layout();
        if !layout.card.contains(x, y) {
            self.close_plugin_input();
            return;
        }
        let Some(part) = layout.part_at(x, y) else {
            return;
        };
        match part {
            PluginInputPart::Close | PluginInputPart::Cancel => self.close_plugin_input(),
            PluginInputPart::Confirm => self.submit_plugin_input(),
            PluginInputPart::FooterButton(index) => {
                if let Some(dialog) = self.overlays.plugin_input.as_mut() {
                    dialog.set_focus(PluginInputPart::FooterButton(index));
                }
                self.trigger_plugin_dialog_footer(index);
            }
            PluginInputPart::Remember => {
                if let Some(dialog) = self.overlays.plugin_input.as_mut() {
                    dialog.set_focus(PluginInputPart::Remember);
                    dialog.remember = !dialog.remember;
                }
                self.request_redraw();
            }
            PluginInputPart::Browse(index) => {
                if let Some(dialog) = self.overlays.plugin_input.as_mut() {
                    dialog.set_focus(PluginInputPart::Browse(index));
                }
                self.browse_plugin_input(index);
            }
            PluginInputPart::Field(index) => {
                let target = self
                    .overlays
                    .plugin_input
                    .as_ref()
                    .and_then(|d| d.fields.get(index))
                    .map(|f| {
                        (
                            matches!(f.kind, PluginFieldKind::Button { .. }),
                            f.spec.kind,
                        )
                    });
                if let Some(dialog) = self.overlays.plugin_input.as_mut() {
                    dialog.set_focus(PluginInputPart::Field(index));
                }
                self.focus = Focus::PluginInput;
                match target {
                    Some((true, _)) => self.trigger_plugin_dialog_row_button(index),
                    Some((false, InputType::Boolean)) => self.toggle_plugin_input_bool(index),
                    Some((false, InputType::Choice)) => self.open_plugin_input_choice_menu(index),
                    Some((false, _)) => {
                        self.click_field(x, y);
                        self.request_redraw();
                    }
                    None => {}
                }
            }
        }
    }

    /// 处理插件输入对话框上的鼠标悬停。
    pub(in crate::app) fn hover_plugin_input(&mut self, x: f32, y: f32) {
        let part = self.plugin_input_layout().part_at(x, y);
        if let Some(dialog) = self.overlays.plugin_input.as_mut()
            && dialog.hover != part
        {
            dialog.hover = part;
            self.request_redraw();
        }
        self.set_hover(Hover::None);
        self.update_cursor_icon();
    }

    /// 处理插件输入对话框字段区的鼠标滚轮滚动。
    pub(in crate::app) fn wheel_plugin_input(&mut self, dy: f32) {
        let layout = self.plugin_input_layout();
        if layout.max_scroll <= 0.0 {
            return;
        }
        if let Some(dialog) = self.overlays.plugin_input.as_mut() {
            let next = (dialog.scroll - dy).clamp(0.0, layout.max_scroll);
            if (next - dialog.scroll).abs() > f32::EPSILON {
                dialog.scroll = next;
                self.request_redraw();
            }
        }
    }

    /// 返回当前是否按住 ⌥（Windows 与 Linux 上为 Alt）键。
    pub(in crate::app) fn alt_held(&self) -> bool {
        if self.pointer.modifiers.alt_key() {
            return true;
        }
        #[cfg(target_os = "macos")]
        {
            crate::macos::option_pressed()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// 返回当前模态对话框上的鼠标指针形状，未打开模态对话框时返回 `None`。
    pub(in crate::app) fn dialog_cursor_icon(&self, x: f32, y: f32) -> Option<CursorIcon> {
        if let Some(dialog) = self.overlays.plugin_input.as_ref() {
            let in_field = match self.plugin_input_layout().part_at(x, y) {
                Some(PluginInputPart::Field(index)) => dialog
                    .fields
                    .get(index)
                    .is_some_and(PluginInputField::is_text_input),
                _ => false,
            };
            return Some(if in_field {
                CursorIcon::Text
            } else {
                CursorIcon::Default
            });
        }
        if self.overlays.form_dialog.is_some() {
            let in_field = if self.picker_chooses_form_base() {
                crate::app::workspace::picker::picker_parts(self, self.layout.picker)
                    .bar
                    .contains(x, y)
            } else {
                self.dialog_part_at(x, y) == Some(crate::layout::DialogPart::Branch)
            };
            return Some(if in_field {
                CursorIcon::Text
            } else {
                CursorIcon::Default
            });
        }
        None
    }
}
