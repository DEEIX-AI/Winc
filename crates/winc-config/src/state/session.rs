//! 现场在状态文件中的写法。

use std::path::PathBuf;

use super::chosen::chosen_json;
use super::{Json, Session, Tab, panes_json, repositories_json, terminal_groups_json, window_json};

/// 返回现场 `session` 在状态文件中的写法。
pub(super) fn session_json(session: &Session) -> Json {
    let path = |p: &PathBuf| Json::String(p.to_string_lossy().into_owned());
    let tab = |tab: &Tab| match tab {
        Tab::File(file) => path(file),
        Tab::Untitled(name) => Json::object(vec![("untitled", Json::String(name.clone()))]),
    };
    let mut items = vec![
        ("folder", path(&session.folder)),
        ("files", Json::Array(session.tabs.iter().map(tab).collect())),
    ];
    if let Some(active) = session.active {
        items.push(("active", Json::Number(active as f64)));
    }
    if !session.bookmarks.is_empty() {
        let files = session.bookmarks.iter().map(|(file, lines)| {
            let lines = lines.iter().map(|&l| Json::Number(l as f64)).collect();
            (file.to_string_lossy().into_owned(), Json::Array(lines))
        });
        items.push(("bookmarks", Json::Object(files.collect())));
    }
    if !session.folds.is_empty() {
        let files = session.folds.iter().map(|(file, blocks)| {
            let pair = |&(start, end): &(usize, usize)| {
                Json::Array(vec![Json::Number(start as f64), Json::Number(end as f64)])
            };
            let blocks = blocks.iter().map(pair).collect();
            (file.to_string_lossy().into_owned(), Json::Array(blocks))
        });
        items.push(("folds", Json::Object(files.collect())));
    }
    if !session.outline.is_empty() {
        let files = session.outline.iter().map(|(file, symbols)| {
            let symbols = symbols.iter().cloned().map(Json::String).collect();
            (file.to_string_lossy().into_owned(), Json::Array(symbols))
        });
        items.push(("outline", Json::Object(files.collect())));
    }
    if let Some(t) = &session.terminal {
        let number = |n: f32| Json::Number(f64::from(n));
        let mut fields = vec![
            ("tabs", Json::Array(t.tabs.iter().map(path).collect())),
            ("active", Json::Number(t.active as f64)),
            ("open", Json::Bool(t.open)),
            ("height", number(t.height)),
            ("width", number(t.width)),
        ];
        // 没有最大化时不写。
        if t.maximized {
            fields.push(("maximized", Json::Bool(true)));
        }
        if t.other_open {
            fields.push(("otherOpen", Json::Bool(true)));
        }
        if t.other_maximized {
            fields.push(("otherMaximized", Json::Bool(true)));
        }
        if let Some(right) = t.right {
            fields.push(("right", Json::Bool(right)));
        }
        // 都没起名字时不写。
        if t.names.iter().any(|n| !n.is_empty()) {
            let names = t.names.iter().map(|n| Json::String(n.clone()));
            fields.push(("names", Json::Array(names.collect())));
        }
        // 都是默认 shell 时不写。
        if t.shells.iter().any(|s| !s.is_empty()) {
            let shells = t.shells.iter().map(|s| Json::String(s.clone()));
            fields.push(("shells", Json::Array(shells.collect())));
        }
        if let Some(groups) = terminal_groups_json(&t.groups) {
            fields.push(("groups", groups));
        }
        items.push(("terminal", Json::object(fields)));
    }
    if let Some(run) = &session.run {
        items.push(("run", Json::String(run.clone())));
    }
    if let Some(python) = &session.python {
        items.push(("python", path(python)));
    }
    if !session.folders.is_empty() {
        let folders = session.folders.iter().map(&path);
        items.push(("folders", Json::Array(folders.collect())));
    }
    if session.readonly_all {
        items.push(("readOnlyAll", Json::Bool(true)));
    }
    if !session.readonly.is_empty() {
        let files = session.readonly.iter().map(&path);
        items.push(("readOnly", Json::Array(files.collect())));
    }
    items.extend(chosen_json(&session.languages).map(|json| ("languages", json)));
    items.extend(chosen_json(&session.encodings).map(|json| ("encodings", json)));
    if let Some(name) = &session.name {
        items.push(("name", Json::String(name.clone())));
    }
    if let Some(project) = &session.project {
        items.push(("project", path(project)));
    }
    // 展开是默认状态，不写。
    if session.sidebar_hidden {
        items.push(("sidebarHidden", Json::Bool(true)));
    }
    if let Some(frame) = &session.window {
        items.push(("window", window_json(frame)));
    }
    if let Some(panes) = &session.panes {
        items.push(("panes", panes_json(panes)));
    }
    if let Some(repositories) = repositories_json(&session.repositories) {
        items.push(("repositories", repositories));
    }
    Json::object(items)
}
