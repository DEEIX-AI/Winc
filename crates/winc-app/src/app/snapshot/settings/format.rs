//! 设置里「格式化」一页的测试：列出用到的语言，加语言、选工具。

use super::*;

#[test]
fn format_settings_add_a_language_and_pick_a_tool() {
    let (mut app, dir) = format_settings_app("settings-add-language", false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Format);
    paint(&mut app);

    // 「添加语言…」弹出尚未列出的语言，有预设工具的排在前面。
    app.settings.selected = Setting::AddLanguage;
    app.settings_scroll_into_view();
    paint(&mut app);
    click_part(&mut app, SettingsPart::Action(Setting::AddLanguage));
    let menu = menu_commands(&app);
    let index = |id: &str| {
        winc_syntax::languages()
            .iter()
            .position(|l| l.id == id)
            .unwrap()
    };
    let position = |id: &str| {
        menu.iter()
            .position(|&(c, _)| c == MenuCommand::Language(index(id)))
    };
    assert!(position("rust").is_none(), "已经列出来的不再出现");
    // Shell 有预设工具而 Kotlin 没有，因此 Shell 排在 Kotlin 之前。
    assert!(position("shell").unwrap() < position("kotlin").unwrap());

    // 选择 `Shell`：多出一行，随后弹出该行的菜单选择工具。只有 `shfmt` 会被自动使用，按钮上就写它；
    // 该工具未安装，名称下方提示「未安装」，菜单中有「安装方法…」。
    app.run_menu_command(MenuCommand::Language(index("shell")));
    assert_eq!(app.settings.listed.format.last(), Some(&"shell"));
    assert_eq!(app.settings.selected, Setting::FormatCommand("shell"));
    let shfmt = PRESETS.iter().position(|p| p.name == "shfmt").unwrap();
    let commands = |app: &App| -> Vec<MenuCommand> {
        menu_commands(app).into_iter().map(|(c, _)| c).collect()
    };
    // 自己加的语言最后一项是「移除」。
    assert_eq!(
        commands(&app),
        [
            MenuCommand::ToolAuto,
            MenuCommand::ToolPreset(shfmt),
            MenuCommand::ToolCustom,
            MenuCommand::ToolInstall,
            MenuCommand::ToolRemove
        ]
    );
    let shell = app.settings.format_row("shell").unwrap();
    assert_eq!(
        (shell.tool.as_str(), shell.detail.as_str()),
        ("shfmt", "自动")
    );
    assert_eq!(shell.warning.as_deref(), Some("未安装"));
    app.run_menu_command(MenuCommand::ToolPreset(shfmt));
    assert_eq!(
        app.config.format_commands.get("shell").map(String::as_str),
        Some("shfmt -filename {file}")
    );

    // 自动选用得到工具的 Rust、Python 为「停用」，只因写过命令才列出的 JSON 为「移除」。
    for (id, last) in [
        ("rust", MenuCommand::ToolDisable),
        ("python", MenuCommand::ToolDisable),
        ("json", MenuCommand::ToolRemove),
    ] {
        app.settings_open_menu(Setting::FormatCommand(id));
        assert_eq!(commands(&app).last(), Some(&last), "{id}");
        app.overlays.context_menu = None;
    }

    // 没有预设工具的语言只能自定义命令：直接进入输入框。
    app.settings_add_language(Task::Format, winc_syntax::find("makefile").unwrap());
    assert!(matches!(
        &app.settings.editing,
        Some((Setting::FormatCommand("makefile"), field)) if field.text().is_empty()
    ));
    // Esc 放弃：配置中没有该语言的命令，但设置保持打开期间这一行仍然保留，说明只能自己写命令。
    app.settings_cancel_field();
    assert!(!app.config.format_commands.contains_key("makefile"));
    assert!(app.settings.listed.format.contains(&"makefile"));
    let makefile = app.settings.format_row("makefile").unwrap();
    assert_eq!(
        (makefile.tool.as_str(), makefile.detail.as_str()),
        ("未设置", "无预设的工具，请选择「自定义命令…」")
    );
    assert!(makefile.unset);
    // 菜单里没有「自动」（没有工具可选），只有自定义命令和移除。移除后这一行立刻消失，
    // 选中项落到上一行（Makefile 是最后一行）。
    app.settings_open_menu(Setting::FormatCommand("makefile"));
    assert_eq!(
        commands(&app),
        [MenuCommand::ToolCustom, MenuCommand::ToolRemove]
    );
    app.run_menu_command(MenuCommand::ToolRemove);
    assert!(!app.settings.listed.format.contains(&"makefile"));
    assert!(app.settings.format_row("makefile").is_none());
    assert_eq!(app.settings.selected, Setting::FormatCommand("shell"));

    // 预设都不自动使用的语言（XML 只有 xmllint）同样没有「自动」，提示选一个工具；选了以后
    // 再移除，配置中的命令一起删掉。
    app.settings_add_language(Task::Format, winc_syntax::find("xml").unwrap());
    let xmllint = PRESETS.iter().position(|p| p.name == "xmllint").unwrap();
    assert_eq!(
        commands(&app),
        [
            MenuCommand::ToolPreset(xmllint),
            MenuCommand::ToolCustom,
            MenuCommand::ToolRemove
        ]
    );
    assert_eq!(
        app.settings.format_row("xml").unwrap().detail,
        "不自动选择工具，请选择要使用的工具"
    );
    app.run_menu_command(MenuCommand::ToolPreset(xmllint));
    assert!(app.config.format_commands.contains_key("xml"));
    app.settings_open_menu(Setting::FormatCommand("xml"));
    app.run_menu_command(MenuCommand::ToolRemove);
    assert!(!app.config.format_commands.contains_key("xml"));
    assert!(!app.settings.listed.format.contains(&"xml"));

    // 修复工具一组只列项目里在用的（Python 的 Ruff），加了格式化工具的 JavaScript 不跟着多出一行
    // 「无」。要给它指定修复工具，用修复工具一组自己的「添加语言…」：有修复预设的排在前面，
    // 选了以后弹出这一行的菜单，同样能移除，移除时只删修复命令。
    app.settings_add_language(Task::Format, winc_syntax::find("javascript").unwrap());
    app.overlays.context_menu = None;
    assert_eq!(app.settings.listed.fix, ["python"]);
    app.settings_open_menu(Setting::AddFixLanguage);
    let menu = commands(&app);
    let at = |id: &str| {
        menu.iter()
            .position(|&c| c == MenuCommand::Language(index(id)))
    };
    assert!(at("python").is_none(), "已经列出来的不再出现");
    assert!(at("javascript").unwrap() < at("go").unwrap());
    app.run_menu_command(MenuCommand::Language(index("javascript")));
    assert_eq!(app.settings.listed.fix, ["python", "javascript"]);
    assert_eq!(app.settings.selected, Setting::FixCommand("javascript"));
    let row = app
        .settings
        .tool_row(Setting::FixCommand("javascript"))
        .unwrap();
    assert_eq!(
        (row.tool.as_str(), row.detail.as_str()),
        ("未设置", "项目未配置修复工具，请选择要使用的工具")
    );
    assert!(row.unset);
    let eslint = PRESETS
        .iter()
        .position(|p| p.task == Task::Fix && p.name == "ESLint")
        .unwrap();
    assert!(commands(&app).ends_with(&[MenuCommand::ToolRemove]));
    app.run_menu_command(MenuCommand::ToolPreset(eslint));
    assert!(app.config.fix_commands.contains_key("javascript"));
    app.settings_choose_tool(Setting::FixCommand("javascript"), MenuCommand::ToolRemove);
    assert_eq!(app.settings.listed.fix, ["python"]);
    assert!(!app.config.fix_commands.contains_key("javascript"));
    assert!(app.settings.listed.format.contains(&"javascript"));
    assert_eq!(app.settings.selected, Setting::FixCommand("python"));
    // 项目在用的 Python 停用后仍列出并注明已停用，选「自动」恢复。
    app.settings_open_menu(Setting::FixCommand("python"));
    assert!(commands(&app).contains(&MenuCommand::ToolDisable));
    app.run_menu_command(MenuCommand::ToolDisable);
    assert_eq!(
        app.config.fix_commands.get("python").map(String::as_str),
        Some(winc_config::NO_TOOL)
    );
    assert_eq!(app.settings.listed.fix, ["python"]);
    let row = app
        .settings
        .tool_row(Setting::FixCommand("python"))
        .unwrap();
    assert_eq!(row.tool, winc_i18n::t!("format-tool-off"));
    app.settings_choose_tool(Setting::FixCommand("python"), MenuCommand::ToolAuto);
    assert!(!app.config.fix_commands.contains_key("python"));

    // 再次打开：写过命令的 Shell 仍在，没写命令的 Makefile、移除了的 XML 不再列出。
    app.close_settings();
    app.open_settings();
    assert!(app.settings.listed.format.contains(&"shell"));
    assert!(!app.settings.listed.format.contains(&"makefile"));
    assert!(!app.settings.listed.format.contains(&"xml"));

    let _ = std::fs::remove_dir_all(&dir);
}
