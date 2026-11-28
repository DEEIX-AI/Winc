use super::*;

#[test]
fn identifies_commentary_in_live_messages_and_history() {
    let mut protocol = Protocol::default();
    let mut events = Vec::new();
    for (id, phase) in [("progress", "commentary"), ("answer", "final_answer")] {
        let message = json!({
            "type": "agentMessage", "id": id, "phase": phase, "text": id
        });
        let params = json!({"threadId": "s", "turnId": "t", "item": message});
        protocol.notification("item/started", &params, &mut events);
        protocol.notification(
            "item/agentMessage/delta",
            &json!({"threadId": "s", "turnId": "t", "itemId": id, "delta": id}),
            &mut events,
        );
        protocol.notification("item/completed", &params, &mut events);
        assert_eq!(
            item(&message).unwrap().kind,
            if id == "answer" {
                ItemKind::Message
            } else {
                ItemKind::Commentary
            }
        );
    }
    assert!(matches!(
        events.as_slice(),
        [Event::Item(_, started, false), Event::Delta(_, _, DeltaKind::Commentary, _),
         Event::Item(_, completed, true), Event::Item(_, answer, false),
         Event::Delta(_, _, DeltaKind::Message, _), Event::Item(_, _, true)]
            if started.kind == ItemKind::Commentary && completed.kind == ItemKind::Commentary
                && answer.kind == ItemKind::Message
    ));
}

#[test]
fn reads_codex_quota_windows_and_converts_usage_to_remaining() {
    let limits = rate_limits(&json!({"rateLimitsByLimitId": {"codex": {
        "primary": {"usedPercent": 60.5, "windowDurationMins": 300, "resetsAt": 12345},
        "secondary": {"usedPercent": 12, "windowDurationMins": 10080}
    }}}));
    assert_eq!(limits.len(), 2);
    assert_eq!(limits[0].remaining, 39.5);
    assert_eq!(limits[0].minutes, 300);
    assert_eq!(limits[0].resets_at, Some(12345));
    assert_eq!(limits[1].remaining, 88.0);
    assert!(rate_limits(&json!({"rateLimits": null})).is_empty());
}

#[test]
fn turn_start_applies_the_selected_permissions() {
    use crate::PermissionMode;

    let mut protocol = Protocol::default();
    protocol.loaded.insert("thread".into());
    for (permissions, approval, reviewer, sandbox) in [
        (PermissionMode::Ask, "on-request", "user", "workspaceWrite"),
        (
            PermissionMode::AutoReview,
            "on-request",
            "auto_review",
            "workspaceWrite",
        ),
        (
            PermissionMode::FullAccess,
            "never",
            "user",
            "dangerFullAccess",
        ),
    ] {
        let (request, _) = protocol
            .command(
                1,
                Command::Send {
                    session: "thread".into(),
                    text: "Hello".into(),
                    images: Vec::new(),
                    model: None,
                    effort: None,
                    permissions,
                    plan_mode: false,
                },
                Path::new("/workspace"),
            )
            .unwrap();
        let params = &request["params"];
        assert_eq!(params["approvalPolicy"], approval);
        assert_eq!(params["approvalsReviewer"], reviewer);
        assert_eq!(params["sandboxPolicy"]["type"], sandbox);
        if sandbox == "workspaceWrite" {
            assert_eq!(params["sandboxPolicy"]["networkAccess"], false);
        }
    }
}

#[test]
fn expired_approvals_invalidate_the_original_wire_request() {
    let mut protocol = Protocol::default();
    protocol.loaded.insert("thread".into());
    let mut events = Vec::new();
    let params = json!({
        "threadId": "thread", "turnId": "turn", "itemId": "command", "command": "echo example",
    });
    assert!(
        protocol
            .server_request(
                1,
                json!("server-id"),
                "item/commandExecution/requestApproval",
                &params,
                &mut events,
            )
            .is_none()
    );
    let replies = protocol.expire_approvals(Instant::now() + APPROVAL_TIMEOUT, &mut events);
    assert_eq!(replies[0]["id"], "server-id");
    assert!(replies[0].get("result").is_none());
    assert!(matches!(events.last(), Some(Event::ApprovalExpired(1))));
    assert!(
        protocol
            .command(
                2,
                Command::Approve {
                    approval: 1,
                    decision: ApprovalDecision::Accept,
                },
                Path::new("/project")
            )
            .is_err()
    );
}

#[test]
fn failed_turn_keeps_the_diagnostic_and_resolves_pending_review() {
    let mut protocol = Protocol::default();
    protocol.loaded.insert("thread".into());
    let mut events = Vec::new();
    let approval = json!({
        "threadId": "thread", "turnId": "turn", "itemId": "command", "command": "echo example",
    });
    protocol.server_request(
        1,
        json!(7),
        "item/commandExecution/requestApproval",
        &approval,
        &mut events,
    );
    events.clear();
    protocol.notification("turn/completed", &json!({
            "threadId": "thread",
            "turn": {"id":"turn", "status":"failed", "error":{"message":"tool connection lost"}, "items":[]},
        }), &mut events);
    assert!(matches!(events.as_slice(), [
            Event::ApprovalResolved(1),
            Event::Item(_, item, true),
            Event::TurnEnded(_, TurnStatus::Failed),
        ] if item.kind == ItemKind::Error && item.text == "tool connection lost"));
}

#[test]
fn line_counts_read_the_agent_patch_and_ignore_its_headers() {
    let change = json!({
        "path": "src/lib.rs", "kind": {"type": "update"},
        "diff": "--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,2 +1,3 @@\n-old\n+new\n+++ prefix\n context\n\nMoved to: src/main.rs",
    });
    assert_eq!(
        line_changes(&change),
        Some(LineChanges {
            added: 2,
            removed: 1
        })
    );
    let change = json!({"path":"new.txt","kind":{"type":"add"},"diff":"one\ntwo\n"});
    assert_eq!(
        line_changes(&change),
        Some(LineChanges {
            added: 2,
            removed: 0
        })
    );
}

#[test]
fn turn_input_includes_png_as_an_image() {
    let img1: std::sync::Arc<[u8]> = std::sync::Arc::from(&[0x89, b'P', b'N', b'G'][..]);
    let img2: std::sync::Arc<[u8]> = std::sync::Arc::from(&[0_u8][..]);
    let input = turn_input("Describe this".into(), &[img1, img2.clone()]);
    assert_eq!(input[0]["text"], "Describe this");
    assert_eq!(input[1]["type"], "image");
    assert_eq!(input[1]["url"], "data:image/png;base64,iVBORw==");
    assert_eq!(input[2]["type"], "image");
    assert_eq!(turn_input(String::new(), &[img2]).len(), 1);
}

#[test]
fn p0_codex_commands_encode_plan_compact_review_rename_archive_and_fork() {
    let mut protocol = Protocol::default();
    let root = Path::new("/project");
    protocol.loaded.insert("t1".into());

    // Plan mode forces readOnly sandbox and prefixes plan instruction even for empty text.
    let (req, _) = protocol
        .command(
            1,
            Command::Send {
                session: "t1".into(),
                text: String::new(),
                images: Vec::new(),
                model: None,
                effort: None,
                permissions: PermissionMode::FullAccess,
                plan_mode: true,
            },
            root,
        )
        .unwrap();
    assert_eq!(req["params"]["sandboxPolicy"]["type"], "readOnly");
    assert!(
        req["params"]["input"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Plan mode")
    );

    let (req, reply) = protocol
        .command(2, Command::Compact("t1".into()), root)
        .unwrap();
    assert_eq!(req["method"], "thread/compact/start");
    assert!(matches!(
        protocol.reply(2, reply.unwrap(), &json!({}), root),
        Some(Event::Acknowledged(2))
    ));

    let (req, reply) = protocol
        .command(
            3,
            Command::RenameSession {
                session: "t1".into(),
                title: "Renamed".into(),
            },
            root,
        )
        .unwrap();
    assert_eq!(req["method"], "thread/name/set");
    assert_eq!(req["params"]["name"], "Renamed");
    assert!(matches!(
        protocol.reply(3, reply.unwrap(), &json!({}), root),
        Some(Event::SessionTitle(s, Some(t))) if s == "t1" && t == "Renamed"
    ));

    let (req, reply) = protocol
        .command(
            4,
            Command::Review {
                session: "t1".into(),
                target: ReviewTarget::UncommittedChanges,
            },
            root,
        )
        .unwrap();
    assert_eq!(req["method"], "review/start");
    assert_eq!(req["params"]["target"]["type"], "uncommittedChanges");
    assert!(matches!(
        protocol.reply(4, reply.unwrap(), &json!({}), root),
        Some(Event::Acknowledged(4))
    ));

    let (req, _) = protocol
        .command(
            7,
            Command::Review {
                session: "t1".into(),
                target: ReviewTarget::BaseBranch("main".into()),
            },
            root,
        )
        .unwrap();
    assert_eq!(req["params"]["target"]["type"], "baseBranch");
    assert_eq!(req["params"]["target"]["branch"], "main");

    let (req, _) = protocol
        .command(
            8,
            Command::Review {
                session: "t1".into(),
                target: ReviewTarget::Custom("Focus on safety".into()),
            },
            root,
        )
        .unwrap();
    assert_eq!(req["params"]["target"]["type"], "custom");
    assert_eq!(req["params"]["target"]["instructions"], "Focus on safety");

    assert!(
        protocol
            .command(
                9,
                Command::Review {
                    session: "t1".into(),
                    target: ReviewTarget::BaseBranch("  ".into()),
                },
                root,
            )
            .is_err()
    );

    let (req, _) = protocol
        .command(5, Command::ForkSession("t1".into()), root)
        .unwrap();
    assert_eq!(req["method"], "thread/fork");

    let (req, reply) = protocol
        .command(6, Command::ArchiveSession("t1".into()), root)
        .unwrap();
    assert_eq!(req["method"], "thread/archive");
    assert!(matches!(
        protocol.reply(6, reply.unwrap(), &json!({}), root),
        Some(Event::SessionArchived(s)) if s == "t1"
    ));
    assert!(!protocol.loaded.contains("t1"));
}

#[test]
fn parses_review_mode_and_compaction_items_and_notifications() {
    let mut protocol = Protocol::default();
    let mut events = Vec::new();
    protocol.notification(
        "item/started",
        &json!({
            "threadId": "t1",
            "turnId": "turn-1",
            "item": {"id": "rev-1", "type": "enteredReviewMode", "review": "current changes"}
        }),
        &mut events,
    );
    protocol.notification(
        "item/completed",
        &json!({
            "threadId": "t1",
            "turnId": "turn-1",
            "item": {"id": "rev-2", "type": "exitedReviewMode", "review": "### Findings\nNo bugs."}
        }),
        &mut events,
    );
    protocol.notification(
        "item/completed",
        &json!({
            "threadId": "t1",
            "turnId": "turn-1",
            "item": {"id": "cmp-1", "type": "contextCompaction", "status": "completed"}
        }),
        &mut events,
    );
    protocol.notification(
        "thread/compacted",
        &json!({"threadId": "t1", "turnId": "turn-2"}),
        &mut events,
    );
    assert!(matches!(
        events.as_slice(),
        [
            Event::Item(_, entered, false),
            Event::Item(_, exited, true),
            Event::Item(_, compacted_item, true),
            Event::Item(compacted_turn, compacted_notif, true),
        ]
            if entered.kind == ItemKind::Commentary
                && entered.text == "current changes"
                && exited.kind == ItemKind::Message
                && exited.text.contains("No bugs.")
                && compacted_item.kind == ItemKind::Compaction
                && compacted_notif.kind == ItemKind::Compaction
                && compacted_turn.turn == "turn-2"
    ));
}

#[test]
fn skills_list_request_and_response_parse_nested_and_flat_entries() {
    let mut protocol = Protocol::default();
    let root = Path::new("/project");
    let (req, reply) = protocol.command(7, Command::Skills, root).unwrap();
    assert_eq!(req["method"], "skills/list");
    assert_eq!(req["params"]["cwds"][0], "/project");
    assert!(matches!(reply, Some(Reply::Skills)));

    let nested = json!({
        "data": [{
            "cwd": "/project",
            "skills": [
                {"name": "code-review", "shortDescription": "Review changes", "enabled": true},
                {"name": "disabled-skill", "description": "Skip me", "enabled": false},
                {"name": "CODE-REVIEW", "description": "Duplicate ignored"}
            ]
        }],
        "skills": [
            {"name": "$refactor", "description": "Refactor module"}
        ]
    });
    let Some(Event::Skills(7, list)) = protocol.reply(7, Reply::Skills, &nested, root) else {
        panic!("expected Skills event");
    };
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "code-review");
    assert_eq!(list[0].description, "Review changes");
    assert_eq!(list[1].name, "refactor");
    assert_eq!(list[1].description, "Refactor module");
}
