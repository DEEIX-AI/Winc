//! 语言服务器交互消息的解码测试。

use super::*;

/// 同时覆盖由 URI 索引和携带版本的两种工作区修改。
#[test]
fn workspace_edits_preserve_versions_and_resources() {
    let value = Value::parse(
        r#"{"changes":{"file:///tmp/a%20b.rs":[{"range":{"start":{"line":1,"character":2},"end":{"line":1,"character":3}},"newText":"中"}]}}"#,
    ).unwrap();
    let edit = workspace_edit(value).unwrap();
    assert_eq!(edit.documents[0].uri, "file:///tmp/a%20b.rs");
    assert_eq!(edit.documents[0].edits[0].new_text, "中");
    let value = Value::parse(
        r#"{"documentChanges":[{"textDocument":{"uri":"file:///tmp/a.rs","version":3},"edits":[]},{"kind":"rename","oldUri":"file:///tmp/a.rs","newUri":"file:///tmp/b.rs"}]}"#,
    ).unwrap();
    let edit = workspace_edit(value).unwrap();
    assert_eq!(edit.documents[0].version, Some(3));
    assert!(edit.resource_operations);

    // gopls 在未跟踪版本或未打开文件上发送 `version: 0`，且部分服务器可能同时附带 `documentChanges: null`。
    let value = Value::parse(
        r#"{"documentChanges":[{"textDocument":{"uri":"file:///tmp/main.go","version":0},"edits":[]}]}"#,
    )
    .unwrap();
    let edit = workspace_edit(value).unwrap();
    assert_eq!(edit.documents[0].version, None);

    let value = Value::parse(
        r#"{"documentChanges":null,"changes":{"file:///tmp/main.go":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"newText":"x"}]}}"#,
    )
    .unwrap();
    let edit = workspace_edit(value).unwrap();
    assert_eq!(edit.documents.len(), 1);
    assert_eq!(edit.documents[0].edits[0].new_text, "x");
}

/// 单个代码操作携带 `edit: null` 时不应导致整份列表解码失败。
#[test]
fn code_actions_ignore_null_edit() {
    let value = Value::parse(
        r#"[
            {"title":"Run command","edit":null,"command":{"title":"Run","command":"tool.run"}},
            {"title":"Apply edit","edit":{"changes":{"file:///tmp/a.rs":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"newText":"x"}]}}},
            {"title":"Resolve later","edit":null}
        ]"#,
    )
    .unwrap();
    let actions = code_actions(value).unwrap();
    assert_eq!(actions.len(), 3);
    assert_eq!(actions[0].edit, None);
    assert_eq!(
        actions[0].command.as_ref().map(|c| c.name.as_str()),
        Some("tool.run")
    );
    assert!(!actions[0].needs_resolve());
    assert!(actions[1].edit.is_some());
    assert_eq!(actions[2].edit, None);
    assert_eq!(actions[2].command, None);
    assert!(actions[2].needs_resolve());
}
