//! 「快捷键」页：在「键位方案」菜单中切换方案和恢复全部默认，点击一行或「编辑」展开修改快捷键
//! （去掉已有的键、加上新键、冲突说明、保存与放弃），恢复默认、右键菜单，以及采用导入的快捷键。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::keymap::{Action, Context, Custom, KeyCode, Lookup, Mods, Os, Preset, RowId, Stroke};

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

/// 「键位方案」的值弹出菜单：各方案（当前的打勾）、恢复全部默认（没改过时不可选）。
#[test]
fn the_keymap_menu_switches_presets() {
    let mut app = keys_page();
    click_part(&mut app, SettingsPart::Keymap);
    let menu = app.overlays.context_menu.as_ref().expect("键位方案菜单");
    assert_eq!(menu.target, MenuTarget::Keymap);
    let entries = menu_commands(&app);
    assert_eq!(entries[0], (MenuCommand::KeymapPreset(Preset::Idea), true));
    assert_eq!(
        entries[1],
        (MenuCommand::KeymapPreset(Preset::VsCode), true)
    );
    assert_eq!(
        entries.last(),
        Some(&(MenuCommand::ResetAllShortcuts, false))
    );
    assert!(app.menu_checked(MenuCommand::KeymapPreset(Preset::Idea)));
    app.run_menu_command(MenuCommand::KeymapPreset(Preset::VsCode));
    assert_eq!(app.config.keymap.as_deref(), Some("vscode"));
    assert_eq!(crate::keymap::current_preset(), Preset::VsCode);
}

#[test]
fn shortcuts_are_edited_in_place() {
    let mut app = keys_page();

    // 单击一行展开，已有的键保留；按下的键不执行，与其他命令冲突时说明；保存后加在已有的键之后，
    // 其他命令让出该键。
    let d = key(KeyCode::Char('d'), command());
    assert_eq!(runs(d), Some(Action::CopyLinesDown));
    show_row(&mut app, Action::AddNextOccurrence);
    click_part(
        &mut app,
        SettingsPart::KeyRow(RowId::Action(Action::AddNextOccurrence)),
    );
    let before = app.current_keys(Action::AddNextOccurrence);
    assert_eq!(app.settings.key_edit.as_ref().unwrap().keys, before);
    app.key_edit_stroke(d);
    assert_eq!(app.key_edit_conflicts(), [Action::CopyLinesDown]);
    paint(&mut app);
    click_part(&mut app, SettingsPart::KeySave);
    assert!(app.settings.key_edit.is_none());
    let mut expected = before.clone();
    expected.push((d, None));
    assert_eq!(app.current_keys(Action::AddNextOccurrence), expected);
    assert_eq!(runs(d), Some(Action::AddNextOccurrence));
    assert!(app.shortcut_customized(Action::AddNextOccurrence));

    // 悬停时点「编辑」；× 去掉已有的键，回车保存后该命令没有快捷键。Esc、「取消」、点在别处
    // 都放弃修改。
    let format = app.current_keys(Action::Format);
    show_row(&mut app, Action::Format);
    click_part(
        &mut app,
        SettingsPart::KeyEdit(RowId::Action(Action::Format)),
    );
    paint(&mut app);
    click_part(&mut app, SettingsPart::KeyRemove(0));
    assert!(app.settings.key_edit.as_ref().unwrap().keys.is_empty());
    app.key_edit_stroke(key(KeyCode::Escape, Mods::NONE));
    assert_eq!(app.current_keys(Action::Format), format);
    click_part(
        &mut app,
        SettingsPart::KeyRow(RowId::Action(Action::Format)),
    );
    paint(&mut app);
    click_part(&mut app, SettingsPart::KeyCancel);
    assert!(app.settings.key_edit.is_none());
    click_part(
        &mut app,
        SettingsPart::KeyRow(RowId::Action(Action::Format)),
    );
    click_part(&mut app, SettingsPart::KeySearch);
    assert!(app.settings.key_edit.is_none());
    click_part(
        &mut app,
        SettingsPart::KeyRow(RowId::Action(Action::Format)),
    );
    paint(&mut app);
    click_part(&mut app, SettingsPart::KeyRemove(0));
    app.key_edit_stroke(key(KeyCode::Enter, Mods::NONE));
    assert!(app.current_keys(Action::Format).is_empty());

    // 两段组合键按两下记下。
    show_row(&mut app, Action::Format);
    click_part(
        &mut app,
        SettingsPart::KeyRow(RowId::Action(Action::Format)),
    );
    app.key_edit_stroke(key(KeyCode::Char('k'), command()));
    app.key_edit_stroke(key(KeyCode::Char('f'), command()));
    let recorded = app.settings.key_edit.as_ref().unwrap().recorded;
    assert!(recorded.is_some_and(|(_, second)| second.is_some()));
    app.cancel_key_edit();

    // 改过的行悬停时有「恢复默认」。
    show_row(&mut app, Action::Format);
    click_part(
        &mut app,
        SettingsPart::KeyReset(RowId::Action(Action::Format)),
    );
    assert_eq!(app.current_keys(Action::Format), format);

    // 右键菜单：移除全部键；「键位方案」菜单中恢复全部默认。
    let point = settings_point(&app, SettingsPart::KeyRow(RowId::Action(Action::Format)));
    app.context_click(point.0, point.1);
    let menu = app.overlays.context_menu.as_ref().expect("右键菜单");
    assert_eq!(
        menu.target,
        MenuTarget::Shortcut(RowId::Action(Action::Format))
    );
    app.run_menu_command(MenuCommand::ShortcutRemove);
    assert!(app.current_keys(Action::Format).is_empty());
    click_part(&mut app, SettingsPart::Keymap);
    app.run_menu_command(MenuCommand::ResetAllShortcuts);
    assert!(app.config.shortcuts.is_empty());
    assert_eq!(runs(d), Some(Action::CopyLinesDown));

    // 采用导入的结果：换方案，改过的键整组换成导入的。
    let mut custom = Custom::default();
    let e = key(KeyCode::Char('e'), command());
    custom.set(Action::QuickOpen, vec![(e, None)]);
    let imported = crate::keymap::import::Imported {
        preset: Preset::VsCode,
        custom,
        skipped: 0,
    };
    app.adopt_imported_keymap(&imported);
    assert_eq!(app.config.keymap.as_deref(), Some("vscode"));
    assert_eq!(runs(e), Some(Action::QuickOpen));
    assert_eq!(
        app.config.shortcuts.get("quickOpen"),
        Some(&vec![crate::keymap::binding_spec(e, None, Os::CURRENT)])
    );
}

#[test]
fn copy_as_prompt_shortcut_stays_in_the_file_tree() {
    let dir = sample_folder("keys-copy-as-prompt");
    let mut app = app_with(&dir, false);
    app.open_settings();
    click_part(&mut app, SettingsPart::Page(SettingsPage::Keys));
    paint(&mut app);

    let action = Action::CopyAsPrompt;
    let stroke = key(KeyCode::Char('9'), command() | Mods::ALT | Mods::SHIFT);
    let rows = crate::keymap::current_rows();
    let row = rows
        .iter()
        .flat_map(|(_, rows)| rows)
        .find(|row| row.id == RowId::Action(action))
        .unwrap();
    assert!(row.keys.is_empty(), "Copy as Prompt is unbound by default");
    assert_eq!(row.when, crate::keymap::When::Tree);

    show_row(&mut app, action);
    click_part(&mut app, SettingsPart::KeyRow(RowId::Action(action)));
    app.key_edit_stroke(stroke);
    assert!(!app.key_edit_takes_typing());
    app.key_edit_stroke(key(KeyCode::Enter, Mods::NONE));
    assert_eq!(
        app.config.shortcuts.get("copyAsPrompt"),
        Some(&vec![crate::keymap::binding_spec(
            stroke,
            None,
            Os::CURRENT
        )])
    );
    assert_eq!(
        MenuCommand::CopyAsPrompt.shortcut(Context::Tree),
        Some(stroke)
    );
    assert_eq!(MenuCommand::CopyAsPrompt.shortcut(Context::Editor), None);

    app.close_settings();
    let file = row_of(&app, "short.rs");
    let folder = row_of(&app, "src");
    let ws = app.editor.workspace.as_mut().unwrap();
    ws.select(Some(file));
    ws.toggle_selected(folder);

    // 编辑区和输入框不应消耗快捷键或覆盖剪贴板。
    for focus in [Focus::Editor, Focus::Prompt, Focus::Terminal] {
        app.focus = focus;
        assert!(!app.run_action(action));
        assert!(!app.on_shortcut(stroke));
        assert!(app.clipboard.copied.is_none());
    }

    app.focus = Focus::Tree;
    assert!(app.on_shortcut(stroke));
    let copied = app.clipboard.copied.as_deref().unwrap();
    assert!(copied.contains("File: short.rs"));
    assert!(copied.contains("File: src/main.rs"));
    app.editor.workspace.as_mut().unwrap().select(None);
    assert!(!app.on_shortcut(stroke));
    std::fs::remove_dir_all(&dir).unwrap();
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

/// 终端专用的命令录入编辑区改过的键时不提示冲突，保存后两者都保留该键。
#[test]
fn terminal_paste_binding_keeps_a_custom_editor_paste() {
    let mut app = keys_page();
    let paste = key(KeyCode::F(7), Mods::CTRL | Mods::ALT);
    app.change_shortcuts(|custom| custom.set(Action::Paste, vec![(paste, None)]));

    app.start_key_edit(RowId::Action(Action::TerminalPaste), true);
    app.key_edit_stroke(paste);
    assert!(app.key_edit_conflicts().is_empty());
    app.key_edit_stroke(key(KeyCode::Enter, Mods::NONE));

    assert_eq!(app.current_keys(Action::Paste), [(paste, None)]);
    assert!(
        app.current_keys(Action::TerminalPaste)
            .contains(&(paste, None))
    );
    assert_eq!(runs(paste), Some(Action::Paste));
}

/// 全局命令录入终端专用的键时提示冲突，保存后终端专用的命令让出该键。
#[test]
fn a_global_key_takes_the_terminal_key() {
    let mut app = keys_page();
    let (first, second) = app.current_keys(Action::NewTerminal)[0];
    assert_eq!(second, None);

    app.start_key_edit(RowId::Action(Action::Settings), true);
    app.key_edit_stroke(first);
    assert!(app.key_edit_conflicts().contains(&Action::NewTerminal));
    app.key_edit_stroke(key(KeyCode::Enter, Mods::NONE));

    assert!(app.current_keys(Action::Settings).contains(&(first, None)));
    assert!(
        !app.current_keys(Action::NewTerminal)
            .contains(&(first, None))
    );
}

/// 回归：修改快捷键后保存或放弃，键盘焦点回到页内的搜索框，接着打字、`↓` 不跳去设置的搜索框
/// 或别的页。
#[test]
fn finishing_a_key_edit_returns_to_the_search_box() {
    let mut app = keys_page();
    assert_eq!(app.focus, Focus::KeySearch);
    app.start_key_edit(RowId::Action(Action::GoToLine), true);
    assert_eq!(app.focus, Focus::Settings);
    app.key_edit_stroke(key(KeyCode::Escape, Mods::NONE));
    assert_eq!(app.focus, Focus::KeySearch);

    app.start_key_edit(RowId::Action(Action::GoToLine), true);
    app.key_edit_stroke(key(KeyCode::Enter, Mods::NONE));
    assert_eq!(app.focus, Focus::KeySearch);
    assert_eq!(app.settings_layout().page, SettingsPage::Keys);
}

/// 鼠标中键可以录成快捷键（#1049）；在编辑区的文字上按下时命令作用于按下处，不再框选列。
#[test]
fn a_mouse_button_is_recorded_and_runs_where_it_is_pressed() {
    let mut app = keys_page();
    show_row(&mut app, Action::ToggleBookmark);
    click_part(
        &mut app,
        SettingsPart::KeyRow(RowId::Action(Action::ToggleBookmark)),
    );
    app.pointer.modifiers = winit::keyboard::ModifiersState::ALT;
    app.on_mouse_down(MouseButton::Middle);
    app.on_mouse_up(MouseButton::Middle);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    let middle = key(KeyCode::MouseMiddle, Mods::ALT);
    let recorded = app.settings.key_edit.as_ref().unwrap().recorded;
    assert_eq!(recorded, Some((middle, None)));
    app.key_edit_stroke(key(KeyCode::Enter, Mods::NONE));
    assert!(
        app.current_keys(Action::ToggleBookmark)
            .contains(&(middle, None))
    );
    app.close_settings();

    let dir = sample_folder("mouse-shortcut");
    app.open_path(&dir.join("src/main.rs"));
    paint(&mut app);
    let (text, line) = (app.layout.text, app.fonts.line_height);
    app.on_mouse_move(text.x + 40.0, text.y + line * 1.5);
    app.pointer.modifiers = winit::keyboard::ModifiersState::ALT;
    app.on_mouse_down(MouseButton::Middle);
    app.on_mouse_up(MouseButton::Middle);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.bookmark_lines(), [1]);
    assert!(doc.selection.is_empty() && doc.text().line_of(doc.selection.head) == 1);
    crate::keymap::install(Preset::Idea, &Custom::default());
    let _ = std::fs::remove_dir_all(&dir);
}
