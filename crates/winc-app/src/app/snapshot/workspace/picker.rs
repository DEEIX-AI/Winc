//! 快速打开面板（⌘P）的测试：匹配与排序、最近打开、选区预填、`文件:行:列` 跳转、选中项的移动、
//! 滚动与卡片高度动画。

use std::time::{Duration, Instant};

use super::*;
use crate::layout::ResultList;

#[test]
fn picker_row_backgrounds_leave_a_small_gap_before_the_thumb() {
    let dir = sample_folder("picker-scrollbar-gutter");
    for i in 0..20 {
        std::fs::write(dir.join(format!("gutter-other-{i:02}.txt")), "").unwrap();
    }
    for i in 0..3 {
        std::fs::write(dir.join(format!("gutter-visible-{i}.txt")), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    app.open_picker();

    for (query, overflows) in [("gutter-", true), ("gutter-visible-", false)] {
        app.overlays.picker.input.set_text(query);
        app.picker_refresh();
        app.relayout();
        let parts = PickerParts::new(app.layout.picker);
        let rows = [0, 1].map(|i| parts.row(i, 0.0));
        app.on_mouse_move(rows[1].x + 24.0, rows[1].y + rows[1].h / 2.0);
        if overflows {
            shoot_if_asked(&mut app, "picker-scrollbar-gutter");
        } else {
            paint(&mut app);
        }
        assert_eq!(app.pointer.hover, Hover::PickerRow(1));
        assert_eq!(
            app.picker_results_geometry().unwrap().thumb().is_some(),
            overflows
        );

        let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
        let pixel = |x: f32, y: f32| {
            let x = (x * SCALE) as usize;
            let y = (y * SCALE) as usize;
            image.pixels[y * image.width as usize + x]
        };
        for row in rows {
            let y = row.y + row.h / 2.0;
            // 在底色右边缘的两侧取样，空隙的位置离滑块左边还有半个逻辑像素。
            let band = pixel(row.right() - 8.5, y);
            let gap = pixel(row.right() - 7.5, y);
            assert!(!near(band, app.palette.popup_bg), "{query}: {row:?}");
            assert!(near(gap, app.palette.popup_bg), "{query}: {row:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quick_open_scrollbar_moves_the_view_without_accepting_a_row() {
    let dir = sample_folder("picker-scrollbar");
    for i in 0..30 {
        std::fs::write(dir.join(format!("scroll-file-{i:02}.txt")), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    app.open_picker();
    app.overlays.picker.input.set_text("scroll-file-");
    app.picker_refresh();
    app.picker_move(true);
    paint(&mut app);

    let geometry = app.picker_results_geometry().unwrap();
    let track = geometry.list;
    let picker = &app.overlays.picker;
    let selected = picker.selected;
    let path = picker.index.absolute(picker.hits[selected]).unwrap();
    let thumb = geometry.thumb().unwrap();
    let x = thumb.x + thumb.w / 2.0;

    // 点在轨道底部直接跳到末尾，仍在面板内，也没有点中那一行。
    click(&mut app, (x, track.bottom() - 1.0));
    let max = geometry.max_scroll();
    assert!((app.overlays.picker.scroll - max).abs() < 0.01);
    assert_eq!(app.overlays.picker.selected, selected);
    assert_eq!(app.focus, Focus::Picker);

    // 抓住滑块后移出面板，仍可拖到列表起点和终点。
    let thumb = app.picker_results_geometry().unwrap().thumb().unwrap();
    let y = thumb.y + thumb.h / 2.0;
    assert!(app.touch_drag_at(x, y));
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.pointer.drag,
        Drag::Scrollbar {
            bar: Scrollbar::Results(ResultList::Picker),
            ..
        }
    ));
    app.on_mouse_move(track.x - 8.0, track.y - 8.0);
    assert_eq!(app.overlays.picker.scroll, 0.0);
    app.on_mouse_move(track.x - 8.0, track.bottom() + 8.0);
    app.on_mouse_up(MouseButton::Left);
    assert!((app.overlays.picker.scroll - max).abs() < 0.01);
    assert!(app.overlays.picker.open);
    assert_eq!(app.overlays.picker.selected, selected);

    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(path.as_path())
    );

    app.open_picker();
    let name = path.file_name().unwrap().to_str().unwrap();
    app.overlays.picker.input.set_text(name);
    app.picker_refresh();
    paint(&mut app);
    assert_eq!(app.overlays.picker.hits.len(), 1);
    assert!(app.picker_results_geometry().unwrap().thumb().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_to_the_command_palette_reveals_its_scrollbar() {
    let dir = sample_folder("picker-scrollbar-hint");
    for i in 0..20 {
        std::fs::write(dir.join(format!("hint-{i:02}.txt")), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    app.open_picker();
    paint(&mut app);
    assert_eq!(app.overlays.picker.scroll, 0.0);
    assert!(app.picker_results_geometry().unwrap().thumb().is_some());
    assert!(app.scrollbar_tick(Instant::now()).is_some());

    assert!(
        app.scrollbar_tick(Instant::now() + Duration::from_secs(2))
            .is_none()
    );
    paint(&mut app);
    assert!(app.scrollbar_tick(Instant::now()).is_none());

    // 两个列表都超出一屏，切换时没有关闭面板，也没有改变滚动位置。
    assert!(app.run_action(crate::keymap::Action::ShowCommands));
    paint(&mut app);
    assert!(app.picker_lists_commands());
    assert_eq!(app.overlays.picker.scroll, 0.0);
    assert!(app.picker_results_geometry().unwrap().thumb().is_some());
    assert!(app.scrollbar_tick(Instant::now()).is_some());
    shoot_if_asked(&mut app, "command-palette-scrollbar");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn grabbing_a_branch_picker_scrollbar_stabilizes_the_fold_geometry() {
    use crate::app::animation::Clock;
    use crate::app::git::branch::picker::{BranchRow, PickerFold};

    let mut app = blank_app(false);
    app.overlays.picker.open = true;
    app.focus = Focus::Picker;
    let rows = |count| {
        (0..count)
            .map(|i| BranchRow::CurrentHead(format!("branch-{i}")))
            .collect::<Vec<_>>()
    };
    app.overlays.picker.anchor = GitAnchor::Compare;
    app.overlays.picker.branch_rows = Some(rows(20));
    app.overlays.picker.hits = (0..20).collect();
    app.overlays.picker.scroll = 2.0 * PICKER_ROW;
    app.relayout();

    let before = app.picker_fold_before();
    app.overlays.picker.branch_rows = Some(rows(40));
    app.overlays.picker.hits = (0..40).collect();
    app.overlays.picker.scroll = 8.0 * PICKER_ROW;
    app.overlays.picker.fold = Some(PickerFold {
        before,
        count: 20,
        expanding: true,
        clock: Clock::stopped(Duration::from_millis(180), Duration::ZERO),
    });
    app.relayout();

    let geometry = app.picker_results_geometry().unwrap();
    let thumb = geometry.thumb().unwrap();
    let x = thumb.x + thumb.w / 2.0;
    let y = thumb.y + thumb.h * 0.7;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.pointer.drag,
        Drag::Scrollbar {
            bar: Scrollbar::Results(ResultList::Picker),
            ..
        }
    ));
    assert_eq!(app.overlays.picker.scroll, geometry.scroll);
    app.on_mouse_move(x, y);
    assert_eq!(app.overlays.picker.scroll, geometry.scroll);
    app.on_mouse_move(x, y + 12.0);
    assert!(app.overlays.picker.scroll > geometry.scroll);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.overlays.picker.open);
}

#[test]
fn quick_open_finds_visited_ignored_files_without_listing_unvisited_ones() {
    let dir = sample_folder("picker-ignored-history");
    let project = dir.join("workspace");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join(".gitignore"), ".env*\n").unwrap();
    std::fs::write(project.join(".env"), "one\ntwo\n").unwrap();
    std::fs::write(project.join(".env.local"), "").unwrap();
    std::fs::write(project.join("env.txt"), "").unwrap();
    let mut app = app_with(&project, false);
    let root = app.editor.root().unwrap().to_path_buf();
    let results = |app: &mut App, query: &str| {
        app.open_picker();
        app.overlays.picker.input.set_text(query);
        app.picker_refresh();
        let picker = &app.overlays.picker;
        picker
            .hits
            .iter()
            .map(|&i| picker.index.file(i).unwrap().path.to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(results(&mut app, "env"), ["env.txt"]);
    app.close_picker();
    app.open_path(&root.join(".env"));
    assert_eq!(results(&mut app, ".env"), [".env"]);
    assert_eq!(app.picker_matched(0), [0, 1, 2, 3]);
    app.close_picker();
    app.close_tab(app.editor.active.unwrap());
    app.open_path(&root.join("env.txt"));
    let mut found = results(&mut app, "env");
    found.sort();
    assert_eq!(found, [".env", "env.txt"]);
    assert_eq!(results(&mut app, ".env:2"), [".env"]);
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(root.join(".env").as_path()));
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 0));
    app.history.files.clear();
    assert_eq!(results(&mut app, ".env"), [".env"]);
    app.close_picker();
    app.close_tab(app.editor.active.unwrap());
    app.history.files.push(root.join(".env"));
    std::fs::remove_file(root.join(".env")).unwrap();
    assert!(results(&mut app, ".env").is_empty());
    // 只是暂时不在（重新生成、切换分支）：最近打开的记录还在，文件回来后仍然列出。
    app.close_picker();
    std::fs::write(root.join(".env"), "one\n").unwrap();
    assert_eq!(results(&mut app, ".env"), [".env"]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 选中的是只在最近打开中的文件（被忽略）时后台换了文件表：换表以后仍选中它，回车打开的
/// 还是它。
#[test]
fn rewalking_keeps_a_selected_history_only_file() {
    let dir = sample_folder("picker-rewalk-history");
    let project = dir.join("workspace");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join(".gitignore"), ".env*\n").unwrap();
    std::fs::write(project.join(".env"), "").unwrap();
    for name in ["env.txt", "envoy.txt", "venv.txt"] {
        std::fs::write(project.join(name), "").unwrap();
    }
    let mut app = app_with(&project, false);
    let root = app.editor.root().unwrap().to_path_buf();
    app.open_path(&root.join(".env"));
    app.close_tab(app.editor.active.unwrap());
    app.open_picker();
    app.overlays.picker.input.set_text("env");
    app.picker_refresh();
    let picker = &app.overlays.picker;
    let selected = (picker.hits.iter())
        .position(|&i| picker.index.absolute(i).as_deref() == Some(root.join(".env").as_path()))
        .unwrap();
    app.overlays.picker.selected = selected;

    app.overlays.picker.index.refresh();
    for _ in 0..500 {
        app.picker_indexed();
        if app.overlays.picker.index.is_ready() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(app.overlays.picker.index.is_ready());
    let picker = &app.overlays.picker;
    let chosen = picker.hits.get(picker.selected).copied();
    let path = chosen.and_then(|i| picker.index.absolute(i));
    assert_eq!(path.as_deref(), Some(root.join(".env").as_path()));
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(root.join(".env").as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn picker_lists_recent_files_first_and_jumps_to_a_line() {
    let dir = search_folder("picker-recent");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.open_path(&root.join("src/config.rs"));
    app.open_path(&root.join("Cargo.toml"));
    app.open_path(&root.join("src/main.rs"));

    // 查询为空时：最近打开的文件排在最前（当前文件除外），第一条是上一个文件，回车即可切回。
    app.open_picker();
    assert_eq!(app.overlays.picker.recent, 2);
    let path = |app: &App, i: usize| {
        app.overlays
            .picker
            .index
            .file(app.overlays.picker.hits[i])
            .unwrap()
            .path
            .to_owned()
    };
    assert_eq!(path(&app, 0), "Cargo.toml");
    assert_eq!(path(&app, 1), "src/config.rs");
    // 其后是其余文件，按路径排序，且不与最近列表重复。
    let rest: Vec<String> = (2..app.overlays.picker.hits.len())
        .map(|i| path(&app, i))
        .collect();
    assert!(!rest.contains(&"Cargo.toml".to_owned()));
    // 排序不区分大小写：`a.txt` 与 `Cargo.toml` 按字母顺序排列，大写开头的文件不会全部排在前面。
    assert!(
        rest.windows(2)
            .all(|w| w[0].to_lowercase() <= w[1].to_lowercase()),
        "{rest:?}"
    );
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().name(), "Cargo.toml");

    // 查询非空时按文件名模糊匹配和匹配度排序，不显示「最近打开」分组：`cfg` 排在第一的是
    // `config.rs`。打开时焦点在输入框，回车后回到编辑区。
    app.open_picker();
    assert_eq!(app.focus, Focus::Picker);
    app.overlays.picker.input.set_text("cfg");
    app.picker_refresh();
    assert!(path(&app, 0).ends_with("config.rs"), "{}", path(&app, 0));
    app.overlays.picker.input.set_text("main");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.recent, 0);

    // `文件:行:列`：打开文件并跳转到该位置（输入的行号、列号从 1 起）。
    app.overlays.picker.input.set_text("main.rs:2:5");
    app.picker_refresh();
    let goto = winc_editor::goto::TargetPos::point(2, Some(5));
    assert_eq!(app.overlays.picker.goto, Some(goto));
    assert_eq!(path(&app, 0), "src/main.rs");
    app.picker_accept();
    assert_eq!(app.focus, Focus::Editor);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "main.rs");
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 4));

    // 只写 `:行`：在当前文件中跳转。
    app.open_picker();
    app.overlays.picker.input.set_text(":3");
    app.picker_refresh();
    assert!(app.overlays.picker.hits.is_empty());
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (2, 0));

    // 窗口失去焦点期间在外部新增了文件，回到窗口后按 ⌘P 即可搜到。
    std::fs::write(root.join("added.rs"), "").unwrap();
    app.check_disk();
    app.open_picker();
    app.overlays.picker.input.set_text("added");
    app.picker_refresh();
    assert_eq!(path(&app, 0), "added.rs");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 文件名后面的范围打开后选中，光标停在起点；粘贴的绝对路径和 `git diff` 的 `a/` 路径同样
/// 找到文件。只写位置时预览目标行，关闭面板后回到原来的位置，光标不动。
#[test]
fn quick_open_positions_select_ranges_and_preview_lines() {
    let dir = sample_folder("picker-positions");
    let long: String = (1..=300).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("long.txt"), long).unwrap();
    let mut app = app_with(&dir, false);
    let pasted = format!("{}/src/main.rs:2", app.editor.root().unwrap().display());
    for query in ["main.rs:2-3", "a/src/main.rs#L2-L3", &pasted] {
        app.open_picker();
        app.overlays.picker.input.set_text(query);
        app.picker_refresh();
        app.picker_accept();
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.name(), "main.rs", "{query}");
        assert_eq!(doc.text().line_of(doc.selection.head), 1, "{query}");
    }
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.anchor), 1);

    app.open_path(&dir.join("long.txt"));
    let scroll = |app: &App| app.editor.active().unwrap().scroll_line;
    let before = scroll(&app);
    app.open_picker();
    app.overlays.picker.input.set_text(":200");
    app.picker_refresh();
    assert!(app.overlays.picker.hits.is_empty());
    assert!(scroll(&app) > 150.0, "{}", scroll(&app));
    app.close_picker();
    assert_eq!(scroll(&app), before);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rewalking_the_folder_keeps_listing_the_old_table() {
    let dir = sample_folder("picker-rewalk");
    for i in 0..30 {
        std::fs::write(dir.join(format!("f{i:02}.txt")), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    app.open_picker();
    app.picker_refresh();
    assert!(!app.picker_indexing());

    // 回到窗口后再按 ⌘P：后台重新遍历目录，结果尚未取回（测试中没有事件循环，不会取回）。
    app.overlays.picker.index.refresh();
    app.picker_refresh();
    app.relayout();
    assert!(!app.overlays.picker.index.is_ready());
    assert!(!app.picker_indexing());
    assert!(app.overlays.picker.hits.len() > PICKER_MAX_ROWS);

    // 最后一个可见行的文件图标仍然绘制，而不是只显示一行「正在索引文件…」、下方留空。
    paint(&mut app);
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let parts = PickerParts::new(app.layout.picker);
    let last = parts.row(PICKER_MAX_ROWS - 1, 0.0);
    let mut colors = std::collections::HashSet::<u32>::new();
    for y in (last.y * SCALE) as u32..(last.bottom() * SCALE) as u32 {
        let row = (y * image.width) as usize;
        let x0 = ((last.x + PICKER_ICON_X) * SCALE) as usize;
        colors.extend(
            &image.pixels[row + x0..row + x0 + (crate::icons::FILE_WIDTH * SCALE) as usize],
        );
    }
    assert!(colors.len() > 3, "最后一行是空的");

    // 只有首次建立文件表、尚无内容可列时，才显示那一行提示文字。
    app.overlays.picker.index = winc_editor::FileIndex::spawn(&dir, || {});
    assert!(app.picker_indexing());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 编辑区有选区时，快速打开用选中的文字预填查询并全选，键入即替换；只有光标时、以及「打开
/// 最近的文件」都不预填。
#[test]
fn quick_open_prefills_the_selected_text() {
    let dir = search_folder("picker-selection");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    let text = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap();
    let from = text[..text.find("config").unwrap()].chars().count();
    app.select(from, from + "config".len());
    app.open_picker();
    let picker = &app.overlays.picker;
    assert_eq!(picker.input.text(), "config");
    assert_eq!(picker.input.selected_text(), "config");
    assert!(!picker.hits.is_empty());
    app.close_picker();

    app.open_recent_files();
    assert!(app.overlays.picker.input.text().is_empty());
    app.close_picker();

    app.select(from, from);
    app.open_picker();
    assert!(app.overlays.picker.input.text().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
