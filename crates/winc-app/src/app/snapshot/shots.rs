//! 截图的测试：将界面绘制到内存并保存为 PNG，用于人工检查界面改动的效果。
//!
//! 这些测试都带有 `#[ignore]`，需要手动运行；输出目录见 [`shoot`]。

mod settings;

use super::*;

#[test]
#[ignore = "截图，手动运行"]
fn snapshot_welcome() {
    let dir = search_folder("welcome");

    for (tag, dark) in [("light", false), ("dark", true)] {
        let mut app = app_with(&dir, dark);
        shoot(&mut app, &format!("welcome-{tag}"));
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "截图，手动运行"]
fn snapshot_start_page() {
    let dir = search_folder("start-shot");
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap();

    for (tag, dark) in [("light", false), ("dark", true)] {
        // 首次启动，没有任何历史。
        let mut app = blank_app(dark);
        shoot(&mut app, &format!("start-empty-{tag}"));

        // 没有打开目录时手动展开侧栏：不绘制项目徽章，避免看起来像已打开了一个名为 `winc` 的项目。
        app.toggle_sidebar();
        app.panels.sidebar.motion = None;
        shoot(&mut app, &format!("start-sidebar-{tag}"));
        app.toggle_sidebar();
        app.panels.sidebar.motion = None;

        // 有四个最近目录，鼠标停在第二个上。
        app.state.recent = vec![
            home.join("project/winc"),
            home.join("work/backend-service"),
            home.join("Downloads/一个中文名字的项目"),
            PathBuf::from("/Volumes/外接盘/archive/very/deep/path/legacy-monorepo"),
        ];
        paint(&mut app);
        let row = app
            .hits
            .start
            .iter()
            .find(|(_, a)| *a == StartAction::Recent(1))
            .unwrap()
            .0;
        app.on_mouse_move(row.x + 60.0, row.y + 10.0);
        shoot(&mut app, &format!("start-recent-{tag}"));
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "截图，手动运行"]
fn snapshot_status_bar() {
    let dir = search_folder("status-shot");
    for (tag, dark) in [("light", false), ("dark", true)] {
        let mut app = app_with(&dir, dark);
        app.open_path(&dir.join("src/main.rs"));
        paint(&mut app);

        // 鼠标停在状态栏的缩进上：铺一层按钮底色。
        let (rect, _) = *app
            .hits
            .status
            .iter()
            .find(|(_, item)| *item == StatusItem::Indent)
            .unwrap();
        app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        shoot(&mut app, &format!("status-hover-{tag}"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "截图，手动运行"]
fn snapshot_editor_sticky_scroll() {
    let dir = search_folder("editor-sticky-shot");
    let mut text = String::from(
        "use std::io;\n\nimpl Store {\n    pub fn load(&self) -> io::Result<()> {\n        for item in self.items() {\n",
    );
    for i in 0..40 {
        text.push_str(&format!("            let value_{i} = item.get({i})?;\n"));
    }
    text.push_str("        }\n        Ok(())\n    }\n\n    pub fn save(&self) {}\n}\n");
    std::fs::write(dir.join("src/store.rs"), text).unwrap();
    for (tag, dark) in [("light", false), ("dark", true)] {
        let mut app = app_with(&dir, dark);
        app.open_path(&dir.join("src/store.rs"));
        app.editor.active_mut().unwrap().scroll_line = 18.0;
        shoot(&mut app, &format!("editor-sticky-{tag}"));
        // `for` 循环接近结束：其置顶行被推上去一半。
        app.editor.active_mut().unwrap().scroll_line = 42.5;
        shoot(&mut app, &format!("editor-sticky-pushed-{tag}"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
