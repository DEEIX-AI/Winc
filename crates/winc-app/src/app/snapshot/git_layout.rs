//! Git 更改列表的跨平台显示模式测试，不依赖外部 Git 进程。

use super::*;
use winc_editor::git::{Change, Entry, Status};

/// 暂存区视图按暂存区和工作区分组；切换视图只改变分组，不改变仓库状态。
#[test]
fn staging_groups_partition_index_and_worktree_changes() {
    use crate::app::CommitGroup::{Changes, Conflicts, Staged, Untracked};

    let folder = sample_folder("git-staging-groups");
    let mut app = app_with(&folder, false);
    let root = app.editor.root().unwrap().to_path_buf();
    let status = Status {
        entries: [
            ("src/added.rs", Some(Change::Added), None),
            ("src/modified.rs", None, Some(Change::Modified)),
            (
                "src/partial.rs",
                Some(Change::Modified),
                Some(Change::Modified),
            ),
            ("src/untracked.rs", None, Some(Change::Untracked)),
            ("src/conflict.rs", None, Some(Change::Conflicted)),
        ]
        .into_iter()
        .map(|(path, staged, unstaged)| Entry {
            path: root.join(path),
            from: None,
            staged,
            unstaged,
            is_dir: false,
        })
        .collect(),
        ..Status::default()
    };
    app.git.root = Some(root);
    app.git.status = Some(status.clone());
    app.settings_toggle(Setting::GitStagingArea);

    let rows = app.commit_rows();
    assert_eq!(rows.group(Staged), [0, 2]);
    assert_eq!(rows.group(Changes), [1, 2, 3]);
    assert_eq!(rows.group(Conflicts), [4]);
    assert!(rows.group(Untracked).is_empty());

    // 显式切回勾选式会重新分组，但不能改动暂存区或工作区的状态。
    app.settings_toggle(Setting::GitStagingArea);
    let rows = app.commit_rows();
    assert!(rows.group(Staged).is_empty());
    assert_eq!(rows.group(Changes), [0, 1, 2]);
    assert_eq!(rows.group(Untracked), [3]);
    assert_eq!(app.git.status.as_ref(), Some(&status));

    std::fs::remove_dir_all(&folder).unwrap();
}

/// 差异中拖选超出文字区左右边缘时横向自动滚动，停在边缘外时逐帧继续滚动；行号栏拖选整行
/// 不触发横向滚动，开启自动换行时也不触发横向滚动。
#[test]
fn dragging_past_diff_pane_edges_scrolls_horizontally() {
    use winc_editor::diff_view::{DiffSide, DiffView, LEFT, RIGHT};

    let dir = sample_folder("diff-drag-hscroll");
    let path = dir.join("wide.txt");
    let old = format!("left-start {} left-end\n", "a".repeat(300));
    let new = format!("right-start {} right-end\n", "b".repeat(300));
    std::fs::write(&path, &new).unwrap();

    let mut app = app_with(&path, false);
    app.set_sidebar(false);
    let language = winc_syntax::detect("wide.txt");
    let view = DiffView::new(
        DiffSide::new("old", &old, None, language),
        DiffSide::new("new", &new, Some(path.clone()), language),
    );
    app.editor.show_diff("wide.txt", view);
    paint(&mut app);

    let (left_pane, right_pane, left_gutter, right_gutter, row_y) = {
        let view = app.editor.active().unwrap().diff.as_deref().unwrap();
        let parts = app.diff_parts(view);
        (
            parts.panes[LEFT].text,
            parts.panes[RIGHT].text,
            parts.panes[LEFT].gutter,
            parts.panes[RIGHT].gutter,
            parts.body.y + app.fonts.line_height * 0.5,
        )
    };

    // 1. 并排右侧（可编辑）：向右边外拖动时横向滚动，停在边外时逐帧继续滚动，再向左边外拖回时回滚。
    app.on_mouse_move(right_pane.x + 20.0, row_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(right_pane.right() + 40.0, row_y);
    let scrolled_right = app.editor.active().unwrap().scroll_x;
    assert!(scrolled_right > 0.0, "右侧向右边外拖动应触发横滚");
    assert!(app.drag_autoscrolling(), "鼠标停在右边外应继续自动横滚");
    app.pointer.drag_scrolled_at =
        Some(std::time::Instant::now() - std::time::Duration::from_millis(20));
    app.continue_drag_scroll();
    let after_tick = app.editor.active().unwrap().scroll_x;
    assert!(
        after_tick > scrolled_right,
        "continue_drag_scroll 应继续向右滚动: {after_tick} > {scrolled_right}"
    );
    let source_doc = app
        .editor
        .documents
        .iter()
        .find(|d| d.path.as_deref() == Some(path.as_path()))
        .unwrap();
    assert!(!source_doc.selection.is_empty(), "右侧拖动应扩展选区");

    app.on_mouse_move(right_pane.x - 40.0, row_y);
    let scrolled_back = app.editor.active().unwrap().scroll_x;
    assert!(
        scrolled_back < after_tick,
        "向左边外拖动应向左回滚: {scrolled_back} < {after_tick}"
    );
    app.on_mouse_up(MouseButton::Left);

    // 2. 并排左侧（只读）：向右边外拖动时同样横向滚动并扩展只读选区。
    app.editor.active_mut().unwrap().scroll_x = 0.0;
    app.on_mouse_move(left_pane.x + 20.0, row_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(left_pane.right() + 40.0, row_y);
    let left_scrolled = app.editor.active().unwrap().scroll_x;
    assert!(left_scrolled > 0.0, "左侧向右边外拖动应触发横滚");
    assert!(app.drag_autoscrolling());
    let read_sel = app
        .editor
        .active()
        .unwrap()
        .diff
        .as_deref()
        .unwrap()
        .read_selection
        .expect("左侧拖动应产生只读选区");
    assert_eq!(read_sel.side, LEFT);
    assert_ne!(read_sel.range.0, read_sel.range.1);
    app.on_mouse_up(MouseButton::Left);

    // 3. 在行号栏上拖选整行：从正的 scroll_x 开始，即使横坐标在文字区左侧，也不触发向左或向右的横向滚动。
    let initial_x = 80.0;
    app.editor.active_mut().unwrap().scroll_x = initial_x;
    app.on_mouse_move(right_gutter.x + 4.0, row_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(right_gutter.x + 4.0, row_y + app.fonts.line_height);
    assert_eq!(app.editor.active().unwrap().scroll_x, initial_x);
    assert!(!app.drag_autoscrolling());
    app.on_mouse_up(MouseButton::Left);

    app.editor.active_mut().unwrap().scroll_x = initial_x;
    app.on_mouse_move(left_gutter.x + 4.0, row_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(left_gutter.x + 4.0, row_y + app.fonts.line_height);
    assert_eq!(app.editor.active().unwrap().scroll_x, initial_x);
    assert!(!app.drag_autoscrolling());
    app.on_mouse_up(MouseButton::Left);

    // 4. 单栏差异：向右边外拖动时同样横向滚动。
    app.editor.active_mut().unwrap().scroll_x = 0.0;
    app.press_diff(DiffTarget::Layout);
    paint(&mut app);
    let unified_pane = {
        let view = app.editor.active().unwrap().diff.as_deref().unwrap();
        assert!(view.is_unified());
        app.diff_parts(view).panes[RIGHT].text
    };
    app.on_mouse_move(unified_pane.x + 20.0, row_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(unified_pane.right() + 40.0, row_y);
    assert!(
        app.editor.active().unwrap().scroll_x > 0.0,
        "单栏下向右边外拖动应触发横滚"
    );
    app.on_mouse_up(MouseButton::Left);

    // 5. 自动换行开启后，不触发横向滚动。
    app.editor.active_mut().unwrap().scroll_x = 0.0;
    app.config.word_wrap = Some(true);
    paint(&mut app);
    let wrap_pane = {
        let view = app.editor.active().unwrap().diff.as_deref().unwrap();
        assert!(view.is_wrapping());
        app.diff_parts(view).panes[RIGHT].text
    };
    app.on_mouse_move(wrap_pane.x + 20.0, row_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(wrap_pane.right() + 40.0, row_y);
    assert_eq!(app.editor.active().unwrap().scroll_x, 0.0);
    assert!(!app.drag_autoscrolling());
    app.on_mouse_up(MouseButton::Left);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 合并差异滚到整页底部后，在最后一段向下拖出下边缘，不再逐帧自动滚动。
#[test]
fn combined_diff_stops_autoscrolling_at_page_bottom() {
    use winc_editor::diff_view::{DiffSide, DiffView, RIGHT};

    let dir = sample_folder("combined-drag-bottom");
    let path = dir.join("long.txt");
    let old: String = (0..80).map(|i| format!("old line {i}\n")).collect();
    let new: String = (0..80).map(|i| format!("new line {i}\n")).collect();
    std::fs::write(&path, &new).unwrap();

    let mut app = app_with(&path, false);
    app.set_sidebar(false);
    let language = winc_syntax::detect("long.txt");
    let view = DiffView::new(
        DiffSide::new("old", &old, None, language),
        DiffSide::new("new", &new, Some(path.clone()), language),
    );
    app.open_test_combined(vec![(path.clone(), view)]);
    paint(&mut app);

    let max = app.max_scroll_line();
    assert!(max > 0.0, "合并差异应可纵向滚动");
    let body = app.combined_parts().body;
    let text_x = app
        .with_combined_section(0, |app| {
            let view = app.editor.active().unwrap().diff.as_deref().unwrap();
            app.diff_parts(view).panes[RIGHT].text.x + 20.0
        })
        .unwrap();

    // 未到达底部时，向下拖出下边缘应继续自动滚动。
    app.on_mouse_move(text_x, body.y + crate::app::diff::DIFF_HEADER + 40.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(text_x, body.bottom() + 40.0);
    assert!(
        app.drag_autoscrolling(),
        "未到页底时向下拖出下边缘应继续自动滚动"
    );
    app.on_mouse_up(MouseButton::Left);

    // 滚到整页底部后再在最后一段向下拖出下边缘，不应再逐帧自动滚动。
    app.set_active_scroll(max);
    paint(&mut app);
    app.on_mouse_move(text_x, body.y + crate::app::diff::DIFF_HEADER + 40.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(text_x, body.bottom() + 40.0);
    assert!(
        !app.drag_autoscrolling(),
        "到达整页底部后向下拖出下边缘不应继续自动滚动"
    );
    app.on_mouse_up(MouseButton::Left);

    let _ = std::fs::remove_dir_all(&dir);
}
