//! 插件工具栏放不下的按钮收进「更多」菜单。

use winc_config::plugin::ButtonLocation;

use super::*;
use crate::app::input::context_menu::{MenuButton, MenuCommand, MenuEntry, MenuTarget};
use crate::app::plugins::MORE_BUTTON;
use crate::keymap::Action;

/// 第一个插件四个按钮的清单，`buttons` 是另加的按钮。
fn first_plugin(buttons: &str) -> String {
    format!(
        r#"{{"id":"a.tools","name":"A","version":"1.0.0","winc":">=0.2.0",
            "contributes":{{"buttons":[
                {{"command":"selectAll","where":"toolbar","title":"A1","icon":"winc:run"}},
                {{"command":"goBack","where":"toolbar","title":"A2","icon":"winc:test"}},
                {{"command":"goForward","where":"toolbar","title":"A3"}}{buttons}
            ]}}}}"#
    )
}

/// 载入两个插件：第一个插件的按钮总是成立，第二个插件的两个按钮只在 Rust 文档中成立。
fn two_plugins(dir: &Path) -> App {
    let plugins = dir.join("plugins");
    let fourth = r#",{"command":"nextTab","where":"toolbar","title":"A4","icon":"winc:check"}"#;
    manifest(&plugins, "a", &first_plugin(fourth));
    manifest(
        &plugins,
        "b",
        r#"{"id":"b.tools","name":"B","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"buttons":[
                {"command":"previousTab","where":"toolbar","title":"B1","icon":"winc:lint",
                 "when":{"languages":["rust"]}},
                {"command":"quickOpen","where":"toolbar","title":"B2",
                 "when":{"languages":["rust"]}}
            ]}}"#,
    );
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.plugins_enabled = Some(true);
    for id in ["a.tools", "b.tools"] {
        app.config.plugins_active.insert(id.into(), true);
        app.state.approve_plugin(id, "1.0.0", &[]);
    }
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    paint(&mut app);
    app
}

/// 按下工具栏的「更多」按钮。
fn press_more(app: &mut App) {
    let rects = app.plugin_button_rects(ButtonLocation::Toolbar);
    let more = rects
        .iter()
        .find(|&&(_, index)| index == MORE_BUTTON)
        .unwrap()
        .0;
    app.on_mouse_move(more.x + more.w / 2.0, more.y + more.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
}

#[test]
fn toolbar_buttons_past_the_first_four_run_from_the_more_menu() {
    let dir = sample_folder("plugin-toolbar-overflow");
    let mut app = two_plugins(&dir);

    // 前四个按钮显示在右侧，「更多」按钮在它们左边，其余两个按钮收进菜单。
    let bar = ButtonLocation::Toolbar;
    let rects = app.plugin_button_rects(bar).to_vec();
    let shown: Vec<usize> = rects.iter().map(|&(_, index)| index).collect();
    assert_eq!(shown, [0, 1, 2, 3, MORE_BUTTON]);
    assert_eq!(app.folded_plugin_buttons(), [4, 5]);
    let more = rects[4].0;
    assert!(more.right() <= rects[3].0.x);
    let (x, y) = (more.x + more.w / 2.0, more.y + more.h / 2.0);
    app.on_mouse_move(x, y);
    assert_eq!(app.pointer.hover, Hover::PluginButton(bar, MORE_BUTTON));
    let tip = Some((more, t!("workspace-tip-more-buttons").to_owned()));
    assert_eq!(app.plugin_button_tooltip(bar, MORE_BUTTON), tip);

    // 按下「更多」按钮弹出菜单，按工具栏的顺序列出收起的按钮及其标题和图标。
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.overlays.menu_button, Some(MenuButton::PluginOverflow));
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(menu.target, MenuTarget::PluginOverflow);
    let items = [MenuCommand::PluginButton(0), MenuCommand::PluginButton(1)];
    assert_eq!(menu.entries, items.map(|item| MenuEntry::Item(item, true)));
    let titles = items.map(|item| app.menu_label(item).title);
    assert_eq!(titles, ["B1", "B2"]);
    assert!(app.menu_icon_kind(items[0]).is_some());
    assert!(app.menu_icon_kind(items[1]).is_none());
    shoot_if_asked(&mut app, "plugin-toolbar-more-menu");

    // 选择菜单中的按钮即运行它的目标。
    app.run_menu_command(items[1]);
    assert_eq!(app.history.commands.first(), Some(&Action::QuickOpen));

    // 只有四个按钮成立时全部显示，没有「更多」按钮。
    app.open_path(&dir.join("a.txt"));
    paint(&mut app);
    let shown: Vec<usize> = (app.plugin_button_rects(bar).iter())
        .map(|&(_, index)| index)
        .collect();
    assert_eq!(shown, [0, 1, 2, 3]);
    assert!(app.folded_plugin_buttons().is_empty());
    delete_for_test(&dir).unwrap();
}

/// 插件重新载入后「更多」菜单随即关闭。仍然送到的旧菜单项按打开菜单时的按钮运行，不运行
/// 换到同一序号上的其他按钮。
#[test]
fn a_reload_closes_the_more_menu_and_a_stale_entry_keeps_its_button() {
    let dir = sample_folder("plugin-toolbar-overflow-reload");
    let plugins = dir.join("plugins");
    let reload = |app: &mut App, buttons: &str| {
        manifest(&plugins, "a", &first_plugin(buttons));
        let catalog = PluginCatalog::load(plugins.clone(), &[], || true);
        app.receive_plugins(Some(Arc::new(catalog)));
        paint(app);
    };
    let mut app = two_plugins(&dir);
    press_more(&mut app);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(menu.target, MenuTarget::PluginOverflow);

    // 第一个插件少了一个按钮，第二个插件的按钮在工具栏中前移一位，菜单随即关闭。
    reload(&mut app, "");
    assert!(app.overlays.context_menu.is_none());
    assert_eq!(app.overlays.menu_button, None);
    assert_eq!(app.folded_plugin_buttons(), [4]);

    // 菜单打开期间按钮换了位置：旧菜单的第一项仍运行第二个插件的第一个按钮。
    press_more(&mut app);
    let stale = app.overlays.context_menu.take();
    let fourth = r#",{"command":"nextTab","where":"toolbar","title":"A4"}"#;
    reload(&mut app, fourth);
    assert_eq!(app.folded_plugin_buttons(), [4, 5]);
    app.overlays.context_menu = stale;
    app.run_menu_command(MenuCommand::PluginButton(0));
    assert_eq!(app.history.commands.first(), Some(&Action::QuickOpen));
    delete_for_test(&dir).unwrap();
}
