//! Vim 模式的界面测试：开关、模式与光标形状、状态栏、各模式下是否接受文字输入、撤销分组，
//! 以及与鼠标、应用命令、标签切换的配合。

use winc_core::Selection;
use winc_editor::Command;
use winc_vim::{Code, Mode, Named, notation};
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::Focus;
use crate::app::vim::CaretShape;
use crate::keymap::Action;

mod commands;
mod diff;
mod state;

/// 创建打开了内容为 `text` 的文件、并已开启 Vim 模式的界面；返回界面与样本目录。
fn vim_app(name: &str, text: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("vim.txt");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    // 直接改配置：经设置开关会开始一段动画，之后各帧的像素随时间变化。
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    paint(&mut app);
    (app, dir)
}

/// 依次输入按键记法 `keys`；Vim 层不处理的按键按编辑区原有的方式输入文字。
fn keys(app: &mut App, keys: &str) {
    for key in notation::parse(keys) {
        if app.vim_press(key) {
            continue;
        }
        match key.code() {
            Code::Char(c) if key.as_char().is_some() => app.run(Command::Insert(c.to_string())),
            Code::Named(Named::Enter) => app.run(Command::Newline),
            Code::Named(Named::Backspace) => app.run(Command::Backspace { word: false }),
            _ => {}
        }
    }
}

/// 返回当前文档的文本。
fn text(app: &App) -> String {
    let doc = app.editor.active().unwrap();
    doc.text_range(0, doc.text().end_pos()).unwrap()
}

/// 返回当前文档主选区的端点。
fn head(app: &App) -> usize {
    app.editor.active().unwrap().selection.head
}

#[test]
fn a_change_and_its_typed_text_undo_together_and_repeat() {
    let (mut app, dir) = vim_app("vim-undo", "one two three\nfour\n");
    keys(&mut app, "cwab cd<Esc>");
    assert_eq!(text(&app), "ab cd two three\nfour\n");
    assert_eq!((app.vim_mode(), head(&app)), (Some(Mode::Normal), 4));
    // 点重复重放命令与键入的文字。
    keys(&mut app, "ww.");
    assert_eq!(text(&app), "ab cd two ab cd\nfour\n");
    // 每次修改连同键入的文字是一个撤销单元。
    keys(&mut app, "u");
    assert_eq!(text(&app), "ab cd two three\nfour\n");
    keys(&mut app, "u");
    assert_eq!(
        (text(&app).as_str(), head(&app)),
        ("one two three\nfour\n", 0)
    );
    keys(&mut app, "<C-r>");
    assert_eq!(text(&app), "ab cd two three\nfour\n");

    // 新开的行沿用所在行的缩进；带次数时重复输入，整体是一个撤销单元。
    keys(&mut app, "uI    <Esc>");
    keys(&mut app, "2ox<Esc>");
    assert_eq!(text(&app), "    one two three\n    x\n    x\nfour\n");
    keys(&mut app, "jOy<Esc>");
    assert_eq!(text(&app), "    one two three\n    x\n    x\ny\nfour\n");
    keys(&mut app, "uu");
    assert_eq!(text(&app), "    one two three\nfour\n");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn selections_and_commands_from_outside_keep_the_mode_in_step() {
    let (mut app, dir) = vim_app("vim-outside", "one two\nthree\n");

    // 鼠标拖出选区：普通模式进入可视模式，之后的命令作用于选区。
    app.editor.active_mut().unwrap().selection = Selection::new(4, 7);
    paint(&mut app);
    assert_eq!(app.vim_mode(), Some(Mode::Visual));
    assert_eq!(app.vim_caret(), Some((6, CaretShape::Block)));
    // 应用的复制等同于复制到系统剪贴板，随后回到普通模式。
    assert!(app.run_action(Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some("two"));
    assert_eq!((app.vim_mode(), head(&app)), (Some(Mode::Normal), 4));

    // 点击行尾之后：光标退到最后一个字符。
    app.editor.active_mut().unwrap().selection = Selection::point(7);
    paint(&mut app);
    assert_eq!((app.vim_mode(), head(&app)), (Some(Mode::Normal), 6));

    // 应用的剪切、粘贴、撤销、重做由 Vim 层执行。
    assert!(app.run_action(Action::Cut));
    assert_eq!(
        (text(&app).as_str(), app.clipboard.copied.as_deref()),
        ("three\n", Some("one two\n"))
    );
    assert!(app.run_action(Action::Paste));
    assert_eq!((text(&app).as_str(), head(&app)), ("one two\nthree\n", 8));
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), "three\n");
    assert!(app.run_action(Action::Redo));
    assert_eq!(text(&app), "one two\nthree\n");

    // 插入模式下选区不改变模式，应用的命令照原样执行；光标被移动之后另起一个撤销单元。
    keys(&mut app, "ggiab");
    app.editor.active_mut().unwrap().selection = Selection::new(3, 6);
    paint(&mut app);
    assert_eq!(app.vim_mode(), Some(Mode::Insert));
    keys(&mut app, "X<Esc>");
    assert_eq!(text(&app), "aboXtwo\nthree\n");
    keys(&mut app, "u");
    assert_eq!(text(&app), "abone two\nthree\n");
    keys(&mut app, "u");
    assert_eq!(text(&app), "one two\nthree\n");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_tabs_returns_to_normal_mode_and_ends_the_insert() {
    let (mut app, dir) = vim_app("vim-tabs", "first\n");
    let first = dir.join("vim.txt");
    let second = dir.join("a.txt");
    keys(&mut app, "ix");
    assert_eq!(app.vim_mode(), Some(Mode::Insert));

    app.open_path(&second);
    paint(&mut app);
    assert_eq!(app.vim_mode(), Some(Mode::Normal));
    assert!(!app.takes_text());

    // 原文档的插入已经结束：回去之后的两次修改各是一个撤销单元。
    app.open_path(&first);
    paint(&mut app);
    assert_eq!(text(&app), "xfirst\n");
    keys(&mut app, "$xx");
    assert_eq!(text(&app), "xfir\n");
    keys(&mut app, "u");
    assert_eq!(text(&app), "xfirs\n");
    keys(&mut app, "uu");
    assert_eq!(text(&app), "first\n");

    // 关闭 Vim 模式时同样结束进行中的插入。
    keys(&mut app, "iy");
    app.settings_toggle(Setting::VimMode);
    assert!(app.vim.is_none() && app.takes_text());
    app.run(Command::Insert("z".into()));
    app.run(Command::Undo);
    assert_eq!(text(&app), "yfirst\n");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回光标所在的行号。
fn line(app: &App) -> usize {
    let doc = app.editor.active().unwrap();
    doc.text().line_of(doc.selection.head)
}

/// 在由 `keys_typed`（`/`、`d/` 等）打开的查找输入条中输入 `pattern` 并回车。
fn search(app: &mut App, keys_typed: &str, pattern: &str) {
    keys(app, keys_typed);
    app.edit_field(|field| field.insert(pattern));
    app.submit_prompt();
}

#[test]
fn marks_follow_edits_and_jumps_use_the_position_history() {
    let body: String = (1..=40).map(|n| format!("line {n}\n")).collect();
    let (mut app, dir) = vim_app("vim-marks", &format!("first\n\nsecond\n{body}"));
    app.track_navigation();

    // 标记随其上方插入的行移动。
    keys(&mut app, "jjma");
    let marked = head(&app);
    keys(&mut app, "ggOnew<Esc>");
    keys(&mut app, "`a");
    assert_eq!(head(&app), marked + 4);
    keys(&mut app, "`z");
    assert_eq!(app.status.message.as_deref(), Some("未设置标记 z"));

    // 跳转之前的位置记入位置历史：`Ctrl-O` 后退，`Tab` 前进；不远的跳转同样记入。每批事件
    // 处理完之后记录一次位置。
    let step = |app: &mut App, typed: &str| {
        keys(app, typed);
        app.track_navigation();
    };
    step(&mut app, "gg");
    step(&mut app, "G");
    let last = line(&app);
    step(&mut app, "<C-o>");
    assert_eq!(line(&app), 0);
    step(&mut app, "<Tab>");
    assert_eq!(line(&app), last);
    step(&mut app, "gg");
    step(&mut app, "}");
    assert_eq!(line(&app), 2);
    step(&mut app, "<C-o>");
    assert_eq!(line(&app), 0);
    // 没有移动光标的跳转命令不留下记录。
    step(&mut app, "gg");
    step(&mut app, "j");
    step(&mut app, "<C-o>");
    assert_eq!(line(&app), 43);

    // 修改列表：回到最近修改的位置。
    keys(&mut app, "Gx");
    let changed = head(&app);
    keys(&mut app, "ggg;");
    assert_eq!(head(&app), changed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn replace_mode_overwrites_and_insert_mode_handles_control_keys() {
    let (mut app, dir) = vim_app("vim-replace", "abcdef\nxyz\n");
    keys(&mut app, "R");
    assert_eq!(app.vim_mode(), Some(Mode::Insert));
    assert_eq!(app.vim_status().as_deref(), Some("-- 替换 --"));
    assert_eq!(app.vim_caret().map(|c| c.1), Some(CaretShape::Underline));
    assert!(app.takes_text());
    keys(&mut app, "XY");
    assert_eq!(text(&app), "XYcdef\nxyz\n");
    // 退格还原被覆盖的字符。
    keys(&mut app, "<BS>");
    assert_eq!(text(&app), "Xbcdef\nxyz\n");
    keys(&mut app, "<Esc>j.");
    assert_eq!(text(&app), "Xbcdef\nXyz\n");

    // 插入模式的 `Ctrl` 键：删除前一个词、插入寄存器、执行一条普通模式的命令。
    keys(&mut app, "ggyiwA<Space>one<Space>two<C-w><C-r>0<Esc>");
    assert_eq!(text(&app), "Xbcdef one Xbcdef\nXyz\n");
    keys(&mut app, "A!<C-o>");
    assert_eq!(app.vim_status().as_deref(), Some("-- (插入) --"));
    keys(&mut app, "0?<Esc>");
    assert_eq!(text(&app), "?Xbcdef one Xbcdef!\nXyz\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_selections_and_multiple_cursors_edit_every_line() {
    let (mut app, dir) = vim_app("vim-block", "abcd\nefgh\nijkl\n");
    let cursors = |app: &App| app.editor.active().unwrap().selections().0;

    // 按块的选区每行一个；插入对各行同时生效，离开后只留一个光标。
    keys(&mut app, "l<C-v>jl");
    assert_eq!(app.vim_status().as_deref(), Some("-- 可视 块 --"));
    assert_eq!(cursors(&app), [Selection::new(1, 3), Selection::new(6, 8)]);
    keys(&mut app, "IX<Esc>");
    assert_eq!(text(&app), "aXbcd\neXfgh\nijkl\n");
    assert_eq!(cursors(&app), [Selection::point(1)]);
    keys(&mut app, "l<C-v>jld");
    assert_eq!(text(&app), "aXd\neXh\nijkl\n");
    keys(&mut app, "u");
    assert_eq!(text(&app), "aXbcd\neXfgh\nijkl\n");

    // 多个光标：命令在每个光标上各执行一次，粘贴时逐个对应。
    let doc = app.editor.active_mut().unwrap();
    doc.set_selections(vec![Selection::point(0), Selection::point(6)], 0);
    keys(&mut app, "x");
    assert_eq!(text(&app), "Xbcd\nXfgh\nijkl\n");
    assert_eq!(cursors(&app).len(), 2);
    keys(&mut app, "$p");
    assert_eq!(text(&app), "Xbcda\nXfghe\nijkl\n");
    keys(&mut app, "iZ<Esc>");
    assert_eq!(text(&app), "XbcdZa\nXfghZe\nijkl\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 在命令行的输入条中输入 `line` 并回车。
fn ex(app: &mut App, line: &str) {
    keys(app, ":");
    app.edit_field(|field| field.insert(line));
    app.submit_prompt();
}
