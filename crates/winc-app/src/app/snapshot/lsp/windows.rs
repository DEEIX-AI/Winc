//! 多个窗口共用语言服务器进程的测试：同一工作区只启动一个进程，诊断、应答和编辑请求交给对应的
//! 窗口；关闭窗口、停止服务器、关闭模块和退出时按使用情况关闭进程。

use crate::winc::{Winc, WindowKey};

use super::*;

/// 一个 Cargo 工作区及为每个打开的文档发布诊断的测试服务器。
struct Workspace {
    /// 工作区根目录，其中有 `short.rs` 和成员 `crates/core`。
    dir: PathBuf,
    /// 服务器收到的消息记录。
    trace: PathBuf,
    /// 配置中的服务器命令。
    command: String,
    /// 以工作区根目录为根的服务器。
    key: ServerKey,
}

/// 创建工作区 `name`：根目录的 `Cargo.toml` 声明成员 `crates/*`，成员 `core` 中有 `src/lib.rs`。
fn workspace(name: &str) -> Workspace {
    let dir = sample_folder(name);
    std::fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\n",
    )
    .unwrap();
    let member = dir.join("crates/core");
    std::fs::create_dir_all(member.join("src")).unwrap();
    std::fs::write(member.join("Cargo.toml"), "[package]\nname = \"core\"\n").unwrap();
    std::fs::write(member.join("src/lib.rs"), "fn member() {}\n").unwrap();
    let script = dir.join("fake-ls");
    let trace = dir.join("messages.jsonl");
    winc_backend::testing::write_script(&script, SERVER);
    let uri = winc_lsp::file_uri(&dir.join("short.rs")).unwrap();
    let command = format!(
        "\"{}\" \"{uri}\" \"{}\" every",
        script.display(),
        trace.display()
    );
    let key = ServerKey {
        root: dir.clone(),
        program: script,
        args: vec![uri.into(), trace.clone().into_os_string(), "every".into()],
        options: None,
        user_options: None,
        env: Vec::new(),
    };
    Workspace {
        dir,
        trace,
        command,
        key,
    }
}

/// 加入一个开着目录 `folder` 和其中文件 `file` 的窗口，语言服务器模块开启并使用测试命令。
fn window(winc: &mut Winc, ws: &Workspace, folder: &Path, file: &Path) -> WindowKey {
    let key = winc.add_detached(blank_app(false));
    let app = winc.app(key);
    app.config.lsp_enabled = Some(true);
    (app.config.lsp_commands).insert("rust".into(), vec![ws.command.clone()]);
    app.open_path(folder);
    app.open_path(file);
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    key
}

/// 两个窗口：`a` 开着工作区根目录并已启动服务器，`b` 开着成员目录中的文件，两者的文档都已
/// 收到诊断。
fn shared_windows(name: &str) -> (Winc, Workspace, WindowKey, WindowKey) {
    let ws = workspace(name);
    let mut winc = Winc::new(None, None);
    let a = window(&mut winc, &ws, &ws.dir, &ws.dir.join("short.rs"));
    winc.app(a).enable_lsp(ws.key.clone());
    wait(&mut winc, |winc| diagnosed(winc.app(a)));
    let member = ws.dir.join("crates/core");
    let b = window(&mut winc, &ws, &member, &member.join("src/lib.rs"));
    wait(&mut winc, |winc| diagnosed(winc.app(b)));
    (winc, ws, a, b)
}

/// 交给各窗口协议事件，直到条件满足。
fn wait(winc: &mut Winc, mut done: impl FnMut(&mut Winc) -> bool) {
    let until = Instant::now() + TIMEOUT;
    loop {
        winc.poll_lsp_for_test();
        if done(winc) {
            return;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 当前文档是否已收到测试服务器的两条诊断。
fn diagnosed(app: &App) -> bool {
    app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
}

/// 停止全部服务器，等到进程退出后删除样本。
fn finish(mut winc: Winc, ws: Workspace) {
    for key in winc.keys() {
        winc.app(key).stop_all_lsp();
    }
    wait(&mut winc, |winc| !winc.lsp_running_for_test());
    drop(winc);
    std::fs::remove_dir_all(ws.dir).unwrap();
}

#[test]
fn windows_on_one_workspace_share_one_server() {
    let (mut winc, ws, a, b) = shared_windows("lsp-windows-share");
    // 成员目录自身的根是成员；运行中的同一命令的服务器的根包含该文件，直接使用，不给出启用提示。
    let id = winc.app(b).editor.active().unwrap().id;
    assert_eq!(winc.app(b).lsp_probed_server(id), Some(&ws.key));
    assert!(winc.app(b).notices.top().is_none());
    assert_eq!(starts(&ws.trace), 1);
    assert!(diagnosed(winc.app(a)));
    // 进度属于服务器，两个窗口的状态栏相同。
    for key in [a, b] {
        assert_eq!(winc.app(key).lsp_status().as_deref(), Some("fake-ls · 45%"));
    }
    finish(winc, ws);
}

/// 返回服务器收到的打开和关闭通知中涉及 `uri` 的方法，按收到的顺序。
fn opened_and_closed(trace: &Path, uri: &str) -> Vec<String> {
    let frames = std::fs::read_to_string(trace).unwrap_or_default();
    let frames = frames.lines().filter(|line| line.contains(uri));
    let frames = frames.filter_map(|line| {
        let json = winc_config::Json::parse(line)?;
        Some(json.get("method")?.as_str()?.to_owned())
    });
    let open_close = |m: &String| m == "textDocument/didOpen" || m == "textDocument/didClose";
    frames.filter(open_close).collect()
}

#[test]
fn a_file_open_in_two_windows_is_served_in_one_and_handed_over_on_close() {
    let ws = workspace("lsp-windows-same-file");
    let mut winc = Winc::new(None, None);
    let file = ws.dir.join("short.rs");
    let a = window(&mut winc, &ws, &ws.dir, &file);
    winc.app(a).enable_lsp(ws.key.clone());
    wait(&mut winc, |winc| diagnosed(winc.app(a)));
    // 没有打开目录的窗口打开同一工作区中的同一文件。
    let b = winc.add_detached(blank_app(false));
    let app = winc.app(b);
    app.config.lsp_enabled = Some(true);
    (app.config.lsp_commands).insert("rust".into(), vec![ws.command.clone()]);
    app.open_path(&file);
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    winc.settle_for_test();

    let uri = winc_lsp::file_uri(&file).unwrap();
    assert_eq!(opened_and_closed(&ws.trace, &uri), ["textDocument/didOpen"]);
    let app = winc.app(b);
    assert!(!app.editor.active().unwrap().lsp_attached());
    assert_eq!(
        app.lsp_status(),
        Some(t!("lsp-elsewhere-short", server = "fake-ls"))
    );
    assert_eq!(app.lsp_status_tip().as_deref(), Some(t!("lsp-elsewhere")));
    // 未向服务器打开该文件的窗口不能就地重命名，只提示无法重命名。
    app.show_lsp_rename();
    assert!(!app.lsp_renaming());
    let hint = (app.jumps.name_hint.as_ref()).map(|hint| hint.text.as_str());
    assert_eq!(hint, Some(t!("lsp-rename-unavailable")));

    // 第一个窗口关闭该文档后，第二个窗口中的文档以其当前文本重新打开。
    winc.app(b).run(winc_editor::Command::Insert("x".into()));
    let ida = winc.app(a).editor.active().unwrap().id;
    winc.app(a).close_documents(&[ida]);
    winc.settle_for_test();
    assert!(winc.app(b).editor.active().unwrap().lsp_attached());
    wait(&mut winc, |winc| diagnosed(winc.app(b)));
    let calls = opened_and_closed(&ws.trace, &uri);
    assert_eq!(
        calls,
        [
            "textDocument/didOpen",
            "textDocument/didClose",
            "textDocument/didOpen"
        ]
    );
    let frames = std::fs::read_to_string(&ws.trace).unwrap();
    assert!(frames.contains(r#""text":"xfn main()"#), "{frames}");
    finish(winc, ws);
}

#[test]
fn edits_to_files_open_in_another_window_are_refused_even_when_not_attached() {
    let ws = workspace("lsp-windows-unattached-edit");
    let mut winc = Winc::new(None, None);
    let file = ws.dir.join("short.rs");
    let a = window(&mut winc, &ws, &ws.dir, &file);
    winc.app(a).enable_lsp(ws.key.clone());
    wait(&mut winc, |winc| diagnosed(winc.app(a)));
    // 第二个窗口打开重命名会修改的文本文件：该文件不由语言服务器提供功能。
    let b = winc.add_detached(blank_app(false));
    let other = ws.dir.join("a.txt");
    winc.app(b).open_path(&other);
    winc.app(b).run(winc_editor::Command::Insert("x".into()));
    winc.settle_for_test();
    assert!(!winc.app(b).editor.active().unwrap().lsp_attached());

    let app = winc.app(a);
    app.jump_to(0, 5, 0);
    app.show_lsp_rename();
    wait(&mut winc, |winc| winc.app(a).lsp_renaming());
    winc.app(a)
        .run(winc_editor::Command::Insert("renamed".into()));
    winc.app(a).commit_lsp_rename();
    let failed = |app: &App| {
        (app.jumps.name_hint.as_ref()).is_some_and(|hint| hint.text == t!("lsp-edit-failed"))
    };
    wait(&mut winc, |winc| failed(winc.app(a)));
    let text = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };
    assert!(text(winc.app(a)).starts_with("fn main("));
    assert_eq!(winc.app(a).editor.documents.len(), 1);
    assert!(text(winc.app(b)).starts_with("xfn main("));
    finish(winc, ws);
}

#[test]
fn external_dependency_sources_reuse_the_running_server_without_spawning_another() {
    let outside = sample_folder("lsp-windows-ext-deps");
    let dep_dir = outside.join(".cargo/registry/src/pkg-1/src");
    let dep_a = dep_dir.join("dep_a.rs");
    let dep_b = outside
        .join("Library/Caches/dep-cache/sources/pkg")
        .join("dep_b.rs");
    let other_proj = outside.join("other-project");
    std::fs::create_dir_all(&dep_dir).unwrap();
    std::fs::create_dir_all(dep_b.parent().unwrap()).unwrap();
    std::fs::create_dir_all(&other_proj).unwrap();
    std::fs::write(
        outside.join(".cargo/registry/src/pkg-1/Cargo.toml"),
        "[package]\nname = \"pkg\"\n",
    )
    .unwrap();
    std::fs::write(&dep_a, "fn dep_a() {}\n").unwrap();
    std::fs::write(&dep_b, "fn dep_b() {}\n").unwrap();
    std::fs::write(
        other_proj.join("Cargo.toml"),
        "[package]\nname = \"other\"\n",
    )
    .unwrap();
    let other_file = other_proj.join("other.rs");
    std::fs::write(&other_file, "fn other() {}\n").unwrap();

    let ws = workspace("lsp-windows-ext-main");
    let mut winc = Winc::new(None, None);
    // 未启动任何工作区服务器时，打开外部依赖缓存目录既不弹窗提示也不会自动新起进程。
    let pre = winc.add_detached(blank_app(false));
    {
        let app = winc.app(pre);
        app.config.lsp_enabled = Some(true);
        (app.config.lsp_commands).insert("rust".into(), vec![ws.command.clone()]);
        app.open_path(&dep_a);
        let pre_id = app.editor.active().unwrap().id;
        app.probe_lsp(pre_id, false);
        assert!(app.notices.cards().is_empty());
        assert!(!app.reoffer_lsp(pre_id));
    }
    assert!(!winc.lsp_running_for_test());

    // 启动工作区主服务器后，已打开和后续打开的依赖缓存源码（同窗口及跨窗口）均复用该服务器。
    let a = window(&mut winc, &ws, &ws.dir, &ws.dir.join("short.rs"));
    winc.app(a).enable_lsp(ws.key.clone());
    wait(&mut winc, |winc| diagnosed(winc.app(a)));

    let pre_id = winc.app(pre).editor.active().unwrap().id;
    winc.app(pre).track_lsp();
    wait(&mut winc, |winc| {
        winc.app(pre).lsp_probed_server(pre_id) == Some(&ws.key)
            && winc.app(pre).editor.active().unwrap().lsp_attached()
    });

    winc.app(a).open_path(&dep_b);
    let dep_b_id = winc.app(a).editor.active().unwrap().id;
    winc.app(a).probe_lsp(dep_b_id, false);
    wait(&mut winc, |winc| {
        winc.app(a).lsp_probed_server(dep_b_id) == Some(&ws.key)
            && winc.app(a).editor.active().unwrap().lsp_attached()
    });
    assert_eq!(starts(&ws.trace), 1);

    // 独立外部项目仍保留自己的根目录与启用提示，不会误复用工作区服务器。
    winc.app(a).open_path(&other_file);
    let other_id = winc.app(a).editor.active().unwrap().id;
    winc.app(a).probe_lsp(other_id, false);
    let own_other = ServerKey {
        root: other_proj.clone(),
        ..ws.key.clone()
    };
    assert_eq!(winc.app(a).lsp_probed_server(other_id), Some(&own_other));
    assert_eq!(starts(&ws.trace), 1);

    winc.app(pre).request_close_window();
    winc.settle_for_test();
    std::fs::remove_dir_all(outside).unwrap();
    finish(winc, ws);
}
