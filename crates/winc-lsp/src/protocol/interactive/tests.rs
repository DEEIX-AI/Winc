//! 语言服务器交互消息的解码测试。

use super::*;

/// 参数位置以 UTF-16 传输，即使编辑器协商的位置用 UTF-32。
#[test]
fn signature_parameters_use_utf16() {
    let value = Value::parse(
        r#"{"signatures":[{"label":"f(😀, value)","parameters":[{"label":[2,4]},{"label":[6,11],"documentation":"Selected"}]}],"activeParameter":1}"#,
    ).unwrap();
    let decoded = signature(value).unwrap();
    assert_eq!(&decoded.label[decoded.parameter.unwrap()], "value");
    assert_eq!(decoded.documentation.unwrap().value, "Selected");
}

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
}

/// 语义标记的数值直接进入紧凑数组，保持增量的位置。
#[test]
fn semantic_tokens_use_compact_full_and_delta_payloads() {
    let value = Value::parse(r#"{"resultId":"a","data":[0,3,1,1,0]}"#).unwrap();
    assert_eq!(
        semantic(value),
        Some(SemanticTokens::Full {
            id: Some("a".into()),
            data: vec![0, 3, 1, 1, 0]
        })
    );
    let value =
        Value::parse(r#"{"resultId":"b","edits":[{"start":3,"deleteCount":1,"data":[9]}]}"#)
            .unwrap();
    assert_eq!(
        semantic(value),
        Some(SemanticTokens::Delta {
            id: Some("b".into()),
            edits: vec![SemanticEdit {
                start: 3,
                delete: 1,
                data: vec![9]
            }]
        })
    );
    assert!(semantic(Value::parse(r#"{"data":[0,3]}"#).unwrap()).is_none());
}

/// 内联提示按服务器声明启用；字符串标签与分段标签都可解码，类别、间隔、说明、修改与位置
/// 保留，带 `data` 的提示保留原文供获取详情，空标签的提示略过。
#[test]
fn inlay_hints_decode_labels_kinds_and_resolve_data() {
    let caps = Value::parse(r#"{"inlayHintProvider":{"resolveProvider":true}}"#).unwrap();
    let provider = |name: &str| caps.field(name).is_some();
    assert_eq!(options(caps, provider).inlay_hints, Some(true));
    let caps = Value::parse(r#"{"inlayHintProvider":true}"#).unwrap();
    assert_eq!(
        options(caps, |name| caps.field(name).is_some()).inlay_hints,
        Some(false)
    );

    let value = Value::parse(concat!(
        r#"[{"position":{"line":0,"character":5},"label":": i32","kind":1,"paddingLeft":true,"#,
        r#""textEdits":[{"range":{"start":{"line":0,"character":5},"end":{"line":0,"character":5}},"newText":": i32"}]},"#,
        r#"{"position":{"line":1,"character":4},"label":[{"value":"count"},{"value":":","tooltip":"name"},"#,
        r#"{"value":"Vec","location":{"uri":"file:///v.rs","range":{"start":{"line":3,"character":0},"end":{"line":3,"character":3}}}}],"#,
        r#""kind":2,"paddingRight":true,"tooltip":{"kind":"markdown","value":"**doc**"},"data":7},"#,
        r#"{"position":{"line":2,"character":0},"label":""}]"#,
    ))
    .unwrap();
    let Some(InteractiveResponse::InlayHints(hints)) =
        interactive_response(value, InteractiveKind::InlayHints)
    else {
        panic!("expected inlay hints");
    };
    assert_eq!(hints.len(), 2);
    let (ty, param) = (&hints[0], &hints[1]);
    assert_eq!(
        (ty.text(), ty.kind, ty.padding_left),
        (": i32".into(), Some(InlayKind::Type), true)
    );
    assert_eq!(ty.text_edits[0].new_text, ": i32");
    assert!(!ty.resolvable());
    assert_eq!(param.text(), "count:Vec");
    assert_eq!(
        (param.kind, param.padding_right),
        (Some(InlayKind::Parameter), true)
    );
    assert_eq!(
        param.label[1].tooltip.as_ref().map(|t| t.value.as_str()),
        Some("name")
    );
    assert_eq!(
        param.label[2].location.as_ref().map(|l| l.uri.as_str()),
        Some("file:///v.rs")
    );
    assert_eq!(
        param.tooltip.as_ref().map(|t| t.value.as_str()),
        Some("**doc**")
    );
    assert!(param.resolvable());
    assert!(matches!(
        interactive_response(Value::parse("null").unwrap(), InteractiveKind::InlayHints),
        Some(InteractiveResponse::InlayHints(hints)) if hints.is_empty()
    ));
}
