//! 调用模型的测试：各协议的请求和响应、错误说明，以及经 `curl` 发送的请求内容不变。

use super::*;

fn endpoint(protocol: AiProtocol) -> Endpoint {
    Endpoint {
        protocol,
        base_url: "https://example.com/v1".into(),
        model: "m".into(),
        effort: None,
        api_key: Some("k".into()),
        timeout: 30,
        verify_certificate: true,
        headers: BTreeMap::new(),
    }
}

#[test]
fn endpoint_debug_hides_credentials() {
    let mut endpoint = endpoint(AiProtocol::Responses);
    endpoint.base_url = "https://user:password@example.com".into();
    endpoint.api_key = Some("private-api-key".into());
    endpoint
        .headers
        .insert("Authorization".into(), "private-header".into());
    let debug = format!("{endpoint:?}");
    for secret in ["password", "private-api-key", "private-header"] {
        assert!(!debug.contains(secret));
    }
}

#[test]
fn each_protocol_has_its_path_body_and_key_header() {
    let body = |p| request(&endpoint(p), "S", "U").1.compact();
    assert_eq!(
        request(&endpoint(AiProtocol::ChatCompletions), "S", "U").0,
        "/chat/completions"
    );
    assert_eq!(
        body(AiProtocol::ChatCompletions),
        concat!(
            r#"{"messages":[{"content":"S","role":"system"},"#,
            r#"{"content":"U","role":"user"}],"model":"m"}"#
        )
    );
    assert_eq!(
        body(AiProtocol::Responses),
        r#"{"input":"U","instructions":"S","model":"m","store":false}"#
    );
    assert_eq!(
        body(AiProtocol::Messages),
        r#"{"max_tokens":8192,"messages":[{"content":"U","role":"user"}],"model":"m","system":"S"}"#
    );
    assert_eq!(
        body(AiProtocol::Interactions),
        r#"{"input":"U","model":"m","system_instruction":"S"}"#
    );

    // 设置了推理强度时按各协议的字段发送。
    for (protocol, field) in [
        (AiProtocol::ChatCompletions, r#""reasoning_effort":"low""#),
        (AiProtocol::Responses, r#""reasoning":{"effort":"low"}"#),
        (AiProtocol::Messages, r#""output_config":{"effort":"low"}"#),
        (
            AiProtocol::Interactions,
            r#""generation_config":{"thinking_level":"low"}"#,
        ),
    ] {
        let endpoint = Endpoint {
            effort: Some("low".into()),
            ..endpoint(protocol)
        };
        let body = request(&endpoint, "S", "U").1.compact();
        assert!(body.contains(field), "{body}");
    }

    let names = |p| {
        headers(&endpoint(p))
            .into_iter()
            .map(|(n, _)| n)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(AiProtocol::Responses), ["Authorization"]);
    assert_eq!(
        names(AiProtocol::Messages),
        ["x-api-key", "anthropic-version"]
    );
    assert_eq!(names(AiProtocol::Interactions), ["x-goog-api-key"]);
    let keyless = Endpoint {
        api_key: None,
        ..endpoint(AiProtocol::ChatCompletions)
    };
    assert!(headers(&keyless).is_empty());
}

#[test]
fn conversations_include_previous_turns_for_each_protocol() {
    let mut conversation = Conversation::default();
    conversation.push(Message::user("first question"));
    conversation.push(Message::assistant("first answer"));
    conversation.push(Message::user("follow-up"));
    for protocol in [
        AiProtocol::ChatCompletions,
        AiProtocol::Responses,
        AiProtocol::Messages,
        AiProtocol::Interactions,
    ] {
        let (_, body) =
            request_messages(&endpoint(protocol), "instructions", conversation.messages());
        let body = body.compact();
        for text in [
            "first question",
            "first answer",
            "follow-up",
            "instructions",
        ] {
            assert!(body.contains(text), "{protocol:?}: {body}");
        }
    }
    conversation.clear();
    assert!(conversation.messages().is_empty());
}

#[test]
fn interaction_steps_are_preserved_only_for_the_same_endpoint() {
    let endpoint = endpoint(AiProtocol::Interactions);
    let response = br#"{"steps":[{"type":"model_output","content":[{"type":"text","text":"answer"}],"signature":"opaque"}]}"#;
    let reply = decode_message(&endpoint, 200, response).unwrap();
    let messages = [Message::user("question"), reply, Message::user("follow-up")];
    let (_, body) = request_messages(&endpoint, "", &messages);
    assert!(body.compact().contains(r#""signature":"opaque""#));

    let different_model = Endpoint {
        model: "other".into(),
        ..endpoint
    };
    let (_, body) = request_messages(&different_model, "", &messages);
    assert!(!body.compact().contains("opaque"));
    assert!(body.compact().contains("answer"));
}

#[test]
fn errors_and_empty_responses_are_reported() {
    let endpoint = endpoint(AiProtocol::ChatCompletions);
    assert_eq!(
        decode_message(&endpoint, 401, br#"{"error":{"message":"invalid key"}}"#),
        Err(ResponseError::Status(401, Some("invalid key".into())))
    );
    assert_eq!(
        decode_message(&endpoint, 200, b"{}"),
        Err(ResponseError::Empty)
    );
}
