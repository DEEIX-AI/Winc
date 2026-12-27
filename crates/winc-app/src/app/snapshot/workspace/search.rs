//! 侧栏全局搜索面板与查找条行筛选的测试：搜索与结果行、单个与全部替换、「只显示匹配的
//! 行」、结果菜单、滚动条，以及悬停与按下的目标一致。

use super::*;
use winit::keyboard::ModifiersState;

/// 两个根下有相同的相对路径时，「在目录中查找」和全部替换都只作用于选中的目录。
#[test]
fn find_in_folder_replaces_only_in_the_selected_project_root() {
    let dir = sample_folder("find-in-folder-project");
    let project = dir.join("team.winc-project");
    let test = dir.join("test");
    let tmp2 = dir.join("tmp2");
    for root in [&test, &tmp2] {
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("other"), "blue").unwrap();
    }
    // 主根中的同名子目录不能截走附加根的搜索，切换到对话框时也一样。
    std::fs::create_dir_all(test.join("tmp2/src")).unwrap();
    std::fs::write(test.join("tmp2/src/zz"), "blue").unwrap();
    for text in [
        r#"{"folders":[{"path":"test"},{"path":"tmp2"}]}"#,
        r#"{"folders":[{"path":"tmp2"},{"path":"test"}]}"#,
    ] {
        std::fs::write(&project, text).unwrap();
        std::fs::write(test.join("src/zz"), "test=blue").unwrap();
        std::fs::write(tmp2.join("src/zz"), "tmp2=blue").unwrap();
        let mut app = blank_app(false);
        app.open_from_outside(&project);
        app.config.find_in_files = Some(winc_config::SearchStyle::Sidebar);
        app.panels.global.query.set_text("blue");
        // 侧栏转到对话框时，仍能从所选根排除路径，也能排除整个 src 目录。
        for (exclude, hits) in [("./src/zz", 0), ("src", 0), ("", 1)] {
            app.panels.global.exclude.set_text(exclude);
            app.find_in_folder(&tmp2.join("src"));
            finish_search(&mut app);
            assert_eq!(app.panels.global.engine.total(), hits);
            app.open_search_dialog_from_panel();
            app.search_dialog.engine.wait();
            assert_eq!(app.search_dialog.engine.total(), hits);
            app.close_search_dialog();
        }
        let expected = tmp2.join("src/zz");
        let g = &app.panels.global;
        assert_eq!(g.include.text(), "./tmp2/src");
        assert_eq!(g.engine.query(), Some(&g.current_query()));
        assert_eq!(g.engine.results[0].path, expected);
        assert_eq!(g.engine.results[0].matches[0].preview, "tmp2=blue");
        assert_eq!(app.search_dialog.engine.results[0].path, expected);

        // 上一轮单项替换的后台刷新不能把其他目录中的文件带回结果列表。
        let engine = &mut app.panels.global.engine;
        assert!(!engine.refresh_files([(test.join("src/zz"), None), (tmp2.join("other"), None)]));
        app.panels.global.replace.set_text("green");
        app.ask_replace_all();
        finish_search(&mut app);
        assert_eq!(std::fs::read(&expected).unwrap(), b"tmp2=green");
        assert_eq!(std::fs::read(test.join("src/zz")).unwrap(), b"test=blue");
        assert_eq!(std::fs::read(test.join("tmp2/src/zz")).unwrap(), b"blue");
        assert_eq!(std::fs::read(tmp2.join("other")).unwrap(), b"blue");
        assert_eq!(app.panels.global.engine.total(), 0);

        app.panels.global.query.set_text("=");
        app.find_in_folder(&tmp2);
        finish_search(&mut app);
        assert_eq!(app.panels.global.include.text(), "./tmp2");
        assert_eq!(app.panels.global.engine.total(), 1);
        assert_eq!(app.panels.global.engine.results[0].path, expected);
        app.press_panel_button(winc_layout::PanelButton::Mask);
        finish_search(&mut app);
        assert_eq!(app.panels.global.engine.total(), 2);
        app.find_in_folder(&test.join("src"));
        finish_search(&mut app);
        assert_eq!(app.panels.global.include.text(), "./test/src");
        assert_eq!(app.panels.global.engine.total(), 1);
        app.click_result(1, false);
        assert_eq!(app.editor.active().unwrap().path, Some(test.join("src/zz")));
        app.panels.global.include.set_text("");
        app.run_global_search();
        finish_search(&mut app);
        assert_eq!(app.panels.global.engine.total(), 2);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// 同名根目录、带 glob 特殊字符的子目录和仅搜索打开的文件同时生效，转到对话框仍指向原文件。
#[test]
fn find_in_folder_distinguishes_open_files_in_identically_named_roots() {
    let dir = sample_folder("find-in-folder-open");
    let first = dir.join("a/repo[1],lib");
    let second = dir.join("b/repo[1],lib");
    let file = "src[1],lib/zz";
    for root in [&first, &second] {
        std::fs::create_dir_all(root.join("src[1],lib")).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/zz"), "needle").unwrap();
        std::fs::write(root.join(file), "needle").unwrap();
        std::fs::write(root.join("src[1],lib/closed"), "needle").unwrap();
    }
    let mut app = app_with(&first, false);
    app.config.find_in_files = Some(winc_config::SearchStyle::Sidebar);
    app.find_in_folder(&first.join("src"));
    assert_eq!(app.panels.global.include.text(), "./src");
    app.panels.global.query.set_text("needle");
    app.find_in_folder(&first.join(file));
    finish_search(&mut app);
    assert_eq!(app.panels.global.engine.total(), 2);

    app.add_folder(&second);
    app.open_path(&first.join(file));
    app.open_path(&second.join(file));
    app.show_files();
    app.panels.global.open_only = true;
    app.find_in_folder(&second);
    finish_search(&mut app);
    assert_eq!(app.panels.global.engine.total(), 1);
    assert_eq!(app.panels.global.engine.results[0].path, second.join(file));
    app.find_in_folder(&second.join(file));
    finish_search(&mut app);
    assert_eq!(app.panels.global.engine.total(), 1);
    assert_eq!(app.panels.global.engine.results[0].path, second.join(file));
    let engine = &mut app.panels.global.engine;
    assert!(!engine.refresh_files([(second.join("src[1],lib/closed"), None)]));

    app.open_search_dialog_from_panel();
    app.search_dialog.engine.wait();
    assert_eq!(app.search_dialog.engine.total(), 1);
    assert_eq!(app.search_dialog.engine.results[0].path, second.join(file));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 结果标签页中第 `line` 行第 `col` 个字符中点的窗口坐标。
fn editor_text_point(app: &App, line: usize, col: usize) -> (f32, f32) {
    let t = app.layout.text;
    let doc = app.editor.active().unwrap();
    let axis = app.metrics.text_x(t.x + TEXT_PAD - doc.scroll_x);
    let at = |c| axis.x(doc.col_to_x(line, c, app.editor.active_tab_width()));
    (
        (at(col) + at(col + 1)) / 2.0,
        t.y + ((line as f64 - doc.scroll_line) as f32 + 0.5) * app.fonts.line_height,
    )
}

/// 结果标签页中 `⌘`/`Ctrl` 单击分组标题或结果行、双击结果行均可跳回原始位置；编辑后映射失效。
#[test]
fn search_results_editor_jumps_back_and_drops_links_after_edit() {
    let dir = search_folder("global-results-editor-jump");
    let mut app = app_with(&dir, false);
    app.open_global_search(true);
    app.panels.global.query.set_text("let config");
    app.run_global_search();
    finish_search(&mut app);

    app.open_search_results_in_editor();
    let result_id = app.editor.active().unwrap().id;
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .substring(0, app.editor.active().unwrap().text().end_pos());
    let header = text
        .lines()
        .position(|line| line == "src/main.rs:")
        .unwrap();
    let line = text
        .lines()
        .position(|line| {
            line.trim_start().starts_with(|c: char| c.is_ascii_digit())
                && line.contains("let config")
        })
        .unwrap();
    paint(&mut app);

    // 按住主修饰键单击分组标题：打开对应文件。
    app.pointer.modifiers = command_modifiers();
    let point = editor_text_point(&app, header, 2);
    click(&mut app, point);
    app.pointer.modifiers = ModifiersState::empty();
    assert_eq!(app.editor.active().unwrap().name(), "main.rs");

    // 按住主修饰键单击结果行：跳到原始行与列。
    app.activate_tab(app.editor.index_of(result_id).unwrap());
    paint(&mut app);
    app.pointer.modifiers = command_modifiers();
    let line_text = text.lines().nth(line).unwrap();
    let col = line_text.find("config").unwrap();
    let point = editor_text_point(&app, line, col);
    click(&mut app, point);
    app.pointer.modifiers = ModifiersState::empty();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "main.rs");
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 8));

    let double_click = |app: &mut App, point: (f32, f32)| {
        app.pointer.last_click = None;
        click(app, point);
        if let Some(last) = &mut app.pointer.last_click {
            last.at = std::time::Instant::now();
        }
        click(app, point);
    };

    // 双击结果行：同样跳到原始行与列。
    app.activate_tab(app.editor.index_of(result_id).unwrap());
    paint(&mut app);
    let point = editor_text_point(&app, line, col);
    double_click(&mut app, point);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "main.rs");
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 8));

    // 编辑结果标签页后，旧的行号映射自动失效，双击不再误跳转。
    app.activate_tab(app.editor.index_of(result_id).unwrap());
    app.run(Command::Insert("\n".into()));
    paint(&mut app);
    let shifted = editor_text_point(&app, line + 1, col);
    double_click(&mut app, shifted);
    assert_eq!(app.editor.active().unwrap().id, result_id);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn global_regex_replace_all_uses_the_same_groups_as_the_preview() {
    let dir = search_folder("global-regex-replace");
    let open = dir.join("open.txt");
    let closed = dir.join("closed.txt");
    std::fs::write(&open, "Hello World\n").unwrap();
    std::fs::write(&closed, "Hello World\n").unwrap();
    #[cfg(unix)]
    let ext = {
        let ext = dir.with_file_name("global-regex-replace-linked");
        let _ = std::fs::remove_dir_all(&ext);
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("linked_open.txt"), "Hello World\n").unwrap();
        std::os::unix::fs::symlink(&ext, dir.join("linked")).unwrap();
        ext
    };
    let mut app = app_with(&dir, false);
    #[cfg(unix)]
    app.open_path(&dir.join("linked/linked_open.txt"));
    app.open_path(&open);
    app.open_global_search(true);
    app.panels.global.regex = true;
    app.panels.global.query.set_text(r"(Hello)\s+(World)");
    app.panels.global.replace.set_text(r"\2 \1");
    app.run_global_search();
    finish_search(&mut app);
    let expected = if cfg!(unix) { 3 } else { 2 };
    assert_eq!(app.panels.global.engine.total(), expected);
    let preview = app.panels.global.preview().unwrap();
    assert_eq!(preview.apply("Hello World", 0..11), "World Hello");

    app.ask_replace_all();
    finish_search(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "open.txt");
    assert_eq!(doc.text().substring(0, 100), "World Hello\n");
    assert_eq!(std::fs::read_to_string(&closed).unwrap(), "World Hello\n");
    #[cfg(unix)]
    {
        // 软链目录下已打开的文件应替换内存中的标签，而非绕过打开标签直接改写磁盘。
        let linked_doc = app
            .editor
            .documents
            .iter()
            .find(|d| d.name() == "linked_open.txt")
            .unwrap();
        assert_eq!(linked_doc.text().substring(0, 100), "World Hello\n");
        assert!(linked_doc.is_dirty());
        assert_eq!(
            std::fs::read_to_string(ext.join("linked_open.txt")).unwrap(),
            "Hello World\n"
        );
        std::fs::remove_dir_all(&ext).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn global_search_finds_opens_and_replaces() {
    let dir = search_folder("global");
    let mut app = app_with(&dir, false);
    paint(&mut app);

    // 点击侧栏顶部的「搜索」：侧栏切换为搜索面板，焦点在查找输入框，文件树高度变为 0。
    let (search_tab, _) = app.sidebar_tabs().nth(1).unwrap();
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
    let (files_tab, _) = app.sidebar_tabs().next().unwrap();
    app.on_mouse_move(files_tab.x + 4.0, files_tab.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    assert_eq!(app.focus, Focus::Tree);
    assert!(app.layout.tree.h > 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}
