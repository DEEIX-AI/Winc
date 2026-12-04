//! Markdown 预览中输入光标的滑行：普通输入、输入法组字和提交时的阻尼跟随。

use super::*;

use crate::app::Focus;
use crate::app::animation::CaretTarget;
use crate::app::preview::markdown::laid::preedit_point;
use crate::keymap::Action;
use winc_config::SmoothCaret;
use winit::event::Ime;

/// 打开只能预览的文档，开启平滑光标并进入实时编辑。
fn input_doc(name: &str, text: &str, style: SmoothCaret) -> (App, PathBuf) {
    let (mut app, dir) = live_doc(name, text);
    app.set_smooth_caret(style);
    app.focus = Focus::Editor;
    app.start_live_editing();
    (app, dir)
}

/// 返回预览光标的目标矩形（窗口坐标），与绘制时使用的矩形相同。
fn preview_target(app: &App) -> Rect {
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let source = app.live_caret_source().unwrap();
    let preedit = app.preedit_at(Focus::Editor);
    let point = app
        .preedit_cursor(preedit)
        .and_then(|at| {
            preedit_point(
                laid,
                source,
                preedit[..at].chars().count(),
                preedit.chars().count(),
            )
        })
        .or_else(|| laid.caret_point(source))
        .unwrap();
    Rect::new(
        laid.left + point.0,
        app.preview.markdown.area.y - app.preview.markdown.scroll() + point.1,
        2.0,
        point.2,
    )
}

/// 输入一个字并绘制一帧。
fn insert(app: &mut App, text: &str) {
    app.run(Command::Insert(text.into()));
    paint(app);
}

/// 把输入滑行拨到已过 `elapsed` 的时刻并绘制一帧，不等待实际时间。
fn advance_input(app: &mut App, elapsed: Duration) {
    app.motion
        .preview_input_caret
        .as_mut()
        .expect("应处于输入滑行中")
        .seek(elapsed);
    paint(app);
}

#[test]
fn typing_glides_the_preview_caret_from_the_old_position() {
    let (mut app, dir) = input_doc("md-input-typing", "甲乙\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    let before = preview_target(&app);
    insert(&mut app, "丙");
    let after = preview_target(&app);
    assert!(after.x > before.x);
    let glide = app.motion.preview_input_caret.expect("输入应开始滑行");
    assert!(glide.moving());
    assert!(app.animating(), "输入滑行应请求下一帧");
    // 第一次推进 dt=0：这一帧仍画在原来的位置。
    assert_eq!(glide.current(), before);
    // 输入法候选框对齐真实目标，不随滑行中的竖线移动。
    assert_eq!(app.ime.cursor, Some(after));

    advance_input(&mut app, Duration::from_millis(16));
    let mid = app.motion.preview_input_caret.unwrap().current();
    assert!(
        mid.x > before.x + 0.5 && mid.x < after.x - 0.5,
        "{mid:?} {before:?} {after:?}"
    );
    assert_eq!(app.ime.cursor, Some(after));

    // 足够时间后吸附到目标，不再移动。
    advance_input(&mut app, Duration::from_secs(1));
    let glide = app.motion.preview_input_caret.expect("吸附后的状态");
    assert!(!glide.moving());
    assert!((glide.current().x - after.x).abs() < 0.01);
    assert!((glide.current().y - after.y).abs() < 0.01);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn input_without_a_previous_caret_lands_directly() {
    let (mut app, dir) = input_doc("md-input-first", "甲乙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    // 模拟上一帧位置已清理、但版本号仍是上一帧：第一次输入不能落回旧的 120ms 动画，也不能
    // 从目标滑到目标。
    let doc = app.editor.active().unwrap();
    app.motion.preview_caret_last = None;
    app.motion.preview_input_revision = Some((doc.id, doc.revision.saturating_sub(1)));
    insert(&mut app, "丙");
    assert!(app.motion.preview_input_caret.is_none());
    assert!(app.motion.caret_motion.is_none());
    assert_eq!(app.ime.cursor, Some(preview_target(&app)));
    assert_eq!(app.motion.preview_caret_last, Some(preview_target(&app)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_far_input_target_does_not_use_the_old_motion() {
    let (mut app, dir) = input_doc("md-input-far-view", "甲乙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    let target = preview_target(&app);
    let doc = app.editor.active().unwrap();
    app.motion.preview_caret_last = Some(Rect::new(target.x, target.y + 700.0, 2.0, target.h));
    app.motion.preview_input_revision = Some((doc.id, doc.revision.saturating_sub(1)));
    insert(&mut app, "丙");
    assert!(app.motion.preview_input_caret.is_none());
    assert!(app.motion.caret_motion.is_none());
    assert_eq!(app.ime.cursor, Some(preview_target(&app)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn continuous_typing_keeps_the_input_glide_running() {
    let (mut app, dir) = input_doc("md-input-continuous", "甲乙\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    let start = preview_target(&app);
    insert(&mut app, "丙");
    advance_input(&mut app, Duration::from_millis(16));
    let mid = app.motion.preview_input_caret.unwrap().current();
    assert!(mid.x > start.x + 0.5, "{mid:?}");

    // 再一次输入把目标推远：从画面上的位置继续，不回到起点重新计时。
    insert(&mut app, "丁");
    let glide = app.motion.preview_input_caret.unwrap();
    assert!(glide.moving());
    let target = preview_target(&app);
    assert!(
        glide.current().x > mid.x - 2.0 && glide.current().x < target.x,
        "{mid:?} {:?} {target:?}",
        glide.current()
    );
    assert_eq!(glide.target(), target);
    assert!(target.x > mid.x);

    advance_input(&mut app, Duration::from_millis(24));
    let later = app.motion.preview_input_caret.unwrap().current();
    assert!(later.x > mid.x && later.x < target.x, "{later:?} {mid:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ime_preedit_glides_while_the_candidate_stays_on_target() {
    let (mut app, dir) = input_doc("md-input-ime", "甲乙\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    let start = preview_target(&app);
    app.on_ime(Ime::Preedit("ni".into(), Some((0, 2))));
    paint(&mut app);
    let target = preview_target(&app);
    assert!(target.x > start.x);
    let glide = app.motion.preview_input_caret.expect("组字应开始滑行");
    assert!(glide.moving());
    assert_eq!(glide.target(), target);
    assert_eq!(glide.current(), start);
    assert_eq!(app.ime.cursor, Some(target));

    advance_input(&mut app, Duration::from_millis(72));
    let glide = app.motion.preview_input_caret.unwrap();
    assert!(
        glide.current().x > start.x + 0.5 && glide.current().x < target.x - 0.5,
        "{:?}",
        glide.current()
    );
    assert_eq!(glide.target(), target);
    // 候选窗位置始终是目标，而不是滑行中的竖线。
    assert_eq!(app.ime.cursor, Some(target));

    // 组字光标移动：从当前画面位置继续。
    app.on_ime(Ime::Preedit("n".into(), Some((0, 1))));
    paint(&mut app);
    let glide = app.motion.preview_input_caret.unwrap();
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
fn committing_a_preedit_continues_the_input_glide() {
    let (mut app, dir) = input_doc("md-input-commit", "甲乙\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    let start = preview_target(&app);
    app.on_ime(Ime::Preedit("ni".into(), Some((0, 2))));
    paint(&mut app);
    advance_input(&mut app, Duration::from_millis(72));

    app.on_ime(Ime::Commit("你".into()));
    paint(&mut app);
    let glide = app.motion.preview_input_caret.expect("提交后继续滑行");
    assert!(glide.moving());
    // 不跳回提交前的位置，从组字中途的位置继续追提交后的光标。
    assert!(
        glide.current().x > start.x + 0.5,
        "{start:?} {:?}",
        glide.current()
    );
    let committed = preview_target(&app);
    assert_eq!(glide.target(), committed);
    assert_eq!(app.ime.cursor, Some(committed));

    advance_input(&mut app, Duration::from_secs(1));
    let glide = app.motion.preview_input_caret.unwrap();
    assert!(!glide.moving());
    assert!((glide.current().x - committed.x).abs() < 0.01);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn arrow_keys_still_use_the_caret_motion() {
    let (mut app, dir) = input_doc("md-input-arrows", "甲乙丙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    assert!(app.motion.preview_input_caret.is_none());

    app.run(Command::MoveRight {
        word: false,
        extend: false,
    });
    paint(&mut app);
    assert!(app.motion.preview_input_caret.is_none());
    assert!(app.motion.caret_motion.is_some());
    assert!(app.animating(), "光标移动应请求下一帧");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn turning_the_input_glide_off_lands_directly() {
    // 关闭平滑光标。
    let (mut app, dir) = input_doc("md-input-off", "甲乙\n", SmoothCaret::Off);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    insert(&mut app, "丙");
    assert!(app.motion.preview_input_caret.is_none());
    assert_eq!(app.ime.cursor, Some(preview_target(&app)));
    let _ = std::fs::remove_dir_all(&dir);

    // 关闭动态效果。
    let (mut app, dir) = input_doc("md-input-no-animations", "甲乙\n", SmoothCaret::Snappy);
    app.config.ui_animations = Some(false);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    insert(&mut app, "丙");
    assert!(app.motion.preview_input_caret.is_none());
    assert_eq!(app.ime.cursor, Some(preview_target(&app)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn selections_block_the_input_glide() {
    let (mut app, dir) = input_doc("md-input-selection", "甲乙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    paint(&mut app);

    // 文档中有选区时输入（替换选区），这一帧不建立输入滑行。
    app.run(Command::Insert("乙".into()));
    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(0, 2);
    paint(&mut app);
    assert!(app.motion.preview_input_caret.is_none());

    // 预览中有选区。
    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(1);
    app.run(Command::Insert("丙".into()));
    app.preview.markdown.selection = Some((0, 1));
    paint(&mut app);
    assert!(app.motion.preview_input_caret.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_vim_shaped_caret_does_not_start_the_input_glide() {
    let (mut app, dir) = input_doc("md-input-vim", "甲乙\n", SmoothCaret::Snappy);
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    app.focus = Focus::Editor;
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    assert!(app.vim_caret().is_some());
    insert(&mut app, "丙");
    assert!(app.vim_caret().is_some());
    assert!(app.motion.preview_input_caret.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn over_composing_in_a_code_block_does_not_start_the_input_glide() {
    let (mut app, dir) = input_doc("md-input-over", "```\ncode\n```\n", SmoothCaret::Snappy);
    put_caret(&mut app, "code", true);
    paint(&mut app);
    app.on_ime(Ime::Preedit("ni".into(), Some((0, 2))));
    paint(&mut app);
    // 代码块的组字覆盖绘制，暂不拆分，保持直接绘制。
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(laid.blocks.iter().all(|entry| !entry.block.preedit));
    assert!(app.motion.preview_input_caret.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn preedit_in_a_table_does_not_start_the_input_glide() {
    let (mut app, dir) = input_doc(
        "md-input-table",
        "| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁 |\n",
        SmoothCaret::Snappy,
    );
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    app.on_ime(Ime::Preedit("ni".into(), Some((0, 2))));
    paint(&mut app);
    assert!(app.motion.preview_input_caret.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_documents_or_preview_mode_clears_the_input_glide() {
    let (mut app, dir) = input_doc("md-input-switch", "甲乙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    insert(&mut app, "丙");
    assert!(app.motion.preview_input_caret.is_some_and(|g| g.moving()));

    app.set_preview_mode(winc_editor::PreviewMode::Source);
    assert!(app.motion.preview_input_caret.is_none());
    assert!(app.motion.preview_caret_last.is_none());
    assert!(app.motion.preview_input_revision.is_none());

    // 换文档：新文档的预览不残留上一份的输入状态。
    app.set_preview_mode(winc_editor::PreviewMode::Preview);
    settle(&mut app);
    app.start_live_editing();
    app.focus = Focus::Editor;
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    insert(&mut app, "丁");
    assert!(app.motion.preview_input_caret.is_some_and(|g| g.moving()));
    let other = dir.join("OTHER.md");
    std::fs::write(&other, "丙丁\n").unwrap();
    app.open_path(&other);
    // 与事件循环一样先推进预览，再绘制：换文档时 advance_markdown 清理光标状态。
    app.advance_previews();
    paint(&mut app);
    assert!(app.motion.preview_input_caret.is_none());
    assert!(app.motion.preview_caret_last.is_none());
    assert!(app.motion.preview_input_revision.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_far_input_target_lands_immediately() {
    let (mut app, dir) = input_doc("md-input-far", "甲乙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    let doc = app.editor.active().unwrap().id;
    let source = app.live_caret_source().unwrap();
    let from = preview_target(&app);
    app.motion.preview_caret_last = Some(from);
    let far = Rect::new(from.x, from.y + 700.0, 2.0, from.h);
    let drawn = app.advance_preview_input_caret(CaretTarget::new(doc, source, far, false));
    assert_eq!(drawn, far);
    assert!(app.motion.preview_input_caret.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_arrow_key_ends_the_input_glide_and_uses_the_old_motion() {
    let (mut app, dir) = input_doc("md-input-arrow-mid", "甲乙丙丁\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    insert(&mut app, "乙");
    advance_input(&mut app, Duration::from_millis(16));
    assert!(app.motion.preview_input_caret.is_some_and(|g| g.moving()));

    // 输入滑行途中按方向键：这一帧取消输入滑行，交回原来的移动动画。
    app.run(Command::MoveRight {
        word: false,
        extend: false,
    });
    paint(&mut app);
    assert!(app.motion.preview_input_caret.is_none());
    assert!(app.motion.caret_motion.is_some());
    // 第一次方向键从目标直接开始，下一次移动恢复固定的 120 ms 动画。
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
fn pressing_a_block_handle_blocks_the_input_glide() {
    use crate::app::preview::markdown::drag::Element;

    let (mut app, dir) = input_doc("md-input-drag", "甲\n\n乙\n\n丙\n", SmoothCaret::Snappy);
    app.config.markdown_drag = Some(true);
    put_caret(&mut app, "甲", true);
    settle(&mut app);

    // 把鼠标移到第一块，再移到它的把手上并按住。
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let area = app.preview.markdown.area;
    let top = area.y - app.preview.markdown.scroll() + laid.pad + laid.tops[0];
    let height = laid.blocks[0].block.height;
    app.on_mouse_move(laid.left + 30.0, top + height / 2.0);
    paint(&mut app);
    let rect = app
        .preview
        .markdown
        .handle_rect(&app, Element::Block(0))
        .expect("应显示把手");
    let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.on_mouse_move(x, y);
    paint(&mut app);
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);
    assert!(app.preview.markdown.drag.press.is_some());

    // 按住把手期间输入：不建立输入滑行。
    insert(&mut app, "丁");
    assert!(app.preview.markdown.drag.press.is_some());
    assert!(app.motion.preview_input_caret.is_none());

    app.on_mouse_up(MouseButton::Left);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_background_pane_does_not_clear_the_input_glide() {
    let (mut app, dir) = input_doc("md-input-panes", "甲乙\n", SmoothCaret::Snappy);
    app.run_action(Action::SplitRight);
    paint(&mut app);
    // 拆分改变了预览宽度，去掉块的过渡，后面只测输入滑行。
    app.preview.markdown.motion = None;
    app.start_live_editing();
    app.focus = Focus::Editor;
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    insert(&mut app, "乙");
    assert!(app.motion.preview_input_caret.is_some_and(|g| g.moving()));
    let revision = app.motion.preview_input_revision;

    // 前台与后台窗格都会绘制；后台窗格不能清掉或改写前台的输入状态。
    app.motion
        .preview_input_caret
        .as_mut()
        .unwrap()
        .seek(Duration::from_millis(30));
    paint(&mut app);
    assert!(
        app.motion.preview_input_caret.is_some_and(|g| g.moving()),
        "后台窗格清掉了前台的输入滑行"
    );
    assert_eq!(app.motion.preview_input_revision, revision);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changing_the_smooth_caret_setting_clears_the_input_glide() {
    let (mut app, dir) = input_doc("md-input-setting", "甲乙\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    insert(&mut app, "丙");
    assert!(app.motion.preview_input_caret.is_some_and(|g| g.moving()));

    app.set_smooth_caret(SmoothCaret::Off);
    assert!(app.motion.preview_input_caret.is_none());
    assert!(app.motion.preview_caret_last.is_none());
    assert!(app.motion.preview_input_revision.is_none());
    paint(&mut app);
    assert!(app.motion.preview_input_caret.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
