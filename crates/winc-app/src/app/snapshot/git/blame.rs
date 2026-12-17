//! 逐行追溯的测试：行号栏标注、未提交的行、悬停提示与跳到日志中的提交。

use super::*;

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

#[test]
fn wheel_over_blame_card_does_not_scroll_editor_or_dismiss() {
    use winit::event::{MouseScrollDelta, TouchPhase};

    let Some((mut app, root)) = git_app_in("git-blame-wheel", false, false) else {
        return;
    };
    blame_repo(&root);
    app.git_refresh();
    app.open_path(&root.join("src/server.rs"));
    let end = app.editor.active().unwrap().text().end_pos();
    app.select(end, end);
    let padding: String = (0..80).map(|i| format!("// line {i}\n")).collect();
    app.run(winc_editor::Command::Insert(padding));
    let at = app.editor.active().unwrap().text().line_start(6);
    app.select(at, at);
    for _ in 0..50 {
        paint(&mut app);
        if app.hits.inline_blame.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let (inline_rect, _) = app.hits.inline_blame.expect("inline blame hit");
    app.on_mouse_move(
        inline_rect.x + inline_rect.w * 0.5,
        inline_rect.y + inline_rect.h * 0.5,
    );
    app.overlays.tooltip.since = Some(
        std::time::Instant::now()
            - crate::theme::BLAME_HOVER_DELAY
            - crate::app::animation::TOOLTIP_FADE,
    );
    paint(&mut app);

    let l = app.layout;
    let card = app.hits.blame_card.expect("blame card hit").card;
    let inside_x = card.x + card.w * 0.5;
    let inside_y = card.y + card.h * 0.5;
    let before = app.editor.active().unwrap().scroll_line;

    app.on_mouse_move(inside_x, inside_y);
    app.on_wheel_event(
        MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.0, -40.0)),
        TouchPhase::Started,
    );
    app.on_wheel_event(
        MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.0, -40.0)),
        TouchPhase::Moved,
    );
    app.on_wheel(MouseScrollDelta::LineDelta(0.0, -3.0));

    assert_eq!(app.editor.active().unwrap().scroll_line, before);
    assert!(app.overlays.tooltip.since.is_some());

    let outside_x = l.text.x + l.text.w * 0.5;
    let outside_y = l.text.y + l.text.h - 20.0;
    assert!(!card.contains(outside_x, outside_y));
    app.on_mouse_move(outside_x, outside_y);
    app.on_wheel_event(
        MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.0, -40.0)),
        TouchPhase::Started,
    );

    assert!(app.editor.active().unwrap().scroll_line > before);
    assert!(app.overlays.tooltip.since.is_none());

    let _ = std::fs::remove_dir_all(&root);
}
