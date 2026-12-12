//! Markdown 预览中实时编辑的测试：光标、按键和围栏代码块。

use super::*;

/// 回归：只看预览时文件被其他程序改写，整个重新读入之后预览仍可直接编辑，左侧仍写原文行号。
#[test]
fn the_full_preview_stays_editable_after_the_file_changes_on_disk() {
    let (mut app, dir) = live_doc("md-live-reload", "# 标题\n\n第一段\n");
    assert!(app.markdown_live());

    // 改的不只是末尾，整个重新读入；文件变长了，修改时间相同也能检测到变化。
    let changed = "# 标题\n\n改过的第一段\n\n第二段\n";
    std::fs::write(dir.join("LIVE.md"), changed).unwrap();
    app.sync_documents(|_| true);
    settle(&mut app);
    assert_eq!(doc_text(&app), changed);
    assert!(app.markdown_live());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：输入之后、重新解析之前，光标所在块的范围来自上一版文档。文档变短或范围落在多字节
/// 字符中间时，绘制或按回车不应 panic（发布版中 panic 即进程中止）。
#[test]
fn edits_before_the_next_parse_keep_the_live_block_inside_the_text() {
    use winit::keyboard::{Key, NamedKey};

    let text =
        "第一段中文\n\n第二段中文内容\n\n| 表头 | 中 |\n| - | - |\n| 一 | 二 |\n\n最后一段\n";
    for keep in ["", "中", "中文\n\n表", "第一段中文\n\n第"] {
        let (mut app, dir) = live_doc("md-stale", text);
        // 按后台解析处理：输入之后的排版与按键仍依据上一版的解析结果。
        app.preview.markdown.cost = Some(std::time::Duration::MAX);
        let doc = app.editor.active_mut().unwrap();
        let count = doc.text().rope().unwrap().len_chars();
        doc.selection = winc_core::Selection::new(0, count);
        // 整篇替换为更短的文字，不等待重新解析：后台的解析结果仍属于上一版。
        app.run(winc_editor::Command::Insert(keep.into()));
        let count = app
            .editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .len_chars();
        for at in 0..=count {
            app.editor.active_mut().unwrap().selection = winc_core::Selection::point(at);
            let rope = app.editor.active().unwrap().text().rope().unwrap().clone();
            if let Some(live) = app.live_leaf() {
                let _ = rope.byte_slice(live.range.clone());
                let _ = rope.byte_slice(live.leaf.clone());
            }
            app.markdown_key(&Key::Named(NamedKey::Enter), false);
            paint(&mut app);
            app.run(winc_editor::Command::Undo);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 回归：解析超过预算、在后台进行时连续输入汉字，光标越过下一块、下一项或下一格在解析结果
/// 中的起点，跳到其中。
#[test]
fn async_multibyte_typing_stays_in_current_block_and_table_cell() {
    let text = "甲\n\n乙\n\n- 项一\n- 项二\n\n| 左 | 右 |\n| --- | --- |\n| 一 | 二 |\n";
    let (mut app, dir) = live_doc("md-async-cjk", text);
    let caret = |app: &App| {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        laid.caret_point(app.live_caret_source().unwrap()).unwrap()
    };

    // 段落：落后于后台解析时输入多个汉字，光标仍停在第一段同一行并向右推进。
    put_caret(&mut app, "甲", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    let p0 = caret(&app);
    for ch in ["一", "二", "三", "四"] {
        app.run(winc_editor::Command::Insert(ch.into()));
        paint(&mut app);
        let p = caret(&app);
        assert!((p.1 - p0.1).abs() < 1.0, "段落光标跳行: {p0:?} -> {p:?}");
        assert!(p.0 > p0.0, "段落光标未前进: {p0:?} -> {p:?}");
    }
    settle(&mut app);

    // 列表项：同一容器内的兄弟项同步平移，光标不跳到下一项。
    put_caret(&mut app, "项一", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    let l0 = caret(&app);
    for ch in ["丙", "丁", "戊"] {
        app.run(winc_editor::Command::Insert(ch.into()));
        paint(&mut app);
        let l = caret(&app);
        assert!((l.1 - l0.1).abs() < 1.0, "列表光标跳项: {l0:?} -> {l:?}");
        assert!(l.0 > l0.0, "列表光标未前进: {l0:?} -> {l:?}");
    }
    settle(&mut app);

    // 表格单元格：后续列同步平移，输入多字节中文不跳列。
    put_caret(&mut app, "| 一", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    let t0 = caret(&app);
    let mut prev_x = t0.0;
    for ch in ["天", "地", "玄", "黄"] {
        app.run(winc_editor::Command::Insert(ch.into()));
        paint(&mut app);
        let t = caret(&app);
        assert!(
            (t.1 - t0.1).abs() < 1.0,
            "表格光标换行/跳行: {t0:?} -> {t:?}"
        );
        assert!(t.0 > prev_x, "表格光标未前进: {prev_x} -> {t:?}");
        prev_x = t.0;
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 将光标放到第一处 `needle` 之后（`after` 为假时之前）并重绘，不等待后台解析。
fn move_caret(app: &mut App, needle: &str, after: bool) {
    let text = doc_text(app);
    let byte = text.find(needle).unwrap() + if after { needle.len() } else { 0 };
    let doc = app.editor.active_mut().unwrap();
    let pos = doc.text().rope().unwrap().byte_to_char(byte);
    doc.selection = winc_core::Selection::point(pos);
    paint(app);
}

/// 回归：解析在后台进行时输入，之后把光标移回前面（行首、上一块），光标所在的块被识别为上一块。
#[test]
fn moving_back_before_the_parse_keeps_the_caret_block() {
    let (mut app, dir) = live_doc("md-async-back", "甲\n\n乙\n\n丙\n");
    put_caret(&mut app, "丙", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    app.run(winc_editor::Command::Insert("一".into()));
    paint(&mut app);
    app.run(winc_editor::Command::LineStart { extend: false });
    paint(&mut app);
    let text = doc_text(&app);
    let live = app.live_leaf().unwrap();
    assert_eq!(live.leaf.start, text.find("丙").unwrap());
    // 移到改动之前的块：该块与其后未改动的块位置不变，改动之后的块按新增的字节后移。
    move_caret(&mut app, "甲", true);
    let live = app.live_leaf().unwrap();
    assert_eq!((live.block, live.leaf.start), (0, 0));
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let starts: Vec<usize> = laid.ranges.iter().map(|r| r.start).collect();
    assert!(starts.contains(&text.find("乙").unwrap()), "{starts:?}");
    assert!(starts.contains(&text.find("丙").unwrap()), "{starts:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 可编辑的预览停在长文档开头时，切到其他标签再切回，图片重新加载后预览仍停在开头。
///
/// 光标停在上次的位置，在屏幕外且不显示，不作为滚动的基准。
#[test]
fn switching_tabs_keeps_the_preview_at_the_top() {
    let dir = sample_folder("md-switch-tabs");
    let path = dir.join("LONG.md");
    let text: String = (0..120)
        .map(|i| format!("## 第 {i} 节\n\n![图](pic.svg)\n\n第 {i} 段的正文。\n\n"))
        .collect();
    std::fs::write(&path, text).unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300"></svg>"#;
    std::fs::write(dir.join("pic.svg"), svg).unwrap();
    let code = dir.join("main.py");
    std::fs::write(&code, "print(1)\n").unwrap();
    let mut app = app_with(&dir, false);
    app.editor.preview_defaults[winc_editor::PreviewKind::Markdown as usize] = PreviewMode::Preview;
    // 第 50 节正文中的位置。
    app.state
        .set_place(&path, |place| place.text = Some((304, 2, 280)));
    app.open_path(&path);
    settle(&mut app);
    let markdown = app.editor.active().unwrap().id;
    assert!(!app.live_caret_shown());
    assert_eq!(app.preview.markdown.scroll(), 0.0);

    // 切走时预览释放排版和图片，切回后重新排版并加载图片。
    app.open_path(&code);
    app.prepare_frame();
    paint(&mut app);
    app.activate_tab(app.editor.index_of(markdown).unwrap());
    app.prepare_frame();
    settle(&mut app);
    assert_eq!(app.preview.markdown.scroll(), 0.0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 可编辑预览中全选链接的可见文字后删除，连同隐藏的 `[` 和 `](url)` 一并删掉；只选部分文字时
/// 保留链接结构（#1632）。
#[test]
fn deleting_selected_link_label_in_live_preview_removes_whole_link() {
    use winit::keyboard::{Key, NamedKey};
    let dir = sample_folder("md-delete-link");
    let path = dir.join("doc.md");
    std::fs::write(
        &path,
        "# [标题](https://example.com)\n\n看 [文档](https://winc.dev) 与 [参考][ref]\n\n[ref]: https://example.org\n",
    )
    .unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);

    let content = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };

    // 1. 全选标题中链接的全部可见文字「标题」后退格，不残留 `[](https://example.com)`。
    let text = content(&app);
    let start = text.find("标题").unwrap();
    let (a, b) = (
        text[..start].chars().count(),
        text[..start + "标题".len()].chars().count(),
    );
    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(a, b);
    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    assert_eq!(
        content(&app),
        "# \n\n看 [文档](https://winc.dev) 与 [参考][ref]\n\n[ref]: https://example.org\n"
    );

    // 2. 全选引用式链接的可见文字「参考」后删除，连同 `[` 与 `][ref]` 一并删除。
    let text = content(&app);
    let start = text.find("参考").unwrap();
    let (a, b) = (
        text[..start].chars().count(),
        text[..start + "参考".len()].chars().count(),
    );
    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(a, b);
    assert!(app.markdown_key(&Key::Named(NamedKey::Delete), false));
    assert_eq!(
        content(&app),
        "# \n\n看 [文档](https://winc.dev) 与 \n\n[ref]: https://example.org\n"
    );

    // 3. 只选「文档」中的「文」后删除，仍保留链接结构。
    let text = content(&app);
    let start = text.find("文档").unwrap();
    let (a, b) = (
        text[..start].chars().count(),
        text[..start + "文".len()].chars().count(),
    );
    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(a, b);
    assert!(!app.markdown_key(&Key::Named(NamedKey::Delete), false));
    let _ = std::fs::remove_dir_all(&dir);
}
