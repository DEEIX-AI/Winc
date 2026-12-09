//! 设置浮层的测试：模态行为、键盘遍历、快捷键打开、分类列表的滚动、窗口位置的记录，以及开始页的
//! 首次设置。

// 格式化设置页的测试用 sh 脚本冒充格式化工具。
mod appearance;
mod editor;
#[cfg(unix)]
mod format;
mod network;
mod search;
mod shortcuts;
mod terminal;
mod transfer;
mod vim;

use super::*;
#[cfg(unix)]
use winc_editor::format::{PRESETS, Task};

#[test]
fn settings_is_a_modal_over_the_whole_window() {
    let dir = search_folder("settings-modal");
    let mut app = app_with(&dir.join("a.txt"), false);
    let tabs = app.editor.documents.len();

    app.open_settings();
    assert!(app.settings.open);
    // 设置不是标签：标签数量不变，当前文档仍是原来的文档。
    assert_eq!(app.editor.documents.len(), tabs);
    assert_eq!(app.editor.active().unwrap().name(), "a.txt");

    // 卡片相对整个窗口居中，而不是相对编辑区居中（遮罩覆盖侧栏和编辑区）。
    let layout = app.settings_layout();
    let window = app.layout.window;
    let editor = app.layout.editor;
    assert!((layout.card.x + layout.card.w / 2.0 - window.w / 2.0).abs() <= 1.0);
    assert!((layout.card.x + layout.card.w / 2.0 - (editor.x + editor.w / 2.0)).abs() > 50.0);

    // 模态：下层的文件树和编辑区不响应悬停；按键不会修改文档。
    let tree = app.layout.tree;
    app.on_mouse_move(tree.x + 4.0, tree.y + 4.0);
    assert_eq!(app.pointer.hover, Hover::None);
    let before = app.editor.active().unwrap().revision;
    app.edit_field(|f| f.insert("x"));
    assert_eq!(app.editor.active().unwrap().revision, before);

    // 点击遮罩关闭设置，焦点回到编辑区；该次点击不传递到下层。
    click(&mut app, (window.x + 4.0, window.bottom() - 4.0));
    assert!(!app.settings.open);
    assert_eq!(app.focus, Focus::Editor);

    // 关闭按钮同样可以关闭设置。
    app.open_settings();
    let close = settings_point(&app, SettingsPart::Close);
    click(&mut app, close);
    assert!(!app.settings.open);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_keyboard_walks_every_item_and_adjusts() {
    let dir = search_folder("settings-keys");
    let mut app = app_with(&dir, false);
    // 终端模块开启时才列出「终端」页。
    app.config.terminal_enabled = Some(true);
    app.open_settings();

    // 从第一页走到最后一页：依次经过通用到模块各页的每一行、快捷键页的搜索框，最后是关于页的各行，
    // 到达末尾后不再移动。越过一页的末项时自动换页，右侧显示该页内容。格式化页列出的语言随机器上装
    // 了哪些工具而变，步数按全部设置项计算。
    let mut seen = vec![app.settings.selected];
    for _ in 0..Setting::all(&app.settings.listed, app.settings_modules()).len() + 2 {
        app.settings_move(true);
        if seen.last() != Some(&app.settings.selected) {
            seen.push(app.settings.selected);
        }
    }
    assert_eq!(
        seen,
        Setting::all(&app.settings.listed, app.settings_modules())
    );
    assert_eq!(app.settings.selected, Setting::License);
    assert_eq!(app.settings_layout().page, SettingsPage::About);
    // 往回走过关于页的八行（版本、更新、更新日志和五个链接），回到快捷键页的搜索框。
    for _ in 0..8 {
        app.settings_move(false);
    }
    assert_eq!(app.settings.selected, Setting::KeySearch);
    assert_eq!(app.settings_layout().page, SettingsPage::Keys);
    assert_eq!(app.focus, Focus::KeySearch);
    // 向回走一步，回到模块页最后的 coding agent 开关，焦点回到浮层。再往回是语言服务器、远程、
    // 终端和 Git 开关，再走一步是 AI 页最后的「添加请求头…」，走过该页的十项后是终端页的最后一项
    // （macOS 上是「Meta 键」，其他平台是「终端应用优先」）。
    app.settings_move(false);
    assert_eq!(app.settings.selected, Setting::AgentModule);
    assert_eq!(app.focus, Focus::Settings);
    app.settings_move(false);
    assert_eq!(app.settings.selected, Setting::LspModule);
    app.settings_move(false);
    assert_eq!(app.settings.selected, Setting::RemoteModule);
    app.settings_move(false);
    assert_eq!(app.settings.selected, Setting::TerminalModule);
    app.settings_move(false);
    assert_eq!(app.settings.selected, Setting::GitModule);
    app.settings_move(false);
    assert_eq!(app.settings.selected, Setting::AddAiHeader);
    for _ in 0..10 {
        app.settings_move(false);
    }
    let last = if cfg!(target_os = "macos") {
        Setting::TerminalOptionAsMeta
    } else {
        Setting::TerminalApplicationPriority
    };
    assert_eq!(app.settings.selected, last);

    // 回到第一项；步数按全部设置项计算，原因同上。
    for _ in 0..Setting::all(&app.settings.listed, app.settings_modules()).len() {
        app.settings_move(false);
    }
    assert_eq!(app.settings.selected, Setting::Language);
    // 主题：← → 在三个选项之间切换，到头后不再变化。
    app.settings_show_page(SettingsPage::Appearance);
    assert_eq!(app.settings.selected, Setting::Theme);
    app.set_theme_choice(ThemeChoice::Auto);
    app.settings_step(true);
    assert_eq!(app.theme_choice, ThemeChoice::Light);
    assert!(!app.palette.dark);
    app.settings_step(true);
    assert_eq!(app.theme_choice, ThemeChoice::Dark);
    assert!(app.palette.dark);
    app.settings_step(true);
    assert_eq!(app.theme_choice, ThemeChoice::Dark);

    // 语言：← → 不改变选择。
    app.settings_show_page(SettingsPage::General);
    assert_eq!(app.settings.selected, Setting::Language);
    app.settings_step(true);
    assert_eq!(app.config.language, None);

    // 「模式」之后依次是导入入口和浅色主题。外观为深色时选一个浅色主题，外观随之切换。隔着
    // 「新建主题」是深色主题：→ 换到下一个，外观回到深色；到头后不再变化。
    app.settings_show_page(SettingsPage::Appearance);
    app.settings_move(true);
    assert_eq!(app.settings.selected, Setting::ImportTheme);
    app.settings_move(true);
    assert_eq!(app.settings.selected, Setting::LightTheme);
    app.settings_step(true);
    assert_eq!(app.config.light_theme.as_deref(), Some("winc-paper"));
    assert_eq!(app.theme_choice, ThemeChoice::Light);
    assert!(appearance::shows_theme(&app, false, 1));
    app.settings_move(true);
    app.settings_move(true);
    assert_eq!(app.settings.selected, Setting::DarkTheme);
    app.settings_step(true);
    assert_eq!(app.config.dark_theme.as_deref(), Some("winc-slate"));
    assert_eq!(app.theme_choice, ThemeChoice::Dark);
    assert!(appearance::shows_theme(&app, true, 1));
    for _ in 0..10 {
        app.settings_step(true);
    }
    let last = app.themes.list(true).len() - 1;
    assert!(appearance::shows_theme(&app, true, last));
    // 跟随系统时只换那一种外观的主题，现在的配色不变。
    app.set_theme_choice(ThemeChoice::Auto);
    let before = Arc::clone(&app.palette);
    app.set_named_theme(!before.dark, 3);
    assert!(Arc::ptr_eq(&app.palette, &before));
    for _ in 0..10 {
        app.settings_step(false);
    }
    assert!(appearance::shows_theme(&app, true, 0));

    // 编辑器字号（「编辑器」页的第二项）：→ 加 1；到达上限后不再变化，对应一侧的按钮变淡。
    app.settings_show_page(SettingsPage::Editor);
    app.settings_move(true);
    assert_eq!(app.settings.selected, Setting::EditorSize);
    let before = app.fonts.code;
    app.settings_step(true);
    assert_eq!(app.fonts.code, before + 1.0);
    for _ in 0..40 {
        app.settings_step(true);
    }
    assert_eq!(
        app.config.editor_size,
        Some(*Config::EDITOR_SIZE_RANGE.end())
    );
    assert!(app.setting_value(Setting::EditorSize).2);

    // 测试环境没有配置路径，这些改动都不会写入磁盘。
    assert!(app.store.config_path.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_open_from_the_shortcut_without_a_tab() {
    let dir = search_folder("settings-shortcut");
    let mut app = app_with(&dir, false);
    assert!(app.editor.active.is_none(), "只开了目录，没有标签");
    paint(&mut app);

    // 顶栏右端没有按钮：标签栏一直延伸到右端。
    assert_eq!(app.layout.tabs.right(), app.layout.top_bar.right() - 8.0);

    // ⌘,（其他系统上是 Ctrl+,）在任何地方都能打开设置；macOS 的菜单栏「设置…」走同一个动作。
    assert!(app.run_action(crate::keymap::Action::Settings));
    assert!(app.settings.open);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 窗口矮、放不下全部分类时，分类列表在搜索框下方单独滚动：滚轮和拖动滚动条都可以，正文不动；
/// 从其他地方切换到列表下方的页时，列表滚到能看到它。
#[test]
fn settings_categories_scroll_below_the_search_field() {
    use winit::event::{MouseScrollDelta, TouchPhase};

    let mut app = blank_app(false);
    app.frame.renderer = Some(offscreen(&app, (1000.0, 440.0), SCALE));
    app.config.ui_zoom = Some(125);
    app.apply_zoom();
    app.open_settings();
    app.settings.motion = None;
    let layout = app.settings_layout();
    let about = SettingsPart::Page(SettingsPage::About);
    assert!(settings_point(&app, about).1 >= layout.nav.bottom());

    let at = (
        layout.nav.x + layout.nav.w / 2.0,
        layout.nav.bottom() - 20.0,
    );
    app.on_mouse_move(at.0, at.1);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -12.0), TouchPhase::Moved);
    let (x, y) = settings_point(&app, about);
    assert!(layout.nav_body.contains(x, y));
    assert_eq!(app.settings.scroll, 0.0);
    click(&mut app, (x, y));
    assert_eq!(app.settings.selected.page(), SettingsPage::About);
    let scrolled = app.settings_layout();
    assert_eq!(scrolled.search, layout.search);
    assert!(scrolled.nav_scroll > 0.0);

    // 把滑块拖到顶端，回到第一项。
    let thumb = crate::layout::settings_thumb(
        scrolled.nav_body,
        scrolled.nav_scroll,
        scrolled.nav_max_scroll,
    )
    .unwrap();
    let bar_x = thumb.x + thumb.w / 2.0;
    app.on_mouse_move(bar_x, thumb.y + thumb.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(bar_x, scrolled.nav_body.y);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.settings.nav_scroll, 0.0);
    let general = SettingsPart::Page(SettingsPage::General);
    let (x, y) = settings_point(&app, general);
    assert_eq!(app.settings_part_at(x, y), Some(general));

    app.settings_show_page(SettingsPage::About);
    let (x, y) = settings_point(&app, about);
    assert!(app.settings_layout().nav_body.contains(x, y));
}

/// 创建格式化设置页测试用的应用，返回应用及其项目目录。
///
/// 项目的 `pyproject.toml` 中配置了 Ruff；`PATH` 中只有 `bin` 目录，其中有 `rustfmt`、`gofmt`、
/// `jq`，没有 `ruff`。因此哪些工具能找到，与本机实际安装的工具无关。
#[cfg(unix)]
pub(super) fn format_settings_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = search_folder(name);
    std::fs::write(
        dir.join("pyproject.toml"),
        "[tool.ruff]\nline-length = 100\n",
    )
    .unwrap();
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for tool in ["rustfmt", "gofmt", "jq"] {
        winc_backend::testing::write_script(&bin.join(tool), "#!/bin/sh\ncat\n");
    }

    let mut app = app_with(&dir, dark);
    app.format.formatter = winc_editor::format::Formatter::with_vars(vec![(
        std::ffi::OsString::from("PATH"),
        bin.into_os_string(),
    )]);
    app.config
        .format_commands
        .insert("json".to_owned(), "jq --indent 4 .".to_owned());
    (app, dir)
}

#[test]
fn turning_off_window_restore_forgets_the_saved_frame() {
    let dir = sample_folder("settings-window");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.state.window = Some(winc_config::WindowFrame {
        position: Some((10.0, 20.0)),
        width: 900.0,
        height: 600.0,
        scale: 1.0,
        maximized: false,
    });
    assert!(app.switch_on(Setting::RestoreWindow));
    app.settings_toggle(Setting::RestoreWindow);
    assert_eq!(app.config.restore_window, Some(false));
    assert_eq!(app.state.window, None);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 首次设置尚未完成时开始页只有「首次设置」：外观、主题和模块的修改立即生效并写入配置，语言
/// 和主题从菜单中选。点击「继续」或按回车进入快捷键一页，选好方案后点击「完成」或按回车换回
/// 开始操作，状态中记下已经完成。
#[test]
fn the_start_page_shows_only_first_time_setup_until_it_is_finished() {
    use crate::app::StartAction;
    use crate::app::input::context_menu::MenuTarget;
    use crate::keymap::Module;
    let has = |app: &App, wanted: StartAction| app.hits.start.iter().any(|(_, a)| *a == wanted);
    let mut app = blank_app(false);
    paint(&mut app);
    assert!(has(&app, StartAction::Settings) && !has(&app, StartAction::SetupNext));

    app.state.setup_pending = true;
    paint(&mut app);
    let pick = |app: &mut App, wanted: StartAction| {
        let (rect, _) = *(app.hits.start.iter())
            .find(|(_, action)| *action == wanted)
            .unwrap();
        click(app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
        paint(app);
    };
    // 语言、外观三段、主题、四个模块的开关和「继续」，没有开始操作。
    assert_eq!(app.hits.start.len(), 1 + 3 + 1 + 4 + 1);
    assert!(!has(&app, StartAction::Settings));
    // 各控件的右端对齐在同一条线上。
    let right = |app: &App, wanted: StartAction| {
        let (rect, _) = *app.hits.start.iter().find(|(_, a)| *a == wanted).unwrap();
        rect.right()
    };
    // 下拉值的箭头与这条线对齐，悬停底色因此向右多出一段。
    let edge = right(&app, StartAction::SetupNext);
    let past = crate::theme::SETTINGS_GLYPH_PAD - 1.0;
    assert_eq!(right(&app, StartAction::Language), edge + past);
    assert_eq!(right(&app, StartAction::Theme), edge + past);
    assert_eq!(right(&app, StartAction::Module(Module::Git)) - 6.0, edge);
    assert_eq!(
        right(&app, StartAction::Appearance(ThemeChoice::Dark)),
        edge - 2.0
    );

    pick(&mut app, StartAction::Appearance(ThemeChoice::Dark));
    assert_eq!(app.config.theme, Some(ThemeChoice::Dark));
    assert!(app.palette.dark);

    // 主题：弹出当前外观（深色）的主题菜单，当前的一项打勾，选中的写入深色主题的设置。
    pick(&mut app, StartAction::Theme);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(menu.target, MenuTarget::NamedTheme(true));
    let listed: Vec<_> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    let all: Vec<_> = (0..app.themes.list(true).len())
        .map(|i| MenuCommand::NamedTheme(true, i))
        .collect();
    assert_eq!(listed, all);
    assert!(app.menu_checked(MenuCommand::NamedTheme(true, 0)));
    app.run_menu_command(MenuCommand::NamedTheme(true, 2));
    paint(&mut app);
    assert_eq!(app.theme_slot(true), 2);
    assert_eq!(app.config.light_theme, None);
    assert!(appearance::shows_theme(&app, true, 2));

    // 语言：弹出设置中同一个「语言」菜单。
    pick(&mut app, StartAction::Language);
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        MenuTarget::Locale
    );
    app.overlays.context_menu = None;
    paint(&mut app);

    assert!(!app.git_enabled());
    pick(&mut app, StartAction::Module(Module::Git));
    assert!(app.git_enabled());
    pick(&mut app, StartAction::Module(Module::Git));
    assert!(!app.git_enabled());
    // 语言服务器模块与其他模块一样默认关闭。
    assert_eq!(right(&app, StartAction::Module(Module::Lsp)) - 6.0, edge);
    assert!(!app.lsp_enabled());
    pick(&mut app, StartAction::Module(Module::Lsp));
    assert_eq!(app.config.lsp_enabled, Some(true));
    pick(&mut app, StartAction::Module(Module::Lsp));
    assert!(!app.lsp_enabled());

    // 快捷键一页：各方案在前，默认选中 IDEA 方案；选 VS Code 后完成，写入配置。「返回」回到
    // 上一页，选择保留。
    pick(&mut app, StartAction::SetupNext);
    assert!(app.setup.shown && app.setup.choice == 0);
    assert!(has(&app, StartAction::SetupKeymap(1)) && has(&app, StartAction::SetupBack));
    assert_eq!(right(&app, StartAction::FinishSetup), edge);
    pick(&mut app, StartAction::SetupKeymap(1));
    pick(&mut app, StartAction::SetupBack);
    assert!(!app.setup.shown && has(&app, StartAction::SetupNext));
    // 两页之间切换途中只有淡入的一页响应点击。
    let total = crate::app::setup::OUTRO;
    let clock = crate::app::animation::Clock::stopped(total, total.mul_f32(0.2));
    app.motion.setup_page = Some(clock);
    paint(&mut app);
    assert!(has(&app, StartAction::SetupNext) && !has(&app, StartAction::SetupBack));
    app.motion.setup_page = None;
    pick(&mut app, StartAction::SetupNext);
    assert_eq!(app.setup.choice, 1);
    pick(&mut app, StartAction::FinishSetup);
    assert!(!app.state.setup_pending);
    assert_eq!(app.config.keymap.as_deref(), Some("vscode"));
    assert_eq!(
        crate::keymap::current_preset(),
        crate::keymap::Preset::VsCode
    );
    assert!(has(&app, StartAction::Settings) && !has(&app, StartAction::FinishSetup));
    assert!(!has(&app, StartAction::Appearance(ThemeChoice::Auto)));

    // 回车等同于「继续」「完成」；启动动画期间各项尚未显示，回车不结束首次设置，点击也不响应。
    use crate::app::animation::Clock;
    use winit::keyboard::{Key, NamedKey};
    let (enter, total) = (Key::Named(NamedKey::Enter), crate::app::setup::INTRO);
    app.state.setup_pending = true;
    app.motion.setup_intro = Some(Clock::stopped(total, total.mul_f32(0.3)));
    paint(&mut app);
    assert!(app.hits.start.is_empty());
    assert!(!app.setup_key(&enter) && app.state.setup_pending);
    app.motion.setup_intro = None;
    app.setup.shown = false;
    paint(&mut app);
    assert!(has(&app, StartAction::SetupNext));
    assert!(!app.setup_key(&Key::Named(NamedKey::Escape)) && app.state.setup_pending);
    assert!(app.setup_key(&enter) && app.setup.shown && app.state.setup_pending);
    // 快捷键一页：上下键换选中的一项，`Esc` 回到上一页。
    let named = |key| Key::Named(key);
    app.setup_choose(0);
    assert!(app.setup_key(&named(NamedKey::ArrowDown)) && app.setup.choice == 1);
    assert!(app.setup_key(&named(NamedKey::ArrowUp)) && app.setup.choice == 0);
    assert!(app.setup_key(&named(NamedKey::Escape)) && !app.setup.shown);
    assert!(app.setup_key(&enter) && app.setup.shown);
    assert!(app.setup_key(&enter) && !app.state.setup_pending);
    assert!(!app.setup_key(&enter));

    // 有打开的标签时开始页不显示：不算正在显示首次设置。
    app.state.setup_pending = true;
    assert!(app.setup_shown());
    app.editor.new_untitled();
    assert!(!app.setup_shown());
}

#[test]
fn agent_module_is_off_by_default_and_toggles() {
    let mut app = blank_app(false);
    assert!(!app.agent_enabled());
    app.open_settings();
    app.settings_show_page(SettingsPage::Modules);
    assert!(!app.switch_on(Setting::AgentModule));
    app.settings_toggle(Setting::AgentModule);
    assert!(app.agent_enabled());
    assert_eq!(app.config.agent_enabled, Some(true));
    app.settings_toggle(Setting::AgentModule);
    assert!(!app.agent_enabled());
    assert_eq!(app.config.agent_enabled, Some(false));
}

#[cfg(not(windows))]
#[test]
fn the_window_frame_is_noted_once_resizing_settles() {
    use std::time::Instant;

    use crate::app::lifecycle::placement::FRAME_SETTLE;

    let dir = sample_folder("settings-window-settle");
    let mut app = app_with(&dir.join("short.rs"), false);
    let now = Instant::now();
    assert_eq!(app.window_frame_tick(now), None);

    // 记录时刻为最后一次变化之后 `FRAME_SETTLE`；到达之前不记录，到达之后不再唤醒。
    app.window_frame_changed();
    let due = app.window.frame_due.unwrap();
    assert!(due >= now + FRAME_SETTLE);
    assert_eq!(app.window_frame_tick(now), Some(due));
    assert_eq!(app.window_frame_tick(due), None);
    assert_eq!(app.window.frame_due, None);

    std::fs::remove_dir_all(&dir).unwrap();
}
