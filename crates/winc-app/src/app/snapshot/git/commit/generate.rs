//! 生成提交信息的测试：按钮随开关显示；未开启或未设置模型时的提示；结果填入信息框并可撤销；
//! 发送给模型的内容包含改动和未跟踪的文件；失败时的提示；密钥不显示明文；超时时间的调整。

use super::*;

/// 改动、未跟踪的文件和最近的提交发送给模型；回答填入信息框、焦点不动，撤销后恢复原有内容。
/// 没有 `curl` 或配置了代理（请求无法到达本机的临时服务端）时跳过。
#[test]
fn the_generated_message_fills_the_box_and_can_be_undone() {
    use std::io::{BufRead, BufReader, Read, Write};

    let curl = crate::web::curl();
    if Command::new("curl").arg("--version").output().is_err()
        || winc_editor::proxy::configured(&curl)
    {
        return;
    }
    let Some((mut app, root)) = git_app("git-generate-fill", false) else {
        return;
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = n.trim().parse().unwrap();
            }
            if line.trim().is_empty() {
                break;
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let json = r#"{"choices":[{"message":{"content":"```\nfeat: 加入入口\n\n说明\n```"}}]}"#;
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
            json.len()
        );
        (&stream).write_all(reply.as_bytes()).unwrap();
        String::from_utf8(body).unwrap()
    });
    app.config.ai_base_url = Some(format!("http://127.0.0.1:{port}/v1"));
    app.config.ai_model = Some("m".into());
    app.config.git_generate_commit_message = Some(true);
    app.run_action(Action::ShowCommit);
    let paths: Vec<PathBuf> = (app.git.status.iter())
        .flat_map(|s| &s.entries)
        .map(|e| e.path.clone())
        .collect();
    app.set_commit_checked(&paths, true);
    app.git.commit.message.set_text("草稿");
    app.focus = Focus::Editor;

    app.run_action(Action::GitGenerateCommitMessage);
    app.poll_commit();
    assert!(!app.git.commit.generating.running());
    assert_eq!(app.git.commit.message.text(), "feat: 加入入口\n\n说明");
    // 结果到达时不移动焦点：生成期间可能已经在别处输入。
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.git.commit.message.undo());
    assert_eq!(app.git.commit.message.text(), "草稿");

    let body = winc_config::Json::parse(&server.join().unwrap()).unwrap();
    let messages = body.get("messages").and_then(winc_config::Json::as_array);
    let input = messages.unwrap()[1].get("content").and_then(|c| c.as_str());
    let input = input.unwrap();
    assert!(input.contains("- first"), "{input}");
    assert!(input.contains("+++ b/src/main.rs"), "{input}");
    assert!(
        input.contains("diff --git a/src/new.rs b/src/new.rs\nnew file"),
        "{input}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// 未选择任何更改时提示并且不发送请求；请求失败时提示原因，信息框的内容不变。
#[test]
fn failures_and_empty_commits_are_reported() {
    let Some((mut app, root)) = git_app("git-generate-failure", false) else {
        return;
    };
    // 1 号端口没有服务：连接被拒绝；配置了代理时由代理返回错误。
    app.config.ai_base_url = Some("http://127.0.0.1:1/v1".into());
    app.config.ai_model = Some("m".into());
    app.config.git_generate_commit_message = Some(true);
    app.run_action(Action::ShowCommit);
    let paths: Vec<PathBuf> = (app.git.status.iter())
        .flat_map(|s| &s.entries)
        .map(|e| e.path.clone())
        .collect();
    app.set_commit_checked(&paths, false);
    app.git.commit.message.set_text("草稿");
    app.run_action(Action::GitGenerateCommitMessage);
    assert_eq!(app.notices.text(), Some("请先选择要提交的更改"));
    assert!(!app.git.commit.generating.running());

    app.set_commit_checked(&paths, true);
    app.run_action(Action::GitGenerateCommitMessage);
    app.poll_commit();
    let notice = app.notices.text().map(str::to_owned).unwrap_or_default();
    assert!(notice.starts_with("无法生成提交信息"), "{notice}");
    assert_eq!(app.git.commit.message.text(), "草稿");
    assert!(!app.git.commit.generating.running());
    let _ = std::fs::remove_dir_all(&root);
}

/// 设置中的密钥：输入框不显示明文，确认后写入配置。
#[test]
fn the_api_key_is_masked_in_settings() {
    let mut app = blank_app(false);
    app.settings_start_editing(Setting::AiApiKey);
    let masked = matches!(&app.settings.editing, Some((_, field)) if field.is_masked());
    assert!(masked);
    app.edit_field(|f| f.insert("sk-1234567890abcd"));
    app.settings_commit_field();
    assert_eq!(app.config.ai_api_key.as_deref(), Some("sk-1234567890abcd"));
    assert!(app.settings.editing.is_none());
}
