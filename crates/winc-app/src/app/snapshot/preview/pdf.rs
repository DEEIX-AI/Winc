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

/// `PyMuPDF` 生成的一页 AES-128 PDF；密码两端的空格是密码的一部分。
#[cfg(windows)]
#[test]
fn pdf_password_can_be_cancelled_and_retried() {
    use winit::keyboard::{Key, NamedKey};
    let dir = sample_folder("pdf-password");
    let path = dir.join("加密.pdf");
    std::fs::write(&path, include_bytes!("locked.pdf")).unwrap();
    let mut app = open_pdf(&path, false);
    shoot_if_asked(&mut app, "pdf-password");
    let enter = Key::Named(NamedKey::Enter);
    assert!(app.overlays.form_dialog.as_ref().unwrap().name.is_masked());
    assert!(app.dialog_key(&Key::Named(NamedKey::Escape), "", false));
    shoot_if_asked(&mut app, "pdf-locked");
    assert!(app.overlays.form_dialog.is_none());
    assert!(app.pdf_key(&enter));
    for password in ["abc", " abc "] {
        let dialog = app.overlays.form_dialog.as_mut().unwrap();
        assert!(dialog.name.text().is_empty());
        dialog.name.set_text(password);
        assert!(app.dialog_key(&enter, "", false));
        app.wait_for_pdf();
        if password == "abc" {
            shoot_if_asked(&mut app, "pdf-password-retry");
        } else {
            paint(&mut app);
        }
    }
    assert!(app.overlays.form_dialog.is_none());
    let pages = app.preview.pdf.pages.as_ref().unwrap();
    assert_eq!(pages.as_ref().unwrap().len(), 1);
    app.wait_for_pdf();
    assert!(app.preview.pdf.rendered.contains_key(&0));
    std::fs::write(&path, b"%PDF-1.7\ninvalid").unwrap();
    app.check_disk();
    app.wait_for_pdf();
    paint(&mut app);
    assert!(app.overlays.form_dialog.is_none());
    assert!(app.preview.pdf.pages.as_ref().unwrap().is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
