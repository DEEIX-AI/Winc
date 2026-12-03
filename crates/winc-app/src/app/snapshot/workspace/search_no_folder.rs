//! 未打开目录时的侧栏搜索：只搜打开的文件和未命名的文档，打开、关闭目录时的切换。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::keymap::Action;
use crate::layout::{PanelButton, PanelTool};
use winc_config::SearchStyle;

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 打开 `dir` 中的 `a.txt` 和一个写着 `main` 的未命名文档，返回未命名文档的名字。
fn open_documents(app: &mut App, dir: &Path) -> String {
    app.new_file();
    app.run(winc_editor::Command::Insert("let main = 1;\n".into()));
    let draft = app.editor.active().unwrap().name().into_owned();
    app.open_path(&dir.join("a.txt"));
    draft
}

/// 两种「在文件中查找」都切到侧栏的搜索，焦点放进查找框；查找内容为空时结果的位置上是「打开
/// 目录」。只搜打开的文件和未命名的文档，文件以完整路径显示，不能复制相对路径、在文件树中显示；
/// 「包含」「排除」里没有开关，「在对话框中打开」不可用。
#[test]
fn find_in_files_without_folder_searches_open_files() {
    let dir = sample_folder("search-no-folder-open");
    let mut app = blank_app(false);
    let draft = open_documents(&mut app, &dir);

    for style in [SearchStyle::Sidebar, SearchStyle::Dialog] {
        app.config.find_in_files = Some(style);
        app.set_sidebar(false);
        app.focus = Focus::Editor;
        app.run_action(Action::FindInFiles);
        assert!(!app.search_dialog.open);
        assert!(app.sidebar_open());
        assert_eq!(app.panels.sidebar.view, SidebarView::Search);
        assert_eq!(app.focus, Focus::GlobalQuery);
    }
    app.panels.global.query.set_text("");
    app.global_changed(true);
    paint(&mut app);
    assert!(app.hits.search_open_folder.is_some());

    app.panels.global.details_open = true;
    app.panels.global.query.insert("main");
    app.global_changed(true);
    finish_search(&mut app);
    assert!(app.hits.search_open_folder.is_none());
    let file = dir.join("a.txt");
    let shown = winc_editor::display_path(&file, None).replace(std::path::MAIN_SEPARATOR, "/");
    let mut names: Vec<String> = (app.panels.global.engine.results.iter())
        .map(|f| f.relative.clone())
        .collect();
    names.sort();
    let mut expected = vec![shown, draft];
    expected.sort();
    assert_eq!(names, expected);

    let parts = app.panel_parts();
    assert!(parts.include.w > 0.0);
    assert_eq!((parts.open_toggle.w, parts.ignored_toggle.w), (0.0, 0.0));
    app.press_panel_button(PanelButton::Tool(PanelTool::OpenDialog));
    assert!(!app.search_dialog.open);

    app.open_context_menu(MenuTarget::SearchResult(file, None), (0.0, 0.0));
    let commands = menu_commands(&app);
    app.overlays.context_menu = None;
    assert!(commands.contains(&(MenuCommand::CopyPath, true)));
    assert!(commands.contains(&(MenuCommand::CopyRelativePath, false)));
    assert!(commands.contains(&(MenuCommand::RevealInTree, false)));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 打开目录后「包含」「排除」里出现开关、「打开目录」消失；关闭目录后回到只搜打开的文件，查找框
/// 仍可点击。
#[test]
fn opening_and_closing_a_folder_switches_the_search_scope() {
    let dir = sample_folder("search-panel-folder-transition");
    let mut app = blank_app(false);
    app.open_global_search(false);
    app.panels.global.details_open = true;
    paint(&mut app);
    assert!(app.hits.search_open_folder.is_some());
    assert_eq!(app.panel_parts().open_toggle.w, 0.0);

    app.on_picked(Pick::FolderOf(dir.clone()), Some(dir.clone()));
    paint(&mut app);
    assert_eq!(app.editor.root(), Some(dir.as_path()));
    assert_eq!(app.panels.sidebar.view, SidebarView::Search);
    assert!(app.hits.search_open_folder.is_none());
    assert!(app.panel_parts().open_toggle.w > 0.0);

    app.close_folder_now();
    app.toggle_sidebar();
    paint(&mut app);
    assert!(app.editor.workspace.is_none());
    assert_eq!(app.panels.sidebar.view, SidebarView::Search);
    assert!(app.hits.search_open_folder.is_some());
    assert_eq!(app.panel_parts().open_toggle.w, 0.0);
    app.focus = Focus::Editor;
    let query = app.panels.global.query.view.area;
    click(&mut app, center(query));
    assert_eq!(app.focus, Focus::GlobalQuery);
    std::fs::remove_dir_all(dir).unwrap();
}
