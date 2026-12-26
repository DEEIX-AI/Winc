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

/// `"edit": null` 按缺失处理且不丢弃整份列表。`source.fixAll` 必须带明确的 `kind`，保存时应用的
/// 操作必须类别相符且带编辑。
#[test]
fn code_actions_handle_null_edit_and_require_explicit_fix_all_kind() {
    let value = Value::parse(
        r#"[
            {"title":"Unrelated","edit":{"changes":{"file:///tmp/a.rs":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"newText":"x"}]}}},
            {"title":"Resolve later","kind":"source.fixAll.lint","edit":null,"data":1},
            {"title":"Command only","kind":"quickfix","edit":null,"command":{"title":"Run","command":"demo.run"}},
            {"title":"Sort by command","kind":"source.organizeImports","command":{"title":"Sort","command":"demo.sort"}}
        ]"#,
    )
    .unwrap();
    let actions = code_actions(value).unwrap();
    assert_eq!(actions.len(), 4);
    assert!(!actions[0].edits_within("source.fixAll", true));
    assert!(actions[1].edit.is_none());
    assert!(actions[1].needs_resolve());
    assert!(actions[1].edits_within("source.fixAll", true));
    assert!(!actions[1].edits_within("source.fixAll", false));
    assert!(actions[2].edit.is_none());
    assert_eq!(actions[2].command.as_ref().unwrap().name, "demo.run");
    // 类别不符或只有命令的操作不能作为整理导入应用。
    assert!(!(actions.iter()).any(|a| a.edits_within("source.organizeImports", true)));
}
