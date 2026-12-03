//! 设置里「终端」一页的测试：默认 shell、位置、字体和字号、Meta 键。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::app::terminal::shells::ShellChoice;

/// Git Bash 的启动命令，与检测到的写法相同。
const GIT_BASH: &str = r#""C:\Program Files\Git\bin\bash.exe" --login -i"#;

/// 打开设置的终端页；检测到的 shell 换成固定的两个，结果不随测试机器变化。
fn terminal_settings(name: &str) -> (App, PathBuf) {
    let dir = search_folder(name);
    let mut app = app_with(&dir, false);
    app.config.terminal_enabled = Some(true);
    app.open_settings();
    app.terminal.shells = vec![
        ShellChoice {
            name: "zsh".to_owned(),
            command: "/bin/zsh".to_owned(),
        },
        ShellChoice {
            name: "Git Bash".to_owned(),
            command: GIT_BASH.to_owned(),
        },
    ];
    app.settings_show_page(SettingsPage::Terminal);
    paint(&mut app);
    (app, dir)
}

#[test]
fn the_default_shell_is_chosen_from_the_detected_shells_or_typed() {
    let (mut app, dir) = terminal_settings("settings-terminal-shell");
    assert_eq!(app.settings_layout().page, SettingsPage::Terminal);
    assert_eq!(app.settings.selected, Setting::TerminalShell);

    // 关闭再打开终端模块后，检测到的 shell 仍然列出。
    app.settings_toggle(Setting::TerminalModule);
    app.settings_toggle(Setting::TerminalModule);
    assert_eq!(app.terminal.shells.len(), 2);

    // 没有设置时是系统默认；检测到的 shell 以启动命令为副标题。
    app.settings_open_menu(Setting::TerminalShell);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::DefaultShell)
    );
    assert!(app.menu_checked(MenuCommand::DefaultShell(None)));
    let label = app.menu_label(MenuCommand::DefaultShell(None));
    assert_eq!(
        (label.title.as_str(), label.subtitle.as_deref()),
        ("系统默认", None)
    );
    let label = app.menu_label(MenuCommand::DefaultShell(Some(1)));
    assert_eq!(label.title, "Git Bash");
    assert_eq!(label.subtitle.as_deref(), Some(GIT_BASH));

    // 选中 Git Bash：写入启动命令，显示检测到的名字，「+」菜单里排在最前且不重复。
    app.run_menu_command(MenuCommand::DefaultShell(Some(1)));
    assert_eq!(app.config.terminal_shell.as_deref(), Some(GIT_BASH));
    assert_eq!(app.configured_shell().unwrap().name, "Git Bash");
    let names: Vec<String> = (app.terminal_shell_list().into_iter())
        .map(|shell| shell.name)
        .collect();
    assert_eq!(names, ["Git Bash", "zsh"]);
    app.settings_open_menu(Setting::TerminalShell);
    assert!(app.menu_checked(MenuCommand::DefaultShell(Some(1))));
    assert!(!app.menu_checked(MenuCommand::DefaultShellCustom));
    app.overlays.context_menu = None;

    // 自定义命令：输入框里是当前的命令，确认后写入；不在检测到的列表里时「自定义命令…」打勾。
    app.settings_open_menu(Setting::TerminalShell);
    app.run_menu_command(MenuCommand::DefaultShellCustom);
    let text = app.settings.editing.as_ref().map(|(_, field)| field.text());
    assert_eq!(text, Some(GIT_BASH));
    app.edit_field(|f| {
        f.select_all();
        f.insert("/usr/local/bin/fish -l")
    });
    paint(&mut app);
    app.settings_commit_field();
    assert_eq!(
        app.config.terminal_shell.as_deref(),
        Some("/usr/local/bin/fish -l")
    );
    assert!(app.settings.editing.is_none());
    app.settings_open_menu(Setting::TerminalShell);
    assert!(app.menu_checked(MenuCommand::DefaultShellCustom));

    // 选「系统默认」清除设置。
    app.run_menu_command(MenuCommand::DefaultShell(None));
    assert_eq!(app.config.terminal_shell, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_terminal_font_settings_are_separate_from_the_editor() {
    let (mut app, dir) = terminal_settings("settings-terminal-font");

    // 字号：未设置时显示默认字号；调整后只改终端，编辑区不变。
    let code = app.fonts.code;
    assert_eq!(app.setting_value(Setting::TerminalSize).0, code.to_string());
    app.settings_adjust(Setting::TerminalSize, true);
    assert_eq!(app.config.terminal_size, Some(code + 1.0));
    assert_eq!((app.fonts.terminal, app.fonts.code), (code + 1.0, code));
    assert_eq!(app.config.editor_size, None);

    // 字重：调整前随编辑区字重，不随界面字重；调整后只改终端，调回与编辑区相同的值也不再随
    // 编辑区字重变化。
    app.config.editor_font_weight = Some(500);
    app.config.ui_font_weight = Some(700);
    assert_eq!(app.setting_value(Setting::TerminalFontWeight).0, "500");
    app.settings_adjust(Setting::TerminalFontWeight, false);
    assert_eq!(app.config.terminal_font_weight, Some(400));
    assert_eq!(app.config.editor_font_weight, Some(500));
    app.settings_adjust(Setting::TerminalFontWeight, true);
    assert_eq!(app.config.terminal_font_weight, Some(500));
    app.settings_adjust(Setting::EditorFontWeight, true);
    assert_eq!(app.setting_value(Setting::TerminalFontWeight).0, "500");
    app.config.ui_font_weight = None;
    app.config.editor_font_weight = None;
    app.config.terminal_font_weight = None;

    // 字体：菜单的第一项是「跟随编辑器」，和编辑器字体一样先列出等宽字体。
    app.settings_open_menu(Setting::TerminalFont);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::Font(Setting::TerminalFont))
    );
    assert_eq!(app.menu_label(MenuCommand::FontDefault).title, "跟随编辑器");
    assert!(app.menu_checked(MenuCommand::FontDefault));
    app.overlays.context_menu = None;
    // 找不到的字体名：原因写在该行，取消后配置退回原值。
    app.settings_start_editing(Setting::TerminalFont);
    app.edit_field(|f| f.insert("Comic Sanz"));
    app.settings_commit_field();
    let error = app.settings.error.as_ref().map(|(setting, _)| *setting);
    assert_eq!(error, Some(Setting::TerminalFont));
    app.settings_cancel_field();
    assert_eq!(app.config.terminal_font, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_position_and_meta_key_are_chosen_from_menus() {
    let (mut app, dir) = terminal_settings("settings-terminal-choices");
    assert_eq!(
        Setting::TerminalTabPosition.control(),
        SettingControl::Choice
    );

    app.settings_open_menu(Setting::TerminalPosition);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::TerminalPosition)
    );
    assert!(app.menu_checked(MenuCommand::TerminalPosition(false)));
    app.run_menu_command(MenuCommand::TerminalPosition(true));
    assert_eq!(app.config.terminal_right, Some(true));
    assert!(app.terminal_right());

    app.settings_open_menu(Setting::TerminalTabPosition);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::TerminalTabPosition)
    );
    assert_eq!(
        app.menu_label(MenuCommand::TerminalTabPosition(false))
            .title,
        "顶部"
    );
    assert_eq!(
        app.menu_label(MenuCommand::TerminalTabPosition(true)).title,
        "右侧"
    );
    assert!(app.menu_checked(MenuCommand::TerminalTabPosition(false)));
    app.run_menu_command(MenuCommand::TerminalTabPosition(true));
    assert_eq!(app.config.terminal_vertical_tabs, Some(true));
    assert!(app.menu_checked(MenuCommand::TerminalTabPosition(true)));
    assert!(app.terminal_right());
    app.settings_open_menu(Setting::TerminalTabPosition);
    app.run_menu_command(MenuCommand::TerminalTabPosition(false));
    assert_eq!(app.config.terminal_vertical_tabs, Some(false));
    assert!(app.terminal_right());

    // 「Meta 键」只在 macOS 上列出。
    let listed = (app.settings_layout().row(Setting::TerminalOptionAsMeta)).is_some();
    assert_eq!(listed, cfg!(target_os = "macos"));
    if listed {
        app.settings_open_menu(Setting::TerminalOptionAsMeta);
        assert!(app.menu_checked(MenuCommand::OptionAsMeta(0)));
        app.run_menu_command(MenuCommand::OptionAsMeta(2));
        assert_eq!(
            app.config.option_as_meta,
            Some(winc_config::OptionAsMeta::Both)
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 配置文件里只改了字重（另一个窗口或手动修改）：重新加载字体，终端的文字按新的字重画。
#[test]
fn a_font_weight_edited_in_the_config_file_reloads_the_fonts() {
    use cpui_render::{Color, FontKind};
    let (mut app, dir) = terminal_settings("settings-terminal-weight-adopt");
    let mut renderer = Renderer::offscreen(60.0, 40.0, 1.0, Color::hex(0x000000)).unwrap();
    renderer.set_font_system(app.frame.fonts.clone());
    app.frame.renderer = Some(OffscreenRenderer::unpooled(renderer));
    app.apply_fonts().unwrap();
    let ink = |app: &mut App, kind: FontKind| {
        let renderer = app.frame.renderer.as_mut().unwrap();
        renderer.draw(|frame| {
            let all = frame.bounds();
            frame.text(
                Font::new(kind, 30.0),
                (5.0, 32.0),
                "H",
                Color::hex(0xffffff),
                all,
            );
        });
        let image = renderer.snapshot().unwrap();
        image.pixels.iter().map(|p| p & 0xff).sum::<u32>()
    };
    let (terminal, mono, ui) = (
        ink(&mut app, TERMINAL_FONT),
        ink(&mut app, FontKind::Mono),
        ink(&mut app, FontKind::Ui),
    );

    let mut config = app.config.clone();
    config.terminal_font_weight = Some(800);
    app.adopt_config(config);
    assert!(ink(&mut app, TERMINAL_FONT) > terminal);
    assert_eq!(ink(&mut app, FontKind::Mono), mono);

    // 界面字重只作用于界面文字；编辑区字重只作用于编辑区。
    let mut config = app.config.clone();
    config.ui_font_weight = Some(800);
    app.adopt_config(config);
    assert!(ink(&mut app, FontKind::Ui) > ui);
    assert_eq!(ink(&mut app, FontKind::Mono), mono);
    let mut config = app.config.clone();
    config.editor_font_weight = Some(800);
    app.adopt_config(config);
    assert!(ink(&mut app, FontKind::Mono) > mono);
    let _ = std::fs::remove_dir_all(&dir);
}
