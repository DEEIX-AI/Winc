//! `keymap` 的测试：三个系统上绑定表不冲突、组合键等第二段、「快捷键」页的行合并与搜索，
//! 差异标签接手的命令清单，以及输入法接管的按键。

use super::*;

#[test]
fn preview_mode_keys_are_listed_in_both_presets() {
    for os in ALL_OS {
        let mods = Mods::ALT
            | if os == Os::Mac {
                Mods::META
            } else {
                Mods::SHIFT
            };
        for preset in Preset::ALL {
            let table = preset.bindings(os);
            let settings = rows(&table, os);
            for (digit, action) in [
                ('1', Action::ShowPreviewSource),
                ('2', Action::ShowPreviewSplit),
                ('3', Action::ShowPreviewOnly),
            ] {
                let stroke = Stroke {
                    key: KeyCode::Char(digit),
                    mods,
                };
                assert_eq!(
                    lookup(&table, stroke, None, Context::Editor),
                    Lookup::Run(vec![action]),
                    "{os:?} {preset:?}"
                );
                assert!(action.in_palette());
                assert!(settings.iter().flat_map(|(_, rows)| rows).any(|row| {
                    row.id == RowId::Action(action) && row.keys == [stroke.label(os)]
                }));
            }
        }
    }
}

#[test]
fn terminal_switching_uses_one_key_set_and_leaves_program_paging() {
    for os in ALL_OS {
        let cmd = if os == Os::Mac {
            Mods::META
        } else {
            Mods::CTRL
        };
        for (ch, action) in [('[', Action::PreviousTerminal), (']', Action::NextTerminal)] {
            assert_eq!(
                runs(os, cmd | Mods::SHIFT, KeyCode::Char(ch), Context::Terminal),
                Some(action)
            );
        }
        // macOS 上编辑区沿用同一组键切换编辑区标签；其他系统上这组键在编辑区用于折叠。
        for (ch, tab, fold) in [
            ('[', Action::PreviousTab, Action::Fold),
            (']', Action::NextTab, Action::Unfold),
        ] {
            assert_eq!(
                runs(os, cmd | Mods::SHIFT, KeyCode::Char(ch), Context::Editor),
                Some(if os == Os::Mac { tab } else { fold })
            );
        }
        for key in [KeyCode::PageUp, KeyCode::PageDown] {
            assert_eq!(press(os, Mods::CTRL, key, Context::Terminal), Lookup::None);
        }
        let focus = if os == Os::Mac {
            Mods::CTRL
        } else {
            Mods::CTRL | Mods::SHIFT
        };
        for (index, action) in Action::TERMINAL_FOCUS.into_iter().enumerate() {
            assert_eq!(action.terminal_index(), Some(index));
            assert!(ACTIONS.contains(&action));
            let key = KeyCode::Char(char::from(b'1' + index as u8));
            // VS Code 在 Windows、Linux 上用 `Ctrl+Shift+5` 拆分终端，方案的键优先于共用的键。
            let expected = match (os, index) {
                (Os::Windows | Os::Linux, 4) => Action::SplitTerminal,
                _ => action,
            };
            assert_eq!(runs(os, focus, key, Context::Terminal), Some(expected));
            // IDEA 方案没有拆分终端的默认键，共用的键照常。
            let idea = Preset::Idea.bindings(os);
            let stroke = Stroke { key, mods: focus };
            let found = lookup(&idea, stroke, None, Context::Terminal);
            assert_eq!(found, Lookup::Run(vec![action]), "{os:?}");
            // 终端以外同样切换到这个终端，只有 macOS 上 VS Code 方案的 `Ctrl+数字` 切换编辑器
            // 标签。
            let found = lookup(&idea, stroke, None, Context::Tree);
            assert_eq!(found, Lookup::Run(vec![action]), "{os:?}");
            let tab = Action::TAB_FOCUS[index];
            let expected = if os == Os::Mac { tab } else { action };
            assert_eq!(
                runs(os, focus, key, Context::Tree),
                Some(expected),
                "{os:?}"
            );
        }
    }
}

/// 各方案在三个系统上都用 `Ctrl+Tab`、`Ctrl+Shift+Tab` 按最近使用切换标签页；焦点在终端时
/// 两个方向都交给终端程序。
#[test]
fn ctrl_tab_switches_tabs_in_every_preset() {
    for (os, preset) in ALL_OS
        .into_iter()
        .flat_map(|os| Preset::ALL.map(|p| (os, p)))
    {
        let table = preset.bindings(os);
        for (mods, action) in [
            (Mods::CTRL, Action::SwitchTab),
            (Mods::CTRL | Mods::SHIFT, Action::SwitchTabBack),
        ] {
            let stroke = Stroke {
                key: KeyCode::Tab,
                mods,
            };
            let found = lookup(&table, stroke, None, Context::Editor);
            assert_eq!(found, Lookup::Run(vec![action]), "{os:?} {preset:?}");
            let found = lookup(&table, stroke, None, Context::Terminal);
            assert_eq!(found, Lookup::None, "{os:?} {preset:?}");
        }
    }
}

#[test]
fn terminal_clipboard_keys_follow_each_system() {
    use Action::{TerminalCopy, TerminalPaste};
    let (ctrl, shift) = (Mods::CTRL, Mods::SHIFT);
    let (c, v) = (KeyCode::Char('c'), KeyCode::Char('v'));
    let shared = [
        (ctrl | shift, c, TerminalCopy),
        (ctrl, KeyCode::Insert, TerminalCopy),
        (ctrl | shift, v, TerminalPaste),
        (shift, KeyCode::Insert, TerminalPaste),
    ];
    for os in [Os::Windows, Os::Linux] {
        for (mods, key, action) in shared {
            assert_eq!(
                runs(os, mods, key, Context::Terminal),
                Some(action),
                "{os:?}"
            );
        }
        // 编辑区的复制、粘贴不变。
        assert_eq!(runs(os, ctrl, v, Context::Editor), Some(Action::Paste));
    }
    // Windows 上单按 Ctrl 的 C、V 也是复制、粘贴；Linux 上留给程序。
    assert_eq!(
        runs(Os::Windows, ctrl, c, Context::Terminal),
        Some(TerminalCopy)
    );
    assert_eq!(
        runs(Os::Windows, ctrl, v, Context::Terminal),
        Some(TerminalPaste)
    );
    for key in [c, v] {
        assert_eq!(press(Os::Linux, ctrl, key, Context::Terminal), Lookup::None);
    }
    assert_eq!(
        runs(Os::Mac, Mods::META, c, Context::Terminal),
        Some(TerminalCopy)
    );
    assert_eq!(
        runs(Os::Mac, Mods::META, v, Context::Terminal),
        Some(TerminalPaste)
    );
}

/// IDEA 方案中连按两下 Shift 是快速打开，在编辑区和终端中都生效。
#[test]
fn idea_double_shift_opens_quick_open_in_the_terminal() {
    let (first, second) = parse_spec("shift shift").unwrap();
    for os in ALL_OS {
        let table = Preset::Idea.bindings(os);
        for context in [Context::Editor, Context::Terminal] {
            assert_eq!(
                lookup(&table, second.unwrap(), Some(first), context),
                Lookup::Run(vec![Action::QuickOpen]),
                "{os:?} {context:?}"
            );
        }
    }
}

/// 终端专用的命令改用编辑区的键时，两者各自生效：编辑区执行原来的命令，终端里执行新绑定。
#[test]
fn terminal_paste_binding_keeps_the_default_editor_paste() {
    let paste = parse_spec("ctrl+v").unwrap();
    let mut custom = Custom::default();
    custom.set(Action::TerminalPaste, vec![paste]);
    let table = custom.apply(Preset::VsCode, Os::Linux);

    assert_eq!(
        lookup(&table, paste.0, None, Context::Editor),
        Lookup::Run(vec![Action::Paste])
    );
    assert_eq!(
        lookup(&table, paste.0, None, Context::Terminal),
        Lookup::Run(vec![Action::TerminalPaste])
    );
}

/// 全局命令改用终端专用的键时，终端专用的命令让出该键，终端里也执行新命令。
#[test]
fn a_global_binding_takes_the_terminal_key() {
    let os = Os::CURRENT;
    let base = Preset::VsCode.bindings(os);
    let terminal = base.iter().find(|b| b.action == Action::NewTerminal);
    let key = terminal.map(|b| (b.first, b.second)).unwrap();
    let mut custom = Custom::default();
    custom.set(Action::Settings, vec![key]);
    let table = custom.apply(Preset::VsCode, os);

    assert!(!table.iter().any(|b| b.action == Action::NewTerminal));
    for context in [Context::Editor, Context::Terminal] {
        assert_eq!(
            lookup(&table, key.0, None, context),
            Lookup::Run(vec![Action::Settings]),
            "{context:?}"
        );
    }
}

/// 全局命令改用的键在终端里交给程序时，终端专用的命令保留该键。
#[test]
fn a_global_binding_left_to_terminal_programs_keeps_the_terminal_key() {
    let key = parse_spec("shift+insert").unwrap();
    let mut custom = Custom::default();
    custom.set(Action::Settings, vec![key]);
    let table = custom.apply(Preset::VsCode, Os::Linux);

    assert_eq!(
        lookup(&table, key.0, None, Context::Editor),
        Lookup::Run(vec![Action::Settings])
    );
    assert_eq!(
        lookup(&table, key.0, None, Context::Terminal),
        Lookup::Run(vec![Action::TerminalPaste])
    );
}

/// 终端专用的命令与排在它后面的全局命令都改用同一个键时，两者都保留，与命令的先后顺序无关。
#[test]
fn custom_terminal_and_global_bindings_share_a_key() {
    let key = parse_spec("ctrl+shift+meta+y").unwrap();
    let mut custom = Custom::default();
    custom.set(Action::TerminalPaste, vec![key]);
    custom.set(Action::LspRestart, vec![key]);
    let table = custom.apply(Preset::VsCode, Os::CURRENT);

    assert_eq!(
        lookup(&table, key.0, None, Context::Editor),
        Lookup::Run(vec![Action::LspRestart])
    );
    assert_eq!(
        lookup(&table, key.0, None, Context::Terminal),
        Lookup::Run(vec![Action::TerminalPaste])
    );
}

#[test]
fn filtered_bindings_do_not_reserve_a_chord_prefix() {
    let first = Stroke {
        key: KeyCode::Char('k'),
        mods: Mods::META,
    };
    let table = [Binding {
        action: Action::KeyboardShortcuts,
        first,
        second: Some(Stroke {
            key: KeyCode::Char('s'),
            mods: Mods::META,
        }),
        when: When::Global,
    }];
    assert_eq!(
        lookup(&table, first, None, Context::Terminal),
        Lookup::Chord
    );
    assert_eq!(
        lookup_allowed(&table, first, None, Context::Terminal, |_| false),
        Lookup::None
    );
}

const ALL_OS: [Os; 3] = [Os::Mac, Os::Windows, Os::Linux];

/// VS Code 方案在 `os` 上的绑定表；下面逐键检查的测试都针对这套方案。
fn bindings(os: Os) -> Vec<Binding> {
    Preset::VsCode.bindings(os)
}

fn press(os: Os, mods: Mods, key: KeyCode, context: Context) -> Lookup {
    lookup(&bindings(os), Stroke { key, mods }, None, context)
}

fn runs(os: Os, mods: Mods, key: KeyCode, context: Context) -> Option<Action> {
    match press(os, mods, key, context) {
        Lookup::Run(actions) => actions.first().copied(),
        _ => None,
    }
}

#[test]
fn no_two_bindings_fight_over_a_key() {
    for (os, preset) in ALL_OS
        .into_iter()
        .flat_map(|os| Preset::ALL.map(|p| (os, p)))
    {
        let table = preset.bindings(os);
        for (i, a) in table.iter().enumerate() {
            for b in &table[i + 1..] {
                let same_key = a.first == b.first && a.second == b.second;
                if !same_key || a.when.mask() & b.when.mask() == 0 {
                    continue;
                }
                // 范围重叠时，前面那条的范围必须更小（优先匹配），且两者不能完全相同；
                // 前一个执行不了时才执行后一个的除外。
                let narrower = a.when.mask() & !b.when.mask() == 0 && a.when != b.when;
                let fallback = matches!(
                    (a.action, b.action),
                    (Action::RemoveSecondaryCursors, Action::ClearWordHighlights)
                        | (Action::GitRewordCommit, Action::LspRename)
                        | (Action::GitRewordCommit, Action::LspNextProblem)
                        | (Action::GitRewordCommit, Action::LspHover)
                        | (Action::LspNextProblem, Action::NextDifference)
                        | (Action::LspPreviousProblem, Action::PreviousDifference)
                        | (Action::LatexFocusMode, Action::LspNextProblem)
                );
                assert!(
                    narrower || fallback || a.action == b.action,
                    "{os:?}: {} 同时是 {:?}（{:?}）和 {:?}（{:?}）",
                    a.label(os),
                    a.action,
                    a.when,
                    b.action,
                    b.when
                );
            }
            // 组合键的第一段不能同时对应一个命令，否则永远等不到第二段。终端里自己的单键
            // （⌘K 清屏）例外：在终端里原本就不等第二段，单键优先（`lookup`）。
            if a.second.is_some() {
                assert!(
                    !table.iter().any(|b| b.first == a.first
                        && b.second.is_none()
                        && b.when != When::Terminal
                        && b.when.mask() & a.when.mask() != 0),
                    "{os:?}: {} 的第一下自己也是命令",
                    a.label(os)
                );
            }
        }
    }
}

#[test]
fn zoom_keys_are_separate_from_font_size_and_work_in_the_terminal() {
    let (ctrl, shift, alt) = (Mods::CTRL, Mods::SHIFT, Mods::ALT);
    for (os, mods) in [
        (Os::Mac, ctrl | alt),
        (Os::Windows, alt | shift),
        (Os::Linux, ctrl | alt | shift),
    ] {
        for context in [Context::Editor, Context::Terminal] {
            let table = Preset::Idea.bindings(os);
            let run = |key| match lookup(
                &table,
                Stroke {
                    key: KeyCode::Char(key),
                    mods,
                },
                None,
                context,
            ) {
                Lookup::Run(actions) => actions.first().copied(),
                _ => None,
            };
            assert_eq!(run('='), Some(Action::ZoomIn), "{os:?}");
            assert_eq!(run('-'), Some(Action::ZoomOut), "{os:?}");
            assert_eq!(run('0'), Some(Action::ResetZoom), "{os:?}");
        }
    }
}

#[test]
fn full_screen_is_on_ctrl_cmd_f_on_macos_and_f11_on_the_others() {
    // macOS 上 ⌃⌘F 先由「窗口」菜单的「进入全屏幕」处理（见 `macos::window_menu`）；键位表
    // 里的同一条绑定是菜单项不可用时的退路，提示和「快捷键」页也从这里读取。
    for context in [Context::Editor, Context::Terminal] {
        assert_eq!(
            runs(
                Os::Mac,
                Mods::CTRL | Mods::META,
                KeyCode::Char('f'),
                context
            ),
            Some(Action::ToggleFullScreen)
        );
    }
    for os in [Os::Windows, Os::Linux] {
        assert_eq!(
            runs(os, Mods::NONE, KeyCode::F(11), Context::Editor),
            Some(Action::ToggleFullScreen)
        );
    }
}

#[test]
fn vscode_key_labels_per_system() {
    let (cmd, ctrl, shift, alt) = (Mods::META, Mods::CTRL, Mods::SHIFT, Mods::ALT);
    // 只看键盘上的键：后退、前进另有鼠标侧键（各方案共用）。
    let label = |os: Os, action: Action| {
        bindings(os)
            .iter()
            .filter(|b| b.action == action && !b.first.key.is_mouse())
            .map(|b| b.label(os))
            .collect::<Vec<_>>()
    };
    assert_eq!(label(Os::Mac, Action::ShowCommands), ["⇧⌘P", "F1"]);
    // 多光标的默认键位。
    assert_eq!(label(Os::Mac, Action::AddCursorBelow), ["⌥⌘↓"]);
    assert_eq!(label(Os::Windows, Action::AddCursorAbove), ["Ctrl+Alt+↑"]);
    assert_eq!(label(Os::Mac, Action::NextDifference)[0], "F7");
    assert_eq!(label(Os::Mac, Action::PreviousDifference)[0], "⇧F7");
    assert_eq!(label(Os::Mac, Action::CloseTerminal), ["⌘W"]);
    assert_eq!(label(Os::Windows, Action::CloseTerminal), ["Ctrl+Shift+W"]);
    assert_eq!(label(Os::Linux, Action::CloseTerminal), ["Ctrl+Shift+W"]);
    assert_eq!(label(Os::Linux, Action::AddCursorAbove), ["Shift+Alt+↑"]);
    assert_eq!(label(Os::Mac, Action::AddNextOccurrence), ["⌘D"]);
    assert_eq!(label(Os::Mac, Action::SkipToNextOccurrence), ["⌘K ⌘D"]);
    assert_eq!(label(Os::Mac, Action::SelectAllOccurrences), ["⇧⌘L"]);
    assert_eq!(
        label(Os::Windows, Action::SelectAllOccurrences),
        ["Ctrl+Shift+L"]
    );
    assert_eq!(label(Os::Mac, Action::RemoveSecondaryCursors), ["⎋"]);
    assert_eq!(label(Os::Mac, Action::AddCursorsToLineEnds), ["⌥⇧I"]);
    assert_eq!(label(Os::Mac, Action::CursorUndo), ["⌘U"]);
    assert_eq!(label(Os::Mac, Action::ColumnSelectDown), ["⌥⇧⌘↓"]);
    assert_eq!(
        label(Os::Windows, Action::ColumnSelectLeft),
        ["Ctrl+Shift+Alt+←"]
    );
    assert!(label(Os::Linux, Action::ColumnSelectUp).is_empty());
    assert_eq!(label(Os::Mac, Action::SelectAllMatches), ["⌥↩"]);
    assert_eq!(
        label(Os::Windows, Action::ShowCommands),
        ["Ctrl+Shift+P", "F1"]
    );
    assert_eq!(label(Os::Mac, Action::ToggleFullScreen), ["⌃⌘F"]);
    assert_eq!(label(Os::Windows, Action::ToggleFullScreen), ["F11"]);
    assert_eq!(label(Os::Mac, Action::Settings), ["⌘,"]);
    assert_eq!(label(Os::Windows, Action::Settings), ["Ctrl+,"]);
    assert_eq!(label(Os::Linux, Action::Settings), ["Ctrl+,"]);
    assert_eq!(label(Os::Mac, Action::Format), ["⌥⇧F"]);
    assert_eq!(label(Os::Linux, Action::Format), ["Ctrl+Shift+I"]);
    assert_eq!(label(Os::Mac, Action::FormatSelection), ["⌘K ⌘F"]);
    assert_eq!(label(Os::Mac, Action::GoBack), ["⌃-"]);
    assert_eq!(label(Os::Windows, Action::GoBack), ["Alt+←"]);
    assert_eq!(label(Os::Linux, Action::GoBack), ["Ctrl+Alt+-"]);
    assert_eq!(label(Os::Mac, Action::CopyPath), ["⌥⌘C", "⌘K ⌥⌘C"]);
    assert_eq!(label(Os::Linux, Action::RevealInFinder), ["Ctrl+Alt+R"]);
    assert_eq!(label(Os::Windows, Action::CloseTab), ["Ctrl+F4", "Ctrl+W"]);
    assert!(label(Os::Mac, Action::OpenFolder).is_empty());
    assert_eq!(label(Os::Linux, Action::OpenFolder), ["Ctrl+K Ctrl+O"]);
    assert_eq!(label(Os::Mac, Action::OpenRecent), ["⌃R"]);
    assert_eq!(label(Os::Windows, Action::OpenRecent), ["Ctrl+R"]);
    assert_eq!(label(Os::Mac, Action::NextTab), ["⌥⌘→", "⇧⌘]"]);
    assert!(label(Os::Windows, Action::Quit).is_empty());
    assert_eq!(label(Os::Mac, Action::JoinLines), ["⌃J"]);
    assert!(label(Os::Windows, Action::JoinLines).is_empty());
    assert_eq!(label(Os::Mac, Action::TrimTrailingWhitespace), ["⌘K ⌘X"]);
    assert_eq!(
        label(Os::Linux, Action::TrimTrailingWhitespace),
        ["Ctrl+K Ctrl+X"]
    );
    assert_eq!(label(Os::Mac, Action::JumpToBracket), ["⇧⌘\\"]);
    assert_eq!(label(Os::Mac, Action::Fold), ["⌥⌘["]);
    assert_eq!(label(Os::Windows, Action::Unfold), ["Ctrl+Shift+]"]);
    assert_eq!(label(Os::Mac, Action::FoldAll), ["⌘K ⌘0"]);
    assert_eq!(label(Os::Linux, Action::FoldLevel3), ["Ctrl+K Ctrl+3"]);
    assert_eq!(label(Os::Windows, Action::JumpToBracket), ["Ctrl+Shift+\\"]);
    assert_eq!(label(Os::Mac, Action::ExpandSelection), ["⌃⇧⌘→", "⌃⇧→"]);
    assert_eq!(label(Os::Linux, Action::ShrinkSelection), ["Shift+Alt+←"]);
    assert!(label(Os::Mac, Action::SortLinesAscending).is_empty());
    assert!(label(Os::Mac, Action::NextBookmark).is_empty());

    // 按键事件里的字母总是小写（`Stroke::from_event`），表里写大写的那条永远按不到。
    for os in ALL_OS {
        for b in bindings(os) {
            for stroke in [Some(b.first), b.second].into_iter().flatten() {
                if let KeyCode::Char(c) = stroke.key {
                    assert_eq!(c, c.to_ascii_lowercase(), "{os:?}: {}", b.label(os));
                }
            }
        }
    }

    // ⌘J（其他系统上 Ctrl+J）显示或隐藏面板，焦点在终端里也生效。
    for context in [Context::Editor, Context::Terminal] {
        assert_eq!(
            runs(Os::Mac, Mods::META, KeyCode::Char('j'), context),
            Some(Action::ToggleTerminalPanel)
        );
        assert_eq!(
            runs(Os::Mac, Mods::ALT | Mods::META, KeyCode::Char('b'), context),
            Some(Action::ToggleOtherTerminalPanel)
        );
        for os in [Os::Windows, Os::Linux] {
            assert_eq!(
                runs(os, Mods::CTRL, KeyCode::Char('j'), context),
                Some(Action::ToggleTerminalPanel)
            );
            assert_eq!(
                runs(os, Mods::CTRL | Mods::ALT, KeyCode::Char('b'), context),
                Some(Action::ToggleOtherTerminalPanel)
            );
        }
    }

    // ⌃R（其他系统上 Ctrl+R）打开最近的项目；终端里交给 shell，用于反向搜索历史。
    for os in ALL_OS {
        let ctrl_r = |context| runs(os, Mods::CTRL, KeyCode::Char('r'), context);
        assert_eq!(ctrl_r(Context::Editor), Some(Action::OpenRecent));
        assert_eq!(ctrl_r(Context::Other), Some(Action::OpenRecent));
        assert_eq!(ctrl_r(Context::Terminal), None);
    }

    // 同一个键在不同的地方。
    assert_eq!(
        runs(Os::Mac, cmd | alt, KeyCode::Char('c'), Context::Find),
        Some(Action::ToggleCase)
    );
    assert_eq!(
        runs(Os::Mac, cmd | alt, KeyCode::Char('c'), Context::Tree),
        Some(Action::CopyPath)
    );
    assert_eq!(
        runs(Os::Mac, cmd | alt, KeyCode::Char('c'), Context::Panel),
        Some(Action::ToggleCase)
    );
    assert_eq!(
        runs(Os::Mac, cmd, KeyCode::Backspace, Context::Editor),
        Some(Action::DeleteAllLeft)
    );
    assert_eq!(
        runs(Os::Mac, cmd, KeyCode::Backspace, Context::Tree),
        Some(Action::DeleteFile)
    );
    // 永久删除跟随系统的文件管理器；编辑区中 Shift+Delete 仍是原来的操作。
    assert_eq!(
        runs(Os::Mac, cmd | alt, KeyCode::Backspace, Context::Tree),
        Some(Action::DeleteFilePermanently)
    );
    for os in [Os::Windows, Os::Linux] {
        let shift_delete = |context| runs(os, Mods::SHIFT, KeyCode::Delete, context);
        assert_eq!(
            shift_delete(Context::Tree),
            Some(Action::DeleteFilePermanently)
        );
        assert_ne!(
            shift_delete(Context::Editor),
            Some(Action::DeleteFilePermanently)
        );
    }
    // IDEA 方案中 Shift+Delete 是剪切，文件树里不绑定永久删除；macOS 上仍是 ⌥⌘⌫。
    let idea = |os, mods, key| match lookup(
        &Preset::Idea.bindings(os),
        Stroke { key, mods },
        None,
        Context::Tree,
    ) {
        Lookup::Run(actions) => actions.first().copied(),
        _ => None,
    };
    assert_eq!(idea(Os::Windows, Mods::SHIFT, KeyCode::Delete), None);
    assert_eq!(
        idea(Os::Mac, cmd | alt, KeyCode::Backspace),
        Some(Action::DeleteFilePermanently)
    );
    assert_eq!(
        runs(Os::Mac, Mods::NONE, KeyCode::Enter, Context::Tree),
        Some(Action::RenameFile)
    );
    assert_eq!(
        runs(Os::Mac, Mods::NONE, KeyCode::Enter, Context::Editor),
        None
    );
    assert_eq!(
        runs(Os::Windows, Mods::NONE, KeyCode::Enter, Context::Tree),
        Some(Action::OpenSelected)
    );
    // ⌘- 缩小界面，⌃- 后退；Linux 上 Ctrl+⇧- 前进。
    assert_eq!(
        runs(Os::Mac, cmd, KeyCode::Char('-'), Context::Editor),
        Some(Action::ZoomOut)
    );
    assert_eq!(
        runs(Os::Mac, ctrl, KeyCode::Char('-'), Context::Editor),
        Some(Action::GoBack)
    );
    assert_eq!(
        runs(Os::Linux, ctrl | shift, KeyCode::Char('-'), Context::Editor),
        Some(Action::GoForward)
    );
    // 不带修饰键的字符是打字。
    assert_eq!(
        press(Os::Mac, Mods::NONE, KeyCode::Char('g'), Context::Editor),
        Lookup::None
    );
    assert_eq!(
        press(Os::Mac, alt, KeyCode::Char('c'), Context::Editor),
        Lookup::None
    );
}

#[test]
fn chords_wait_for_the_second_key() {
    let table = bindings(Os::Mac);
    let k = Stroke {
        key: KeyCode::Char('k'),
        mods: Mods::META,
    };
    assert_eq!(lookup(&table, k, None, Context::Editor), Lookup::Chord);
    let s = Stroke {
        key: KeyCode::Char('s'),
        mods: Mods::META,
    };
    assert_eq!(
        lookup(&table, s, Some(k), Context::Editor),
        Lookup::Run(vec![Action::KeyboardShortcuts])
    );
    // 第二段对不上：不执行任何命令。
    assert_eq!(
        lookup(&table, k, Some(k), Context::Editor),
        Lookup::Run(Vec::new())
    );
    // 编辑区用 `⌘K ⌥⌘C` 复制路径，文件树中没有该组合。
    let copy = Stroke {
        key: KeyCode::Char('c'),
        mods: Mods::META | Mods::ALT,
    };
    assert_eq!(
        lookup(&table, copy, Some(k), Context::Editor),
        Lookup::Run(vec![Action::CopyPath])
    );
    assert_eq!(
        lookup(&table, copy, Some(k), Context::Tree),
        Lookup::Run(Vec::new())
    );
}

/// 差异右侧接手的命令正好是这份清单：「编辑」分组去掉折叠、书签和缩进、换行符设置，
/// 加上保存和「选中全部匹配」。
#[test]
fn edits_in_diff_matches_the_diff_command_list() {
    use Action::*;
    let expected = [
        Save,
        SaveWithoutFormatting,
        Undo,
        Redo,
        Cut,
        Copy,
        Paste,
        SelectAll,
        ToggleComment,
        DeleteLine,
        DeleteAllLeft,
        CursorLineStart,
        CursorLineEnd,
        DeleteAllRight,
        CutToLineEnd,
        TransposeLetters,
        InsertLineBreak,
        InsertLineBelow,
        InsertLineAbove,
        IndentLines,
        OutdentLines,
        MoveLinesUp,
        MoveLinesDown,
        CopyLinesUp,
        CopyLinesDown,
        JoinLines,
        ExpandSelection,
        ShrinkSelection,
        AddCursorAbove,
        AddCursorBelow,
        AddNextOccurrence,
        SkipToNextOccurrence,
        SelectAllOccurrences,
        RemoveSecondaryCursors,
        AddCursorsToLineEnds,
        CursorUndo,
        CursorRedo,
        ColumnSelectUp,
        ColumnSelectDown,
        ColumnSelectLeft,
        ColumnSelectRight,
        SelectAllMatches,
        JumpToBracket,
        TransformToUppercase,
        TransformToLowercase,
        TransformToTitlecase,
        SortLinesAscending,
        SortLinesDescending,
        TrimTrailingWhitespace,
        UnescapeUnicode,
        EscapeUnicode,
        PrettyPrintJson,
        MinifyJson,
        Format,
        FormatSelection,
        Fix,
    ];
    for &action in ACTIONS {
        assert_eq!(
            action.edits_in_diff(),
            expected.contains(&action),
            "{action:?}"
        );
    }
}

#[test]
fn the_tree_gets_plain_letters_and_paging_keys() {
    // 以下按键由文件树自行处理：键入字母、数字跳到对应行，`PageUp`、`PageDown` 翻一屏。
    // `Home`、`End` 在键位表中没有绑定。
    for os in ALL_OS {
        for key in [
            KeyCode::Char('d'),
            KeyCode::Char('7'),
            KeyCode::PageUp,
            KeyCode::PageDown,
        ] {
            assert_eq!(
                runs(os, Mods::NONE, key, Context::Tree),
                None,
                "{os:?} {key:?}"
            );
        }
    }
}

#[test]
fn a_key_taken_by_the_input_method_still_matches_with_ctrl() {
    use winit::keyboard::{
        Key, KeyCode as Code, KeyLocation, ModifiersState, NamedKey, PhysicalKey,
    };

    let stroke = |physical, m| {
        let key = Key::Named(NamedKey::Process);
        Stroke::from_event(&key, "", physical, KeyLocation::Standard, m)
    };
    let comma = PhysicalKey::Code(Code::Comma);

    assert_eq!(
        stroke(comma, ModifiersState::CONTROL),
        Some(Stroke {
            key: KeyCode::Char(','),
            mods: Mods::CTRL,
        })
    );
    assert_eq!(
        stroke(
            PhysicalKey::Code(Code::KeyS),
            ModifiersState::CONTROL | ModifiersState::ALT
        ),
        Some(Stroke {
            key: KeyCode::Char('s'),
            mods: Mods::CTRL | Mods::ALT,
        })
    );
    // 没按 Ctrl 是在打字；不对应字符的键没有快捷键可匹配。
    assert_eq!(stroke(comma, ModifiersState::empty()), None);
    assert_eq!(stroke(comma, ModifiersState::SHIFT), None);
    assert_eq!(
        stroke(PhysicalKey::Code(Code::F1), ModifiersState::CONTROL),
        None
    );
}

/// 非拉丁字母的键盘上，按住 Ctrl、Alt 或 ⌘ 时按键位取美式键盘上的字符，快捷键照常生效；
/// 不按修饰键（打字）和 Windows 上按 Ctrl+Alt（`AltGr`）时不换，键面已是 ASCII 的不换。
#[test]
fn shortcuts_follow_key_positions_on_non_latin_layouts() {
    use winit::keyboard::{Key, KeyCode as Code, ModifiersState as M, PhysicalKey};

    let base =
        |text: &str, code, m| base_of(&Key::Character(text.into()), PhysicalKey::Code(code), m);
    for m in [M::CONTROL, M::CONTROL | M::SHIFT, M::ALT, M::SUPER] {
        assert_eq!(base("ф", Code::KeyA, m), "a", "{m:?}");
        assert_eq!(base("α", Code::KeyA, m), "a", "{m:?}");
    }
    assert_eq!(base("ф", Code::KeyA, M::empty()), "ф");
    let altgr = if cfg!(windows) { "ф" } else { "a" };
    assert_eq!(base("ф", Code::KeyA, M::CONTROL | M::ALT), altgr);
    // 标点键同样按键位；键面已是 ASCII 的按键面（德文键盘上 Y 键输入的是 z），没有对应字符的
    // 键原样保留。
    assert_eq!(base("х", Code::BracketLeft, M::CONTROL), "[");
    assert_eq!(base("z", Code::KeyY, M::CONTROL), "z");
    assert_eq!(base("é", Code::F1, M::CONTROL), "é");

    let stroke = Stroke::from_event(
        &Key::Character("ф".into()),
        &base("ф", Code::KeyA, M::CONTROL),
        PhysicalKey::Code(Code::KeyA),
        winit::keyboard::KeyLocation::Standard,
        M::CONTROL,
    )
    .unwrap();
    assert!(matches!(
        lookup(&bindings(Os::Windows), stroke, None, Context::Editor),
        Lookup::Run(actions) if actions.contains(&Action::SelectAll)
    ));
}

#[test]
fn diff_navigation_keys_reach_their_commands_from_key_events() {
    use winit::keyboard::{
        Key, KeyCode as Code, KeyLocation, ModifiersState, NamedKey, PhysicalKey,
    };

    let shift = ModifiersState::SHIFT;
    let alt = ModifiersState::ALT;
    let cases = [
        (
            NamedKey::F7,
            Code::F7,
            ModifiersState::empty(),
            Action::NextDifference,
        ),
        (NamedKey::F7, Code::F7, shift, Action::PreviousDifference),
        (NamedKey::F5, Code::F5, alt, Action::NextDifference),
        (
            NamedKey::F5,
            Code::F5,
            alt | shift,
            Action::PreviousDifference,
        ),
    ];
    for os in ALL_OS {
        let table = bindings(os);
        for (named, code, mods, action) in cases {
            let stroke = Stroke::from_event(
                &Key::Named(named),
                "",
                PhysicalKey::Code(code),
                KeyLocation::Standard,
                mods,
            )
            .unwrap();
            let found = lookup(&table, stroke, None, Context::Editor);
            assert!(
                matches!(&found, Lookup::Run(actions) if actions.contains(&action)),
                "{os:?} {named:?} {mods:?}"
            );
            assert!(action.navigates_diff());
        }
    }
}

/// IDEA 方案取 IDEA 在各系统上的默认键；Linux 与 Windows 只在少数几个键上不同。
#[test]
fn idea_key_labels_per_system() {
    let label = |os: Os, action: Action| {
        (Preset::Idea.bindings(os).iter())
            .filter(|b| b.action == action)
            .map(|b| b.label(os))
            .collect::<Vec<_>>()
    };
    assert_eq!(label(Os::Mac, Action::ShowCommands), ["⇧⌘A"]);
    assert_eq!(label(Os::Windows, Action::ShowCommands), ["Ctrl+Shift+A"]);
    assert_eq!(label(Os::Mac, Action::QuickOpen), ["⇧⌘O", "⇧⇧"]);
    assert_eq!(
        label(Os::Windows, Action::QuickOpen),
        ["Ctrl+Shift+N", "Shift Shift"]
    );
    assert_eq!(label(Os::Mac, Action::GoToDefinition), ["⌘B"]);
    assert_eq!(label(Os::Mac, Action::Format), ["⌥⌘L"]);
    assert_eq!(label(Os::Windows, Action::Format), ["Ctrl+Alt+L"]);
    assert_eq!(label(Os::Mac, Action::CopyLinesDown), ["⌘D"]);
    assert_eq!(label(Os::Mac, Action::DeleteLine), ["⌘⌫"]);
    assert_eq!(label(Os::Windows, Action::DeleteLine), ["Ctrl+Y"]);
    assert_eq!(label(Os::Mac, Action::GoToLine), ["⌘L"]);
    assert_eq!(label(Os::Mac, Action::ExpandSelection), ["⌥↑"]);
    assert_eq!(label(Os::Windows, Action::ExpandSelection), ["Ctrl+W"]);
    assert_eq!(label(Os::Mac, Action::ShowCommit), ["⌘K"]);
    assert_eq!(label(Os::Mac, Action::GitShowLog), ["⌘9"]);
    assert_eq!(label(Os::Windows, Action::GitShowLog), ["Alt+9"]);
    assert_eq!(label(Os::Mac, Action::ToggleTerminal), ["⌥F12"]);
    assert_eq!(label(Os::Windows, Action::CloseTab), ["Ctrl+F4"]);
    assert_eq!(label(Os::Linux, Action::ZoomIn), ["Ctrl+Shift+Alt+="]);
    assert_eq!(label(Os::Windows, Action::ZoomIn), ["Shift+Alt+="]);
    assert!(label(Os::Mac, Action::OpenRecent).is_empty());
    assert_eq!(label(Os::Mac, Action::OpenRecentFile), ["⌘E"]);
    assert_eq!(label(Os::Windows, Action::OpenRecentFile), ["Ctrl+E"]);
    assert!(label(Os::Windows, Action::Quit).is_empty());

    // 编辑区里 ⌘B 跳到定义，可编辑的 Markdown 预览里 ⌘B 加粗。
    let table = Preset::Idea.bindings(Os::Mac);
    let first = |mods, key, context| match lookup(&table, Stroke { key, mods }, None, context) {
        Lookup::Run(actions) => actions.first().copied(),
        _ => None,
    };
    let b = KeyCode::Char('b');
    assert_eq!(
        first(Mods::META, b, Context::Editor),
        Some(Action::GoToDefinition)
    );
    assert_eq!(
        first(Mods::META, b, Context::Markdown),
        Some(Action::MarkdownBold)
    );
    // ⌃R 运行，终端里交给 shell；⌘T 在终端里新建标签，在其他地方更新项目。
    let (r, t) = (KeyCode::Char('r'), KeyCode::Char('t'));
    assert_eq!(
        first(Mods::CTRL, r, Context::Editor),
        Some(Action::RunConfiguration)
    );
    assert_eq!(first(Mods::CTRL, r, Context::Terminal), None);
    assert_eq!(
        first(Mods::META, t, Context::Terminal),
        Some(Action::NewTerminal)
    );
    assert_eq!(first(Mods::META, t, Context::Editor), Some(Action::GitPull));
    // 连按两次 Shift 是两段组合键，第一次单按不执行命令。
    let tap = Stroke {
        key: KeyCode::Tap,
        mods: Mods::SHIFT,
    };
    assert_eq!(lookup(&table, tap, None, Context::Editor), Lookup::Chord);
    assert_eq!(
        lookup(&table, tap, Some(tap), Context::Editor),
        Lookup::Run(vec![Action::QuickOpen])
    );
}

/// 按键的写法读入后再写出不变；写法不对时读不出来。
/// Eclipse 方案（#1063）：Eclipse 的键；Eclipse 没有的命令沿用 IDEA 的键，被 Eclipse 占用的
/// 键不沿用。
#[test]
fn eclipse_keys_fall_back_to_idea_for_other_commands() {
    let label = |os: Os, action: Action| {
        (Preset::Eclipse.bindings(os).iter())
            .filter(|b| b.action == action)
            .map(|b| b.label(os))
            .collect::<Vec<_>>()
    };
    assert_eq!(label(Os::Windows, Action::QuickOpen), ["Ctrl+Shift+R"]);
    assert_eq!(label(Os::Mac, Action::QuickOpen), ["⇧⌘R"]);
    assert_eq!(label(Os::Windows, Action::DeleteLine), ["Ctrl+D"]);
    assert_eq!(label(Os::Windows, Action::CopyLinesDown), ["Ctrl+Alt+↓"]);
    assert_eq!(label(Os::Mac, Action::LspCodeActions), ["⌘1"]);
    assert_eq!(label(Os::Windows, Action::GitShowLog), ["Alt+9"]);
    // IDEA 的 `Ctrl+Y` 是删除行，在 Eclipse 方案中是重做。
    assert_eq!(label(Os::Windows, Action::Redo), ["Ctrl+Y"]);
    // Eclipse 惯用于类型层次的 `Ctrl+T` 不沿用 IDEA 方案的 Git 拉取。
    assert!(label(Os::Windows, Action::GitPull).is_empty());
    assert!(label(Os::Mac, Action::GitPull).is_empty());
    // 「下一处标注」：编辑区中先是问题，差异中问题不可用时转到下一处改动。
    let table = Preset::Eclipse.bindings(Os::Windows);
    let stroke = Stroke {
        key: KeyCode::Char('.'),
        mods: Mods::CTRL,
    };
    let found = lookup(&table, stroke, None, Context::Editor);
    let expected = vec![Action::LspNextProblem, Action::NextDifference];
    assert_eq!(found, Lookup::Run(expected));
}

/// 鼠标侧键在各方案中默认后退、前进，焦点在终端里同样执行；中键默认没有绑定（#1049）。
#[test]
fn side_mouse_buttons_go_back_and_forward_everywhere() {
    let mouse = |key| Stroke {
        key,
        mods: Mods::NONE,
    };
    for preset in Preset::ALL {
        let table = preset.bindings(Os::CURRENT);
        for context in [Context::Editor, Context::Terminal, Context::Other] {
            let back = lookup(&table, mouse(KeyCode::MouseBack), None, context);
            assert_eq!(back, Lookup::Run(vec![Action::GoBack]), "{preset:?}");
            let forward = lookup(&table, mouse(KeyCode::MouseForward), None, context);
            assert_eq!(forward, Lookup::Run(vec![Action::GoForward]), "{preset:?}");
            let middle = lookup(&table, mouse(KeyCode::MouseMiddle), None, context);
            assert_eq!(middle, Lookup::None, "{preset:?}");
        }
    }
}

#[test]
fn key_specs_round_trip() {
    for os in ALL_OS {
        for preset in Preset::ALL {
            for b in preset.bindings(os) {
                let text = binding_spec(b.first, b.second, os);
                assert_eq!(parse_spec(&text), Some((b.first, b.second)), "{text}");
            }
        }
    }
    let ctrl_plus = Stroke {
        key: KeyCode::Char('+'),
        mods: Mods::CTRL,
    };
    assert_eq!(parse_spec("Ctrl++"), Some((ctrl_plus, None)));
    assert_eq!(
        parse_spec("win+F4").map(|(s, _)| s),
        Some(Stroke {
            key: KeyCode::F(4),
            mods: Mods::META
        })
    );
    for bad in [
        "",
        "ctrl+",
        "ctrl+shift",
        "f13",
        "a b c",
        "ctrl+hyper+a",
        "numpad_x",
    ] {
        assert_eq!(parse_spec(bad), None, "{bad}");
    }
}

/// 改过的键整组替换命令在方案中的键，并从其他命令上拿走同一个键；配置中的写法读写一致。
#[test]
fn custom_keys_replace_the_preset_and_take_the_key() {
    let mut map = std::collections::BTreeMap::new();
    map.insert("quickOpen".to_owned(), vec!["cmd+p".to_owned()]);
    map.insert("format".to_owned(), vec![]);
    map.insert("noSuchCommand".to_owned(), vec!["cmd+j".to_owned()]);
    map.insert(
        "save".to_owned(),
        vec!["cmd+s".to_owned(), "cmd+".to_owned()],
    );
    let (custom, problems) = Custom::from_config(&map);
    assert_eq!(problems.len(), 2, "{problems:?}");
    let table = custom.apply(Preset::Idea, Os::Mac);
    let keys = |action| {
        (table.iter())
            .filter(|b| b.action == action)
            .map(|b| b.label(Os::Mac))
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(Action::QuickOpen), ["⌘P"]);
    assert!(keys(Action::Format).is_empty());
    assert_eq!(keys(Action::Save), ["⌘S"]);
    let mut written = map.clone();
    written.remove("noSuchCommand");
    written.insert("save".to_owned(), vec!["cmd+s".to_owned()]);
    assert_eq!(custom.to_config(Os::Mac), written);

    // ⌘D 改给「添加下一处匹配」后，「复制行」不再占用它。
    let mut custom = Custom::default();
    let cmd_d = parse_spec("cmd+d").unwrap();
    custom.set(Action::AddNextOccurrence, vec![cmd_d]);
    let table = custom.apply(Preset::Idea, Os::Mac);
    let found = lookup(&table, cmd_d.0, None, Context::Editor);
    assert_eq!(found, Lookup::Run(vec![Action::AddNextOccurrence]));
    // 两个改过的命令抢同一个键时，只有一个命令得到它；去掉其中一个后另一个得到。
    custom.set(Action::Format, vec![cmd_d]);
    let table = custom.apply(Preset::Idea, Os::Mac);
    let Lookup::Run(found) = lookup(&table, cmd_d.0, None, Context::Editor) else {
        panic!("⌘D 应有命令");
    };
    assert_eq!(found.len(), 1);
    custom.release(found[0], cmd_d);
    let table = custom.apply(Preset::Idea, Os::Mac);
    let other = lookup(&table, cmd_d.0, None, Context::Editor);
    assert!(matches!(other, Lookup::Run(ref a) if a.len() == 1 && a[0] != found[0]));
    custom.reset(Action::Format);
    custom.reset(Action::AddNextOccurrence);
    assert!(custom.is_empty());
    for (i, action) in ACTIONS.iter().enumerate() {
        assert_eq!(Action::from_id(&action.id()), Some(*action));
        assert!(!ACTIONS[i + 1..].iter().any(|a| a.id() == action.id()));
    }
}

/// macOS 上两套方案按各自编辑器的默认键位绑定 `⌃` 字母键：IDEA 占作其他功能的键不绑定，查找条
/// 等输入框里不生效，其他系统不绑定。
#[test]
fn control_letters_follow_each_editor_on_macos() {
    use Action::*;
    use Preset::{Idea, VsCode};
    let run = |preset: Preset, mods: Mods, c: char, context: Context| {
        let stroke = Stroke {
            key: KeyCode::Char(c),
            mods,
        };
        match lookup(&preset.bindings(Os::Mac), stroke, None, context) {
            Lookup::Run(actions) => actions.first().copied(),
            _ => None,
        }
    };
    let ctrl = Mods::CTRL;
    for (c, vscode, idea) in [
        ('a', Some(CursorLineStart), Some(CursorHome)),
        ('e', Some(CursorLineEnd), Some(CursorEnd)),
        ('f', Some(CursorRight), Some(CursorRight)),
        ('b', Some(CursorLeft), Some(CursorLeft)),
        ('n', Some(CursorDown), Some(CursorDown)),
        ('p', Some(CursorUp), Some(CursorUp)),
        ('d', Some(DeleteRight), None),
        ('h', Some(DeleteLeft), None),
        ('k', Some(DeleteAllRight), Some(CutToLineEnd)),
        ('t', Some(TransposeLetters), None),
        ('o', Some(InsertLineBreak), None),
        ('l', None, Some(ScrollToCenter)),
    ] {
        assert_eq!(
            run(VsCode, ctrl, c, Context::Editor),
            vscode,
            "VS Code ⌃{c}"
        );
        assert_eq!(run(Idea, ctrl, c, Context::Editor), idea, "IDEA ⌃{c}");
        assert_eq!(
            run(VsCode, ctrl, c, Context::Markdown),
            vscode,
            "Markdown ⌃{c}"
        );
        assert_eq!(run(VsCode, ctrl, c, Context::Find), None, "查找条 ⌃{c}");
    }
    assert_eq!(
        run(VsCode, ctrl | Mods::SHIFT, 'a', Context::Editor),
        Some(CursorLineStart)
    );
    let windows = Stroke {
        key: KeyCode::Char('a'),
        mods: ctrl,
    };
    assert_eq!(
        lookup(
            &VsCode.bindings(Os::Windows),
            windows,
            None,
            Context::Editor
        ),
        Lookup::Run(vec![SelectAll])
    );
}

#[test]
fn macos_character_palette_stroke_is_unbound() {
    let stroke = Stroke {
        key: KeyCode::Space,
        mods: Mods::CTRL | Mods::META,
    };
    for preset in Preset::ALL {
        let bindings = preset.bindings(Os::Mac);
        assert!(
            bindings
                .iter()
                .all(|b| b.first != stroke && b.second != Some(stroke))
        );
    }
}

/// `keyboard.shortcuts` 中插件目标的三种写法：插件命令、命名片段和对话框。写法不对的目标单独报告。
/// 插件目标的条目不进入键位表，改动其他命令时原样写回，只在设置中改动它时才重写。
#[test]
fn plugin_targets_in_shortcuts_parse_and_stay_as_written() {
    let plugin = |id| match parse_target(id) {
        Target::Plugin(target) => Some((target.kind, target.owned_by("acme.keys"))),
        _ => None,
    };
    let command = Some((PluginTargetKind::Command, true));
    assert_eq!(plugin("acme.keys.build"), command);
    // 命令标识不含点号，最后一个点号之前都是插件标识。
    assert_eq!(
        plugin("acme.keys.build.release"),
        Some((PluginTargetKind::Command, false))
    );
    let snippet = Some((PluginTargetKind::Snippet, true));
    assert_eq!(plugin("snippet:acme.keys.Bold Wrap"), snippet);
    assert_eq!(
        plugin("dialog:acme.keys.main"),
        Some((PluginTargetKind::Dialog, true))
    );
    assert_eq!(
        plugin("dialog:other.main"),
        Some((PluginTargetKind::Dialog, false))
    );
    assert_eq!(parse_target("quickOpen"), Target::Action(Action::QuickOpen));
    assert_eq!(parse_target("noSuchCommand"), Target::Unknown);
    for bad in [
        "Acme.Build",
        "acme.",
        "snippet:acme",
        "dialog:acme.Main",
        "snippet:.x",
    ] {
        assert_eq!(parse_target(bad), Target::Malformed, "{bad}");
    }

    let mut map = std::collections::BTreeMap::new();
    map.insert("acme.keys.build".to_owned(), vec!["Ctrl+Alt+B".to_owned()]);
    map.insert(
        "snippet:acme.keys.wrap".to_owned(),
        vec!["nonsense".to_owned()],
    );
    map.insert("dialog:acme.keys.main".to_owned(), vec![]);
    map.insert("Acme.Build".to_owned(), vec!["cmd+j".to_owned()]);
    let (mut custom, problems) = Custom::from_config(&map);
    assert_eq!(problems.len(), 2, "{problems:?}");
    let preset = Custom::default().apply(Preset::Idea, Os::Mac);
    assert_eq!(custom.apply(Preset::Idea, Os::Mac), preset);
    custom.set(Action::Format, vec![]);
    let mut written = map.clone();
    written.remove("Acme.Build");
    written.insert("format".to_owned(), vec![]);
    assert_eq!(custom.to_config(Os::Mac), written);
    let b = parse_spec("ctrl+alt+b").unwrap();
    custom.release_plugin("acme.keys.build", b, Os::Mac);
    custom.set_plugin("dialog:acme.keys.main", &[b], Os::Mac);
    custom.reset_plugin("snippet:acme.keys.wrap");
    let written = custom.to_config(Os::Mac);
    assert_eq!(written["acme.keys.build"], Vec::<String>::new());
    assert_eq!(written["dialog:acme.keys.main"], ["ctrl+alt+b"]);
    assert!(!written.contains_key("snippet:acme.keys.wrap"));
}
