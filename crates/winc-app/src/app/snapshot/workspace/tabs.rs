//! 标签栏的测试：按序号与最近使用切换、拖动调整顺序、把未命名文档拖到文件树上另存、多选与关闭、
//! 双击关闭、窗口变窄时留住当前标签，以及图片和 SVG 的预览标签。

use super::*;

/// 返回第 `index` 个标签（从 0 起）内的一点：距标签左边缘 20 逻辑像素，垂直居中。
fn tab_point(app: &App, index: usize) -> (f32, f32) {
    let rect = app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab;
    (rect.x + 20.0, rect.y + rect.h / 2.0)
}

/// 多行开启时「最大行数」和 `maxTabs` 同时生效：超出可见行数的标签折叠进右端菜单而不被关掉，
/// 激活标签始终留在可见行内；点击第二行的标签或折叠菜单里的项都能切换到正确文档。
#[test]
fn wrapped_tab_bar_folds_overflow_and_activates_from_rows_and_menu() {
    use crate::app::input::context_menu::MenuCommand;

    let (parsed, problems) =
        Config::parse(r#"{ "editor": { "tabBarWrap": true, "tabBarMaxRows": 4 } }"#);
    assert_eq!(parsed.tab_bar_wrap, Some(true));
    assert_eq!(parsed.tab_bar_max_rows, Some(4));
    assert!(problems.is_empty(), "{problems:?}");
    let (bad, problems) = Config::parse(r#"{ "editor": { "tabBarMaxRows": 1 } }"#);
    assert_eq!(bad.tab_bar_max_rows, None);
    assert!(!problems.is_empty());

    let mut app = blank_app(false);
    for i in 0..15 {
        app.editor.new_untitled();
        app.editor.documents[i].untitled_name =
            Some(format!("wrap_tab_item_{i:02}_long_suffix.rs"));
    }
    // 激活排在最后的第 14 号标签（原本会被挤出前两行），检验激活标签上提。
    app.editor.active = Some(14);
    for _ in 0..3 {
        paint(&mut app);
    }
    shoot_if_asked(&mut app, "tabs-wrap-before");
    app.config.tab_bar_wrap = Some(true);
    app.config.tab_bar_max_rows = Some(2);
    app.config.max_tabs = Some(15);
    app.config.tab_bar_navigation = Some(true);
    for _ in 0..5 {
        paint(&mut app);
    }
    shoot_if_asked(&mut app, "tabs-wrap-after");

    assert_eq!(
        app.editor.tab_count(),
        15,
        "maxTabs=15 时不自动关闭已有的 15 个标签"
    );
    // 前进后退按钮在多行下必须正常存在且能命中（回归：裁剪框曾从导航右侧起导致按钮被裁掉）。
    let nav = app
        .tabs
        .nav
        .expect("开启后退前进设置时多行标签栏应显示导航按钮");
    let back = nav[0];
    assert!(back.w > 0.0);
    assert_eq!(
        app.hover_at(back.x + back.w / 2.0, back.y + back.h / 2.0),
        Hover::TabNav(false),
        "首行左端后退按钮可被鼠标命中"
    );
    assert_eq!(app.tabs.row_count, 2);
    assert!((app.layout.tabs.h - 2.0 * winc_theme::TOP_BAR).abs() < 0.01);
    assert!((app.layout.editor.y - app.layout.top_bar.bottom()).abs() < 0.01);
    assert!(app.tabs.list.is_some(), "2 行放不下时必须显示折叠入口");
    assert!(!app.tabs.folded.is_empty(), "超出 2 行的标签应被折叠");
    assert!(!app.tabs.folded.contains(&14), "激活标签不能被折叠");
    assert!(
        app.hits.tabs.iter().any(|h| h.index == 14),
        "激活标签必须在栏上可见"
    );
    assert_eq!(
        app.hits.tabs.len() + app.tabs.folded.len(),
        15,
        "每个标签只可见或折叠一次"
    );
    for h in &app.hits.tabs {
        assert!(
            h.tab.bottom() <= app.layout.editor.y + 0.01,
            "可见标签不得越过标签栏底边"
        );
    }

    // 第 2 行左右都放开：第 2 行最左的标签要比首行最左的标签（让开导航）更靠左。
    let row1_min_x = app
        .hits
        .tabs
        .iter()
        .filter(|h| h.tab.y < app.layout.top_bar.y + winc_theme::TOP_BAR)
        .map(|h| h.tab.x)
        .fold(f32::INFINITY, f32::min);
    let row2_min_x = app
        .hits
        .tabs
        .iter()
        .filter(|h| h.tab.y > app.layout.top_bar.y + winc_theme::TOP_BAR)
        .map(|h| h.tab.x)
        .fold(f32::INFINITY, f32::min);
    assert!(
        row2_min_x < row1_min_x - 1.0,
        "第 2 行左端应向左扩展到首行导航让位区"
    );

    // 点击第 2 行里的一个标签：激活正确文档。
    let row2 = app
        .hits
        .tabs
        .iter()
        .find(|h| h.tab.y > app.layout.top_bar.y + winc_theme::TOP_BAR && h.index != 14)
        .map(|h| h.index)
        .expect("第 2 行应排有标签");
    let row2_point = tab_point(&app, row2);
    click(&mut app, row2_point);
    assert_eq!(app.editor.active, Some(row2), "点击第 2 行标签后激活该标签");
    for _ in 0..5 {
        paint(&mut app);
    }

    // 点击首行右端的「⌄」打开折叠菜单：只列出当前被折叠的标签，点击其中一项即切换过去。
    let list = app.tabs.list.unwrap();
    click(&mut app, (list.x + list.w / 2.0, list.y + list.h / 2.0));
    let listed: Vec<usize> = menu_commands(&app)
        .iter()
        .map(|(c, enabled)| {
            assert!(*enabled);
            match c {
                MenuCommand::ShowTab(i) => *i,
                other => panic!("折叠菜单不应包含非 ShowTab 项：{other:?}"),
            }
        })
        .collect();
    assert_eq!(
        listed, app.tabs.folded,
        "菜单顺序与被折叠标签的文档顺序一致"
    );
    assert!(!listed.contains(&app.editor.active.unwrap()));

    let pick = listed[0];
    let want_id = app.editor.documents[pick].id;
    app.run_menu_command(MenuCommand::ShowTab(pick));
    assert_eq!(
        app.editor.active().map(|d| d.id),
        Some(want_id),
        "选择折叠菜单项后激活对应文档"
    );
    for _ in 0..5 {
        paint(&mut app);
    }
    assert!(
        app.hits.tabs.iter().any(|h| h.index == pick) && !app.tabs.folded.contains(&pick),
        "刚激活的原折叠标签应回到可见行内"
    );

    // 步进器与多行开关联动：关闭多行时不可调节（鼠标/键盘都走同一入口），开启后才可调。
    app.config.tab_bar_wrap = Some(false);
    app.config.tab_bar_max_rows = Some(2);
    assert!(!app.setting_editable(winc_layout::Setting::TabBarMaxRows));
    app.settings_adjust(winc_layout::Setting::TabBarMaxRows, true);
    assert_eq!(
        app.config.tab_bar_max_rows,
        Some(2),
        "多行关闭时最大行数不可调大"
    );
    app.config.tab_bar_wrap = Some(true);
    assert!(app.setting_editable(winc_layout::Setting::TabBarMaxRows));
    app.settings_adjust(winc_layout::Setting::TabBarMaxRows, true);
    assert_eq!(
        app.config.tab_bar_max_rows,
        Some(3),
        "多行开启后最大行数可调"
    );
}

/// 多行开启后第 2 行起用到首行右端标签栏按钮和首行窗口按钮（`−` `□` `×`）下方的满宽，
/// 同时不与窗口按钮纵向重叠或抢命中；分屏临时切换前后台窗格时不串位。
#[test]
fn wrapped_rows_after_first_fill_unshrunk_right_edge() {
    use winc_editor::panes::Axis;

    let mut app = blank_app(false);
    for i in 0..16 {
        app.editor.new_untitled();
        app.editor.documents[i].untitled_name = Some(format!("row_fill_item_{i:02}_suffix.rs"));
    }
    app.window.controls = true;
    app.config.tab_bar_wrap = Some(true);
    app.config.tab_bar_max_rows = Some(2);
    app.config.tab_bar_navigation = Some(true);
    // 当前标签为终端时首行右端再出现「移至面板」按钮，进一步收窄 layout.tabs.w。
    app.editor.documents[15].terminal = true;
    app.editor.active = Some(15);
    for _ in 0..5 {
        paint(&mut app);
    }

    let expected_right = (app.layout.top_bar.right() - 8.0).min(app.layout.editor.right() - 8.0);
    assert!(app.layout.controls.w > 0.0, "自绘窗口按钮应显示在首行右端");
    assert!(
        expected_right > app.layout.controls.x && app.layout.tabs.right() < expected_right - 50.0,
        "测试前提：窗口按钮和首行按钮已收窄 layout.tabs（首行右沿 {}，窗口按钮左沿 {}，期望满宽右沿 {expected_right}）",
        app.layout.tabs.right(),
        app.layout.controls.x
    );
    assert!(
        (app.unshrunk_tabs_rect().right() - expected_right).abs() < 0.01,
        "第 2 行起可用右沿应延伸到窗口按钮下方、顶栏右沿内缩 8px"
    );
    assert!(
        (app.tabs.view.right() - expected_right).abs() < 0.01,
        "第 2 行起排版范围右沿应为满宽右沿，实际 {}，期望 {expected_right}",
        app.tabs.view.right()
    );
    for h in app
        .hits
        .tabs
        .iter()
        .filter(|h| h.tab.y >= app.layout.top_bar.y + winc_theme::TOP_BAR)
    {
        assert!(
            h.tab.y >= app.layout.controls.bottom()
                && app
                    .window_control_at(h.tab.right() - 1.0, h.tab.y + 4.0)
                    .is_none(),
            "第 2 行标签不得与窗口按钮重叠或被窗口按钮抢走命中"
        );
    }

    // 左右分屏：临时切到后台窗格再切回后，未收缩矩形跟随各自窗格且恢复正确。
    app.editor.split(Axis::Row).unwrap();
    for _ in 0..3 {
        paint(&mut app);
    }
    let rects = app.panes.rects.clone();
    assert_eq!(rects.len(), 2);
    for r in &rects {
        let (unshrunk_right, expected_right, shrunk_right) = app.with_pane(r.id, |app| {
            let exp = (app.layout.editor.right() - 8.0).min(app.layout.top_bar.right() - 8.0);
            (
                app.unshrunk_tabs_rect().right(),
                exp,
                app.layout.tabs.right(),
            )
        });
        assert!(
            (unshrunk_right - expected_right).abs() < 0.01 && shrunk_right <= unshrunk_right + 0.01,
            "窗格 {:?} 第 2 行起右沿应为满宽右沿 {expected_right}，实际 {unshrunk_right}（首行收缩后 {shrunk_right}）",
            r.id
        );
    }
    let after_right = (app.layout.editor.right() - 8.0).min(app.layout.top_bar.right() - 8.0);
    assert!(
        (app.unshrunk_tabs_rect().right() - after_right).abs() < 0.01,
        "退出后台窗格后未收缩右沿恢复为前台窗格的值"
    );
}

/// 未命名文档的标签拖到文件树中的目录上松开：在该目录中插入填好名字的输入行，确认后文档保存为
/// 该目录中的新文件，仍是原来的标签。
#[test]
fn dropping_an_untitled_tab_on_a_folder_saves_it_there() {
    let dir = search_folder("tabs-save-drop");
    let mut app = app_with(&dir, false);
    app.new_file();
    app.run(winc_editor::Command::Insert("draft".into()));
    let id = app.editor.active().unwrap().id;
    paint(&mut app);
    let (x, y) = tab_point(&app, 0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    let (x, y) = tree_row_center(&app, 0);
    app.on_mouse_move(x, y);
    app.on_mouse_up(MouseButton::Left);
    let src = dir.join("src");
    let input = app.panels.name_input.as_ref().unwrap();
    assert_eq!((&input.dir, input.field.text()), (&src, "untitled.txt"));

    app.submit_name_input();
    let path = src.join("untitled.txt");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "draft");
    let doc = app.editor.document(id).unwrap();
    assert_eq!(doc.path.as_deref(), Some(path.as_path()));
    assert!(!doc.is_dirty());
    assert_eq!(app.editor.tab_count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 开启「关闭标签页时放弃修改」后关闭标签不询问、不写盘，退出仍然询问。
#[test]
fn closing_a_tab_discards_edits_only_when_enabled() {
    let dir = sample_folder("close-discard");
    let file = dir.join("a.txt");
    std::fs::write(&file, "a\n").unwrap();
    let mut app = app_with(&file, false);
    app.config.close_without_saving = Some(true);
    app.config.hot_exit = Some(false);
    app.run(winc_editor::Command::Insert("x".into()));
    app.close_tab(app.editor.active.unwrap());
    assert!(app.closing.prompt.is_none() && app.editor.documents.is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\n");

    app.open_path(&file);
    app.run(winc_editor::Command::Insert("x".into()));
    app.request_close(crate::app::lifecycle::closing::CloseRequest::Quit);
    assert!(app.closing.prompt.is_some() && !app.closing.quit_requested);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 多选跨过固定分界时，标签栏内只调整同一组，固定的预览文件不再被下一个预览替换。
#[test]
fn pinned_previews_survive_mixed_tab_drags() {
    use winc_keymap::Action;
    let dir = sample_folder("pin-preview");
    let mut app = app_with(&dir, false);
    app.config.preview_on_click = Some(true);
    app.preview_path(&dir.join("a.txt"));
    let pin = app.editor.active().unwrap().id;
    assert!(app.run_action(Action::TogglePinTab));
    app.preview_path(&dir.join("short.rs"));
    app.open_path(&dir.join("Cargo.toml"));
    app.open_path(&dir.join("Dockerfile"));
    let ids = |app: &App| app.editor.tabs().iter().map(|d| d.id).collect::<Vec<_>>();
    let before = ids(&app);
    assert_eq!(before[0], pin);
    app.activate_tab(0);
    app.select_tab_range(2);
    paint(&mut app);
    let (x, y) = tab_point(&app, 1);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(app.layout.tabs.right() - 1.0, y);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(ids(&app), [pin, before[3], before[1], before[2]]);
    app.run_action(Action::CloseAllTabs);
    assert_eq!(ids(&app), [pin]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn each_pane_reuses_its_own_preview_tab() {
    use winc_editor::panes::Axis;
    let dir = sample_folder("preview-per-pane");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.preview_on_click = Some(true);
    let left = app.editor.panes.focused;
    app.split_editor(Axis::Row);
    let right = app.editor.panes.focused;
    app.focus_pane(left);
    app.preview_path(&dir.join("a.txt"));
    app.focus_pane(right);
    app.preview_path(&dir.join("Dockerfile"));
    assert_eq!(app.editor.active().unwrap().name(), "Dockerfile");
    assert_eq!(app.preview_index(), app.editor.active);
    app.focus_pane(left);
    assert_eq!(app.editor.active().unwrap().name(), "a.txt");
    assert_eq!(app.preview_index(), app.editor.active);
    app.preview_path(&dir.join("Cargo.toml"));
    let names: Vec<_> = app
        .editor
        .tabs()
        .iter()
        .map(|d| d.name().into_owned())
        .collect();
    assert_eq!(names, ["short.rs", "Cargo.toml"]);
    app.settings_toggle(Setting::PreviewOnClick);
    app.settings_toggle(Setting::PreviewOnClick);
    assert!(app.preview_index().is_none());
    app.focus_pane(right);
    assert_eq!(app.editor.active().unwrap().name(), "Dockerfile");
    assert!(app.preview_index().is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn related_file_results_require_the_original_pane_and_document() {
    use crate::app::workspace::related::RelatedSearch;
    use std::sync::mpsc;
    use winc_editor::panes::Axis;
    let dir = sample_folder("related-file-source");
    let path = dir.join("short.css");
    std::fs::write(&path, "").unwrap();
    let source = dir.join("short.rs");
    let mut app = app_with(&source, false);
    let pane = app.editor.panes.focused;
    let doc = app.editor.active().unwrap().id;
    let pending = |app: &mut App| {
        let (sender, result) = mpsc::channel();
        app.disk.related = Some(RelatedSearch {
            pane,
            doc,
            path: source.clone(),
            result,
        });
        sender
    };
    let sender = pending(&mut app);
    app.poll_related_file();
    app.split_editor(Axis::Row);
    // 右窗格也显示同一文档，来源仍须匹配窗格。
    sender.send(Some(path.clone())).unwrap();
    app.poll_related_file();
    assert_eq!(app.editor.active().unwrap().id, doc);

    app.focus_pane(pane);
    let sender = pending(&mut app);
    app.open_path(&dir.join("Dockerfile"));
    sender.send(Some(path.clone())).unwrap();
    app.poll_related_file();
    assert_eq!(app.editor.active().unwrap().name(), "Dockerfile");

    app.open_path(&source);
    let superseded = pending(&mut app);
    app.go_to_related_file();
    assert_eq!(app.editor.active().unwrap().name(), "short.css");
    assert!(superseded.send(Some(path)).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 启用预览标签时，文件树中按空格依次打开的文件共用预览标签，焦点留在文件树。
#[test]
fn preview_selected_reuses_the_preview_tab() {
    let dir = sample_folder("tree-space-preview");
    let mut app = app_with(&dir, true);
    app.config.preview_on_click = Some(true);
    app.focus = Focus::Tree;
    for name in ["a.txt", "Cargo.toml"] {
        let row = row_of(&app, name);
        app.editor.workspace.as_mut().unwrap().select(Some(row));
        assert!(app.run_action(winc_keymap::Action::PreviewSelected));
    }
    assert_eq!(app.editor.tab_count(), 1);
    assert_eq!(app.preview_index(), app.editor.active);
    assert_eq!(app.focus, Focus::Tree);
    std::fs::remove_dir_all(dir).unwrap();
}
