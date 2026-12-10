//! 设置的语言服务器页：按语言列出的服务器、后台检查的结果、服务器菜单与自定义命令。

use winc_lsp::SERVERS;

use crate::app::input::context_menu::MenuEntry;

use super::*;

/// 用作测试服务器的脚本所在的目录与页面已打开的应用。
///
/// `PATH` 只含 `bin`，结果与本机安装的服务器无关；`tools` 为（程序名，脚本正文）。
fn lsp_settings_app(name: &str, tools: &[(&str, &str)]) -> (App, PathBuf, PathBuf) {
    let dir = sample_folder(name);
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for (tool, body) in tools {
        winc_backend::testing::write_script(&bin.join(tool), &format!("#!/bin/sh\n{body}\n"));
    }
    std::fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
    let mut app = app_with(&dir.join("main.rs"), false);
    app.config.lsp_enabled = Some(true);
    app.format.formatter = winc_editor::format::Formatter::with_vars(vec![(
        std::ffi::OsString::from("PATH"),
        bin.clone().into_os_string(),
    )]);
    (app, dir, bin)
}

/// 打开设置并显示语言服务器页；检查在绘制前开始，测试中在当前线程上完成。
fn show_page(app: &mut App) {
    app.open_settings();
    app.settings_show_page(SettingsPage::LanguageServices);
    app.track_lsp_settings();
}

fn lsp_row(app: &App, id: &'static str) -> crate::app::settings::FormatRow {
    app.settings
        .tool_row(Setting::LspCommand(id, 0))
        .unwrap()
        .clone()
}

/// 返回内置服务器 `name` 在服务器表中的序号。
fn server(name: &str) -> usize {
    SERVERS.iter().position(|s| s.name == name).unwrap()
}

/// 将正在编辑的命令换成 `text` 并提交。
fn set_command(app: &mut App, text: &str) {
    app.edit_field(|f| {
        f.select_all();
        f.delete(Unit::Char, false);
        f.insert(text)
    });
    app.settings_commit_field();
}

/// 验证服务器菜单：所用的服务器打勾，选其他内置服务器写入配置，选不配置时就会使用的服务器或
/// 「恢复默认」删除配置。
#[test]
fn lsp_menu_writes_other_servers_and_drops_the_default() {
    let (mut app, dir, bin) = lsp_settings_app(
        "lsp-settings-menu",
        &[
            ("pyright-langserver", "exit 1"),
            ("pylsp", "echo 'pylsp v1.12.0'"),
        ],
    );
    show_page(&mut app);
    app.settings.selected = Setting::LspCommand("python", 0);
    app.settings_open_menu(Setting::LspCommand("python", 0));
    let commands = |app: &App| -> Vec<MenuCommand> {
        menu_commands(app).into_iter().map(|(c, _)| c).collect()
    };
    let (based, pyright, pylsp) = (
        server("basedpyright-langserver"),
        server("pyright-langserver"),
        server("pylsp"),
    );
    let (ty, ruff) = (server("ty"), server("ruff"));
    assert_eq!(
        commands(&app),
        [
            MenuCommand::LspServerChoice(based),
            MenuCommand::LspServerChoice(pyright),
            MenuCommand::LspServerChoice(ty),
            MenuCommand::LspServerChoice(pylsp),
            MenuCommand::LspServerChoice(ruff),
            MenuCommand::ToolCustom,
            MenuCommand::LspAddServer,
            MenuCommand::ToolDisable,
        ]
    );
    assert!(app.menu_checked(MenuCommand::LspServerChoice(pyright)));
    assert!(!app.menu_checked(MenuCommand::LspServerChoice(based)));
    let plain = app.menu_label(MenuCommand::LspServerChoice(pylsp));
    assert_eq!((plain.title.as_str(), plain.subtitle), ("pylsp", None));
    let label = app.menu_label(MenuCommand::LspServerChoice(based));
    let missing = t!("menu-tool-not-installed", name = "basedpyright-langserver");
    assert_eq!(label.title, missing);
    assert_eq!(
        label.subtitle.as_deref(),
        Some("basedpyright-langserver --stdio")
    );

    app.run_menu_command(MenuCommand::LspServerChoice(pylsp));
    assert_eq!(app.config.lsp_commands["python"], ["pylsp"]);
    let row = lsp_row(&app, "python");
    let path = winc_editor::display_path(&bin.join("pylsp"), None);
    assert_eq!(row.tool, "pylsp");
    assert_eq!(row.detail, format!("{path} · pylsp v1.12.0"));

    app.settings_open_menu(Setting::LspCommand("python", 0));
    assert!(app.menu_checked(MenuCommand::LspServerChoice(pylsp)));
    assert!(commands(&app).contains(&MenuCommand::LspDefault));
    // 只在两组之间有分隔线：内置服务器；自定义命令、恢复默认和添加服务器。
    let entries = &app.overlays.context_menu.as_ref().unwrap().entries;
    let separators: Vec<_> = (entries.iter().enumerate())
        .filter(|(_, entry)| **entry == MenuEntry::Separator)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(separators, [5]);
    // 菜单右边与控件对齐，向左展开，不超出设置卡片。
    paint(&mut app);
    let layout = app.settings_layout();
    let row = layout.row(Setting::LspCommand("python", 0)).unwrap();
    let menu = app.popup().unwrap().levels[0].rect;
    assert_eq!(menu.right(), row.control.right());
    assert!(menu.right() <= row.row.right());
    app.run_menu_command(MenuCommand::LspServerChoice(pyright));
    assert!(!app.config.lsp_commands.contains_key("python"));

    app.settings_choose_lsp("python", 0, MenuCommand::LspServerChoice(pylsp));
    app.settings_choose_lsp("python", 0, MenuCommand::LspDefault);
    assert!(!app.config.lsp_commands.contains_key("python"));
    assert_eq!(lsp_row(&app, "python").tool, "pyright-langserver");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 验证自定义命令与格式化页的命令一样在行内填写：相对路径留在输入框中并说明原因，其余写入配置。
#[test]
fn lsp_custom_commands_are_edited_in_the_row() {
    let (mut app, dir, _) = lsp_settings_app(
        "lsp-settings-custom",
        &[("rust-analyzer", "echo 'rust-analyzer 1.83.0'")],
    );
    show_page(&mut app);
    app.settings_choose_lsp("rust", 0, MenuCommand::ToolCustom);
    assert!(matches!(
        &app.settings.editing,
        Some((Setting::LspCommand("rust", 0), _))
    ));

    set_command(&mut app, "tools/server --stdio");
    let error = (
        Setting::LspCommand("rust", 0),
        t!("lsp-command-relative").to_owned(),
    );
    assert_eq!(app.settings.error, Some(error));
    assert!(app.settings.editing.is_some());
    assert!(!app.config.lsp_commands.contains_key("rust"));
    paint(&mut app);

    // 找不到的程序同样保存，原因写在名称下方。
    set_command(&mut app, "/winc-missing/server --stdio");
    assert!(app.settings.editing.is_none());
    assert_eq!(app.focus, Focus::Settings);
    assert_eq!(
        app.config.lsp_commands["rust"],
        ["/winc-missing/server --stdio"]
    );
    let row = lsp_row(&app, "rust");
    assert_eq!(row.tool, t!("format-tool-custom"));
    assert_eq!(row.detail, "/winc-missing/server --stdio");
    // 说明行已写出命令，提醒中不再重复。
    assert_eq!(row.warning.as_deref(), Some(t!("lsp-command-missing")));

    // 清空即恢复按内置顺序选取。
    app.settings_start_editing(Setting::LspCommand("rust", 0));
    set_command(&mut app, "");
    assert!(!app.config.lsp_commands.contains_key("rust"));
    assert_eq!(lsp_row(&app, "rust").tool, "rust-analyzer");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 验证「添加语言…」：有内置服务器的语言弹出服务器菜单，未安装时可以移除；没有内置服务器的
/// 语言直接填写命令。
#[test]
fn lsp_languages_are_added_and_removed() {
    let (mut app, dir, _) = lsp_settings_app("lsp-settings-add", &[]);
    show_page(&mut app);
    assert!(app.settings.listed.lsp.is_empty());
    assert_eq!(
        app.settings_layout()
            .row(Setting::AddLspLanguage)
            .map(|r| r.setting),
        Some(Setting::AddLspLanguage)
    );
    // 有内置服务器的语言排在分隔线之前。
    let menu = app.lsp_language_menu();
    let index = |id: &str| (winc_syntax::languages().iter()).position(|l| l.id == id);
    let at = |id: &str| {
        let item = MenuEntry::Item(MenuCommand::Language(index(id).unwrap()), true);
        menu.iter().position(|entry| *entry == item).unwrap()
    };
    let split = (menu.iter()).position(|entry| *entry == MenuEntry::Separator);
    assert!(at("lua") < split.unwrap() && split.unwrap() < at("json"));

    app.settings_add_lsp_language(winc_syntax::find("lua").unwrap());
    assert_eq!(app.settings.listed.lsp, [("lua", 0)]);
    let row = lsp_row(&app, "lua");
    assert_eq!(row.tool, "lua-language-server");
    assert_eq!(row.warning.as_deref(), Some(t!("lsp-missing")));
    assert_eq!(row.removal, Some(MenuCommand::ToolRemove));
    assert!(
        menu_commands(&app)
            .iter()
            .any(|(c, _)| *c == MenuCommand::ToolRemove)
    );
    app.run_menu_command(MenuCommand::ToolRemove);
    assert!(app.settings.listed.lsp.is_empty());
    assert_eq!(app.settings.selected, Setting::AddLspLanguage);

    app.settings_add_lsp_language(winc_syntax::find("json").unwrap());
    assert!(matches!(
        &app.settings.editing,
        Some((Setting::LspCommand("json", 0), _))
    ));
    let row = lsp_row(&app, "json");
    assert!(row.unset);
    assert_eq!(row.detail, t!("settings-lsp-no-server"));
    paint(&mut app);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 验证同时运行的服务器：主服务器的菜单添加一行并弹出它的菜单，选定后与主服务器一起写入配置；
/// 移除后只剩不配置时就会使用的服务器，配置随之删除。
#[test]
fn lsp_additional_servers_are_added_and_removed() {
    let (mut app, dir, _) = lsp_settings_app(
        "lsp-settings-extra",
        &[
            ("pyright-langserver", "exit 1"),
            ("ruff", "echo 'ruff 0.8.0'"),
        ],
    );
    show_page(&mut app);
    app.settings_choose_lsp("python", 0, MenuCommand::LspAddServer);
    assert_eq!(app.settings.listed.lsp, [("python", 0), ("python", 1)]);
    assert_eq!(
        lsp_row(&app, "python").removal,
        Some(MenuCommand::ToolDisable)
    );
    let extra = app
        .settings
        .tool_row(Setting::LspCommand("python", 1))
        .unwrap();
    assert!(extra.unset && extra.removal == Some(MenuCommand::ToolRemove));
    assert_eq!(extra.detail, t!("settings-lsp-extra-unset"));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|menu| &menu.target),
        Some(MenuTarget::LspServer("python", 1))
    ));

    app.run_menu_command(MenuCommand::LspServerChoice(server("ruff")));
    assert_eq!(
        app.config.lsp_commands["python"],
        ["pyright-langserver --stdio", "ruff server"]
    );
    let extra = app
        .settings
        .tool_row(Setting::LspCommand("python", 1))
        .unwrap();
    assert_eq!(extra.tool, "ruff");

    app.settings_choose_lsp("python", 1, MenuCommand::ToolRemove);
    assert!(!app.config.lsp_commands.contains_key("python"));
    assert_eq!(app.settings.listed.lsp, [("python", 0)]);
    assert_eq!(app.settings.selected, Setting::LspCommand("python", 0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 没有内置服务器的语言清空主服务器时，由下一个服务器接替，同时运行的服务器不随之删除。
#[test]
fn clearing_a_custom_primary_keeps_the_other_servers() {
    let (mut app, dir, _) = lsp_settings_app("lsp-settings-clear-primary", &[]);
    show_page(&mut app);
    let commands = vec!["/opt/a-ls".to_owned(), "/opt/b-ls".to_owned()];
    app.config.lsp_commands.insert("json".into(), commands);
    app.settings_commit_lsp("json", 0, None);
    assert_eq!(app.config.lsp_commands["json"], ["/opt/b-ls"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 验证「编辑服务器设置…」：按找到的程序命名，在配置文件中写入只含空 `settings` 的一项，打开
/// 配置文件并把光标放在 `settings` 的 `{}` 之间。
#[test]
fn lsp_server_settings_open_in_the_settings_file() {
    let (mut app, dir, _) = lsp_settings_app("lsp-settings-edit", &[("my-ls", "exit 0")]);
    let path = dir.join("config.json");
    app.store.config_path = Some(path.clone());
    let command = vec!["my-ls --stdio".to_owned()];
    app.config.lsp_commands.insert("python".into(), command);
    show_page(&mut app);
    app.settings.selected = Setting::LspCommand("python", 0);
    app.settings_open_menu(Setting::LspCommand("python", 0));
    shoot_if_asked(&mut app, "lsp-server-settings-menu");
    app.run_menu_command(MenuCommand::LspServerSettings);
    shoot_if_asked(&mut app, "lsp-server-settings-file");
    assert_eq!(app.config.lsp_servers.keys().collect::<Vec<_>>(), ["my-ls"]);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(path.as_path()));
    let (from, to) = (doc.selection.from(), doc.selection.to());
    let rope = doc.text().rope().unwrap();
    assert_eq!(from, to);
    assert_eq!(
        rope.slice(from - 13..from + 1).to_string(),
        "\"settings\": {}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
