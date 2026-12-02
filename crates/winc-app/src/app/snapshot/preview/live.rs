//! Markdown 预览中实时编辑的测试：光标、按键和围栏代码块。

use super::*;

#[test]
fn split_preview_follows_edits_and_scrolls() {
    let (mut app, dir) = readme("md-edit", false, PreviewMode::Split);
    let before = app.preview.markdown.height;
    // 在文末追加两段：预览变高。
    app.run(winc_editor::Command::DocEnd { extend: false });
    app.run(winc_editor::Command::Insert(
        "\n\n多一段\n\n再多一段\n".into(),
    ));
    settle(&mut app);
    assert!(app.preview.markdown.height > before);

    // 滚轮滚动预览。
    let area = app.preview.markdown.area;
    app.pointer.mouse = (area.x + 50.0, area.y + 50.0);
    app.preview.markdown.scroll_to(0.0);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -120.0,
    )));
    assert!(app.preview.markdown.scroll() > 0.0);
    // 不会滚动超过底部。
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -100_000.0,
    )));
    paint(&mut app);
    let max = app.preview.markdown.height - area.h;
    assert!((app.preview.markdown.scroll() - max).abs() < 0.5);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_full_preview_edits_the_document() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = readme("md-live", false, PreviewMode::Preview);
    // 刚打开时整篇按排版显示。
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(!shown.contains("**Rust**"));
    // 点击「启动快」：光标移到原文中对应的位置，被点击的文字位置不变。该段落仍按排版显示，
    // 只显示光标接触到的标记，即「启动快」两侧的 `*`；未接触的 `**Rust**` 不显示标记。
    let at = shown[..shown.find("启动快").unwrap()].chars().count();
    let (x, y) = point_of(&app, at);
    super::click(&mut app, (x, y));
    assert_eq!(after_caret(&app, 3), "启动快");
    let before = caret_screen_y(&app);
    paint(&mut app);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(
        shown.contains("一个用 Rust 写的") && shown.contains("*启动快*"),
        "{shown}"
    );
    assert!(!shown.contains("# winc"));
    assert!((caret_screen_y(&app) - before).abs() < 1.0);

    // 输入修改的是文档；重新解析之前，预览已显示刚输入的文字。
    app.run(winc_editor::Command::Insert("很".into()));
    paint(&mut app);
    assert!(
        crate::app::preview::markdown::laid::full_text(&app)
            .unwrap()
            .contains("很启动快")
    );
    settle(&mut app);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
            .contains("*很启动快*")
    );

    // ↓ 按显示行向下移动，移出该段后到达下一段；↑ 返回。
    let start = app.live_caret_source().unwrap();
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    paint(&mut app);
    let down = app.live_caret_source().unwrap();
    assert!(down > start);
    // 继续向下：经过提示块的标题（没有对应的原文，取块的开头），到达其正文的最后一行；保持
    // 原来的横坐标，落在该行末尾。一段折成几行取决于字体，因此逐行移动到该处，每一步都向前。
    let mut last = down;
    for _ in 0..8 {
        if after_caret(&app, 12).starts_with("\n\n## 安装") {
            break;
        }
        assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
        paint(&mut app);
        let now = app.live_caret_source().unwrap();
        assert!(now > last);
        last = now;
    }
    assert!(
        after_caret(&app, 12).starts_with("\n\n## 安装"),
        "{}",
        after_caret(&app, 12)
    );
    // 继续向下：越过块间留白到达下一个标题（保持横坐标，落在该行末尾），
    // 不因留白高于一行而停在原处或跳到文末。
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    paint(&mut app);
    assert!(
        after_caret(&app, 5).starts_with("\n\n1. "),
        "{:?}",
        after_caret(&app, 8)
    );
    // ⇧↑ 扩展选区。
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowUp), false));
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    paint(&mut app);
    assert!(!app.editor.active().unwrap().selection.is_empty());
    // 其他键交给编辑区。
    assert!(!app.markdown_key(&Key::Character("x".into()), false));
    assert!(!app.markdown_key(&Key::Named(NamedKey::ArrowLeft), false));

    // 光标到达文末：预览滚动到光标可见。
    app.run(winc_editor::Command::DocEnd { extend: false });
    paint(&mut app);
    paint(&mut app);
    let y = caret_screen_y(&app);
    let area = app.preview.markdown.area;
    assert!(y >= area.y && y < area.bottom(), "{y} {area:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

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

#[test]
fn enter_after_a_fence_closes_the_block() {
    use winit::keyboard::{Key, NamedKey};
    let enter = Key::Named(NamedKey::Enter);

    let (mut app, dir) = live_doc("md-fence", "前文\n\n后文\n");
    put_caret(&mut app, "前文", true);
    for text in ["\n\n", "```rust"] {
        app.run(winc_editor::Command::Insert(text.into()));
    }
    // 尚未解析（仍为正文段落）时同样补全闭围栏，光标位于两行围栏之间；后文不会变为代码。
    assert!(app.markdown_key(&enter, false));
    assert_eq!(with_caret(&app), "前文\n\n```rust\n|\n```\n\n后文\n");
    settle(&mut app);
    app.run(winc_editor::Command::Insert("fn x() {}".into()));
    settle(&mut app);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(
        shown.contains("fn x() {}") && shown.contains("后文"),
        "{shown}"
    );
    // 在已闭合的围栏上按回车：按普通换行处理。
    put_caret(&mut app, "```rust", true);
    let _ = app.markdown_key(&enter, false);
    assert_eq!(doc_text(&app).matches("```").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn backspace_after_a_marker_removes_it() {
    use winit::keyboard::{Key, NamedKey};
    let backspace = Key::Named(NamedKey::Backspace);

    let (mut app, dir) = live_doc(
        "md-backspace",
        "- [ ] 甲\n- 乙\n\n> 引\n\n```\n- x\n```\n\n## 题\n",
    );
    put_caret(&mut app, "甲", false);
    // 逐层移除任务框和列表记号；「乙」成为上一项中的另一段。
    assert!(app.markdown_key(&backspace, false));
    assert!(
        with_caret(&app).starts_with("- |甲\n"),
        "{}",
        with_caret(&app)
    );
    settle(&mut app);
    put_caret(&mut app, "乙", false);
    assert!(app.markdown_key(&backspace, false));
    assert!(
        with_caret(&app).contains("\n  |乙\n"),
        "{}",
        with_caret(&app)
    );
    settle(&mut app);
    put_caret(&mut app, "引", false);
    assert!(app.markdown_key(&backspace, false));
    assert!(with_caret(&app).contains("\n|引\n"), "{}", with_caret(&app));
    settle(&mut app);
    // 标题的 `#` 全部移除，成为段落。
    put_caret(&mut app, "题", false);
    assert!(app.markdown_key(&backspace, false));
    assert!(
        with_caret(&app).ends_with("\n|题\n"),
        "{}",
        with_caret(&app)
    );
    settle(&mut app);
    // 光标前还有文字或位于代码块中时，按普通删除处理，删除一个字符。
    put_caret(&mut app, "引", true);
    assert!(!app.markdown_key(&backspace, false));
    put_caret(&mut app, "x", false);
    assert!(!app.markdown_key(&backspace, false));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enter_in_the_preview_continues_lists_and_splits_paragraphs() {
    use winit::keyboard::{Key, NamedKey};
    let enter = Key::Named(NamedKey::Enter);

    let (mut app, dir) = live_doc("md-enter", "- 一\n- 二\n\n段落一\n\n```\ncode\n```\n");
    put_caret(&mut app, "二", true);
    // 列表里回车续一项，空项再回车结束列表、另起一段。
    assert!(app.markdown_key(&enter, false));
    assert_eq!(
        with_caret(&app),
        "- 一\n- 二\n- |\n\n段落一\n\n```\ncode\n```\n"
    );
    settle(&mut app);
    assert!(app.markdown_key(&enter, false));
    app.run(winc_editor::Command::Insert("新".into()));
    assert_eq!(
        with_caret(&app),
        "- 一\n- 二\n\n新|\n\n段落一\n\n```\ncode\n```\n"
    );
    // 段落中回车另起一段，⇧ 回车段内换行。
    put_caret(&mut app, "段落", true);
    assert!(app.markdown_key(&enter, false));
    assert!(with_caret(&app).contains("段落\n\n|一"));
    settle(&mut app);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    assert!(app.markdown_key(&enter, false));
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    assert!(
        with_caret(&app).contains("段落\n\n\n|一"),
        "{}",
        with_caret(&app)
    );
    // 代码块中交给编辑区按普通方式换行。
    put_caret(&mut app, "code", true);
    assert!(!app.markdown_key(&enter, false));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：单独成行的公式中没有可定位的文字，点击后光标仍应进入公式的原文，公式随之显示原文、
/// 可以编辑（`$$…$$` 和语言为 math 的围栏代码块都是如此）。
#[test]
fn clicking_a_block_formula_puts_the_caret_in_its_source() {
    for (name, formula) in [
        ("md-math-dollars", "$$\nx^2 + y^2 = z^2\n$$"),
        ("md-math-fence", "```math\nx^2 + y^2 = z^2\n```"),
    ] {
        let text = format!("前文\n\n{formula}\n\n后文\n");
        let (mut app, dir) = live_doc(name, &text);
        let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
        let at = |c: &str| shown[..shown.find(c).unwrap()].chars().count();
        let (above, below) = (point_of(&app, at("前文")), point_of(&app, at("后文")));
        // 公式在两段之间居中显示：从上往下找第一处落在公式上的点（正文的字不会落到公式的原文处）。
        let area = app.preview.markdown.area;
        let start = text.find(formula).unwrap();
        let x = area.x + area.w / 2.0;
        let middle = (above.1 as usize..below.1 as usize)
            .map(|y| (x, y as f32))
            .find(|&(x, y)| {
                crate::app::preview::markdown::laid::source_at(&app, x, y) == Some(start)
            })
            .expect("点得到公式");
        app.on_mouse_move(middle.0, middle.1);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        settle(&mut app);
        let caret = app.live_caret_source().unwrap();
        assert!(
            (start..start + formula.len()).contains(&caret),
            "{name}: {}",
            with_caret(&app)
        );
        // 光标在公式里：公式显示原文，可以直接编辑。
        let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
        assert!(shown.contains("x^2 + y^2 = z^2"), "{name}: {shown}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 回归：行内公式（如希腊字母、运算符）中没有可定位的字，点击公式时光标仍应进入公式的原文。
#[test]
fn clicking_inline_math_puts_the_caret_in_its_source() {
    let text = "前文\n\n$\\alpha\\beta\\gamma \\nabla\\partial\\infty$\n\n后文\n";
    let (mut app, dir) = live_doc("md-inline-math", text);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    let at = |c: &str| shown[..shown.find(c).unwrap()].chars().count();
    let (above, below) = (point_of(&app, at("前文")), point_of(&app, at("后文")));
    let tex = text.find("\\alpha").unwrap();
    let area = app.preview.markdown.area;
    // 从左到右、从上到下找第一处落在公式原文上的点（正文的字不会落到公式的原文处）。
    let spot = (above.1 as usize..below.1 as usize)
        .flat_map(|y| {
            (area.x as usize..area.right() as usize)
                .step_by(4)
                .map(move |x| (x, y))
        })
        .map(|(x, y)| (x as f32, y as f32))
        .find(|&(x, y)| crate::app::preview::markdown::laid::source_at(&app, x, y) == Some(tex))
        .expect("点得到公式");
    app.on_mouse_move(spot.0, spot.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    let caret = app.live_caret_source().unwrap();
    let end = text.find("$\n\n后文").unwrap();
    assert!((tex..=end).contains(&caret), "{}", with_caret(&app));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 删除键：空项上先移除记号，再删除留下的缩进并回到上一行末尾。
#[test]
fn backspace_on_an_empty_item_removes_it_in_two_steps() {
    use winit::keyboard::{Key, NamedKey};
    let back = Key::Named(NamedKey::Backspace);
    let (mut app, dir) = live_doc("md-back-item", "- 甲\n  - 乙\n  - \n\n后文\n");
    put_caret(&mut app, "  - \n", true);
    let doc = app.editor.active_mut().unwrap();
    doc.selection = winc_core::Selection::point(doc.selection.head - 1);
    settle(&mut app);
    assert!(app.markdown_key(&back, false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 甲\n  - 乙\n    |\n\n后文\n");
    assert!(app.markdown_key(&back, false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 甲\n  - 乙|\n\n后文\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 有序列表中间回车续出一项：其后各项的序号顺延，光标停在新的一项里，撤销一步恢复原文。
#[test]
fn enter_in_an_ordered_list_renumbers_the_items_below() {
    use winit::keyboard::{Key, NamedKey};
    let text = "1. 一\n2. 二\n   - 子项\n3. 三\n\n后文\n";
    let (mut app, dir) = live_doc("md-renumber", text);
    put_caret(&mut app, "一", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "1. 一\n2. |\n3. 二\n   - 子项\n4. 三\n\n后文\n"
    );
    app.run(winc_editor::Command::Undo);
    assert_eq!(doc_text(&app), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 行内格式的命令只在可编辑的预览中可用：选中的文字加上、去掉标记，没有选区时插入一对标记；
/// 代码块中不修改。
#[test]
fn format_commands_toggle_inline_marks_in_the_live_preview() {
    use crate::keymap::Action;
    let (mut app, dir) = live_doc("md-format", "正文 粗体 字\n\n```\ncode\n```\n");
    let select = |app: &mut App, needle: &str| {
        let at = doc_text(app).find(needle).unwrap();
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        let (a, b) = (rope.byte_to_char(at), rope.byte_to_char(at + needle.len()));
        doc.selection = winc_core::Selection::new(a, b);
        settle(app);
    };
    select(&mut app, "粗体");
    assert!(app.run_action(Action::MarkdownBold));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 **粗体** 字\n"));
    let sel = app.editor.active().unwrap().selection;
    assert_eq!(sel.to() - sel.from(), 2);
    assert!(app.run_action(Action::MarkdownBold));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 粗体 字\n"));
    // 高亮同样是行内格式：选中的文字加上 `==`，再来一次去掉。
    select(&mut app, "字");
    assert!(app.run_action(Action::MarkdownHighlight));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 粗体 ==字==\n"));
    assert!(app.run_action(Action::MarkdownHighlight));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 粗体 字\n"));
    put_caret(&mut app, "字", true);
    assert!(app.run_action(Action::MarkdownCode));
    assert_eq!(with_caret(&app), "正文 粗体 字`|`\n\n```\ncode\n```\n");
    app.run(winc_editor::Command::Undo);
    put_caret(&mut app, "code", false);
    let before = doc_text(&app);
    assert!(app.run_action(Action::MarkdownItalic));
    assert_eq!(doc_text(&app), before);
    // 源代码中同样可用（`markdown.shortcuts` 默认开着），关闭后同一个键执行其他命令。
    app.set_preview_mode(PreviewMode::Source);
    paint(&mut app);
    assert!(app.action_available(Action::MarkdownBold));
    app.config.markdown_shortcuts = Some(false);
    assert!(!app.action_available(Action::MarkdownBold));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shift_enter_breaks_the_line_inside_the_paragraph() {
    use crate::app::preview::markdown::laid::full_text;
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let (mut app, dir) = live_doc("md-break", "甲\n\n丙\n");
    put_caret(&mut app, "甲", true);
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    app.pointer.modifiers = ModifiersState::empty();
    app.run(winc_editor::Command::Insert("乙".into()));
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n乙\n\n丙\n");
    assert!(full_text(&app).unwrap().contains("甲\n乙"));
    // 段内换行紧凑，段落之间留出段距。
    let y = |app: &mut App, needle| {
        put_caret(app, needle, false);
        caret_screen_y(app)
    };
    let (first, second, next) = (y(&mut app, "甲"), y(&mut app, "乙"), y(&mut app, "丙"));
    assert!(
        next - second > second - first + 5.0,
        "{first} {second} {next}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在空的引用段落上回车或退格退出引用时，上面那行空引用行一并去掉，引用的末尾不多出一个
/// 空行。
#[test]
fn leaving_a_quote_drops_the_empty_quote_line() {
    use winit::keyboard::{Key, NamedKey};
    let enter = Key::Named(NamedKey::Enter);
    let backspace = Key::Named(NamedKey::Backspace);

    let (mut app, dir) = live_doc("md-quote-exit", "> 引用\n");
    put_caret(&mut app, "引用", true);
    assert!(app.markdown_key(&enter, false));
    assert_eq!(with_caret(&app), "> 引用\n>\n> |\n");
    settle(&mut app);
    assert!(app.markdown_key(&enter, false));
    assert_eq!(with_caret(&app), "> 引用\n\n|\n");

    let (mut app, _) = live_doc("md-quote-back", "> 引用\n");
    put_caret(&mut app, "引用", true);
    assert!(app.markdown_key(&enter, false));
    settle(&mut app);
    assert!(app.markdown_key(&backspace, false));
    assert_eq!(with_caret(&app), "> 引用\n\n|\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 源代码中按回车：引用、列表续写记号，空的项退出；普通段落和代码块中按普通方式换行。
#[test]
fn enter_in_markdown_source_continues_quotes_and_lists() {
    let dir = sample_folder("md-source-enter");
    let path = dir.join("SOURCE.md");
    std::fs::write(&path, "> 引用\n\n- 一\n\n段落\n\n```\n- 代码\n```\n").unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    let caret = |app: &App| {
        let doc = app.editor.active().unwrap();
        let mut text = doc_text(app);
        let at = doc.text().rope().unwrap().char_to_byte(doc.selection.head);
        text.insert(at, '|');
        text
    };
    let put = |app: &mut App, needle: &str| {
        let text = doc_text(app);
        let byte = text.find(needle).unwrap() + needle.len();
        let doc = app.editor.active_mut().unwrap();
        let pos = doc.text().rope().unwrap().byte_to_char(byte);
        doc.selection = winc_core::Selection::point(pos);
    };

    put(&mut app, "引用");
    assert!(app.source_markdown_enter());
    assert!(caret(&app).starts_with("> 引用\n> |\n"), "{}", caret(&app));
    assert!(app.source_markdown_enter());
    assert!(caret(&app).starts_with("> 引用\n\n|\n"), "{}", caret(&app));

    put(&mut app, "- 一");
    assert!(app.source_markdown_enter());
    assert!(caret(&app).contains("- 一\n- |\n"), "{}", caret(&app));
    assert!(app.source_markdown_enter());
    assert!(caret(&app).contains("- 一\n\n|\n"), "{}", caret(&app));

    put(&mut app, "段落");
    assert!(!app.source_markdown_enter());
    put(&mut app, "- 代码");
    assert!(!app.source_markdown_enter());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 全文解析超过 `INLINE_PARSE` 时，只涉及一个段落的输入仍在当帧解析，结果与全文解析相同；
/// 窗口超出预算时改为在后台解析全文。
#[test]
fn edits_to_one_block_are_parsed_in_the_same_frame() {
    use crate::app::preview::markdown::INLINE_PARSE;

    let text = "# 标题\n\n第一段正文。\n\n第二段正文。\n\n第三段正文。\n";
    let (mut app, dir) = live_doc("md-local-parse", text);
    put_caret(&mut app, "第二段正文", true);
    // 全文解析略超过预算：按比例只能当帧重新解析约八成的文字，足够解析一个段落。
    app.preview.markdown.cost = Some(INLINE_PARSE * 5 / 4);
    let serial = app.preview.markdown.parse_serial;
    app.run(winc_editor::Command::Insert("（续写）".into()));
    paint(&mut app);

    assert_ne!(app.preview.markdown.parse_serial, serial);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(shown.contains("第二段正文（续写）。"), "{shown:?}");
    let current = doc_text(&app);
    let expected = winc_preview::markdown::parse(&current).with_blank_lines(&current);
    assert_eq!(app.preview.markdown.parsed.as_deref(), Some(&expected));

    // 全文解析远超预算：一个段落也超出当帧能解析的字节数，不在界面线程上解析。
    app.preview.markdown.cost = Some(INLINE_PARSE * 1000);
    let serial = app.preview.markdown.parse_serial;
    app.run(winc_editor::Command::Insert("又".into()));
    assert!(!app.parse_markdown_inline());
    assert_eq!(app.preview.markdown.parse_serial, serial);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回预览现在的排版结果。
fn laid(app: &App) -> &crate::app::preview::markdown::laid::Laid {
    app.preview.markdown.layout.as_ref().unwrap()
}

/// 很长的文档滚动到保留的范围之外时就地刷新：视口附近的块重新排好，远处的块释放要画的项，
/// 各块的位置不变；之后输入文字，后面的块随这一块的高度变化移动。
#[test]
fn a_long_document_refreshes_the_kept_range_when_scrolled_far() {
    let mut text = String::new();
    for i in 0..600 {
        text.push_str(&format!("第 {i} 段正文，用于测试长文档的滚动和输入。\n\n"));
    }
    let (mut app, dir) = live_doc("md-near-refresh", &text);
    assert!(laid(&app).near.is_some());
    assert!(!laid(&app).blocks[0].block.is_shed());
    assert!(laid(&app).blocks[599].block.is_shed());
    let (tops, height) = (laid(&app).tops.clone(), laid(&app).height);

    app.preview.markdown.scroll_to(tops[300]);
    paint(&mut app);
    assert!(!laid(&app).blocks[300].block.is_shed());
    assert!(laid(&app).blocks[599].block.is_shed());
    assert!(laid(&app).blocks[0].block.is_shed());
    assert_eq!((&laid(&app).tops, laid(&app).height), (&tops, height));

    put_caret(
        &mut app,
        "第 300 段正文，用于测试长文档的滚动和输入。",
        true,
    );
    let next = laid(&app).tops[301];
    let extra = "补充一段较长的文字，使这一段在当前宽度下多折几行。".repeat(4);
    app.run(winc_editor::Command::Insert(extra));
    settle(&mut app);
    let dy = laid(&app).tops[301] - next;
    assert!(dy > 10.0, "{dy}");
    assert!((laid(&app).height - height - dy).abs() < 0.5);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：很长的文档中收起一节后滚动到远处再滚回来，这一节里的块仍不显示。
#[test]
fn folded_blocks_stay_hidden_after_scrolling_far_and_back() {
    let mut text = String::from("# 甲\n\n");
    for i in 0..20 {
        text.push_str(&format!("甲节第 {i} 段。\n\n"));
    }
    text.push_str("# 乙\n\n");
    for i in 0..700 {
        text.push_str(&format!("乙节第 {i} 段。\n\n"));
    }
    let (mut app, dir) = live_doc("md-near-folded", &text);
    put_caret(&mut app, "乙节第 650 段", false);
    app.toggle_heading_fold("甲");
    settle(&mut app);
    let hidden = |app: &App| {
        (1..=20)
            .map(|i| laid(app).blocks[i].block.height)
            .sum::<f32>()
    };
    app.preview.markdown.scroll_to(0.0);
    settle(&mut app);
    let after_fold = laid(&app).tops[21];
    assert_eq!(hidden(&app), 0.0);

    let middle = laid(&app).tops[350];
    app.preview.markdown.scroll_to(middle);
    settle(&mut app);
    app.preview.markdown.scroll_to(0.0);
    settle(&mut app);
    assert_eq!(hidden(&app), 0.0);
    assert_eq!(laid(&app).tops[21], after_fold);
    let _ = std::fs::remove_dir_all(&dir);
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

/// 回归：在段首或单元格末尾输入空格，空格不显示，光标不前进。
#[test]
fn leading_spaces_in_paragraph_and_table_cell_advance_caret() {
    let text = "正文\n\n| 左 | 右 |\n| --- | --- |\n| 甲 | 乙 |\n";
    let (mut app, dir) = live_doc("md-live-spaces", text);
    let caret_x = |app: &App| {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        laid.caret_point(app.live_caret_source().unwrap())
            .unwrap()
            .0
    };

    put_caret(&mut app, "正文", false);
    let p0 = caret_x(&app);
    app.run(winc_editor::Command::Insert(" ".into()));
    settle(&mut app);
    assert!(caret_x(&app) > p0 + 1.0, "段首空格未推动光标");

    put_caret(&mut app, "| 甲", true);
    let c0 = caret_x(&app);
    app.run(winc_editor::Command::Insert(" ".into()));
    settle(&mut app);
    assert!(caret_x(&app) > c0 + 1.0, "单元格尾空格未推动光标");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：脚注末尾生成的 ` ↩` 与正文排在同一段文字中，带有原文位置。
#[test]
fn the_footnote_backlink_has_no_source_position() {
    let text = "正文[^1]\n\n[^1]: 脚注说明\n";
    let (app, dir) = live_doc("md-footnote-span", text);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let footnote_block = laid
        .blocks
        .iter()
        .find(|entry| entry.block.text.contains("脚注说明"))
        .expect("应存在脚注块");
    for item in &footnote_block.block.items {
        if let winc_typeset::Item::Text {
            text,
            span: Some(span),
            ..
        } = item
            && text.contains('↩')
        {
            assert!(
                span.source.is_none(),
                "生成字符 `↩` 不应带原文起点: text={text:?} source={:?}",
                span.source
            );
        }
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

/// 回归：光标在单元格的边距（`|` 与文字之间的空格）中移动时，单元格的文字左右移动。
#[test]
fn a_cell_keeps_its_text_still_when_the_caret_enters_the_padding() {
    let text = "| 左 | 右 |\n| --- | --- |\n| 甲 | 乙 |\n";
    let (mut app, dir) = live_doc("md-live-cell-padding", text);
    let end = text.find("甲").unwrap() + "甲".len();
    let x = |app: &App| {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        laid.caret_point(end).unwrap().0
    };
    put_caret(&mut app, "甲", false);
    let inside = x(&app);
    put_caret(&mut app, " 甲", false);
    assert!((x(&app) - inside).abs() < 0.5);
    put_caret(&mut app, "甲 ", true);
    assert!((x(&app) - inside).abs() < 0.5);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：解析在后台进行时在任务列表的一项中输入，其后各项的勾选框仍指向解析结果中的位置，
/// 点击后修改的是其他文字。
#[test]
fn later_checkboxes_follow_text_typed_before_the_parse() {
    let (mut app, dir) = live_doc("md-async-tasks", "- [ ] 一\n- [ ] 二\n");
    put_caret(&mut app, "一", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    for ch in ["甲", "乙"] {
        app.run(winc_editor::Command::Insert(ch.into()));
        paint(&mut app);
    }
    let text = doc_text(&app);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let start = laid.ranges[0].start;
    let checks: Vec<usize> = (laid.blocks[0].block.items.iter())
        .filter_map(|item| match item {
            winc_typeset::Item::Check { source, .. } => Some(start + *source as usize),
            _ => None,
        })
        .collect();
    assert_eq!(checks.len(), 2);
    for at in checks {
        assert_eq!(&text[at..at + 3], "[ ]", "{at} 处不是勾选框：{text:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：行中含有 emoji 或连续中文标点（如 `（（`、`）：`，含直接字符、短码、折行与语法高亮
/// 代码块）时，End、→ 和点击行尾都能移到行尾，且光标横坐标与实际绘制的文字末尾一致。
#[test]
fn emoji_lines_reach_visual_line_end_on_end_arrow_and_click() {
    use winit::keyboard::{Key, NamedKey};

    fn open_rendered_preview(name: &str, text: &str, width: f32) -> (App, std::path::PathBuf) {
        let (mut app, dir) = live_doc(name, text);
        let fonts = crate::app::lifecycle::appearance::font_set(&app.config);
        app.frame.renderer = Some(OffscreenRenderer::unpooled(
            cpui_render::Renderer::offscreen_with(width, 600.0, 2.0, app.palette.editor_bg, &fonts)
                .unwrap(),
        ));
        app.preview.markdown.layout = None;
        settle(&mut app);
        (app, dir)
    }

    /// 在单次绘制中校验 `row_y` 同行文字段的绘制终点与测量宽度一致，返回（该行最右绘制位置，
    /// 整个文档的不同显示行数）。
    fn measure_drawn_row(app: &mut App, row_y: f32) -> (f32, usize) {
        let mut baselines: Vec<f32> = Vec::new();
        let mut rightmost = 0.0_f32;
        let laid = app.preview.markdown.layout.take().unwrap();
        app.frame.renderer.as_mut().unwrap().draw(|frame| {
            for (i, entry) in laid.blocks.iter().enumerate() {
                for item in &entry.block.items {
                    if let winc_typeset::Item::Text {
                        x,
                        baseline,
                        text: slice,
                        font,
                        span: Some(span),
                        ..
                    } = item
                    {
                        let y = laid.pad
                            + crate::app::preview::markdown::laid::line_box(
                                laid.tops[i] + baseline,
                                font.size,
                            )
                            .0;
                        if baselines.iter().all(|&b| (b - y).abs() >= 0.5) {
                            baselines.push(y);
                        }
                        if (y - row_y).abs() < 0.5 {
                            let end = slice.draw(
                                frame,
                                *font,
                                (*x, *baseline),
                                cpui_render::Color::hex(0xffffff),
                                frame.bounds(),
                            );
                            let measured = x + span.advances.iter().sum::<f32>();
                            assert!(
                                (end - measured).abs() < 0.01,
                                "{:?} 绘制到 {end}，量出 {measured}",
                                &**slice
                            );
                            rightmost = rightmost.max(end);
                        }
                    }
                }
            }
        });
        app.preview.markdown.layout = Some(laid);
        (rightmost, baselines.len())
    }

    /// 校验 `source` 处光标横坐标与所在显示行的实际绘制右边缘一致，且点击右侧空白命中 `source`。
    fn assert_caret_at_drawn_end(app: &mut App, source: usize, label: &str) -> (f32, usize) {
        let (cx, cy, ch) = app
            .preview
            .markdown
            .layout
            .as_ref()
            .unwrap()
            .caret_point(source)
            .unwrap();
        let (drawn, rows) = measure_drawn_row(app, cy);
        assert!(
            (cx - drawn).abs() < 0.01,
            "{label}: 行尾光标 {cx} 与绘制末尾 {drawn} 不一致"
        );
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let sy = app.preview.markdown.area.y - app.preview.markdown.scroll() + cy + ch / 2.0;
        let sx = laid.left + laid.width() - 1.0;
        assert_eq!(
            crate::app::preview::markdown::laid::source_at(app, sx, sy),
            Some(source),
            "{label}: 点击行尾右侧未命中预期位置"
        );
        (cy, rows)
    }

    fn press_arrow_right(app: &mut App) {
        if !app.markdown_key(&Key::Named(NamedKey::ArrowRight), false) {
            app.run(winc_editor::Command::MoveRight {
                word: false,
                extend: false,
            });
        }
        paint(app);
    }

    let cases = [
        (
            "md-emoji-literal",
            "- 🔍 追踪 (tracing)：记录每次 LLM 调用的详细信息\n- 📊 监控 (monitoring)：实时查看应用性能\n",
            800.0,
            None,
        ),
        (
            "md-emoji-shortcode",
            "- :mag: 追踪 (tracing)：记录每次 LLM 调用的详细信息\n",
            800.0,
            None,
        ),
        (
            "md-emoji-wrapped",
            "- 🔍 追踪 (tracing)：记录每次 LLM 调用的详细信息\n",
            460.0,
            Some("🔍"),
        ),
        (
            "md-cjk-punct",
            "- 追踪（（tracing））：记录每次 LLM 调用的详细信息\n",
            800.0,
            None,
        ),
        (
            "md-cjk-punct-wrapped",
            "- 追踪（（tracing））：记录每次 LLM 调用的详细信息\n",
            460.0,
            Some("追踪"),
        ),
    ];

    for (name, text, width, wrapped_first) in cases {
        let (mut app, dir) = open_rendered_preview(name, text, width);
        let line_end = text.find('\n').unwrap();

        // 1. 放在最后一个字之前按 End，到达行尾。
        put_caret(&mut app, "息", false);
        assert!(
            app.markdown_key(&Key::Named(NamedKey::End), false),
            "{name}"
        );
        paint(&mut app);
        assert_eq!(
            app.live_caret_source(),
            Some(line_end),
            "{name}: End 未到行尾"
        );

        // 2. 光标在行尾时的横坐标与该行实际绘制右边缘一致，点击右侧同样命中行尾。
        let (_, rows) = assert_caret_at_drawn_end(&mut app, line_end, name);
        if wrapped_first.is_some() {
            assert!(rows >= 2, "{name}: 预期发生折行，实际仅 {rows} 行");
        }

        // 3. 折行首行按 End 与点击行尾右侧，光标停在该行视觉末尾。
        if let Some(first_needle) = wrapped_first {
            put_caret(&mut app, first_needle, false);
            let first_y = app
                .preview
                .markdown
                .layout
                .as_ref()
                .unwrap()
                .caret_point(app.live_caret_source().unwrap())
                .unwrap()
                .1;
            assert!(
                app.markdown_key(&Key::Named(NamedKey::End), false),
                "{name}: 折行首行 End"
            );
            paint(&mut app);
            let first_end = app.live_caret_source().unwrap();
            assert!(first_end < line_end, "{name}: 首行 End 应停在折行处");
            let (fy, _) =
                assert_caret_at_drawn_end(&mut app, first_end, &format!("{name} 折行首行"));
            assert!(
                (fy - first_y).abs() < 0.5,
                "{name}: 折行首行 End 跳到了下一行"
            );
        }

        // 4. 从最后一个字之前按 → 也能到达行尾。
        put_caret(&mut app, "息", false);
        press_arrow_right(&mut app);
        assert_eq!(
            app.live_caret_source(),
            Some(line_end),
            "{name}: 按 → 未能移到行尾"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    // 5. 语法高亮代码块（未折行 + 窄宽折行，含单码点 emoji、ZWJ/键帽序列与连续中文标点）：
    // 移到行尾（Command::LineEnd、→、点击右侧）时，光标横坐标与绘制右边缘一致。
    let family = "👨\u{200d}👩\u{200d}👧";
    let keycap = "1\u{fe0f}\u{20e3}";
    let code_cases = [
        (
            "md-emoji-code",
            format!(
                "```rust\nlet x = \"🔍\"; // 🔍 追踪\nlet y = \"{family} 追踪\"; // {keycap}\n```\n"
            ),
            800.0,
            false,
        ),
        (
            "md-emoji-code-wrapped",
            format!(
                "```rust\nlet x = \"word {family} word {family} tracing {keycap}\"; // 🔍 追踪\n```\n"
            ),
            460.0,
            true,
        ),
        (
            "md-cjk-punct-code-wrapped",
            "```rust\nlet x = \"追踪（（tracing））：记录每次调用的详细信息\"; // （（测试）：\n```\n"
                .to_owned(),
            460.0,
            true,
        ),
    ];
    for (name, code_md, width, wrapped) in code_cases {
        let (mut app, dir) = open_rendered_preview(name, &code_md, width);
        for needle in ["let x", "let y"] {
            let Some(start) = code_md.find(needle) else {
                continue;
            };
            let line_end = start + code_md[start..].find('\n').unwrap();
            put_caret(&mut app, needle, false);
            // 代码块中 End 交由编辑区执行 `Command::LineEnd`。
            assert!(!app.markdown_key(&Key::Named(NamedKey::End), false));
            app.run(winc_editor::Command::LineEnd { extend: false });
            paint(&mut app);
            assert_eq!(
                app.live_caret_source(),
                Some(line_end),
                "{name} {needle}: LineEnd 未到行尾"
            );
            let (_, rows) =
                assert_caret_at_drawn_end(&mut app, line_end, &format!("{name} {needle}"));
            if wrapped {
                assert!(
                    rows >= 2,
                    "{name} {needle}: 预期代码块发生折行，实际仅 {rows} 行"
                );
            }
            // 从行尾前一个字符按 → 到达行尾。
            let prev = code_md[..line_end].char_indices().next_back().unwrap().0;
            let doc = app.editor.active_mut().unwrap();
            let pos = doc.text().rope().unwrap().byte_to_char(prev);
            doc.selection = winc_core::Selection::point(pos);
            paint(&mut app);
            press_arrow_right(&mut app);
            assert_eq!(
                app.live_caret_source(),
                Some(line_end),
                "{name} {needle}: 按 → 未到行尾"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
