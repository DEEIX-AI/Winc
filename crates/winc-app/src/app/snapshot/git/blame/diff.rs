//! 差异中的逐行追溯：一个开关同时开关两侧，各自追溯自己的版本，追溯栏在行号与中间的连接带之间。

use super::*;
use crate::app::DiffTarget;
use crate::app::diff::DIFF_BLAME_W;
use crate::app::git::blame::BlameKey;
use crate::app::input::context_menu::MenuCommand;
use winc_editor::diff_view::{LEFT, RIGHT};

/// 当前差异标签的几何。
fn parts(app: &App) -> crate::app::DiffParts {
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    app.diff_parts(view)
}

/// 当前差异第 `side` 侧第 `line` 行的提交说明。
fn summary(app: &App, side: usize, line: usize) -> Option<String> {
    let id = app.editor.active().unwrap().id;
    let blame = app.blame_of_key(BlameKey::Side(id, side))?;
    let commit = &blame.commits[*blame.lines.get(line)? as usize];
    Some(if commit.uncommitted {
        "未提交".to_owned()
    } else {
        commit.summary.clone()
    })
}

#[test]
fn each_side_of_a_diff_blames_its_own_version() {
    let Some((mut app, root)) = git_app("git-diff-blame", false) else {
        return;
    };
    blame_repo(&root);
    let file = root.join("src/server.rs");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(
        &file,
        text.replace("fn main() {", "fn main() -> Result<()> {"),
    )
    .unwrap();
    app.git_refresh();
    app.git_preview_changes(&file);
    paint(&mut app);
    let before = parts(&app);
    assert_eq!(before.panes[LEFT].blame.w, 0.0);

    // 在行号栏上右键：菜单里是「逐行追溯」，打开以后两侧都多一栏，在行号与中间的连接带之间。
    let gutter = before.panes[LEFT].gutter;
    right_click(&mut app, (gutter.x + 4.0, gutter.y + 4.0));
    assert_eq!(menu_commands(&app), [(MenuCommand::ToggleBlame, true)]);
    assert!(!app.menu_checked(MenuCommand::ToggleBlame));
    app.run_menu_command(MenuCommand::ToggleBlame);
    paint(&mut app);
    let after = parts(&app);
    let (left, right) = (after.panes[LEFT], after.panes[RIGHT]);
    assert_eq!((left.blame.w, right.blame.w), (DIFF_BLAME_W, DIFF_BLAME_W));
    assert_eq!(left.blame.x, left.gutter.right());
    assert_eq!(after.ribbon.x, left.blame.right());
    assert_eq!(right.blame.x, after.ribbon.right());
    assert_eq!(right.gutter.x, right.blame.right());
    // 连接带的宽度不变，只是两侧的文字区窄了。
    assert_eq!(after.ribbon.w, before.ribbon.w);
    assert!(after.panes[LEFT].text.w < before.panes[LEFT].text.w);
    // 两侧的文字区一样宽（右侧取剩下的宽度，取整后最多差 1）。
    assert!((after.panes[LEFT].text.w - after.panes[RIGHT].text.w).abs() <= 1.0);
    // 左侧是 `HEAD`：改过的那一行仍是原来的提交；右侧改过的行未提交。
    assert_eq!(
        summary(&app, LEFT, 2).as_deref(),
        Some("服务器：监听 8080 端口")
    );
    assert_eq!(
        summary(&app, LEFT, 3).as_deref(),
        Some("服务器：对外网开放")
    );
    assert_eq!(summary(&app, RIGHT, 2).as_deref(), Some("未提交"));
    assert_eq!(
        summary(&app, RIGHT, 3).as_deref(),
        Some("服务器：对外网开放")
    );

    // 右键菜单打勾跟着开关。
    let gutter = parts(&app).panes[RIGHT].gutter;
    right_click(&mut app, (gutter.x + 4.0, gutter.y + 4.0));
    assert!(app.menu_checked(MenuCommand::ToggleBlame));
    app.overlays.context_menu = None;

    // 悬停在左侧一行上提示提交，点击在日志中选中它。
    let column = parts(&app).panes[LEFT].blame;
    let y = column.y + 3.5 * app.fonts.line_height;
    let hit = (app.hits.diff.iter()).find(|(r, _)| r.contains(column.x + 20.0, y));
    let target = hit.map(|&(_, t)| t);
    assert!(
        matches!(target, Some(DiffTarget::Blame(LEFT, _))),
        "{target:?}"
    );
    let Some(DiffTarget::Blame(side, line)) = target else {
        unreachable!()
    };
    let tip = app.diff_blame_tip(side, line).unwrap();
    assert!(tip.contains("服务器："), "{tip}");
    click(&mut app, (column.x + 20.0, y));
    assert!(app.log_active());

    // 回到差异，文字的右键菜单里同样有「逐行追溯」，点击两侧一起关掉。
    app.git_preview_changes(&file);
    paint(&mut app);
    let text = parts(&app).panes[LEFT].text;
    right_click(&mut app, (text.x + 40.0, text.y + 4.0));
    let commands = menu_commands(&app);
    assert!(
        commands.contains(&(MenuCommand::ToggleBlame, true)),
        "{commands:?}"
    );
    app.run_menu_command(MenuCommand::ToggleBlame);
    paint(&mut app);
    let off = parts(&app);
    assert_eq!(
        (off.panes[LEFT].blame.w, off.panes[RIGHT].blame.w),
        (0.0, 0.0)
    );
    assert_eq!(off.panes[LEFT].text, before.panes[LEFT].text);
    // 命令「Git：逐行追溯」再按一次：两侧一起打开。
    assert!(app.run_action(Action::GitBlame));
    paint(&mut app);
    let on = parts(&app);
    assert_eq!(
        (on.panes[LEFT].blame.w, on.panes[RIGHT].blame.w),
        (DIFF_BLAME_W, DIFF_BLAME_W)
    );
    let _ = std::fs::remove_dir_all(&root);
}
