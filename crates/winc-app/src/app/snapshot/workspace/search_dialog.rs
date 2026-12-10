//! 在文件中查找的对话框和底部面板「搜索」标签的测试：搜索、选择、打开、移动和改变大小、
//! 按设置打开、放进底部面板、文件掩码和范围、预览的缓存、结果列表的滚动条。

use super::*;

/// 对话框的文件掩码和范围：显示文件掩码时只搜索匹配的文件；「目录」只搜索当前文件所在的目录。
#[test]
fn the_search_dialog_filters_by_mask_and_directory() {
    use crate::app::workspace::search_dialog::DialogPart;
    let dir = search_folder("search-dialog-scope");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    paint(&mut app);
    let files = |app: &mut App| {
        app.search_dialog.engine.wait();
        app.poll_search_dialog(Instant::now());
        let mut names: Vec<String> = (app.search_dialog.engine.results.iter())
            .map(|f| f.relative.clone())
            .collect();
        names.sort();
        names
    };
    app.open_search_dialog();
    app.search_dialog.query.set_text("config");
    app.search_dialog_changed(true);
    assert!(files(&mut app).iter().any(|n| n.ends_with("Cargo.toml")));

    // 文件掩码：只搜索 `*.toml`；隐藏后恢复。
    app.search_dialog.mask.set_text("*.toml");
    app.press_search_dialog(DialogPart::MaskToggle, 0.0, 0.0);
    assert_eq!(files(&mut app), ["Cargo.toml"]);
    app.press_search_dialog(DialogPart::MaskToggle, 0.0, 0.0);
    assert!(files(&mut app).len() > 1);

    // 目录：只搜索 src，不再有 Cargo.toml。
    app.press_search_dialog(DialogPart::Scope(1), 0.0, 0.0);
    assert!(app.search_dialog.in_dir);
    let names = files(&mut app);
    assert!(
        !names.is_empty() && names.iter().all(|n| !n.ends_with("Cargo.toml")),
        "{names:?}"
    );
    app.press_search_dialog(DialogPart::Scope(0), 0.0, 0.0);
    assert!(files(&mut app).iter().any(|n| n.ends_with("Cargo.toml")));

    // 在文件掩码中输入时点范围，焦点留在文件掩码中。
    app.press_search_dialog(DialogPart::MaskToggle, 0.0, 0.0);
    assert_eq!(app.focus, Focus::SearchMask);
    app.press_search_dialog(DialogPart::Scope(1), 0.0, 0.0);
    assert_eq!(app.focus, Focus::SearchMask);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 换了查询而新的结果还没到时，列表留着上一次的结果（淡色），新的结果到了再换上并回到第一条。
#[test]
fn old_results_stay_until_new_ones_arrive() {
    let dir = search_folder("search-dialog-stale");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("config");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    let before = app.search_dialog.hits.len();
    assert!(before > 1);
    app.search_dialog_select(1);

    app.search_dialog.query.set_text("load_config");
    app.search_dialog_changed(true);
    assert!(app.search_dialog.stale);
    assert_eq!(app.search_dialog.hits.len(), before);
    // 这时回车不打开上一次的结果。
    let opened = app.editor.documents.len();
    app.search_dialog_accept();
    assert!(app.search_dialog.open);
    assert_eq!(app.editor.documents.len(), opened);

    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    assert!(!app.search_dialog.stale);
    assert!(app.search_dialog.hits.len() < before);
    assert_eq!(app.search_dialog.selected, 0);
    std::fs::remove_dir_all(&dir).unwrap();
}
