//! 快速打开面板（⌘P）的测试：匹配与排序、最近打开、选区预填、`文件:行:列` 跳转、选中项的移动、
//! 滚动、滚动条与卡片高度动画。

use super::*;

#[test]
fn quick_open_finds_visited_ignored_files_without_listing_unvisited_ones() {
    let dir = sample_folder("picker-ignored-history");
    let project = dir.join("workspace");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join(".gitignore"), ".env*\n").unwrap();
    std::fs::write(project.join(".env"), "one\ntwo\n").unwrap();
    std::fs::write(project.join(".env.local"), "").unwrap();
    std::fs::write(project.join("env.txt"), "").unwrap();
    let mut app = app_with(&project, false);
    let root = app.editor.root().unwrap().to_path_buf();
    let results = |app: &mut App, query: &str| {
        app.open_picker();
        app.overlays.picker.input.set_text(query);
        app.picker_refresh();
        let picker = &app.overlays.picker;
        picker
            .hits
            .iter()
            .map(|&i| picker.index.file(i).unwrap().path.to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(results(&mut app, "env"), ["env.txt"]);
    app.close_picker();
    app.open_path(&root.join(".env"));
    assert_eq!(results(&mut app, ".env"), [".env"]);
    assert_eq!(app.picker_matched(0), [0, 1, 2, 3]);
    app.close_picker();
    app.close_tab(app.editor.active.unwrap());
    app.open_path(&root.join("env.txt"));
    let mut found = results(&mut app, "env");
    found.sort();
    assert_eq!(found, [".env", "env.txt"]);
    assert_eq!(results(&mut app, ".env:2"), [".env"]);
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(root.join(".env").as_path()));
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 0));
    app.history.files.clear();
    assert_eq!(results(&mut app, ".env"), [".env"]);
    app.close_picker();
    app.close_tab(app.editor.active.unwrap());
    app.history.files.push(root.join(".env"));
    std::fs::remove_file(root.join(".env")).unwrap();
    assert!(results(&mut app, ".env").is_empty());
    // 只是暂时不在（重新生成、切换分支）：最近打开的记录还在，文件回来后仍然列出。
    app.close_picker();
    std::fs::write(root.join(".env"), "one\n").unwrap();
    assert_eq!(results(&mut app, ".env"), [".env"]);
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

/// 状态栏的提示按钮始终在原位：没有提示时也能点开历史，看过以后不消失。
#[test]
fn the_notices_button_stays_in_the_status_bar() {
    let dir = sample_folder("picker-notices-button");
    let mut app = app_with(&dir, false);
    let button = |app: &mut App| {
        paint(app);
        let found = app
            .hits
            .status
            .iter()
            .find(|(_, i)| *i == StatusItem::Notices);
        found.map(|(rect, _)| (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0))
    };

    let at = button(&mut app).expect("没有提示时按钮也在");
    app.notify(NoticeKind::Error, "出错了".to_owned());

    click(&mut app, at);
    assert!(app.overlays.picker.notices);
    app.close_picker();
    assert_eq!(button(&mut app), Some(at), "看过以后按钮还在原位");
    click(&mut app, at);
    assert!(app.overlays.picker.notices);
    assert_eq!(app.overlays.picker.hits.len(), 1);
}
