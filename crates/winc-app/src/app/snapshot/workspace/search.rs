//! 侧栏全局搜索面板与查找条行筛选的测试：搜索与结果行、单个与全部替换、「只显示匹配的
//! 行」、结果菜单、滚动条，以及悬停与按下的目标一致。

use super::*;
use crate::keymap::Action;

#[test]
fn the_exclude_field_toggles_searching_ignored_files() {
    let dir = search_folder("global-ignored");
    std::fs::write(dir.join(".gitignore"), "dist/\n").unwrap();
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    std::fs::write(dir.join("dist/out.js"), "ignoredneedle\n").unwrap();
    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.set_sidebar_view(SidebarView::Search);
    app.panels.global.details_open = true;
    app.panels.global.query.insert("ignoredneedle");
    app.global_changed(true);
    app.panels.global.engine.wait();
    paint(&mut app);
    assert!(app.no_search_results());

    // 默认不搜索被忽略的文件；点「排除」输入框右端的开关后能搜到，再点一次恢复。
    let toggle = app.panel_parts().ignored_toggle;
    assert!(toggle.w > 0.0);
    let at = (toggle.x + 4.0, toggle.y + 4.0);
    app.on_mouse_move(at.0, at.1);
    assert_eq!(app.pointer.hover, Hover::Panel(PanelButton::Ignored));
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.panels.global.include_ignored);
    app.panels.global.engine.wait();
    paint(&mut app);
    assert!(!app.no_search_results());

    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.panels.global.include_ignored);
    app.panels.global.engine.wait();
    paint(&mut app);
    assert!(app.no_search_results());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn global_regex_replace_all_uses_the_same_groups_as_the_preview() {
    let dir = search_folder("global-regex-replace");
    let open = dir.join("open.txt");
    let closed = dir.join("closed.txt");
    std::fs::write(&open, "Hello World\n").unwrap();
    std::fs::write(&closed, "Hello World\n").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&open);
    app.open_global_search(true);
    app.panels.global.regex = true;
    app.panels.global.query.set_text(r"(Hello)\s+(World)");
    app.panels.global.replace.set_text(r"\2 \1");
    app.run_global_search();
    finish_search(&mut app);
    assert_eq!(app.panels.global.engine.total(), 2);
    let preview = app.panels.global.preview().unwrap();
    assert_eq!(preview.apply("Hello World", 0..11), "World Hello");

    app.ask_replace_all();
    finish_search(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "open.txt");
    assert_eq!(doc.text().substring(0, 100), "World Hello\n");
    assert_eq!(std::fs::read_to_string(&closed).unwrap(), "World Hello\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn global_search_finds_opens_and_replaces() {
    let dir = search_folder("global");
    let mut app = app_with(&dir, false);
    paint(&mut app);

    // 点击侧栏顶部的「搜索」：侧栏切换为搜索面板，焦点在查找输入框，文件树高度变为 0。
    let (search_tab, _) = app.sidebar_tabs()[1];
    app.on_mouse_move(search_tab.x + 4.0, search_tab.y + 4.0);
    assert_eq!(app.pointer.hover, Hover::ViewTab(SidebarView::Search));
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.sidebar.view, SidebarView::Search);
    assert_eq!(app.focus, Focus::GlobalQuery);
    assert_eq!(app.layout.tree.h, 0.0);

    // 输入后延迟一段时间才搜索（`due` 记录触发时间）；回车（这里直接调用）立即搜索。
    app.edit_field(|f| f.insert("config"));
    assert!(app.panels.global.due.is_some());
    app.run_global_search();
    finish_search(&mut app);
    let files: Vec<_> = app
        .panels
        .global
        .engine
        .results
        .iter()
        .map(|f| f.relative.as_str())
        .collect();
    assert_eq!(files, ["Cargo.toml", "src/config.rs", "src/main.rs"]);
    assert_eq!(app.panels.global.engine.total(), 8);
    assert_eq!(app.panels.global.rows().len(), 3 + 8);

    // 点击文件行收起其下的匹配，再次点击展开。
    let file_row = app.result_row_rect(0);
    app.on_mouse_move(file_row.x + 40.0, file_row.y + 10.0);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.global.rows().len(), 3 + 7);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.global.rows().len(), 3 + 8);

    // 点击一处匹配：打开文件并选中该匹配，焦点仍在结果列表。
    let index = app
        .panels
        .global
        .rows()
        .iter()
        .position(|&r| r == ResultRow::Match(1, 1))
        .unwrap();
    let row = app.result_row_rect(index);
    app.on_mouse_move(row.x + 60.0, row.y + 10.0);
    assert_eq!(app.pointer.hover, Hover::Result(index));
    app.on_mouse_down(MouseButton::Left);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "config.rs");
    let selected = doc
        .text_range(doc.selection.from(), doc.selection.to())
        .unwrap();
    assert_eq!(selected, "config");
    assert_eq!(doc.text().line_of(doc.selection.head), 2);
    assert_eq!(app.focus, Focus::Results);

    // F4 跳到下一处匹配。
    app.next_result(false);
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.text_range(doc.selection.from(), doc.selection.to())
            .unwrap(),
        "Config"
    );

    // 从结果中移除 `Cargo.toml`（不改动文件），再全部替换：未打开的文件直接写盘，
    // 已打开的文件在文档中修改。
    let cargo = app.result_row_rect(0);
    paint(&mut app);
    let (_, dismiss) = row_actions(cargo, false);
    app.on_mouse_move(dismiss.x + 4.0, dismiss.y + 4.0);
    assert_eq!(app.pointer.hover, Hover::RowAction(0, RowAction::Dismiss));
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.global.engine.results.len(), 2);

    // 弹出确认框后结果发生变化（重新搜索后少了一处）时不替换，等待用户重新确认。
    app.panels.global.replace_open = true;
    app.panels.global.replace.set_text("settings");
    let total = app.panels.global.engine.total();
    app.replace_all_confirmed(total + 1);
    assert_eq!(app.panels.global.engine.total(), total);
    assert!(
        std::fs::read_to_string(dir.join("src/main.rs"))
            .unwrap()
            .contains("config")
    );

    // 没有窗口时不弹系统确认框，直接替换。
    app.ask_replace_all();
    finish_search(&mut app);

    assert_eq!(
        std::fs::read_to_string(dir.join("src/main.rs")).unwrap(),
        "fn main() {\n    let settings = load_settings();\n    println!(\"{settings:?}\");\n}\n"
    );
    assert!(
        std::fs::read_to_string(dir.join("Cargo.toml"))
            .unwrap()
            .contains("config-demo")
    );
    // `config.rs` 已打开：替换发生在文档中，可以撤销；尚未保存，磁盘上的文件不变。
    let config = app.editor.active().unwrap();
    assert!(config.is_dirty());
    assert!(
        config
            .text()
            .substring(0, config.text().end_pos())
            .contains("load_settings")
    );
    assert!(
        std::fs::read_to_string(dir.join("src/config.rs"))
            .unwrap()
            .contains("load_config")
    );
    // 替换后重新搜索：被移除（因而未被替换）的 `Cargo.toml` 仍有匹配，其余文件已没有匹配。
    let left: Vec<_> = app
        .panels
        .global
        .engine
        .results
        .iter()
        .map(|f| f.relative.as_str())
        .collect();
    assert_eq!(left, ["Cargo.toml"]);

    // 点击「文件」回到文件树，焦点在文件树。
    let (files_tab, _) = app.sidebar_tabs()[0];
    app.on_mouse_move(files_tab.x + 4.0, files_tab.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    assert_eq!(app.focus, Focus::Tree);
    assert!(app.layout.tree.h > 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 部分文件无法写入时，跨文件替换的结果以警告显示在右上角，说明未替换的文件数。
#[test]
fn replace_all_warns_in_the_corner_when_files_cannot_be_written() {
    let dir = search_folder("global-replace-readonly");
    let main = dir.join("src/main.rs");
    let set_readonly = |readonly: bool| {
        let mut permissions = std::fs::metadata(&main).unwrap().permissions();
        permissions.set_readonly(readonly);
        std::fs::set_permissions(&main, permissions).unwrap();
    };
    set_readonly(true);
    let mut app = app_with(&dir, false);
    app.set_sidebar_view(SidebarView::Search);
    app.focus = Focus::GlobalQuery;
    app.edit_field(|f| f.insert("config"));
    app.run_global_search();
    finish_search(&mut app);
    app.panels.global.replace_open = true;
    app.panels.global.replace.set_text("settings");
    app.ask_replace_all();
    finish_search(&mut app);

    assert_eq!(app.notices.kind(), Some(crate::app::NoticeKind::Warning));
    assert!(
        app.notices
            .text()
            .is_some_and(|text| text.contains("未替换")),
        "{:?}",
        app.notices.text()
    );
    set_readonly(false);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn global_search_replaces_one_match_and_filters() {
    let dir = search_folder("global-one");
    let mut app = app_with(&dir, false);
    app.open_global_search(true);
    assert!(app.panels.global.replace_open);
    paint(&mut app);

    // 只搜 `src` 目录，并排除 `main.rs`。
    app.panels.global.details_open = true;
    app.panels.global.include.set_text("src");
    app.panels.global.exclude.set_text("main.rs");
    app.panels.global.query.set_text("Config");
    app.panels.global.case_sensitive = true;
    app.run_global_search();
    finish_search(&mut app);
    let files: Vec<_> = app
        .panels
        .global
        .engine
        .results
        .iter()
        .map(|f| f.relative.as_str())
        .collect();
    assert_eq!(files, ["src/config.rs"]);
    assert_eq!(app.panels.global.engine.total(), 3);

    // 悬停在一处匹配上并点击「替换」：只替换该处，写回磁盘，之后重新搜索该文件。
    app.panels.global.replace.set_text("Settings");
    paint(&mut app);
    let row = app.result_row_rect(1);
    let (replace, _) = row_actions(row, true);
    let replace = replace.unwrap();
    app.on_mouse_move(replace.x + 4.0, replace.y + 4.0);
    assert_eq!(app.pointer.hover, Hover::RowAction(1, RowAction::Replace));
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(
        std::fs::read_to_string(dir.join("src/config.rs")).unwrap(),
        "pub struct Settings;\n\npub fn load_config() -> Config {\n    Config\n}\n"
    );
    assert_eq!(app.panels.global.engine.total(), 2);

    // 替换输入框中按 ↩：先选中下一处匹配（不替换），再按一次才替换该处，焦点留在替换输入框。
    app.focus = Focus::GlobalReplace;
    app.panels.global.selected = None;
    app.replace_from_field();
    assert_eq!(app.focus, Focus::GlobalReplace);
    assert!(
        app.panels
            .global
            .selected
            .as_ref()
            .is_some_and(|(_, m)| m.is_some())
    );
    assert_eq!(app.panels.global.engine.total(), 2);
    app.replace_from_field();
    assert_eq!(app.panels.global.engine.total(), 1);
    assert_eq!(app.focus, Focus::GlobalReplace);

    // 查找输入框中按 ↩ / ⇧↩：在结果之间跳转，焦点留在查找输入框；搜索条件已改变但尚未搜索时，
    // 先执行搜索。
    app.focus = Focus::GlobalQuery;
    app.step_from_field(false);
    assert_eq!(app.focus, Focus::GlobalQuery);
    app.panels.global.query.set_text("struct");
    app.step_from_field(false);
    assert_eq!(app.panels.global.engine.query().unwrap().text, "struct");

    // 正则表达式有误：统计行显示原因，不执行搜索。
    app.panels.global.regex = true;
    app.panels.global.query.set_text("(");
    app.run_global_search();
    assert!(
        app.panels
            .global
            .engine
            .error()
            .unwrap()
            .starts_with("正则表达式有误")
    );
    assert!(app.panels.global.rows().is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn closing_the_last_tab_drops_a_pending_jump() {
    let dir = sample_folder("pending-jump");
    let mut app = app_with(&dir.join("a.txt"), false);
    let id = app.editor.active().unwrap().id;
    // 大文件中按 ⌘G，一个时间片内没有搜到下一处：记录待跳转，搜到后再跳。
    app.bars.find.pending_jump = Some((id, 0, false));
    app.run_action(Action::CloseTab);
    assert!(app.editor.documents.is_empty());
    // 已没有标签，等待中的跳转作废；否则每帧都会视为仍在搜索，导致持续重绘。
    app.advance_search();
    assert!(app.bars.find.pending_jump.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_folders_keeps_the_search_view_and_searches_the_new_folder() {
    let first = search_folder("switch-keep-a");
    let second = search_folder("switch-keep-b");
    let mut app = app_with(&first, false);
    paint(&mut app);
    app.open_global_search(false);
    app.edit_field(|f| f.insert("config"));
    app.run_global_search();
    finish_search(&mut app);

    // 换目录：侧栏还在「搜索」，查的还是「config」，结果是新目录里的。
    app.switch_folder(&second);
    assert_eq!(
        app.editor.root(),
        Some(winc_config::files::canonicalize(&second).unwrap().as_path())
    );
    assert_eq!(app.panels.sidebar.view, SidebarView::Search);
    assert_eq!(app.panels.global.query.text(), "config");
    finish_search(&mut app);
    let root = winc_config::files::canonicalize(&second).unwrap();
    assert!(!app.panels.global.engine.results.is_empty());
    assert!(
        app.panels
            .global
            .engine
            .results
            .iter()
            .all(|r| r.path.starts_with(&root))
    );
    let _ = std::fs::remove_dir_all(&first);
    let _ = std::fs::remove_dir_all(&second);
}

#[test]
fn deleting_the_query_clears_the_results_at_once() {
    let dir = search_folder("global-clear");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.open_global_search(false);
    app.edit_field(|f| f.insert("config"));
    app.run_global_search();
    finish_search(&mut app);
    assert!(!app.panels.global.rows().is_empty());
    assert!(app.panel_parts().summary.h > 0.0);

    // 删空查找内容时，统计行与结果在同一帧清除，不等待搜索延迟结束。
    app.edit_field(|f| {
        f.select_all();
        f.delete(crate::field::Unit::Char, false)
    });
    assert!(app.panels.global.query.text().is_empty());
    assert!(app.panels.global.due.is_none());
    assert!(app.panels.global.rows().is_empty());
    assert_eq!(app.panel_parts().summary.h, 0.0);

    // 查找内容非空时，仍然等待搜索延迟结束后再搜索。
    app.edit_field(|f| f.insert("c"));
    assert!(app.panels.global.due.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_results_open_in_the_preview_tab_until_double_clicked() {
    let dir = search_folder("global-preview");
    let mut app = app_with(&dir, false);
    app.config.preview_on_click = Some(true);
    app.panels.sidebar.view = SidebarView::Search;
    app.relayout();
    paint(&mut app);
    app.focus = Focus::GlobalQuery;
    app.edit_field(|f| f.insert("config"));
    app.run_global_search();
    finish_search(&mut app);
    paint(&mut app);
    let press = |app: &mut App, row: ResultRow| {
        let index = app
            .panels
            .global
            .rows()
            .iter()
            .position(|&r| r == row)
            .unwrap();
        let rect = app.result_row_rect(index);
        app.on_mouse_move(rect.x + 60.0, rect.y + 10.0);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        paint(app);
    };
    let name = |app: &App| app.editor.active().unwrap().name().to_string();
    let tabs = app.editor.documents.len();

    // 单击一处匹配：在预览标签中打开，焦点留在结果列表。
    press(&mut app, ResultRow::Match(1, 0));
    assert_eq!(name(&app), "config.rs");
    assert_eq!(app.preview_index(), app.editor.active);
    assert_eq!(app.focus, Focus::Results);
    let opened = app.editor.documents.len();
    assert!(opened <= tabs + 1);

    // 单击另一个文件中的匹配：复用预览标签，标签数量不变。
    press(&mut app, ResultRow::Match(2, 0));
    assert_eq!(name(&app), "main.rs");
    assert_eq!(app.editor.documents.len(), opened);
    assert_eq!(app.preview_index(), app.editor.active);

    // 双击：成为普通标签，焦点进入编辑区；此后单击其他结果新开预览标签。
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.preview_index(), None);
    assert_eq!(app.focus, Focus::Editor);
    press(&mut app, ResultRow::Match(1, 0));
    assert_eq!(app.editor.documents.len(), opened + 1);
    assert_eq!(app.preview_index(), app.editor.active);

    // 未启用预览标签时，单击在普通标签中打开。
    app.config.preview_on_click = Some(false);
    press(&mut app, ResultRow::Match(0, 0));
    assert_eq!(app.preview_index(), None);
    assert_eq!(name(&app), "Cargo.toml");
    std::fs::remove_dir_all(&dir).unwrap();
}
