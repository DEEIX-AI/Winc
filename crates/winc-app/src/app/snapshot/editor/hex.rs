//! 十六进制视图的测试：从二进制文件的占位页进入，点选、拖选、键盘移动、复制、转到偏移，文件
//! 变化后重新读取，以及从编码菜单切回文本。

use super::*;
use crate::app::PlaceholderAction;
use crate::app::input::context_menu::MenuCommand;
use winc_editor::Encoding;
use winc_editor::encoding::CHOICES;

/// 有未保存修改的文档切到十六进制之前要确认：没有窗口（测试中）时只在状态栏说明，修改留着。
#[test]
fn a_dirty_document_is_not_switched_to_hex_silently() {
    let dir = sample_folder("hex-dirty");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.run(winc_editor::Command::Insert("x".into()));
    app.show_hex();
    let doc = app.editor.active().unwrap();
    assert!(doc.hex.is_none() && doc.is_dirty());
    assert_eq!(
        app.status.message.as_deref(),
        Some(winc_i18n::t!("workspace-reopen-dirty"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 大文件的十六进制视图可按菜单中任一字符编码切回文本。
#[test]
fn a_large_hex_file_returns_to_text_in_any_character_encoding() {
    let dir = sample_folder("hex-large");
    let path = dir.join("big.bin");
    std::fs::write(&path, vec![0u8; winc_editor::LARGE_FILE as usize + 1]).unwrap();
    let mut app = app_with(&path, false);
    app.run_placeholder_action(PlaceholderAction::ShowHex);
    app.editor.load_active();
    paint(&mut app);
    app.open_status_menu(crate::app::status::status_bar::StatusItem::Encoding);
    for (command, enabled) in menu_commands(&app) {
        if let MenuCommand::ReopenEncoding(i) = command {
            assert_eq!(
                enabled,
                !matches!(CHOICES[i].0, Encoding::UnicodeEscapes { .. }),
                "{i}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
