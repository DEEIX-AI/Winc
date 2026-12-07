//! 插件代码片段的补全、面板、快捷键、热重载和停用测试。

use std::time::{Duration, Instant};

use winc_backend::fs;
use winc_core::Selection;
use winc_lsp::{Completion, CompletionItem, PositionEncoding};
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::*;
use crate::app::lsp::ServerKey;
use crate::app::lsp::hover::HoverKind;
use crate::app::preview::markdown::suggest::Hit;
use crate::keymap::{Action, parse_spec};

const VERSION: &str = "1.0.0";

fn enable(app: &mut App, ids: &[&str], catalog: Arc<PluginCatalog>) {
    app.config.plugins_enabled = Some(true);
    for id in ids {
        app.config.plugins_active.insert((*id).to_owned(), true);
        let development = catalog.development_folder(id);
        let key = winc_config::ApprovalKey { id, development };
        app.state.approve_plugin(key, VERSION, &[]);
    }
    app.receive_plugins(Some(catalog));
}

fn doc_text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

fn selection_ranges(app: &App) -> Vec<(usize, usize)> {
    app.editor
        .active()
        .unwrap()
        .selections()
        .0
        .iter()
        .map(|s| (s.from(), s.to()))
        .collect()
}

fn completion_labels(app: &App) -> Vec<String> {
    app.preview
        .markdown
        .suggest
        .hits
        .iter()
        .filter_map(|hit| match hit {
            Hit::LanguageServer(row) => Some(row.label.clone()),
            _ => None,
        })
        .collect()
}

fn press_key(app: &mut App, name: NamedKey) {
    app.pointer.modifiers = ModifiersState::empty();
    assert!(app.snippet_key(&Key::Named(name)));
}

#[test]
fn plugin_snippets_completion_without_server_replaces_prefix_and_previews_doc() {
    let dir = search_folder("plugin-snippets-completion");
    let root = dir.join("plugins");
    manifest(
        &root,
        "rusty",
        r#"{
            "id": "rusty",
            "name": "Rust Snippets",
            "version": "1.0.0",
            "winc": ">=0.2.0",
            "contributes": {
                "snippets": [
                    { "language": "rust", "path": "snippets/rust.json" },
                    { "language": "*", "path": "snippets/all.json" }
                ]
            }
        }"#,
    );
    fs::create_dir_all(root.join("rusty/snippets")).unwrap();
    fs::write(
        root.join("rusty/snippets/rust.json"),
        br#"{
            "Helper Function": {
                "prefix": ["fnx", "func"],
                "body": ["fn ${1:name}() {", "\t$0", "}"],
                "description": "Define a helper function"
            }
        }"#,
    )
    .unwrap();
    fs::write(
        root.join("rusty/snippets/all.json"),
        br#"{
            "Todo Note": {
                "prefix": "todo",
                "body": "// TODO: ${1:item}$0",
                "description": "Global todo"
            },
            "Python Only": {
                "prefix": "pydef",
                "body": "def ${1:name}():\n\t$0",
                "scope": "python"
            }
        }"#,
    )
    .unwrap();

    let file = dir.join("main.rs");
    fs::write(&file, b"").unwrap();
    let mut app = app_with(&file, false);
    enable(
        &mut app,
        &["rusty"],
        Arc::new(PluginCatalog::load(root, &[], || true)),
    );
    app.close_settings();
    let now = Instant::now();
    app.lsp_feature_tick(now);

    app.run(Command::Insert("f".into()));
    let wake = app.lsp_feature_tick(now + Duration::from_millis(10));
    assert!(wake.is_some());
    app.lsp_feature_tick(now + Duration::from_secs(1));
    assert_eq!(completion_labels(&app), ["fnx", "func"]);
    let Hit::LanguageServer(first) = &app.preview.markdown.suggest.hits[0] else {
        panic!("expected completion row");
    };
    assert_eq!(first.kind, Some(15));
    assert_eq!(first.detail, t!("completion-kind-snippet"));
    assert_eq!(first.suffix, " Helper Function");

    let (lines, _) = app.lsp_completion_doc().expect("snippet doc preview");
    assert_eq!(lines[0].text, "Define a helper function");
    assert_eq!(lines[0].kind, HoverKind::Text);
    assert!(lines[1].is_rule());
    assert_eq!(lines[2].text, "fn name() {");
    assert!(matches!(lines[2].kind, HoverKind::Code { .. }));

    // 继续输入后仅按前缀在索引中筛选。
    app.run(Command::Insert("n".into()));
    app.lsp_feature_tick(now + Duration::from_secs(2));
    assert_eq!(completion_labels(&app), ["fnx"]);

    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Tab)));
    assert_eq!(doc_text(&app), "fn name() {\n    \n}");
    assert_eq!(selection_ranges(&app), [(3, 7)]);
    press_key(&mut app, NamedKey::Tab);
    assert_eq!(selection_ranges(&app), [(16, 16)]);
    assert!(app.snippet.is_none());

    // 通配符片段生效，而按 `scope` 限定的 Python 片段不出现在 Rust 中。
    app.run(Command::Insert("\nt".into()));
    app.show_lsp_completion();
    assert_eq!(completion_labels(&app), ["todo"]);
    app.dismiss_lsp_completion();
    app.run(Command::Insert("\npy".into()));
    app.show_lsp_completion();
    assert!(app.preview.markdown.suggest.hits.is_empty());

    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_snippet_prefixes_with_hyphens_stay_listed_and_replace_the_whole_prefix() {
    let dir = search_folder("plugin-snippets-hyphen");
    let root = dir.join("plugins");
    manifest(
        &root,
        "compose",
        r#"{
            "id": "compose",
            "name": "Compose Snippets",
            "version": "1.0.0",
            "winc": ">=0.2.0",
            "contributes": {
                "snippets": [{ "language": "*", "path": "snippets/all.json" }]
            }
        }"#,
    );
    fs::create_dir_all(root.join("compose/snippets")).unwrap();
    fs::write(
        root.join("compose/snippets/all.json"),
        br#"{
            "Service": { "prefix": "compose-service", "body": "services:$0" },
            "Size": { "prefix": "size", "body": "size: $0" }
        }"#,
    )
    .unwrap();

    let file = dir.join("compose.txt");
    fs::write(&file, b"").unwrap();
    let mut app = app_with(&file, false);
    enable(
        &mut app,
        &["compose"],
        Arc::new(PluginCatalog::load(root, &[], || true)),
    );
    app.close_settings();
    let now = Instant::now();
    app.lsp_feature_tick(now);

    app.run(Command::Insert("compose".into()));
    app.lsp_feature_tick(now + Duration::from_millis(10));
    app.lsp_feature_tick(now + Duration::from_secs(1));
    assert_eq!(completion_labels(&app), ["compose-service"]);
    for (step, text) in ["-", "s"].into_iter().enumerate() {
        app.run(Command::Insert(text.into()));
        app.lsp_feature_tick(now + Duration::from_secs(2 + step as u64));
        assert_eq!(completion_labels(&app), ["compose-service"]);
    }
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Tab)));
    assert_eq!(doc_text(&app), "services:");

    // 不能组成片段前缀时，`-` 之后的部分单独匹配。
    app.run(Command::Insert(" font-si".into()));
    app.show_lsp_completion();
    assert_eq!(completion_labels(&app), ["size"]);
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Tab)));
    assert_eq!(doc_text(&app), "services: font-size: ");

    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_snippets_merge_with_lsp_completion() {
    let dir = search_folder("plugin-snippets-lsp-merge");
    let root = dir.join("plugins");
    manifest(
        &root,
        "rusty",
        r#"{
            "id": "rusty",
            "name": "Rust Snippets",
            "version": "1.0.0",
            "winc": ">=0.2.0",
            "contributes": {
                "snippets": [{ "language": "rust", "path": "snippets/rust.json" }]
            }
        }"#,
    );
    fs::create_dir_all(root.join("rusty/snippets")).unwrap();
    fs::write(
        root.join("rusty/snippets/rust.json"),
        br#"{
            "Main Body": {
                "prefix": "main_snip",
                "body": "fn main() {\n\t${1:todo!()}\n}",
                "description": "Main entry"
            }
        }"#,
    )
    .unwrap();

    let file = dir.join("main.rs");
    fs::write(&file, b"main").unwrap();
    let mut app = app_with(&file, false);
    app.select(4, 4);
    enable(
        &mut app,
        &["rusty"],
        Arc::new(PluginCatalog::load(root, &[], || true)),
    );
    app.close_settings();

    let server = ServerKey {
        root: dir.clone(),
        program: PathBuf::from("fake-ls"),
        args: Vec::new(),
        options: None,
        user_options: None,
        env: Vec::new(),
    };
    let lsp_item = |label: &str| {
        let mut item = CompletionItem::default();
        item.label = label.to_owned();
        item.kind = Some(3);
        item
    };
    app.lsp_completion_result(vec![(
        server,
        PositionEncoding::Utf16,
        Completion {
            incomplete: false,
            items: vec![lsp_item("main_other"), lsp_item("mainland")],
        },
    )]);
    assert_eq!(
        completion_labels(&app),
        ["main_other", "mainland", "main_snip"]
    );

    // 继续输入后服务器候选与插件片段一并按前缀收窄。
    app.run(Command::Insert("_".into()));
    let now = Instant::now();
    app.lsp_feature_tick(now);
    assert_eq!(completion_labels(&app), ["main_other", "main_snip"]);

    // 选中插件片段后显示预览，接受时替换已输入的前缀。
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::ArrowDown)));
    app.lsp_feature_tick(now + Duration::from_millis(10));
    let (lines, _) = app.lsp_completion_doc().expect("merged snippet doc");
    assert_eq!(lines[0].text, "Main entry");
    assert!(app.suggest_key(&Key::Named(NamedKey::Tab)));
    assert_eq!(doc_text(&app), "fn main() {\n    todo!()\n}");
    assert_eq!(selection_ranges(&app), [(16, 23)]);

    // 服务器没有应答时，插件片段仍可独立列出。
    app.select(0, doc_text(&app).chars().count());
    app.run(Command::Insert("main".into()));
    app.lsp_completion_result(Vec::new());
    assert_eq!(completion_labels(&app), ["main_snip"]);

    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_snippets_palette_inserts_at_every_cursor_with_selected_text_and_shows_empty_state() {
    let dir = search_folder("plugin-snippets-palette");
    let root = dir.join("plugins");
    manifest(
        &root,
        "md",
        r#"{
            "id": "acme.md",
            "name": "Markdown Kit",
            "version": "1.0.0",
            "winc": ">=0.2.0",
            "contributes": {
                "snippets": [{ "language": "markdown", "path": "snippets/md.json" }]
            }
        }"#,
    );
    fs::create_dir_all(root.join("md/snippets")).unwrap();
    fs::write(
        root.join("md/snippets/md.json"),
        br#"{
            "Wrap Link": {
                "prefix": "link",
                "body": "[${TM_SELECTED_TEXT:text}](${1:url})$0",
                "description": "Wrap selection as link"
            }
        }"#,
    )
    .unwrap();

    let md_file = dir.join("doc.md");
    fs::write(&md_file, b"alpha\nbeta").unwrap();
    let mut app = app_with(&md_file, false);
    enable(
        &mut app,
        &["acme.md"],
        Arc::new(PluginCatalog::load(root, &[], || true)),
    );
    app.close_settings();
    assert!(app.action_available(Action::InsertSnippet));

    let doc = app.editor.active_mut().unwrap();
    doc.set_selections(vec![Selection::new(0, 5), Selection::new(6, 10)], 0);

    app.run_action(Action::InsertSnippet);
    assert!(app.overlays.picker.open && app.overlays.picker.snippets);
    assert_eq!(app.overlays.picker.hits.len(), 1);
    let entry = app
        .snippet_picker_entry(app.overlays.picker.hits[0])
        .unwrap();
    assert_eq!(entry.name, "Wrap Link");
    assert_eq!(entry.prefix_label, "link");
    assert_eq!(entry.description, "Wrap selection as link");
    assert_eq!(entry.source(), "Markdown Kit");

    paint(&mut app);
    app.snippet_picker_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(doc_text(&app), "[alpha](url)\n[beta](url)");
    assert_eq!(selection_ranges(&app), [(8, 11), (20, 23)]);

    // 切换到没有片段的语言后，选择器展示空状态。
    let py = winc_syntax::by_id("python").unwrap();
    app.use_language(py);
    app.run_action(Action::InsertSnippet);
    assert!(app.overlays.picker.open && app.overlays.picker.snippets);
    assert!(app.overlays.picker.hits.is_empty());
    paint(&mut app);

    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_snippets_keybindings_named_inline_language_scoped_and_selected_text() {
    let dir = search_folder("plugin-snippets-keybindings");
    let root = dir.join("plugins");
    let comment_key = if cfg!(target_os = "macos") {
        "cmd+/"
    } else {
        "ctrl+/"
    };
    let wrap_key = if cfg!(target_os = "macos") {
        "cmd+alt+j"
    } else {
        "ctrl+alt+j"
    };
    let toggle_key = if cfg!(target_os = "macos") {
        "cmd+alt+9"
    } else {
        "ctrl+alt+9"
    };
    manifest(
        &root,
        "md",
        &format!(
            r#"{{
                "id": "acme.md",
                "name": "Markdown Kit",
                "version": "1.0.0",
                "winc": ">=0.2.0",
                "contributes": {{
                    "snippets": [{{ "language": "markdown", "path": "snippets/md.json" }}],
                    "keybindings": [
                        {{
                            "key": "{comment_key}",
                            "language": "markdown",
                            "snippet": "[${{1:text}}](${{2:link}})$0"
                        }},
                        {{
                            "key": "{wrap_key}",
                            "command": "snippet:acme.md.Bold Wrap"
                        }},
                        {{
                            "key": "{toggle_key}",
                            "language": "rust",
                            "command": "toggleComment"
                        }}
                    ]
                }}
            }}"#
        ),
    );
    fs::create_dir_all(root.join("md/snippets")).unwrap();
    fs::write(
        root.join("md/snippets/md.json"),
        br#"{
            "Bold Wrap": {
                "prefix": "bold",
                "body": "**${TM_SELECTED_TEXT:${1:word}}**$0"
            }
        }"#,
    )
    .unwrap();

    let md_file = dir.join("note.md");
    fs::write(&md_file, b"").unwrap();
    let mut app = app_with(&md_file, false);
    enable(
        &mut app,
        &["acme.md"],
        Arc::new(PluginCatalog::load(root, &[], || true)),
    );
    app.close_settings();

    // Markdown 中按键插入内联片段，依次选中 `text`、`link` 并跳到末尾。
    let comment_stroke = parse_spec(comment_key).unwrap().0;
    assert!(app.on_shortcut(comment_stroke));
    assert_eq!(doc_text(&app), "[text](link)");
    assert_eq!(selection_ranges(&app), [(1, 5)]);
    press_key(&mut app, NamedKey::Tab);
    assert_eq!(selection_ranges(&app), [(7, 11)]);
    press_key(&mut app, NamedKey::Tab);
    assert_eq!(selection_ranges(&app), [(12, 12)]);
    assert!(app.snippet.is_none());

    // 命名片段快捷键配合选区展开 `TM_SELECTED_TEXT`，而 Rust 限定的命令绑定在 Markdown 中不生效。
    app.select(1, 5);
    let wrap_stroke = parse_spec(wrap_key).unwrap().0;
    assert!(app.on_shortcut(wrap_stroke));
    assert_eq!(doc_text(&app), "[**text**](link)");
    let toggle_stroke = parse_spec(toggle_key).unwrap().0;
    assert!(!app.on_shortcut(toggle_stroke));

    // 在其他语言中同一按键保留原本的注释切换行为，而 Rust 限定的命令绑定在 Rust 中生效。
    let rs_file = dir.join("code.rs");
    fs::write(&rs_file, b"let x = 1;").unwrap();
    app.open_path(&rs_file);
    assert!(app.on_shortcut(comment_stroke));
    assert_eq!(doc_text(&app), "// let x = 1;");
    assert!(app.on_shortcut(toggle_stroke));
    assert_eq!(doc_text(&app), "let x = 1;");
    // 命名片段只有 Markdown 的正文，在 Rust 中按键不由插件处理。
    assert!(app.plugin_key(wrap_stroke, None).is_none());

    // 用户自定义快捷键优先级高于插件快捷键。
    app.open_path(&md_file);
    app.config.shortcuts.insert(
        Action::ToggleComment.id().to_owned(),
        vec![comment_key.to_owned()],
    );
    app.refresh_plugins();
    assert!(app.plugin_key(comment_stroke, None).is_none());

    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_snippets_reload_disable_escape_path_and_module_off() {
    let dir = search_folder("plugin-snippets-lifecycle");
    let root = dir.join("plugins");
    let dev = dir.join("dev/live");
    let outside = dir.join("outside.json");
    fs::write(
        &outside,
        br#"{ "Secret": { "prefix": "secret", "body": "leaked" } }"#,
    )
    .unwrap();
    fs::create_dir_all(dev.join("snippets")).unwrap();
    fs::write(
        dev.join("plugin.json"),
        br#"{
            "id": "acme.live",
            "name": "Live Snippets",
            "version": "1.0.0",
            "winc": ">=0.2.0",
            "contributes": {
                "snippets": [
                    { "language": "rust", "path": "snippets/live.json" },
                    { "language": "rust", "path": "../outside.json" },
                    { "language": "rust", "path": "snippets/link.json" },
                    { "language": "rust", "path": "snippets/missing.json" }
                ]
            }
        }"#,
    )
    .unwrap();
    fs::write(
        dev.join("snippets/live.json"),
        br#"{
            "Old": { "prefix": "oldsnip", "body": "old_body()" },
            "Broken": { "prefix": "bad", "body": "${1:unclosed" }
        }"#,
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, dev.join("snippets/link.json")).unwrap();

    let file = dir.join("lib.rs");
    fs::write(&file, b"").unwrap();
    let mut app = app_with(&file, false);

    // 模块关闭时不读取也不创建插件状态，命令与补全皆不可用。
    assert!(!app.plugins_enabled());
    assert!(app.plugins.is_none());
    assert!(!app.snippet_completion_available());
    assert!(!app.action_available(Action::InsertSnippet));
    let initial = Arc::new(PluginCatalog::load(
        root.clone(),
        std::slice::from_ref(&dev),
        || true,
    ));
    app.receive_plugins(Some(Arc::clone(&initial)));
    assert!(app.plugins.is_none());
    assert!(!app.snippet_completion_available());

    // 开启模块并启用开发插件后，合法片段入索引，越界路径、缺失文件和错误正文记入问题列表。
    enable(&mut app, &["acme.live"], initial);
    assert!(app.snippet_completions("rust", "old").next().is_some());
    assert!(app.snippet_completions("rust", "secret").next().is_none());
    assert!(app.snippet_completions("rust", "bad").next().is_none());
    assert!(plugin_has_problem(&app, 0, "snippets/missing.json"));
    assert!(plugin_has_problem(&app, 0, "Broken"));
    #[cfg(unix)]
    assert!(plugin_has_problem(&app, 0, "snippets/link.json"));

    // 修改开发插件片段文件并重新加载，索引替换为新内容。
    fs::write(
        dev.join("snippets/live.json"),
        br#"{ "Fresh": { "prefix": "freshsnip", "body": "fresh_body()" } }"#,
    )
    .unwrap();
    let reloaded = Arc::new(PluginCatalog::load(root, &[dev], || true));
    app.receive_plugins(Some(reloaded));
    assert!(app.snippet_completions("rust", "old").next().is_none());
    assert!(app.snippet_completions("rust", "fresh").next().is_some());

    // 关闭该插件后，索引随之清空。
    app.set_plugin(0, false);
    assert!(app.snippet_completions("rust", "fresh").next().is_none());
    assert!(!app.snippet_completion_available());

    delete_for_test(&dir).unwrap();
}

/// 返回当前文档语言中各片段的名称和来源。
fn snippet_rows(app: &App) -> Vec<(String, String)> {
    (app.language_snippets())
        .map(|snippet| (snippet.name.clone(), snippet.source().to_owned()))
        .collect()
}

/// 选中整个文档后按下 `key`，返回插入片段后的文档文字。
fn shortcut_text(app: &mut App, key: &str) -> String {
    let len = doc_text(app).chars().count();
    app.select(0, len);
    assert!(app.on_shortcut(parse_spec(key).unwrap().0));
    doc_text(app)
}

#[test]
fn user_and_project_snippets_override_plugin_snippets_by_name() {
    let dir = search_folder("user-snippets-priority");
    let root = dir.join("plugins");
    let (main_key, log_key) = if cfg!(target_os = "macos") {
        ("cmd+alt+j", "cmd+alt+8")
    } else {
        ("ctrl+alt+j", "ctrl+alt+8")
    };
    manifest(
        &root,
        "kit",
        &format!(
            r#"{{
                "id": "acme.kit",
                "name": "Kit",
                "version": "1.0.0",
                "winc": ">=0.2.0",
                "contributes": {{
                    "snippets": [
                        {{ "language": "c", "path": "snippets/c.json" }},
                        {{ "language": "cpp", "path": "snippets/cpp.json" }}
                    ],
                    "keybindings": [
                        {{ "key": "{main_key}", "command": "snippet:acme.kit.Main" }},
                        {{ "key": "{log_key}", "command": "snippet:acme.kit.Log" }}
                    ]
                }}
            }}"#
        ),
    );
    let write = |path: PathBuf, text: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text.as_bytes()).unwrap();
    };
    write(
        root.join("kit/snippets/c.json"),
        r#"{
            "Main": { "prefix": "main", "body": "c main" },
            "Log": { "prefix": "log", "body": "plugin log" },
            "Gone": { "prefix": "gone", "body": "gone" }
        }"#,
    );
    write(
        root.join("kit/snippets/cpp.json"),
        r#"{ "Main": { "prefix": "main", "body": "cpp main" } }"#,
    );
    let user = dir.join("config/snippets");
    write(
        user.join("c.json"),
        r#"{
            "Log": { "prefix": "log", "body": "user log" },
            "Gone": null,
            "Mine": { "prefix": "mine", "body": "mine" }
        }"#,
    );
    write(
        user.join("all.json"),
        r#"{ "Extra": { "prefix": "extra", "body": "user extra" } }"#,
    );
    let project = dir.join(".winc/snippets");
    write(
        project.join("cpp.json"),
        r#"{ "Main": { "prefix": "main", "body": "project main" } }"#,
    );
    write(project.join("c.json"), r#"{ "Mine": null }"#);
    let c_file = dir.join("main.c");
    let cpp_file = dir.join("main.cpp");
    fs::write(&c_file, b"").unwrap();
    fs::write(&cpp_file, b"").unwrap();

    let mut app = app_with(&c_file, false);
    app.store.config_path = Some(dir.join("config/config.json"));
    let catalog = || Arc::new(PluginCatalog::load(root.clone(), &[], || true));
    enable(&mut app, &["acme.kit"], catalog());
    app.close_settings();
    assert!(
        app.settings.listed.plugin_details_page[0]
            .problems
            .is_empty()
    );

    // C 中用户片段取代同名插件片段并占据其位置，`null` 隐藏插件片段和优先级更低的用户片段，
    // 新名称排在最后。
    let (user_origin, project_origin) = (t!("snippet-origin-user"), t!("snippet-origin-project"));
    let rows = |names: &[(&str, &str)]| -> Vec<(String, String)> {
        let row = |&(name, source): &(&str, &str)| (name.to_owned(), source.to_owned());
        names.iter().map(row).collect()
    };
    let c_rows = rows(&[
        ("Log", user_origin),
        ("Main", "Kit"),
        ("Extra", user_origin),
    ]);
    assert_eq!(snippet_rows(&app), c_rows);
    assert_eq!(shortcut_text(&mut app, main_key), "c main");
    assert_eq!(shortcut_text(&mut app, log_key), "user log");

    // C++ 中项目片段取代同名插件片段，C 中的同名片段不受影响。
    app.open_path(&cpp_file);
    let cpp_rows = rows(&[("Main", project_origin), ("Extra", user_origin)]);
    assert_eq!(snippet_rows(&app), cpp_rows);
    assert_eq!(shortcut_text(&mut app, main_key), "project main");

    // 插件更新替换了插件目录，用户和项目片段照样生效。
    write(
        root.join("kit/snippets/c.json"),
        r#"{
            "Main": { "prefix": "main", "body": "c main 2" },
            "Log": { "prefix": "log", "body": "plugin log 2" },
            "Gone": { "prefix": "gone", "body": "gone" }
        }"#,
    );
    app.receive_plugins(Some(catalog()));
    app.open_path(&c_file);
    assert_eq!(snippet_rows(&app), c_rows);
    assert_eq!(shortcut_text(&mut app, main_key), "c main 2");
    assert_eq!(shortcut_text(&mut app, log_key), "user log");

    // 项目片段文件改变后重新读取，项目片段优先于用户片段。
    write(
        project.join("c.json"),
        r#"{ "Mine": null, "Log": { "prefix": "log", "body": "project log" } }"#,
    );
    app.snippet_paths_changed(false, &[project.join("c.json")]);
    assert_eq!(shortcut_text(&mut app, log_key), "project log");
    let c_rows = rows(&[
        ("Log", project_origin),
        ("Main", "Kit"),
        ("Extra", user_origin),
    ]);
    assert_eq!(snippet_rows(&app), c_rows);

    delete_for_test(&dir).unwrap();
}

#[test]
fn customize_snippet_appends_the_entry_and_keeps_existing_entries() {
    let dir = search_folder("user-snippets-customize");
    let root = dir.join("plugins");
    manifest(
        &root,
        "kit",
        r#"{
            "id": "acme.kit",
            "name": "Kit",
            "version": "1.0.0",
            "winc": ">=0.2.0",
            "contributes": {
                "snippets": [{ "language": "rust", "path": "snippets/rust.json" }]
            }
        }"#,
    );
    fs::create_dir_all(root.join("kit/snippets")).unwrap();
    fs::write(
        root.join("kit/snippets/rust.json"),
        br#"{
            "Helper": {
                "prefix": ["hp", "helper"],
                "body": ["fn helper() {", "\t$0", "}"],
                "description": "Helper function"
            }
        }"#,
    )
    .unwrap();
    let user = dir.join("config/snippets/rust.json");
    let existing = r#"{
  // 保留这一行
  "Keep": { "prefix": "keep", "body": "keep" }
}
"#;
    fs::create_dir_all(user.parent().unwrap()).unwrap();
    fs::write(&user, existing).unwrap();
    let file = dir.join("lib.rs");
    fs::write(&file, b"").unwrap();

    let mut app = app_with(&file, false);
    app.store.config_path = Some(dir.join("config/config.json"));
    let catalog = Arc::new(PluginCatalog::load(root, &[], || true));
    enable(&mut app, &["acme.kit"], catalog);
    app.close_settings();

    // 片段选择器中按右键打开片段菜单，打开了目录时另有「自定义到项目」。
    let customize = |app: &mut App, project: bool| {
        app.open_path(&file);
        app.open_snippet_picker();
        assert!(app.picker_side(true));
        let commands = menu_commands(app);
        let offered = [false, true].map(|project| (MenuCommand::CustomizeSnippet(project), true));
        assert_eq!(commands, offered);
        app.run_menu_command(MenuCommand::CustomizeSnippet(project));
        assert!(!app.overlays.picker.open);
    };
    customize(&mut app, false);
    let added = r#"{
  // 保留这一行
  "Keep": { "prefix": "keep", "body": "keep" },
  "Helper": {
    "prefix": [
      "hp",
      "helper"
    ],
    "body": [
      "fn helper() {",
      "\t$0",
      "}"
    ],
    "description": "Helper function"
  }
}
"#;
    assert_eq!(fs::read_to_string(&user).unwrap(), added);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(user.as_path()));
    assert!(!doc.is_dirty());
    let key = added[..added.find("\"Helper\"").unwrap()].chars().count();
    assert_eq!(selection_ranges(&app), [(key, key)]);

    // 已有同名的项时不改动文件，光标放在这一项上。
    customize(&mut app, false);
    assert_eq!(fs::read_to_string(&user).unwrap(), added);
    assert_eq!(selection_ranges(&app), [(key, key)]);

    // 自定义到项目时新建项目片段文件。
    customize(&mut app, true);
    let project = fs::read_to_string(dir.join(".winc/snippets/rust.json")).unwrap();
    assert!(project.starts_with("{\n  \"Helper\": {\n"), "{project}");

    delete_for_test(&dir).unwrap();
}

#[test]
fn customizing_a_snippet_for_all_languages_writes_all_json() {
    let dir = search_folder("user-snippets-customize-all");
    let root = dir.join("plugins");
    manifest(
        &root,
        "kit",
        r#"{
            "id": "acme.kit", "name": "Kit", "version": "1.0.0", "winc": ">=0.2.0",
            "contributes": { "snippets": [{ "language": "*", "path": "snippets/all.json" }] }
        }"#,
    );
    fs::create_dir_all(root.join("kit/snippets")).unwrap();
    let body = br#"{ "Note": { "prefix": "note", "body": "NOTE: $0" } }"#;
    fs::write(root.join("kit/snippets/all.json"), body).unwrap();
    let file = dir.join("lib.rs");
    fs::write(&file, b"").unwrap();
    let mut app = app_with(&file, false);
    app.store.config_path = Some(dir.join("config/config.json"));
    enable(
        &mut app,
        &["acme.kit"],
        Arc::new(PluginCatalog::load(root, &[], || true)),
    );
    app.close_settings();

    app.open_snippet_picker();
    assert!(app.picker_side(true));
    app.run_menu_command(MenuCommand::CustomizeSnippet(false));
    let user = dir.join("config/snippets");
    assert!(
        fs::read_to_string(user.join("all.json"))
            .unwrap()
            .contains("\"Note\"")
    );
    assert!(!user.join("rust.json").exists());
    delete_for_test(&dir).unwrap();
}
