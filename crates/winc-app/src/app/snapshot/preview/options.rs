//! Markdown 预览的显示选项：正文宽度、钉住标题列表、可编辑预览的原文行号和代码块的行号。

use winc_editor::PreviewMode;

use super::*;

/// 三个标题、一段两行的段落和一个三行的代码块；原文第 0、2、4、5、7、11、13 行有文字。
const DOC: &str = "# 第一节\n\n正文第一行\n\n第二段第一行\n第二段第二行\n\n```rust\nfn a() {}\nlet b = 1;\nlet c = 2;\n```\n\n## 第二节\n\n## 第三节\n";

/// 打开写有 [`DOC`] 的 `NOTES.md`，以 `mode` 显示预览。
fn notes(name: &str, mode: PreviewMode) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("NOTES.md");
    std::fs::write(&path, DOC).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(mode);
    settle(&mut app);
    (app, dir)
}

#[test]
fn preview_shortcuts_switch_directly_and_use_the_split_width_guard() {
    use crate::app::input::palette::palette;
    use crate::keymap::{Action, KeyCode, Mods, Os, Stroke};

    let (mut app, dir) = notes("md-mode-keys", PreviewMode::Source);
    app.open_palette();
    for action in [
        Action::ShowPreviewSource,
        Action::ShowPreviewSplit,
        Action::ShowPreviewOnly,
    ] {
        assert!(
            app.overlays
                .picker
                .hits
                .iter()
                .any(|&i| palette()[i] == action)
        );
    }
    app.close_picker();
    app.focus = Focus::Editor;
    let mods = Mods::ALT
        | if Os::CURRENT == Os::Mac {
            Mods::META
        } else {
            Mods::SHIFT
        };
    let press = |app: &mut App, digit, mode| {
        assert!(app.on_shortcut(Stroke {
            key: KeyCode::Char(digit),
            mods
        }));
        settle(app);
        assert_eq!(app.editor.active().unwrap().preview_mode(), mode);
    };
    press(&mut app, '3', PreviewMode::Preview);
    press(&mut app, '2', PreviewMode::Split);
    assert!(app.layout.split.w > 0.0);
    press(&mut app, '1', PreviewMode::Source);
    assert_eq!(app.layout.split.w, 0.0);

    app.frame.renderer = Some(offscreen(&app, (450.0, SIZE.1), SCALE));
    app.measure_fonts();
    settle(&mut app);
    press(&mut app, '2', PreviewMode::Split);
    assert_eq!(app.layout.split.w, 0.0);
    let _ = std::fs::remove_dir_all(&dir);
}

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

/// 很长的文档改变宽度时分帧排版：这一帧只排看得见的块，其余的留到以后的帧里补排；补排期间
/// 预览顶边所在的块不动，排完后与一次排完的结果相同。
#[test]
fn a_long_document_is_laid_out_over_several_frames_after_its_width_changes() {
    let dir = sample_folder("md-catch-up");
    let path = dir.join("long.md");
    let text: String = (0..400)
        .map(|i| {
            format!(
                "Paragraph {i} {}\n\n",
                "with enough words to wrap. ".repeat(6)
            )
        })
        .collect();
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.set_text_width(winc_config::TextWidth::Full);
    settle(&mut app);
    let laid = |app: &App| {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        (
            laid.key.width,
            laid.height,
            laid.stale.iter().filter(|s| **s).count(),
        )
    };
    let (wide, wide_height, waiting) = laid(&app);
    assert_eq!(waiting, 0);

    // 滚到中间，记下顶边所在的块。
    app.preview.markdown.scroll_to(wide_height / 2.0);
    paint(&mut app);
    let top = |app: &App| {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        laid.place_at(app.preview.markdown.scroll() - laid.pad)
            .unwrap()
    };
    let (held, _) = top(&app);

    // 不给补排的时间：收起侧栏使正文变宽，这一帧只排了看得见的块。
    app.preview.markdown.catch_up.budget = Some(std::time::Duration::ZERO);
    app.toggle_sidebar();
    paint(&mut app);
    let (width, _, waiting) = laid(&app);
    assert!(width > wide && waiting > 300, "{width} {waiting}");
    assert!(app.preview.markdown.catch_up.pending && app.animating());
    assert_eq!(top(&app).0, held);
    let area = app.preview.markdown.area;
    let shown = {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let y = app.preview.markdown.scroll() - laid.pad;
        laid.blocks_in(y, y + area.h)
    };
    let laid_now = app.preview.markdown.layout.as_ref().unwrap();
    assert!(shown.clone().all(|i| !laid_now.stale[i]), "{shown:?}");

    // 给足时间：下一帧排完，顶边所在的块仍是那一块。
    app.preview.markdown.catch_up.budget = None;
    paint(&mut app);
    let (_, height, waiting) = laid(&app);
    assert_eq!(waiting, 0);
    assert!(!app.preview.markdown.catch_up.pending);
    assert_eq!(top(&app).0, held);

    // 与一次排完的结果相同：换回原来的宽度再换回来，高度一致。
    app.toggle_sidebar();
    paint(&mut app);
    assert_eq!(laid(&app), (wide, wide_height, 0));
    app.toggle_sidebar();
    paint(&mut app);
    assert_eq!(laid(&app), (width, height, 0));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 很长的文档只保留视口附近的块的排版结果：其余的块释放要画的项，滚动、查找、移动光标到
/// 那里时重新排版，文档的总高度不变。
#[test]
fn a_long_document_keeps_layout_only_near_the_viewport() {
    let dir = sample_folder("md-shed");
    let path = dir.join("long.md");
    let text: String = (0..1500)
        .map(|i| {
            format!(
                "Paragraph {i} [link](#p{i}) {}\n\n",
                "with some more words. ".repeat(5)
            )
        })
        .collect();
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    // （释放了要画的项的块数，视口内是否都排好了，总高度）
    let state = |app: &App| {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let y = app.preview.markdown.scroll() - laid.pad;
        let seen = laid.blocks_in(y, y + app.preview.markdown.area.h);
        let shed = laid.blocks.iter().filter(|b| b.block.is_shed()).count();
        let drawn = seen.clone().all(|i| !laid.blocks[i].block.is_shed());
        (shed, drawn, laid.height, seen)
    };
    let (shed, drawn, height, seen) = state(&app);
    assert!(shed > 1000 && drawn && seen.start == 0, "{shed} {seen:?}");
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(laid.blocks[1400].block.is_shed() && laid.blocks[1400].block.links_to("#p1400"));
    assert!(app.preview.markdown.memo.len() < 600);

    // 滚到中间：视口内的块重新排好，开头的块释放，总高度不变。
    app.preview.markdown.scroll_to(height / 2.0);
    paint(&mut app);
    let (shed, drawn, now, seen) = state(&app);
    assert!(shed > 1000 && drawn && seen.start > 500, "{shed} {seen:?}");
    assert_eq!(now, height);
    assert!(
        app.preview.markdown.layout.as_ref().unwrap().blocks[0]
            .block
            .is_shed()
    );

    // 查找跳到靠后的一处：选中的文字所在的块排好，滚动到它附近。
    let full = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    let at = full
        .find("Paragraph 1450 ")
        .map(|byte| full[..byte].chars().count())
        .unwrap();
    app.select_in_markdown(at, at + 14);
    settle(&mut app);
    let (_, drawn, now, seen) = state(&app);
    assert!(drawn && seen.contains(&1450), "{seen:?}");
    assert_eq!(now, height);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(!laid.blocks[1450].block.is_shed());

    // 改变宽度后分帧重排，排完后离视口远的块仍然释放。
    app.set_text_width(winc_config::TextWidth::Full);
    settle(&mut app);
    let (shed, drawn, ..) = state(&app);
    assert!(shed > 1000 && drawn, "{shed}");
    assert!(!app.preview.markdown.catch_up.pending);

    // 可编辑的预览里光标跳到文末：光标所在的块排好，预览滚动到那里；回到开头同样如此。
    assert!(app.markdown_live());
    app.focus = Focus::Editor;
    app.run(winc_editor::Command::DocEnd { extend: false });
    settle(&mut app);
    let (_, drawn, _, seen) = state(&app);
    assert!(drawn && seen.end >= 1499, "{seen:?}");
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert!(!laid.blocks[1499].block.is_shed() && laid.blocks[0].block.is_shed());
    app.run(winc_editor::Command::DocStart { extend: false });
    settle(&mut app);
    let (shed, drawn, _, seen) = state(&app);
    assert!(shed > 1000 && drawn && seen.start == 0, "{shed} {seen:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 启动时恢复的标签和命令行打开的文件按记下的显示方式打开。
#[test]
fn files_opened_at_launch_use_the_remembered_mode() {
    let dir = sample_folder("preview-at-launch");
    std::fs::write(dir.join("a.md"), "# 标题\n").unwrap();
    let mut state = winc_config::State::default();
    state
        .preview_modes
        .insert("markdown".into(), "preview".into());
    let mut editor = winc_editor::Editor::default();
    editor.preview_defaults = crate::app::preview::images::preview_defaults(&state);
    let index = editor.open(&dir.join("a.md"));
    assert_eq!(editor.documents[index].preview_mode(), PreviewMode::Preview);
    let index = editor.open(&dir.join("short.rs"));
    assert_eq!(editor.documents[index].preview_mode(), PreviewMode::Source);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 严格换行（#1228）：打开后可编辑的预览随即重新解析，段内的换行按空格连接（中文之间不加空格），
/// ⇧ 回车写出硬换行；光标所在的段落仍按原文的行显示。
#[test]
fn strict_line_breaks_join_lines_in_the_preview() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let (mut app, dir) = live_doc("md-strict-breaks", "一行\n两行\n\nfirst\nsecond\n");
    let shown = |app: &App| crate::app::preview::markdown::laid::full_text(app).unwrap();
    assert!(shown(&app).contains("first\nsecond"));
    app.config.markdown_strict_breaks = Some(true);
    settle(&mut app);
    let joined = shown(&app);
    assert!(
        joined.contains("一行两行") && joined.contains("first second"),
        "{joined}"
    );

    put_caret(&mut app, "fir", true);
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);
    assert_eq!(with_caret(&app), "一行\n两行\n\nfir\\\n|st\nsecond\n");
    // 光标所在的段落按原文的行显示，离开后按严格换行排版。
    put_caret(&mut app, "一行", true);
    assert!(shown(&app).contains("fir\nst second"), "{}", shown(&app));
    let _ = std::fs::remove_dir_all(&dir);
}
