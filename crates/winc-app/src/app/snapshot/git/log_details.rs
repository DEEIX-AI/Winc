//! Git 日志详情的测试：选中提交与改动文件、键盘走动、文件菜单、选中复制与滚动。

use super::*;

#[test]
fn refreshing_the_log_keeps_the_selection_and_its_details() {
    use crate::app::git::log::LogTarget;

    let Some((mut app, root)) = history_app("git-log-refresh", 10, false) else {
        return;
    };
    show_all_log(&mut app);
    paint(&mut app);
    app.select_log_row(4);
    let view = |app: &App| -> (Option<usize>, Option<String>, usize) {
        let v = app.editor.active().unwrap().log.as_deref().unwrap();
        let message = v.details.as_ref().and_then(|d| d.message.clone());
        (v.selected, message, v.commits.len())
    };
    // 选着的提交上下两个已经预取进了缓存：键盘走过去不用等。
    {
        let v = app.editor.active().unwrap().log.as_deref().unwrap();
        assert!(v.cached(&v.commits[3].oid).is_some());
        assert!(v.cached(&v.commits[5].oid).is_some());
    }
    // 详情做个记号：刷新后记号还在，说明没有清空重取，详情一栏不会闪烁。
    if let Some(d) = app
        .editor
        .active_mut()
        .unwrap()
        .log
        .as_deref_mut()
        .unwrap()
        .details
        .as_mut()
    {
        d.message = Some("记号".into());
    }
    app.press_log(LogTarget::Refresh);
    paint(&mut app);
    assert_eq!(view(&app), (Some(4), Some("记号".into()), 9));
    // 折好的说明行被缓存：再画一帧直接复用，不重新折行。
    let wrapped = |app: &App| app.git.log.wrapped.borrow().clone().unwrap();
    let first = wrapped(&app);
    assert_eq!(first.key.0, "记号");
    paint(&mut app);
    assert!(std::rc::Rc::ptr_eq(&first, &wrapped(&app)));
    assert!(!app.editor.active().unwrap().log.as_deref().unwrap().stale);

    // 换选一个详情还没取回来的提交：短时间内详情一栏继续显示上一条详情（此时点击旧提交号不生效），
    // 取回来一次换掉；超过等待时长还没返回才换成新的提交、显示「正在读取」。
    let copy = |app: &App| app.hits.log.iter().any(|(_, t)| *t == LogTarget::CopyOid);
    {
        let v = app.editor.active_mut().unwrap().log.as_deref_mut().unwrap();
        v.previous = v.details.clone();
        let oid = v.commits[1].oid.clone();
        v.selected = Some(1);
        v.details = Some(winc_editor::git::log::Details {
            oid,
            ..Default::default()
        });
    }
    app.git.log.waiting = Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
    paint(&mut app);
    assert!(!copy(&app));
    app.git.log.waiting = None;
    paint(&mut app);
    assert!(copy(&app));

    // 筛选时选中的提交还在结果里就继续选中该提交。
    let oid = |app: &App| {
        let v = app.editor.active().unwrap().log.as_deref().unwrap();
        v.selected_oid().map(str::to_owned)
    };
    app.select_log_row(0);
    let first = oid(&app);
    app.change_log_query(|q| q.text = "调试".into());
    assert_eq!(oid(&app), first);

    // 刚开始取详情时不写「正在读取」，超过等待时长还没返回才显示。
    app.git.log.waiting = Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
    assert!(app.log_quiet());
    app.git.log.waiting = Some(std::time::Instant::now());
    assert!(!app.log_quiet());
    app.git.log.list_waiting = None;
    // 选中以后要查的所在分支也在这里到时：之后没有要等的。
    let later = std::time::Instant::now() + std::time::Duration::from_secs(1);
    assert_eq!(app.log_tick(later), None);
    assert_eq!(app.git.log.waiting, None);
    let _ = std::fs::remove_dir_all(&root);
}

/// 回归：日志的「刷新」要一并刷新未提交的更改和分支，并且每次都能看出点过了。
#[test]
fn refreshing_the_log_updates_the_repository_state_and_reports_it() {
    use crate::app::git::log::LogTarget;

    let Some((mut app, root)) = history_app("git-log-refresh-state", 3, false) else {
        return;
    };
    show_all_log(&mut app);
    paint(&mut app);
    let git = |args: &[&str]| {
        let run = Command::new("git").arg("-C").arg(&root).args(args).output();
        assert!(run.unwrap().status.success());
    };
    git(&["branch", "made-elsewhere"]);
    std::fs::write(root.join("made-elsewhere.txt"), "x").unwrap();
    let uncommitted = |app: &App| {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        app.log_uncommitted(view)
    };
    let has_branch = |app: &App| (app.git.branches.iter()).any(|b| b.name == "made-elsewhere");
    assert_eq!(uncommitted(&app), 0);
    assert!(!has_branch(&app));

    app.status.message = None;
    app.press_log(LogTarget::Refresh);
    paint(&mut app);
    assert!(uncommitted(&app) > 0);
    assert!(has_branch(&app));
    assert_eq!(
        app.status.message.as_deref(),
        Some(winc_i18n::t!("git-log-refreshed"))
    );
    assert_eq!(app.git.log.refreshing, None);
}

/// 点击尚未加载的父提交链接或提交图连线时，自动分批加载更多历史并跳转，超出限额时以既有提示放弃。
#[test]
fn unloaded_parent_and_graph_line_auto_load_history_with_bound() {
    use crate::app::git::log::LogTarget;
    use std::fmt::Write as _;
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    use winc_editor::git::log::BATCH;

    let Some((mut app, root)) = git_app("git-log-auto-seek", false) else {
        return;
    };
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-q", "-m", "base"]);
    let head = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    let base = std::str::from_utf8(&head.stdout).unwrap().trim().to_owned();

    // 在主干上写入超过两批的线性提交，并由最新提交合并自最早的基础提交。
    let extra = 2 * BATCH + 20;
    let mut stream = String::new();
    for i in 0..extra {
        let time = 1_800_000_000 + i;
        writeln!(
            stream,
            "commit refs/heads/main\nmark :{}\ncommitter Test <t@t> {time} +0000\ndata 5\nc{:04}",
            i + 1,
            i
        )
        .unwrap();
        if i == 0 {
            writeln!(stream, "from {base}").unwrap();
        }
        stream.push('\n');
    }
    let merge_time = 1_800_000_000 + extra + 1;
    writeln!(
        stream,
        "commit refs/heads/main\ncommitter Test <t@t> {merge_time} +0000\ndata 5\nmerge\nfrom :{extra}\nmerge {base}\n"
    )
    .unwrap();
    let mut import = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    import
        .stdin
        .take()
        .unwrap()
        .write_all(stream.as_bytes())
        .unwrap();
    assert!(import.wait().unwrap().success());

    app.git_refresh();
    show_all_log(&mut app);
    paint(&mut app);

    // 首批只有 BATCH 条，合并提交的第二个父提交（base）尚未加载。
    let view = app.log_view().unwrap();
    assert_eq!(view.commits.len(), BATCH);
    assert_eq!(view.commits[0].subject, "merge");
    assert_eq!(view.commits[0].parents[1], base);
    assert!(view.commits.iter().all(|c| c.oid != base));

    // 点击第二个父提交链接：自动加载下一批并跳转到 base。
    app.select_log_row(0);
    app.press_log(LogTarget::Parent(1));
    assert_eq!(app.log_view().unwrap().selected_oid(), Some(base.as_str()));
    assert!(app.log_view().unwrap().commits.len() > BATCH);

    // 重新打开后测试提交图连线自动加载：先定位到合并提交的另一条连线（第二父提交方向）。
    app.reload_log(app.log_doc().unwrap().id);
    paint(&mut app);
    let view = app.log_view().unwrap();
    assert_eq!(view.commits.len(), BATCH);
    let side_line = view.graph[0]
        .down
        .iter()
        .find(|s| s.line != view.graph[0].line)
        .expect("合并提交有指向第二父提交的连线")
        .line;
    assert_eq!(app.log_line_target(0, side_line), None);
    app.press_log(LogTarget::Line(0, side_line));
    assert_eq!(app.log_view().unwrap().selected_oid(), Some(base.as_str()));

    // 限额内未找到目标时放弃并给出既有的未加载提示。
    app.reload_log(app.log_doc().unwrap().id);
    paint(&mut app);
    assert_eq!(app.log_view().unwrap().commits.len(), BATCH);
    app.seek_log(crate::app::git::log::SeekGoal::Parent(base.clone()), BATCH);
    assert_ne!(app.log_view().unwrap().selected_oid(), Some(base.as_str()));
    assert_eq!(
        app.status.message.as_deref(),
        Some(winc_i18n::t!("git-log-parent-not-loaded"))
    );
    let _ = std::fs::remove_dir_all(&root);
}
