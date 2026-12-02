//! 快速打开面板（⌘P）的测试：匹配与排序、最近打开、`文件:行:列` 跳转、选中项的移动、
//! 滚动与卡片高度动画。

use super::*;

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
    assert_eq!(
        app.overlays.picker.goto,
        Some(winc_editor::goto::TargetPos::line_col(2, 5))
    );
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

#[test]
fn missing_file_with_line_does_not_jump_active_file() {
    let dir = search_folder("picker-missing-goto");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.open_path(&root.join("src/main.rs"));
    let doc_before = app.editor.active().unwrap().id;
    let pos_before = app.editor.active().unwrap().selection.head;

    app.open_picker();
    app.overlays.picker.input.set_text("does_not_exist.rs:3");
    app.picker_refresh();
    assert!(!app.overlays.picker.goto_only);
    assert!(app.overlays.picker.hits.is_empty());
    app.picker_accept();
    // 文件不存在时不应关闭面板或误跳当前文件。
    assert!(app.overlays.picker.open);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.id, doc_before);
    assert_eq!(doc.selection.head, pos_before);

    app.close_picker();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn picker_supports_prefixes_and_live_goto_preview() {
    let dir = sample_folder("picker-prefixes");
    std::fs::write(
        dir.join("lib.rs"),
        "fn helper_one() {}\nstruct Widget;\nfn helper_two() {}\n",
    )
    .unwrap();
    let mut many = String::new();
    for i in 1..=80 {
        many.push_str(&format!("line {i} alpha_needle_{i}\n"));
    }
    std::fs::write(dir.join("long.rs"), &many).unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("lib.rs"));
    app.open_path(&dir.join("long.rs"));
    paint(&mut app);

    // `:` 实时预览滚动，`Esc` 取消后复原。
    let origin_scroll = app.editor.active().unwrap().scroll_line;
    app.open_picker();
    app.overlays.picker.input.set_text(":60");
    app.picker_refresh();
    assert!(app.overlays.picker.goto_only);
    assert!(app.editor.active().unwrap().scroll_line > origin_scroll);
    app.close_picker();
    assert!((app.editor.active().unwrap().scroll_line - origin_scroll).abs() < 0.01);

    // `::` 字符偏移与负数行跳转。
    app.open_picker();
    app.overlays.picker.input.set_text(":-1");
    app.picker_refresh();
    app.picker_accept();
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .line_of(app.editor.active().unwrap().selection.head),
        80
    );

    // `@:` 按符号种类分组（Type 排在 Function 之前）。
    app.open_path(&dir.join("lib.rs"));
    app.open_symbols();
    app.overlays.picker.input.set_text("@:");
    app.picker_refresh();
    let syms = &app.overlays.picker.symbols.as_ref().unwrap().items;
    let first_kind = syms[app.overlays.picker.hits[0]].kind;
    assert_eq!(first_kind, winc_editor::symbols::SymbolKind::Type);
    app.close_picker();

    // `#` 工作区符号。
    app.open_picker();
    app.overlays.picker.input.set_text("#Widget");
    app.picker_refresh();
    assert!(!app.overlays.picker.hits.is_empty());
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().name(), "lib.rs");

    // `% ` 快速文本搜索。
    app.open_picker();
    app.overlays.picker.input.set_text("% alpha_needle_42");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "long.rs");
    assert_eq!(doc.text().line_of(doc.selection.head), 41);

    // `edt ` / `edt mru ` 切换已打开标签。
    app.open_picker();
    app.overlays.picker.input.set_text("edt mru lib");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().name(), "lib.rs");

    // `?` 前缀帮助：选中一项后把前缀填入输入框并保持面板打开。
    app.open_picker();
    app.overlays.picker.input.set_text("?");
    app.picker_refresh();
    assert!(app.overlays.picker.hits.len() >= 8);
    app.overlays.picker.selected = 1; // `>`
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert_eq!(app.overlays.picker.input.text(), ">");

    app.close_picker();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn goto_prompt_previews_scroll_and_restores_on_cancel() {
    let dir = sample_folder("goto-preview");
    let mut text = String::new();
    for i in 1..=80 {
        text.push_str(&format!("row {i}\n"));
    }
    std::fs::write(dir.join("a.txt"), &text).unwrap();
    let mut app = app_with(&dir.join("a.txt"), false);
    paint(&mut app);
    let origin = app.editor.active().unwrap().scroll_line;

    app.open_goto();
    app.focused_field().unwrap().set_text("60");
    app.goto_preview();
    assert!(app.editor.active().unwrap().scroll_line > origin);

    app.close_prompt();
    assert!((app.editor.active().unwrap().scroll_line - origin).abs() < 0.01);

    // 无效输入提交不跳转到第 1 行，保持在原处。
    app.goto_line("10");
    let at_10 = app.editor.active().unwrap().selection.head;
    app.open_goto();
    app.goto_line("not_a_number");
    assert_eq!(app.editor.active().unwrap().selection.head, at_10);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn picker_tolerates_incomplete_ranges_and_pasted_paths() {
    let dir = search_folder("picker-progressive");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let abs = root.join("src/main.rs").display().to_string();

    for query in [
        "main.rs:",
        "main.rs:2-",
        "main.rs:2:5-",
        "main.rs#L2-L",
        "main.rs(2,",
        "./src/main.rs:2-",
        "a/src/main.rs:2-",
        &format!("{abs}:2-"),
    ] {
        app.open_picker();
        app.overlays.picker.input.set_text(query);
        app.picker_refresh();
        assert!(
            !app.overlays.picker.hits.is_empty(),
            "输入 {query:?} 应保留匹配文件"
        );
        let first = app
            .overlays
            .picker
            .index
            .file(app.overlays.picker.hits[0])
            .unwrap()
            .path
            .to_owned();
        assert_eq!(first, "src/main.rs", "{query:?}");
        app.picker_accept();
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.name(), "main.rs", "{query:?}");
        if query != "main.rs:" {
            assert_eq!(doc.text().line_of(doc.selection.head), 1, "{query:?}");
        }
    }

    // 纯 `:60-` 同样保持实时预览滚动。
    let mut many = String::new();
    for i in 1..=80 {
        many.push_str(&format!("line {i}\n"));
    }
    std::fs::write(root.join("long.txt"), &many).unwrap();
    app.open_path(&root.join("long.txt"));
    paint(&mut app);
    let origin = app.editor.active().unwrap().scroll_line;
    app.open_picker();
    app.overlays.picker.input.set_text(":60-");
    app.picker_refresh();
    assert!(app.editor.active().unwrap().scroll_line > origin);
    app.close_picker();

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn workspace_symbols_refresh_after_edits_and_disk_changes() {
    let dir = sample_folder("picker-symbol-cache");
    let file = dir.join("lib.rs");
    std::fs::write(&file, "fn cached_before() {}\n").unwrap();
    let mut app = app_with(&file, false);

    app.open_picker();
    app.overlays.picker.input.set_text("#cached");
    app.picker_refresh();
    let names = |app: &App| -> Vec<String> {
        app.overlays
            .picker
            .hits
            .iter()
            .map(|&i| app.overlays.picker.workspace_symbols.items[i].name.clone())
            .collect()
    };
    assert_eq!(names(&app), vec!["cached_before"]);
    app.close_picker();

    let len = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap()
        .chars()
        .count();
    app.select(0, len);
    app.run(winc_editor::Command::Insert(
        "\n\nfn cached_after() {}\n".into(),
    ));

    app.open_picker();
    app.overlays.picker.input.set_text("#cached");
    app.picker_refresh();
    assert_eq!(names(&app), vec!["cached_after"]);
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 2);

    // 多个符号下移选中项后，后台/监听重扫使结果减少时自动裁剪 selected。
    let len = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap()
        .chars()
        .count();
    app.select(0, len);
    app.run(winc_editor::Command::Insert(
        "fn sym_a() {}\nfn sym_b() {}\nfn sym_c() {}\n".into(),
    ));
    app.open_picker();
    app.overlays.picker.input.set_text("#sym_");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits.len(), 3);
    app.close_picker();
    let len = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap()
        .chars()
        .count();
    app.select(0, len);
    app.run(winc_editor::Command::Insert("fn sym_only() {}\n".into()));
    app.open_picker();
    app.overlays.picker.input.set_text("#sym_");
    app.overlays.picker.selected = 2;
    app.workspace_symbols_refresh();
    assert_eq!(app.overlays.picker.hits.len(), 1);
    assert_eq!(app.overlays.picker.selected, 0);
    app.close_picker();

    // 「打开最近的文件」在后台换用新文件表后同步刷新，并兼容 `./` 查询前缀。
    let second = dir.join("other.rs");
    std::fs::write(&second, "fn other() {}\n").unwrap();
    app.open_path(&dir);
    app.open_path(&file);
    app.open_path(&second);
    app.open_file_picker(true);
    app.overlays.picker.input.set_text("./lib.rs:1");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits.len(), 1);
    assert!(!app.picker_matched(0).is_empty());
    app.overlays.picker.index.refresh();
    for _ in 0..500 {
        app.picker_indexed();
        if app.overlays.picker.index.is_ready() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().name(), "lib.rs");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn goto_preview_preserves_collapsed_folds_until_committed() {
    let dir = sample_folder("goto-fold-preserve");
    let mut code =
        String::from("fn folded_block() {\n    let inside_a = 1;\n    let inside_b = 2;\n}\n");
    for i in 1..=80 {
        code.push_str(&format!("fn filler_{i}() {{}}\n"));
    }
    let file = dir.join("fold.rs");
    std::fs::write(&file, &code).unwrap();
    let mut app = app_with(&file, false);
    paint(&mut app);

    app.click_fold(0);
    let rows_folded = app.editor.active().unwrap().row_count();
    let origin_scroll = app.editor.active().unwrap().scroll_line;

    // `⌃G` 预览折叠块内部行号再按 Esc 取消，不展开折叠块且精确恢复滚动位置。
    app.open_goto();
    app.focused_field().unwrap().set_text("2");
    app.goto_preview();
    assert_eq!(app.editor.active().unwrap().row_count(), rows_folded);
    app.focused_field().unwrap().set_text("70");
    app.goto_preview();
    app.close_prompt();
    assert_eq!(app.editor.active().unwrap().row_count(), rows_folded);
    assert!((app.editor.active().unwrap().scroll_line - origin_scroll).abs() < 0.01);

    // 快速打开 `:2` 预览取消同样保留折叠块。
    app.open_picker();
    app.overlays.picker.input.set_text(":2");
    app.picker_refresh();
    app.close_picker();
    assert_eq!(app.editor.active().unwrap().row_count(), rows_folded);

    // 确认跳转到折叠块内部时才展开折叠块。
    app.goto_line("3");
    assert!(app.editor.active().unwrap().row_count() > rows_folded);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .line_of(app.editor.active().unwrap().selection.head),
        2
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn workspace_symbols_include_pending_tabs_and_untitled_languages_and_retain_cache() {
    let dir = sample_folder("picker-pending-and-untitled");
    let active_file = dir.join("active.rs");
    let restored_file = dir.join("restored.rs");
    std::fs::write(&active_file, "fn active_sym() {}\n").unwrap();
    std::fs::write(&restored_file, "fn restored_pending_sym() {}\n").unwrap();

    let mut app = app_with(&dir, false);
    app.open_path(&active_file);
    let pending_idx = app.editor.open_pending(&restored_file);
    assert!(app.editor.documents[pending_idx].is_pending());

    // 新建未命名标签并手动指定为 Rust 语言。
    app.new_file();
    app.editor.active_mut().unwrap().set_language("untitled.rs");
    app.run(winc_editor::Command::Insert(
        "fn untitled_rust_sym() {}\n".into(),
    ));

    app.open_picker();
    app.overlays.picker.input.set_text("#");
    app.picker_refresh();
    let all_names: Vec<String> = app
        .overlays
        .picker
        .workspace_symbols
        .items
        .iter()
        .map(|s| s.name.clone())
        .collect();
    assert!(all_names.iter().any(|n| n == "active_sym"));
    assert!(all_names.iter().any(|n| n == "restored_pending_sym"));
    assert!(all_names.iter().any(|n| n == "untitled_rust_sym"));

    // 关闭面板保留本地已完成缓存（`ready` 仍为 true）；标记 `stale` 后重新扫描磁盘变动。
    app.close_picker();
    assert!(app.overlays.picker.workspace_symbols.ready);

    std::fs::write(&restored_file, "fn restored_updated_sym() {}\n").unwrap();
    app.overlays.picker.stale = true;
    app.open_picker();
    app.overlays.picker.input.set_text("#restored_updated");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits.len(), 1);

    // 绘制 `%` 长路径与 `edt ` 长文件名行不越界崩溃。
    let deep = dir.join("very/deeply/nested/directory/structure/for/picker/layout");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(
        deep.join("extremely_long_module_filename_for_overlay_test.rs"),
        "let target_phrase = \"needle_in_deep_path_with_extra_trailing_context_text_1234567890\";\n",
    )
    .unwrap();
    app.overlays.picker.stale = true;
    app.open_path(&deep.join("extremely_long_module_filename_for_overlay_test.rs"));
    app.open_picker();
    app.overlays.picker.input.set_text("% needle_in_deep_path");
    app.picker_refresh();
    paint(&mut app);
    app.overlays.picker.input.set_text("edt extremely_long");
    app.picker_refresh();
    paint(&mut app);
    app.close_picker();

    let _ = std::fs::remove_dir_all(&dir);
}
