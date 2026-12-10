//! `pdf` 的测试（macOS、Linux、BSD）：打开手写的 PDF，读出各页大小和旋转，按指定大小渲染。

use super::*;

/// 本机能否渲染 PDF：macOS 自带渲染器，其他平台要装了 poppler-utils；没有时需要渲染的测试跳过。
fn can_render() -> bool {
    cfg!(target_os = "macos")
        || std::process::Command::new("pdftoppm")
            .arg("-v")
            .output()
            .is_ok()
}

/// 把 `bytes` 写进临时目录下的 `name`，返回路径。
fn write(name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("winc-pdf-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn broken_files_report_why() {
    if !can_render() {
        return;
    }
    let path = write("broken.pdf", b"not a pdf");
    assert_eq!(
        Document::open(&path).err().as_deref(),
        Some(winc_i18n::t!("preview-pdf-invalid"))
    );
    let _ = std::fs::remove_file(&path);
    assert!(is_pdf(Path::new("报告.PDF")));
    assert!(!is_pdf(Path::new("报告.pdfx")));
}

/// 管道和超过大小上限的文件不读入，说明原因。
#[test]
fn a_pdf_over_the_size_limit_is_not_read() {
    let pipe = write("pipe.pdf", b"");
    std::fs::remove_file(&pipe).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success());
    assert_eq!(
        read(&pipe).err().as_deref(),
        Some(winc_i18n::t!("preview-pdf-not-regular-file"))
    );
    let _ = std::fs::remove_file(&pipe);

    let path = write("huge.pdf", b"");
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_len(MAX_FILE + 1).unwrap();
    assert_eq!(
        read(&path).err().as_deref(),
        Some(winc_i18n::t!("preview-pdf-too-large"))
    );
    let _ = std::fs::remove_file(&path);
}
