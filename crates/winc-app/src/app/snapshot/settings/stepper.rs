//! 数值步进组件直接键入的测试，覆盖进入编辑、输入过滤与归一化、提交与取消、校验提示、
//! 编辑中的步进，以及写入配置后的运行时效果和需要保留的默认值语义。

use super::*;
use winc_i18n::t;

/// 创建一个使用独立配置文件的设置测试界面。
///
/// 同时打开 Git 和终端模块，使这些模块对应的设置页及其中的数值项出现在列表中。
fn stepper_app(name: &str) -> (App, PathBuf, PathBuf) {
    let dir = sample_folder(name);
    let config = dir.join("config.json");
    std::fs::write(&config, "{}").unwrap();
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.config.git_enabled = Some(true);
    app.store.config_path = Some(config.clone());
    (app, dir, config)
}

/// 打开 `setting` 所在的设置页，选中该行并滚动到可见范围后绘制一帧。
fn open_setting(app: &mut App, setting: Setting) {
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(setting.page());
    app.settings.selected = setting;
    app.settings.keyboard = false;
    app.settings_scroll_into_view();
    paint(app);
    assert!(
        app.settings_layout().row(setting).is_some(),
        "设置页中应列出 {setting:?}"
    );
}

/// 返回数值输入框当前的草稿文字。
fn draft(app: &App) -> &str {
    let (setting, field) = app.settings.editing.as_ref().expect("应正在编辑数值");
    assert!(setting.control().allows_direct_edit());
    field.text()
}

/// 先全选输入框中的草稿，再键入 `text`。
///
/// 键入的文字与用户直接打字或粘贴时走同一条插入路径，因此也会经过数值输入规则的处理。
fn type_number(app: &mut App, text: &str) {
    app.edit_field(|field| {
        field.select_all();
        false
    });
    app.insert_field_text(text);
}

/// 从磁盘重新读入配置文件，确认界面中的改动确实已经保存。
fn saved_config(config: &Path) -> Config {
    let (config, problems) = Config::load_from(config);
    assert!(problems.is_empty(), "{problems:?}");
    config
}

#[test]
fn weight_typing_commits_steps_cancels_and_returns_to_default() {
    let (mut app, dir, config) = stepper_app("settings-stepper-weight");
    open_setting(&mut app, Setting::FontWeight);
    assert_eq!(app.setting_value(Setting::FontWeight).0, "400");

    // 选中数值行后按回车或空格会进入直接键入状态，而不是加一档；进入后当前值处于全选状态。
    app.settings_activate();
    assert_eq!(app.focus, Focus::Setting);
    assert_eq!(
        app.settings.editing.as_ref().unwrap().1.selected_text(),
        "400"
    );
    // 这里同时确认编辑状态能够正常绘制：中间换成输入框，两侧按钮保留。
    shoot_if_asked(&mut app, "settings-stepper-editing");

    // 字母和其他不允许的字符不会进入输入框，全角数字则会被归一化为 ASCII。
    app.insert_field_text("abc");
    assert_eq!(draft(&app), "400");
    app.insert_field_text("６００");
    assert_eq!(draft(&app), "600");
    assert_eq!(app.config.ui_font_weight, None, "提交前不应修改配置");
    app.settings_commit_field();
    assert!(app.settings.editing.is_none());
    assert_eq!(app.focus, Focus::Settings);
    assert_eq!(app.config.ui_font_weight, Some(600));
    assert_eq!(saved_config(&config).ui_font_weight, Some(600));

    // 点击数值区可以再次进入编辑。按 Esc 取消草稿后，配置和显示都应保持上次提交的值。
    click_part(&mut app, SettingsPart::StepperValue(Setting::FontWeight));
    assert_eq!(draft(&app), "600");
    type_number(&mut app, "700");
    assert_eq!(draft(&app), "700");
    app.settings_cancel_field();
    assert!(app.settings.editing.is_none());
    assert_eq!(app.config.ui_font_weight, Some(600));
    assert_eq!(app.setting_value(Setting::FontWeight).0, "600");
    assert_eq!(saved_config(&config).ui_font_weight, Some(600));

    // 编辑中直接点击加号时，应先提交当前草稿 650，再从 650 加 100 得到 750。
    click_part(&mut app, SettingsPart::StepperValue(Setting::FontWeight));
    assert_eq!(draft(&app), "600");
    type_number(&mut app, "650");
    click_part(&mut app, SettingsPart::Increase(Setting::FontWeight));
    assert!(app.settings.editing.is_none());
    assert_eq!(app.focus, Focus::Settings);
    assert!(app.settings.error.is_none());
    assert_eq!(app.config.ui_font_weight, Some(750));
    assert_eq!(saved_config(&config).ui_font_weight, Some(750));

    // 没有处于编辑状态时，左右方向键仍按档步进；750 减 100 得到 650。
    app.settings_step(false);
    assert_eq!(app.config.ui_font_weight, Some(650));
    assert_eq!(saved_config(&config).ui_font_weight, Some(650));

    // 界面字重设回默认值 400 时，该项会从配置中清除，保持「未设置」的状态。
    click_part(&mut app, SettingsPart::StepperValue(Setting::FontWeight));
    assert_eq!(draft(&app), "650");
    type_number(&mut app, "400");
    app.settings_commit_field();
    assert_eq!(app.config.ui_font_weight, None);
    assert_eq!(saved_config(&config).ui_font_weight, None);

    delete_for_test(&dir).unwrap();
}

#[test]
fn line_height_validates_precision_and_range_on_enter_and_blur() {
    let (mut app, dir, config) = stepper_app("settings-stepper-line-height");
    open_setting(&mut app, Setting::EditorLineHeight);
    assert_eq!(app.setting_value(Setting::EditorLineHeight).0, "1.54");

    click_part(
        &mut app,
        SettingsPart::StepperValue(Setting::EditorLineHeight),
    );
    assert_eq!(draft(&app), "1.54");
    type_number(&mut app, "1.555");
    app.settings_commit_field();
    // 按回车提交无效值时，输入框不会退出编辑状态，并且会在所在行说明原因，配置保持不变。
    assert!(app.settings.editing.is_some());
    assert_eq!(app.focus, Focus::Setting);
    assert_eq!(app.config.editor_line_height, None);
    assert_eq!(
        app.settings.error,
        Some((
            Setting::EditorLineHeight,
            t!("settings-stepper-precision").to_owned()
        ))
    );
    paint(&mut app);

    // 再次键入会清除上次的错误提示，但超出范围的行高仍然不能提交。
    type_number(&mut app, "2.5");
    assert_eq!(draft(&app), "2.5");
    assert!(app.settings.error.is_none());
    app.settings_commit_field();
    assert!(app.settings.editing.is_some());
    assert_eq!(app.config.editor_line_height, None);
    let range_error = t!("settings-stepper-range", min = "1.2", max = "2.0");
    assert_eq!(
        app.settings.error,
        Some((Setting::EditorLineHeight, range_error.clone()))
    );
    shoot_if_asked(&mut app, "settings-stepper-line-error");

    // 离开输入框后，显示应退回进入编辑前的值，错误原因仍留在该行。
    app.settings_leave_field();
    assert!(app.settings.editing.is_none());
    assert_eq!(app.focus, Focus::Settings);
    assert_eq!(app.config.editor_line_height, None);
    assert_eq!(app.setting_value(Setting::EditorLineHeight).0, "1.54");
    assert_eq!(
        app.settings.error,
        Some((Setting::EditorLineHeight, range_error))
    );
    paint(&mut app);
    assert_eq!(saved_config(&config).editor_line_height, None);

    // 再次进入编辑时应显示原来的值，同时清除错误提示；输入合法值并提交后，新值才会生效并写入文件。
    click_part(
        &mut app,
        SettingsPart::StepperValue(Setting::EditorLineHeight),
    );
    assert_eq!(draft(&app), "1.54");
    assert!(app.settings.error.is_none());
    type_number(&mut app, "2");
    app.settings_commit_field();
    assert!(app.settings.editing.is_none());
    assert_eq!(app.config.editor_line_height, Some(2.0));
    assert_eq!(app.setting_value(Setting::EditorLineHeight).0, "2.0");
    assert_eq!(saved_config(&config).editor_line_height, Some(2.0));

    delete_for_test(&dir).unwrap();
}

#[test]
fn editing_step_follows_the_valid_draft_and_ignores_invalid_values() {
    let (mut app, dir, config) = stepper_app("settings-stepper-arrows");
    open_setting(&mut app, Setting::EditorLineHeight);
    click_part(
        &mut app,
        SettingsPart::StepperValue(Setting::EditorLineHeight),
    );
    type_number(&mut app, "1.55");
    assert_eq!(app.config.editor_line_height, None);

    // 编辑态的上下键处理函数直接读取当前草稿：1.55 不在 0.1 的档位上，因此按上键时变为 1.6，
    // 按下键时变为 1.5。
    app.settings_step_number_edit(true);
    assert_eq!(app.focus, Focus::Setting);
    assert_eq!(draft(&app), "1.6");
    assert_eq!(
        app.settings.editing.as_ref().unwrap().1.selected_text(),
        "1.6",
        "步进后的文字全选，继续键入即可替换"
    );
    assert_eq!(app.config.editor_line_height, Some(1.6));
    assert_eq!(saved_config(&config).editor_line_height, Some(1.6));

    app.settings_step_number_edit(false);
    assert_eq!(draft(&app), "1.5");
    assert_eq!(app.config.editor_line_height, Some(1.5));
    assert_eq!(saved_config(&config).editor_line_height, Some(1.5));

    // 当前草稿无效时，步进不会修改草稿，也不会改变已经提交的值。
    type_number(&mut app, "9");
    app.settings_step_number_edit(true);
    assert_eq!(draft(&app), "9");
    assert_eq!(app.config.editor_line_height, Some(1.5));
    assert_eq!(saved_config(&config).editor_line_height, Some(1.5));

    app.settings_cancel_field();
    assert_eq!(app.setting_value(Setting::EditorLineHeight).0, "1.5");
    delete_for_test(&dir).unwrap();
}

#[test]
fn special_defaults_and_runtime_effects_survive_direct_entry() {
    let (mut app, dir, config) = stepper_app("settings-stepper-special");

    // 终端字重即使等于默认值 400，也应显式写入配置，不再随编辑区字重变化。
    open_setting(&mut app, Setting::TerminalFontWeight);
    click_part(
        &mut app,
        SettingsPart::StepperValue(Setting::TerminalFontWeight),
    );
    assert_eq!(draft(&app), "400");
    type_number(&mut app, "400");
    app.settings_commit_field();
    assert_eq!(app.config.terminal_font_weight, Some(400));
    assert_eq!(saved_config(&config).terminal_font_weight, Some(400));
    assert_eq!(app.config.editor_font_weight, None);

    // 提交制表符宽度后，新值应写入配置，同时更新编辑器当前使用的缩进宽度。
    open_setting(&mut app, Setting::TabWidth);
    click_part(&mut app, SettingsPart::StepperValue(Setting::TabWidth));
    type_number(&mut app, "8");
    app.settings_commit_field();
    assert_eq!(app.config.tab_width, Some(8));
    assert_eq!(app.editor.tab_width, 8);
    assert_eq!(saved_config(&config).tab_width, Some(8));

    // 标签数上限为 0 时，平时显示「不限制」，进入编辑后输入框中显示的则是数值 0。
    open_setting(&mut app, Setting::MaxTabs);
    assert_eq!(
        app.setting_value(Setting::MaxTabs).0,
        t!("settings-max-tabs-unlimited")
    );
    click_part(&mut app, SettingsPart::StepperValue(Setting::MaxTabs));
    assert_eq!(draft(&app), "0");
    // 对于带说明文字的较高设置行，输入无效时会在原本显示说明的位置显示错误原因；
    // 此时提交无效值仍会留在输入框中。
    type_number(&mut app, "100");
    app.settings_commit_field();
    assert!(app.settings.editing.is_some());
    assert_eq!(app.config.max_tabs, None);
    assert_eq!(
        app.settings.error,
        Some((
            Setting::MaxTabs,
            t!("settings-stepper-range", min = "0", max = "99")
        ))
    );
    shoot_if_asked(&mut app, "settings-stepper-tall-error");
    type_number(&mut app, "5");
    app.settings_commit_field();
    assert_eq!(app.config.max_tabs, Some(5));
    assert_eq!(app.setting_value(Setting::MaxTabs).0, "5");
    assert_eq!(saved_config(&config).max_tabs, Some(5));

    // Markdown 正文字号填入与“随编辑区缩放”相同的值时，该项设置会被清除，
    // 之后继续跟随编辑区的字号变化。
    open_setting(&mut app, Setting::MarkdownSize);
    let following: u32 = app.setting_value(Setting::MarkdownSize).0.parse().unwrap();
    let custom = following + 1;
    click_part(&mut app, SettingsPart::StepperValue(Setting::MarkdownSize));
    type_number(&mut app, &custom.to_string());
    app.settings_commit_field();
    assert_eq!(app.config.markdown_size, Some(custom as f32));
    assert_eq!(saved_config(&config).markdown_size, Some(custom as f32));

    click_part(&mut app, SettingsPart::StepperValue(Setting::MarkdownSize));
    assert_eq!(draft(&app), custom.to_string());
    type_number(&mut app, &following.to_string());
    app.settings_commit_field();
    assert_eq!(app.config.markdown_size, None);
    assert_eq!(saved_config(&config).markdown_size, None);

    // 鼠标滚轮速度保留两位小数输入，去掉末尾的 0 显示，并按原 f32 配置写回。
    open_setting(&mut app, Setting::MouseWheelSpeed);
    assert_eq!(app.setting_value(Setting::MouseWheelSpeed).0, "1");
    click_part(
        &mut app,
        SettingsPart::StepperValue(Setting::MouseWheelSpeed),
    );
    assert_eq!(draft(&app), "1");
    type_number(&mut app, "1.25");
    app.settings_commit_field();
    assert_eq!(app.config.mouse_wheel_scroll_sensitivity, Some(1.25));
    assert_eq!(
        saved_config(&config).mouse_wheel_scroll_sensitivity,
        Some(1.25)
    );
    assert_eq!(app.setting_value(Setting::MouseWheelSpeed).0, "1.25");

    delete_for_test(&dir).unwrap();
}

#[test]
fn stepper_direct_editing_is_opt_in_and_enabled_for_existing_numeric_settings() {
    use winc_layout::{SettingControl, Stepper};

    let default = SettingControl::Stepper(Stepper::default());
    assert!(!Stepper::default().editable);
    assert!(!default.allows_direct_edit());

    for setting in [
        Setting::EditorSize,
        Setting::EditorLineHeight,
        Setting::MouseWheelSpeed,
        Setting::EditorFontWeight,
        Setting::UiSize,
        Setting::FontWeight,
        Setting::BackgroundOpacity,
        Setting::TerminalSize,
        Setting::TerminalLineHeight,
        Setting::TerminalFontWeight,
        Setting::MarkdownSize,
        Setting::TabWidth,
        Setting::MaxTabs,
        Setting::GitScanDepth,
        Setting::GitInlineBlameHoverDelay,
        Setting::LspInitializeTimeout,
        Setting::AiTimeout,
    ] {
        assert_eq!(
            setting.control(),
            SettingControl::Stepper(Stepper::EDITABLE),
            "{setting:?}"
        );
        assert!(setting.control().allows_direct_edit(), "{setting:?}");
    }
    assert!(!Setting::UiFont.control().allows_direct_edit());
}
