//! 代码操作分组、排序和菜单结构的测试。

use super::*;

/// 返回类别为 `kind`、优先标志为 `preferred`、不可用原因为 `disabled` 的操作。
fn action(title: &str, kind: Option<&str>, preferred: bool, disabled: Option<&str>) -> CodeAction {
    let mut action = CodeAction::default();
    action.title = title.into();
    action.kind = kind.map(Into::into);
    action.preferred = preferred;
    action.disabled = disabled.map(Into::into);
    action
}

/// 快速修复在前、重构其次、其他最后；组内优先操作在前，其余保持服务器的顺序。
#[test]
fn actions_sort_by_group_then_preference() {
    let mut actions: Found = vec![
        action("organize", Some("source.organizeImports"), false, None),
        action(
            "extract",
            Some("refactor.extract"),
            false,
            Some("Select an expression"),
        ),
        action("fix b", Some("quickfix"), false, None),
        action("inline", Some("refactor.inline"), false, None),
        action("fix a", Some("quickfix"), true, None),
        action("plain", None, false, None),
    ]
    .into_iter()
    .map(|action| (0, action))
    .collect();
    sort_actions(&mut actions);
    let titles: Vec<_> = actions.iter().map(|(_, a)| a.title.as_str()).collect();
    assert_eq!(
        titles,
        ["fix a", "fix b", "extract", "inline", "organize", "plain"]
    );
    use MenuCommand::{LspActionGroup as Group, LspApplyAction as Apply};
    let menu: Vec<_> = action_menu(&actions)
        .into_iter()
        .map(|entry| match entry {
            MenuEntry::Item(command, enabled) => Some((command, enabled)),
            _ => None,
        })
        .collect();
    assert_eq!(
        menu,
        [
            Some((Group(0), false)),
            Some((Apply(0), true)),
            Some((Apply(1), true)),
            None,
            Some((Group(2), false)),
            Some((Apply(2), false)),
            Some((Apply(3), true)),
            None,
            Some((Group(4), false)),
            Some((Apply(4), true)),
            Some((Apply(5), true)),
        ]
    );
}

/// 行号栏的灯泡只为可用的局部操作亮起，整个文件的 `source` 类操作和不可用的操作不算。
#[test]
fn the_gutter_bulb_ignores_whole_file_and_disabled_actions() {
    let lights = |kind: Option<&str>, disabled: Option<&str>| {
        lights_gutter(&action("a", kind, false, disabled))
    };
    assert!(lights(Some("quickfix"), None));
    assert!(lights(Some("refactor.extract"), None));
    assert!(lights(Some("sourcery"), None));
    assert!(lights(None, None));
    assert!(!lights(Some("source"), None));
    assert!(!lights(Some("source.organizeImports"), None));
    assert!(!lights(Some("quickfix"), Some("Select an expression")));
}
