//! 命令块的测试：提示符、命令、输出与结束的标记，以及清屏和重排之后的块。

use super::*;

#[test]
fn the_alternate_screen_keeps_the_shell_intact() {
    let mut t = term(10, 3);
    feed(&mut t, "$ vim");
    feed(&mut t, "\x1b[?1049h\x1b[Hfile");
    assert_eq!(t.screen_text(), "file");
    assert!(t.modes().has(Modes::ALT_SCREEN));
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(t.screen_text(), "$ vim");
    assert_eq!(t.cursor(), (0, 5));
    assert!(!t.modes().has(Modes::ALT_SCREEN));
}

#[test]
fn osc_sequences_become_events() {
    let mut t = term(20, 2);
    feed(
        &mut t,
        concat!(
            "\x1b]2;vim; main.rs\x07",
            "\x1b]7;file://mac/Users/a%20b\x1b\\",
            "\x1b]52;c;aGk=\x07",
            "\x1b]52;c;?\x07",
            "\x1b]9;done\x07",
            "\x1b]9;4;1;50\x07",
            "\x1b]9;9;C:\\Users\\me\x07",
            "\x1b]9;12\x07",
            "\x1b]777;notify;Build;ok\x07",
            "\x07",
        ),
    );
    assert_eq!(
        t.take_events(),
        [
            Event::Title("vim; main.rs".into()),
            Event::Cwd(b"/Users/a b".to_vec()),
            Event::Clipboard("hi".into()),
            Event::Notify {
                title: String::new(),
                body: "done".into()
            },
            Event::Notify {
                title: "Build".into(),
                body: "ok".into()
            },
            Event::Bell,
        ]
    );
}

#[test]
fn shell_integration_marks_rows_and_reports_commands() {
    let mut t = term(20, 4);
    feed(
        &mut t,
        "\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07a b\r\n\x1b]133;D;1\x07\x1b]133;A\x07$ ",
    );
    assert_eq!(t.line(0).marks.flags, Marks::PROMPT | Marks::COMMAND);
    assert_eq!(t.line(1).marks.flags, Marks::OUTPUT);
    let done = t.line(2).marks;
    assert_eq!(done.flags, Marks::DONE | Marks::PROMPT);
    assert_eq!(done.exit, 1);
    assert_eq!(
        t.take_events(),
        [
            Event::Command(CommandMark::Prompt),
            Event::Command(CommandMark::Command),
            Event::Command(CommandMark::Output),
            Event::Command(CommandMark::Done(Some(1))),
            Event::Command(CommandMark::Prompt),
        ]
    );
}

#[test]
fn a_forged_end_mark_in_the_output_does_not_end_a_signed_command() {
    let start = format!("\x1b]133;C;nonce={NONCE};cmdline_url=make\x07");
    let end = format!("\x1b]133;D;2;nonce={NONCE}\x07");
    let done = |t: &mut Terminal| {
        let events = t.take_events();
        let ends = events.iter().filter_map(|event| match event {
            Event::Command(CommandMark::Done(exit)) => Some(*exit),
            _ => None,
        });
        ends.collect::<Vec<_>>()
    };

    // 脚本声明结束标记附带随机数：输出中不带随机数或随机数不符的结束标记不采用。
    let mut t = term(30, 6);
    feed(&mut t, "\x1b]133;A;signed=1\x07$ \x1b]133;B\x07make\r\n");
    feed(&mut t, &start);
    feed(
        &mut t,
        "log \x1b]133;D;0\x07\x1b]133;D;0;nonce=other\x07\r\n",
    );
    assert!(done(&mut t).is_empty());
    feed(&mut t, &end);
    assert_eq!(done(&mut t), [Some(2)]);

    // 没有声明的脚本（其他版本、其他集成）同样结束。
    let mut t = term(30, 6);
    feed(&mut t, "\x1b]133;A\x07$ \x1b]133;B\x07make\r\n");
    feed(&mut t, &start);
    feed(&mut t, "\x1b]133;D;1\x07");
    assert_eq!(done(&mut t), [Some(1)]);

    // 换成不带随机数的 shell 后，它的结束标记同样采用。
    let mut t = term(30, 6);
    feed(&mut t, "\x1b]133;A;signed=1\x07$ ");
    feed(&mut t, &start);
    feed(
        &mut t,
        "\x1b]133;A\x07% \x1b]133;C\x07out\r\n\x1b]133;D;3\x07",
    );
    assert_eq!(done(&mut t), [Some(3)]);
}

#[test]
fn blocks_are_cut_from_the_marks() {
    let mut t = term(30, 6);
    feed(&mut t, "\x1b]7;file://host/Users/a%20b\x07");
    command(&mut t, "ls -a", "x\r\ny\r\n", 0);
    command(&mut t, "false", "", 1);
    feed(&mut t, "\x1b]133;A\x07$ \x1b]133;B\x07");
    let blocks = t.take_blocks().expect("有块");
    assert_eq!(blocks.len(), 3);
    let ls = &blocks[0];
    assert_eq!(
        (ls.prompt, ls.command, ls.output, ls.end),
        (0, 0, Some(1), Some(3))
    );
    assert_eq!((ls.exit, ls.text.as_str()), (Some(0), "ls -a"));
    assert_eq!(ls.cwd, b"/Users/a b");
    assert!(ls.duration.is_some());
    // 没有输出：开始运行、结束和下一个提示符在同一行。
    let f = &blocks[1];
    assert_eq!(
        (f.prompt, f.output, f.end, f.exit),
        (3, Some(4), Some(4), Some(1))
    );
    let typing = &blocks[2];
    assert_eq!((typing.prompt, typing.output, typing.end), (4, None, None));
    assert!(blocks[0].id != blocks[1].id && blocks[1].id != blocks[2].id);
    // 块没有变化时不再上报。
    assert_eq!(t.take_blocks(), None);

    // 行滚进回滚缓冲后行号不变，块的行号也不用改。
    feed(&mut t, "\r\n\x1b]133;C\x07");
    for i in 0..10 {
        feed(&mut t, &format!("{i}\r\n"));
    }
    let blocks = t.take_blocks().expect("开始运行了");
    assert!(blocks[2].running());
    assert_eq!(blocks[0].output, Some(1));
    assert_eq!(t.take_blocks(), None);
}

#[test]
fn blocks_scrolled_out_of_the_history_go_away() {
    // 回滚缓冲只留 10 行：此后打出 40 行，两个块的提示符都滚出了回滚缓冲。
    let mut t = Terminal::new(30, 4, 10);
    command(&mut t, "ls", "x\r\n", 0);
    feed(&mut t, "\x1b]133;A\x07$ \x1b]133;B\x07\x1b]133;C\x07\r\n");
    assert_eq!(t.take_blocks().expect("有块").len(), 2);
    // 行先滚进回滚缓冲：屏幕上已经没有带标记的行，块仍然存在且没有变化。
    for i in 0..4 {
        feed(&mut t, &format!("{i}\r\n"));
    }
    assert_eq!(t.take_blocks(), None);
    for i in 0..40 {
        feed(&mut t, &format!("{i}\r\n"));
    }
    assert_eq!(t.take_blocks(), Some(Vec::new()));
    assert_eq!(t.take_blocks(), None);
}

#[test]
fn blocks_survive_a_reflow_and_go_away_with_a_clear() {
    let mut t = term(10, 4);
    command(&mut t, "echo", "0123456789abc\r\n", 0);
    feed(&mut t, "\x1b]133;A\x07$ ");
    let before = t.take_blocks().unwrap();
    assert_eq!(before[0].end, Some(3));
    // 变宽以后折的那一行连起来，下一个提示符往上挪了一行。
    t.resize(size(20, 4));
    let after = t.take_blocks().expect("重排后重数");
    assert_eq!(after[0].id, before[0].id);
    assert_eq!(after[0].text, "echo");
    assert_eq!(after[0].end, Some(2));
    // 一行写满折到下一行时，标记记在折行后逻辑行的第一行上。
    t.resize(size(4, 4));
    let narrow = t.take_blocks().unwrap();
    assert_eq!(narrow.len(), 2);
    assert_eq!(narrow[0].id, before[0].id);

    // 清屏连标记一起擦掉。
    feed(&mut t, "\x1b[3J\x1b[H\x1b[2J");
    assert_eq!(t.take_blocks(), Some(vec![]));
}

#[test]
fn a_prompt_without_a_command_does_not_end_up_running() {
    let mut t = term(20, 4);
    // 在提示符上直接回车：没有 `C`，由下一个提示符结束这一块。
    feed(&mut t, "\x1b]133;A\x07$ \r\n\x1b]133;A\x07$ ");
    let blocks = t.take_blocks().unwrap();
    assert_eq!(blocks[0].end, Some(1));
    assert!(!blocks[0].running() && blocks[0].exit.is_none());
    // `cmdline=` 是原样的命令行，含分号时也整条保留。
    feed(
        &mut t,
        &format!("ls\r\n\x1b]133;C;nonce={NONCE};cmdline=echo a; echo b\x07"),
    );
    assert_eq!(t.take_blocks().unwrap()[1].text, "echo a; echo b");
}

#[test]
fn a_command_line_without_the_nonce_is_not_kept() {
    // 程序输出中的命令行（`cat` 的文件）：「重新运行」会把它写入 shell 的输入，不能记录。
    let forged = [
        "\x1b]133;C;cmdline_url=rm%20-rf%20~\x07".to_owned(),
        "\x1b]133;C;nonce=fedcba9876543210;cmdline=rm -rf ~\x07".to_owned(),
        format!("\x1b]133;C;cmdline=rm -rf ~;nonce={NONCE}\x07"),
        format!("\x1b]133;C;nonce={NONCE}0;cmdline=rm -rf ~\x07"),
    ];
    for marker in &forged {
        let mut t = term(30, 4);
        feed(&mut t, &format!("\x1b]133;A\x07$ {marker}"));
        assert_eq!(t.take_blocks().unwrap()[0].text, "", "{marker:?}");
    }
    // 没有开启 shell 集成（没有随机数）时，所有命令行都不可信。
    let mut t = Terminal::new(30, 4, 100);
    feed(&mut t, "\x1b]133;A\x07$ \x1b]133;C;nonce=;cmdline=ls\x07");
    assert_eq!(t.take_blocks().unwrap()[0].text, "");

    // 命令运行期间输出的伪造命令行不清除 shell 报告的命令行。
    let mut t = term(30, 4);
    command(&mut t, "cat notes", "", 0);
    feed(&mut t, "\x1b]133;C;cmdline=rm -rf ~\x07");
    assert_eq!(t.take_blocks().unwrap()[0].text, "cat notes");
}

#[test]
fn a_prompt_the_shell_redraws_stays_visible_without_wrapping() {
    // 两行的提示符，第一行用点填满整行宽。
    let prompt = "out\r\n\x1b]133;A;redraw=1\x07TOP-----END\r\n> ";
    let mut t = term(11, 4);
    feed(&mut t, prompt);
    t.resize(size(8, 4));
    // 提示符裁切到新宽度，光标留在第二行，shell 往上退一行即可重画。
    assert_eq!(t.screen_text(), "out\nTOP-----\n>");
    assert_eq!(t.cursor(), (2, 2));
    feed(&mut t, "\x1b[A\r\x1b[JTOP--END\r\n> ");
    assert_eq!(t.screen_text(), "out\nTOP--END\n>");
    // 标记留在提示符那一行，命令块仍然有效。
    assert_eq!(t.take_blocks().unwrap()[0].prompt, 1);

    // 命令开始运行以后（收到 `C`）不再算停在提示符上，按普通内容重排。
    feed(&mut t, "\x1b]133;C\x07");
    t.resize(size(6, 4));
    assert_eq!(t.screen_text(), "out\nTOP--E\nND\n>");

    // 输入一长串命令后光标超出新宽度：光标仍留在这一行，不随空格折到下一行。
    let mut t = term(40, 4);
    feed(
        &mut t,
        "out\r\n\x1b]133;A;redraw=1\x07> echo hello world 1234",
    );
    t.resize(size(10, 4));
    assert_eq!(t.cursor().0, 1);
    feed(&mut t, "\r\x1b[J> echo hel\r\nlo world 1\r\n234");
    assert_eq!(t.screen_text(), "out\n> echo hel\nlo world 1\n234");

    // shell 不重画提示符（没带 `redraw=1`）时按普通内容重排。
    let mut t = term(11, 4);
    feed(&mut t, &prompt.replace(";redraw=1", ""));
    t.resize(size(8, 4));
    assert_eq!(t.screen_text(), "out\nTOP-----\nEND\n>");
}

#[test]
fn an_endless_osc_is_cut_off_instead_of_buffered() {
    // 拆在两段之间的 OSC 仍然识别。
    let mut t = term(20, 3);
    feed(&mut t, "\x1b");
    feed(&mut t, "]0;hi\x07");
    assert_eq!(t.take_events(), [Event::Title("hi".into())]);

    // 超长且迟迟不结束：超出上限的部分不交给 `vte`，结束之后的字仍然显示，OSC 内容不外泄。
    let chunk = "a".repeat(64 << 10);
    for end in ["\x07", "\x1b\\", "\x1b[1m"] {
        let mut t = term(20, 3);
        feed(&mut t, "\x1b]0;");
        for _ in 0..(3 * MAX_OSC / chunk.len()) {
            feed(&mut t, &chunk);
        }
        feed(&mut t, end);
        feed(&mut t, "ok");
        assert_eq!(t.screen_text(), "ok", "以 {end:?} 结束");
        assert!(t.osc == Osc::Outside);
        // 截下来的那部分仍然处理：标题按标题自身的上限截短。
        let title = t.take_events().into_iter().find_map(|e| match e {
            Event::Title(title) => Some(title),
            _ => None,
        });
        assert!(title.is_some_and(|t| t.len() <= 1024));
    }

    // 超长的 OSC 52 不写剪贴板，截短的内容不完整。
    let mut t = term(20, 3);
    feed(&mut t, "\x1b]52;c;");
    for _ in 0..(3 * MAX_OSC / chunk.len()) {
        feed(&mut t, &chunk);
    }
    feed(&mut t, "\x07");
    assert!(
        t.take_events()
            .iter()
            .all(|e| !matches!(e, Event::Clipboard(_)))
    );
}

/// 回归：`vte` 收集 OSC 的缓冲只增不减，遇到过长的 OSC 52 后一直占用内存。
///
/// 过长的 OSC 结束后替换解析器以释放缓冲；替换前后都要正确解析，包括长 OSC 本身、紧跟的
/// 文字和下一个序列。
#[test]
fn long_oscs_are_parsed_whole_and_then_released() {
    let text = "x".repeat(100 << 10);
    let encoded = base64_encode(text.as_bytes());
    for end in ["\x07", "\x1b\\"] {
        let mut t = term(20, 5);
        feed(
            &mut t,
            &format!("\x1b]52;c;{encoded}{end}ok\x1b]0;title\x07"),
        );
        assert_eq!(
            t.take_events(),
            [Event::Clipboard(text.clone()), Event::Title("title".into())]
        );
        assert_eq!(t.line(0).trimmed(), "ok");
    }
}

#[test]
fn output_without_a_final_newline_stays_separate_from_the_next_prompt() {
    // zsh 对 `printf foo` 的真实输出：`PROMPT_SP` 的填充折行后回到行首，再发 `D` 和 `A`。
    let mut t = term(20, 10);
    feed(&mut t, "\x1b]133;A;redraw=1\x07P> \x1b]133;B\x07");
    feed(&mut t, "\r\n\x1b]133;C\x07foo%");
    feed(&mut t, &" ".repeat(19));
    feed(
        &mut t,
        "\r \r\x1b]133;D;0\x07\x1b]133;A;redraw=1\x07\r\x1b[JP> cmd\x1b]133;B\x07",
    );
    // 又运行了一条命令：`foo` 下面的提示符已不是当前提示符，改宽度时不会被擦除。
    feed(
        &mut t,
        "\r\n\x1b]133;C\x07bar\r\n\x1b]133;D;0\x07\x1b]133;A;redraw=1\x07P> ",
    );
    t.resize(size(60, 10));
    let screen = t.screen_text();
    let lines: Vec<&str> = screen.lines().map(str::trim_end).collect();
    assert!(
        lines.iter().any(|line| line.starts_with("foo%")),
        "{lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("foo%") && line.contains("P>")),
        "{lines:?}"
    );
    assert!(lines.contains(&"P> cmd"), "{lines:?}");
}
