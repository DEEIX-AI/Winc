//! 逐行追溯的测试：行号栏标注、未提交的行、悬停提示与跳到日志中的提交。

use super::*;

mod diff;

/// 在 `root` 中以作者 `who`（姓名、邮箱）提交 `file`，提交时间设为 `days` 天前。
fn dated_commit(root: &Path, file: &str, text: &str, message: &str, who: (&str, &str), days: i64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let date = format!("{} +0800", now - days * 86_400);
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    git_in(root, &["add", "."]);
    let ok = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", &format!("user.name={}", who.0), "-c"])
        .arg(format!("user.email={}", who.1))
        .args(["commit", "-q", "-m", message])
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(ok, "commit {message}");
}

/// 为 `src/server.rs` 生成三次提交：两个作者分别修改监听地址与连接处理，供逐行追溯使用。
fn blame_repo(root: &Path) {
    let zhang = ("张伟", "zhang@example.com");
    let alice = ("Alice Chen", "alice@example.com");
    let v1 = "use std::net::TcpListener;\n\nfn main() {\n    let listener = TcpListener::bind(\"127.0.0.1:8080\").unwrap();\n    for stream in listener.incoming() {\n        handle(stream.unwrap());\n    }\n}\n";
    dated_commit(
        root,
        "src/server.rs",
        v1,
        "服务器：监听 8080 端口",
        zhang,
        120,
    );
    let v2 = v1.replace("127.0.0.1:8080", "0.0.0.0:8080");
    dated_commit(root, "src/server.rs", &v2, "服务器：对外网开放", alice, 30);
    let v3 = v2.replace(
        "        handle(stream.unwrap());\n",
        "        let stream = stream.unwrap();\n        log::info!(\"连接 {:?}\", stream.peer_addr());\n        handle(stream);\n",
    );
    dated_commit(root, "src/server.rs", &v3, "记录每个连接的来源", zhang, 1);
}

#[test]
fn blame_annotates_lines_and_jumps_to_the_commit_in_the_log() {
    use crate::app::git::blame::BLAME_W;

    let Some((mut app, root)) = git_app("git-blame", false) else {
        return;
    };
    blame_repo(&root);
    app.git_refresh();
    app.open_path(&root.join("src/server.rs"));
    paint(&mut app);
    let width = app.layout.gutter.w;

    // 打开：行号栏多出一栏 `BLAME_W`；每一行的作者对应到各自的提交。
    assert!(app.run_action(Action::GitBlame));
    paint(&mut app);
    assert_eq!(app.layout.gutter.w, width + BLAME_W);
    let id = app.editor.active().unwrap().id;
    let blame = app.blame_of(id).expect("算好了");
    let summary = |line: usize| blame.commits[blame.lines[line] as usize].summary.clone();
    assert_eq!(summary(0), "服务器：监听 8080 端口");
    assert_eq!(summary(3), "服务器：对外网开放");
    assert_eq!(summary(5), "记录每个连接的来源");

    // 修改一行但不保存：重算后该行标记为「未提交」，其余行的归属不变。
    let at = app.editor.active().unwrap().text().line_start(1);
    app.select(at, at);
    app.run(winc_editor::Command::Insert("// 新加的一行\n".into()));
    paint(&mut app);
    let blame = app.blame_of(id).unwrap();
    assert!(blame.commits[blame.lines[1] as usize].uncommitted);
    assert_eq!(
        blame.commits[blame.lines[4] as usize].summary,
        "服务器：对外网开放"
    );

    // 悬停提示显示提交号和说明；点击在日志里选中那次提交。
    let l = app.layout;
    let y = l.text.y + 4.5 * app.fonts.line_height;
    let x = l.gutter.x + 40.0;
    assert_eq!(app.hover_at(x, y), Hover::Blame(4));
    let tip = app.blame_tip(4).unwrap().1;
    assert!(tip.contains("服务器：对外网开放"), "{tip}");
    click(&mut app, (x, y));
    assert!(app.log_active());
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    let selected = view.selected.map(|i| view.commits[i].subject.clone());
    assert_eq!(selected.as_deref(), Some("服务器：对外网开放"));
    // 日志显示完整的历史，不按该提交筛选。
    assert!(view.query.text.is_empty() && app.git.log.filter.text().is_empty());
    assert!(view.commits.len() > 1);

    // 回到文件再关闭追溯：行号栏恢复原来的宽度。
    app.open_path(&root.join("src/server.rs"));
    assert!(app.run_action(Action::GitBlame));
    paint(&mut app);
    assert_eq!(app.layout.gutter.w, width);
    let _ = std::fs::remove_dir_all(&root);
}

/// 每一行都写日期和作者，同一次提交的行铺同一层底色，相邻的不同提交不同色；未提交的行换成
/// 「已修改」的底色。
#[test]
fn every_line_is_labelled_and_bands_follow_commits() {
    use crate::app::git::blame::UNCOMMITTED_BAND;
    use winc_editor::DocumentId;

    /// 追溯一栏中第 `line` 行的底色，与绘制时的选色规则一致。
    fn band(app: &App, id: DocumentId, line: usize) -> Color {
        let bands = app.blame_bands(id).expect("槽位算好了");
        match bands[line] {
            UNCOMMITTED_BAND => app.palette.diff_modified.word,
            slot => app.palette.blame_bands[usize::from(slot) % app.palette.blame_bands.len()],
        }
    }

    /// 追溯一栏中第 `line` 行右端（文字区之外）的像素。
    fn at(app: &App, line: usize) -> u32 {
        let l = app.layout;
        let doc = app.editor.active().unwrap();
        let lh = app.fonts.line_height;
        let y = l.text.y + (doc.row_of(line) as f64 - doc.scroll_line) as f32 * lh + lh / 2.0;
        let x = l.gutter.x + crate::app::git::blame::BLAME_W - 6.0;
        pixel(app, (x, y))
    }

    /// 追溯一栏中第 `line` 行的文字区里有没有不是底色的像素（即这一行写了字）。
    fn labelled(app: &App, id: DocumentId, line: usize) -> bool {
        let l = app.layout;
        let doc = app.editor.active().unwrap();
        let lh = app.fonts.line_height;
        let width = crate::app::git::blame::BLAME_W;
        let y = l.text.y + (doc.row_of(line) as f64 - doc.scroll_line) as f32 * lh + lh / 2.0;
        let color = band(app, id, line);
        let mut x = l.gutter.x + 10.0;
        while x < l.gutter.x + width - 10.0 {
            if !near(pixel(app, (x, y)), color) {
                return true;
            }
            x += 1.0;
        }
        false
    }

    let Some((mut app, root)) = git_app("git-blame-bands", false) else {
        return;
    };
    blame_repo(&root);
    app.git_refresh();
    app.open_path(&root.join("src/server.rs"));
    paint(&mut app);
    assert!(app.run_action(Action::GitBlame));
    paint(&mut app);
    let id = app.editor.active().unwrap().id;

    {
        let blame = app.blame_of(id).expect("算好了");
        // 第 0、1 行同属第一次提交，第 2、3 行分属前后两次提交。
        assert_eq!(blame.lines[0], blame.lines[1]);
        assert_ne!(blame.lines[2], blame.lines[3]);
        assert!(near(at(&app, 0), band(&app, id, 0)));
        assert!(near(at(&app, 1), band(&app, id, 1)));
        assert!(near(at(&app, 3), band(&app, id, 3)));
        // 同一提交的相邻行同色，相邻的不同提交一定不同色。
        assert_eq!(at(&app, 0), at(&app, 1));
        for line in 0..blame.lines.len() - 1 {
            match blame.lines[line] == blame.lines[line + 1] {
                true => assert_eq!(at(&app, line), at(&app, line + 1), "第 {}", line + 1),
                false => assert_ne!(at(&app, line), at(&app, line + 1), "第 {}", line + 1),
            }
        }
        // 同一次提交的后续行也写日期和作者，不是只有首行。
        assert!(labelled(&app, id, 1), "第 2 行也应写出日期和作者");
    }

    // 改成未提交的一行：底色换成「已修改」，文字换成「未提交」。
    let start = app.editor.active().unwrap().text().line_start(1);
    app.select(start, start);
    app.run(winc_editor::Command::Insert("// 新加的一行\n".into()));
    paint(&mut app);
    let blame = app.blame_of(id).unwrap();
    assert!(blame.commits[blame.lines[1] as usize].uncommitted);
    assert!(near(at(&app, 1), app.palette.diff_modified.word));
    assert!(labelled(&app, id, 1), "未提交的行也应写出说明");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn blame_click_finds_a_commit_older_than_the_first_log_batch() {
    use std::fmt::Write as _;
    use std::io::Write as _;
    use std::process::Stdio;
    use winc_editor::git::log::BATCH;

    let Some((mut app, root)) = git_app("git-blame-deep-log", false) else {
        return;
    };
    blame_repo(&root);
    let head = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    assert!(head.status.success());
    let head = std::str::from_utf8(&head.stdout).unwrap().trim();
    // 一次写入整批空提交，使目标超出首批日志，同时保留原文件的逐行归属。
    let mut history = String::new();
    for i in 0..BATCH {
        let time = 1_800_000_000 + i;
        writeln!(
            history,
            "commit refs/heads/main\ncommitter Test <t@t> {time} +0000\ndata 7\nhistory"
        )
        .unwrap();
        if i == 0 {
            writeln!(history, "from {head}").unwrap();
        }
        history.push('\n');
    }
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
        .write_all(history.as_bytes())
        .unwrap();
    assert!(import.wait().unwrap().success());

    app.git_refresh();
    let path = root.join("src/server.rs");
    app.open_path(&path);
    assert!(app.run_action(Action::GitBlame));
    let target = app.blame_commit(0).unwrap();
    assert_eq!(target.summary, "服务器：监听 8080 端口");

    assert!(app.run_action(Action::GitShowLog));
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.commits.len(), BATCH);
    assert!(view.commits.iter().all(|c| c.oid != target.oid));

    app.open_path(&path);
    paint(&mut app);
    let x = app.layout.gutter.x + 40.0;
    let y = app.layout.text.y + app.fonts.line_height / 2.0;
    assert_eq!(app.hover_at(x, y), Hover::Blame(0));
    click(&mut app, (x, y));

    // 逐批读取到该提交后选中；日志仍是完整的历史，不按该提交筛选。
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.selected_oid(), Some(target.oid.as_str()));
    assert!(view.query.text.is_empty() && app.git.log.filter.text().is_empty());
    assert!(view.commits.len() > BATCH);
    let details = view.details.as_ref().unwrap();
    assert_eq!(details.oid, target.oid);
    assert!(details.files.is_some());
    let _ = std::fs::remove_dir_all(&root);
}

/// 保存 `git blame` 算不了的文件（未跟踪、被忽略、不在仓库里）后不留下过了时刻的重算；已跟踪
/// 且已有追溯结果的文件保存后立即重算。
#[test]
fn saving_reblames_only_files_git_can_blame() {
    let Some((mut app, root)) = git_app("git-blame-saved", false) else {
        return;
    };
    blame_repo(&root);
    std::fs::write(root.join(".gitignore"), "*.log\n").unwrap();
    std::fs::write(root.join("run.log"), "x\n").unwrap();
    std::fs::write(root.join("src/draft.rs"), "x\n").unwrap();
    let outside = root.with_file_name("git-blame-saved-outside.rs");
    std::fs::write(&outside, "x\n").unwrap();
    app.git_refresh();
    app.poll_git();
    let edit_and_save = |app: &mut App, path: &Path| {
        app.open_path(path);
        paint(app);
        app.select(0, 0);
        app.run(winc_editor::Command::Insert("// 改\n".into()));
        paint(app);
        assert!(app.run_action(Action::Save));
        app.poll_blame();
        let now = Instant::now();
        app.blame_tick(now).filter(|&at| at <= now)
    };
    let unblamed = [
        root.join("src/draft.rs"),
        root.join("run.log"),
        outside.clone(),
    ];
    for path in unblamed {
        assert_eq!(edit_and_save(&mut app, &path), None, "{path:?}");
    }

    // 已跟踪的文件：不等停止输入就按保存的内容重算，不再留着重算的时刻。
    let server = root.join("src/server.rs");
    assert_eq!(edit_and_save(&mut app, &server), None);
    let id = app.editor.active().unwrap().id;
    let blame = app.blame_of(id).expect("算好了");
    assert!(blame.commits[blame.lines[0] as usize].uncommitted);
    assert_eq!(app.blame_tick(Instant::now()), None);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_file(&outside);
}

/// 所选代码的历史：只列出改过这几行的提交；前面有未提交的新增行时，行号先换算成 `HEAD`
/// 中的行号再查。
#[test]
fn the_history_of_selected_lines_lists_only_their_commits() {
    let Some((mut app, root)) = git_app("git-lines-history", false) else {
        return;
    };
    blame_repo(&root);
    app.git_refresh();
    app.open_path(&root.join("src/server.rs"));
    // 前面插入两行（不保存）：原来的第 4 行（监听地址）现在是第 6 行。
    app.select(0, 0);
    app.run(winc_editor::Command::Insert("// 一\n// 二\n".into()));
    paint(&mut app);
    let text = app.editor.active().unwrap().text();
    let (from, to) = (text.line_start(5), text.line_start(6) - 1);
    app.select(from, to);
    // 从编辑区的右键菜单选「显示所选代码的历史」。
    let id = app.editor.active().unwrap().id;
    let target = crate::app::input::context_menu::MenuTarget::Editor(id);
    app.open_context_menu(target, (0.0, 0.0));
    let action = Action::GitSelectionHistory;
    app.run_menu_command(crate::app::MenuCommand::GitAction(action));
    assert!(app.log_active());
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.query.lines, Some((4, 4)));
    let subjects: Vec<&str> = view.commits.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(subjects, ["服务器：对外网开放", "服务器：监听 8080 端口"]);
    let title = app
        .editor
        .active()
        .unwrap()
        .title
        .clone()
        .unwrap_or_default();
    assert!(title.starts_with("server.rs:4–4"), "{title}");
    let _ = std::fs::remove_dir_all(&root);
}

/// 悬停在行尾当前行追溯标注上时异步读取完整提交说明并显示详情提示，点击后跳转到日志中的提交。
/// 仅开启当前行追溯即可生效，未提交的行不显示提示且点击无效果。
#[test]
fn inline_blame_hover_shows_full_commit_and_click_opens_log() {
    let Some((mut app, root)) = git_app("git-inline-blame-hover", false) else {
        return;
    };
    let who = ("Alice Chen", "alice@example.com");
    let body = "改用全网卡地址监听\n\n方便容器环境直接转发请求";
    dated_commit(
        &root,
        "src/server.rs",
        "fn main() {\n    let addr = \"0.0.0.0:8080\";\n}\n",
        body,
        who,
        1,
    );
    app.git_refresh();
    app.open_path(&root.join("src/server.rs"));
    paint(&mut app);
    assert_eq!(app.blame_width(), 0.0);

    let line_start = app.editor.active().unwrap().text().line_start(1);
    app.select(line_start, line_start);
    paint(&mut app);
    let (rect, hit_line) = app.hits.inline_blame.expect("行尾追溯标注已记录命中区");
    assert_eq!(hit_line, 1);

    let cx = rect.x + rect.w / 2.0;
    let cy = rect.y + rect.h / 2.0;
    assert_eq!(app.hover_at(cx, cy), Hover::InlineBlame(1));
    app.on_mouse_move(cx, cy);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Pointer);
    paint(&mut app);

    let commit = app.blame_commit(1).expect("该行有提交");
    let (_, tip) = app.inline_blame_tip(1).expect("悬停提示可用");
    assert!(tip.contains("改用全网卡地址监听"), "{tip}");
    assert!(tip.contains("方便容器环境直接转发请求"), "{tip}");
    assert!(tip.contains("Alice Chen"), "{tip}");
    assert!(tip.contains(&commit.oid), "{tip}");
    assert_eq!(commit.oid.len(), 40);
    let abs = crate::app::git::log::local_text(commit.time, commit.offset);
    assert!(tip.contains(&abs), "{tip}");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let rel = crate::app::git::blame::blame_time(&commit, now);
    assert!(tip.contains(&rel), "{tip}");

    // 点击标注跳转到日志并选中该提交。
    click(&mut app, (cx, cy));
    assert!(app.log_active());
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.selected_oid(), Some(commit.oid.as_str()));

    // 回到文件并编辑为未提交的行：不显示标注的点击区域和提示。
    app.open_path(&root.join("src/server.rs"));
    let pos = app.editor.active().unwrap().text().line_start(1);
    app.select(pos, pos);
    app.run(winc_editor::Command::Insert("// 未提交\n".into()));
    paint(&mut app);
    let pos = app.editor.active().unwrap().text().line_start(1);
    app.select(pos, pos);
    paint(&mut app);
    assert_eq!(app.hits.inline_blame, None);
    assert_eq!(app.inline_blame_tip(1), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// 截图：逐行追溯（`blame-light`、`blame-dark`）。
#[test]
#[ignore]
fn shoot_blame() {
    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let Some((mut app, root)) = git_app_in(&format!("git-blame-shot-{theme}"), false, dark)
        else {
            return;
        };
        blame_repo(&root);
        app.git_refresh();
        app.open_path(&root.join("src/server.rs"));
        app.run_action(Action::GitBlame);
        let at = app.editor.active().unwrap().text().line_start(1);
        app.select(at, at);
        app.run(winc_editor::Command::Insert(
            "// TODO：限制并发连接数\n".into(),
        ));
        paint(&mut app);
        // 鼠标停在第 7 行（「记录每个连接的来源」）上，提示已显示。
        let l = app.layout;
        let y = l.text.y + 6.5 * app.fonts.line_height;
        app.on_mouse_move(l.gutter.x + 40.0, y);
        app.overlays.tooltip.since = Some(
            std::time::Instant::now()
                - crate::theme::TOOLTIP_DELAY
                - crate::app::animation::TOOLTIP_FADE,
        );
        shoot(&mut app, &format!("blame-{theme}"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
