//! 外观设置的测试：字体、主题、配色和背景图。

use super::*;

/// 当前配色是否为 `dark` 外观列表中的第 `i` 个主题。
pub(super) fn shows_theme(app: &App, dark: bool, i: usize) -> bool {
    Arc::ptr_eq(&app.palette, &app.themes.list(dark)[i].palette)
}

#[test]
fn custom_themes_apply_at_startup_and_wrap_in_settings() {
    let dir = std::env::temp_dir().join(format!("winc-theme-grid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (mode, dark) in [("light", false), ("dark", true)] {
        for i in 0..24 {
            let id = format!("{mode}-{i:02}");
            let name = if i == 23 {
                id.repeat(40)
            } else {
                format!("Custom {id}")
            };
            let text =
                format!(r##"{{"dark":{dark},"name":"{name}","colors":{{"frame":"#123456"}}}}"##);
            std::fs::write(dir.join(format!("{id}.json")), text).unwrap();
        }
    }
    let (themes, problems) = Themes::load(Some(&dir));
    std::fs::remove_dir_all(dir).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    let themes = Arc::new(themes);

    for (mode, dark, setting) in [
        ("light", false, Setting::LightTheme),
        ("dark", true, Setting::DarkTheme),
    ] {
        let (config, problems) = Config::parse(&format!(
            r#"{{"theme":"{mode}","lightTheme":"light-00","darkTheme":"dark-00"}}"#
        ));
        assert!(problems.is_empty(), "{problems:?}");
        let fonts = FontSystem::new(&font_set(&config)).unwrap();
        let mut app = App::new(
            Editor::default(),
            None,
            Bench::from_env(),
            config,
            fonts,
            Arc::clone(&themes),
        );
        let list = themes.list(dark);
        let first_id = format!("{mode}-00");
        let first = themes.index(dark, Some(&first_id));
        assert_eq!(list[first].id, first_id);
        assert!(Arc::ptr_eq(&app.palette, &list[first].palette));
        assert_eq!(app.palette.frame_bg, Color::hex(0x123456));
        app.frame.renderer = Some(offscreen(&app, SIZE, SCALE));
        app.measure_fonts();
        paint(&mut app);

        app.open_settings();
        app.settings.motion = None;
        app.settings_show_page(SettingsPage::Appearance);
        let layout = app.settings_layout();
        let [row, next] = layout
            .rows
            .windows(2)
            .find(|rows| rows[0].setting == setting)
            .unwrap()
        else {
            unreachable!();
        };
        let last = list.len() - 1;
        let last_tile = theme_tile(row.control, last);
        assert!(last_tile.y > theme_tile(row.control, first).y);
        assert!(last_tile.bottom() <= row.row.bottom());
        assert!(row.row.bottom() <= next.row.y);
        assert!(layout.max_scroll() > 0.0);

        for i in 0..list.len() {
            let part = SettingsPart::NamedTheme(dark, i);
            let (_, y) = settings_point(&app, part);
            let middle = layout.body.y + layout.body.h / 2.0;
            app.settings_scroll_by(middle - y);
            let (x, y) = settings_point(&app, part);
            assert_eq!(app.settings_part_at(x, y), Some(part), "{mode} {i}");
        }
        paint(&mut app);
        let (x, y) = settings_point(&app, SettingsPart::NamedTheme(dark, last));
        click(&mut app, (x, y));
        let id = if dark {
            &app.config.dark_theme
        } else {
            &app.config.light_theme
        };
        assert_eq!(id.as_deref(), Some(list[last].id.as_ref()));
        assert!(Arc::ptr_eq(&app.palette, &list[last].palette));

        app.settings_step(false);
        assert_eq!(app.theme_slot(dark), last - 1);
        app.settings_step(true);
        app.settings_step(true);
        assert_eq!(app.theme_slot(dark), last);
        assert!(Arc::ptr_eq(&app.palette, &list[last].palette));
        let (x, y) = settings_point(&app, SettingsPart::NamedTheme(dark, last));
        assert_eq!(
            app.settings_part_at(x, y),
            Some(SettingsPart::NamedTheme(dark, last))
        );

        app.close_settings();
        app.settings.motion = None;
        app.state.setup_pending = true;
        paint(&mut app);
        let (control, _) = app
            .hits
            .start
            .iter()
            .find(|(_, action)| *action == StartAction::Theme)
            .unwrap();
        assert!(control.x >= app.layout.editor.x);
        let at = (control.x + control.w / 2.0, control.y + control.h / 2.0);
        click(&mut app, at);
        assert_eq!(
            app.overlays.context_menu.as_ref().unwrap().target,
            MenuTarget::NamedTheme(dark)
        );
        let expected: Vec<_> = (0..list.len())
            .map(|i| (MenuCommand::NamedTheme(dark, i), true))
            .collect();
        assert_eq!(menu_commands(&app), expected);
        let command = MenuCommand::NamedTheme(dark, first);
        assert_eq!(app.menu_label(command).title, format!("Custom {first_id}"));
        app.run_menu_command(command);
        assert!(Arc::ptr_eq(&app.palette, &list[first].palette));
    }
}

#[test]
fn theme_reload_clears_hover_and_closes_the_old_theme_menu() {
    use crate::app::input::context_menu::MenuTarget;

    let root = sample_folder("theme-reload-settings");
    let dir = root.join("themes");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("custom.json"), r#"{"dark":true}"#).unwrap();
    let (themes, problems) = Themes::load(Some(&dir));
    assert!(problems.is_empty());
    let mut app = blank_app(true);
    app.reload_themes(Arc::new(themes));
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    let index = app.themes.list(true).len() - 1;
    app.open_context_menu(MenuTarget::NamedTheme(true), (0.0, 0.0));
    assert!(app.popup().is_some());
    app.settings.hover = Some(SettingsPart::NamedTheme(true, index));
    app.settings.scroll = f32::MAX;

    app.reload_themes(Arc::new(Themes::built_in()));
    assert!(app.settings.open);
    assert!(app.settings.hover.is_none());
    assert!(app.overlays.context_menu.is_none());
    assert!(app.settings.scroll <= app.settings_layout().max_scroll());
    app.set_named_theme(true, index);
    assert!(app.config.dark_theme.is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn font_size_keys_change_the_editor_font_size_and_reset() {
    let dir = search_folder("zoom");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    let ui = app.fonts.ui;

    app.step_font_size(Some(true));
    assert_eq!(app.config.editor_size, Some(CODE_FONT + 1.0));
    assert_eq!(app.fonts.code, CODE_FONT + 1.0);
    // 界面字号保持不变。
    assert_eq!(app.fonts.ui, ui);

    app.step_font_size(Some(false));
    app.step_font_size(Some(false));
    assert_eq!(app.fonts.code, CODE_FONT - 1.0);

    // ⌘0 还原：配置中不再记录字号。
    app.step_font_size(None);
    assert_eq!(app.config.editor_size, None);
    assert_eq!(app.fonts.code, CODE_FONT);

    // 已达上限时再放大：字号不变，并在状态栏提示。
    app.config.editor_size = Some(*Config::EDITOR_SIZE_RANGE.end());
    app.step_font_size(Some(true));
    assert_eq!(
        app.config.editor_size,
        Some(*Config::EDITOR_SIZE_RANGE.end())
    );
    assert!(
        app.status
            .message
            .as_deref()
            .is_some_and(|m| m.contains("无法继续调整"))
    );
    // 测试中没有配置文件路径，不会写入用户的配置。
    assert!(app.store.config_path.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_font_name_is_checked_and_can_be_abandoned() {
    let dir = search_folder("settings-font");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_start_editing(Setting::EditorFont);
    assert_eq!(app.focus, Focus::Setting);

    app.edit_field(|f| {
        f.select_all();
        f.insert("绝对不存在的字体 ZZZ")
    });
    app.settings_commit_field();

    // 字体找不到：按 ↩ 提交时停留在输入框并显示错误，配置退回原值。
    assert!(app.settings.editing.is_some());
    assert_eq!(
        app.settings.error,
        Some((
            Setting::EditorFont,
            "未安装字体「绝对不存在的字体 ZZZ」".to_owned()
        ))
    );

    // 字体列表中逐个检查，写明第一个找不到的字体（第一项是系统中已安装的任一字族）。
    if let Some(family) = cpui_render::installed_fonts().first() {
        let list = format!("{}, 绝对不存在的字体 ZZZ, 另一个 YYY", family.name);
        app.edit_field(|f| {
            f.select_all();
            f.insert(&list)
        });
        app.settings_commit_field();
        assert!(app.settings.editing.is_some());
        assert_eq!(
            app.settings.error.as_ref().map(|e| e.1.as_str()),
            Some("未安装字体「绝对不存在的字体 ZZZ」")
        );
    }

    // 找得到但画不出字形的字体（例如字形只放在 `hvgl` 表中）同样不能提交：渲染层会静默改用
    // 默认字体，界面字体设成这种字体时所有文字都是空白。
    let font = dir.join("hvgl.ttf");
    let mut data = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    data.extend(b"hvgl");
    data.extend([0, 0, 0, 0, 0, 0, 0, 28, 0, 0, 0, 0]);
    std::fs::write(&font, data).unwrap();
    let path = font.to_string_lossy().into_owned();
    app.edit_field(|f| {
        f.select_all();
        f.insert(&path)
    });
    app.settings_commit_field();
    assert!(app.settings.editing.is_some());
    assert_eq!(
        app.settings.error,
        Some((
            Setting::EditorFont,
            format!("不支持字体「{path}」的字形格式")
        ))
    );

    // 配置中原本就是用不了的字体（例如手动改了配置文件）：打开设置、换到该页时在该行写明原因。
    app.settings_cancel_field();
    app.close_settings();
    app.config.editor_font = Some(path.clone());
    app.open_settings();
    assert_eq!(app.settings.error, None, "第一页上没有编辑器字体");
    app.settings_show_page(SettingsPage::Editor);
    assert!(matches!(
        &app.settings.error,
        Some((Setting::EditorFont, _))
    ));
    app.close_settings();
    app.config.editor_font = None;
    app.open_settings();
    app.settings_start_editing(Setting::EditorFont);
    app.edit_field(|f| {
        f.select_all();
        f.insert("绝对不存在的字体 ZZZ")
    });

    // Esc 只放弃本次输入，浮层保持打开，焦点回到浮层。
    app.settings_cancel_field();
    assert!(app.settings.open);
    assert!(app.settings.editing.is_none());
    assert_eq!(app.focus, Focus::Settings);
    assert_eq!(app.config.editor_font, None);

    // 输入到一半就关闭浮层：不完整的名称不保留在配置中。
    app.settings_start_editing(Setting::EditorFont);
    app.edit_field(|f| {
        f.select_all();
        f.insert("JetB")
    });
    assert_eq!(app.config.editor_font.as_deref(), Some("JetB"));
    app.close_settings();
    assert_eq!(app.config.editor_font, None);
    assert_eq!(app.focus, Focus::Editor);

    // 再次打开：从第一页的顶部开始。
    app.open_settings();
    assert_eq!(app.settings.selected, Setting::Language);
    assert_eq!(app.settings_layout().page, SettingsPage::General);
    assert_eq!(app.settings.scroll, 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_font_can_be_chosen_from_the_menu() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    use crate::layout::{SettingsPart, font_menu_button};

    let dir = search_folder("settings-font-menu");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(Setting::EditorFont.page());
    paint(&mut app);

    // 点输入框右端的按钮弹出字体菜单；点其余位置仍是输入框。
    let row = *app.settings_layout().row(Setting::EditorFont).unwrap();
    let button = font_menu_button(row.control);
    let (x, y) = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    assert_eq!(
        app.settings_part_at(x, y),
        Some(SettingsPart::FontMenu(Setting::EditorFont))
    );
    assert_eq!(
        app.settings_part_at(button.x - 4.0, y),
        Some(SettingsPart::Field(Setting::EditorFont))
    );
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::Font(Setting::EditorFont))
    );
    assert!(app.settings.editing.is_none());
    assert!(app.menu_checked(MenuCommand::FontDefault));
    app.overlays.context_menu = None;
    paint(&mut app);

    // 编辑器字体直接列出已安装的常用编程字体和当前的字体，界面字体直接列出常用界面字体，其余
    // 字体在子菜单里。
    use crate::app::input::context_menu::{COMMON_FONTS, COMMON_UI_FONTS, MenuEntry, font_menu};
    let fonts = cpui_render::installed_fonts();
    let listed = |setting, current| {
        (font_menu(setting, current).iter())
            .filter(|entry| matches!(entry, MenuEntry::Item(MenuCommand::Font(_), _)))
            .count()
    };
    let count = |list: &[&str]| {
        (fonts.iter())
            .filter(|family| list.contains(&family.name.as_str()))
            .count()
    };
    let common = count(COMMON_FONTS);
    assert_eq!(listed(Setting::UiFont, None), count(COMMON_UI_FONTS));
    assert_eq!(listed(Setting::EditorFont, None), common);
    if let Some(family) = fonts
        .iter()
        .find(|f| !COMMON_FONTS.contains(&f.name.as_str()))
    {
        let current = format!("{}, Menlo", family.name);
        assert_eq!(listed(Setting::EditorFont, Some(&current)), common + 1);
    }

    #[cfg(target_os = "macos")]
    {
        // 选中后立刻生效并写入配置，再选「系统默认」清除。
        let menlo = fonts.iter().position(|f| f.name == "Menlo").unwrap();
        app.settings_open_menu(Setting::EditorFont);
        app.run_menu_command(MenuCommand::Font(menlo));
        assert_eq!(app.config.editor_font.as_deref(), Some("Menlo"));
        assert_eq!(app.settings.error, None);

        app.settings_open_menu(Setting::EditorFont);
        assert!(app.menu_checked(MenuCommand::Font(menlo)));

        // 「后备字体」中点击一项加到列表末尾并打勾；换第一个字体时保留后备字体；再点一次移去。
        let index = |name: &str| fonts.iter().position(|f| f.name == name).unwrap();
        let (monaco, hiragino) = (index("Monaco"), index("Hiragino Sans GB"));
        app.run_menu_command(MenuCommand::FallbackFont(hiragino));
        assert_eq!(
            app.config.editor_font.as_deref(),
            Some("Menlo, Hiragino Sans GB")
        );
        app.settings_open_menu(Setting::EditorFont);
        assert!(app.menu_checked(MenuCommand::FallbackFont(hiragino)));
        assert!(!app.menu_checked(MenuCommand::FallbackFont(menlo)));
        app.run_menu_command(MenuCommand::Font(monaco));
        assert_eq!(
            app.config.editor_font.as_deref(),
            Some("Monaco, Hiragino Sans GB")
        );
        // 再选一次同一个字体：后备字体不变。
        app.settings_open_menu(Setting::EditorFont);
        app.run_menu_command(MenuCommand::Font(monaco));
        assert_eq!(
            app.config.editor_font.as_deref(),
            Some("Monaco, Hiragino Sans GB")
        );
        app.settings_open_menu(Setting::EditorFont);
        app.run_menu_command(MenuCommand::FallbackFont(hiragino));
        assert_eq!(app.config.editor_font.as_deref(), Some("Monaco"));

        app.settings_open_menu(Setting::EditorFont);
        app.run_menu_command(MenuCommand::FontDefault);
        assert_eq!(app.config.editor_font, None);
        // 系统默认字体时「后备字体」仍是最后一项，但要先选择字体，各项不可用。
        use crate::app::input::context_menu::{MenuEntry, fallback_font_menu, font_menu};
        assert!(matches!(
            font_menu(Setting::EditorFont, None).last(),
            Some(MenuEntry::Submenu(title, _)) if title == "后备字体"
        ));
        let entries = fallback_font_menu(None);
        assert!(!entries.is_empty());
        assert!(
            entries
                .iter()
                .all(|e| matches!(e, MenuEntry::Item(_, false)))
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// 跟随系统时界面随系统的外观切换深浅；固定了深浅时不随系统变化。
#[test]
fn only_a_theme_following_the_system_changes_with_it() {
    let mut app = blank_app(true);
    app.set_theme_choice(ThemeChoice::Auto);
    app.system_theme_changed(Theme::Light);
    assert!(!app.palette.dark);
    app.system_theme_changed(Theme::Dark);
    assert!(app.palette.dark);

    app.set_theme_choice(ThemeChoice::Light);
    app.system_theme_changed(Theme::Dark);
    assert!(!app.palette.dark);
}

/// 各档字重的截图：`cargo test -p winc-app shoot_font_weights -- --ignored`。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_font_weights() {
    let dir = sample_folder("settings-font-weights");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.run(Command::Insert("// 字重 weight 0123 fn main() {}\n".into()));
    for weight in [300, 400, 500, 600, 700] {
        app.config.ui_font_weight = Some(weight);
        app.apply_fonts().unwrap();
        shoot(&mut app, &format!("font-weight-{weight}"));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 截取带背景图的界面：图片取环境变量 `WINC_BACKGROUND`，每套主题各截主界面、文件面板、设置
/// 和各显示方式。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_background_image() {
    let Some(image) = std::env::var_os("WINC_BACKGROUND") else {
        return;
    };
    let dir = sample_folder("shoot-background");
    let themes = [
        (false, None, "light"),
        (true, None, "dark"),
        (false, Some("veil-snow"), "snow"),
        (true, Some("veil-night"), "night"),
    ];
    for (dark, id, name) in themes {
        for opacity in [30.0, 60.0, 100.0] {
            let mut app = app_with(&dir.join("src/main.rs"), dark);
            app.config.ui_background_image = Some(image.to_string_lossy().into_owned());
            app.config.ui_background_opacity = Some(opacity);
            if dark {
                app.config.dark_theme = id.map(str::to_owned);
            } else {
                app.config.light_theme = id.map(str::to_owned);
            }
            let theme = if dark { Theme::Dark } else { Theme::Light };
            app.set_theme(theme);
            paint(&mut app);
            app.wait_for_wallpaper();
            shoot(&mut app, &format!("background-{name}-{opacity}"));
            if opacity > 30.0 {
                continue;
            }
            app.open_picker();
            shoot(&mut app, &format!("background-{name}-picker"));
            app.close_picker();
            app.open_settings();
            shoot(&mut app, &format!("background-{name}-settings"));
            app.close_settings();
            for (i, fit) in winc_config::BackgroundFit::ALL.into_iter().enumerate() {
                app.set_background_fit(fit);
                paint(&mut app);
                app.wait_for_wallpaper();
                shoot(&mut app, &format!("background-{name}-fit-{i}"));
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 新建主题时用于测试的配置目录：`config.json` 放在临时目录中，主题目录在它旁边。
///
/// 外观固定为浅色：跟随系统时，系统为深色外观的机器上选用浅色主题不改变当前的配色。
fn theme_app(name: &str) -> (App, PathBuf) {
    let root = std::env::temp_dir().join(format!("winc-new-theme-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let config = root.join("config.json");
    std::fs::write(&config, "{}").unwrap();
    let mut app = blank_app(false);
    app.set_theme_choice(winc_config::ThemeChoice::Light);
    app.store.config_path = Some(config);
    (app, root)
}

/// 当前标签是否为文件 `file`：两边都取规范路径，不受符号链接和 Windows 的 `\\?\` 前缀影响。
fn shows_file(app: &App, file: &Path) -> bool {
    let path = app.editor.active().and_then(|doc| doc.path.as_deref());
    let canonical = |path: &Path| std::fs::canonicalize(path).ok();
    path.and_then(canonical)
        .is_some_and(|path| Some(path) == canonical(file))
}

/// 打开「外观」页，把 `part` 所在的一行滚到可见处后点击它。
fn click_appearance(app: &mut App, part: SettingsPart) {
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Appearance);
    if let SettingsPart::Action(setting) = part {
        let layout = app.settings_layout();
        let row = layout.row(setting).unwrap().row;
        app.settings.scroll = (row.y - layout.body.y).clamp(0.0, layout.max_scroll());
    }
    paint(app);
    let point = settings_point(app, part);
    click(app, point);
}

#[test]
fn a_new_theme_starts_from_the_current_one_and_opens_its_file() {
    let (mut app, root) = theme_app("create");
    // 「晴空」推算后另有调整：新主题写出全部基本颜色并继承它，配色与它相同。
    let sky = app.themes.index_of(false, "sky").unwrap();
    app.set_named_theme(false, sky);
    let source = Arc::clone(&app.palette);
    click_appearance(&mut app, SettingsPart::Action(Setting::NewTheme(false)));

    let file = root.join("themes/my-theme.json");
    let text = std::fs::read_to_string(&file).unwrap();
    for key in [
        "\"base\": \"sky\"",
        "\"textMuted\"",
        "\"brightWhite\"",
        "\"conflict\"",
    ] {
        assert!(text.contains(key), "{key}\n{text}");
    }
    assert_eq!(app.config.light_theme.as_deref(), Some("my-theme"));
    let index = app.themes.index_of(false, "my-theme").unwrap();
    assert!(shows_theme(&app, false, index));
    assert_eq!(*app.palette, *source);
    assert!(!app.settings.open);
    assert!(shows_file(&app, &file));

    // 再建一套：从刚选用的主题开始，文件名和显示名加上序号，不覆盖已有的文件。
    click_appearance(&mut app, SettingsPart::Action(Setting::NewTheme(false)));
    let second = app.themes.index_of(false, "my-theme-2").unwrap();
    assert!(shows_theme(&app, false, second));
    assert_eq!(app.themes.list(false)[second].name(), "我的主题 2");
    assert_eq!(*app.palette, *source);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);

    // 深色一组下面的按钮以深色主题为起点，新主题归入深色列表。
    click_appearance(&mut app, SettingsPart::Action(Setting::NewTheme(true)));
    assert!(app.themes.index_of(true, "my-theme-3").is_some());
    assert_eq!(app.config.dark_theme.as_deref(), Some("my-theme-3"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn deleting_a_custom_theme_confirms_the_file_and_persists_the_fallback() {
    use winit::keyboard::{Key, NamedKey};

    use crate::app::input::context_menu::{MenuCommand, MenuTarget};

    let (mut app, root) = theme_app("delete");
    app.new_theme(true);
    app.set_named_theme(false, 1);
    app.new_theme(false);
    assert_ne!(app.palette, app.themes.list(false)[0].palette);
    app.run_action(crate::keymap::Action::SplitRight);
    assert!(app.editor.panes.is_split());
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);
    let dir = root.join("themes");
    let file = dir.join("my-theme-2.json");
    let edited_tab = app.editor.active().unwrap().id;
    let index = app.theme_slot(false);
    let builtin = settings_point(&app, SettingsPart::NamedTheme(false, 0));
    assert_eq!(
        app.settings_part_at(builtin.0, builtin.1),
        Some(SettingsPart::NamedTheme(false, 0))
    );
    app.context_click(builtin.0, builtin.1);
    assert!(app.overlays.context_menu.is_none());
    let point = settings_point(&app, SettingsPart::NamedTheme(false, index));
    app.context_click(point.0, point.1);
    assert_eq!(
        menu_commands(&app),
        [
            (MenuCommand::EditTheme, true),
            (MenuCommand::Reveal, true),
            (MenuCommand::DeleteTheme, true),
        ]
    );
    app.run_menu_command(MenuCommand::DeleteTheme);
    let alert = app.overlays.alert.as_ref().unwrap();
    assert!(alert.buttons[0].destructive);
    assert!(alert.message.contains("我的主题 2"));
    assert!(alert.detail.contains("my-theme-2.json"));
    shoot_if_asked(&mut app, "custom-theme-delete-confirm");
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.focus, Focus::Settings);
    assert!(file.is_file());
    assert_eq!(app.config.light_theme.as_deref(), Some("my-theme-2"));

    app.open_context_menu(MenuTarget::ThemeFile(false, index), point);
    app.run_menu_command(MenuCommand::DeleteTheme);
    // 等待确认时新增一个排在前面的主题，原来的下标现在指向另一个文件。
    std::fs::write(dir.join("another.json"), "{}").unwrap();
    let (themes, problems) = Themes::load(Some(&dir));
    assert!(problems.is_empty());
    app.reload_themes(Arc::new(themes));
    assert_ne!(app.theme_slot(false), index);
    app.trash = |path| std::fs::rename(path, path.with_extension("trashed"));
    app.alert_key(&Key::Named(NamedKey::Enter), false);
    assert!(file.with_extension("trashed").is_file());
    assert!(app.overlays.alert.is_none());
    assert!(app.settings.open);
    assert_eq!(app.focus, Focus::Settings);
    assert!(app.editor.documents.iter().all(|doc| doc.id != edited_tab));
    assert!(
        app.editor
            .panes
            .others
            .iter()
            .all(|pane| !pane.tabs.contains(&edited_tab))
    );
    assert!(app.themes.index_of(false, "my-theme-2").is_none());
    assert!(app.themes.index_of(false, "another").is_some());
    assert_eq!(app.config.light_theme, None);
    assert_eq!(app.theme_slot(false), 0);
    assert_eq!(*app.palette, *app.themes.list(false)[0].palette);
    assert_eq!(app.config.dark_theme.as_deref(), Some("my-theme"));

    let (saved, problems) =
        Config::parse(&std::fs::read_to_string(root.join("config.json")).unwrap());
    assert!(problems.is_empty());
    assert_eq!(saved.light_theme, None);
    assert_eq!(saved.dark_theme.as_deref(), Some("my-theme"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn deleting_a_custom_theme_keeps_the_selection_on_failure_or_when_unused() {
    let (mut app, root) = theme_app("delete-error");
    app.new_theme(true);
    let file = app.theme_file(true, app.theme_slot(true)).unwrap();
    app.trash = |_| Err(std::io::Error::other("test trash failure"));
    app.delete_theme(&file);
    assert!(file.is_file());
    assert!(app.notices.text().unwrap().contains("test trash failure"));
    assert!(app.themes.index_of(true, "my-theme").is_some());
    assert_eq!(app.config.dark_theme.as_deref(), Some("my-theme"));
    app.set_named_theme(true, 1);
    let selected = app.config.dark_theme.clone();
    app.trash = |path| std::fs::rename(path, path.with_extension("trashed"));
    app.delete_theme(&file);
    assert!(file.with_extension("trashed").is_file());
    assert!(app.themes.index_of(true, "my-theme").is_none());
    assert_eq!(app.config.dark_theme, selected);
    assert_eq!(*app.palette, *app.themes.list(true)[1].palette);

    // 确认前文件已在外部被删时，刷新主题列表并保留当前配置。
    app.new_theme(true);
    let gone = app.theme_file(true, app.theme_slot(true)).unwrap();
    let gone_id = app.config.dark_theme.clone();
    std::fs::remove_file(&gone).unwrap();
    app.delete_theme(&gone);
    assert_eq!(app.notices.kind(), Some(NoticeKind::Error));
    assert!(
        app.themes
            .index_of(true, gone_id.as_deref().unwrap())
            .is_none()
    );
    assert_eq!(app.config.dark_theme, gone_id);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn deleting_a_custom_theme_for_the_other_appearance_preserves_unsaved_edits() {
    let (mut app, root) = theme_app("delete-inactive");
    app.new_theme(false);
    app.new_theme(true);
    app.run(Command::Insert("// unsaved".to_owned()));
    let id = app.editor.active().unwrap().id;
    assert!(app.editor.active().unwrap().is_dirty());
    app.set_theme_choice(winc_config::ThemeChoice::Light);
    let light = Arc::clone(&app.palette);
    app.trash = |path| std::fs::rename(path, path.with_extension("trashed"));
    let file = app.theme_file(true, app.theme_slot(true)).unwrap();
    app.delete_theme(&file);
    assert_eq!(app.config.dark_theme, None);
    assert_eq!(app.config.light_theme.as_deref(), Some("my-theme"));
    assert_eq!(app.palette, light);
    assert!(
        app.editor
            .documents
            .iter()
            .any(|doc| doc.id == id && doc.is_dirty())
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn vscode_theme_preview_cancel_save_copy_and_replace() {
    let (mut app, root) = theme_app("vscode-import");
    let path = root.join("source.jsonc");
    let write_source = |background: &str| {
        let text = r##"{"name":"Evening","type":"dark","colors":{"editor.background":"BACKGROUND","editor.foreground":"#eee","editor.selectionBackground":"#677990"},"tokenColors":[
            {"scope":"comment","settings":{"foreground":"#86a68b"}},
            {"scope":"keyword","settings":{"foreground":"#ec9aaf"}},
            {"scope":"entity.name.function","settings":{"foreground":"#f1cb83"}},
            {"scope":"string","settings":{"foreground":"#a5d6cf","fontStyle":"italic"}}
        ]}"##;
        std::fs::write(&path, text.replace("BACKGROUND", background)).unwrap();
    };
    write_source("#24334a");
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Appearance);
    let original = app.palette.clone();
    shoot_if_asked(&mut app, "vscode-theme-import-entry");
    app.settings.theme_sources = vec![crate::theme::vscode::Source {
        name: "Evening".to_owned(),
        extension: "example.colors".to_owned(),
        path: path.clone(),
        dark: true,
    }];
    app.open_context_menu(MenuTarget::ImportTheme, (0.0, 0.0));
    assert_eq!(app.menu_label(MenuCommand::ImportTheme(0)).title, "Evening");
    app.run_menu_command(MenuCommand::ImportTheme(0));
    assert!(app.settings.theme_preview.is_some());
    assert_eq!(app.palette, original);
    assert!(!root.join("themes").exists());
    shoot_if_asked(&mut app, "vscode-theme-import-preview");
    click_appearance(&mut app, SettingsPart::Action(Setting::CancelTheme));
    assert_eq!(app.palette, original);
    assert!(!root.join("themes").exists());

    // 预览期间关闭设置，同步清除预览行状态并把选中项复位到导入入口。
    app.on_picked(Pick::ImportTheme, Some(path.clone()));
    assert!(app.settings.listed.theme_import.is_some());
    assert_eq!(app.settings.selected, Setting::ThemePreview);
    app.close_settings();
    assert_eq!(app.settings.listed.theme_import, None);
    assert_eq!(app.settings.selected, Setting::ImportTheme);
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Appearance);

    app.set_theme_choice(winc_config::ThemeChoice::Auto);
    let before_save = std::time::Instant::now();
    let (stale, _) = crate::theme::Themes::load(Some(&root.join("themes")));
    app.on_picked(Pick::ImportTheme, Some(path.clone()));
    click_appearance(&mut app, SettingsPart::Action(Setting::SaveTheme));
    assert_eq!(app.config.dark_theme.as_deref(), Some("vscode-evening"));
    assert!(app.palette.dark, "确认后立即应用深色配色");
    app.handle_event(UserEvent::ThemesLoaded(
        before_save,
        Box::new((stale, Vec::new())),
    ));
    assert!(app.themes.index_of(true, "vscode-evening").is_some());
    let file = root.join("themes/vscode-evening.json");
    let first = std::fs::read_to_string(&file).unwrap();
    write_source("#162436");
    app.on_picked(Pick::ImportTheme, Some(path.clone()));
    assert!(app.settings_layout().row(Setting::ReplaceTheme).is_some());
    click_appearance(&mut app, SettingsPart::Action(Setting::SaveTheme));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), first);
    assert_eq!(app.config.dark_theme.as_deref(), Some("vscode-evening-2"));
    app.on_picked(Pick::ImportTheme, Some(path.clone()));
    click_appearance(&mut app, SettingsPart::Action(Setting::ReplaceTheme));
    assert_eq!(app.config.dark_theme.as_deref(), Some("vscode-evening"));
    assert_ne!(std::fs::read_to_string(&file).unwrap(), first);
    std::fs::remove_file(path).unwrap();
    let (loaded, warnings) = crate::theme::Themes::load(Some(&root.join("themes")));
    assert!(warnings.is_empty());
    let saved = &loaded.list(true)[loaded.index_of(true, "vscode-evening").unwrap()];
    assert_eq!(*saved.palette, *app.palette);
    std::fs::remove_dir_all(root).unwrap();
}

/// 把 `files`（包中路径、内容）写成不压缩的 zip，当作 `.vsix` 包。读取时不核对 CRC，写 0。
fn stored_zip(files: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, content) in files {
        let offset = out.len() as u32;
        let (size, len) = (content.len() as u32, name.len() as u16);
        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend([20, 0, 0, 0, 0, 0]);
        out.extend([0; 8]);
        out.extend(size.to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(len.to_le_bytes());
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(content.as_bytes());
        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend([20, 0, 20, 0, 0, 0, 0, 0]);
        central.extend([0; 8]);
        central.extend(size.to_le_bytes());
        central.extend(size.to_le_bytes());
        central.extend(len.to_le_bytes());
        central.extend([0; 12]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

#[test]
fn icon_theme_install_choose_reset_and_remove() {
    let (mut app, root) = theme_app("icon-theme");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16"/></svg>"#;
    let vsix = stored_zip(&[
        (
            "extension/package.json",
            r#"{ "publisher": "Demo", "name": "demo-icons", "contributes": { "iconThemes": [
                 { "id": "demo-icons", "label": "Demo Icons", "path": "./theme.json" } ] } }"#,
        ),
        (
            "extension/theme.json",
            r#"{ "iconDefinitions": { "f": { "iconPath": "./f.svg" } }, "file": "f", "folder": "f" }"#,
        ),
        ("extension/f.svg", svg),
    ]);
    let path = root.join("demo.vsix");
    std::fs::write(&path, &vsix).unwrap();
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Appearance);
    assert_eq!(app.choice_text(Setting::IconTheme).0, "Winc");

    // 选了 `.vsix` 文件：装进配置目录旁的 `icon-themes`，立即换用。
    app.on_picked(Pick::IconThemeVsix, Some(path.clone()));
    assert_eq!(app.config.icon_theme.as_deref(), Some("demo-icons"));
    assert!(root.join("icon-themes/Demo.demo-icons/f.svg").is_file());
    let theme = crate::icon_theme::current().expect("换上了刚装的主题");
    assert!(theme.file_icon("anything.xyz", true).is_some());
    assert_eq!(app.choice_text(Setting::IconTheme).0, "Demo Icons");
    shoot_if_asked(&mut app, "icon-theme-installed");

    // 菜单：第一项是自带的图标，当前的主题打勾。
    app.open_context_menu(MenuTarget::IconTheme, (0.0, 0.0));
    assert_eq!(app.menu_label(MenuCommand::IconTheme(0)).title, "Winc");
    assert_eq!(
        app.menu_label(MenuCommand::IconTheme(1)).title,
        "Demo Icons"
    );
    assert!(app.menu_checked(MenuCommand::IconTheme(1)));
    app.run_menu_command(MenuCommand::IconTheme(0));
    assert_eq!(app.config.icon_theme, None);
    assert!(crate::icon_theme::current().is_none());
    app.open_context_menu(MenuTarget::IconTheme, (0.0, 0.0));
    app.run_menu_command(MenuCommand::IconTheme(1));
    assert!(crate::icon_theme::current().is_some());

    // 恢复默认：改回自带的图标。
    app.settings_reset(Setting::IconTheme);
    assert_eq!(app.config.icon_theme, None);
    assert!(crate::icon_theme::current().is_none());

    // 删除：扩展的目录不在了，改回自带的图标。
    app.open_context_menu(MenuTarget::IconTheme, (0.0, 0.0));
    app.run_menu_command(MenuCommand::IconTheme(1));
    app.open_context_menu(MenuTarget::IconTheme, (0.0, 0.0));
    app.run_menu_command(MenuCommand::RemoveIconTheme);
    assert_eq!(app.config.icon_theme, None);
    assert!(crate::icon_theme::current().is_none());
    assert!(!root.join("icon-themes/Demo.demo-icons").exists());
    assert!(app.settings.icons.themes.is_empty());

    // 不是扩展的文件：提示失败，配置不变。
    std::fs::write(&path, b"not a zip").unwrap();
    app.on_picked(Pick::IconThemeVsix, Some(path));
    assert_eq!(app.config.icon_theme, None);
    std::fs::remove_dir_all(root).unwrap();
}
