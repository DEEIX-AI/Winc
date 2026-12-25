//! 快速打开面板（⌘P）的测试：匹配与排序、最近打开、选区预填、`文件:行:列` 跳转、选中项的移动、
//! 滚动、滚动条与卡片高度动画。

use super::*;

fn finish_picker_search(app: &mut App) {
    let due = Instant::now() + Duration::from_secs(1);
    let deadline = due + Duration::from_secs(5);
    while app.poll_picker_search(due).is_some() {
        assert!(Instant::now() < deadline, "快速打开搜索未结束");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// 正文按处列出，文件表换新后回车仍跳到选中的那一处，列按字符计算。
#[test]
fn quick_search_opens_the_selected_occurrence() {
    let dir = sample_folder("quick-search");
    let extra = sample_folder("quick-search-extra");
    let path = dir.join("src/notes.md");
    std::fs::write(&path, "# 记录\n前言 目标:7 与 目标:7\n").unwrap();
    std::fs::write(dir.join(".gitignore"), "skip.txt\n").unwrap();
    std::fs::write(dir.join("skip.txt"), "目标:7").unwrap();
    std::fs::write(extra.join("other.txt"), "另一个目录的目标:7").unwrap();
    let mut app = app_with(&dir.join("a.txt"), false);
    app.add_folder(&extra);
    app.run(Command::Insert("尚未保存的目标:7\n".into()));
    app.panels.global.open_only = true;
    app.panels.global.query.set_text("hello");
    app.run_global_search();
    app.panels.global.engine.wait();
    app.open_tree_filter();
    app.edit_field(|f| f.insert("notes"));

    assert!(app.run_action(winc_keymap::Action::QuickOpen));
    app.edit_field(|f| f.insert("%"));
    assert!(app.poll_picker_search(Instant::now()).is_none());
    assert!(app.overlays.picker.hits.is_empty());
    let before = Instant::now();
    app.edit_field(|f| f.insert("目标:7"));
    assert!(app.poll_picker_search(before).unwrap() > before);
    paint(&mut app);
    finish_picker_search(&mut app);
    let picker = &app.overlays.picker;
    assert_eq!(picker.hits.len(), 4);
    let rows: Vec<_> = (0..picker.hits.len())
        .map(|i| picker.content_row(i).unwrap())
        .collect();
    assert!(rows.iter().any(|(f, _)| f.path == dir.join("a.txt")));
    assert!(rows.iter().any(|(f, _)| f.path == extra.join("other.txt")));
    let selected = rows.iter().rposition(|(f, _)| f.path == path).unwrap();
    let found = rows[selected].1;
    assert_eq!(&found.preview[found.highlight.clone()], "目标:7");
    // 结果到达后还没有重绘就移动选中项，列表仍按新的高度判断是否滚动。
    for _ in 0..selected {
        app.picker_move(true);
    }
    assert_eq!(app.overlays.picker.scroll, 0.0);

    // 文件树正在过滤、目录又没有可靠的监视时，换表途中会重建文件表。
    app.overlays.picker.stale = true;
    app.overlays.picker.index.refresh();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.overlays.picker.index.is_ready() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
        app.picker_indexed();
    }
    shoot_if_asked(&mut app, "quick-search");
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_ref(), Some(&path));
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()), (1, 10));
    assert_eq!(doc.text().pos_to_line_col(doc.selection.to()), (1, 14));
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(app.panels.global.engine.total(), 1);
    assert_eq!(app.panels.global.query.text(), "hello");
    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(extra).unwrap();
}

/// 没有工作区时搜索未命名文档。改词、换前缀和关闭面板都不能再打开旧结果。
#[test]
fn quick_search_drops_stale_matches_and_leaves_commands_alone() {
    let mut app = blank_app(true);
    app.new_file_with_text("第一个\n100% Ready".into(), None);
    let target = app.editor.active().unwrap().id;
    app.new_file();
    let current = app.editor.active().unwrap().id;
    app.open_picker();
    app.edit_field(|f| f.insert("%ready"));
    finish_picker_search(&mut app);
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.edit_field(|f| f.insert("!"));
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert_eq!(app.editor.active().unwrap().id, current);

    app.poll_picker_search(Instant::now() + Duration::from_secs(1));
    app.open_palette();
    app.edit_field(|f| f.insert("%ready"));
    app.handle_event(UserEvent::Searched);
    assert_eq!(app.overlays.picker.input.text(), ">%ready");
    assert!(app.picker_lists_commands());
    assert!(app.overlays.picker.content_search().is_none());

    app.open_picker();
    app.edit_field(|f| f.insert("%ready"));
    app.close_picker();
    assert!(
        app.poll_picker_search(Instant::now() + Duration::from_secs(1))
            .is_none()
    );
    app.open_picker();
    app.edit_field(|f| f.insert("%% ready"));
    finish_picker_search(&mut app);
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.id, target);
    assert_eq!(
        doc.text_range(doc.selection.from(), doc.selection.to())
            .unwrap(),
        "% Ready"
    );
}

/// 改词后旧结果留到新结果到达，面板不会先收起再展开。此时回车不打开旧结果，只让搜索马上开始。
#[test]
fn editing_a_quick_search_keeps_old_matches_until_new_ones_arrive() {
    let dir = sample_folder("quick-search-edit");
    std::fs::write(dir.join("many.txt"), "foobar\n".repeat(12)).unwrap();
    std::fs::write(dir.join("tab.txt"), "foo\tbar\n").unwrap();
    let mut app = app_with(&dir, false);
    app.open_picker();
    app.edit_field(|f| f.insert("% foo"));
    finish_picker_search(&mut app);
    paint(&mut app);
    let (rows, height) = (app.overlays.picker.hits.len(), app.layout.picker.h);
    assert_eq!(rows, 13);

    let before = Instant::now();
    app.edit_field(|f| f.insert("\t"));
    shoot_if_asked(&mut app, "quick-search-edit");
    assert_eq!(app.overlays.picker.hits.len(), rows);
    assert_eq!(app.layout.picker.h, height);
    app.picker_accept();
    assert!(app.overlays.picker.open);
    let wake = app.poll_picker_search(before);
    assert!(wake.is_none_or(|at| at == before + GLOBAL_POLL));

    finish_picker_search(&mut app);
    let picker = &app.overlays.picker;
    assert_eq!(picker.hits.len(), 1);
    assert_eq!(picker.content_row(0).unwrap().0.relative, "tab.txt");

    app.edit_field(|f| {
        f.set_text("%");
        true
    });
    assert!(app.overlays.picker.hits.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 搜索途中新文件排到选中项之前：选中的仍是原来那一处，屏幕上的行不动。
#[test]
fn matches_arriving_above_the_selection_leave_the_list_in_place() {
    let dir = sample_folder("quick-search-stream");
    let path = dir.join("src/z.txt");
    std::fs::write(&path, "目标\n".repeat(30)).unwrap();
    let mut app = app_with(&dir, false);
    app.open_picker();
    app.edit_field(|f| f.insert("%目标"));
    finish_picker_search(&mut app);
    app.picker_move(true);
    app.set_pane_scroll(ScrollTarget::Picker, f32::MAX);
    let top = |app: &App| {
        let picker = &app.overlays.picker;
        let row = (picker.scroll / PICKER_ROW) as usize;
        let (file, found) = picker.content_row(row).unwrap();
        (file.path.clone(), found.line)
    };
    assert_eq!(top(&app), (path.clone(), 20));

    let (file, _) = app.overlays.picker.content_row(0).unwrap();
    let earlier = winc_editor::FileResult {
        path: dir.join("src/a.txt"),
        relative: "src/a.txt".to_owned(),
        matches: file.matches[..2].to_vec(),
        lossy: false,
    };
    app.content_result_arrives(earlier);
    assert_eq!(top(&app), (path.clone(), 20));
    let picker = &app.overlays.picker;
    let (file, found) = picker.content_row(picker.selected).unwrap();
    assert_eq!((&file.path, found.line), (&path, 1));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 搜索之后文件变短：选区不超出文末，接着移动光标、键入不会越界。
#[test]
fn a_match_in_a_file_that_shrank_stays_inside_the_text() {
    let dir = sample_folder("quick-search-shrunk");
    let path = dir.join("short.txt");
    std::fs::write(&path, "x\nneedle\n").unwrap();
    let mut app = app_with(&dir, false);
    app.open_picker();
    app.edit_field(|f| f.insert("%needle"));
    finish_picker_search(&mut app);
    std::fs::write(&path, "x\n").unwrap();
    app.picker_accept();
    app.run(Command::MoveRight {
        word: false,
        extend: false,
    });
    app.run(Command::Insert("a".into()));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_ref(), Some(&path));
    let text = doc.text_range(0, doc.text().end_pos());
    assert_eq!(text.as_deref(), Some("x\na"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 文件已由符号链接打开，再从正文结果中选真实路径：与文件列表相同，改为定位到真实路径。
#[cfg(unix)]
#[test]
fn a_match_chosen_by_its_real_path_is_located_there() {
    let dir = sample_folder("quick-search-link");
    let (real, link) = (dir.join("src/notes.md"), dir.join("linked.md"));
    std::fs::write(&real, "目标\n").unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let mut app = app_with(&link, false);
    assert_eq!(app.editor.active().unwrap().opened_path, Some(link));
    app.open_picker();
    app.edit_field(|f| f.insert("%目标"));
    finish_picker_search(&mut app);
    let picker = &app.overlays.picker;
    let row = (0..picker.hits.len())
        .position(|i| picker.content_row(i).unwrap().0.path == real)
        .unwrap();
    for _ in 0..row {
        app.picker_move(true);
    }
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().opened_path, None);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 选中的是只在最近打开中的文件（被忽略）时后台换了文件表：换表以后仍选中它，回车打开的
/// 还是它。
#[test]
fn rewalking_keeps_a_selected_history_only_file() {
    let dir = sample_folder("picker-rewalk-history");
    let project = dir.join("workspace");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join(".gitignore"), ".env*\n").unwrap();
    std::fs::write(project.join(".env"), "").unwrap();
    for name in ["env.txt", "envoy.txt", "venv.txt"] {
        std::fs::write(project.join(name), "").unwrap();
    }
    let mut app = app_with(&project, false);
    let root = app.editor.root().unwrap().to_path_buf();
    app.open_path(&root.join(".env"));
    app.close_tab(app.editor.active.unwrap());
    app.open_picker();
    app.overlays.picker.input.set_text("env");
    app.picker_refresh();
    let picker = &app.overlays.picker;
    let selected = (picker.hits.iter())
        .position(|&i| picker.index.absolute(i).as_deref() == Some(root.join(".env").as_path()))
        .unwrap();
    app.overlays.picker.selected = selected;

    app.overlays.picker.index.refresh();
    for _ in 0..500 {
        app.picker_indexed();
        if app.overlays.picker.index.is_ready() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(app.overlays.picker.index.is_ready());
    let picker = &app.overlays.picker;
    let chosen = picker.hits.get(picker.selected).copied();
    let path = chosen.and_then(|i| picker.index.absolute(i));
    assert_eq!(path.as_deref(), Some(root.join(".env").as_path()));
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(root.join(".env").as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}
