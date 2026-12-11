//! Markdown 可编辑预览「锁定编辑」的测试：状态栏右下角的只读开关在只看预览时显示为锁，点击直接
//! 锁定或解锁；锁定后不放光标、不能改文字，解锁后恢复；离开预览自动解锁。
//!
//! 按钮的出现位置、图标与悬停提示属于外观，由拉取请求里的前后截图说明，这里只测行为。

use super::*;
use crate::app::StatusItem;
use winc_editor::{Command, PreviewMode};

/// 返回正文某个块中间靠左的一点（窗口坐标），用于在预览上点击。
fn text_point(app: &App, block: usize) -> (f32, f32) {
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let area = app.preview.markdown.area;
    let top = area.y - app.preview.markdown.scroll() + laid.pad + laid.tops[block];
    let height = laid.blocks[block].block.height;
    (laid.left + 30.0, top + height / 2.0)
}

/// 返回状态栏右下角只读开关的位置；没有显示时返回 `None`。
fn lock_switch(app: &App) -> Option<cpui_render::Rect> {
    app.hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::ReadOnly)
        .map(|(rect, _)| *rect)
}

#[test]
fn clicking_the_lock_switch_stops_live_editing() {
    let (mut app, dir) = live_doc("md-lock-click", "甲\n\n乙\n\n丙\n");
    // 默认未锁定，预览可以直接编辑。
    assert!(!app.editor.active().unwrap().is_locked());
    assert!(app.markdown_live());

    let switch = lock_switch(&app).expect("只看预览时状态栏右下角应显示锁");
    let (cx, cy) = (switch.x + switch.w / 2.0, switch.y + switch.h / 2.0);
    app.on_mouse_move(cx, cy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);

    assert!(app.editor.active().unwrap().is_locked(), "点击后应锁定");
    assert!(!app.markdown_live(), "锁定后预览不再可以直接编辑");
    assert!(!app.live_caret_shown(), "锁定后不显示光标、退出编辑状态");
    // 点击直接切换，不弹出只读菜单。
    assert!(
        app.overlays.menu_button.is_none(),
        "预览模式下点击锁不弹菜单"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clicking_a_locked_preview_does_not_place_a_caret() {
    let (mut app, dir) = live_doc("md-lock-caret", "甲\n\n乙\n\n丙\n");
    app.toggle_markdown_lock();
    let (x, y) = text_point(&app, 0);
    let before = {
        let doc = app.editor.active().unwrap();
        (doc.selection.anchor, doc.selection.head)
    };

    app.click_markdown(x, y);

    assert!(!app.live_caret_shown(), "锁定时点击正文不放光标");
    let after = {
        let doc = app.editor.active().unwrap();
        (doc.selection.anchor, doc.selection.head)
    };
    assert_eq!(after, before, "锁定时点击正文不移动文档光标");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_locked_document_rejects_edits() {
    let (mut app, dir) = live_doc("md-lock-edit", "甲\n\n乙\n\n丙\n");
    app.toggle_markdown_lock();
    app.status.message = None;
    let before = doc_text(&app);

    app.run(Command::Insert("x".to_owned()));

    assert_eq!(doc_text(&app), before, "锁定时输入的文字不写入文档");
    assert!(
        app.status.message.is_some(),
        "锁定时在状态栏说明只读，不执行命令"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unlocking_restores_live_editing() {
    let (mut app, dir) = live_doc("md-lock-unlock", "甲\n\n乙\n\n丙\n");
    app.toggle_markdown_lock();
    assert!(!app.markdown_live());

    app.toggle_markdown_lock();
    assert!(!app.editor.active().unwrap().is_locked(), "再次点击应解锁");
    assert!(app.markdown_live(), "解锁后恢复可编辑预览");

    let (x, y) = text_point(&app, 0);
    app.click_markdown(x, y);
    assert!(app.live_caret_shown(), "解锁后点击正文放光标");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn leaving_the_preview_unlocks_the_document() {
    let (mut app, dir) = live_doc("md-lock-leave", "甲\n\n乙\n\n丙\n");
    app.toggle_markdown_lock();
    assert!(app.editor.active().unwrap().is_locked());

    for mode in [PreviewMode::Source, PreviewMode::Split] {
        app.set_preview_mode(mode);
        settle(&mut app);
        assert!(
            !app.editor.active().unwrap().is_locked(),
            "离开只看预览（{mode:?}）后自动解锁"
        );
        // 回到预览时可以照常编辑。
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        assert!(app.markdown_live(), "回到预览后恢复可编辑");
        app.toggle_markdown_lock();
        assert!(app.editor.active().unwrap().is_locked());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn leaving_the_preview_keeps_locks_set_elsewhere() {
    let (mut app, dir) = live_doc("md-lock-elsewhere", "甲\n\n乙\n\n丙\n");
    // 状态栏菜单等处加的锁不是在预览里锁的，离开预览时不动。
    app.set_read_only(app.editor.active().unwrap().id, true);
    assert!(app.editor.active().unwrap().is_locked());

    app.set_preview_mode(PreviewMode::Source);
    settle(&mut app);
    assert!(
        app.editor.active().unwrap().is_locked(),
        "别处加的锁不随离开预览解除"
    );

    // 在预览里锁住之后用户又自己改过只读状态：同样不再替用户解开。
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    app.set_read_only(app.editor.active().unwrap().id, false);
    app.set_read_only(app.editor.active().unwrap().id, true);
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    assert!(
        app.editor.active().unwrap().is_locked(),
        "用户自己重新锁上的文档不自动解锁"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
