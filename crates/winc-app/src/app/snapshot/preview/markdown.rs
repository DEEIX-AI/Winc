//! Markdown 预览的测试：各类块的排版、目录、链接和滚动。

use super::*;

#[test]
fn pasting_urls_and_spreadsheet_cells_rewrites_them() {
    let (mut app, dir) = live_doc("md-paste-link", "见文档。\n\n`代码`\n\n```\n块\n```\n");
    let select = |app: &mut App, needle: &str| {
        let text = doc_text(app);
        let byte = text.find(needle).unwrap();
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        let (a, b) = (
            rope.byte_to_char(byte),
            rope.byte_to_char(byte + needle.len()),
        );
        doc.selection = winc_core::Selection::new(a, b);
    };
    select(&mut app, "文档");
    assert_eq!(
        app.markdown_paste(" https://a.dev/x\n").as_deref(),
        Some("[文档](https://a.dev/x)")
    );
    assert_eq!(
        app.markdown_paste("https://a.dev/(1)").as_deref(),
        Some("[文档](<https://a.dev/(1)>)")
    );
    // 不是网址、没有选区、在行内代码或代码块中时按普通方式粘贴。
    assert!(app.markdown_paste("文字").is_none());
    assert!(app.markdown_paste("https://a.dev x").is_none());
    select(&mut app, "代码");
    assert!(app.markdown_paste("https://a.dev").is_none());
    select(&mut app, "块");
    assert!(app.markdown_paste("https://a.dev").is_none());
    put_caret(&mut app, "见", true);
    assert!(app.markdown_paste("https://a.dev").is_none());
    // 切换回源代码：预览已释放解析结果，按围栏判断代码块。
    app.set_preview_mode(PreviewMode::Source);
    settle(&mut app);
    assert!(app.preview.markdown.parsed.is_none() && app.preview.markdown.layout.is_none());
    select(&mut app, "块");
    assert!(app.markdown_paste("https://a.dev").is_none());
    select(&mut app, "文档");
    assert!(app.markdown_paste("https://a.dev").is_some());

    // 没有选区时图片网址写成图片，表格单元格写成单独成块的表格。
    put_caret(&mut app, "见文档。", true);
    let image = app.markdown_paste("https://a.dev/shot.PNG?raw=1");
    assert_eq!(image.as_deref(), Some("![](https://a.dev/shot.PNG?raw=1)"));
    assert!(app.markdown_paste("https://a.dev/page").is_none());
    let table = app.markdown_paste("名称\t数量\n苹果\t3\n");
    let expected = "\n\n| 名称 | 数量 |\n| --- | --- |\n| 苹果 | 3 |";
    assert_eq!(table.as_deref(), Some(expected));

    let _ = std::fs::remove_dir_all(&dir);
}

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
fn clipboard_html_requires_an_editable_markdown_preview_and_additional_structure() {
    let (mut app, dir) = live_doc("md-paste-rich", "前文\n");
    put_caret(&mut app, "前文", true);
    let plain = "References\nSee [47].";
    let html = "<h2>References</h2><p>See [47].</p>";
    app.clipboard.copied_html = Some(html.to_owned());
    assert_eq!(
        app.markdown_html_paste(plain).as_deref(),
        Some("\n\n## References\n\nSee &#91;47&#93;.")
    );

    // 已有正确的 Markdown 源文，即使 HTML 转换的排版与原文不同，也原样粘贴。
    assert!(
        app.markdown_html_paste("## References\nSee [47].")
            .is_none()
    );

    app.clipboard.copied_html = Some("<p>plain text</p>".to_owned());
    assert!(app.markdown_html_paste("plain text").is_none());

    app.clipboard.copied_html = Some(html.to_owned());
    app.set_preview_mode(PreviewMode::Source);
    settle(&mut app);
    assert!(app.markdown_html_paste(plain).is_none());
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);

    let setting = crate::layout::Setting::MarkdownRichPaste;
    assert!(app.switch_on(setting));
    app.settings_toggle(setting);
    assert!(!app.switch_on(setting));
    app.clipboard.copied = Some(plain.to_owned());
    app.paste();
    assert!(doc_text(&app).contains(plain));
    assert!(!doc_text(&app).contains("## References"));

    let path = dir.join("plain.txt");
    std::fs::write(&path, "").unwrap();
    let mut plain_app = app_with(&path, false);
    plain_app.clipboard.copied = Some(plain.to_owned());
    plain_app.clipboard.copied_html = Some(html.to_owned());
    plain_app.paste();
    assert_eq!(doc_text(&plain_app), plain);
    let _ = std::fs::remove_dir_all(&dir);
}
