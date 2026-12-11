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

/// 仅整文件泛用 `source.*` 操作或已禁用项不会主动点亮行号栏灯泡；局部修复、重构或未分类项会点亮。
#[test]
fn lightbulb_ignores_source_actions_and_disabled_items() {
    assert!(!shows_lightbulb(&action(
        "Organize Imports",
        Some("source.organizeImports"),
        false,
        None,
    )));
    assert!(!shows_lightbulb(&action(
        "Source Action",
        Some("source"),
        false,
        None,
    )));
    assert!(!shows_lightbulb(&action(
        "Disabled Fix",
        Some("quickfix"),
        true,
        Some("Unavailable"),
    )));
    assert!(shows_lightbulb(&action(
        "Add import",
        Some("quickfix"),
        true,
        None,
    )));
    assert!(shows_lightbulb(&action(
        "Extract variable",
        Some("refactor.extract"),
        false,
        None,
    )));
    assert!(shows_lightbulb(&action("Plain fix", None, false, None)));
}
