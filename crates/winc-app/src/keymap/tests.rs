//! `keymap` 的测试：三个系统上绑定表不冲突、组合键等第二段，以及输入法接管的按键。

use super::*;

/// 全局命令改用终端专用的键时，终端专用的命令保留该键：终端里执行终端专用的命令，终端以外
/// 执行新命令。
#[test]
fn a_global_binding_keeps_the_terminal_key_in_the_terminal() {
    let os = Os::CURRENT;
    let base = Preset::VsCode.bindings(os);
    let terminal = base.iter().find(|b| b.action == Action::NewTerminal);
    let key = terminal.map(|b| (b.first, b.second)).unwrap();
    let mut custom = Custom::default();
    custom.set(Action::Settings, vec![key]);
    let table = custom.apply(Preset::VsCode, os);

    assert_eq!(
        lookup(&table, key.0, None, Context::Editor),
        Lookup::Run(vec![Action::Settings])
    );
    assert_eq!(
        lookup(&table, key.0, None, Context::Terminal),
        Lookup::Run(vec![Action::NewTerminal])
    );
}

const ALL_OS: [Os; 3] = [Os::Mac, Os::Windows, Os::Linux];

/// VS Code 方案在 `os` 上的绑定表；下面逐键检查的测试都针对这套方案。
fn bindings(os: Os) -> Vec<Binding> {
    Preset::VsCode.bindings(os)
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

/// IDEA 方案里 F4 在编辑区打开差异对应的文件；不在差异里时命令不接手。
#[test]
fn f4_opens_the_file_of_a_diff_in_the_idea_preset() {
    let f4 = Stroke {
        key: KeyCode::F(4),
        mods: Mods::NONE,
    };
    for os in ALL_OS {
        let table = Preset::Idea.bindings(os);
        let Lookup::Run(actions) = lookup(&table, f4, None, Context::Editor) else {
            panic!("{os:?} 的编辑区应有 F4");
        };
        assert_eq!(actions.first(), Some(&Action::DiffOpenFile), "{os:?}");
        // 更改列表、文件树里的 F4 仍是它们自己的命令。
        let Lookup::Run(changes) = lookup(&table, f4, None, Context::Changes) else {
            panic!("{os:?} 的更改列表里应有 F4");
        };
        assert_eq!(changes.first(), Some(&Action::ChangesOpenSource));
        let Lookup::Run(tree) = lookup(&table, f4, None, Context::Tree) else {
            panic!("{os:?} 的文件树里应有 F4");
        };
        assert_eq!(tree.first(), Some(&Action::OpenSelected));
    }
    // VS Code 方案不绑 F4：编辑区里它仍是「下一处结果」。
    let Lookup::Run(actions) = lookup(&Preset::VsCode.bindings(Os::Mac), f4, None, Context::Editor)
    else {
        panic!("VS Code 的编辑区应有 F4");
    };
    assert_eq!(actions.first(), Some(&Action::NextResult));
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
