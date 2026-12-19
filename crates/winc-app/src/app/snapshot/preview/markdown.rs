//! Markdown 预览的测试：各类块的排版、目录、链接和滚动。

use super::*;

/// 回归（#426）：从别的编辑器复制几百行粘贴到 Markdown 文档里，只粘贴进前面几十行。剪贴板里的
/// HTML 片段被写入的程序截短（片段范围按字符计算，内容含中文时结尾提前），转换后的代码块代替了
/// 完整的纯文本。HTML 只是纯文本的开头一段时改用纯文本；完整的照常写成代码块。
#[test]
fn a_cut_short_html_copy_pastes_the_whole_text() {
    let (mut app, dir) = live_doc("md-paste-cut", "前文\n");
    put_caret(&mut app, "前文", true);
    let lines: Vec<String> = (1..=300)
        .map(|i| format!("let x{i} = \"第{i}行\";"))
        .collect();
    let text = lines.join("\n");
    let html = |count: usize| format!("<pre>{}</pre>", lines[..count].join("\n"));
    app.clipboard.copied = Some(text.clone());
    // 截短的片段没有结束标签。
    app.clipboard.copied_html = Some(html(40).trim_end_matches("</pre>").to_owned());
    app.paste();
    assert!(doc_text(&app).ends_with(&format!("{text}\n")));
    assert!(!doc_text(&app).contains("```"));

    app.run(winc_editor::Command::Insert("\n\n".into()));
    app.clipboard.copied_html = Some(html(300));
    app.paste();
    assert!(doc_text(&app).ends_with(&format!("```\n{text}\n```\n")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn select_all_in_code_block_selects_code_first_then_document() {
    let md = "Intro prose.\n\n```rust\nlet a = 1;\nlet b = 2;\n```\n\nMiddle prose.\n\n```rust\nlet c = 3;\n```\n";
    let (mut app, dir) = live_doc("md-select-all-code", md);
    let layout = app.preview.markdown.layout.as_ref().unwrap();
    let full = layout.text(0, layout.chars());
    let offset = full.find("let a").unwrap();
    let from = full[..offset].chars().count();
    let to = from + "let a".chars().count();

    // 选区位于第一个代码块内：第一次全选仅选中该代码块。
    app.preview.markdown.selection = Some((from, to));
    app.markdown_select_all();
    assert_eq!(
        app.markdown_selected_text().as_deref(),
        Some("let a = 1;\nlet b = 2;")
    );

    // 已全选该代码块后再次全选：扩大到整篇文档。
    app.markdown_select_all();
    let whole = app.markdown_selected_text().unwrap();
    assert!(whole.contains("Intro prose."));
    assert!(whole.contains("let c = 3;"));

    // 选区位于正文中：直接全选整篇文档。
    app.preview.markdown.selection = Some((0, 5));
    app.markdown_select_all();
    assert_eq!(app.markdown_selected_text().as_deref(), Some(full.as_str()));

    let _ = std::fs::remove_dir_all(&dir);
}

fn split_markdown() -> (App, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("split.md");
    std::fs::write(&path, "# Heading\n".repeat(80)).unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Split);
    app.wait_for_markdown();
    app.paint_now();
    (app, dir)
}

#[test]
fn split_markdown_clips_the_heading_above_the_body() {
    let (mut app, _dir) = split_markdown();
    let area = app.preview.markdown.area;
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let (left, pad) = (laid.left, laid.pad);
    // 将第一个标题的下边缘移至正文上方的留白中。
    app.scroll_markdown_to(laid.blocks[0].block.height + pad / 2.0);
    paint_once(&mut app);

    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let x = (left * SCALE) as usize..((area.right() - pad) * SCALE) as usize;
    let top = (area.y * SCALE) as usize;
    let body = ((area.y + pad) * SCALE) as usize;
    let width = image.width as usize;
    let background = image.pixels[top * width + x.start];
    let ink = |y: usize| {
        image.pixels[y * width..][x.clone()]
            .iter()
            .any(|&pixel| pixel != background)
    };
    assert!(!(top..body).any(ink));
    assert!((body..body + (100.0 * SCALE) as usize).any(ink));
}

#[test]
fn split_markdown_wheel_up_from_bottom() {
    use winit::event::TouchPhase;

    let (mut app, _dir) = split_markdown();
    let source = app.layout.text;
    app.on_mouse_move(source.x + 40.0, source.y + 80.0);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -100.0), TouchPhase::Moved);
    app.paint_now();
    let max = app.max_scroll_line();
    let bottom = app.preview.markdown.scroll();
    assert_eq!(app.editor.active().unwrap().scroll_line, max);

    let area = app.preview.markdown.area;
    app.on_mouse_move(area.x + area.w / 2.0, area.y + 80.0);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, 1.0), TouchPhase::Moved);
    let target = app.preview.markdown.scroll();
    assert!(target < bottom);
    // 按窗口绘制的方式将源代码的滚动位置对齐到像素，预览仍须保留滚轮的位移。
    app.paint_now();
    assert_eq!(app.preview.markdown.scroll(), target);
    assert!(app.editor.active().unwrap().scroll_line < max);

    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -1.0), TouchPhase::Moved);
    app.paint_now();
    assert_eq!(bottom, app.preview.markdown.max_scroll());
    assert_eq!(app.preview.markdown.scroll(), bottom);
    assert_eq!(app.editor.active().unwrap().scroll_line, max);
}

#[test]
fn markdown_loads_base64_and_svg_data_images_without_remote_images() {
    use std::time::{Duration, Instant};

    use crate::app::preview::markdown::{ImageSlot, image_path};

    // 1x1 PNG 与 4x4 SVG（后者使用 HTML <img> 且逗号后带空白）。
    let png_url = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let svg_url = "data:image/svg+xml;base64, PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI0IiBoZWlnaHQ9IjQiLz4=";
    let md = format!("![png]({png_url})\n\n<img src=\"{svg_url}\" alt=\"svg\">\n");

    let (mut app, dir) = live_doc("markdown-base64-images", &md);
    app.config.markdown_remote_images = Some(false);
    app.paint_now();

    // 未保存文档（doc = None）且禁用远程图片时也能解析 data:image/... 路径键。
    let png_key = image_path(None, png_url, false).expect("png data key");
    let svg_key = image_path(None, svg_url, false).expect("svg data key");

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.poll_markdown();
        let ready = |key: &PathBuf| {
            matches!(
                app.preview.markdown.images.get(key),
                Some(ImageSlot::Ready { .. })
            )
        };
        if ready(&png_key) && ready(&svg_key) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let size_of = |key: &PathBuf| match app.preview.markdown.images.get(key) {
        Some(ImageSlot::Ready { width, height, .. }) => Some((*width, *height)),
        _ => None,
    };
    assert_eq!(size_of(&png_key), Some((1, 1)));
    assert_eq!(size_of(&svg_key), Some((4, 4)));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn code_block_wrap_toggle_persists_state_and_enables_horizontal_scroller() {
    let long_code = format!(
        "```rust\nfn build_pipeline(input: &str) -> Result<String, Error> {{\n    let long_value = \"{}\";\n    Ok(format!(\"{{input}}: {{long_value}}\"))\n}}\n```\n",
        "segment_".repeat(26)
    );
    let (mut app, dir) = live_doc("md-code-wrap-toggle", &long_code);
    app.set_preview_mode(PreviewMode::Preview);
    paint(&mut app);

    // 默认开启自动换行：长代码行折成多行，不创建横向滚动区域。
    let laid = app
        .preview
        .markdown
        .layout
        .as_ref()
        .expect("markdown layout");
    let wrapped_height = laid.blocks[0].block.height;
    assert!(laid.blocks[0].block.scrolls.is_empty());

    // 悬停代码块露出换行切换按钮，点击后切换到横向滚动并记住状态。
    let code_rect = app.hits.markdown_codes[0];
    app.on_mouse_move(code_rect.x + 12.0, code_rect.y + 12.0);
    shoot_if_asked(&mut app, "md-code-wrap-on");
    let idx = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, url, ..)| url == crate::app::preview::markdown::laid::CODE_WRAP)
        .expect("code block hover should expose wrap toggle button");
    app.open_markdown_link(idx);
    assert!(app.state.markdown_code_nowrap);

    // State 持久化往返保留 `markdown_code_nowrap`。
    let roundtrip = winc_config::State::parse(&app.state.to_json());
    assert!(roundtrip.markdown_code_nowrap);

    // 重排后代码块单行显示并注册横向 Scroller（高度小于折行态）。
    shoot_if_asked(&mut app, "md-code-wrap-off");
    let laid = app
        .preview
        .markdown
        .layout
        .as_ref()
        .expect("markdown layout");
    let block = &laid.blocks[0].block;
    assert!(block.height < wrapped_height);
    assert_eq!(block.scrolls.len(), 1);
    assert!(block.scrolls[0].max() > 0.0);
    assert!(block.scrolls[0].bg.is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn source_list_tab_rechecks_fences_after_an_earlier_edit() {
    use winit::keyboard::{ModifiersState, NamedKey};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("list.md");
    std::fs::write(&path, "1. first\n2. ").unwrap();
    let mut app = app_with(&path, false);
    app.focus = Focus::Editor;
    app.run(Command::DocEnd { extend: false });
    app.press_editor_key(NamedKey::Tab);
    assert_eq!(doc_text(&app), "1. first\n   1. ");
    app.pointer.modifiers = ModifiersState::SHIFT;
    app.press_editor_key(NamedKey::Tab);
    assert_eq!(doc_text(&app), "1. first\n2. ");

    app.pointer.modifiers = ModifiersState::empty();
    app.run(Command::DocStart { extend: false });
    app.run(Command::Insert("```\n".into()));
    app.run(Command::DocEnd { extend: false });
    app.press_editor_key(NamedKey::Tab);
    assert_eq!(doc_text(&app), "```\n1. first\n2.  ");
}

#[test]
fn shifting_a_list_preserves_blank_lines_and_selection_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("list.md");
    let original = "1. A\r\n2. 中文\r\n \t\r\n   - child";
    std::fs::write(&path, original).unwrap();
    let mut app = app_with(&path, false);
    app.focus = Focus::Editor;
    let selection = Selection::new(11, 9);
    app.editor.active_mut().unwrap().selection = selection;
    app.press_editor_key(winit::keyboard::NamedKey::Tab);
    let shifted = "1. A\r\n   1. 中文\r\n \t\r\n      - child";
    assert_eq!(doc_text(&app), shifted);
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), original);
    assert_eq!(app.editor.active().unwrap().selection, selection);
    app.run(Command::Redo);
    assert_eq!(doc_text(&app), shifted);
    assert_eq!(
        app.editor.active().unwrap().selection,
        Selection::new(14, 12)
    );
}

/// 构造块数超过 `SHED_BLOCKS` 的 Markdown 文档，并停在首次预览排版之前。
fn long_markdown_for_incremental(name: &str, paragraphs: usize) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("long.md");
    let mut text = String::from("# Long\n\n");
    for i in 0..paragraphs {
        let tail = if i + 1 == paragraphs {
            " TAILTOKEN"
        } else {
            ""
        };
        text.push_str(&format!(
            "第 {i} 段 **粗体** 与 [链接 {i}](https://example.com/{i})，混排 English text。{tail}\n\n"
        ));
    }
    std::fs::write(&path, &text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.wait_for_markdown();
    app.preview.markdown.catch_up.budget = Some(std::time::Duration::ZERO);
    (app, dir)
}

fn long_markdown_sync(name: &str, paragraphs: usize) -> (App, PathBuf) {
    let (mut app, dir) = long_markdown_for_incremental(name, paragraphs);
    app.preview.markdown.catch_up.budget = None;
    paint_once(&mut app);
    (app, dir)
}

fn finish_markdown_layout(app: &mut App) -> usize {
    let mut frames = 0;
    while app
        .preview
        .markdown
        .layout
        .as_ref()
        .is_some_and(|l| l.pending())
        && frames < 4096
    {
        paint_once(app);
        frames += 1;
    }
    assert!(
        !app.preview.markdown.layout.as_ref().unwrap().pending(),
        "分帧排版未完成"
    );
    frames
}

#[test]
fn long_markdown_first_frame_is_incremental_and_matches_full_layout() {
    let paragraphs = 520;
    let (mut app, dir) = long_markdown_for_incremental("md-incremental-first", paragraphs);
    // 普通点击留下的零长度选区和早先遗留的查找条件不应逼整篇同步排版。
    app.preview.markdown.selection = Some((0, 0));
    app.bars.search.query = "stale query".into();
    paint_once(&mut app);
    let area = app.preview.markdown.area;
    let scroll = app.preview.markdown.scroll();
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(laid.pending());
    assert_eq!(laid.ranges.len(), laid.blocks.len());
    assert_eq!(laid.lines.len(), laid.blocks.len());
    assert!(laid.stale.iter().filter(|&&s| s).count() > 0);
    // 首次可见的块已是真实排版；未轮到的块只是未完成占位。
    let view = crate::layout::drawn_scroll(scroll) - laid.pad;
    let visible = laid.blocks_in(view, view + area.h);
    assert!(!visible.is_empty());
    for i in visible {
        assert!(!laid.stale[i], "可见块 {i} 应已真实排版");
        assert!(!laid.blocks[i].block.text.is_empty());
    }
    let placeholders = laid.stale.iter().filter(|&&stale| stale).count();
    assert!(placeholders > 0);
    let frames = finish_markdown_layout(&mut app);
    assert!(frames > 1, "首次布局应分帧完成");

    let (mut sync, dir2) = long_markdown_sync("md-incremental-sync", paragraphs);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let expected = sync.preview.markdown.layout.as_ref().unwrap();
    assert_eq!(laid.blocks.len(), expected.blocks.len());
    assert_eq!(laid.height, expected.height);
    assert_eq!(laid.tops, expected.tops);
    assert_eq!(laid.starts, expected.starts);
    assert_eq!(laid.chars, expected.chars);
    assert_eq!(laid.ranges, expected.ranges);
    assert_eq!(laid.lines, expected.lines);
    assert_eq!(laid.sync_points(2000), expected.sync_points(2000));
    for (a, b) in laid.blocks.iter().zip(&expected.blocks) {
        assert_eq!(a.hash, b.hash);
        assert_eq!(a.content, b.content);
        assert_eq!(a.block.height, b.block.height);
        assert_eq!(&*a.block.text, &*b.block.text);
        assert_eq!(a.block.anchors, b.block.anchors);
    }
    let view = crate::layout::drawn_scroll(app.preview.markdown.scroll()) - laid.pad;
    let visible = laid.blocks_in(view, view + area.h);
    for i in visible.clone() {
        assert!(!laid.blocks[i].block.is_shed());
        assert!(!laid.blocks[i].block.items.is_empty());
        assert_eq!(
            laid.blocks[i].block.items.len(),
            expected.blocks[i].block.items.len()
        );
    }
    // 释放了绘制项的离屏块仍保留所有链接的地址和位置。
    for i in 0..paragraphs {
        let url = format!("https://example.com/{i}");
        for (a, b) in laid.blocks.iter().zip(&expected.blocks) {
            assert_eq!(a.block.link_box(&url), b.block.link_box(&url));
        }
    }
    // 全选、复制与查找用全文在完成后与同步排版一致。
    let all = expected.text(0, expected.chars());
    app.preview.markdown.selection = Some((0, laid.chars()));
    sync.preview.markdown.selection = Some((0, expected.chars()));
    assert_eq!(app.markdown_selected_text().as_deref(), Some(all.as_str()));
    assert_eq!(app.markdown_selected_text(), sync.markdown_selected_text());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn long_markdown_anchor_and_far_jump_keep_visible_blocks_real() {
    let dir = sample_folder("md-incremental-jump");
    let path = dir.join("long.md");
    let mut text = String::from("# Long\n\n");
    for i in 0..261 {
        text.push_str(&format!(
            "## Section {i}\n\n第 {i} 段 **粗体** 与 [链接 {i}](https://example.com/{i})。\n\n"
        ));
    }
    std::fs::write(&path, &text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.wait_for_markdown();
    app.preview.markdown.catch_up.budget = Some(std::time::Duration::ZERO);
    let id = app.editor.active().unwrap().id;
    // 打开文档即跳到一个远离顶部、仍在估算范围内的标题。
    app.preview.markdown.pending_anchor = Some((id, "section-260".into()));
    paint_once(&mut app);
    let area = app.preview.markdown.area;
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(laid.pending());
    // 标题锚点对应的块首帧即真实排出，并滚到屏幕附近。
    let target = (0..laid.blocks.len())
        .find(|&i| {
            laid.blocks[i]
                .block
                .anchors
                .iter()
                .any(|(slug, _)| slug == "section-260")
        })
        .expect("目标标题块");
    assert!(!laid.stale[target]);
    assert!(!laid.blocks[target].block.is_shed(), "目标标题块应有绘制项");
    assert!(!laid.blocks[target].block.items.is_empty());
    assert!(laid.blocks[target].block.text.contains("260"));
    let scroll = app.preview.markdown.scroll();
    assert!(scroll > 0.0);
    let visible = laid.blocks_in(scroll, scroll + area.h);
    assert!(visible.contains(&target), "目标块应出现在首屏可见范围");
    let mut link_block = None;
    for i in visible.clone() {
        let block = &laid.blocks[i].block;
        assert!(!laid.stale[i], "目标视口块 {i} 应已真实排版");
        if block.text.is_empty() {
            continue;
        }
        assert!(!block.is_shed(), "目标视口文字块 {i} 不应释放绘制项");
        assert!(!block.items.is_empty(), "目标视口文字块 {i} 应有绘制项");
        if block.text.contains("链接 260") {
            link_block = Some(i);
        }
    }
    let link_block = link_block.expect("目标段落应可见");
    let url = "https://example.com/260";
    assert!(laid.blocks[link_block].block.items.iter().any(|item| {
        matches!(item, winc_typeset::Item::Link { url: item_url, .. } if &**item_url == url)
    }));
    assert!(laid.blocks[link_block].block.link_box(url).is_some());

    // 分帧尚未结束时跳到文末附近：当帧可见块也必须真实排版并保留绘制项。
    let bottom = (laid.height + laid.pad * 2.0 - area.h).max(0.0);
    app.scroll_markdown_to(bottom);
    paint_once(&mut app);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(laid.pending());
    let scroll = app.preview.markdown.scroll();
    let visible = laid.blocks_in(scroll, scroll + area.h);
    assert!(!visible.is_empty());
    let mut visible_text = false;
    for i in visible.clone() {
        let block = &laid.blocks[i].block;
        assert!(!laid.stale[i], "跳转后的可见块 {i} 应已真实排版");
        if !block.text.is_empty() {
            visible_text = true;
            assert!(!block.is_shed(), "跳转后的可见文字块 {i} 不应释放绘制项");
            assert!(!block.items.is_empty(), "跳转后的可见文字块 {i} 应有绘制项");
        }
    }
    assert!(visible_text, "跳转后的可见区域应有真实文字");
    let frames = finish_markdown_layout(&mut app);
    assert!(frames > 1);
    // 完成后刷新到文末附近时也能就地补排，不残留占位块。
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(!laid.pending());
    let last = laid
        .blocks
        .iter()
        .rposition(|entry| !entry.block.text.is_empty())
        .unwrap();
    assert!(laid.blocks[last].block.text.contains("260"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn long_markdown_pending_select_all_waits_for_full_text() {
    let (mut app, dir) = long_markdown_for_incremental("md-pending-select-all", 520);
    paint_once(&mut app);
    let partial = {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        assert!(laid.pending());
        // 未补齐时全选前先记下短排版：首个真实可见块已排，但全文尚未完成。
        (laid.chars(), laid.blocks.len())
    };
    // 首帧刚结束、未先 finish_markdown_layout 就全选：先补齐再建立真实选区。
    app.markdown_select_all();
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(!laid.pending(), "全选应等待全文补齐");
    let chars = laid.chars();
    assert!(chars > partial.0, "补齐后的全文应更长");
    assert_eq!(app.preview.markdown.selection, Some((0, chars)));
    let selected = app.markdown_selected_text().expect("全选应有文字");
    assert_eq!(selected.chars().count(), chars);
    assert!(selected.contains("TAILTOKEN"), "全选不应漏掉文末文字");
    assert_eq!(selected, laid.text(0, chars));

    let (mut sync, dir2) = long_markdown_sync("md-pending-select-all-sync", 520);
    sync.markdown_select_all();
    assert_eq!(selected, sync.markdown_selected_text().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn long_markdown_pending_find_tail_word_waits_for_full_doc() {
    let (mut app, dir) = long_markdown_for_incremental("md-pending-find-tail", 520);
    // 只读预览让查找走预览排版文字（markdown_find_doc）而不是编辑器原文。
    app.editor.active_mut().unwrap().readonly = true;
    paint_once(&mut app);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(laid.pending());
    // 首帧后立刻查只出现在文末的词；不得缓存半篇预览文字。
    assert!(app.run_action(crate::keymap::Action::Find));
    app.bars.find.input.set_text("TAILTOKEN");
    app.bars.search.query = "TAILTOKEN".into();
    app.search_changed();
    // 查找在仍分帧时不读取旧结果，先等待真实布局完成后的公共入口消费。
    assert!(app.preview.markdown.find_resume.is_some());
    assert!(app.preview.markdown.find_doc.is_none());
    paint_once(&mut app);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(!laid.pending(), "查找应等待全文补齐");
    let find_text = app
        .preview
        .markdown
        .find_doc
        .as_ref()
        .expect("应装入完整预览文字")
        .text_range(0, usize::MAX)
        .unwrap();
    assert_eq!(find_text.chars().count(), laid.chars());
    assert!(find_text.contains("TAILTOKEN"));
    // 推进搜索结果，文末词必须能找到并被选中。
    let mut found = false;
    for _ in 0..500 {
        app.advance_search();
        let doc = app.preview.markdown.find_doc.as_ref().unwrap();
        if app
            .bars
            .search
            .matches()
            .iter()
            .any(|&(a, b)| doc.text_range(a, b).as_deref() == Some("TAILTOKEN"))
        {
            found = true;
            break;
        }
    }
    assert!(found, "全文查找应能找到只在文末出现的词");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn long_markdown_far_pending_target_keeps_items_and_links() {
    let (mut app, dir) = long_markdown_for_incremental("md-pending-target", 520);
    let (id, pos) = {
        let doc = app.editor.active().unwrap();
        let chars = doc.text().rope().unwrap().len_chars();
        (doc.id, chars.saturating_sub(2))
    };
    app.preview.markdown.target = Some((id, pos));
    paint_once(&mut app);
    let area = app.preview.markdown.area;
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(laid.pending());
    let scroll = app.preview.markdown.scroll();
    assert!(scroll > 0.0);
    let visible = laid.blocks_in(scroll, scroll + area.h);
    let mut tail = None;
    for i in visible.clone() {
        let block = &laid.blocks[i].block;
        assert!(!laid.stale[i], "定位后的可见块 {i} 应已真实排版");
        if block.text.is_empty() {
            continue;
        }
        assert!(!block.is_shed(), "定位后的可见文字块 {i} 不应释放绘制项");
        assert!(!block.items.is_empty(), "定位后的可见文字块 {i} 应有绘制项");
        if block.text.contains("TAILTOKEN") {
            tail = Some(i);
        }
    }
    let tail = tail.expect("文末目标段落应可见");
    let url = "https://example.com/519";
    assert!(!laid.blocks[tail].block.is_shed());
    assert!(!laid.blocks[tail].block.items.is_empty());
    assert!(laid.blocks[tail].block.items.iter().any(|item| {
        matches!(item, winc_typeset::Item::Link { url: item_url, .. } if &**item_url == url)
    }));
    assert!(laid.blocks[tail].block.link_box(url).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn long_markdown_pending_far_selection_and_drag_unit_remap() {
    let dir = sample_folder("md-pending-selection-remap");
    let path = dir.join("long.md");
    let mut text = String::from("# Long\n\n");
    for i in 0..261 {
        let word = if i == 260 { "TARGETWORD260" } else { "other" };
        text.push_str(&format!(
            "## Section {i}\n\n第 {i} 段 {word} **粗体** 与 [链接 {i}](https://example.com/{i})。\n\n"
        ));
    }
    std::fs::write(&path, &text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.wait_for_markdown();
    app.preview.markdown.catch_up.budget = Some(std::time::Duration::ZERO);
    app.editor.active_mut().unwrap().readonly = true;
    let id = app.editor.active().unwrap().id;
    app.preview.markdown.pending_anchor = Some((id, "section-260".into()));
    paint_once(&mut app);
    assert!(app.preview.markdown.layout.as_ref().unwrap().pending());
    let word_source = text.find("TARGETWORD260").unwrap();
    let (point, area, scroll) = {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let (x, y, h) = laid
            .caret_point(word_source)
            .expect("目标词位置应在已排版的可见块中");
        (
            (
                laid.left + x + 1.0,
                app.preview.markdown.area.y - app.preview.markdown.scroll() + y + h / 2.0,
            ),
            app.preview.markdown.area,
            app.preview.markdown.scroll(),
        )
    };
    assert!(area.contains(point.0, point.1));
    assert!(scroll > 0.0);
    // 双击选词，同时留下按词扩展的 drag_unit。
    click(&mut app, point);
    click(&mut app, point);
    assert_eq!(
        app.markdown_selected_text().as_deref(),
        Some("TARGETWORD260")
    );
    let old_selection = app.preview.markdown.selection.expect("应有选区");
    let old_unit = app.preview.markdown.drag_unit.expect("双击应有拖选单位");
    assert_eq!(old_unit.0, 2);
    assert_eq!(old_unit.1, old_selection);

    // 前序占位块开始补齐后，绝对字符偏移改变，选区和拖选单位都仍指向同一个词。
    for _ in 0..12 {
        paint_once(&mut app);
    }
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(laid.pending());
    let moved_selection = app.preview.markdown.selection.expect("选区应保留");
    assert_ne!(
        moved_selection, old_selection,
        "前序块补齐后选区偏移应随块内位置重映射"
    );
    assert_eq!(
        app.markdown_selected_text().as_deref(),
        Some("TARGETWORD260")
    );
    assert_eq!(app.preview.markdown.drag_unit.unwrap().1, moved_selection);

    // 真实鼠标反向跨块拖选（从段落末尾到标题词），补齐后仍复制同一段文字。
    let (from_point, to_point, expected_drag) = {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let area = app.preview.markdown.area;
        let scroll = app.preview.markdown.scroll();
        let target_source = text.find("TARGETWORD260").unwrap();
        let heading_source = text.find("Section 260").unwrap();
        let point = |source: usize| {
            let (x, y, h) = laid.caret_point(source).unwrap();
            (laid.left + x + 1.0, area.y - scroll + y + h / 2.0)
        };
        let start = point(target_source + 4);
        let end = point(heading_source + 3);
        // 预期为从更靠前标题词到更靠后目标词之间的整段可见文字。
        let heading_block = (0..laid.blocks.len())
            .find(|&i| laid.blocks[i].block.text.contains("Section 260"))
            .unwrap();
        let target_block = (0..laid.blocks.len())
            .find(|&i| laid.blocks[i].block.text.contains("TARGETWORD260"))
            .unwrap();
        let heading_text = &laid.blocks[heading_block].block.text;
        let target_text = &laid.blocks[target_block].block.text;
        let heading_char = heading_text[..heading_text.find("Section").unwrap() + 3]
            .chars()
            .count();
        let target_char = target_text[..target_text.find("TARGET").unwrap() + 4]
            .chars()
            .count();
        let range = (
            laid.starts[heading_block] + heading_char,
            laid.starts[target_block] + target_char,
        );
        let expected = laid.text(range.0, range.1);
        (start, end, (range, expected))
    };
    app.pointer.last_click = None;
    app.on_mouse_move(from_point.0, from_point.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(to_point.0, to_point.1);
    app.on_mouse_up(MouseButton::Left);
    let dragged = app.preview.markdown.selection.expect("拖选应有选区");
    assert!(
        dragged.0 > dragged.1,
        "反向拖选起点应在终点之后：{dragged:?}"
    );
    assert_eq!(
        app.markdown_selected_text().as_deref(),
        Some(expected_drag.1.as_str())
    );
    for _ in 0..8 {
        paint_once(&mut app);
    }
    assert_eq!(
        app.markdown_selected_text().as_deref(),
        Some(expected_drag.1.as_str()),
        "跨块反向拖选补齐后不应错位"
    );

    // 全部补齐后仍复制同一词。
    let word_range = {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let block = (0..laid.blocks.len())
            .find(|&i| laid.blocks[i].block.text.contains("TARGETWORD260"))
            .unwrap();
        let text = &laid.blocks[block].block.text;
        let start = text[..text.find("TARGETWORD260").unwrap()].chars().count();
        let end = start + "TARGETWORD260".chars().count();
        (laid.starts[block] + start, laid.starts[block] + end)
    };
    app.preview.markdown.selection = Some(word_range);
    app.preview.markdown.drag_unit = Some((2, word_range));
    finish_markdown_layout(&mut app);
    assert_eq!(
        app.markdown_selected_text().as_deref(),
        Some("TARGETWORD260")
    );
    assert_eq!(
        app.preview.markdown.drag_unit.unwrap().1,
        app.preview.markdown.selection.unwrap()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn long_markdown_pending_cross_gap_copy_waits_for_full_text() {
    let dir = sample_folder("md-pending-copy-gap");
    let path = dir.join("long.md");
    let mut text = String::from("# Long\n\n");
    for i in 0..261 {
        let word = if i == 260 { "TARGETWORD260" } else { "other" };
        text.push_str(&format!(
            "## Section {i}\n\n第 {i} 段 {word} **粗体** 与 [链接 {i}](https://example.com/{i})。\n\n"
        ));
    }
    std::fs::write(&path, &text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.wait_for_markdown();
    app.preview.markdown.catch_up.budget = Some(std::time::Duration::ZERO);
    app.editor.active_mut().unwrap().readonly = true;
    let id = app.editor.active().unwrap().id;
    app.preview.markdown.pending_anchor = Some((id, "section-260".into()));
    paint_once(&mut app);
    // 跨过中间尚未排版的块建立选区：旧排版文字会截断，显式复制应等待全文补齐并重映射。
    let (old_selection, old_truncated_len) = {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        assert!(laid.pending());
        let first = (0..laid.blocks.len())
            .find(|&i| laid.blocks[i].block.text.contains("Section 0"))
            .expect("顶部块");
        let last = (0..laid.blocks.len())
            .find(|&i| laid.blocks[i].block.text.contains("TARGETWORD260"))
            .expect("目标块");
        assert!(!laid.stale[first] && !laid.stale[last]);
        let start = laid.starts[first];
        let end = laid.starts[last] + laid.blocks[last].block.text.chars().count();
        let range = (start, end);
        (range, laid.text(range.0, range.1).chars().count())
    };
    app.preview.markdown.selection = Some(old_selection);
    app.copy(false);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(!laid.pending(), "显式复制应等待全文补齐");
    let selection = app.preview.markdown.selection.expect("复制后选区应保留");
    let copied = app.clipboard.copied.clone().expect("剪贴板应有文字");
    assert!(
        copied.chars().count() > old_truncated_len,
        "复制不应只有截断的可见部分"
    );
    assert!(copied.contains("Section 130"), "中间块补齐后应在复制内容中");
    assert!(copied.contains("TARGETWORD260"));
    assert_eq!(copied, laid.text(selection.0, selection.1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pending_find_resume_callback_checks_doc_and_request() {
    use crate::app::preview::markdown::{FindResume, FindResumeAction};
    let (mut app, dir) = long_markdown_for_incremental("md-find-resume", 520);
    app.editor.active_mut().unwrap().readonly = true;
    paint_once(&mut app);
    assert!(app.preview.markdown.layout.as_ref().unwrap().pending());
    let doc = app.preview.markdown.doc;
    // 模拟 Wayland 上 paint_then 延后返回：先进入等待状态，再用回调续做首次查找。
    let request = app.preview.markdown.find_request.wrapping_add(1);
    app.preview.markdown.find_request = request;
    app.preview.markdown.find_resume = Some(FindResume {
        doc,
        request,
        action: FindResumeAction::SearchChanged,
    });
    app.bars.find.input.set_text("TAILTOKEN");
    app.bars.search.query = "TAILTOKEN".into();
    app.preview.markdown.catch_up.complete_once = true;
    paint_once(&mut app);
    assert!(!app.preview.markdown.layout.as_ref().unwrap().pending());
    let find_text = app
        .preview
        .markdown
        .find_doc
        .as_ref()
        .expect("回调应建立完整查找文档")
        .text_range(0, usize::MAX)
        .unwrap();
    assert!(find_text.contains("TAILTOKEN"));
    assert!(app.preview.markdown.find_resume.is_none());

    // 文档或请求已变的旧回调不得再动作。
    app.preview.markdown.find_doc = None;
    app.preview.markdown.find_request = request + 1;
    app.preview.markdown.find_resume = Some(FindResume {
        doc,
        request,
        action: FindResumeAction::Next { backwards: false },
    });
    app.consume_markdown_find_resume();
    assert!(app.preview.markdown.find_doc.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
