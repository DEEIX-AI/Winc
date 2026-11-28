use super::*;

#[test]
fn antigravity_renders_modes_models_tier_and_elicitation_dialog() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    panel.backend = Backend::Antigravity;
    panel.event(Event::AccountTier(Some("Google AI Pro".into())));
    panel.event(Event::Tokens(turn.clone(), 0, 0, Some(1_048_576)));
    panel.event(Event::SessionModes(
        turn.session.clone(),
        vec![
            ModeOption {
                id: "default".into(),
                name: "Default".into(),
                description: "Ask before edits".into(),
            },
            ModeOption {
                id: "auto".into(),
                name: "Auto".into(),
                description: "Auto approve safe actions".into(),
            },
        ],
        Some("default".into()),
    ));
    panel.event(Event::SessionModels {
        session: turn.session.clone(),
        models: vec![winc_agent::Model {
            id: "gemini-4-neon".into(),
            name: "Gemini 4 Neon".into(),
            efforts: vec!["low".into(), "high".into()],
            default_effort: Some("high".into()),
            is_default: false,
        }],
        current_model: Some("gemini-4-neon".into()),
        current_effort: Some("high".into()),
    });
    assert!(panel.has_permission_control());
    assert!(panel.has_model_control());
    assert!(panel.token_summary().is_some());

    paint(&mut app);
    let panel = app.agent.as_ref().unwrap();
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::TogglePermissions))
    );
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::Show(Tab::Models)))
    );

    // Open mode popup and pick "auto".
    let perm = panel
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::TogglePermissions).then_some(*r))
        .unwrap();
    assert!(app.agent_click(perm.x + perm.w / 2.0, perm.y + perm.h / 2.0));
    paint(&mut app);
    let auto_rect = app
        .agent
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::SetMode(id) if id == "auto").then_some(*r))
        .unwrap();
    assert!(app.agent_click(
        auto_rect.x + auto_rect.w / 2.0,
        auto_rect.y + auto_rect.h / 2.0
    ));
    assert_eq!(
        app.agent
            .as_ref()
            .unwrap()
            .current_mode()
            .map(|m| m.id.as_str()),
        Some("auto")
    );

    // Elicitation selection box renders options and custom input.
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::Elicitation(Elicitation {
            id: 7,
            session: turn.session,
            message: "The agent has a question.".into(),
            fields: vec![
                winc_agent::ElicitationField {
                    name: "q1".into(),
                    title: "Pick a color".into(),
                    description: String::new(),
                    required: true,
                    kind: ElicitationFieldKind::SingleSelect(vec![
                        winc_agent::ElicitationOption {
                            value: "1".into(),
                            label: "Red".into(),
                            description: String::new(),
                        },
                        winc_agent::ElicitationOption {
                            value: "2".into(),
                            label: "Blue".into(),
                            description: String::new(),
                        },
                    ]),
                    default_text: None,
                    default_values: Vec::new(),
                    default_bool: None,
                },
                winc_agent::ElicitationField {
                    name: "q1_other".into(),
                    title: "Other".into(),
                    description: "Custom answer".into(),
                    required: false,
                    kind: ElicitationFieldKind::Text,
                    default_text: None,
                    default_values: Vec::new(),
                    default_bool: None,
                },
            ],
        }));
    paint(&mut app);
    let opt_rect = app
        .agent
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::ElicitSelect(0, v) if v == "2").then_some(*r))
        .unwrap();
    assert!(app.agent_click(opt_rect.x + opt_rect.w / 2.0, opt_rect.y + opt_rect.h / 2.0));
    let draft = app.agent.as_ref().unwrap().elicitation().unwrap();
    assert_eq!(draft.single[0].as_deref(), Some("2"));
    assert!(draft.can_submit());
}

#[test]
fn acp_preferences_save_per_agent_and_restore_on_new_session() {
    use std::cell::RefCell;
    use std::rc::Rc;

    struct RecordingAcp {
        commands: Rc<RefCell<Vec<Command>>>,
        events: Vec<Event>,
    }
    impl AgentProvider for RecordingAcp {
        fn submit(&mut self, command: Command) -> Result<u64, SubmitError> {
            let mut list = self.commands.borrow_mut();
            let id = (list.len() + 2) as u64;
            list.push(command);
            Ok(id)
        }
        fn drain(&mut self) -> Vec<Event> {
            std::mem::take(&mut self.events)
        }
    }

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

    let modes = || {
        vec![
            ModeOption {
                id: "default".into(),
                name: "Default".into(),
                description: "Ask before edits".into(),
            },
            ModeOption {
                id: "auto".into(),
                name: "Auto".into(),
                description: "Auto approve".into(),
            },
        ]
    };
    let flash_active_models = || {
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
    let neon_active_models = || {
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

    // 1. User chooses mode, model, and effort on Antigravity.
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    panel.backend = Backend::Antigravity;
    panel.event(Event::SessionModes(
        turn.session.clone(),
        modes(),
        Some("default".into()),
    ));
    panel.event(Event::SessionModels {
        session: turn.session.clone(),
        models: flash_active_models(),
        current_model: Some("gemini-3-flash".into()),
        current_effort: Some("medium".into()),
    });

    click(&mut app, &|h| matches!(h, Hit::TogglePermissions));
    click(&mut app, &|h| matches!(h, Hit::SetMode(id) if id == "auto"));
    click(&mut app, &|h| matches!(h, Hit::Show(Tab::Models)));
    click(
        &mut app,
        &|h| matches!(h, Hit::ChooseModel(id) if id == "gemini-4-neon"),
    );
    app.agent.as_mut().unwrap().event(Event::SessionModels {
        session: turn.session.clone(),
        models: neon_active_models(),
        current_model: Some("gemini-4-neon".into()),
        current_effort: Some("high".into()),
    });
    click(&mut app, &|h| matches!(h, Hit::Show(Tab::Models)));
    click(
        &mut app,
        &|h| matches!(h, Hit::ChooseEffort(effort) if effort == "low"),
    );

    assert_eq!(
        app.state.agent_preferences.get("antigravity"),
        Some(&winc_config::AgentPreferences {
            mode: Some("auto".into()),
            model: Some("gemini-4-neon".into()),
            effort: Some("low".into()),
        })
    );

    // 2. Claude saves its own preferences independently.
    app.choose_agent_backend(Backend::Claude);
    let claude_panel = app.agent.as_mut().unwrap();
    claude_panel.connection = Connection::Ready;
    claude_panel.opening = Some(Opening {
        request: 10,
        send: false,
        is_new: true,
    });
    claude_panel.event(Event::SessionOpened(
        10,
        Session {
            id: "c1".into(),
            cwd: PathBuf::new(),
            title: String::new(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    claude_panel.event(Event::SessionModes(
        "c1".into(),
        vec![
            ModeOption {
                id: "default".into(),
                name: "Default".into(),
                description: String::new(),
            },
            ModeOption {
                id: "acceptEdits".into(),
                name: "Accept Edits".into(),
                description: String::new(),
            },
        ],
        Some("default".into()),
    ));
    claude_panel.event(Event::SessionModels {
        session: "c1".into(),
        models: vec![
            winc_agent::Model {
                id: "claude-haiku".into(),
                name: "Claude Haiku".into(),
                efforts: Vec::new(),
                default_effort: None,
                is_default: false,
            },
            winc_agent::Model {
                id: "claude-sonnet-4".into(),
                name: "Claude Sonnet 4".into(),
                efforts: Vec::new(),
                default_effort: None,
                is_default: false,
            },
        ],
        current_model: Some("claude-haiku".into()),
        current_effort: None,
    });
    click(&mut app, &|h| matches!(h, Hit::TogglePermissions));
    click(
        &mut app,
        &|h| matches!(h, Hit::SetMode(id) if id == "acceptEdits"),
    );
    click(&mut app, &|h| matches!(h, Hit::Show(Tab::Models)));
    click(
        &mut app,
        &|h| matches!(h, Hit::ChooseModel(id) if id == "claude-sonnet-4"),
    );

    assert_eq!(
        app.state.agent_preferences.get("claude"),
        Some(&winc_config::AgentPreferences {
            mode: Some("acceptEdits".into()),
            model: Some("claude-sonnet-4".into()),
            effort: None,
        })
    );
    assert_eq!(
        app.state
            .agent_preferences
            .get("antigravity")
            .and_then(|p| p.mode.as_deref()),
        Some("auto")
    );

    // 3. Reopen Winc from persisted state.json and create a new Antigravity session.
    let mut reopened = blank_app(false);
    reopened.state = winc_config::State::parse(&app.state.to_json());
    reopened.toggle_agent();
    reopened.choose_agent_backend(Backend::Antigravity);
    let ag_commands = Rc::new(RefCell::new(Vec::new()));
    let panel = reopened.agent.as_mut().unwrap();
    panel.provider = Some(Box::new(RecordingAcp {
        commands: Rc::clone(&ag_commands),
        events: vec![Event::Ready {
            login_required: false,
        }],
    }));
    reopened.poll_agent();
    assert!(matches!(ag_commands.borrow()[0], Command::NewSession));
    ag_commands.borrow_mut().clear();

    let panel = reopened.agent.as_mut().unwrap();
    panel.event(Event::SessionOpened(
        2,
        Session {
            id: "s2".into(),
            cwd: PathBuf::from("/project"),
            title: String::new(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    panel.event(Event::SessionModes(
        "s2".into(),
        modes(),
        Some("default".into()),
    ));
    panel.event(Event::SessionModels {
        session: "s2".into(),
        models: flash_active_models(),
        current_model: Some("gemini-3-flash".into()),
        current_effort: Some("medium".into()),
    });

    // Mode and model are restored right away; effort waits for SetModel to complete.
    assert!(ag_commands.borrow().iter().any(|cmd| matches!(
        cmd,
        Command::SetMode { session, mode } if session == "s2" && mode == "auto"
    )));
    assert!(ag_commands.borrow().iter().any(|cmd| matches!(
        cmd,
        Command::SetModel { session, model } if session == "s2" && model == "gemini-4-neon"
    )));
    assert!(
        !ag_commands
            .borrow()
            .iter()
            .any(|cmd| matches!(cmd, Command::SetEffort { .. }))
    );

    // An intermediate SetMode response with the old model must not trigger SetEffort early
    // or flicker the selected model away from gemini-4-neon.
    ag_commands.borrow_mut().clear();
    panel.event(Event::SessionModes(
        "s2".into(),
        modes(),
        Some("auto".into()),
    ));
    panel.event(Event::SessionModels {
        session: "s2".into(),
        models: flash_active_models(),
        current_model: Some("gemini-3-flash".into()),
        current_effort: Some("medium".into()),
    });
    assert!(ag_commands.borrow().is_empty());
    assert_eq!(panel.model().map(|m| m.id.as_str()), Some("gemini-4-neon"));

    // Once SetModel finishes and reports gemini-4-neon's efforts, SetEffort("low") is sent.
    panel.event(Event::SessionModels {
        session: "s2".into(),
        models: neon_active_models(),
        current_model: Some("gemini-4-neon".into()),
        current_effort: Some("high".into()),
    });
    assert!(ag_commands.borrow().iter().any(|cmd| matches!(
        cmd,
        Command::SetEffort { session, effort } if session == "s2" && effort == "low"
    )));
    assert_eq!(panel.current_mode().map(|m| m.id.as_str()), Some("auto"));
    assert_eq!(panel.model().map(|m| m.id.as_str()), Some("gemini-4-neon"));
    assert_eq!(panel.effort(), Some("low"));

    // 4. Resuming a historical session preserves its own settings without applying saved defaults.
    ag_commands.borrow_mut().clear();
    panel.choose("past-1".into());
    let resume_req = panel.opening.unwrap().request;
    panel.event(Event::SessionOpened(
        resume_req,
        Session {
            id: "past-1".into(),
            cwd: PathBuf::from("/project"),
            title: "Past".into(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    ag_commands.borrow_mut().clear();
    panel.event(Event::SessionModes(
        "past-1".into(),
        modes(),
        Some("default".into()),
    ));
    panel.event(Event::SessionModels {
        session: "past-1".into(),
        models: flash_active_models(),
        current_model: Some("gemini-3-flash".into()),
        current_effort: Some("medium".into()),
    });
    assert!(ag_commands.borrow().is_empty());
    assert_eq!(panel.current_mode().map(|m| m.id.as_str()), Some("default"));
    assert_eq!(panel.model().map(|m| m.id.as_str()), Some("gemini-3-flash"));

    // 5. Switching to Claude in the reopened app restores Claude's own saved preferences.
    reopened.choose_agent_backend(Backend::Claude);
    let claude_commands = Rc::new(RefCell::new(Vec::new()));
    let panel = reopened.agent.as_mut().unwrap();
    panel.provider = Some(Box::new(RecordingAcp {
        commands: Rc::clone(&claude_commands),
        events: vec![Event::Ready {
            login_required: false,
        }],
    }));
    reopened.poll_agent();
    let new_req = reopened.agent.as_ref().unwrap().opening.unwrap().request;
    claude_commands.borrow_mut().clear();
    let panel = reopened.agent.as_mut().unwrap();
    panel.event(Event::SessionOpened(
        new_req,
        Session {
            id: "c2".into(),
            cwd: PathBuf::from("/project"),
            title: String::new(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    panel.event(Event::SessionModes(
        "c2".into(),
        vec![
            ModeOption {
                id: "default".into(),
                name: "Default".into(),
                description: String::new(),
            },
            ModeOption {
                id: "acceptEdits".into(),
                name: "Accept Edits".into(),
                description: String::new(),
            },
        ],
        Some("default".into()),
    ));
    panel.event(Event::SessionModels {
        session: "c2".into(),
        models: vec![
            winc_agent::Model {
                id: "claude-haiku".into(),
                name: "Claude Haiku".into(),
                efforts: Vec::new(),
                default_effort: None,
                is_default: false,
            },
            winc_agent::Model {
                id: "claude-sonnet-4".into(),
                name: "Claude Sonnet 4".into(),
                efforts: Vec::new(),
                default_effort: None,
                is_default: false,
            },
        ],
        current_model: Some("claude-haiku".into()),
        current_effort: None,
    });
    assert!(claude_commands.borrow().iter().any(|cmd| matches!(
        cmd,
        Command::SetMode { session, mode } if session == "c2" && mode == "acceptEdits"
    )));
    assert!(claude_commands.borrow().iter().any(|cmd| matches!(
        cmd,
        Command::SetModel { session, model } if session == "c2" && model == "claude-sonnet-4"
    )));
}

#[test]
fn antigravity_discovers_and_opens_historical_sessions() {
    struct MockAcp {
        commands: Vec<Command>,
        events: Vec<Event>,
    }
    impl AgentProvider for MockAcp {
        fn submit(&mut self, command: Command) -> Result<u64, SubmitError> {
            let id = (self.commands.len() + 2) as u64;
            self.commands.push(command);
            Ok(id)
        }
        fn drain(&mut self) -> Vec<Event> {
            std::mem::take(&mut self.events)
        }
    }

    let mut app = blank_app(false);
    app.toggle_agent();
    let panel = app.agent.as_mut().unwrap();
    panel.backend = Backend::Antigravity;
    panel.provider = Some(Box::new(MockAcp {
        commands: Vec::new(),
        events: vec![Event::Ready {
            login_required: false,
        }],
    }));
    app.poll_agent();

    // Ready triggers NewSession (id=2) and History(None) (id=3) for Antigravity too.
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::SessionOpened(
        2,
        Session {
            id: "fresh".into(),
            cwd: PathBuf::from("/project"),
            title: String::new(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    panel.event(Event::History(
        3,
        vec![Session {
            id: "past-1".into(),
            cwd: PathBuf::from("/project"),
            title: "Saved Antigravity Chat".into(),
            model: None,
            effort: None,
        }],
        None,
    ));
    assert_eq!(panel.history().len(), 2);
    assert_eq!(panel.history()[1].id, "past-1");

    // Clicking the historical session in the History tab loads and displays its transcript.
    panel.show_tab(Tab::History);
    paint(&mut app);
    let row = app
        .agent
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::ChooseSession(id) if id == "past-1").then_some(*r))
        .unwrap();
    assert!(app.agent_click(row.x + row.w / 2.0, row.y + row.h / 2.0));

    let turn = TurnKey {
        session: "past-1".into(),
        turn: "history-1".into(),
    };
    app.agent.as_mut().unwrap().event(Event::SessionOpened(
        5,
        Session {
            id: "past-1".into(),
            cwd: PathBuf::from("/project"),
            title: String::new(),
            model: None,
            effort: None,
        },
        vec![winc_agent::Turn {
            key: turn,
            status: TurnStatus::Completed,
            items: vec![
                Item {
                    id: "u1".into(),
                    kind: ItemKind::User,
                    text: "Previous prompt".into(),
                    output: String::new(),
                    status: String::new(),
                    files: Vec::new(),
                    file_stats: Vec::new(),
                },
                Item {
                    id: "a1".into(),
                    kind: ItemKind::Message,
                    text: "Previous answer".into(),
                    output: String::new(),
                    status: String::new(),
                    files: Vec::new(),
                    file_stats: Vec::new(),
                },
            ],
        }],
        None,
    ));
    let panel = app.agent.as_mut().unwrap();
    assert_eq!(panel.selected_id(), Some("past-1"));
    assert_eq!(panel.session_title(), Some("Saved Antigravity Chat"));
    assert_eq!(panel.transcript().unwrap().cards.len(), 2);
    paint(&mut app);
    assert!(
        !app.agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::CopyMessage(_)))
    );
}

#[test]
fn user_message_bubble_has_symmetric_vertical_padding() {
    let (mut app, turn) = test_panel(0);
    app.agent.as_mut().unwrap().event(Event::Item(
        turn,
        Item {
            id: "u1".into(),
            kind: ItemKind::User,
            text: "Hello".into(),
            output: String::new(),
            status: String::new(),
            files: Vec::new(),
            file_stats: Vec::new(),
        },
        true,
    ));
    paint(&mut app);
    let card = app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .cards
        .front()
        .unwrap();
    // 1 line (20) + top/bottom pad (2*8=16) + footer (16 + 2*4=24) + card gap (8) = 68.
    assert_eq!(card.height, 68.0);
}

#[test]
fn backend_picker_preserves_drafts_and_rejects_switching_during_a_turn() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    panel.field.set_text("codex draft");
    panel.show_tab(Tab::Backends);
    paint(&mut app);
    let panel = app.agent.as_mut().unwrap();
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::ChooseBackend(Backend::Claude)))
    );
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::ChooseBackend(Backend::Antigravity)))
    );
    panel.event(Event::TurnStarted(None, turn.clone()));
    app.choose_agent_backend(Backend::Claude);
    let panel = app.agent.as_mut().unwrap();
    assert_eq!(panel.backend, Backend::Codex);
    panel.event(Event::TurnEnded(turn, TurnStatus::Completed));

    app.choose_agent_backend(Backend::Claude);
    let panel = app.agent.as_mut().unwrap();
    assert_eq!(panel.backend, Backend::Claude);
    assert_eq!(panel.field.text(), "");
    panel.field.set_text("claude draft");
    app.choose_agent_backend(Backend::Codex);
    assert_eq!(app.agent.as_ref().unwrap().field.text(), "codex draft");
    app.choose_agent_backend(Backend::Claude);
    assert_eq!(app.agent.as_ref().unwrap().field.text(), "claude draft");
    app.choose_agent_backend(Backend::Antigravity);
    let panel = app.agent.as_mut().unwrap();
    assert_eq!(panel.backend, Backend::Antigravity);
    assert!(!panel.supports_steer());
    panel.field.set_text("antigravity draft");
    app.choose_agent_backend(Backend::Codex);
    assert_eq!(app.agent.as_ref().unwrap().field.text(), "codex draft");
    app.choose_agent_backend(Backend::Antigravity);
    assert_eq!(
        app.agent.as_ref().unwrap().field.text(),
        "antigravity draft"
    );
}

#[test]
fn backend_picker_switches_while_the_focused_split_pane_initializes_a_session() {
    let (mut app, _) = test_panel(0);
    app.toggle_agent_split();
    assert!(app.agent_split);

    let panel = app.agent.as_mut().unwrap();
    panel.show_tab(Tab::Backends);
    panel.opening = Some(Opening {
        request: 42,
        send: false,
        is_new: true,
    });
    assert!(!panel.backend_switch_blocked());

    paint(&mut app);
    assert!(
        app.agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::ChooseBackend(Backend::Antigravity)))
    );

    app.choose_agent_backend(Backend::Antigravity);
    let panel = app.agent.as_ref().unwrap();
    assert_eq!(panel.backend, Backend::Antigravity);
    assert_eq!(
        panel
            .parked_backends
            .get(&Backend::Codex)
            .and_then(|parked| parked.opening)
            .map(|opening| opening.request),
        Some(42)
    );

    app.choose_agent_backend(Backend::Codex);
    let panel = app.agent.as_ref().unwrap();
    assert_eq!(panel.backend, Backend::Codex);
    assert_eq!(panel.opening.map(|opening| opening.request), Some(42));
}

#[test]
fn split_panes_preserve_independent_drafts_and_focus() {
    let (mut app, _) = test_panel(0);
    app.agent.as_mut().unwrap().field.set_text("left draft");
    let mut peer = Box::new(Panel::new());
    peer.field.set_text("right draft");
    app.agent_peer = Some(peer);
    app.agent_split = true;
    paint(&mut app);
    let body = app.agent_rects().body;
    let left_field = app.agent.as_ref().unwrap().field.view.area;
    let right_field = app.agent_peer.as_ref().unwrap().field.view.area;
    assert!(left_field.right() < right_field.x);
    app.focus_agent_pane_at(body.right() - 10.0, body.y + 50.0);
    assert!(app.agent_focus_right);
    assert_eq!(app.agent.as_ref().unwrap().field.text(), "right draft");
    app.focus_agent_pane_at(body.x + 10.0, body.y + 50.0);
    assert!(!app.agent_focus_right);
    assert_eq!(app.agent.as_ref().unwrap().field.text(), "left draft");
    assert_eq!(app.agent_peer.as_ref().unwrap().field.text(), "right draft");
}

#[test]
fn merging_split_preserves_focused_pane_width_and_exits_maximized() {
    for maximized in [false, true] {
        for focus_right in [false, true] {
            let (mut app, _) = test_panel(0);
            app.agent.as_mut().unwrap().field.set_text("left draft");
            app.agent.as_mut().unwrap().maximized = maximized;
            let mut peer = Box::new(Panel::new());
            peer.field.set_text("right draft");
            app.agent_peer = Some(peer);
            app.agent_split = true;
            app.relayout();
            paint(&mut app);
            let body = app.agent_rects().body;
            let pane_width = ((body.w - 1.0) * 0.5).round();
            if focus_right {
                app.focus_agent_pane_at(body.right() - 10.0, body.y + 50.0);
            }
            app.toggle_agent_split();
            assert!(!app.agent_split);
            let panel = app.agent.as_ref().unwrap();
            assert!(!panel.maximized);
            assert_eq!(panel.rects.body.w, pane_width);
            assert_eq!(panel.width, pane_width);
            assert_eq!(
                panel.field.text(),
                if focus_right {
                    "right draft"
                } else {
                    "left draft"
                }
            );
            assert!(app.agent_peer.is_some());
        }
    }
}

#[test]
fn queued_acknowledgement_preserves_the_current_draft() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    panel.field.set_text("same text");
    panel.current_mut().unwrap().send_request = Some(Submission {
        queued: true,
        id: 999,
        steer: false,
        text: "same text".into(),
        attachments: Vec::new(),
        images: Vec::new(),
    });
    panel.acknowledge_submission(&turn.session, 999, false);
    assert_eq!(panel.field.text(), "same text");
    assert!(panel.current().unwrap().send_request.is_none());
}

#[test]
fn composer_permission_menu_selects_a_mode() {
    let (mut app, _) = test_panel(0);
    let click = |app: &mut App, matches_hit: fn(&Hit) -> bool| {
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
    click(&mut app, |hit| matches!(hit, Hit::TogglePermissions));
    click(&mut app, |hit| {
        matches!(hit, Hit::SetPermissions(PermissionMode::AutoReview))
    });
    let panel = app.agent.as_ref().unwrap();
    assert_eq!(panel.permissions, PermissionMode::AutoReview);
    assert!(!panel.permissions_open);
    let mut reopened = blank_app(false);
    reopened.state = winc_config::State::parse(&app.state.to_json());
    reopened.toggle_agent();
    assert_eq!(
        reopened.agent.as_ref().unwrap().permissions,
        PermissionMode::AutoReview
    );
}

#[test]
fn pasted_image_appears_in_the_composer_and_can_be_removed() {
    let (mut app, _) = test_panel(0);
    app.focus = Focus::Agent;
    app.clipboard.copied_image = winc_editor::paste::encode_png(1, 1, &[255, 0, 0, 255]);
    app.paste();
    paint(&mut app);
    let panel = app.agent.as_ref().unwrap();
    assert_eq!(panel.images.len(), 1);
    let remove = panel
        .hits
        .iter()
        .find_map(|(rect, hit)| matches!(hit, Hit::RemoveImage(0)).then_some(*rect))
        .unwrap();
    assert!(app.agent_click(remove.x + remove.w / 2.0, remove.y + remove.h / 2.0));
    assert!(app.agent.as_ref().unwrap().images.is_empty());
}

#[test]
fn renders_streamed_code_and_exposes_approval_actions() {
    let mut app = blank_app(false);
    app.toggle_agent();
    let panel = app.agent.as_mut().unwrap();
    panel.opening = Some(Opening {
        request: 4,
        send: false,
        is_new: true,
    });
    panel.event(Event::SessionOpened(
        4,
        Session {
            id: "chat".into(),
            cwd: PathBuf::new(),
            title: "Sample".into(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    let turn = TurnKey {
        session: "chat".into(),
        turn: "turn".into(),
    };
    panel.event(Event::TurnStarted(None, turn.clone()));
    panel.event(Event::Delta(
        turn.clone(),
        "m".into(),
        DeltaKind::Message,
        concat!(
            "### Heading\n\n",
            "\u{60}\u{60}\u{60}rust\nfn main() {}\n\u{60}\u{60}\u{60}"
        )
        .into(),
    ));
    paint(&mut app);
    let panel = app.agent.as_ref().unwrap();
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::CopyMessage(_)))
    );
    app.pointer.cursor_inside = true;
    app.pointer.mouse = (panel.viewport.x + 10.0, panel.viewport.y + 10.0);
    paint(&mut app);
    let panel = app.agent.as_mut().unwrap();
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::CopyMessage(MAX_CARDS)))
    );
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::CopyCode(_)))
    );
    panel.event(Event::Approval(Approval {
        id: 55,
        turn: turn.clone(),
        item: "command".into(),
        kind: winc_agent::ApprovalKind::Command,
        details: "echo hello".into(),
        reviewable: true,
        decisions: vec![ApprovalDecision::Accept, ApprovalDecision::Decline],
    }));
    paint(&mut app);
    let panel = app.agent.as_ref().unwrap();
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::Decide(55, ApprovalDecision::Accept)))
    );
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::Decide(55, ApprovalDecision::Decline)))
    );
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::ApprovalResolved(55));
    panel.event(Event::Delta(
        turn,
        "long".into(),
        DeltaKind::Message,
        "- A line to scroll\n".repeat(300),
    ));
    paint(&mut app);
    let panel = app.agent.as_ref().unwrap();
    let area = panel.viewport;
    assert!(app.scroll_agent(area.x + 5.0, area.y + 5.0, -120.0));
    assert!(
        app.agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .anchor
            .is_some()
    );
}
pub(crate) const RICH: &str = "# 项目概览\n\n中英文 **mixed** with `inline code` and [src/main.rs:12](src/main.rs#L12).\n\n> 原生 Markdown 排版\n\n1. 读取文件\n2. Review changes\n\n| Category | Verification | Notes |\n| --- | --- | --- |\n| Markdown | 通过 | Progress and references |\n| Tool output | In progress | Folded by default |\n\n```rust\nfn main() { println!(\"你好\"); }\n```";
