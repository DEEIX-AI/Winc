//! Markdown 预览的显示选项：正文宽度、钉住标题列表、可编辑预览的原文行号和代码块的行号。

use winc_editor::PreviewMode;

use super::*;

/// 能否预览取决于文档当前的语言：未保存的新文件和扩展名不符的文件在状态栏中选择语言后可以预览；
/// 预览中换成不可预览的语言时回到源代码。
#[test]
fn the_preview_follows_the_chosen_language() {
    use winc_editor::PreviewKind;
    let language = |id: &str| winc_syntax::find(id).unwrap();
    let dir = sample_folder("preview-by-language");
    let mut app = app_with(&dir.join("short.rs"), false);
    let kind = |app: &App| app.editor.active().unwrap().preview_kind();
    let mode = |app: &App| app.editor.active().unwrap().preview_mode();

    // 新建的文件没有路径，语言为纯文本，不能预览；选择 Markdown 后可以预览并完成排版。
    app.new_file();
    assert!(app.editor.active().unwrap().path.is_none());
    assert_eq!(kind(&app), None);
    app.use_language(language("markdown"));
    assert_eq!(kind(&app), Some(PreviewKind::Markdown));
    app.run(Command::Insert(
        "# 标题\n\n正文 ![图](a.png)\n\n## 小节\n".into(),
    ));
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);
    let text = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(text.contains("标题") && text.contains("小节"), "{text}");

    // 预览中换成不可预览的语言：回到源代码，文字正常显示。
    app.use_language(winc_syntax::detect("plain.unknown"));
    settle(&mut app);
    assert_eq!((kind(&app), mode(&app)), (None, PreviewMode::Source));
    assert!(app.editor.active().unwrap().shows_text());

    // 分栏时换成另一种可预览的语言：先回到源代码，之后按新语言预览。
    app.use_language(language("markdown"));
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    app.use_language(language("csv"));
    assert_eq!(
        (kind(&app), mode(&app)),
        (Some(PreviewKind::Table), PreviewMode::Source)
    );
    app.use_language(language("svg"));
    assert_eq!(kind(&app), Some(PreviewKind::Svg));

    // 已保存的文件同理：`.txt` 选择 Markdown 后可以预览，`.md` 默认可以预览。
    app.open_path(&dir.join("a.txt"));
    assert_eq!(kind(&app), None);
    app.use_language(language("markdown"));
    assert_eq!(kind(&app), Some(PreviewKind::Markdown));
    let _ = std::fs::remove_dir_all(&dir);
}
