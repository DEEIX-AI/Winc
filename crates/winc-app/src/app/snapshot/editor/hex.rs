//! 十六进制视图的测试：从二进制文件的占位页进入，点选、拖选、键盘移动、就地编辑、撤销重做、
//! 复制剪切、保存、只读约束、转到偏移，文件变化后重新读取，以及从编码菜单切回文本。

use winc_keymap::Action;

use super::*;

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

fn wait_for_hex(app: &mut App) {
    for _ in 0..100 {
        app.poll_loads();
        if app.editor.active().is_some_and(|d| d.hex.is_some()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("hex view did not load");
}

fn type_char(app: &mut App, text: Option<&str>, character: char) {
    use crate::app::input::keyboard::EditorKey;
    use winit::keyboard::Key;

    let key = Key::Character(character.to_string().into());
    app.on_key_editor(
        &EditorKey {
            key: &key,
            text,
            repeat: false,
        },
        false,
    );
}

#[test]
fn typing_the_same_digit_still_advances_the_nibble() {
    let dir = sample_folder("hex-edit-same-digit");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    type_char(&mut app, Some("0"), '0');
    type_char(&mut app, Some("1"), '1');
    let view = app.editor.active().unwrap().hex.as_ref().unwrap();
    assert_eq!(view.bytes(0, 4), b"\x01\x00\x02\x03");
    assert_eq!(
        (view.head, view.nibble),
        (1, winc_editor::hex::Nibble::High)
    );
    assert!(!app.editor.active().unwrap().is_dirty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn typed_character_keys_edit_hex_bytes() {
    let dir = sample_folder("hex-edit-typed-keys");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    type_char(&mut app, Some("A"), 'A');
    type_char(&mut app, Some("B"), 'B');
    type_char(&mut app, None, 'C');
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"\xAB\xC0\x02\x03"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nibble_cursor_moves_and_edits_single_digits() {
    use winc_editor::hex::Nibble;
    use winit::keyboard::NamedKey;

    let dir = sample_folder("hex-edit-nibble");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.press_editor_key(NamedKey::ArrowRight);
    assert_eq!(
        app.editor.active().unwrap().hex.as_ref().unwrap().nibble,
        Nibble::Low
    );
    type_char(&mut app, Some("F"), 'F');
    let view = app.editor.active().unwrap().hex.as_ref().unwrap();
    assert_eq!(view.bytes(0, 4), b"\x0F\x00\x02\x03");
    assert_eq!((view.head, view.nibble), (1, Nibble::High));

    app.press_editor_key(NamedKey::ArrowLeft);
    type_char(&mut app, Some("A"), 'A');
    let view = app.editor.active().unwrap().hex.as_ref().unwrap();
    assert_eq!(view.bytes(0, 4), b"\x0A\x00\x02\x03");
    assert_eq!((view.head, view.nibble), (1, Nibble::High));

    app.press_editor_key(NamedKey::Backspace);
    let view = app.editor.active().unwrap().hex.as_ref().unwrap();
    assert_eq!(view.bytes(0, 4), b"\x00\x00\x02\x03");
    assert_eq!((view.head, view.nibble), (0, Nibble::Low));

    app.press_editor_key(NamedKey::Delete);
    let view = app.editor.active().unwrap().hex.as_ref().unwrap();
    assert_eq!((view.head, view.nibble), (1, Nibble::High));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn typing_hex_bytes_edits_and_saves() {
    let dir = sample_folder("hex-edit-typing");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.on_ime(winit::event::Ime::Commit("A".into()));
    app.on_ime(winit::event::Ime::Commit("B".into()));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.hex.as_ref().unwrap().bytes(0, 4), b"\xAB\x00\x02\x03");
    assert!(doc.is_dirty());
    assert_eq!(
        std::fs::read(dir.join("data.bin")).unwrap(),
        b"\x01\x00\x02\x03"
    );

    app.save_active();
    app.wait_for_saves();
    assert_eq!(
        std::fs::read(dir.join("data.bin")).unwrap(),
        b"\xAB\x00\x02\x03"
    );
    assert!(!app.editor.active().unwrap().is_dirty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hex_edits_undo_and_redo_via_actions() {
    let dir = sample_folder("hex-edit-undo");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.on_ime(winit::event::Ime::Commit("F".into()));
    app.on_ime(winit::event::Ime::Commit("F".into()));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"\xFF\x00\x02\x03"
    );
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"\xF1\x00\x02\x03"
    );
    assert!(app.editor.active().unwrap().is_dirty());
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"\x01\x00\x02\x03"
    );
    assert!(!app.editor.active().unwrap().is_dirty());
    assert!(app.run_action(Action::Redo));
    assert!(app.run_action(Action::Redo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"\xFF\x00\x02\x03"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ascii_column_typing_and_clearing_edit_bytes() {
    use winit::keyboard::NamedKey;

    let dir = sample_folder("hex-edit-ascii");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.press_editor_key(NamedKey::Tab);
    app.on_ime(winit::event::Ime::Commit("X".into()));
    app.on_ime(winit::event::Ime::Commit("Y".into()));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"XY\x02\x03"
    );
    app.press_editor_key(NamedKey::Backspace);
    assert_eq!(app.editor.active().unwrap().hex.as_ref().unwrap().head, 1);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"X\x00\x02\x03"
    );
    app.press_editor_key(NamedKey::Backspace);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"\x00\x00\x02\x03"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn selection_overwrite_and_cut_edit_bytes() {
    let dir = sample_folder("hex-edit-selection");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    assert!(app.run_action(Action::SelectAll));
    app.on_ime(winit::event::Ime::Commit("4142".into()));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"AB\x02\x03"
    );
    assert!(app.run_action(Action::SelectAll));
    app.copy(true);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"\x00\x00\x00\x00"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn readonly_hex_file_rejects_edits() {
    use std::os::unix::fs::PermissionsExt;

    let dir = sample_folder("hex-edit-readonly");
    let path = dir.join("data.bin");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    let mut app = app_with(&path, false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.on_ime(winit::event::Ime::Commit("A".into()));
    assert_eq!(std::fs::read(&path).unwrap(), b"\x01\x00\x02\x03");
    assert!(!app.editor.active().unwrap().is_dirty());
    assert_eq!(
        app.status.message.as_deref(),
        Some(winc_i18n::t!("editor-readonly-hex"))
    );
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn disk_conflict_keeps_hex_view_when_taking_disk_version() {
    let dir = sample_folder("hex-edit-conflict");
    let path = dir.join("data.bin");
    let mut app = app_with(&path, false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.on_ime(winit::event::Ime::Commit("A".into()));
    assert!(app.editor.active().unwrap().is_dirty());
    std::fs::write(&path, b"\x99\x88\x77\x66").unwrap();
    let doc = app.editor.active_mut().unwrap();
    assert!(doc.check_overwrite());
    let take = doc.begin_take_disk_version().unwrap();
    assert_eq!(
        doc.finish_take_disk_version(take.read()).unwrap(),
        Some(false)
    );
    let doc = app.editor.active().unwrap();
    assert!(doc.hex.is_some());
    assert!(!doc.is_dirty());
    assert_eq!(doc.hex.as_ref().unwrap().bytes(0, 4), b"\x99\x88\x77\x66");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_as_rejected_for_hex_documents() {
    let dir = sample_folder("hex-edit-save-as");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.on_ime(winit::event::Ime::Commit("A".into()));
    let target = dir.join("copy.bin");
    let doc = app.editor.active_mut().unwrap();
    let error = doc.save_as(target.clone()).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Other);
    assert!(!target.exists());
    assert_eq!(
        std::fs::read(dir.join("data.bin")).unwrap(),
        b"\x01\x00\x02\x03"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clearing_huge_selection_is_refused() {
    let dir = sample_folder("hex-edit-huge");
    let path = dir.join("data.bin");
    let size = winc_editor::hex::COPY_LIMIT + 1;
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(size).unwrap();
    let mut app = app_with(&path, false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    assert!(app.run_action(Action::SelectAll));
    app.press_editor_key(winit::keyboard::NamedKey::Backspace);
    assert!(!app.editor.active().unwrap().is_dirty());
    assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cut_from_background_copy_clears_the_origin_document() {
    let dir = sample_folder("hex-edit-cut-async");
    let path = dir.join("data.bin");
    let mut app = app_with(&path, false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.hex_copy.issued += 1;
    let ticket = app.hex_copy.issued;
    *app.hex_copy.done.lock().unwrap() = Some((ticket, false, Ok(vec![1, 0, 2, 3])));
    app.hex_copy.cut = Some((Some(id), 0..2));
    app.poll_hex_copy();

    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"\x00\x00\x02\x03"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn editing_during_background_save_stays_dirty() {
    let dir = sample_folder("hex-edit-concurrent");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.on_ime(winit::event::Ime::Commit("A".into()));
    app.on_ime(winit::event::Ime::Commit("B".into()));
    app.save_active();
    // 保存还在后台进行时又编辑了下一个字节。
    app.on_ime(winit::event::Ime::Commit("C".into()));
    app.wait_for_saves();
    let doc = app.editor.active().unwrap();
    assert!(doc.is_dirty());
    let view = doc.hex.as_ref().unwrap();
    assert_eq!(view.bytes(0, 4), b"\xAB\xC0\x02\x03");
    assert_eq!(
        std::fs::read(dir.join("data.bin")).unwrap(),
        b"\xAB\x00\x02\x03"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ime_digits_are_one_undo_step() {
    let dir = sample_folder("hex-edit-ime-undo");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.on_ime(winit::event::Ime::Commit("AB".into()));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 1),
        b"\xAB"
    );
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"\x01\x00\x02\x03"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_from_dirty_hex_to_text_keeps_the_edits() {
    let dir = sample_folder("hex-edit-switch-text");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.on_ime(winit::event::Ime::Commit("A".into()));
    assert!(app.editor.active().unwrap().is_dirty());
    app.show_hex_as_text(winc_editor::Encoding::Utf8);
    let doc = app.editor.active().unwrap();
    assert!(doc.hex.is_some());
    assert!(doc.is_dirty());
    assert_eq!(doc.hex.as_ref().unwrap().bytes(0, 1), b"\xA1");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn local_cut_does_not_clear_bytes_on_a_later_background_copy() {
    let dir = sample_folder("hex-edit-cut-stale");
    let mut app = app_with(&dir.join("data.bin"), false);
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.run_action(Action::SelectAll);
    app.copy(true);
    app.run_action(Action::SelectAll);
    app.on_ime(winit::event::Ime::Commit("4142".into()));

    app.hex_copy.issued += 1;
    let ticket = app.hex_copy.issued;
    *app.hex_copy.done.lock().unwrap() = Some((ticket, false, Ok(vec![1, 0, 2, 3])));
    app.poll_hex_copy();
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .hex
            .as_ref()
            .unwrap()
            .bytes(0, 4),
        b"AB\x00\x00"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vim_mode_keeps_hex_undo() {
    let dir = sample_folder("hex-edit-vim");
    let mut app = app_with(&dir.join("data.bin"), false);
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    let id = app.editor.active().unwrap().id;
    app.show_hex_now(id);
    wait_for_hex(&mut app);

    app.on_ime(winit::event::Ime::Commit("A".into()));
    assert!(app.editor.active().unwrap().is_dirty());
    assert!(app.run_action(Action::Undo));
    assert!(!app.editor.active().unwrap().is_dirty());
    let _ = std::fs::remove_dir_all(&dir);
}
