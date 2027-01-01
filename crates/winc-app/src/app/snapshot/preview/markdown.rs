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

fn split_markdown(text: &str) -> (App, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("split.md");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Split);
    app.wait_for_markdown();
    app.paint_now();
    (app, dir)
}

#[test]
fn preview_reference_uses_selected_code_lines_and_the_clicked_line() {
    use crate::app::input::context_menu::MenuCommand;

    let text = "# 示例\n\n```rust\nlet a = 1;\nlet b = 2;\nlet c = 3;\n```\n";
    let (mut app, _dir) = split_markdown(text);
    let md = &app.preview.markdown;
    let layout = md.layout.as_ref().unwrap();
    let shown = layout.text(0, layout.chars());
    let offset = |s: &str| shown[..shown.find(s).unwrap()].chars().count();
    let (x, y, h) = layout.caret_point(text.find("let c").unwrap()).unwrap();
    let point = (layout.left + x + 1.0, md.area.y + y + h / 2.0 - md.scroll());

    // 反向选择前两行代码，选区终点是第三行行首，源码光标仍在文首。
    app.select_in_markdown(offset("let c"), offset("let a"));
    app.preview.markdown.focused = true;
    app.run_action(winc_keymap::Action::CopyReference);
    assert_eq!(app.clipboard.copied.as_deref(), Some("split.md:4-5"));

    // 第三行首字的左半边紧邻选区末尾，点中的是选区外的字符。
    right_click(&mut app, point);
    app.run_menu_command(MenuCommand::CopyReference);
    assert_eq!(app.clipboard.copied.as_deref(), Some("split.md:6"));
}

#[test]
fn split_markdown_clips_the_heading_above_the_body() {
    let (mut app, _dir) = split_markdown(&"# Heading\n".repeat(80));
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

    let (mut app, _dir) = split_markdown(&"# Heading\n".repeat(80));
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
fn copying_a_fold_to_eof_keeps_it_closed_through_list_renumbering() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fold.md");
    let original = format!("1. before\n# H\n{}1. end", "body\n".repeat(60));
    std::fs::write(&path, &original).unwrap();
    let mut app = app_with(&path, false);
    app.focus = Focus::Editor;
    let doc = app.editor.active_mut().unwrap();
    let last = doc.text().line_count() - 1;
    doc.fold_lines(1, last);
    // 拖到文末空白处，选区终点在折叠块的隐藏末行。
    doc.selection = Selection::new(0, doc.text().end_pos());

    app.run(Command::CopyLines { down: true });
    let copied = doc_text(&app);
    assert!(copied.contains("1. end\n2. before"));
    let folds = [(1, last), (last + 2, last * 2 + 1)];
    assert_eq!(app.editor.active().unwrap().folded(), folds);
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), original);
    assert_eq!(app.editor.active().unwrap().folded(), [(1, last)]);
    app.run(Command::Redo);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc_text(&app), copied);
    assert_eq!(doc.folded(), folds);
    assert_eq!(doc.selection.head, doc.text().end_pos());
    assert_eq!(doc.scroll_line, 0.0);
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

#[test]
fn pinned_toc_prevents_wide_table_left_bleed() {
    let md = "---\nname: agent\ndescription: A long YAML front matter value that renders as a wide metadata table at the top of the document.\n---\n\n# Heading 1\n\n## Heading 2\n\n| A | B | C | D | E | F |\n| --- | --- | --- | --- | --- | --- |\n| 1111111111 | 2222222222 | 3333333333 | 4444444444 | 5555555555 | 6666666666 |\n";
    let (mut app, dir) = live_doc("md-pinned-toc-bleed", md);
    app.panels.sidebar.visible = false;
    app.config.markdown_line_numbers = Some(false);

    // 关闭大纲指示条且无行号、块手柄时，宽表格与 YAML 头信息表格可向两侧留白延伸。
    app.config.markdown_outline = Some(false);
    app.state.markdown_toc_pinned = false;
    paint(&mut app);
    let bleed = app.preview.markdown.layout.as_ref().unwrap().key.bleed;
    assert!(bleed.0 > 0.0 && bleed.1 > 0.0);

    // 显示大纲指示条（无论是否钉住目录）时，指示条紧贴正文左侧，表格不再向左延伸以免重叠，右侧仍可延伸。
    app.config.markdown_outline = None;
    paint(&mut app);
    let bleed = app.preview.markdown.layout.as_ref().unwrap().key.bleed;
    assert_eq!(bleed.0, 0.0);
    assert!(bleed.1 > 0.0);

    app.state.markdown_toc_pinned = true;
    paint(&mut app);
    let bleed = app.preview.markdown.layout.as_ref().unwrap().key.bleed;
    assert_eq!(bleed.0, 0.0);
    assert!(bleed.1 > 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 宽于预览区域的图：全屏按钮在露出的部分内。全屏查看时按住主修饰键滚动缩放图，不改变字号。
#[test]
fn a_wide_diagram_opens_and_zooms_in_the_full_view() {
    use crate::app::preview::markdown::laid::EXPAND;
    use winit::event::TouchPhase;

    let row: String = (0..24)
        .map(|i| format!("  A{i}[Node number {i}] --> A{}\n", i + 1))
        .collect();
    let md = format!("# T\n\n```mermaid\nflowchart LR\n{row}```\n");
    let (mut app, dir) = live_doc("md-wide-diagram", &md);
    let area = app.preview.markdown.area;
    let diagram = app.hits.markdown_codes[0];
    assert!(diagram.right() > area.right());
    app.pointer.mouse = (area.x + area.w / 2.0, diagram.y + 10.0);
    paint(&mut app);
    let button = (app.hits.markdown_links.iter())
        .find(|(_, url, ..)| url.as_str() == EXPAND)
        .unwrap()
        .0;
    assert!(button.x >= area.x && button.right() <= area.right());

    click(&mut app, (button.x + 14.0, button.y + 14.0));
    paint(&mut app);
    let zoom = |app: &App| app.preview.markdown.diagram.as_ref().unwrap().zoom;
    let (before, size) = (zoom(&app), app.config.markdown_size);
    app.pointer.mouse = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    app.pointer.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, 1.0), TouchPhase::Moved);
    assert_ne!(zoom(&app), before);
    assert_eq!(app.config.markdown_size, size);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn preview_copy_writes_styled_html_for_readonly_and_live_preview() {
    let md = "# Heading\n\nIntro **bold** end.\n\n- item\n";
    let (mut app, _dir) = split_markdown(md);
    let layout = app.preview.markdown.layout.as_ref().unwrap();
    let shown = layout.text(0, layout.chars());
    let char_pos = |s: &str| shown[..shown.find(s).unwrap()].chars().count();

    // 只读预览跨块选择：写入带样式 HTML，且不标记为编辑区源码 HTML。
    app.select_in_markdown(char_pos("Heading"), char_pos("item") + 4);
    app.preview.markdown.focused = true;
    app.copy(false);
    let copied = app.clipboard.copied.clone().expect("plain text copied");
    let html = app.clipboard.copied_html.clone().expect("styled html");
    assert!(copied.contains("Heading") && copied.contains("bold") && copied.contains("item"));
    assert!(
        html.contains("<h1 ") && html.contains("<strong>bold</strong>") && html.contains("<ul ")
    );
    assert!(!app.clipboard.holds_editor_html(&copied));

    // 只读预览段内部分选区：仅输出选中的加粗片段。
    app.select_in_markdown(char_pos("bold"), char_pos("bold") + 4);
    app.preview.markdown.focused = true;
    app.copy(false);
    let partial_html = app.clipboard.copied_html.clone().expect("partial html");
    assert!(partial_html.contains("<strong>bold</strong>"));
    assert!(!partial_html.contains("Intro") && !partial_html.contains("end"));

    // 可编辑预览：复制带格式 Markdown 源码时同时写入富文本 HTML，并保留源码 HTML 标记。
    let (mut live, live_dir) = live_doc("md-live-rich-copy", md);
    live.editor.active_mut().unwrap().selection = winc_core::Selection::new(0, md.len());
    live.copy(false);
    let live_copied = live.clipboard.copied.clone().expect("live text copied");
    let live_html = live.clipboard.copied_html.clone().expect("live rich html");
    assert!(live_html.contains("<h1 ") && live_html.contains("<strong>bold</strong>"));
    assert!(live.clipboard.holds_editor_html(&live_copied));
    let _ = std::fs::remove_dir_all(&live_dir);
}

#[test]
fn math_array_renders_vertical_and_horizontal_rules() {
    let md = "$$\nM=\n\\frac1{\\sqrt{20}}\n\\begin{array}{c|cc}\n & |0\\rangle_B & |1\\rangle_B\\\\ \\hline\n|0\\rangle_A&3&1\\\\\n|1\\rangle_A&1&3\n\\end{array}.\n$$\n";
    let (app, _dir) = split_markdown(md);
    let layout = app.preview.markdown.layout.as_ref().unwrap();
    let items = &layout.blocks[0].block.items;
    assert!(
        !items.iter().any(
            |item| matches!(item, winc_typeset::Item::Text { text, .. } if text.contains("\\hline"))
        ),
        "\\hline should be rendered as a rule instead of an error node"
    );
    assert!(
        items.iter().any(
            |item| matches!(item, winc_typeset::Item::Fill { rect, .. } if rect.h > rect.w * 4.0)
        ),
        "expected vertical column rule fill"
    );
    assert!(
        items.iter().any(
            |item| matches!(item, winc_typeset::Item::Fill { rect, .. } if rect.w > rect.h * 4.0)
        ),
        "expected horizontal hline fill"
    );
}

/// SVG 源码按图片排版：围栏块里的 SVG 与正文里直接写的 `<svg>` 都绘制成图片；光标进入围栏块
/// 编辑时仍显示源码，渲染结果留在下方（与 mermaid 图一致）。
#[test]
fn svg_source_lays_out_as_a_picture() {
    use std::time::{Duration, Instant};

    use winc_typeset::Item;

    const FENCE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="90"><rect width="320" height="90" rx="10" fill="#eef2ff" stroke="#6366f1" stroke-width="2"/><circle cx="45" cy="45" r="22" fill="#6366f1"/><text x="90" y="52" font-size="20" fill="#1e1b4b">SVG 图片</text></svg>"##;
    const INLINE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" rx="4" fill="#22c55e"/></svg>"##;
    let text = format!(
        "# SVG\n\n行内图标：{INLINE} 夹在一段文字中间。\n\n```svg\n{FENCE}\n```\n\n结尾段落。\n"
    );
    let (mut app, dir) = live_doc("markdown-svg-picture", &text);

    // 图片在后台读取：等到排版里出现围栏块那张 320×90 的图片。
    let fence_size = |app: &App| {
        let laid = app.preview.markdown.layout.as_ref()?;
        laid.blocks
            .iter()
            .flat_map(|block| block.block.items.iter())
            .find_map(|item| match item {
                Item::Image { rect, .. } if rect.w > 100.0 => Some((rect.w, rect.h)),
                _ => None,
            })
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut size = None;
    while Instant::now() < deadline {
        app.poll_markdown();
        paint(&mut app);
        size = fence_size(&app);
        if size.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        size,
        Some((320.0, 90.0)),
        "围栏块里的 SVG 应按自身宽高排成图片"
    );

    // 行内 `<svg>` 按 40×20 排在同一段文字里，段落的文字只留下图片占位。
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let inline = laid
        .blocks
        .iter()
        .find(|block| block.block.text.contains("行内图标"))
        .expect("含行内图标的段落");
    let (rect, paragraph) = inline
        .block
        .items
        .iter()
        .find_map(|item| match item {
            Item::Image { rect, .. } if rect.w < 100.0 => Some((*rect, inline.block.text.as_ref())),
            _ => None,
        })
        .expect("行内 SVG 应排成图片");
    assert_eq!((rect.w, rect.h), (40.0, 20.0));
    assert!(rect.x > 0.0, "图片跟在“行内图标：”之后");
    assert!(!paragraph.contains("rect"), "SVG 源码不再作为文字显示");

    shoot_if_asked(&mut app, "markdown-svg");

    // 在围栏块里编辑：源码框在上，渲染结果仍在下。
    app.start_live_editing();
    put_caret(&mut app, "```svg", true);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let block = laid
        .blocks
        .iter()
        .find(|block| block.block.text.contains("SVG 图片"))
        .expect("显示源码的围栏块");
    let pictures = block
        .block
        .items
        .iter()
        .filter(|item| matches!(item, Item::Image { .. }))
        .count();
    assert_eq!(pictures, 1, "显示源码时下方仍应有一张渲染结果");
    assert!(block.block.height > 90.0, "源码框与渲染结果一起占位");

    let _ = std::fs::remove_dir_all(&dir);
}
