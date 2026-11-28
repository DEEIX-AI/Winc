use super::*;

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "unit test creates temporary workspace files and drop fixtures"
)]
fn multi_attachments_live_at_and_drops() {
    let base = test_temp_dir("agent-p0-attach");
    std::fs::create_dir_all(base.join("a")).unwrap();
    std::fs::create_dir_all(base.join("b")).unwrap();
    std::fs::write(base.join("a/mod.rs"), "fn a() {}\n").unwrap();
    std::fs::write(base.join("b/mod.rs"), "fn b() {}\n").unwrap();
    std::fs::write(base.join("notes.txt"), "l1\nl2\nl3\n").unwrap();
    let png = winc_editor::paste::encode_png(1, 1, &[255, 0, 0, 255]).unwrap();
    std::fs::write(base.join("dot.png"), &png).unwrap();

    // Selection labels include `:first-last` even when first == 1; whole-file omits range.
    let sel = editor::Attachment::new("notes.txt".into(), 1, 3, "l1\nl2\nl3".into(), false, true);
    let full = editor::Attachment::new("notes.txt".into(), 1, 3, "l1\nl2\nl3".into(), false, false);
    assert_eq!(sel.label(), "notes.txt:1-3");
    assert_eq!(full.label(), "notes.txt");

    // Same-basename attachments disambiguate with parent folder.
    let dup = vec![
        std::rc::Rc::new(editor::Attachment::new(
            "a/mod.rs".into(),
            1,
            1,
            "fn a() {}".into(),
            false,
            false,
        )),
        std::rc::Rc::new(editor::Attachment::new(
            "b/mod.rs".into(),
            1,
            1,
            "fn b() {}".into(),
            false,
            false,
        )),
    ];
    assert_eq!(dup[0].label_with_disambiguation(&dup), "a/mod.rs");
    assert_eq!(dup[1].label_with_disambiguation(&dup), "b/mod.rs");

    let mut app = app_in_dir(&base);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.toggle_agent();
    let (provider, commands, _) = RecordingProvider::new();
    {
        let panel = app.agent.as_mut().unwrap();
        panel.provider = Some(Box::new(provider));
        panel.width = 560.0;
        panel.connection = Connection::Ready;
        panel.accepts_images = true;
        panel.opening = Some(Opening {
            request: 1,
            send: false,
            is_new: true,
        });
        panel.event(Event::SessionOpened(
            1,
            Session {
                id: "s1".into(),
                cwd: root.clone(),
                title: String::new(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ));

        // Limits set errors and removing an item clears the corresponding limit error.
        for i in 0..attachments::MAX_ATTACHMENTS {
            assert!(panel.push_attachment(editor::Attachment::new(
                format!("f{i}.rs"),
                1,
                1,
                "x".into(),
                false,
                false,
            )));
        }
        assert!(!panel.push_attachment(editor::Attachment::new(
            "overflow.rs".into(),
            1,
            1,
            "x".into(),
            false,
            false,
        )));
        assert!(panel.error.is_some());
        panel.remove_attachment(0);
        assert!(panel.error.is_none());
        panel.attachments.clear();

        for _ in 0..attachments::MAX_IMAGES {
            assert!(panel.push_image_bytes(png.clone()));
        }
        assert!(!panel.push_image_bytes(png));
        assert!(panel.error.is_some());
        panel.remove_image(0);
        assert!(panel.error.is_none());
        panel.images.clear();
    }

    // The active file is no longer attached automatically.
    app.open_path(&root.join("a/mod.rs"));
    paint(&mut app);
    assert!(
        !app.agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::StartReview(_)))
    );
    app.agent.as_mut().unwrap().field.set_text("explain");
    app.agent_send();
    let (req1_id, req1_text) = commands
        .borrow()
        .iter()
        .rev()
        .find_map(|(id, cmd)| match cmd {
            Command::Send { text, .. } => Some((*id, text.clone())),
            _ => None,
        })
        .expect("plain Send");
    assert_eq!(req1_text, "explain");
    let turn1 = TurnKey {
        session: "s1".into(),
        turn: "t1".into(),
    };
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnStarted(Some(req1_id), turn1.clone()));
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnEnded(turn1, TurnStatus::Completed));

    // Manual attach remains available through the existing command/shortcut.
    app.agent_attach(false);
    assert_eq!(app.agent.as_ref().unwrap().attachments.len(), 1);
    app.agent
        .as_mut()
        .unwrap()
        .field
        .set_text("explain attached");
    app.agent_send();
    let req2_text = commands
        .borrow()
        .iter()
        .rev()
        .find_map(|(_, cmd)| match cmd {
            Command::Send { text, .. } => Some(text.clone()),
            _ => None,
        })
        .expect("attached Send");
    assert!(req2_text.contains("a/mod.rs") || req2_text.contains("a\\mod.rs"));

    // Live `@` file completion on composer change.
    let panel = app.agent.as_mut().unwrap();
    panel.field.set_text("see @notes");
    let len = panel.field.text().len();
    panel.field.set_caret(len, false);
    app.composer_changed();
    assert!(
        app.agent
            .as_ref()
            .unwrap()
            .completion
            .items()
            .any(|(label, _, _)| label.ends_with("notes.txt"))
    );

    // External file drops attach text files and images inside the Agent panel only.
    paint(&mut app);
    let body = app.agent.as_ref().unwrap().rects.body;
    let (cx, cy) = (body.x + body.w * 0.5, body.y + body.h * 0.5);
    assert!(app.agent_takes_drop(cx, cy));
    assert!(!app.agent_takes_drop(1.0, 1.0));
    app.drop_file_at(&root.join("notes.txt"), cx, cy);
    app.drop_file_at(&root.join("dot.png"), cx, cy);
    let panel = app.agent.as_ref().unwrap();
    assert!(
        panel
            .attachments
            .iter()
            .any(|item| item.path().ends_with("notes.txt"))
    );
    assert_eq!(panel.images.len(), 1);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn codex_remembers_previous_session_model_across_new_resumed_and_reopened_sessions() {
    use std::cell::RefCell;
    use std::rc::Rc;

    struct MockCodex {
        commands: Rc<RefCell<Vec<Command>>>,
        events: Rc<RefCell<Vec<Event>>>,
    }
    impl AgentProvider for MockCodex {
        fn submit(&mut self, command: Command) -> Result<u64, SubmitError> {
            let mut list = self.commands.borrow_mut();
            let id = (list.len() + 2) as u64;
            list.push(command);
            Ok(id)
        }
        fn drain(&mut self) -> Vec<Event> {
            std::mem::take(&mut *self.events.borrow_mut())
        }
    }

    let codex_models = || {
        vec![
            winc_agent::Model {
                id: "gpt-5".into(),
                name: "GPT-5".into(),
                efforts: vec!["low".into(), "medium".into(), "high".into()],
                default_effort: Some("medium".into()),
                is_default: true,
            },
            winc_agent::Model {
                id: "o3".into(),
                name: "o3".into(),
                efforts: vec!["medium".into(), "high".into()],
                default_effort: Some("high".into()),
                is_default: false,
            },
        ]
    };

    let click = |app: &mut App, matches_hit: &dyn Fn(&Hit) -> bool| {
        paint(app);
        let rect = app
            .agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .find_map(|(rect, hit)| matches_hit(hit).then_some(*rect))
            .unwrap();
        assert!(app.agent_click(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    };

    let commands = Rc::new(RefCell::new(Vec::new()));
    let events = Rc::new(RefCell::new(vec![Event::Ready {
        login_required: false,
    }]));
    let mut app = blank_app(false);
    app.toggle_agent();
    app.agent.as_mut().unwrap().provider = Some(Box::new(MockCodex {
        commands: Rc::clone(&commands),
        events: Rc::clone(&events),
    }));
    app.poll_agent();

    let (new_req, model_req) = {
        let list = commands.borrow();
        let new_idx = list
            .iter()
            .position(|cmd| matches!(cmd, Command::NewSession))
            .unwrap();
        let model_idx = list
            .iter()
            .position(|cmd| matches!(cmd, Command::Models(None)))
            .unwrap();
        ((new_idx + 2) as u64, (model_idx + 2) as u64)
    };
    commands.borrow_mut().clear();

    events.borrow_mut().extend([
        Event::Models(model_req, codex_models(), None),
        Event::SessionOpened(
            new_req,
            Session {
                id: "s1".into(),
                cwd: PathBuf::from("/project"),
                title: "Session 1".into(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ),
    ]);
    app.poll_agent();
    {
        let panel = app.agent.as_ref().unwrap();
        assert_eq!(panel.model().map(|m| m.id.as_str()), Some("gpt-5"));
        assert_eq!(panel.effort(), Some("medium"));
    }

    // User chooses o3 / medium in s1.
    click(&mut app, &|h| matches!(h, Hit::Show(Tab::Models)));
    click(
        &mut app,
        &|h| matches!(h, Hit::ChooseModel(id) if id == "o3"),
    );
    click(&mut app, &|h| matches!(h, Hit::Show(Tab::Models)));
    click(
        &mut app,
        &|h| matches!(h, Hit::ChooseEffort(e) if e == "medium"),
    );
    assert_eq!(
        app.state.agent_preferences.get("codex"),
        Some(&winc_config::AgentPreferences {
            mode: None,
            model: Some("o3".into()),
            effort: Some("medium".into()),
        })
    );

    // Opening s2 inherits s1's model & effort.
    commands.borrow_mut().clear();
    click(&mut app, &|h| matches!(h, Hit::New));
    let s2_req = app.agent.as_ref().unwrap().opening.unwrap().request;
    events.borrow_mut().push(Event::SessionOpened(
        s2_req,
        Session {
            id: "s2".into(),
            cwd: PathBuf::from("/project"),
            title: "Session 2".into(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    app.poll_agent();
    {
        let panel = app.agent.as_ref().unwrap();
        assert_eq!(panel.selected_id(), Some("s2"));
        assert_eq!(panel.model().map(|m| m.id.as_str()), Some("o3"));
        assert_eq!(panel.effort(), Some("medium"));
    }

    // Changing s2 to gpt-5 / low does not mutate s1's pinned model.
    click(&mut app, &|h| matches!(h, Hit::Show(Tab::Models)));
    click(
        &mut app,
        &|h| matches!(h, Hit::ChooseModel(id) if id == "gpt-5"),
    );
    click(&mut app, &|h| matches!(h, Hit::Show(Tab::Models)));
    click(
        &mut app,
        &|h| matches!(h, Hit::ChooseEffort(e) if e == "low"),
    );
    assert_eq!(
        app.state.agent_preferences.get("codex"),
        Some(&winc_config::AgentPreferences {
            mode: None,
            model: Some("gpt-5".into()),
            effort: Some("low".into()),
        })
    );

    // Switching back to s1 preserves o3 / medium and updates remembered preference to s1.
    click(&mut app, &|h| matches!(h, Hit::Show(Tab::History)));
    click(
        &mut app,
        &|h| matches!(h, Hit::ChooseSession(id) if id == "s1"),
    );
    {
        let panel = app.agent.as_ref().unwrap();
        assert_eq!(panel.selected_id(), Some("s1"));
        assert_eq!(panel.model().map(|m| m.id.as_str()), Some("o3"));
        assert_eq!(panel.effort(), Some("medium"));
    }
    assert_eq!(
        app.state.agent_preferences.get("codex"),
        Some(&winc_config::AgentPreferences {
            mode: None,
            model: Some("o3".into()),
            effort: Some("medium".into()),
        })
    );

    // Queued send in s1 uses s1's pinned model & effort, not s2's.
    {
        let panel = app.agent.as_mut().unwrap();
        let turn = TurnKey {
            session: "s1".into(),
            turn: "t1".into(),
        };
        panel.event(Event::TurnStarted(None, turn.clone()));
        panel.field.set_text("queued in s1");
        panel.enqueue();
        panel.event(Event::TurnEnded(turn, TurnStatus::Completed));
    }
    commands.borrow_mut().clear();
    app.poll_agent();
    assert!(commands.borrow().iter().any(|cmd| matches!(
        cmd,
        Command::Send { session, text, model, effort, .. }
            if session == "s1" && text == "queued in s1"
                && model.as_deref() == Some("o3")
                && effort.as_deref() == Some("medium")
    )));

    // Opening s3 after s1 inherits s1's o3 / medium.
    click(&mut app, &|h| matches!(h, Hit::New));
    let s3_req = app.agent.as_ref().unwrap().opening.unwrap().request;
    events.borrow_mut().push(Event::SessionOpened(
        s3_req,
        Session {
            id: "s3".into(),
            cwd: PathBuf::from("/project"),
            title: String::new(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    app.poll_agent();
    {
        let panel = app.agent.as_ref().unwrap();
        assert_eq!(panel.selected_id(), Some("s3"));
        assert_eq!(panel.model().map(|m| m.id.as_str()), Some("o3"));
        assert_eq!(panel.effort(), Some("medium"));
    }

    // Resuming a historical Codex thread (even with empty turns) remembers its model & effort.
    app.agent.as_mut().unwrap().choose("hist-1".into());
    let hist_req = app.agent.as_ref().unwrap().opening.unwrap().request;
    events.borrow_mut().push(Event::SessionOpened(
        hist_req,
        Session {
            id: "hist-1".into(),
            cwd: PathBuf::from("/project"),
            title: "Historical".into(),
            model: Some("gpt-5".into()),
            effort: Some("high".into()),
        },
        Vec::new(),
        None,
    ));
    app.poll_agent();
    {
        let panel = app.agent.as_ref().unwrap();
        assert_eq!(panel.model().map(|m| m.id.as_str()), Some("gpt-5"));
        assert_eq!(panel.effort(), Some("high"));
    }
    assert_eq!(
        app.state.agent_preferences.get("codex"),
        Some(&winc_config::AgentPreferences {
            mode: None,
            model: Some("gpt-5".into()),
            effort: Some("high".into()),
        })
    );

    // Reopening Winc restores the last remembered Codex model & effort for a new session.
    let mut reopened = blank_app(false);
    reopened.state = winc_config::State::parse(&app.state.to_json());
    reopened.toggle_agent();
    let reopened_cmds = Rc::new(RefCell::new(Vec::new()));
    let reopened_events = Rc::new(RefCell::new(vec![Event::Ready {
        login_required: false,
    }]));
    reopened.agent.as_mut().unwrap().provider = Some(Box::new(MockCodex {
        commands: Rc::clone(&reopened_cmds),
        events: Rc::clone(&reopened_events),
    }));
    reopened.poll_agent();
    let (r_new, r_models) = {
        let list = reopened_cmds.borrow();
        let new_idx = list
            .iter()
            .position(|cmd| matches!(cmd, Command::NewSession))
            .unwrap();
        let model_idx = list
            .iter()
            .position(|cmd| matches!(cmd, Command::Models(None)))
            .unwrap();
        ((new_idx + 2) as u64, (model_idx + 2) as u64)
    };
    reopened_events.borrow_mut().extend([
        Event::SessionOpened(
            r_new,
            Session {
                id: "s4".into(),
                cwd: PathBuf::from("/project"),
                title: String::new(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ),
        Event::Models(r_models, codex_models(), None),
    ]);
    reopened.poll_agent();
    let panel = reopened.agent.as_ref().unwrap();
    assert_eq!(panel.model().map(|m| m.id.as_str()), Some("gpt-5"));
    assert_eq!(panel.effort(), Some("high"));
}

#[test]
fn acp_remembers_previous_session_model_from_history_switch_mid_session_and_deferred_send() {
    use std::cell::RefCell;
    use std::rc::Rc;

    struct MockAcp {
        commands: Rc<RefCell<Vec<Command>>>,
        events: Rc<RefCell<Vec<Event>>>,
    }
    impl AgentProvider for MockAcp {
        fn submit(&mut self, command: Command) -> Result<u64, SubmitError> {
            let mut list = self.commands.borrow_mut();
            let id = (list.len() + 2) as u64;
            list.push(command);
            Ok(id)
        }
        fn drain(&mut self) -> Vec<Event> {
            std::mem::take(&mut *self.events.borrow_mut())
        }
    }

    let modes = || {
        vec![
            ModeOption {
                id: "default".into(),
                name: "Default".into(),
                description: String::new(),
            },
            ModeOption {
                id: "auto".into(),
                name: "Auto".into(),
                description: String::new(),
            },
        ]
    };
    let flash_active = || {
        vec![
            winc_agent::Model {
                id: "gemini-3-flash".into(),
                name: "Gemini 3 Flash".into(),
                efforts: vec!["low".into(), "medium".into()],
                default_effort: Some("medium".into()),
                is_default: false,
            },
            winc_agent::Model {
                id: "gemini-4-neon".into(),
                name: "Gemini 4 Neon".into(),
                efforts: Vec::new(),
                default_effort: None,
                is_default: false,
            },
        ]
    };
    let neon_active = || {
        vec![
            winc_agent::Model {
                id: "gemini-3-flash".into(),
                name: "Gemini 3 Flash".into(),
                efforts: Vec::new(),
                default_effort: None,
                is_default: false,
            },
            winc_agent::Model {
                id: "gemini-4-neon".into(),
                name: "Gemini 4 Neon".into(),
                efforts: vec!["low".into(), "high".into()],
                default_effort: Some("high".into()),
                is_default: false,
            },
        ]
    };
    let click = |app: &mut App, matches_hit: &dyn Fn(&Hit) -> bool| {
        paint(app);
        let rect = app
            .agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .find_map(|(rect, hit)| matches_hit(hit).then_some(*rect))
            .unwrap();
        assert!(app.agent_click(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    };

    let mut app = blank_app(false);
    app.toggle_agent();
    app.choose_agent_backend(Backend::Antigravity);
    let commands = Rc::new(RefCell::new(Vec::new()));
    let events = Rc::new(RefCell::new(vec![Event::Ready {
        login_required: false,
    }]));
    app.agent.as_mut().unwrap().provider = Some(Box::new(MockAcp {
        commands: Rc::clone(&commands),
        events: Rc::clone(&events),
    }));
    app.poll_agent();
    let s1_req = app.agent.as_ref().unwrap().opening.unwrap().request;

    events.borrow_mut().extend([
        Event::SessionOpened(
            s1_req,
            Session {
                id: "s1".into(),
                cwd: PathBuf::from("/project"),
                title: "Session 1".into(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ),
        Event::SessionModes("s1".into(), modes(), Some("default".into())),
        Event::SessionModels {
            session: "s1".into(),
            models: flash_active(),
            current_model: Some("gemini-3-flash".into()),
            current_effort: Some("medium".into()),
        },
    ]);
    app.poll_agent();
    assert_eq!(
        app.state.agent_preferences.get("antigravity"),
        Some(&winc_config::AgentPreferences {
            mode: Some("default".into()),
            model: Some("gemini-3-flash".into()),
            effort: Some("medium".into()),
        })
    );

    // Mid-session server config_option_update (e.g. via /model) automatically updates memory.
    events.borrow_mut().extend([
        Event::SessionModes("s1".into(), modes(), Some("auto".into())),
        Event::SessionModels {
            session: "s1".into(),
            models: neon_active(),
            current_model: Some("gemini-4-neon".into()),
            current_effort: Some("high".into()),
        },
    ]);
    app.poll_agent();
    assert_eq!(
        app.state.agent_preferences.get("antigravity"),
        Some(&winc_config::AgentPreferences {
            mode: Some("auto".into()),
            model: Some("gemini-4-neon".into()),
            effort: Some("high".into()),
        })
    );

    // Resuming a historical session updates remembered preference to that session's config.
    commands.borrow_mut().clear();
    app.agent.as_mut().unwrap().choose("hist-1".into());
    let hist_req = app.agent.as_ref().unwrap().opening.unwrap().request;
    events.borrow_mut().extend([
        Event::SessionOpened(
            hist_req,
            Session {
                id: "hist-1".into(),
                cwd: PathBuf::from("/project"),
                title: "Past".into(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ),
        Event::SessionModes("hist-1".into(), modes(), Some("default".into())),
        Event::SessionModels {
            session: "hist-1".into(),
            models: flash_active(),
            current_model: Some("gemini-3-flash".into()),
            current_effort: Some("low".into()),
        },
    ]);
    app.poll_agent();
    assert!(commands.borrow().iter().all(|cmd| !matches!(
        cmd,
        Command::SetMode { .. } | Command::SetModel { .. } | Command::SetEffort { .. }
    )));
    assert_eq!(
        app.state.agent_preferences.get("antigravity"),
        Some(&winc_config::AgentPreferences {
            mode: Some("default".into()),
            model: Some("gemini-3-flash".into()),
            effort: Some("low".into()),
        })
    );

    // Switching back to loaded s1 remembers s1's config again.
    click(&mut app, &|h| matches!(h, Hit::Show(Tab::History)));
    click(
        &mut app,
        &|h| matches!(h, Hit::ChooseSession(id) if id == "s1"),
    );
    assert_eq!(
        app.state.agent_preferences.get("antigravity"),
        Some(&winc_config::AgentPreferences {
            mode: Some("auto".into()),
            model: Some("gemini-4-neon".into()),
            effort: Some("high".into()),
        })
    );

    // Reopen Winc and send a prompt before a session opens: send waits until restore finishes.
    let mut reopened = blank_app(false);
    reopened.state = winc_config::State::parse(&app.state.to_json());
    reopened.toggle_agent();
    reopened.choose_agent_backend(Backend::Antigravity);
    let reopened_cmds = Rc::new(RefCell::new(Vec::new()));
    let reopened_events = Rc::new(RefCell::new(Vec::new()));
    {
        let panel = reopened.agent.as_mut().unwrap();
        panel.provider = Some(Box::new(MockAcp {
            commands: Rc::clone(&reopened_cmds),
            events: Rc::clone(&reopened_events),
        }));
        panel.connection = Connection::Ready;
        panel.field.set_text("hello from first prompt");
    }
    reopened.agent_send();
    let s2_req = reopened.agent.as_ref().unwrap().opening.unwrap().request;

    reopened_events.borrow_mut().extend([
        Event::SessionOpened(
            s2_req,
            Session {
                id: "s2".into(),
                cwd: PathBuf::from("/project"),
                title: String::new(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ),
        Event::SessionModes("s2".into(), modes(), Some("default".into())),
        Event::SessionModels {
            session: "s2".into(),
            models: flash_active(),
            current_model: Some("gemini-3-flash".into()),
            current_effort: Some("medium".into()),
        },
    ]);
    reopened.poll_agent();
    assert!(reopened_cmds.borrow().iter().any(|cmd| matches!(
        cmd,
        Command::SetMode { session, mode } if session == "s2" && mode == "auto"
    )));
    assert!(reopened_cmds.borrow().iter().any(|cmd| matches!(
        cmd,
        Command::SetModel { session, model } if session == "s2" && model == "gemini-4-neon"
    )));
    assert!(
        !reopened_cmds
            .borrow()
            .iter()
            .any(|cmd| matches!(cmd, Command::Send { .. }))
    );
    assert!(!reopened.agent.as_ref().unwrap().can_send());

    // Mode ack arrives, still waiting on SetModel.
    reopened_events.borrow_mut().push(Event::SessionModes(
        "s2".into(),
        modes(),
        Some("auto".into()),
    ));
    reopened.poll_agent();
    assert!(
        !reopened_cmds
            .borrow()
            .iter()
            .any(|cmd| matches!(cmd, Command::Send { .. }))
    );

    // SetModel completes -> SetEffort("high") is queued before the deferred Send.
    reopened_cmds.borrow_mut().clear();
    reopened_events.borrow_mut().push(Event::SessionModels {
        session: "s2".into(),
        models: neon_active(),
        current_model: Some("gemini-4-neon".into()),
        current_effort: Some("low".into()),
    });
    reopened.poll_agent();
    let cmds = reopened_cmds.borrow();
    let effort_pos = cmds
        .iter()
        .position(|cmd| {
            matches!(
                cmd,
                Command::SetEffort { session, effort } if session == "s2" && effort == "high"
            )
        })
        .expect("SetEffort should be submitted before Send");
    let send_pos = cmds
        .iter()
        .position(|cmd| {
            matches!(
                cmd,
                Command::Send { session, text, .. }
                    if session == "s2" && text == "hello from first prompt"
            )
        })
        .expect("deferred Send should be submitted");
    assert!(effort_pos < send_pos);
}
