//! 侧栏搜索结果以树形显示：标题行的切换按钮、按目录排成的各行、目录的折叠和按键、目录行上的
//! 移除、替换和菜单。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};

/// 一个有几级目录的文件夹，「config」出现在：`Cargo.toml`、`src/main.rs`、`src/config.rs`、
/// `src/app/deep/settings.rs`（`app` 只有一个子目录，与 `deep` 合成一行）、`docs/guide.md`。
fn tree_folder(name: &str) -> PathBuf {
    let dir = search_folder(name);
    std::fs::create_dir_all(dir.join("src/app/deep")).unwrap();
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::write(
        dir.join("src/app/deep/settings.rs"),
        "use crate::config;\nfn read() { config::load_config(); }\n",
    )
    .unwrap();
    std::fs::write(dir.join("docs/guide.md"), "Edit the config file.\n").unwrap();
    dir
}

/// 打开 `dir`，在侧栏搜索「config」并等搜完。
fn searched(dir: &Path) -> App {
    let mut app = app_with(dir, false);
    paint(&mut app);
    app.open_global_search(false);
    app.edit_field(|f| f.insert("config"));
    app.run_global_search();
    finish_search(&mut app);
    app
}

/// 各结果行写成文字：目录是 `名字/`，文件是文件名，匹配是 `·`；前面按层数缩进两格。
fn outline(app: &App) -> Vec<String> {
    let g = &app.panels.global;
    (g.rows().iter())
        .map(|&row| {
            let indent = "  ".repeat(g.row_depth(row));
            let text = match row {
                ResultRow::Dir(d) => format!("{}/", g.dir(d).unwrap().label),
                ResultRow::File(f) => {
                    let path = &g.engine.results[f].path;
                    path.file_name().unwrap().to_string_lossy().into_owned()
                }
                ResultRow::Match(..) => "·".to_owned(),
            };
            format!("{indent}{text}")
        })
        .collect()
}

/// 结果行里写着 `text`（见 [`outline`]，不含缩进）的第一行。
fn row_named(app: &App, text: &str) -> usize {
    outline(app)
        .iter()
        .position(|t| t.trim_start() == text)
        .unwrap_or_else(|| panic!("没有 {text}：{:?}", outline(app)))
}

/// 目录行上的「从结果中移除」移除其中的各个文件，「全部替换」替换其中的各个文件；右键菜单没有
/// 「打开」，其余同文件行。
#[test]
fn directory_rows_dismiss_replace_and_offer_a_menu() {
    let dir = tree_folder("search-tree-rows");
    let mut app = searched(&dir);
    app.toggle_search_tree();
    let root = winc_config::files::canonicalize(&dir).unwrap();

    let docs = row_named(&app, "docs/");
    let rect = app.result_row_rect(docs);
    right_click(&mut app, (rect.x + 60.0, rect.y + rect.h / 2.0));
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| m.target.clone()),
        Some(MenuTarget::SearchResult(root.join("docs"), None))
    );
    let commands: Vec<MenuCommand> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert_eq!(
        commands,
        [
            MenuCommand::CopyPath,
            MenuCommand::CopyRelativePath,
            MenuCommand::CopyFileName,
            MenuCommand::RevealInTree,
            MenuCommand::DismissResult,
        ]
    );
    app.overlays.context_menu = None;

    app.dismiss_row(docs);
    assert!(!outline(&app).iter().any(|t| t.trim_start() == "guide.md"));

    app.panels.global.replace_open = true;
    app.panels.global.replace.set_text("setting");
    let deep = row_named(&app, "app/deep/");
    app.press_row_action(deep, crate::layout::RowAction::Replace);
    let text = std::fs::read_to_string(root.join("src/app/deep/settings.rs")).unwrap();
    assert!(
        !text.contains("config") && text.contains("setting::load_setting"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
