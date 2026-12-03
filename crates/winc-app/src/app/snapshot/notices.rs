//! 右上角提示栈的测试：多条提示上下排列、关闭按钮、指针停留时推迟到期、正在进行的事情的提示。

use super::*;
use crate::app::{NoticeAction, NoticeKey, NoticeKind, StatusItem};
use crate::keymap::Action;

/// 正在进行的事情的提示只有「取消」，没有关闭按钮；不随其他提示到期，由来源撤下。
#[test]
fn busy_notices_stay_until_their_source_ends() {
    let dir = sample_folder("notice-busy");
    let mut app = app_with(&dir.join("short.rs"), false);
    let key = NoticeKey::Connect;
    app.pin_notice(key, "正在连接 devbox…", NoticeAction::CancelConnect);
    app.notify(NoticeKind::Info, "已复制路径");
    paint(&mut app);
    let busy = app.hits.notices.iter().find(|hit| hit.close.is_none());
    assert!(busy.is_some_and(|hit| hit.button.is_some()));

    app.notice_tick(Instant::now() + Duration::from_secs(60));
    assert_eq!(app.notices.text(), Some("正在连接 devbox…"));
    app.dismiss_notice(key);
    assert!(app.notices.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 错过的出错在状态栏留下提醒；点击提醒在面板中列出最近的提示并清除提醒；选中带按钮的提示
/// 执行按钮，没有按钮的复制消息。
#[test]
fn missed_notices_lead_to_the_recent_list() {
    let dir = sample_folder("notice-history");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.notify(NoticeKind::Info, "已复制路径");
    let output = NoticeAction::ShowOutput("error: expected `;`".into());
    app.notify_with(NoticeKind::Error, "无法格式化「short.rs」", output);
    app.notice_tick(Instant::now() + Duration::from_secs(60));
    assert_eq!(app.notices.missed(), Some(NoticeKind::Error));
    paint(&mut app);
    let hit = app
        .hits
        .status
        .iter()
        .find(|(_, i)| *i == StatusItem::Notices);
    let pill = hit.map(|(rect, _)| *rect).expect("状态栏上有提醒");
    super::click(&mut app, (pill.x + pill.w / 2.0, pill.y + pill.h / 2.0));
    assert!(app.overlays.picker.open && app.overlays.picker.notices);
    assert_eq!(app.notices.missed(), None);
    assert_eq!(app.overlays.picker.hits, [0, 1]);
    paint(&mut app);

    // 按消息筛选；没有按钮的一条复制消息。
    app.overlays.picker.input.set_text("复制");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits, [1]);
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(app.clipboard.copied.as_deref(), Some("已复制路径"));

    // 命令打开同一个列表；带按钮的一条执行按钮。
    app.run_action(Action::RecentNotices);
    assert!(app.overlays.picker.notices);
    app.picker_accept();
    assert!(app.editor.active().is_some_and(|doc| doc.title.is_some()));
    let _ = std::fs::remove_dir_all(&dir);
}
