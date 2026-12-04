//! 普通编辑区中输入光标的滑行：普通输入、输入法组字与提交时的阻尼跟随。

use super::*;

use crate::app::Focus;
use crate::keymap::Action;
use winc_config::SmoothCaret;
use winit::event::Ime;

/// 返回文档当前的文字。
fn doc_text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

/// 打开文本文件，开启平滑光标并让编辑区持有焦点。
fn input_doc(name: &str, text: &str, style: SmoothCaret) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("EDIT.txt");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.focus = Focus::Editor;
    app.set_smooth_caret(style);
    paint(&mut app);
    (app, dir)
}

/// 将光标放到第一处 `needle` 之后（`after` 为假时之前）并绘制一帧。
fn put_caret(app: &mut App, needle: &str, after: bool) {
    let text = doc_text(app);
    let byte = text.find(needle).unwrap() + if after { needle.len() } else { 0 };
    let pos = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .byte_to_char(byte);
    app.select(pos, pos);
    // 从静止位置开始：下一次绘制直接以目标作为上一帧位置。
    app.motion.caret_motion = None;
    paint(app);
}

/// 等待 Markdown 预览解析并绘制稳定。
fn settle_preview(app: &mut App) {
    for _ in 0..4 {
        app.wait_for_markdown();
        paint(app);
    }
}

/// 输入文字并绘制一帧。
fn insert(app: &mut App, text: &str) {
    app.run(Command::Insert(text.into()));
    paint(app);
}

/// 返回本帧输入法候选框应对齐的目标。
fn ime_target(app: &App) -> Rect {
    app.ime.cursor.expect("主光标应设置输入法候选框位置")
}

/// 返回上一帧实际画出的主光标位置。
fn drawn_caret(app: &App) -> Rect {
    app.motion
        .editor_caret_last
        .expect("应记录上一帧的主光标位置")
        .1
}

/// 把输入滑行拨到已过 `elapsed` 的时刻并绘制一帧，不等待实际时间。
fn advance_input(app: &mut App, elapsed: Duration) {
    app.motion
        .editor_input_caret
        .as_mut()
        .expect("应处于输入滑行中")
        .seek(elapsed);
    paint(app);
}

#[test]
fn typing_glides_the_editor_caret_from_the_old_position() {
    let (mut app, dir) = input_doc("editor-input-typing", "甲乙\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    let before = ime_target(&app);
    insert(&mut app, "丙");
    let after = ime_target(&app);
    assert!(after.x > before.x);
    let glide = app.motion.editor_input_caret.expect("输入应开始滑行");
    assert!(glide.moving());
    assert_eq!(glide.current(), before);
    assert_eq!(drawn_caret(&app), before);
    assert_eq!(app.ime.cursor, Some(after));
    assert!(app.animating(), "输入滑行应请求下一帧");

    advance_input(&mut app, Duration::from_millis(16));
    let mid = drawn_caret(&app);
    assert!(
        mid.x > before.x + 0.5 && mid.x < after.x - 0.5,
        "{mid:?} {before:?} {after:?}"
    );
    assert_eq!(app.ime.cursor, Some(after));

    // 足够时间后吸附到目标；再空闲一帧即交回普通路径。
    advance_input(&mut app, Duration::from_secs(1));
    let glide = app.motion.editor_input_caret.expect("吸附后的状态");
    assert!(!glide.moving());
    assert!((glide.current().x - after.x).abs() < 0.01);
    assert!((glide.current().y - after.y).abs() < 0.01);
    paint(&mut app);
    assert!(app.motion.editor_input_caret.is_none());
    assert!((drawn_caret(&app).x - after.x).abs() < 0.01);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ime_preedit_glides_while_the_candidate_stays_on_target() {
    let (mut app, dir) = input_doc("editor-input-ime", "甲乙\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    let start = ime_target(&app);
    app.on_ime(Ime::Preedit("ni".into(), Some((0, 2))));
    paint(&mut app);
    let target = ime_target(&app);
    assert!(target.x > start.x);
    let glide = app.motion.editor_input_caret.expect("组字应开始滑行");
    assert!(glide.moving());
    assert_eq!(glide.target(), target);
    assert_eq!(glide.current(), start);
    assert_eq!(app.ime.cursor, Some(target));

    advance_input(&mut app, Duration::from_millis(72));
    let glide = app.motion.editor_input_caret.unwrap();
    assert!(
        glide.current().x > start.x + 0.5 && glide.current().x < target.x - 0.5,
        "{:?}",
        glide.current()
    );
    assert_eq!(glide.target(), target);
    assert_eq!(app.ime.cursor, Some(target));

    // 组字光标向左移动：从当前画面位置继续，不回到起点。
    app.on_ime(Ime::Preedit("n".into(), Some((0, 1))));
    paint(&mut app);
    let glide = app.motion.editor_input_caret.unwrap();
    assert!(
        glide.current().x > start.x + 0.5,
        "{:?} {start:?}",
        glide.current()
    );
    assert_ne!(glide.target(), target);
    assert_eq!(app.ime.cursor, Some(glide.target()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn committing_a_preedit_continues_the_editor_input_glide() {
    let (mut app, dir) = input_doc("editor-input-commit", "甲乙\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    let start = ime_target(&app);
    app.on_ime(Ime::Preedit("ni".into(), Some((0, 2))));
    paint(&mut app);
    advance_input(&mut app, Duration::from_millis(72));

    app.on_ime(Ime::Commit("你".into()));
    paint(&mut app);
    let glide = app.motion.editor_input_caret.expect("提交后继续滑行");
    assert!(glide.moving());
    // 不跳回提交前的位置，从组字中途的位置继续追提交后的光标。
    assert!(
        glide.current().x > start.x + 0.5,
        "{start:?} {:?}",
        glide.current()
    );
    let committed = ime_target(&app);
    assert_eq!(glide.target(), committed);
    assert_eq!(app.ime.cursor, Some(committed));

    advance_input(&mut app, Duration::from_secs(1));
    let glide = app.motion.editor_input_caret.unwrap();
    assert!(!glide.moving());
    assert!((glide.current().x - committed.x).abs() < 0.01);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn arrow_keys_still_use_the_editor_caret_motion() {
    let (mut app, dir) = input_doc("editor-input-arrows", "甲乙丙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    app.run(Command::MoveRight {
        word: false,
        extend: false,
    });
    paint(&mut app);
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.motion.caret_motion.is_some());
    assert!(app.animating(), "光标移动应请求下一帧");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_arrow_key_ends_the_editor_input_glide_and_uses_the_old_motion() {
    let (mut app, dir) = input_doc("editor-input-arrow-mid", "甲乙丙丁\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    insert(&mut app, "乙");
    advance_input(&mut app, Duration::from_millis(16));
    assert!(app.motion.editor_input_caret.is_some_and(|g| g.moving()));

    app.run(Command::MoveRight {
        word: false,
        extend: false,
    });
    paint(&mut app);
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.motion.caret_motion.is_some());
    // 输入结束后的第一次移动从目标直接开始，下一次恢复 120 ms 动画。
    app.run(Command::MoveRight {
        word: false,
        extend: false,
    });
    paint(&mut app);
    assert!(app.motion.caret_motion.is_some());
    assert!(app.animating(), "光标移动应请求下一帧");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn turning_the_editor_input_glide_off_lands_directly() {
    let (mut app, dir) = input_doc("editor-input-off", "甲乙\n", SmoothCaret::Off);
    put_caret(&mut app, "甲", true);
    insert(&mut app, "丙");
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.motion.caret_motion.is_none());
    assert_eq!(app.ime.cursor, Some(ime_target(&app)));
    let _ = std::fs::remove_dir_all(&dir);

    let (mut app, dir) = input_doc("editor-input-no-animations", "甲乙\n", SmoothCaret::Snappy);
    app.config.ui_animations = Some(false);
    put_caret(&mut app, "甲", true);
    insert(&mut app, "丙");
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.motion.caret_motion.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn selections_block_the_editor_input_glide() {
    let (mut app, dir) = input_doc("editor-input-selection", "甲乙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    app.run(Command::Insert("乙".into()));
    app.select(0, 2);
    paint(&mut app);
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.motion.caret_motion.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_vim_shaped_caret_does_not_start_the_editor_input_glide() {
    let (mut app, dir) = input_doc("editor-input-vim", "甲乙\n", SmoothCaret::Snappy);
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    app.focus = Focus::Editor;
    put_caret(&mut app, "甲", true);
    assert!(app.vim_caret().is_some());
    insert(&mut app, "丙");
    assert!(app.vim_caret().is_some());
    assert!(app.motion.editor_input_caret.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_styled_caret_does_not_start_the_editor_input_glide() {
    let (mut app, dir) = input_doc("editor-input-styled", "甲乙\n", SmoothCaret::Snappy);
    app.config.cursor_style = Some(winc_config::CursorStyle::Block);
    put_caret(&mut app, "甲", true);
    assert!(app.styled_caret().is_some());
    insert(&mut app, "丙");
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.styled_caret().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_fold_motion_blocks_the_editor_input_glide() {
    let dir = sample_folder("editor-input-fold");
    let path = dir.join("EDIT.rs");
    std::fs::write(&path, "fn a() {\n    x;\n}\n\ntail\n").unwrap();
    let mut app = app_with(&path, false);
    app.focus = Focus::Editor;
    app.set_smooth_caret(SmoothCaret::Snappy);
    app.select(0, 0);
    paint(&mut app);
    // 测试窗口没有显示链接，折叠动画的时钟不会启动；直接放入一段与当前文档匹配的动画。
    let doc = app.editor.active().unwrap();
    app.motion.fold_motion = Some(crate::app::FoldMotion {
        doc: doc.id,
        revision: doc.revision,
        open: doc.folds().clone(),
        rows: 1..2,
        expanding: true,
        scroll: doc.scroll_line,
        settled: doc.scroll_line,
        clock: crate::app::Clock::frozen(Duration::from_millis(160), Duration::from_millis(160)),
    });

    // 组字不改变版本号，折叠动画仍在：这一帧不建立输入滑行。
    app.on_ime(Ime::Preedit("ni".into(), Some((0, 2))));
    paint(&mut app);
    assert!(app.motion.fold_motion.is_some());
    assert!(app.motion.editor_input_caret.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_documents_or_tabs_clears_the_editor_input_glide() {
    let (mut app, dir) = input_doc("editor-input-switch", "甲乙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    insert(&mut app, "丙");
    assert!(app.motion.editor_input_caret.is_some_and(|g| g.moving()));

    let other = dir.join("OTHER.txt");
    std::fs::write(&other, "丙丁\n").unwrap();
    app.open_path(&other);
    paint(&mut app);
    assert!(app.motion.editor_input_caret.is_none());
    let id = app.editor.active().unwrap().id;
    assert_eq!(app.motion.editor_caret_last.map(|(doc, _)| doc), Some(id));
    assert_eq!(
        app.motion.editor_input_revision.map(|(doc, _)| doc),
        Some(id)
    );

    // 换标签：旧标签的输入状态不残留。
    let first = dir.join("EDIT.txt");
    app.open_path(&first);
    put_caret(&mut app, "甲", true);
    insert(&mut app, "丁");
    assert!(app.motion.editor_input_caret.is_some_and(|g| g.moving()));
    let other_index = app
        .editor
        .documents
        .iter()
        .position(|doc| doc.path.as_deref() == Some(&*other))
        .unwrap();
    app.activate_tab(other_index);
    paint(&mut app);
    assert!(app.motion.editor_input_caret.is_none());
    assert_eq!(
        app.motion.editor_caret_last.map(|(doc, _)| doc),
        Some(app.editor.active().unwrap().id)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_editor_input_glide_survives_the_split_preview() {
    let dir = sample_folder("editor-input-split-preview");
    let path = dir.join("NOTE.md");
    std::fs::write(&path, "甲乙\n").unwrap();
    let mut app = app_with(&path, false);
    app.focus = Focus::Editor;
    app.set_smooth_caret(SmoothCaret::Gliding);
    app.set_preview_mode(winc_editor::PreviewMode::Split);
    // 等预览真正排版并绘制出来，否则提前 return 的分支不会覆盖分栏路径。
    settle_preview(&mut app);
    put_caret(&mut app, "甲", true);
    insert(&mut app, "丙");
    assert!(
        app.motion.editor_input_caret.is_some_and(|g| g.moving()),
        "分栏预览绘制不能清掉编辑区的输入滑行"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_to_preview_mode_clears_the_editor_input_glide() {
    let dir = sample_folder("editor-input-mode");
    let path = dir.join("NOTE.md");
    std::fs::write(&path, "甲乙\n").unwrap();
    let mut app = app_with(&path, false);
    app.focus = Focus::Editor;
    app.set_smooth_caret(SmoothCaret::Gliding);
    paint(&mut app);
    put_caret(&mut app, "甲", true);
    insert(&mut app, "丙");
    assert!(app.motion.editor_input_caret.is_some_and(|g| g.moving()));

    // 只看预览会盖住编辑区；切回源代码时不能从旧画面位置继续滑。
    app.set_preview_mode(winc_editor::PreviewMode::Preview);
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.motion.editor_caret_last.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changing_the_smooth_caret_setting_clears_the_editor_input_glide() {
    let (mut app, dir) = input_doc("editor-input-setting", "甲乙\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    insert(&mut app, "丙");
    assert!(app.motion.editor_input_caret.is_some_and(|g| g.moving()));

    app.set_smooth_caret(SmoothCaret::Off);
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.motion.editor_caret_last.is_none());
    // 版本缓存由 area 每帧维护，切换设置不清空。
    assert!(app.motion.editor_input_revision.is_some());
    paint(&mut app);
    assert!(app.motion.editor_input_caret.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hiding_the_caret_clears_the_editor_input_glide() {
    let (mut app, dir) = input_doc("editor-input-hidden", "甲乙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    insert(&mut app, "丙");
    assert!(app.motion.editor_input_caret.is_some_and(|g| g.moving()));

    app.focus = Focus::Terminal;
    paint(&mut app);
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.motion.editor_caret_last.is_none());
    assert!(app.motion.editor_input_revision.is_some());

    // 恢复焦点后的第一帧不把仅因隐藏而未画的帧当成输入。
    app.focus = Focus::Editor;
    paint(&mut app);
    assert!(app.motion.editor_input_caret.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn input_without_a_previous_caret_lands_directly() {
    let (mut app, dir) = input_doc("editor-input-first", "甲乙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    app.motion.editor_caret_last = None;
    insert(&mut app, "丙");
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.motion.caret_motion.is_none());
    let target = ime_target(&app);
    assert_eq!(drawn_caret(&app), target);
    assert_eq!(app.ime.cursor, Some(target));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_far_input_target_does_not_use_the_old_motion() {
    let (mut app, dir) = input_doc("editor-input-far", "甲乙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    let target = ime_target(&app);
    let doc = app.editor.active().unwrap().id;
    app.motion.editor_caret_last =
        Some((doc, Rect::new(target.x, target.y + 700.0, 2.0, target.h)));
    insert(&mut app, "丙");
    assert!(app.motion.editor_input_caret.is_none());
    assert!(app.motion.caret_motion.is_none());
    assert_eq!(app.ime.cursor, Some(ime_target(&app)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pause_after_settling_does_not_jump_on_the_next_input() {
    let (mut app, dir) = input_doc("editor-input-pause", "甲乙\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    insert(&mut app, "丙");
    advance_input(&mut app, Duration::from_secs(1));
    assert!(!app.motion.editor_input_caret.unwrap().moving());
    let settled = drawn_caret(&app);

    // 停顿后再次输入：第一帧保持吸附后的位置，不能把空闲时间算进下一次输入。
    insert(&mut app, "丁");
    assert!(app.motion.editor_input_caret.is_some_and(|g| g.moving()));
    assert_eq!(drawn_caret(&app), settled);
    advance_input(&mut app, Duration::from_millis(16));
    let moved = drawn_caret(&app);
    assert!(moved.x > settled.x, "{moved:?} {settled:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_background_pane_does_not_clear_the_editor_input_glide() {
    let (mut app, dir) = input_doc("editor-input-panes", "甲乙\n", SmoothCaret::Snappy);
    app.run_action(Action::SplitRight);
    paint(&mut app);
    app.focus = Focus::Editor;
    put_caret(&mut app, "甲", true);
    insert(&mut app, "乙");
    assert!(app.motion.editor_input_caret.is_some_and(|g| g.moving()));
    let revision = app.motion.editor_input_revision;

    app.motion
        .editor_input_caret
        .as_mut()
        .unwrap()
        .seek(Duration::from_millis(30));
    paint(&mut app);
    assert!(
        app.motion.editor_input_caret.is_some_and(|g| g.moving()),
        "后台窗格清掉了前台的输入滑行"
    );
    assert_eq!(app.motion.editor_input_revision, revision);
    let _ = std::fs::remove_dir_all(&dir);
}
