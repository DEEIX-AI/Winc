//! 状态机的手写测试：模式的切换、未完成的按键、撤销分组、只读文档、折叠、剪贴板、窗口与
//! 显示行的动作等录制覆盖不到的行为。

mod common;

use winc_core::{Lines, Selection};
use winc_vim::{Clipboard, Input, Key, Message, Mode, Shared, Vim, VisualKind};
use winc_vim::{Host, Prompt};

use common::{TestHost, feed};

/// 一次测试的状态：宿主、窗口的状态与共用的状态。
struct Session {
    host: TestHost,
    vim: Vim,
    shared: Shared,
}

impl Session {
    /// 创建文本为 `text`（各行以 `\n` 连接，末尾另加换行符）、光标在开头的状态。
    fn new(text: &str) -> Self {
        Self {
            host: TestHost::new(&format!("{text}\n")),
            vim: Vim::default(),
            shared: Shared::default(),
        }
    }

    /// 输入按键记法 `keys`。
    fn keys(&mut self, keys: &str) -> &mut Self {
        feed(&mut self.vim, &mut self.shared, &mut self.host, keys);
        self
    }

    /// 返回去掉末尾换行符的文本。
    fn text(&self) -> String {
        let text = self.host.text();
        text.strip_suffix('\n').unwrap_or(&text).to_owned()
    }

    /// 返回光标的行号与列号。
    fn caret(&self) -> (usize, usize) {
        self.host.rope.pos_to_line_col(self.vim.caret(&self.host))
    }
}

#[test]
fn a_command_and_its_insert_are_one_undo_unit() {
    let mut s = Session::new("one two three");
    s.keys("cwfoo bar<Esc>");
    assert_eq!(s.text(), "foo bar two three");
    assert_eq!(s.host.groups, 0);
    s.keys("u");
    assert_eq!((s.text().as_str(), s.caret()), ("one two three", (0, 0)));
    assert!(!s.host.undo(), "一次撤销即还原");

    // 带次数的命令、点重复各是一个单元。
    s.keys("3x");
    s.keys("w.");
    assert_eq!(s.text(), "  three");
    s.keys("u");
    assert_eq!(s.text(), " two three");
    s.keys("u");
    assert_eq!(s.text(), "one two three");

    // 重复输入的插入是一个单元。
    s.keys("3oab<Esc>u");
    assert_eq!(s.text(), "one two three");
}

#[test]
fn moving_the_caret_while_inserting_starts_a_new_unit_and_a_new_record() {
    let mut s = Session::new("....");
    s.keys("iab");
    assert_eq!(s.host.groups, 1);
    // 宿主移动了光标（方向键、鼠标）。
    s.host.selection = Selection::point(4);
    s.vim.insert_moved(&mut s.host);
    s.keys("cd<Esc>");
    assert_eq!((s.text().as_str(), s.host.groups), ("ab..cd..", 0));
    // 点重复只重放移动之后的输入。
    s.keys("$.");
    assert_eq!(s.text(), "ab..cd.cd.");
    s.keys("u");
    s.keys("u");
    assert_eq!(s.text(), "ab....");
    s.keys("u");
    assert_eq!(s.text(), "....");
}

#[test]
fn inputs_made_by_the_host_are_replayed() {
    let mut s = Session::new("x\ny");
    s.keys("A");
    for input in [
        Input::Text("ab".into()),
        Input::Backspace { word: false },
        Input::Newline,
        Input::Paste("p q".into()),
    ] {
        s.host.input(&input);
        s.vim.typed(input);
    }
    s.keys("<Esc>");
    assert_eq!(s.text(), "xa\np q\ny");
    s.keys("j.");
    assert_eq!(s.text(), "xa\np q\nya\np q");
    // 最近插入的文本中，退格记作对应的控制字符。
    assert_eq!(
        s.shared.registers.get(Some('.')).unwrap().text,
        "ab\u{8}\np q"
    );
}

#[test]
fn selections_made_outside_enter_and_leave_visual_mode() {
    let mut s = Session::new("one two\nthree");
    // 宿主选中了 `ne t`（鼠标拖动）。
    s.host.selection = Selection::new(1, 5);
    s.vim.sync(&mut s.host);
    assert_eq!(
        (s.vim.mode(), s.vim.visual_kind()),
        (Mode::Visual, Some(VisualKind::Char))
    );
    assert_eq!(s.caret(), (0, 4));
    s.keys("d");
    assert_eq!(
        (s.text().as_str(), s.vim.mode()),
        ("owo\nthree", Mode::Normal)
    );

    // 反向的选区：光标在前。
    s.host.selection = Selection::new(3, 1);
    s.vim.sync(&mut s.host);
    assert_eq!(s.caret(), (0, 1));
    s.keys("y");
    assert_eq!(s.shared.registers.get(None).unwrap().text, "wo");

    // 选区被清空时回到普通模式；光标落在行尾之后时退到最后一个字符。
    s.host.selection = Selection::new(0, 2);
    s.vim.sync(&mut s.host);
    assert_eq!(s.vim.mode(), Mode::Visual);
    s.host.selection = Selection::point(3);
    s.vim.sync(&mut s.host);
    assert_eq!((s.vim.mode(), s.caret()), (Mode::Normal, (0, 2)));
    assert_eq!(s.host.selection, Selection::point(2));

    // 插入模式下选区不改变模式。
    s.keys("i");
    s.host.selection = Selection::new(0, 2);
    s.vim.sync(&mut s.host);
    assert_eq!(s.vim.mode(), Mode::Insert);
}

#[test]
fn visual_selections_cover_both_ends() {
    let mut s = Session::new("one two\nthree\nfour");
    s.keys("lvl");
    assert_eq!(s.host.selection, Selection::new(1, 3));
    s.keys("o");
    assert_eq!(
        (s.host.selection, s.caret()),
        (Selection::new(3, 1), (0, 1))
    );
    s.keys("<Esc>");
    assert_eq!(s.host.selection, Selection::point(1));

    // 按行的选区覆盖整行，含行尾的换行符。
    s.keys("Vj");
    assert_eq!(s.host.selection, Selection::new(0, 14));
    assert_eq!(s.caret(), (1, 1));
    s.keys("<Esc>jVk");
    assert_eq!(s.host.selection, Selection::new(19, 8));
    // `$` 之后光标在行尾，选区包含换行符。
    s.keys("<Esc>ggv$");
    assert_eq!(
        (s.host.selection, s.caret()),
        (Selection::new(0, 8), (0, 7))
    );
}

#[test]
fn folded_lines_move_and_operate_as_one() {
    let mut s = Session::new("a\nb\nc\nd\ne");
    s.host.folds = vec![(1, 3)];
    s.keys("j");
    assert_eq!(s.caret(), (1, 0));
    s.keys("j");
    assert_eq!(s.caret(), (4, 0));
    s.keys("k");
    assert_eq!(s.caret(), (1, 0));
    s.keys("yy");
    assert_eq!(s.shared.registers.get(None).unwrap().text, "b\nc\nd");
    s.keys("ggjp");
    assert_eq!(s.text(), "a\nb\nc\nd\nb\nc\nd\ne");
    s.keys("u");
    s.keys("ggjdd");
    assert_eq!(s.text(), "a\ne");
}

#[test]
fn the_clipboard_follows_the_plus_register_and_the_sync_mode() {
    let mut s = Session::new("one\ntwo");
    s.keys("\"+yy");
    assert_eq!(s.host.clipboard.as_deref(), Some("one\n"));
    // 读回相同的文本时保留按行的类型；其他程序写入的文本按内容判断。
    s.keys("\"+p");
    assert_eq!(s.text(), "one\none\ntwo");
    s.host.clipboard = Some("xy".into());
    s.keys("\"*P");
    assert_eq!(s.text(), "one\nxyone\ntwo");
    s.host.clipboard = None;
    s.host.messages.clear();
    s.keys("\"+p");
    assert_eq!(s.host.messages, [Message::EmptyRegister('+')]);

    // 只同步复制：删除不覆盖剪贴板。
    s.shared.clipboard = Clipboard::Yank;
    s.keys("yl");
    assert_eq!(s.host.clipboard.as_deref(), Some("y"));
    s.keys("dd");
    assert_eq!(s.host.clipboard.as_deref(), Some("y"));
    s.keys("\"ayl");
    assert_eq!(s.host.clipboard.as_deref(), Some("y"));

    // 全部同步：删除写入剪贴板，粘贴读取剪贴板。
    s.shared.clipboard = Clipboard::Always;
    s.keys("x");
    assert_eq!(s.host.clipboard.as_deref(), Some("t"));
    s.host.clipboard = Some("from outside".into());
    s.keys("P");
    assert_eq!(s.text(), "one\nfrom outsidewo");
}

#[test]
fn counts_that_would_generate_too_much_text_are_refused() {
    let mut s = Session::new("one");
    s.keys("yy99999999p");
    assert_eq!(s.host.messages, [Message::TooLarge]);
    assert_eq!(s.text(), "one");
    s.host.messages.clear();
    s.keys("V999999999>");
    assert_eq!(s.host.messages, [Message::TooLarge]);
    // 重复输入超过上限时只执行一次；空的输入不重复。
    s.keys("<Esc>999999999ix<Esc>");
    assert_eq!(s.text(), "xone");
    s.keys("999999999i<Esc>");
    s.keys("999999999o<Esc>");
    assert_eq!(s.text(), "xone\n");
    // 次数极大的动作在有限的步数内结束。
    s.keys("999999999w999999999b999999999l999999999h999999999j999999999k");
    assert_eq!(s.caret(), (0, 0));
    s.keys("999999999x");
    assert_eq!(s.text(), "\n");
}

#[test]
fn display_line_motions_follow_the_wrapping() {
    // 每 10 个字符一个显示行：第一行占三个显示行。
    let mut s = Session::new("0123456789abcdefghijABCDE\nxy\nlast line here");
    s.host.wrap = Some(10);
    s.keys("3l");
    s.keys("gj");
    assert_eq!(s.caret(), (0, 13));
    s.keys("gj");
    assert_eq!(s.caret(), (0, 23));
    s.keys("g0");
    assert_eq!(s.caret(), (0, 20));
    s.keys("g$");
    assert_eq!(s.caret(), (0, 24));
    s.keys("gk");
    s.keys("g$");
    assert_eq!(s.caret(), (0, 19));
    s.keys("gm");
    assert_eq!(s.caret(), (0, 15));
    s.keys("g0dg$");
    assert_eq!(s.text(), "0123456789ABCDE\nxy\nlast line here");
    // `j`、`k` 仍按文本行移动。
    s.keys("ggj");
    assert_eq!(s.caret(), (1, 0));
    s.keys("3gj");
    assert_eq!(s.caret(), (2, 10));
}

#[test]
fn searching_waits_for_the_pattern_and_can_be_abandoned() {
    let mut s = Session::new("one two\nthree two\nfour");
    s.keys("/");
    assert_eq!(s.vim.prompt(), Some(Prompt::Search { forward: true }));
    // 输入过程中光标移到第一处匹配；放弃输入时回到原处，没有记下模式。
    s.keys("tw");
    assert_eq!(s.caret(), (0, 4));
    s.keys("<Esc>");
    assert_eq!((s.vim.prompt(), s.caret()), (None, (0, 0)));
    s.keys("n");
    assert_eq!(s.host.messages, [Message::NoSearch]);

    // 回车之后执行；找不到与无法转换的模式只提示。
    s.host.messages.clear();
    s.keys("/two<CR>n");
    assert_eq!(s.caret(), (1, 6));
    assert_eq!(s.shared.search_history(), ["two"]);
    s.keys("/zzz<CR>");
    assert_eq!(s.host.messages, [Message::NotFound]);
    s.host.messages.clear();
    s.keys("/a\\%Vb<CR>");
    assert_eq!(s.host.messages, [Message::BadPattern(1)]);
    assert_eq!(s.caret(), (1, 6));

    // 操作符等待模式期间不执行；宿主没有接管输入而送来按键时放弃输入。
    s.keys("gg");
    s.keys("d?");
    assert_eq!(s.vim.prompt(), Some(Prompt::Search { forward: false }));
    let key = Key::char('x');
    assert!(s.vim.key(&mut s.shared, &mut s.host, key));
    assert_eq!(s.vim.prompt(), None);
    assert_eq!(s.text(), "ne two\nthree two\nfour");

    // 忽略大小写的选项与模式中的标记。
    let mut s = Session::new("Two two TWO");
    s.shared.ignore_case = true;
    s.keys("$/two<CR>");
    assert_eq!(s.caret(), (0, 0));
    s.shared.smart_case = true;
    s.keys("/TWO<CR>");
    assert_eq!(s.caret(), (0, 8));
    s.keys("/\\ctwo<CR>");
    assert_eq!(s.caret(), (0, 0));
}

#[test]
fn every_cursor_runs_the_command_and_registers_keep_each_piece() {
    let mut s = Session::new("one two\nabc def\nxyz");
    let points = |at: &[usize]| at.iter().map(|pos| Selection::point(*pos)).collect();
    s.host.set_selections(points(&[0, 8, 16]), 0);
    // 移动与删除在每个光标上各执行一次。
    s.keys("w");
    assert_eq!(
        s.host.selections(),
        [
            Selection::point(4),
            Selection::point(12),
            Selection::point(18)
        ]
    );
    s.host.set_selections(points(&[0, 8, 16]), 0);
    s.keys("x");
    assert_eq!(s.text(), "ne two\nbc def\nyz");
    assert_eq!(s.host.selections().len(), 3);

    // 各光标删除的文本逐个对应地粘贴回去。
    let content = s.shared.registers.get(None).unwrap().clone();
    assert_eq!(content.text, "o\na\nx");
    s.keys("P");
    assert_eq!(s.text(), "one two\nabc def\nxyz");

    // 插入对全部光标生效；离开时各自左移，一次撤销还原。
    s.keys("iZ<Esc>");
    assert_eq!(s.text(), "Zone two\nZabc def\nZxyz");
    assert_eq!(s.host.selections().len(), 3);
    assert_eq!(s.vim.mode(), Mode::Normal);
    s.keys("u");
    assert_eq!(s.text(), "one two\nabc def\nxyz");

    // 光标数与寄存器的行数不同时，每个光标粘贴全部内容。
    s.host.set_selections(points(&[0, 8]), 0);
    s.keys("P");
    assert_eq!(s.text(), "o\na\nxone two\no\na\nxabc def\nxyz");
}

#[test]
fn block_selections_are_shown_as_one_selection_per_line() {
    let mut s = Session::new("abcdef\nab\nabcdef");
    s.keys("ll<C-v>jjl");
    assert_eq!(s.vim.visual_kind(), Some(VisualKind::Block));
    // 长度正好到左边界的行上是一个光标。
    assert_eq!(
        s.host.selections(),
        [
            Selection::new(2, 4),
            Selection::point(9),
            Selection::new(12, 14)
        ]
    );
    // 延伸到行尾；离开可视模式之后只留一个光标。
    s.keys("$");
    assert_eq!(
        s.host.selections(),
        [
            Selection::new(2, 6),
            Selection::point(9),
            Selection::new(12, 16)
        ]
    );
    s.keys("<Esc>");
    assert_eq!(s.host.selections(), [Selection::point(15)]);
    assert_eq!(s.vim.mode(), Mode::Normal);

    // 宿主在块之外另加光标之后，命令改为在每个选区上各执行一次。
    s.keys("gg<C-v>j");
    let mut all = s.host.selections();
    all.push(Selection::new(12, 13));
    s.host.set_selections(all, 0);
    s.keys("d");
    assert_eq!(s.text(), "bcdef\nb\nabdef");
}

#[test]
fn replace_mode_restores_what_it_overwrote_and_ends_at_the_line_end() {
    let mut s = Session::new("abc\nxy");
    s.keys("R");
    assert!(s.vim.is_replace());
    assert_eq!(s.vim.mode(), Mode::Insert);
    s.keys("12345");
    assert_eq!(s.text(), "12345\nxy");
    // 退格依次还原：行尾之后键入的字符被删除，被覆盖的字符恢复。
    s.keys("<BS><BS><BS>");
    assert_eq!(s.text(), "12c\nxy");
    s.keys("<BS><BS><BS>");
    assert_eq!((s.text().as_str(), s.caret()), ("abc\nxy", (0, 0)));
    s.keys("<Esc>");
    assert!(!s.vim.is_replace());

    // 宿主送来的文字同样覆盖已有的字符。
    s.keys("R");
    s.vim.overtype(&mut s.host, "ZZ");
    s.keys("<Esc>");
    assert_eq!(s.text(), "ZZc\nxy");
    // 只读文档不进入替换模式。
    s.host.read_only = true;
    s.keys("R");
    assert_eq!(s.vim.mode(), Mode::Normal);
}

#[test]
fn one_command_from_insert_mode_returns_to_it() {
    let mut s = Session::new("one two");
    s.keys("A<C-o>");
    assert!(s.vim.is_suspended());
    assert_eq!(s.vim.mode(), Mode::Normal);
    // 等待动作的操作符输入完成之后才回到插入模式。
    s.keys("d");
    assert!(s.vim.is_suspended());
    s.keys("b");
    assert!(!s.vim.is_suspended());
    assert_eq!(s.vim.mode(), Mode::Insert);
    assert_eq!(s.host.groups, 1);
    s.keys("X<Esc>");
    assert_eq!(s.text(), "one Xo");
    // 命令与其前后的插入各是一个撤销单元。
    s.keys("u");
    assert_eq!(s.text(), "one o");
    s.keys("u");
    assert_eq!(s.text(), "one two");

    // 没有定义的按键与 `Esc` 同样结束这一次执行。
    s.keys("i<C-o><Esc>");
    assert_eq!(s.vim.mode(), Mode::Insert);
    s.keys("<Esc>");
    assert_eq!(s.host.groups, 0);
}

#[test]
fn marks_are_kept_by_the_host_and_jumps_record_where_they_left() {
    let mut s = Session::new("a\nb\nc\nd\ne");
    s.keys("jma");
    assert_eq!(s.host.marks.get(&'a'), Some(&2));
    s.keys("G");
    // 跳转之前的位置记入跳转历史，并成为「上一个位置」。
    assert_eq!(s.host.jumps, [2]);
    assert_eq!(s.host.marks.get(&'\''), Some(&2));
    s.keys("'a");
    assert_eq!(s.caret(), (1, 0));
    s.keys("`x");
    assert_eq!(s.host.messages, [Message::NoMark('x')]);
    // 所在的行被删除的标记一并删除；修改之后「上一处修改」与修改列表随之更新。
    s.keys("dd");
    assert_eq!(s.host.marks.get(&'a'), None);
    assert_eq!(s.host.marks.get(&'.'), Some(&2));
    assert_eq!(s.host.changes, [2]);
}
