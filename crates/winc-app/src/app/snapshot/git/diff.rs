//! 并排差异的测试：打开与逐处跳转、编辑右侧、从左侧取回改动、滚动、点击、转到定义和符号，以及
//! 跟随文件更新。

use super::*;

mod edit;
mod navigate;
mod open;
mod side;

/// 截图：当前文件改动的并排差异，深浅两套配色。
#[test]
#[ignore]
fn shoot_git_diff() {
    for dark in [false, true] {
        let dir = search_folder(if dark {
            "git-diff-dark"
        } else {
            "git-diff-light"
        });
        if !long_repo(&dir) {
            return;
        }
        let mut app = app_with(&dir.join("src/main.rs"), dark);
        app.settings_toggle(Setting::GitModule);
        // 在开头再添加两行且不保存：三种改动（新增、修改、删除）都有。
        app.run(winc_editor::Command::Insert(
            "use std::fs;\nuse std::io;\n".into(),
        ));
        app.run_action(Action::GitShowChanges);
        // 光标放在右侧第一处改动上。
        paint(&mut app);
        let view = app.editor.active().unwrap().diff.as_deref().unwrap();
        let parts = app.diff_parts(view);
        let lh = app.fonts.line_height;
        click(
            &mut app,
            (parts.panes[1].text.x + 120.0, parts.body.y + lh * 3.5),
        );
        shoot(&mut app, if dark { "diff-dark" } else { "diff-light" });
        // 鼠标停在第二处改动的「»」上，提示已显示。
        let revert = app
            .hits
            .diff
            .iter()
            .find(|(_, t)| *t == DiffTarget::Revert(1))
            .unwrap()
            .0;
        app.on_mouse_move(revert.x + 4.0, revert.y + 4.0);
        app.overlays.tooltip.since = Some(
            std::time::Instant::now()
                - crate::theme::TOOLTIP_DELAY
                - crate::app::animation::TOOLTIP_FADE,
        );
        shoot(
            &mut app,
            if dark {
                "diff-revert-dark"
            } else {
                "diff-revert-light"
            },
        );
        // 鼠标停在第二处改动的勾选框上。
        let check = app
            .hits
            .diff
            .iter()
            .find(|(_, t)| *t == DiffTarget::Include(1))
            .unwrap()
            .0;
        app.on_mouse_move(check.x + 4.0, check.y + 4.0);
        app.overlays.tooltip.since = None;
        shoot(
            &mut app,
            if dark {
                "diff-check-dark"
            } else {
                "diff-check-light"
            },
        );
        // 新文件（不在 `HEAD` 中）：左侧为空。
        let text: String = (0..80)
            .map(|i| format!("pub const C{i}: u32 = {i};\n"))
            .collect();
        std::fs::write(dir.join("src/new.rs"), text).unwrap();
        app.open_path(&dir.join("src/new.rs"));
        app.run_action(Action::GitShowChanges);
        paint(&mut app);
        // 滚动一次，滚动条的滑块显示。
        app.editor.active_mut().unwrap().scroll_line = 20.0;
        shoot(
            &mut app,
            if dark {
                "diff-new-dark"
            } else {
                "diff-new-light"
            },
        );
        // 滚动到底：滑块停在卡片的圆角上方，不超出卡片。
        app.editor.active_mut().unwrap().scroll_line = 78.0;
        shoot(
            &mut app,
            if dark {
                "diff-new-bottom-dark"
            } else {
                "diff-new-bottom-light"
            },
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn stepping_through_changes_marks_each_one_and_walks_the_files() {
    let dir = search_folder("git-diff-step");
    std::fs::write(dir.join("src/zeta.rs"), "a\nb\nc\n").unwrap();
    if !long_repo(&dir) {
        return;
    }
    std::fs::write(dir.join("src/zeta.rs"), "a\nB\nc\nd\n").unwrap();
    // 只保留两个有改动的文件。
    std::fs::remove_file(dir.join("src/new.rs")).unwrap();
    let main = winc_editor::canonical_path(&dir.join("src/main.rs"));
    let mut app = app_with(&main, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    app.git_refresh();
    app.fetch_changes(&main, Target::Open);
    paint(&mut app);
    let tabs = app.editor.documents.len();
    let title = |app: &App| app.editor.active().unwrap().title.clone().unwrap();
    let focus = |app: &App| {
        let view = app.editor.active().unwrap().diff.as_deref().unwrap();
        view.focus.map(|f| f.0)
    };
    let caret_line = |app: &App| {
        let source = app
            .editor
            .documents
            .iter()
            .find(|d| d.path.as_deref() == Some(&main));
        let doc = source.unwrap();
        doc.text().pos_to_line_col(doc.selection.head).0
    };
    assert!(title(&app).starts_with("main.rs"));
    assert!(app.diff_steps_files());

    // 打开时不标记。第一次跳转标记第一处；文件已经打开，光标移到它的文档里，键入的字符写入右侧。
    assert_eq!(focus(&app), None);
    assert!(app.run_action(Action::NextDifference));
    assert_eq!(focus(&app), Some(0));
    assert_eq!(caret_line(&app), 5);
    assert!(app.run_action(Action::NextDifference));
    assert_eq!(focus(&app), Some(1));
    assert_eq!(caret_line(&app), 50);
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert!(view.editing);
    paint(&mut app);

    // 越过最后一处：第一次提示，文件不变。
    assert!(app.run_action(Action::NextDifference));
    assert!(title(&app).starts_with("main.rs"));
    assert_eq!(
        app.status.message.as_deref(),
        Some("已是最后一处更改。再次执行可切换到下一个文件：zeta.rs")
    );
    // 滚动后需要重新确认：此次按视口的位置查找改动，不切换文件；遍历各处改动后才再次提示。
    app.editor.active_mut().unwrap().scroll_line += 1.0;
    assert!(app.run_action(Action::NextDifference));
    assert!(title(&app).starts_with("main.rs"));
    assert_eq!(app.diff.cross, None);
    for _ in 0..3 {
        if app.diff.cross.is_none() {
            assert!(app.run_action(Action::NextDifference));
        }
    }
    assert!(title(&app).starts_with("main.rs"));
    // 提示消失后同样需要重新确认。
    let (at, cross) = app.diff.cross.unwrap();
    app.diff.cross = Some((at - std::time::Duration::from_secs(60), cross));
    assert!(app.run_action(Action::NextDifference));
    assert!(title(&app).starts_with("main.rs"));

    // 再按一次进入下一个文件，仍在同一个标签，停在第一处；回到上一个文件时位于其最后一处。
    assert!(app.run_action(Action::NextDifference));
    assert!(title(&app).starts_with("zeta.rs"), "{}", title(&app));
    assert_eq!(app.editor.documents.len(), tabs);
    assert_eq!(focus(&app), Some(0));
    // 该文件未打开：不为它新开标签，光标是右侧的只读光标。
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert!(!view.editing);
    assert_eq!(view.read_caret(), Some((winc_editor::diff_view::RIGHT, 2)));
    paint(&mut app);
    // 没有更多文件时不提示再按一次。
    assert!(app.run_action(Action::NextDifference));
    assert!(app.run_action(Action::NextDifference));
    assert_eq!(app.status.message.as_deref(), Some("已是最后一处更改"));
    // 该文件有两处改动：先回到第一处，再提示，第三次回到上一个文件。
    assert!(app.run_action(Action::PreviousDifference));
    assert_eq!(focus(&app), Some(0));
    assert!(app.run_action(Action::PreviousDifference));
    assert!(title(&app).starts_with("zeta.rs"));
    assert!(app.run_action(Action::PreviousDifference));
    assert!(title(&app).starts_with("main.rs"));
    assert_eq!(focus(&app), Some(1));

    // `F8` 切换文件时总是从第一处开始；到达末端时提示，位置不变。
    assert!(app.run_action(Action::PreviousDiffFile));
    assert_eq!(app.status.message.as_deref(), Some("已是第一个文件"));
    assert!(app.run_action(Action::NextDiffFile));
    assert!(title(&app).starts_with("zeta.rs"));
    assert!(app.run_action(Action::PreviousDiffFile));
    assert!(title(&app).starts_with("main.rs"));
    assert_eq!(focus(&app), Some(0));
    assert_eq!(app.editor.documents.len(), tabs);

    // 点击差异后不再标记。
    paint(&mut app);
    let parts = app.diff_parts(app.editor.active().unwrap().diff.as_deref().unwrap());
    click(
        &mut app,
        (parts.panes[0].text.x + 20.0, parts.body.y + 30.0),
    );
    assert_eq!(focus(&app), None);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn diffs_follow_the_file_and_skip_binaries_and_stale_previews() {
    let Some((mut app, root)) = git_app("git-diff-live", false) else {
        return;
    };
    let main = root.join("src/main.rs");
    app.git_preview_changes(&main);
    let id = app.editor.active().unwrap().id;
    let new_text = |app: &App| {
        let doc = app.editor.document(id).unwrap();
        doc.diff.as_deref().unwrap().new.text.to_string()
    };
    assert_eq!(new_text(&app), "fn main() {}\n");

    // 文件再次变化：状态刷新以后，已打开的差异原地更新，不切换标签。
    std::fs::write(&main, "fn main() { run() }\n").unwrap();
    app.open_path(&root.join("src/config.rs"));
    let active = app.editor.active().unwrap().id;
    app.apply_changes(winc_editor::Changes {
        paths: vec![main.clone()],
        rescan: false,
        git: false,
        repository: false,
    });
    assert_eq!(new_text(&app), "fn main() { run() }\n");
    assert_eq!(app.editor.active().unwrap().id, active);

    // 被忽略的路径里的变化不触发刷新。
    std::fs::create_dir_all(root.join("target/debug")).unwrap();
    std::fs::write(root.join("target/debug/app"), "x").unwrap();
    std::fs::write(root.join(".gitignore"), "/target\n").unwrap();
    app.apply_changes(winc_editor::Changes {
        paths: vec![root.join(".gitignore")],
        rescan: false,
        git: false,
        repository: false,
    });
    let generation = app.git.generation;
    app.apply_changes(winc_editor::Changes {
        paths: vec![root.join("target/debug/app")],
        rescan: false,
        git: false,
        repository: false,
    });
    assert_eq!(app.git.generation, generation);

    // 过期的预览请求返回时不打开。
    let tabs = app.editor.documents.len();
    let seq = app.git.preview_seq;
    app.git.preview_seq += 1;
    app.fetch_changes(&root.join("src/new.rs"), Target::Preview(seq));
    assert_eq!(app.editor.documents.len(), tabs);
    assert_eq!(app.editor.active().unwrap().id, active);

    // 二进制文件不显示差异，在状态栏说明。
    std::fs::write(root.join("blob.bin"), [0u8, 1, 2, 0, 3]).unwrap();
    app.git_preview_changes(&root.join("blob.bin"));
    assert!(
        app.status
            .message
            .as_deref()
            .is_some_and(|m| m.contains("二进制")),
        "{:?}",
        app.status.message
    );
    let _ = std::fs::remove_dir_all(&root);
}
