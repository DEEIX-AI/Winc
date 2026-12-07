//! 插件清单文档的实时检查与结构补全测试。

use std::time::{Duration, Instant};

use winc_backend::fs;
use winc_core::Selection;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::preview::markdown::suggest::Hit;

const SCHEMA: &str = "https://niox1337.github.io/winc-plugin-docs/schema/plugin.schema.json";

fn manifest_text(schema: bool) -> String {
    let schema = if schema {
        format!("  \"$schema\": \"{SCHEMA}\",\n")
    } else {
        String::new()
    };
    format!(
        r#"{{
{schema}  "id": "demo",
  "name": "Demo",
  "version": "1.0.0",
  "winc": ">=0.2.0",
  "permissions": ["process"],
  "contributes": {{
    "commands": [
      {{ "id": "run", "title": "Run", "command": "make", "in": "nowhere" }}
    ]
  }}
}}
"#
    )
}

fn write_manifest(folder: &Path, schema: bool) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    let file = folder.join("plugin.json");
    fs::write(&file, manifest_text(schema).as_bytes()).unwrap();
    file
}

/// 当前文档的清单诊断：字符范围、是否为错误。
pub(super) fn winc_problems(app: &App) -> Vec<(std::ops::Range<usize>, bool)> {
    let doc = app.editor.active().unwrap();
    doc.plugin_diagnostics(0..usize::MAX)
        .filter(|(_, item)| item.source.as_deref() == Some("Winc"))
        .map(|(range, item)| (range, item.severity == Some(winc_lsp::Severity::Error)))
        .collect()
}

fn doc_text(app: &App) -> String {
    let doc = app.editor.active().unwrap();
    doc.text().rope().unwrap().to_string()
}

fn completion_labels(app: &App) -> Vec<String> {
    (app.preview.markdown.suggest.hits.iter())
        .filter_map(|hit| match hit {
            Hit::LanguageServer(row) => Some(row.label.clone()),
            _ => None,
        })
        .collect()
}

fn select(app: &mut App, at: std::ops::Range<usize>) {
    let doc = app.editor.active_mut().unwrap();
    doc.set_selections(vec![Selection::new(at.start, at.end)], 0);
}

#[test]
fn plugin_manifest_documents_get_winc_diagnostics_and_schema_completion() {
    let dir = search_folder("plugin-manifest-authoring");
    let dev = dir.join("dev-plugin");
    let dev_file = write_manifest(&dev, false);
    let plain_file = write_manifest(&dir.join("unrelated"), false);
    let schema_file = write_manifest(&dir.join("draft"), true);

    // 未登记且没有 `$schema` 的 plugin.json 不检查。
    let mut app = app_with(&plain_file, false);
    assert!(winc_problems(&app).is_empty());

    // 已登记的开发插件目录中的清单在打开时检查，错误标在出错的值上。
    app.config.plugins_dev.push(dev.clone());
    app.open_path(&dev_file);
    let value = manifest_text(false).find("\"nowhere\"").unwrap();
    assert_eq!(winc_problems(&app), [(value..value + 9, true)]);

    // 顶层 `$schema` 指向清单结构说明的 plugin.json 同样检查。
    app.open_path(&schema_file);
    let text = manifest_text(true);
    let value = text.find("\"nowhere\"").unwrap();
    assert_eq!(winc_problems(&app), [(value..value + 9, true)]);

    // 修改后等待防抖时间再检查，改正后诊断消失。
    select(&mut app, value + 1..value + 8);
    app.run(Command::Insert("terminal".into()));
    let now = Instant::now();
    app.lsp_feature_tick(now);
    assert_eq!(winc_problems(&app).len(), 1);
    app.lsp_feature_tick(now + Duration::from_secs(1));
    assert!(winc_problems(&app).is_empty());

    // 输入引号后补全当前命令还可以写的键，接受后光标停在值的位置。
    let end = doc_text(&app).find("\"terminal\"").unwrap() + 10;
    select(&mut app, end..end);
    app.lsp_feature_tick(now + Duration::from_secs(2));
    app.run(Command::Insert(", \"".into()));
    app.lsp_feature_tick(now + Duration::from_secs(3));
    app.lsp_feature_tick(now + Duration::from_secs(4));
    let labels = completion_labels(&app);
    for key in ["stdin", "save", "output", "when"] {
        assert!(labels.contains(&key.to_owned()), "{key}: {labels:?}");
    }
    for key in ["id", "title", "command", "in", "key"] {
        assert!(!labels.contains(&key.to_owned()), "{key}: {labels:?}");
    }
    app.run(Command::Insert("st".into()));
    app.lsp_feature_tick(now + Duration::from_secs(5));
    assert_eq!(completion_labels(&app), ["stdin"]);
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Tab)));
    let accepted = "\"in\": \"terminal\", \"stdin\": ";
    let text = doc_text(&app);
    let caret = text.find(accepted).unwrap() + accepted.len();
    assert_eq!(app.editor.active().unwrap().selection.head, caret);

    // 字符串值中补全该键的枚举取值。
    app.run(Command::Insert("\"".into()));
    app.lsp_feature_tick(now + Duration::from_secs(6));
    app.lsp_feature_tick(now + Duration::from_secs(7));
    assert_eq!(completion_labels(&app), ["none", "selection", "document"]);
    delete_for_test(&dir).unwrap();
}
