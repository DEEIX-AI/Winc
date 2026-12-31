//! PDF 预览的测试：翻页、缩放、查找和位置的记录。

#[cfg(any(target_os = "macos", windows))]
use super::*;

/// 预览中的 PDF 可以被其他程序改写，例如 LaTeX、Typst 重新编译：预览不占用文件，改写后按新的
/// 内容重新打开。回归：Windows 上按路径打开时系统映射着整个文件，改写失败（#609）。
#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_previewed_pdf_can_be_rewritten_by_other_programs() {
    let dir = sample_folder("pdf-rewrite");
    let path = dir.join("论文.pdf");
    std::fs::write(&path, sample_pdf(3)).unwrap();
    let mut app = open_pdf(&path, false);
    let count = |app: &App| {
        let pages = app.preview.pdf.pages.as_ref().unwrap();
        pages.as_ref().unwrap().len()
    };
    assert_eq!(count(&app), 3);

    // 渲染线程仍持有文档时改写文件。
    std::fs::write(&path, sample_pdf(5)).unwrap();
    app.check_disk();
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    assert_eq!(count(&app), 5);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 不显示缩略图时也应更新阅读位置，否则切换布局会退回到上次显示缩略图的页。
#[cfg(any(target_os = "macos", windows))]
#[test]
fn pdf_layout_changes_keep_the_page_without_thumbnails() {
    let dir = sample_folder("pdf-navigation");
    let path = dir.join("chapters.pdf");
    std::fs::write(&path, outlined_pdf(8, &[("Section 5", 0, 4, 792)])).unwrap();
    let mut app = open_pdf(&path, false);
    app.set_pdf_outline_tab(true);
    paint(&mut app);
    let &(_, _, page, top) = app.hits.pdf_outline_items.first().unwrap();
    app.scroll_pdf_to_place(page, top);
    paint(&mut app);
    assert_eq!(app.preview.pdf.page, Some((4, 8)));
    app.toggle_pdf_fit_page();
    paint(&mut app);
    assert_eq!(app.preview.pdf.page, Some((4, 8)));
    app.state.pdf_thumbnails_hidden = true;
    app.scroll_pdf_to_place(6, 0.0);
    paint(&mut app);
    app.toggle_pdf_paged();
    paint(&mut app);
    assert_eq!(app.preview.pdf.page, Some((6, 8)));
    let _ = std::fs::remove_dir_all(&dir);
}
