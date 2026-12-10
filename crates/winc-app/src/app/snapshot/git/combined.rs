//! 「未提交的更改」标签：各段的顺序和比较的内容、跨文件跳转、折叠、与差异标签对等的操作、
//! 合并差异视图的开关、滚动中的排版，以及跟随 Git 状态和编辑器更新。

use super::*;
use crate::app::git::DiffKind;
use crate::app::git::combined::{Body, CombinedHit};
use winc_editor::diff_view::RIGHT;

/// 第 `i` 段上一帧画出的差异部件。
fn section_hits(app: &App, i: usize) -> Vec<(Rect, DiffTarget)> {
    let tab = app.combined_tab().unwrap();
    (tab.section_hits.iter())
        .find(|(at, _)| *at == i)
        .map(|(_, hits)| hits.clone())
        .unwrap_or_default()
}

/// 各段：（相对仓库的路径，比较的内容，状态字母）。
fn sections(app: &App) -> Vec<(String, DiffKind, char)> {
    let root = app.git.root.clone().unwrap();
    let tab = app.combined_tab().expect("开着「未提交的更改」");
    (tab.sections.iter())
        .map(|s| {
            let path = s.path.strip_prefix(&root).unwrap_or(&s.path);
            (path.display().to_string(), s.kind, s.change.letter())
        })
        .collect()
}

/// 第 `i` 段的差异。
fn view(app: &App, i: usize) -> &winc_editor::diff_view::DiffView {
    match &app.combined_tab().unwrap().sections[i].body {
        Body::Ready(view) => view,
        _ => panic!("第 {i} 段还没有差异"),
    }
}

/// 当前的滚动位置。
fn scroll(app: &App) -> f64 {
    app.editor.active().unwrap().scroll_line
}

/// 在仓库里加三个 40 行的新文件 `src/big_0.rs` … `src/big_2.rs`，标签比一屏长。
fn add_big_files(root: &Path) {
    let text: String = (0..40).map(|i| format!("let line_{i} = {i};\n")).collect();
    for i in 0..3 {
        std::fs::write(root.join(format!("src/big_{i}.rs")), &text).unwrap();
    }
}

/// 路径以 `name` 结尾的那一段在第几段。
fn section_of(app: &App, name: &str) -> usize {
    let sections = &app.combined_tab().unwrap().sections;
    sections
        .iter()
        .position(|s| s.path.ends_with(name))
        .unwrap()
}

/// 勾选式下按提交视图的顺序列出各段（已跟踪的更改在前，未跟踪的文件在后），每段比较上次提交
/// 与工作区；F7 跨文件跳到下一处更改，F8 跳到下一个文件的段头，段头可以折叠。
#[test]
fn all_changes_line_up_file_by_file() {
    let Some((mut app, _root)) = git_app("git-combined", true) else {
        return;
    };
    assert!(app.run_action(Action::GitShowAllChanges));
    assert!(app.combined_active());
    // 标题跟着视口顶边的那个文件。
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.title.as_deref(), Some("main.rs · 差异"));
    assert_eq!(
        sections(&app),
        [
            ("src/main.rs".to_owned(), DiffKind::Whole, 'M'),
            ("src/new.rs".to_owned(), DiffKind::Whole, 'U'),
        ]
    );
    // 每段与单独打开它的差异相同：右侧可以编辑，对应提交视图中的文件。
    let main = view(&app, 0);
    assert_eq!(main.is_unified(), app.editor.diff_unified);
    assert!(main.new.path.is_some() && main.repo_path.is_some());
    assert_eq!(main.hunks.len(), 2);

    paint(&mut app);
    let hits: Vec<CombinedHit> = app.hits.combined.iter().map(|(_, h)| *h).collect();
    for hit in [
        CombinedHit::Header(0),
        CombinedHit::Header(1),
        CombinedHit::Previous,
        CombinedHit::Next,
        CombinedHit::Collapse,
        CombinedHit::Layout,
        CombinedHit::View,
    ] {
        assert!(hits.contains(&hit), "{hit:?} {hits:?}");
    }
    // 正文里与差异标签相同：折起的未改动内容可以点开，有勾选框和「»」。
    let diff: Vec<DiffTarget> = section_hits(&app, 0).into_iter().map(|(_, t)| t).collect();
    for want in [
        DiffTarget::Fold(1),
        DiffTarget::Include(0),
        DiffTarget::Revert(0),
    ] {
        assert!(diff.contains(&want), "{want:?} {diff:?}");
    }

    // 加几个长文件，标签比一屏长。F7 依次走过第一个文件的两处更改，再进到第二个文件。
    add_big_files(&app.git.root.clone().unwrap());
    app.git_refresh();
    let starts = app.combined_starts();
    let hunk = |app: &App, i: usize, h: usize| {
        starts[i] + app.combined_header_rows(i) + view(app, i).hunk_pos(h)
    };
    let mut seen = Vec::new();
    for _ in 0..3 {
        assert!(app.run_action(Action::NextDifference));
        seen.push(app.combined_focus().unwrap());
    }
    let expected = [hunk(&app, 0, 0), hunk(&app, 0, 1), hunk(&app, 1, 0)];
    assert_eq!(seen, expected);
    // ⇧F7 回到上一处；一直往下停在最后一个文件的最后一处，之后不再动。
    assert!(app.run_action(Action::PreviousDifference));
    assert_eq!(app.combined_focus(), Some(expected[1]));
    let count = app.combined_tab().unwrap().sections.len();
    let last = hunk(&app, count - 1, view(&app, count - 1).hunks.len() - 1);
    for _ in 0..10 {
        assert!(app.run_action(Action::NextDifference));
    }
    assert_eq!(app.combined_focus(), Some(last));

    // F8 跳到下一个、上一个文件的段头（段头那一行在顶边，上面的间隔滚出去）。
    let heads = app.combined_heads();
    app.set_active_scroll(0.0);
    assert!(app.run_action(Action::NextDiffFile));
    assert_eq!(scroll(&app), heads[1]);
    assert!(app.run_action(Action::NextDiffFile));
    assert_eq!(scroll(&app), heads[2]);
    assert!(app.run_action(Action::PreviousDiffFile));
    assert_eq!(scroll(&app), heads[1]);

    // 点段头折叠第一段：它只剩段头，第二段跟着上来。按住 ⌥ 点段头：跟着这一段全部展开或折叠。
    let folded = |app: &App| -> Vec<bool> {
        let sections = &app.combined_tab().unwrap().sections;
        sections.iter().map(|s| s.folded).collect()
    };
    app.press_combined(CombinedHit::Header(0));
    assert!(folded(&app)[0]);
    let starts = app.combined_starts();
    assert!((starts[1] - starts[0] - app.combined_header_rows(0)).abs() < 1e-9);
    app.pointer.modifiers = winit::keyboard::ModifiersState::ALT;
    app.press_combined(CombinedHit::Header(0));
    assert!(folded(&app).iter().all(|f| !f));
    app.press_combined(CombinedHit::Header(1));
    assert!(folded(&app).iter().all(|f| *f));
}

/// 第 `i` 段的差异（借用 `app` 的另一份写法，方便在可变借用之后再取）。
fn view_of(app: &App, i: usize) -> &winc_editor::diff_view::DiffView {
    view(app, i)
}

/// 跟着更新：新出现的文件加一段，编辑器里还没保存的修改重新比较那一段；段头先列出来，看得见的
/// 位置不动。
#[test]
fn the_combined_tab_follows_the_status_and_the_editor() {
    let Some((mut app, root)) = git_app("git-combined-follow", true) else {
        return;
    };
    assert!(app.run_action(Action::GitShowAllChanges));
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    app.git_refresh();
    let paths: Vec<String> = sections(&app).into_iter().map(|s| s.0).collect();
    assert!(paths.contains(&"a.txt".to_owned()), "{paths:?}");

    // 在编辑器里改 `src/main.rs`（不保存），回到标签：那一段多了一处更改。
    let before = view(&app, section_of(&app, "src/main.rs")).hunks.len();
    app.open_path(&root.join("src/main.rs"));
    app.run(winc_editor::Command::Insert("// 新的一行\n".into()));
    assert!(app.run_action(Action::GitShowAllChanges));
    paint(&mut app);
    let main = section_of(&app, "src/main.rs");
    assert_eq!(view(&app, main).hunks.len(), before + 1);

    // 关掉标签：状态一起丢掉。
    let index = app.editor.active.unwrap();
    app.close_tab(index);
    assert!(app.combined_tab().is_none());
}

/// 「未提交的更改」标签的样子：浅色和深色，开头和滚到中间（段头吸顶）。
///
/// 运行：`cargo test -p winc-app shoot_combined -- --ignored`，图片写到 `WINC_SNAPSHOT_DIR`
/// （默认为临时目录下的 `winc-snapshots`）。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_combined() {
    for dark in [false, true] {
        let Some((mut app, root)) = git_app_in("git-combined-shot", true, dark) else {
            return;
        };
        add_big_files(&root);
        app.git_refresh();
        app.show_commit();
        assert!(app.run_action(Action::GitShowAllChanges));
        paint(&mut app);
        let theme = if dark { "dark" } else { "light" };
        shoot(&mut app, &format!("combined-{theme}"));
        let starts = app.combined_starts();
        app.set_active_scroll(starts[1] + 6.0);
        // 鼠标停在吸顶的段头上，露出它的按钮。
        let body = app.combined_parts().body;
        app.on_mouse_move(body.x + body.w / 2.0, body.y + 20.0);
        shoot(&mut app, &format!("combined-scrolled-{theme}"));
    }
}

/// 在某一段里与差异标签一样操作：点勾选框把这一处移出提交、文件成为部分提交；点进右侧的文字
/// 放下光标，键入的文字写进这个文件。
#[test]
fn sections_stage_and_edit_like_the_diff_tab() {
    let Some((mut app, root)) = git_app("git-combined-edit", true) else {
        return;
    };
    assert!(app.run_action(Action::GitShowAllChanges));
    paint(&mut app);
    let main = section_of(&app, "src/main.rs");
    let check = (section_hits(&app, main).into_iter())
        .find(|(_, t)| *t == DiffTarget::Include(0))
        .unwrap()
        .0;
    click(&mut app, (check.x + check.w / 2.0, check.y + check.h / 2.0));
    let status = app.git.status.as_ref().unwrap();
    let entry = status
        .entries
        .iter()
        .find(|e| e.path.ends_with("src/main.rs"))
        .unwrap();
    assert_eq!(app.git.commit.file_state(entry), Some(false));

    // 点在第一行的文字上放下只读光标，键入一个字时才打开 `src/main.rs`，字写进它的文档。
    paint(&mut app);
    let (area, _) = app.combined_section_area(main).unwrap();
    let view = view(&app, main);
    let parts = crate::app::diff_parts(area, view, app.metrics.cell, app.diff.split_share);
    let text = parts.panes[RIGHT].text;
    let at = (text.x + 8.0, text.y + app.fonts.line_height / 2.0);
    click(&mut app, at);
    assert!(!view_of(&app, main).editing);
    assert!(app.diff_edit_text("x"));
    let path = winc_editor::canonical_path(&root.join("src/main.rs"));
    let doc = app
        .editor
        .documents
        .iter()
        .find(|d| d.path.as_deref() == Some(path.as_path()));
    let first = doc.and_then(|d| d.text_range(0, 1));
    assert_eq!(first.as_deref(), Some("x"), "没有写进文件");
}

/// 刷新 Git 状态时，磁盘上没改过的文件不重新比较：差异原样留着（高亮、展开的内容、追溯都不
/// 重来，滚动中不闪）；文件改了的那一段重新比较。
#[test]
fn refreshing_keeps_sections_whose_files_did_not_change() {
    let Some((mut app, root)) = git_app("git-combined-keep", true) else {
        return;
    };
    add_big_files(&root);
    app.git_refresh();
    assert!(app.run_action(Action::GitShowAllChanges));
    paint(&mut app);
    let address =
        |app: &App, name: &str| std::ptr::from_ref(view(app, section_of(app, name))) as usize;
    let (kept, changed) = (address(&app, "src/big_0.rs"), address(&app, "src/big_1.rs"));
    let stats = view(&app, section_of(&app, "src/big_1.rs")).stats();

    let text: String = (0..41).map(|i| format!("let line_{i} = {i};\n")).collect();
    std::fs::write(root.join("src/big_1.rs"), text).unwrap();
    app.git_refresh();
    paint(&mut app);
    assert_eq!(
        address(&app, "src/big_0.rs"),
        kept,
        "没改过的文件重新比较了"
    );
    assert_ne!(address(&app, "src/big_1.rs"), changed);
    let big_1 = view(&app, section_of(&app, "src/big_1.rs"));
    assert_eq!(big_1.stats(), (stats.0 + 1, stats.1));
}

/// 回归：在某一段里放下光标后 Git 状态刷新、前面多了一个文件：按键仍然交给原来那个文件的段，
/// 不交给现在排在原位置上的另一个文件。
#[test]
fn the_current_section_follows_its_file_across_refreshes() {
    let Some((mut app, root)) = git_app("git-combined-current", true) else {
        return;
    };
    add_big_files(&root);
    app.git_refresh();
    assert!(app.run_action(Action::GitShowAllChanges));
    let i = section_of(&app, "src/big_1.rs");
    app.set_active_scroll(app.combined_heads()[i]);
    paint(&mut app);
    let (area, _) = app.combined_section_area(i).unwrap();
    let parts = crate::app::diff_parts(area, view(&app, i), app.metrics.cell, app.diff.split_share);
    let text = parts.panes[RIGHT].text;
    let at = (text.x + 8.0, text.y + app.fonts.line_height / 2.0);
    click(&mut app, at);
    assert_eq!(app.combined_tab().unwrap().current, Some(i));

    // 排在它前面的新文件。
    std::fs::write(root.join("src/big_00.rs"), "let a = 1;\n").unwrap();
    app.git_refresh();
    let current = app.combined_tab().unwrap().current.unwrap();
    assert_ne!(current, i, "新文件应排在前面");
    assert_eq!(current, section_of(&app, "src/big_1.rs"));
}

/// 回归：开着合并差异视图时从段头「在差异标签中打开」的单独差异里再点标题栏的开关（先关再开）：
/// 换回原来的「未提交的更改」标签，不另起一个、把原来的留成空标签。
#[test]
fn turning_the_view_on_from_a_separate_diff_reuses_the_tab() {
    let Some((mut app, root)) = git_app("git-combined-reuse", true) else {
        return;
    };
    add_big_files(&root);
    app.git_refresh();
    app.settings_toggle(Setting::GitCombinedDiff);
    assert!(app.run_action(Action::GitShowAllChanges));
    let combined = app.combined_tab().unwrap().doc;
    let i = section_of(&app, "src/big_0.rs");
    app.press_combined(CombinedHit::OpenDiff(i));
    assert!(app.editor.active().unwrap().diff.is_some());
    let diff = app.editor.active().unwrap().id;
    let tabs = app.editor.documents.len();

    app.press_diff(DiffTarget::Combined);
    assert_eq!(app.config.git_combined_diff, Some(false));
    app.press_diff(DiffTarget::Combined);
    assert_eq!(app.config.git_combined_diff, Some(true));
    assert!(app.combined_active());
    assert_eq!(app.combined_tab().unwrap().doc, combined);
    assert_eq!(app.editor.documents.len(), tabs);
    let separate = app.editor.document(diff).unwrap();
    assert!(separate.diff.is_some(), "单独的差异标签留着");
    let _ = root;
}

/// 一个提交的更改：文件比一批多时分批比较，每段与单独比较的结果相同（改动、改名、删除、二进制）；
/// 工具栏的增删行数取自 Git 的统计，读到文件列表时即为最终的数字。
#[test]
fn a_commit_compares_its_files_in_batches() {
    let Some((mut app, root)) = git_app("git-combined-commit", false) else {
        return;
    };
    let files: Vec<String> = (0..20).map(|i| format!("f{i:02}.txt")).collect();
    for name in files
        .iter()
        .map(String::as_str)
        .chain(["old.txt", "gone.txt"])
    {
        std::fs::write(root.join(name), format!("{name}\n")).unwrap();
    }
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "first"]);
    for name in &files {
        std::fs::write(root.join(name), format!("{name}\nmore\n")).unwrap();
    }
    git_in(&root, &["mv", "old.txt", "new.txt"]);
    git_in(&root, &["rm", "-q", "gone.txt"]);
    std::fs::write(root.join("data.bin"), [0u8, 1, 2, 0xff]).unwrap();
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "second"]);
    let rev = |name: &str| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["rev-parse", name])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let (oid, parent) = (rev("HEAD"), rev("HEAD~1"));

    app.open_commit_changes(&oid, Some(&parent), "second");
    let all_done = |app: &App| {
        let tab = app.combined_tab().unwrap();
        !tab.sections.is_empty()
            && tab
                .sections
                .iter()
                .all(|s| !matches!(s.body, Body::Waiting))
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !all_done(&app) {
        assert!(std::time::Instant::now() < deadline, "提交的各段没有比较完");
        app.poll_combined();
    }

    // 20 个文件各增加一行，删除的文件少一行；二进制文件不计，改名的内容没变。
    assert_eq!(app.combined_commit().unwrap().lines, (20, 1));
    let tab = app.combined_tab().unwrap();
    assert_eq!(tab.sections.len(), 23);
    for (i, section) in tab.sections.iter().enumerate() {
        let name = section.path.file_name().unwrap().to_str().unwrap();
        match (name, &section.body) {
            ("data.bin" | "new.txt", Body::Skipped(_)) => {}
            ("gone.txt", Body::Ready(view)) => assert!(view.new.missing),
            (name, Body::Ready(_)) if name.starts_with('f') => {
                assert_eq!(view(&app, i).hunks.len(), 1, "{name}");
            }
            (name, body) => panic!("{name}: {}", matches!(body, Body::Skipped(_))),
        }
    }
}
