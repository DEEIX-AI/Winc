//! 侧栏全局搜索的「仅在打开的文件中搜索」：只搜打开的文件和未命名的文档；未命名文档的结果可以
//! 打开、替换，右键菜单中没有与路径有关的项。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::layout::{PanelButton, RowAction};

/// 当前标签中所选的文字。
fn selected_text(app: &App) -> String {
    let doc = app.editor.active().unwrap();
    let s = doc.selection;
    doc.text_range(s.from(), s.to()).unwrap()
}

/// 「包含」右端的开关打开后只搜打开的文件（未保存的修改按内存中的内容）和未命名的文档；未命名
/// 文档的结果以它的名字显示，点击切换到它的标签并选中匹配，可以替换，菜单中没有复制路径、在文件
/// 树中显示。关掉开关后恢复搜索整个目录。
#[test]
fn open_files_only_searches_open_and_untitled_documents() {
    let dir = search_folder("search-open-only");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let root = winc_config::files::canonicalize(&dir).unwrap();
    let main = root.join("src/main.rs");
    app.new_file();
    app.run(winc_editor::Command::Insert(
        "draft\nlet config = 1;\n".into(),
    ));
    let untitled = app.editor.active().unwrap();
    let (untitled_id, untitled_name) = (untitled.id, untitled.name().into_owned());
    app.open_path(&main);

    app.set_sidebar_view(SidebarView::Search);
    app.panels.global.details_open = true;
    app.panels.global.query.insert("config");
    app.global_changed(true);
    finish_search(&mut app);
    let names = |app: &App| -> Vec<String> {
        let results = app.panels.global.engine.results.iter();
        let mut names: Vec<String> = results.map(|f| f.relative.clone()).collect();
        names.sort();
        names
    };
    assert_eq!(names(&app), ["Cargo.toml", "src/config.rs", "src/main.rs"]);

    let toggle = app.panel_parts().open_toggle;
    assert!(toggle.w > 0.0);
    let at = (toggle.x + 4.0, toggle.y + 4.0);
    app.on_mouse_move(at.0, at.1);
    assert_eq!(app.pointer.hover, Hover::Panel(PanelButton::OpenOnly));
    assert!(app.pointer.hover.has_tooltip());
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.panels.global.open_only);
    finish_search(&mut app);
    let mut expected = vec!["src/main.rs".to_owned(), untitled_name.clone()];
    expected.sort();
    assert_eq!(names(&app), expected);

    let key = winc_editor::untitled_key(untitled_id);
    let f = (app.panels.global.engine.results.iter())
        .position(|f| f.path == key)
        .unwrap();
    let row_of =
        |app: &App, row: ResultRow| app.panels.global.rows().iter().position(|&r| r == row);

    // 菜单：可以打开、从结果中移除，没有与路径有关的项。
    app.open_context_menu(MenuTarget::SearchResult(key.clone(), None), (0.0, 0.0));
    let commands: Vec<MenuCommand> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    app.overlays.context_menu = None;
    assert!(commands.contains(&MenuCommand::OpenFiles));
    assert!(commands.contains(&MenuCommand::DismissResult));
    assert!(!commands.contains(&MenuCommand::CopyPath));
    assert!(!commands.contains(&MenuCommand::RevealInTree));

    // 点击匹配：切换到未命名文档的标签并选中匹配。
    let at = row_of(&app, ResultRow::Match(f, 0)).unwrap();
    app.click_result(at, false);
    assert_eq!(app.editor.active().map(|d| d.id), Some(untitled_id));
    assert_eq!(selected_text(&app), "config");

    // 替换：在文档中替换，之后没有匹配，移出结果。
    app.panels.global.replace_open = true;
    app.panels.global.replace.insert("settings");
    let file = row_of(&app, ResultRow::File(f)).unwrap();
    app.press_row_action(file, RowAction::Replace);
    let text = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap();
    assert_eq!(text, "draft\nlet settings = 1;\n");
    assert_eq!(names(&app), ["src/main.rs"]);

    let toggle = app.panel_parts().open_toggle;
    super::click(&mut app, (toggle.x + 4.0, toggle.y + 4.0));
    assert!(!app.panels.global.open_only);
    finish_search(&mut app);
    assert_eq!(names(&app), ["Cargo.toml", "src/config.rs", "src/main.rs"]);
    std::fs::remove_dir_all(&dir).unwrap();
}
