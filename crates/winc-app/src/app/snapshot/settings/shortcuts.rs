//! 「快捷键」页：在「键位方案」菜单中切换方案和恢复全部默认，点击一行或「编辑」展开修改快捷键
//! （去掉已有的键、加上新键、冲突说明、保存与放弃），恢复默认、右键菜单，以及采用导入的快捷键。

use super::*;
use crate::keymap::{Action, Context, Custom, KeyCode, Lookup, Mods, Preset, RowId, Stroke};

/// 主修饰键：macOS 上是 ⌘，其他系统上是 Ctrl。
fn command() -> Mods {
    if cfg!(target_os = "macos") {
        Mods::META
    } else {
        Mods::CTRL
    }
}

fn key(key: KeyCode, mods: Mods) -> Stroke {
    Stroke { key, mods }
}

/// 在编辑区按下 `stroke` 时第一个要执行的命令。
fn runs(stroke: Stroke) -> Option<Action> {
    match crate::keymap::lookup(&crate::keymap::current(), stroke, None, Context::Editor) {
        Lookup::Run(actions) => actions.first().copied(),
        _ => None,
    }
}

/// 把「快捷键」页中命令 `action` 的一行滚进列表中间，并把鼠标移到这一行上。
pub(super) fn show_row(app: &mut App, action: Action) {
    let keys = app.keys_layout();
    let (rect, _) = keys
        .rows()
        .find(|(_, row)| row.id == RowId::Action(action))
        .unwrap();
    let to = app.settings.scroll + rect.y - keys.list.y - keys.list.h / 2.0;
    app.settings.scroll = to.clamp(0.0, keys.max_scroll());
    let point = settings_point(app, SettingsPart::KeyRow(RowId::Action(action)));
    app.on_mouse_move(point.0, point.1);
    paint(app);
}

/// 打开设置的「快捷键」页。
fn keys_page() -> App {
    crate::keymap::install(Preset::Idea, &Custom::default());
    let mut app = blank_app(false);
    app.open_settings();
    click_part(&mut app, SettingsPart::Page(SettingsPage::Keys));
    paint(&mut app);
    app
}

/// 保存时与新键冲突的改过的命令在配置中让出该键；不带修饰键的新键提醒会取代文字输入；展开
/// 列表底部的一行时列表滚动到整行可见。
#[test]
fn saving_a_key_takes_it_from_changed_commands() {
    let mut app = keys_page();
    let j = key(KeyCode::Char('j'), command() | Mods::SHIFT);
    app.change_shortcuts(|custom| custom.set(Action::Format, vec![(j, None)]));
    show_row(&mut app, Action::GoToLine);
    click_part(
        &mut app,
        SettingsPart::KeyRow(RowId::Action(Action::GoToLine)),
    );
    app.key_edit_stroke(j);
    assert_eq!(app.key_edit_conflicts(), [Action::Format]);
    assert!(!app.key_edit_takes_typing());
    app.key_edit_stroke(key(KeyCode::Enter, Mods::NONE));
    assert_eq!(app.config.shortcuts.get("format"), Some(&Vec::new()));
    assert_eq!(runs(j), Some(Action::GoToLine));

    app.start_key_edit(RowId::Action(Action::GoToLine), true);
    app.key_edit_stroke(key(KeyCode::Char('q'), Mods::NONE));
    assert!(app.key_edit_takes_typing());
    app.cancel_key_edit();

    // 列表底部的一行展开后整行可见。
    let keys = app.keys_layout();
    app.settings.scroll = keys.max_scroll();
    let last = keys.rows().last().unwrap().1.id;
    let keys = app.keys_layout();
    let (rect, _) = keys.rows().find(|(_, row)| row.id == last).unwrap();
    app.settings.scroll -= keys.list.bottom() - rect.bottom() + 1.0;
    app.start_key_edit(last, true);
    let keys = app.keys_layout();
    let (rect, _) = keys.rows().find(|(_, row)| row.id == last).unwrap();
    assert!(
        rect.bottom() <= keys.list.bottom() + 0.5,
        "{rect:?} {:?}",
        keys.list
    );
}
