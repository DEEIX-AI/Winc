//! 插件语法的加载、着色、更新和诊断测试。

use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use winc_backend::fs;
use winc_syntax::{LanguageRegistry, LanguageStatus, TokenKind};

use super::*;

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

fn notifications(registry: &LanguageRegistry) -> Receiver<()> {
    let (send, receive) = mpsc::channel();
    registry.set_waker(move || {
        let _ = send.send(());
    });
    receive
}

fn wait_for_worker(app: &mut App, receive: &Receiver<()>) {
    receive.recv_timeout(Duration::from_secs(4)).unwrap();
    app.frame.dirty = false;
    app.plugin_syntax_changed();
    assert!(app.frame.dirty);
}

fn tokens(app: &mut App, line: usize) -> Vec<TokenKind> {
    let doc = app.editor.active_mut().unwrap();
    let text = doc.text().rope().unwrap().clone();
    let mut tokens = Vec::new();
    doc.highlighter.tokens(&text, line, &mut tokens);
    tokens.into_iter().map(|token| token.kind).collect()
}

#[test]
fn plugin_highlighting_uses_grammar_metadata_and_window_embeddings() {
    let dir = search_folder("plugin-highlight-embeddings");
    let root = dir.join("plugins");
    manifest(
        &root,
        "host",
        r#"{
        "id":"host","name":"Host","version":"1.0.0","winc":">=0.2.0",
        "contributes":{"grammarFragments":["shared.syntax"],"languages":[
            {"id":"blend","grammar":"main.syntax","lineComments":[],"nestedComments":false},
            {"id":"blend-base","grammar":"base.syntax"}
        ]}
    }"#,
    );
    manifest(
        &root,
        "guest",
        r#"{
        "id":"guest","name":"Guest","version":"1.0.0","winc":">=0.2.0",
        "contributes":{"languages":[{"id":"guest_lang","grammar":"guest.syntax"}]}
    }"#,
    );
    fs::write(
        root.join("host/shared.syntax"),
        b"fragment words\n  /word/ keyword\n",
    )
    .unwrap();
    fs::write(
        root.join("host/base.syntax"),
        br#"language blend-base
comment line //
comment block /* */ nested
indent-unit "  "
indent-after {
editor single-quotes
name-chars -
mode code
  @words
"#,
    )
    .unwrap();
    fs::write(
        root.join("host/main.syntax"),
        br#"language blend
extends blend-base
name Blend
extensions blend
mode code
  /<script>/ tag embed javascript delim "" "</script>"
  /<guest>/ tag embed guest_lang delim "" "</guest>"
"#,
    )
    .unwrap();
    fs::write(
        root.join("guest/guest.syntax"),
        b"language guest_lang\nmode code\n  /name/ type\n",
    )
    .unwrap();
    let file = dir.join("example.blend");
    fs::write(
        &file,
        b"word\n<script>const x = 1</script>\n<guest>name</guest>\n",
    )
    .unwrap();

    let catalog = Arc::new(PluginCatalog::load(root, &[], || true));
    let mut first = app_with(&file, false);
    enable(&mut first, &["host", "guest"], Arc::clone(&catalog));
    let mut second = app_with(&file, false);
    enable(&mut second, &["host"], catalog);
    let registry = first.plugin_registry().unwrap().clone();
    let other = second.plugin_registry().unwrap().clone();
    assert_ne!(registry, other);
    assert_eq!(other.status("guest_lang"), LanguageStatus::Missing);

    let language = first.editor.active().unwrap().highlighter.language();
    assert_eq!(
        (language.id, language.name, language.indent_unit),
        ("blend", "Blend", "  ")
    );
    assert_eq!(language.indent_after, &['{']);
    assert_eq!(language.name_chars, &['-']);
    assert_eq!(language.block_comments, &[("/*", "*/")]);
    assert!(
        language.single_quote_string
            && !language.nested_comments
            && language.line_comments.is_empty()
    );

    let wake = notifications(&registry);
    assert_eq!(registry.status("blend"), LanguageStatus::Registered);
    assert!(tokens(&mut first, 0).is_empty());
    wait_for_worker(&mut first, &wake);
    assert_eq!(tokens(&mut first, 0), [TokenKind::Keyword]);
    assert!(tokens(&mut first, 1).contains(&TokenKind::Keyword));
    tokens(&mut first, 2);
    wait_for_worker(&mut first, &wake);
    assert!(tokens(&mut first, 2).contains(&TokenKind::Type));

    let other_wake = notifications(&other);
    assert!(tokens(&mut second, 0).is_empty());
    wait_for_worker(&mut second, &other_wake);
    assert_eq!(tokens(&mut second, 0), [TokenKind::Keyword]);
    assert!(!tokens(&mut second, 2).contains(&TokenKind::Type));
    shoot_if_asked(&mut first, "editor-plugin-highlighting");
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_highlighting_reloads_open_documents_and_disables_cleanly() {
    let dir = search_folder("plugin-highlight-reload");
    let root = dir.join("plugins");
    let dev = dir.join("dev");
    manifest(
        &dir,
        "dev",
        r#"{
        "id":"work","name":"Work","version":"1.0.0","winc":">=0.2.0",
        "contributes":{"languages":[{"id":"work-lang","extensions":["worklang"],"grammar":"work.syntax"}]}
    }"#,
    );
    let grammar = dev.join("work.syntax");
    let file = dir.join("example.worklang");
    fs::write(&file, b"name\n").unwrap();
    let write_grammar = |kind| {
        fs::write(
            &grammar,
            format!("language work-lang\nmode code\n  /name/ {kind}\n").as_bytes(),
        )
        .unwrap()
    };
    let catalog = || {
        Arc::new(PluginCatalog::load(
            root.clone(),
            std::slice::from_ref(&dev),
            || true,
        ))
    };
    write_grammar("keyword");

    let mut app = app_with(&file, false);
    enable(&mut app, &["work"], catalog());
    let registry = app.plugin_registry().unwrap().clone();
    let wake = notifications(&registry);
    let doc = app.editor.active().unwrap();
    let id = doc.id;
    let language = doc.highlighter.language();
    app.use_language(language);
    assert!(tokens(&mut app, 0).is_empty());
    wait_for_worker(&mut app, &wake);
    assert_eq!(tokens(&mut app, 0), [TokenKind::Keyword]);

    write_grammar("type");
    app.receive_plugins(Some(catalog()));
    assert_eq!(app.plugin_registry(), Some(&registry));
    assert_eq!(app.editor.active().unwrap().id, id);
    assert_eq!(
        app.editor.active().unwrap().chosen_language(),
        Some(language)
    );
    assert_eq!(registry.status("work-lang"), LanguageStatus::Registered);
    wait_for_worker(&mut app, &wake);
    assert!(tokens(&mut app, 0).is_empty());
    wait_for_worker(&mut app, &wake);
    assert_eq!(tokens(&mut app, 0), [TokenKind::Type]);

    app.settings_toggle(Setting::Plugin(0));
    assert_eq!(registry.status("work-lang"), LanguageStatus::Missing);
    assert!(app.plugin_registry().is_none());
    assert_eq!(
        app.editor.active().unwrap().highlighter.language().id,
        "text"
    );
    assert!(tokens(&mut app, 0).is_empty());

    app.settings_toggle(Setting::PluginsModule);
    app.config.plugins_active.insert("work".into(), true);
    app.receive_plugins(Some(catalog()));
    assert!(app.plugin_registry().is_none());
    assert!(app.editor.find_language("work-lang").is_none());
    assert_eq!(app.settings.listed.plugins, 0);
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_highlighting_problems_keep_languages_available_as_plain_text() {
    let dir = search_folder("plugin-highlight-problems");
    let root = dir.join("plugins");
    let folder = root.join("problems");
    manifest(
        &root,
        "problems",
        r#"{
        "id":"problems","name":"Problems","version":"1.0.0","winc":">=0.2.0",
        "contributes":{"languages":[
            {"id":"bad-parse","extensions":["badparse"],"grammar":"syntax/parse.syntax"},
            {"id":"escaped","grammar":"../outside.syntax"},
            {"id":"missing","grammar":"missing.syntax"},
            {"id":"mismatch","grammar":"mismatch.syntax"},
            {"id":"inheriting","grammar":"parent.syntax"},
            {"id":"cyclic","grammar":"cycle.syntax"},
            {"id":"compile","grammar":"compile.syntax"},
            {"id":"too-large","grammar":"large.syntax"}
        ]}
    }"#,
    );
    fs::create_dir_all(folder.join("syntax")).unwrap();
    for (file, grammar) in [
        (
            "syntax/parse.syntax",
            "language bad-parse\nmode code\nunknown directive\n",
        ),
        (
            "mismatch.syntax",
            "language different\nmode code\n  /name/ keyword\n",
        ),
        ("parent.syntax", "language inheriting\nextends absent\n"),
        ("cycle.syntax", "language cyclic\nextends cyclic\n"),
        (
            "compile.syntax",
            "language compile\nmode code\n  /n(?=a)/ keyword\n",
        ),
    ] {
        fs::write(folder.join(file), grammar.as_bytes()).unwrap();
    }
    fs::write(
        folder.join("large.syntax"),
        vec![b'x'; winc_syntax::runtime::MAX_DEFINITION_BYTES + 1],
    )
    .unwrap();
    fs::write(
        root.join("outside.syntax"),
        b"language escaped\nmode code\n  /name/ type\n",
    )
    .unwrap();
    let file = dir.join("example.badparse");
    fs::write(&file, b"name\n").unwrap();

    let mut app = app_with(&file, false);
    enable(
        &mut app,
        &["problems"],
        Arc::new(PluginCatalog::load(root, &[], || true)),
    );
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    let problems = &app.settings.listed.plugin_details_page[0].problems;
    let missing = t!("settings-plugin-file-missing", path = "missing.syntax");
    for evidence in [
        "syntax/parse.syntax:3:",
        missing.as_str(),
        "mismatch.syntax:1:",
        "parent.syntax:2:",
        "cycle.syntax:2:",
        "large.syntax:1:",
    ] {
        assert!(
            plugin_has_problem(&app, 0, evidence),
            "{evidence}: {problems:?}"
        );
    }
    let registry = app.plugin_registry().unwrap().clone();
    assert_eq!(
        app.editor.active().unwrap().highlighter.language().id,
        "bad-parse"
    );
    assert!(tokens(&mut app, 0).is_empty());
    for id in [
        "escaped",
        "missing",
        "mismatch",
        "inheriting",
        "cyclic",
        "too-large",
    ] {
        assert!(app.editor.find_language(id).is_some());
        assert_eq!(registry.status(id), LanguageStatus::Missing);
    }

    let wake = notifications(&registry);
    app.use_language(app.editor.find_language("compile").unwrap());
    assert!(!plugin_has_problem(&app, 0, "compile.syntax:3:"));
    assert!(tokens(&mut app, 0).is_empty());
    wait_for_worker(&mut app, &wake);
    assert!(plugin_has_problem(&app, 0, "compile.syntax:3:"));
    assert!(tokens(&mut app, 0).is_empty());
    delete_for_test(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn plugin_highlighting_rejects_a_link_outside_the_plugin_folder() {
    let dir = search_folder("plugin-highlight-link");
    let root = dir.join("plugins");
    manifest(
        &root,
        "linked",
        r#"{
        "id":"linked","name":"Linked","version":"1.0.0","winc":">=0.2.0",
        "contributes":{"languages":[{"id":"linked","grammar":"link.syntax"}]}
    }"#,
    );
    let outside = dir.join("outside.syntax");
    fs::write(&outside, b"language linked\nmode code\n  /name/ keyword\n").unwrap();
    std::os::unix::fs::symlink(outside, root.join("linked/link.syntax")).unwrap();
    let mut app = app_with(&dir, false);
    enable(
        &mut app,
        &["linked"],
        Arc::new(PluginCatalog::load(root, &[], || true)),
    );
    assert!(app.editor.find_language("linked").is_some());
    assert!(app.plugin_registry().is_none());
    assert!(plugin_has_problem(&app, 0, "link.syntax:1:"));
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_file_types_apply_to_usages_and_comparisons() {
    let dir = search_folder("plugin-file-types");
    let root = dir.join("plugins");
    manifest(
        &root,
        "rsx",
        r#"{"id":"rsx","name":"RSX","version":"1.0.0","winc":">=0.2.0",
        "contributes":{"languages":[{"language":"rust","extensions":["rsx"]}]}}"#,
    );
    let project = dir.join("project");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("a.rs"), b"pub fn helper() {}\n").unwrap();
    fs::write(project.join("b.rsx"), b"fn run() { helper(); }\n").unwrap();
    fs::write(project.join("c.rsx"), b"fn go() { helper(); }\n").unwrap();
    let mut app = app_with(&project, false);
    let catalog = Arc::new(PluginCatalog::load(root, &[], || true));
    enable(&mut app, &["rsx"], catalog);

    // 光标在定义处时列出用法。
    app.open_path(&project.join("a.rs"));
    app.select(8, 8);
    app.go_to_definition();
    let places = app.overlays.picker.places.as_ref().unwrap();
    let listed: Vec<&str> = places.items.iter().map(|p| p.relative.as_str()).collect();
    assert_eq!(listed, ["b.rsx", "c.rsx"]);

    app.compare_files(&project.join("a.rs"), &project.join("b.rsx"));
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert_eq!(view.new.highlighter.language().id, "rust");
    delete_for_test(&dir).unwrap();
}
