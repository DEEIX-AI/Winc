//! 新建插件对话框的检查与生成结果测试。

use winc_config::files::canonicalize;
use winc_config::plugin::{Permission, authoring};

use super::manifest::winc_problems;
use super::*;
use crate::keymap::Action;

#[test]
fn new_plugin_refuses_bad_input_and_creates_a_loadable_development_plugin() {
    let dir = search_folder("plugin-scaffold");
    let root = dir.join("plugins");
    let parent = dir.join("work");
    let taken = parent.join("acme.taken");
    winc_backend::fs::create_dir_all(&taken).unwrap();
    winc_backend::fs::write(taken.join("notes.txt"), b"").unwrap();
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(
        root.clone(),
        &[],
        || true,
    ))));

    assert!(app.run_action(Action::NewPlugin));
    paint(&mut app);
    let plan = |app: &App| app.form_plan(app.overlays.form_dialog.as_ref().unwrap());
    let fill = |app: &mut App, id: &str| {
        let form = app.overlays.form_dialog.as_mut().unwrap();
        form.folder = Some(parent.clone());
        form.name.set_text(id);
        form.second.set_text("Acme \"Fresh\"");
    };

    // 标识须符合插件标识的规则。
    fill(&mut app, "Acme Tools");
    assert_eq!(plan(&app).problem.as_deref(), Some("插件标识无效"));
    assert!(!plan(&app).enabled);

    // 已存在且不为空的目录不写入，原因留在对话框中。
    fill(&mut app, "acme.taken");
    app.submit_form_dialog();
    let form = app.overlays.form_dialog.as_ref().unwrap();
    assert!(form.running.is_none());
    let occupied = t!(
        "settings-plugin-new-occupied",
        path = taken.display().to_string()
    );
    assert_eq!(form.error.as_deref(), Some(occupied.as_str()));
    assert!(!taken.join("plugin.json").exists());
    assert!(app.config.plugins_dev.is_empty());

    // 生成后登记为开发插件并打开清单，清单的实时检查和编写检查都没有问题。
    fill(&mut app, "acme.fresh");
    assert_eq!(plan(&app).dir, Some(parent.join("acme.fresh")));
    app.submit_form_dialog();
    assert!(app.overlays.form_dialog.is_none());
    let folder = canonicalize(parent.join("acme.fresh")).unwrap();
    assert_eq!(app.config.plugins_dev, std::slice::from_ref(&folder));
    let file = folder.join("plugin.json");
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(file.as_path())
    );
    assert!(winc_problems(&app).is_empty());
    let text = winc_backend::fs::read_to_string(&file).unwrap();
    assert!(text.contains(authoring::SCHEMA_URL));
    assert_eq!(authoring::check(&text, winc_version::VERSION), []);

    // 经真实的加载过程读取：名称取自语言文件，只申请示例命令所需的权限。
    let dev = app.config.plugins_dev.clone();
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &dev, || true))));
    assert_eq!(app.plugin_row(0).unwrap().0, "Acme \"Fresh\"");
    let problems = &app.settings.listed.plugin_details_page[0].problems;
    assert!(problems.is_empty(), "{problems:?}");
    let permissions = t!(
        "settings-plugin-permissions",
        permissions = Permission::Program("echo".into()).label()
    );
    let details = &app.settings.listed.plugin_expanded_details[0];
    assert!(details.contains(&permissions), "{details}");
    delete_for_test(&dir).unwrap();
}
