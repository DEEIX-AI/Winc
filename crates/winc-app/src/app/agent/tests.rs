//! Agent panel state, event, worktree, and rendering tests.

use super::*;
use crate::app::snapshot::{blank_app, paint};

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
const RICH: &str = "# 项目概览\n\n中英文 **mixed** with `inline code` and [src/main.rs:12](src/main.rs#L12).\n\n> 原生 Markdown 排版\n\n1. 读取文件\n2. Review changes\n\n| Category | Verification | Notes |\n| --- | --- | --- |\n| Markdown | 通过 | Progress and references |\n| Tool output | In progress | Folded by default |\n\n```rust\nfn main() { println!(\"你好\"); }\n```";

fn test_panel(size: usize) -> (App, TurnKey) {
    let mut app = blank_app(false);
    app.toggle_agent();
    let panel = app.agent.as_mut().unwrap();
    panel.opening = Some(Opening {
        request: 1,
        send: false,
        is_new: true,
    });
    let key = TurnKey {
        session: "sample".into(),
        turn: "turn".into(),
    };
    panel.event(Event::SessionOpened(
        1,
        Session {
            id: key.session.clone(),
            cwd: PathBuf::new(),
            title: "Winc · Agent transcript".into(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    panel.connection = Connection::Ready;
    panel.error = None;
    for index in 0..size {
        panel.event(Event::Delta(
            key.clone(),
            index.to_string(),
            DeltaKind::Message,
            format!("消息 {index} · reply with `code`."),
        ));
    }
    (app, key)
}

#[test]
fn completion_notice_requires_a_running_turn_outside_the_focused_chat() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnStarted(None, turn.clone()));
    let completed = Event::TurnEnded(turn.clone(), TurnStatus::Completed);
    assert!(panel.completion_notice(&completed, true).is_none());
    assert!(
        panel
            .completion_notice(&completed, false)
            .unwrap()
            .contains(panel.session_title().unwrap())
    );
    panel.show_tab(Tab::History);
    assert!(panel.completion_notice(&completed, true).is_some());
    assert!(
        panel
            .completion_notice(&Event::TurnEnded(turn, TurnStatus::Failed), false)
            .is_none()
    );
    panel.event(completed);
    let completed = Event::TurnEnded(
        panel.current().unwrap().finished.clone().unwrap(),
        TurnStatus::Completed,
    );
    assert!(panel.completion_notice(&completed, false).is_none());
}

#[test]
fn sidebar_title_uses_the_first_message_until_the_session_is_named() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    panel.current_mut().unwrap().session.title.clear();
    let entry = |text: &str| Item {
        id: text.into(),
        kind: ItemKind::User,
        text: text.into(),
        output: String::new(),
        status: String::new(),
        files: Vec::new(),
        file_stats: Vec::new(),
    };
    panel.event(Event::Item(
        turn.clone(),
        entry("\n First question\nDetails"),
        true,
    ));
    panel.event(Event::Item(turn.clone(), entry("Follow-up"), true));
    assert_eq!(panel.session_title(), Some("First question"));
    panel.event(Event::SessionTitle(
        turn.session,
        Some("Named session".into()),
    ));
    assert_eq!(panel.session_title(), Some("Named session"));
}

#[test]
fn completed_process_reduces_its_height_without_shrinking_the_summary() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnStarted(None, turn.clone()));
    panel.event(Event::Delta(
        turn.clone(),
        "progress".into(),
        DeltaKind::Commentary,
        "Checking the files".into(),
    ));
    let chat = panel.transcript().unwrap();
    chat.layout_processes(true, true);
    assert_eq!(
        chat.cards[0].display_height(),
        PROCESS_ROW + ESTIMATED_HEIGHT
    );

    panel.event(Event::TurnEnded(turn, TurnStatus::Completed));
    let chat = panel.transcript().unwrap();
    chat.layout_processes(true, true);
    assert!(chat.process_animating);
    chat.cards[0].process_collapse = Some(super::super::animation::Clock::stopped(
        PROCESS_COLLAPSE,
        PROCESS_COLLAPSE / 2,
    ));
    chat.layout_processes(true, true);
    assert_eq!(
        chat.cards[0].display_height(),
        PROCESS_ROW + ESTIMATED_HEIGHT / 2.0
    );

    chat.cards[0].process_collapse = Some(super::super::animation::Clock::stopped(
        PROCESS_COLLAPSE,
        PROCESS_COLLAPSE,
    ));
    chat.layout_processes(true, true);
    assert_eq!(chat.cards[0].display_height(), PROCESS_ROW);
    assert!(!chat.process_animating);
}

#[test]
fn execution_process_collapses_on_completion_and_can_be_reopened() {
    let (mut app, turn) = test_panel(0);
    app.config.ui_animations = Some(false);
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnStarted(None, turn.clone()));
    panel.event(Event::Delta(
        turn.clone(),
        "progress".into(),
        DeltaKind::Commentary,
        "Checking the files".into(),
    ));
    panel.event(Event::Delta(
        turn.clone(),
        "tool".into(),
        DeltaKind::Output,
        "Tool output".into(),
    ));
    let state = |app: &mut App| {
        paint(app);
        let panel = app.agent.as_mut().unwrap();
        let toggle = panel.hits.iter().find_map(|(rect, hit)| {
            matches!(hit, Hit::ToggleProcess(_))
                .then_some((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0))
        });
        let chat = panel.transcript().unwrap();
        let summary = chat.cards[0].process_summary.unwrap();
        assert_eq!(summary.tools, 1);
        assert_eq!(chat.cards[1].display_height() > 0.0, summary.expanded);
        (summary.expanded, toggle.unwrap())
    };
    assert!(state(&mut app).0);
    app.config.agent_expand_process = Some(false);
    let (expanded, (x, y)) = state(&mut app);
    assert!(!expanded);
    assert!(app.agent_click(x, y));
    assert!(state(&mut app).0);

    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::Delta(
        turn.clone(),
        "final".into(),
        DeltaKind::Message,
        "Finished".into(),
    ));
    assert!(state(&mut app).0);
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnEnded(turn, TurnStatus::Completed));
    let (expanded, (x, y)) = state(&mut app);
    assert!(!expanded);
    let panel = app.agent.as_mut().unwrap();
    let chat = panel.transcript().unwrap();
    assert!(chat.cards[0].turn_elapsed.is_some());
    assert!(!chat.cards[2].process_hidden);
    assert!(app.agent_click(x, y));
    assert!(state(&mut app).0);
}

#[test]
fn turn_timer_ticks_until_completion_without_restarting_on_duplicate_start() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    assert!(panel.turn_elapsed().is_none());
    panel.event(Event::TurnStarted(None, turn.clone()));
    let start = Instant::now() - Duration::from_secs(7);
    panel.current_mut().unwrap().timing = Some(TurnTiming::Running(start));
    panel.event(Event::TurnStarted(Some(42), turn.clone()));
    assert!(panel.turn_elapsed().unwrap() >= Duration::from_secs(7));
    assert_eq!(
        app.agent_timer_tick(start + Duration::from_secs(7)),
        Some(start + Duration::from_millis(7033))
    );
    assert_eq!(
        app.agent_timer_tick(start + Duration::from_secs(8)),
        Some(start + Duration::from_millis(8033))
    );

    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnEnded(turn, TurnStatus::Completed));
    assert!(matches!(
        panel.current().unwrap().timing,
        Some(TurnTiming::Finished(elapsed)) if elapsed >= Duration::from_secs(7)
    ));
    let quota_refresh = app.agent.as_ref().unwrap().rate_limits_refresh;
    assert_eq!(app.agent_timer_tick(Instant::now()), quota_refresh);
    assert!(app.agent.as_ref().unwrap().timer_wake.is_none());
}

#[test]
fn thinking_stays_visible_until_the_first_message_text() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    assert!(!panel.thinking());
    panel.event(Event::TurnStarted(None, turn.clone()));
    assert!(panel.thinking());

    for text in [" ", "Hello"] {
        panel.event(Event::Delta(
            turn.clone(),
            "message".into(),
            DeltaKind::Message,
            text.into(),
        ));
        assert_eq!(panel.thinking(), text.trim().is_empty());
    }

    panel.event(Event::TurnEnded(turn, TurnStatus::Completed));
    assert!(!panel.thinking());
}

#[test]
fn agent_running_layout_keeps_stop_above_the_composer() {
    let (mut app, turn) = test_panel(0);
    app.palette = Palette::for_dark(true);
    let panel = app.agent.as_mut().unwrap();
    panel.catalog.models.push(winc_agent::Model {
        id: "gpt-6.2-sol".into(),
        name: "GPT-6.2-Sol".into(),
        efforts: vec!["low".into()],
        default_effort: Some("low".into()),
        is_default: true,
    });
    panel.event(Event::TurnStarted(None, turn.clone()));
    panel.event(Event::Tokens(turn.clone(), 311_887, 82_938, Some(475_000)));
    let (_, fraction) = panel.token_summary().unwrap();
    assert_eq!(fraction, Some(82_938.0 / 475_000.0));
    for (id, kind, message, done) in [
        ("prompt", ItemKind::User, "整理 Codex 侧边栏的布局", true),
        (
            "response",
            ItemKind::Message,
            "我会调整模型选择、工具卡片和输入框的位置。",
            true,
        ),
        (
            "command",
            ItemKind::Command,
            "cargo test -p winc-app --lib agent",
            true,
        ),
        (
            "file",
            ItemKind::FileChange,
            "crates/winc-app/src/view/agent.rs",
            false,
        ),
    ] {
        let is_file = kind == ItemKind::FileChange;
        panel.event(Event::Item(
            turn.clone(),
            Item {
                id: id.into(),
                kind,
                text: message.into(),
                output: String::new(),
                status: if done { "completed" } else { "inProgress" }.into(),
                files: is_file
                    .then(|| PathBuf::from(message))
                    .into_iter()
                    .collect(),
                file_stats: is_file
                    .then_some(Some(LineChanges {
                        added: 42,
                        removed: 18,
                    }))
                    .into_iter()
                    .collect(),
            },
            done,
        ));
    }
    panel.field.set_text("再确认一下窄侧栏的布局");
    for width in [240.0, 520.0] {
        app.agent.as_mut().unwrap().width = width;
        if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
            crate::app::snapshot::shoot(&mut app, &format!("codex-running-{width}"));
        } else {
            paint(&mut app);
        }
        let panel = app.agent.as_ref().unwrap();
        let stop = panel
            .hits
            .iter()
            .find_map(|(rect, hit)| matches!(hit, Hit::Stop).then_some(rect))
            .unwrap();
        let send = panel
            .hits
            .iter()
            .find_map(|(rect, hit)| matches!(hit, Hit::Send).then_some(rect))
            .unwrap();
        assert!(panel.viewport.bottom() <= stop.y);
        assert!(stop.bottom() < panel.field.view.area.y);
        assert!(send.y >= panel.field.view.area.bottom());
    }
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnEnded(turn, TurnStatus::Completed));
    paint(&mut app);
    let panel = app.agent.as_ref().unwrap();
    assert!(panel.turn_elapsed().is_some());
    assert!(!panel.hits.iter().any(|(_, hit)| matches!(hit, Hit::Stop)));
}

#[test]
fn return_to_bottom_uses_the_rendered_end_of_a_long_message() {
    let (mut app, key) = test_panel(0);
    app.agent.as_mut().unwrap().event(Event::Delta(
        key,
        "long".into(),
        DeltaKind::Message,
        "- A line to scroll\n".repeat(300),
    ));
    paint(&mut app);
    let panel = app.agent.as_mut().unwrap();
    let height = panel.viewport.h;
    let chat = panel.transcript().unwrap();
    let (row, offset) = chat.bottom(height);
    assert_eq!(row, 0);
    assert!(offset > 120.0);
    chat.anchor = Some((chat.first, offset));
    chat.unread = true;
    paint(&mut app);
    let chat = app.agent.as_mut().unwrap().transcript().unwrap();
    assert!(chat.anchor.is_none());
    assert!(!chat.unread);
    let has_button = |app: &App| {
        app.agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::Follow))
    };
    assert!(!has_button(&app));

    let area = app.agent.as_ref().unwrap().viewport;
    assert!(app.scroll_agent(area.x + 5.0, area.y + 5.0, -120.0));
    paint(&mut app);
    assert!(has_button(&app));
    assert!(app.scroll_agent(area.x + 5.0, area.y + 5.0, 120.0));
    paint(&mut app);
    assert!(!has_button(&app));
}

#[test]
fn virtual_transcript_keeps_anchors_at_100_1000_and_10000_cards() {
    for size in [100, 1000, 10_000] {
        let (mut app, key) = test_panel(size);
        paint(&mut app);
        let panel = app.agent.as_mut().unwrap();
        let chat = panel.transcript().unwrap();
        assert_eq!(chat.cards.len(), size);
        assert!(
            chat.cards
                .iter()
                .filter(|card| card.layout.is_some())
                .count()
                < 40
        );
        panel.scroll_viewport(-210.0);
        paint(&mut app);
        let anchor = app
            .agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .anchor
            .unwrap();
        let panel = app.agent.as_mut().unwrap();
        panel.event(Event::Delta(
            key,
            "new".into(),
            DeltaKind::Message,
            RICH.into(),
        ));
        paint(&mut app);
        let panel = app.agent.as_mut().unwrap();
        let chat = panel.transcript().unwrap();
        assert_eq!(chat.anchor, Some(anchor));
        assert!(chat.unread);
        for width in [280.0, 400.0, 600.0, 700.0] {
            app.agent.as_mut().unwrap().width = width;
            paint(&mut app);
            let panel = app.agent.as_mut().unwrap();
            assert_eq!(panel.transcript().unwrap().anchor.unwrap().0, anchor.0);
        }
        app.agent.as_mut().unwrap().transcript().unwrap().follow();
        paint(&mut app);
        let panel = app.agent.as_mut().unwrap();
        assert!(!panel.transcript().unwrap().unread);
        assert!(
            panel
                .hits
                .iter()
                .any(|(_, hit)| matches!(hit, Hit::CopyCode(_)))
        );
    }
}

#[test]
fn agent_rich_snapshot_and_selection() {
    let (mut app, key) = test_panel(0);
    app.agent.as_mut().unwrap().event(Event::Delta(
        key,
        "rich".into(),
        DeltaKind::Message,
        RICH.into(),
    ));
    for width in [280.0, 400.0, 600.0, 700.0] {
        app.agent.as_mut().unwrap().width = width;
        let panel = app.agent.as_mut().unwrap();
        panel.transcript().unwrap().anchor = Some((MAX_CARDS, 0.0));
        if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
            crate::app::snapshot::shoot(&mut app, &format!("agent-{width}"));
        } else {
            paint(&mut app);
        }
        let panel = app.agent.as_mut().unwrap();
        let text_hit = panel
            .text_hits
            .iter()
            .find(|hit| hit.point.section == 0)
            .unwrap();
        let point = text_hit.point;
        let point_next = TextPoint {
            offset: point.offset + 2,
            ..point
        };
        let card = panel.transcript().unwrap().cards.front().unwrap();
        let selection = TextSelection {
            card: MAX_CARDS,
            anchor: point,
            head: point_next,
        };
        assert_eq!(
            card.layout.as_ref().unwrap().selected_text(selection),
            "项目"
        );
    }
}

#[test]
fn agent_text_double_and_triple_click_select_word_and_paragraph() {
    let (mut app, key) = test_panel(0);
    app.agent.as_mut().unwrap().event(Event::Delta(
        key,
        "clicks".into(),
        DeltaKind::Message,
        "alpha beta gamma".into(),
    ));
    paint(&mut app);
    let (x, y) = {
        let hit = app
            .agent
            .as_ref()
            .unwrap()
            .text_hits
            .iter()
            .find(|hit| hit.point.section == 0)
            .unwrap();
        let (start, end) = hit
            .words
            .iter()
            .copied()
            .find(|&(start, end)| end - start == 4)
            .unwrap();
        let local = start.saturating_sub(hit.point.offset);
        let length = end - start;
        (
            hit.x
                + hit.advances[..local].iter().sum::<f32>()
                + hit.advances[local..local + length].iter().sum::<f32>() / 2.0,
            hit.rect.y + hit.rect.h / 2.0,
        )
    };
    let selected_text = |app: &mut App| {
        let selection = app.agent.as_ref().unwrap().selection.unwrap();
        let card = app
            .agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .cards
            .front()
            .unwrap();
        card.layout.as_ref().unwrap().selected_text(selection)
    };

    assert!(app.agent_click(x, y));
    assert!(app.agent_click(x, y));
    assert_eq!(selected_text(&mut app), "beta");

    assert!(app.agent_click(x, y));
    assert_eq!(selected_text(&mut app), "alpha beta gamma");
}

#[test]
#[ignore = "Release performance measurement"]
fn agent_transcript_release_benchmark() {
    fn rss() -> u64 {
        let output = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .unwrap_or_default()
    }
    fn cpu_seconds() -> f64 {
        let output = std::process::Command::new("ps")
            .args(["-o", "time=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .split(':')
            .fold(0.0, |elapsed, field| {
                elapsed * 60.0 + field.parse().unwrap_or(0.0)
            })
    }
    fn median_ms(mut times: Vec<std::time::Duration>) -> f64 {
        times.sort_unstable();
        times[times.len() / 2].as_secs_f64() * 1000.0
    }
    let sizes = std::env::var("WINC_AGENT_BENCH_SIZE")
        .ok()
        .and_then(|value| value.parse().ok())
        .map_or_else(|| vec![100, 1000, 10_000], |size| vec![size]);
    for size in sizes {
        let idle = rss();
        let start = std::time::Instant::now();
        let (mut app, key) = test_panel(size);
        paint(&mut app);
        let setup = start.elapsed().as_secs_f64() * 1000.0;
        let visible_rss = rss();
        let mut scroll = Vec::new();
        let mut resize = Vec::new();
        let mut stream = Vec::new();
        for i in 0..60 {
            let start = std::time::Instant::now();
            app.agent.as_mut().unwrap().scroll_viewport(-32.0);
            paint(&mut app);
            scroll.push(start.elapsed());
            let start = std::time::Instant::now();
            app.agent.as_mut().unwrap().width = [280.0, 400.0, 600.0][i % 3];
            paint(&mut app);
            resize.push(start.elapsed());
        }
        app.agent.as_mut().unwrap().transcript().unwrap().follow();
        let cpu_start = cpu_seconds();
        let stream_start = std::time::Instant::now();
        for _ in 0..60 {
            let start = std::time::Instant::now();
            app.agent.as_mut().unwrap().event(Event::Delta(
                key.clone(),
                "stream".into(),
                DeltaKind::Message,
                format!("{RICH}\n\n"),
            ));
            paint(&mut app);
            stream.push(start.elapsed());
        }
        let cpu_ms = (cpu_seconds() - cpu_start) * 1000.0;
        let stream_wall_ms = stream_start.elapsed().as_secs_f64() * 1000.0;
        let retained = app
            .agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .cards
            .len();
        println!(
            "agent size={size} retained={retained} setup_ms={setup:.3} idle_kib={idle} visible_kib={visible_rss} scroll_ms={:.3} resize_ms={:.3} stream_ms={:.3} stream_cpu_ms={cpu_ms:.3} stream_wall_ms={stream_wall_ms:.3} end_kib={}",
            median_ms(scroll),
            median_ms(resize),
            median_ms(stream),
            rss()
        );
    }
}

#[test]
fn large_stream_burst_buffers_and_drains_smoothly_preserving_copy_and_reconciliation() {
    let (mut app, turn) = test_panel(0);
    app.config.ui_animations = Some(true);
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnStarted(None, turn.clone()));
    assert!(panel.thinking());

    let burst = "这是一段一次性大批量输出的中文与 English 文本。\n".repeat(40);
    panel.ingest_event(
        Event::Delta(turn.clone(), "m1".into(), DeltaKind::Message, burst.clone()),
        true,
    );
    // Thinking indicator hides immediately even before the first tick drains text.
    assert!(!panel.thinking());
    assert!(app.agent_animating());

    // First tick releases only a small slice, not the whole burst.
    let t0 = Instant::now();
    app.advance_agent_stream(t0);
    let revealed_1 = app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .cards
        .front()
        .unwrap()
        .item
        .text
        .len();
    assert!(revealed_1 > 0 && revealed_1 < burst.len() / 5);
    assert!(app.agent_animating());

    // Copying mid-stream still yields the complete received text.
    {
        let chat = app.agent.as_mut().unwrap().transcript().unwrap();
        let card = chat.cards.front().unwrap();
        assert_eq!(chat.full_card_text(card), burst);
    }

    // Codex-style final Item completion reconciles without dumping the remaining buffer.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Item(
            turn.clone(),
            Item {
                id: "m1".into(),
                kind: ItemKind::Message,
                text: burst.clone(),
                output: String::new(),
                status: "completed".into(),
                files: Vec::new(),
                file_stats: Vec::new(),
            },
            true,
        ),
        true,
    );
    let after_item_len = app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .cards
        .front()
        .unwrap()
        .item
        .text
        .len();
    assert_eq!(after_item_len, revealed_1);

    // TurnEnded lets the final Message keep draining smoothly.
    app.agent
        .as_mut()
        .unwrap()
        .ingest_event(Event::TurnEnded(turn, TurnStatus::Completed), true);
    assert!(app.agent_animating());

    // Advance frame by frame until completely drained.
    let mut now = t0;
    let mut ticks = 0;
    while app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .has_stream_pending()
    {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
        ticks += 1;
        assert!(ticks < 1200, "stream buffer should finish in bounded time");
    }
    assert!(ticks > 5, "burst should span multiple frames, got {ticks}");
    let final_text = &app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .cards
        .front()
        .unwrap()
        .item
        .text;
    assert_eq!(final_text, &burst);
    assert!(!app.agent_animating());
}

#[test]
fn markdown_link_holds_across_deltas_and_releases_atomically_without_stalling_on_unclosed() {
    let (mut app, turn) = test_panel(0);
    app.config.ui_animations = Some(true);
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnStarted(None, turn.clone()));

    let card_text = |app: &mut App| {
        app.agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .cards
            .front()
            .map(|c| c.item.text.clone())
            .unwrap_or_default()
    };

    // 1. Prefix releases cleanly while incomplete link `[agent` is held.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn.clone(),
            "m1".into(),
            DeltaKind::Message,
            "请查看 [agent".into(),
        ),
        true,
    );
    let mut now = Instant::now();
    for _ in 0..5 {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
    }
    assert_eq!(card_text(&mut app), "请查看 ");

    // 2. Partial link target continues holding.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn.clone(),
            "m1".into(),
            DeltaKind::Message,
            ".rs](file:///C:/repo/agent".into(),
        ),
        true,
    );
    now += Duration::from_millis(16);
    app.advance_agent_stream(now);
    assert_eq!(card_text(&mut app), "请查看 ");

    // 3. Closing `)` arrives: entire `[agent.rs](file:///C:/repo/agent.rs)` releases in one tick.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn.clone(),
            "m1".into(),
            DeltaKind::Message,
            ".rs) 的改动".into(),
        ),
        true,
    );
    let mut saw_atomic_link = false;
    while app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .has_stream_pending()
    {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
        let revealed = card_text(&mut app);
        if revealed.len() > "请查看 ".len() {
            assert!(
                revealed.starts_with("请查看 [agent.rs](file:///C:/repo/agent.rs)"),
                "partial link leaked to UI: {revealed:?}"
            );
            saw_atomic_link = true;
            break;
        }
    }
    assert!(saw_atomic_link);
    while app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .has_stream_pending()
    {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
    }
    assert_eq!(
        card_text(&mut app),
        "请查看 [agent.rs](file:///C:/repo/agent.rs) 的改动"
    );

    // 4. Unclosed `[unclosed` falls back cleanly after STREAM_HOLD_IDLE_TIMEOUT.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(turn, "m1".into(), DeltaKind::Message, " [unclosed".into()),
        true,
    );
    now += Duration::from_millis(16);
    app.advance_agent_stream(now);
    assert_eq!(
        card_text(&mut app),
        "请查看 [agent.rs](file:///C:/repo/agent.rs) 的改动 "
    );

    for _ in 0..40 {
        if !app
            .agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .has_stream_pending()
        {
            break;
        }
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
    }
    assert!(
        !app.agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .has_stream_pending()
    );
    assert_eq!(
        card_text(&mut app),
        "请查看 [agent.rs](file:///C:/repo/agent.rs) 的改动 [unclosed"
    );
}

#[test]
fn multiline_markdown_structures_hold_across_deltas_before_reflowing() {
    let (mut app, turn) = test_panel(0);
    app.config.ui_animations = Some(true);
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnStarted(None, turn.clone()));

    let card_text = |app: &mut App| {
        app.agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .cards
            .front()
            .map(|card| card.item.text.clone())
            .unwrap_or_default()
    };
    let table = "| Name | Value |\n| --- | --- |\n| one | 1 |\n";
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(turn.clone(), "m1".into(), DeltaKind::Message, table.into()),
        true,
    );
    let mut now = Instant::now();
    for _ in 0..5 {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
    }
    assert_eq!(card_text(&mut app), "");

    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn.clone(),
            "m1".into(),
            DeltaKind::Message,
            "\nDone.".into(),
        ),
        true,
    );
    let mut saw_atomic_table = false;
    while app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .has_stream_pending()
    {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
        let revealed = card_text(&mut app);
        if !revealed.is_empty() {
            assert!(
                revealed.starts_with(table),
                "partial table leaked to UI: {revealed:?}"
            );
            saw_atomic_table = true;
        }
    }
    assert!(saw_atomic_table);
    assert_eq!(card_text(&mut app), format!("{table}\nDone."));

    let styled = "**first line\nsecond line**";
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn.clone(),
            "m1".into(),
            DeltaKind::Message,
            "**first line\n".into(),
        ),
        true,
    );
    now += Duration::from_millis(16);
    app.advance_agent_stream(now);
    assert!(
        !card_text(&mut app).contains("**first line"),
        "partial multiline emphasis leaked to UI"
    );
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn,
            "m1".into(),
            DeltaKind::Message,
            "second line** done.".into(),
        ),
        true,
    );
    while app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .has_stream_pending()
    {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
    }
    assert!(card_text(&mut app).contains(styled));
}

#[test]
fn smooth_follow_glides_toward_bottom_and_detaches_without_jump_on_scroll_up() {
    let (mut app, turn) = test_panel(0);
    app.config.ui_animations = Some(true);
    app.agent.as_mut().unwrap().event(Event::Delta(
        turn.clone(),
        "base".into(),
        DeltaKind::Message,
        "Seed line\n".repeat(40),
    ));
    paint(&mut app);
    let initial_pos = app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .follow_pos
        .unwrap();

    // Append a large chunk via smooth path (e.g. a completed item) so target moves down.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Item(
            turn,
            Item {
                id: "extra".into(),
                kind: ItemKind::Message,
                text: "More content line\n".repeat(30),
                output: String::new(),
                status: "completed".into(),
                files: Vec::new(),
                file_stats: Vec::new(),
            },
            true,
        ),
        true,
    );
    paint(&mut app);
    let mid_pos = {
        let chat = app.agent.as_mut().unwrap().transcript().unwrap();
        assert!(chat.anchor.is_none());
        assert!(chat.follow_animating);
        chat.follow_pos.unwrap()
    };
    assert!(app.agent_animating());
    // Should have advanced smoothly past initial_pos without snapping all the way to bottom.
    assert!(mid_pos.0 > initial_pos.0 || mid_pos.1 > initial_pos.1);
    let bottom = {
        let panel = app.agent.as_mut().unwrap();
        let h = panel.viewport.h;
        let chat = panel.transcript().unwrap();
        let (row, off) = chat.bottom(h);
        (chat.first + row, off)
    };
    assert!(mid_pos.0 < bottom.0 || (mid_pos.0 == bottom.0 && mid_pos.1 < bottom.1));

    // Scrolling up mid-glide anchors relative to the visual mid_pos instead of jumping to bottom.
    let area = app.agent.as_ref().unwrap().viewport;
    assert!(app.scroll_agent(area.x + 5.0, area.y + 5.0, -40.0));
    let chat = app.agent.as_mut().unwrap().transcript().unwrap();
    assert!(!chat.follow_animating);
    let anchor = chat.anchor.unwrap();
    assert!(anchor.0 < bottom.0 || (anchor.0 == bottom.0 && anchor.1 < bottom.1 - 40.0));
}

fn test_temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("winc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn app_in_dir(path: &Path) -> App {
    let mut app = blank_app(false);
    app.editor.open_folder(path).unwrap();
    app.relayout();
    app
}

#[test]
fn worktree_selector_hidden_without_git_and_shown_left_of_elapsed_with_git() {
    // Standalone panel has no git selector.
    let (mut standalone_app, _) = test_panel(0);
    paint(&mut standalone_app);
    assert!(
        !standalone_app
            .agent
            .as_ref()
            .unwrap()
            .has_git_worktree_control()
    );
    assert!(
        !standalone_app
            .agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::ToggleWorktrees))
    );

    // Non-git folder has no git selector.
    let non_git = test_temp_dir("agent-no-git-worktree");
    let mut plain_app = app_in_dir(&non_git);
    plain_app.toggle_agent();
    paint(&mut plain_app);
    assert!(!plain_app.agent.as_ref().unwrap().has_git_worktree_control());
    assert!(
        !plain_app
            .agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::ToggleWorktrees))
    );
    let _ = std::fs::remove_dir_all(&non_git);

    // Folder with .git shows the selector to the left of the elapsed time and stop button.
    let git_dir = test_temp_dir("agent-with-git-worktree");
    std::fs::create_dir_all(git_dir.join(".git")).unwrap();
    let mut app = app_in_dir(&git_dir);
    app.toggle_agent();
    let panel = app.agent.as_mut().unwrap();
    panel.width = 520.0;
    panel.opening = Some(Opening {
        request: 1,
        send: false,
        is_new: true,
    });
    let key = TurnKey {
        session: "s1".into(),
        turn: "t1".into(),
    };
    panel.event(Event::SessionOpened(
        1,
        Session {
            id: key.session.clone(),
            cwd: git_dir.clone(),
            title: "Git test".into(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    panel.connection = Connection::Ready;
    panel.event(Event::TurnStarted(None, key));
    paint(&mut app);

    let panel = app.agent.as_ref().unwrap();
    assert!(panel.has_git_worktree_control());
    let wt_rect = panel
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::ToggleWorktrees).then_some(*r))
        .expect("worktree toggle button should be visible for git project");
    let stop_rect = panel
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::Stop).then_some(*r))
        .expect("stop button should be visible while running");
    // Worktree selector sits on the same status row and strictly to the left of elapsed + stop.
    assert!((wt_rect.y - (stop_rect.y - 2.0)).abs() < 1.0);
    assert!(wt_rect.right() < stop_rect.x - 20.0);
    let _ = std::fs::remove_dir_all(&git_dir);
}

#[test]
fn worktree_selector_switches_between_local_and_worktree_independently_per_pane() {
    let base = test_temp_dir("agent-wt-switch");
    std::fs::create_dir_all(base.join(".git")).unwrap();
    let wt_path = base.with_file_name(format!("agent-wt-switch-feat-{}", std::process::id()));
    std::fs::create_dir_all(&wt_path).unwrap();

    let mut app = app_in_dir(&base);
    let editor_root = app.editor.root().unwrap().to_path_buf();
    app.toggle_agent();
    let panel = app.agent.as_mut().unwrap();
    panel.width = 560.0;
    panel.connection = Connection::Ready;
    panel.worktrees = vec![
        winc_editor::git::Worktree {
            path: editor_root.clone(),
            head: Some(winc_editor::git::Head::Branch("main".into())),
            oid: Some("1111111".into()),
            locked: false,
            prunable: false,
        },
        winc_editor::git::Worktree {
            path: wt_path.clone(),
            head: Some(winc_editor::git::Head::Branch("feat-ui".into())),
            oid: Some("2222222".into()),
            locked: false,
            prunable: false,
        },
    ];

    // Open worktree popup via click.
    paint(&mut app);
    let toggle = app
        .agent
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::ToggleWorktrees).then_some(*r))
        .unwrap();
    assert!(app.agent_click(toggle.x + toggle.w / 2.0, toggle.y + toggle.h / 2.0));
    assert!(app.agent.as_ref().unwrap().worktree_open);
    paint(&mut app);

    let panel = app.agent.as_ref().unwrap();
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, h)| matches!(h, Hit::SelectWorktree(None)))
    );
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, h)| matches!(h, Hit::CreateWorktree))
    );
    let wt_row = panel
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::SelectWorktree(Some(p)) if p == &wt_path).then_some(*r))
        .expect("linked worktree row should appear in popup");

    // Switch active pane to the linked worktree.
    assert!(app.agent_click(wt_row.x + wt_row.w / 2.0, wt_row.y + wt_row.h / 2.0));
    let panel = app.agent.as_ref().unwrap();
    assert!(!panel.worktree_open);
    assert_eq!(panel.selected_worktree.as_ref(), Some(&wt_path));
    assert_eq!(panel.root.as_ref(), Some(&wt_path));
    assert!(app.agent_matches_workspace(panel));
    // Editor stays on the original local folder.
    assert_eq!(app.editor.root(), Some(editor_root.as_path()));

    // Split pane starts independently on Local.
    app.toggle_agent_split();
    assert!(app.agent_split);
    let peer = app.agent_peer.as_ref().unwrap();
    assert_eq!(peer.selected_worktree, None);
    assert_eq!(peer.root.as_ref(), Some(&editor_root));
    assert_eq!(
        app.agent.as_ref().unwrap().selected_worktree.as_ref(),
        Some(&wt_path)
    );

    // Switching is blocked while a turn is active.
    let panel = app.agent.as_mut().unwrap();
    panel.opening = Some(Opening {
        request: 1,
        send: false,
        is_new: true,
    });
    let turn = TurnKey {
        session: "active".into(),
        turn: "t1".into(),
    };
    panel.event(Event::SessionOpened(
        1,
        Session {
            id: turn.session.clone(),
            cwd: wt_path.clone(),
            title: String::new(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    panel.event(Event::TurnStarted(None, turn.clone()));
    app.choose_agent_worktree(None);
    assert_eq!(
        app.agent.as_ref().unwrap().selected_worktree.as_ref(),
        Some(&wt_path)
    );

    // Once turn ends, switching back to Local works.
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnEnded(turn, TurnStatus::Completed));
    app.choose_agent_worktree(None);
    let panel = app.agent.as_ref().unwrap();
    assert_eq!(panel.selected_worktree, None);
    assert_eq!(panel.root.as_ref(), Some(&editor_root));
    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&wt_path);
}

#[test]
fn second_agent_pane_prompts_for_workspace_before_its_first_send() {
    let base = test_temp_dir("agent-wt-first-send");
    std::fs::create_dir_all(base.join(".git")).unwrap();
    let wt_path = base.with_file_name(format!("agent-wt-first-send-{}", std::process::id()));
    std::fs::create_dir_all(&wt_path).unwrap();

    let mut app = app_in_dir(&base);
    app.toggle_agent();
    let (first_provider, first_commands, _) = RecordingProvider::new();
    {
        let panel = app.agent.as_mut().unwrap();
        panel.provider = Some(Box::new(first_provider));
        panel.width = 560.0;
        panel.connection = Connection::Ready;
        panel.opening = Some(Opening {
            request: 1,
            send: false,
            is_new: true,
        });
        panel.event(Event::SessionOpened(
            1,
            Session {
                id: "first".into(),
                cwd: base.clone(),
                title: String::new(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ));
        panel.field.set_text("first pane");
    }
    app.agent_send();
    assert!(!app.agent.as_ref().unwrap().workspace_prompt_open());
    assert!(first_commands.borrow().iter().any(|(_, command)| matches!(
        command,
        Command::Send { session, text, .. } if session == "first" && text == "first pane"
    )));

    app.toggle_agent_split();
    assert!(app.agent_peer.is_some());
    let (second_provider, second_commands, _) = RecordingProvider::new();
    {
        let peer = app.agent_peer.as_mut().unwrap();
        peer.provider = Some(Box::new(second_provider));
        peer.width = 560.0;
        peer.connection = Connection::Ready;
        peer.worktrees = vec![
            winc_editor::git::Worktree {
                path: base.clone(),
                head: Some(winc_editor::git::Head::Branch("main".into())),
                oid: Some("1111111".into()),
                locked: false,
                prunable: false,
            },
            winc_editor::git::Worktree {
                path: wt_path.clone(),
                head: Some(winc_editor::git::Head::Branch("isolated".into())),
                oid: Some("2222222".into()),
                locked: false,
                prunable: false,
            },
        ];
        peer.opening = Some(Opening {
            request: 2,
            send: false,
            is_new: true,
        });
        peer.event(Event::SessionOpened(
            2,
            Session {
                id: "second".into(),
                cwd: base.clone(),
                title: String::new(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ));
        peer.field.set_text("second pane");
    }
    app.swap_agent_panes();
    app.agent_send();

    let panel = app.agent.as_ref().unwrap();
    assert!(panel.workspace_prompt_open());
    assert!(
        second_commands
            .borrow()
            .iter()
            .all(|(_, command)| !matches!(
                command,
                Command::Send { text, .. } if text == "second pane"
            ))
    );

    paint(&mut app);
    let panel = app.agent.as_ref().unwrap();
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::WorkspacePromptConfirm))
    );
    assert!(
        panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::CreateWorktree))
    );
    let worktree_row = panel
        .hits
        .iter()
        .find_map(|(rect, hit)| {
            matches!(hit, Hit::SelectWorktree(Some(path)) if path == &wt_path).then_some(*rect)
        })
        .expect("worktree row in first-send prompt");
    assert!(app.agent_click(
        worktree_row.x + worktree_row.w * 0.5,
        worktree_row.y + worktree_row.h * 0.5
    ));
    assert!(app.agent.as_ref().unwrap().workspace_prompt_open());
    assert_eq!(
        app.agent.as_ref().unwrap().selected_worktree.as_ref(),
        Some(&wt_path)
    );
    assert!(
        second_commands
            .borrow()
            .iter()
            .all(|(_, command)| !matches!(
                command,
                Command::Send { text, .. } if text == "second pane"
            ))
    );

    let (confirmed_provider, confirmed_commands, _) = RecordingProvider::new();
    {
        let panel = app.agent.as_mut().unwrap();
        panel.provider = Some(Box::new(confirmed_provider));
        panel.connection = Connection::Ready;
        panel.opening = Some(Opening {
            request: 3,
            send: false,
            is_new: true,
        });
        panel.event(Event::SessionOpened(
            3,
            Session {
                id: "second-confirmed".into(),
                cwd: wt_path.clone(),
                title: String::new(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ));
    }
    paint(&mut app);
    let confirm = app
        .agent
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find_map(|(rect, hit)| matches!(hit, Hit::WorkspacePromptConfirm).then_some(*rect))
        .expect("confirm button");
    assert!(app.agent_click(confirm.x + confirm.w * 0.5, confirm.y + confirm.h * 0.5));
    assert!(!app.agent.as_ref().unwrap().workspace_prompt_open());
    assert!(
        confirmed_commands
            .borrow()
            .iter()
            .any(|(_, command)| matches!(
                command,
                Command::Send { session, text, .. }
                    if session == "second-confirmed" && text == "second pane"
            ))
    );

    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&wt_path);
}

#[test]
fn second_agent_pane_skips_workspace_prompt_for_session_in_linked_worktree() {
    let base = test_temp_dir("agent-wt-linked-session");
    std::fs::create_dir_all(base.join(".git")).unwrap();
    let wt_path = base.with_file_name(format!("agent-wt-linked-session-{}", std::process::id()));
    std::fs::create_dir_all(&wt_path).unwrap();

    let mut app = app_in_dir(&base);
    app.toggle_agent();
    app.toggle_agent_split();
    assert!(app.agent_peer.is_some());

    let (provider, commands, _) = RecordingProvider::new();
    {
        let peer = app.agent_peer.as_mut().unwrap();
        assert!(peer.workspace_prompt_required);
        peer.provider = Some(Box::new(provider));
        peer.connection = Connection::Ready;
        peer.selected_worktree = Some(wt_path.clone());
        peer.opening = Some(Opening {
            request: 1,
            send: false,
            is_new: true,
        });
        peer.event(Event::SessionOpened(
            1,
            Session {
                id: "linked".into(),
                cwd: wt_path.clone(),
                title: String::new(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ));
        peer.field.set_text("linked worktree prompt");
    }

    app.swap_agent_panes();
    app.agent_send();

    assert!(!app.agent.as_ref().unwrap().workspace_prompt_open());
    assert!(commands.borrow().iter().any(|(_, command)| matches!(
        command,
        Command::Send { session, text, .. }
            if session == "linked" && text == "linked worktree prompt"
    )));

    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&wt_path);
}

#[test]
fn worktree_create_creates_real_git_worktree_and_switches_agent_to_it() {
    let base = test_temp_dir("agent-wt-create");
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let run_git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
    };
    let Ok(init) = run_git(&["init", "-b", "main"]) else {
        let _ = std::fs::remove_dir_all(&base);
        return;
    };
    if !init.status.success() {
        let _ = std::fs::remove_dir_all(&base);
        return;
    }
    let _ = run_git(&["config", "user.email", "test@example.com"]);
    let _ = run_git(&["config", "user.name", "Test"]);
    std::fs::write(repo.join("README.md"), "hello\n").unwrap();
    let _ = run_git(&["add", "."]);
    let commit = run_git(&["commit", "-m", "initial"]).unwrap();
    assert!(commit.status.success());

    let mut app = app_in_dir(&repo);
    app.format = crate::app::FormatState::new(winc_editor::format::Formatter::with_vars(
        std::env::vars_os().collect(),
    ));
    let editor_root = app.editor.root().unwrap().to_path_buf();
    app.toggle_agent();
    assert!(app.agent.as_ref().unwrap().has_git_worktree_control());
    assert_eq!(app.agent.as_ref().unwrap().selected_worktree, None);

    app.create_agent_worktree();
    let panel = app.agent.as_ref().unwrap();
    assert!(!panel.worktree_creating);
    let created = panel.selected_worktree.clone().unwrap_or_else(|| {
        panic!(
            "new worktree should be created and selected; flash = {:?}",
            app.status.message
        )
    });
    assert!(created.is_dir());
    assert_ne!(created, editor_root);
    assert_eq!(panel.root.as_ref(), Some(&created));
    assert_eq!(app.editor.root(), Some(editor_root.as_path()));
    assert!(panel.worktrees.len() >= 2);

    let _ = std::fs::remove_dir_all(&base);
}

type RecordedCommands = std::rc::Rc<std::cell::RefCell<Vec<(u64, Command)>>>;
type RecordedEvents = std::rc::Rc<std::cell::RefCell<Vec<Event>>>;

struct RecordingProvider {
    commands: RecordedCommands,
    events: RecordedEvents,
    next_id: u64,
}

impl RecordingProvider {
    fn new() -> (Self, RecordedCommands, RecordedEvents) {
        let commands = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        (
            Self {
                commands: std::rc::Rc::clone(&commands),
                events: std::rc::Rc::clone(&events),
                next_id: 1,
            },
            commands,
            events,
        )
    }
}

impl AgentProvider for RecordingProvider {
    fn submit(&mut self, command: Command) -> Result<u64, SubmitError> {
        let id = self.next_id;
        self.next_id += 1;
        self.commands.borrow_mut().push((id, command));
        Ok(id)
    }

    fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut *self.events.borrow_mut())
    }
}

fn click_hit(app: &mut App, predicate: impl Fn(&Hit) -> bool) {
    paint(app);
    let rect = app
        .agent
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find_map(|(rect, hit)| predicate(hit).then_some(*rect))
        .expect("expected matching Hit rect");
    assert!(app.agent_click(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "unit test creates a temporary local git repo and verifies files on disk"
)]
fn p0_revert_checkpoints_and_turn_file_actions() {
    let base = test_temp_dir("agent-p0-revert");
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let run_git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
    };
    let Ok(init) = run_git(&["init", "-b", "main"]) else {
        let _ = std::fs::remove_dir_all(&base);
        return;
    };
    if !init.status.success() {
        let _ = std::fs::remove_dir_all(&base);
        return;
    }
    let _ = run_git(&["config", "user.email", "test@example.com"]);
    let _ = run_git(&["config", "user.name", "Test"]);
    std::fs::write(repo.join("a.txt"), "v0\n").unwrap();
    let _ = run_git(&["add", "a.txt"]);
    let commit = run_git(&["commit", "-m", "initial"]).unwrap();
    assert!(commit.status.success());

    // Pre-turn uncommitted edit on disk before Turn 1 starts.
    std::fs::write(repo.join("a.txt"), "dirty\n").unwrap();

    let mut app = app_in_dir(&repo);
    app.trash = |path| std::fs::remove_file(path);
    app.toggle_agent();
    let (provider, _, events) = RecordingProvider::new();
    let panel = app.agent.as_mut().unwrap();
    panel.provider = Some(Box::new(provider));
    panel.width = 560.0;
    panel.connection = Connection::Ready;
    panel.opening = Some(Opening {
        request: 1,
        send: false,
        is_new: true,
    });
    panel.event(Event::SessionOpened(
        1,
        Session {
            id: "s1".into(),
            cwd: repo.clone(),
            title: "Revert test".into(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    let root = app.agent.as_ref().unwrap().root.clone().unwrap();

    // Turn 1: captures "dirty\n", writes "t1\n" and creates "new.txt".
    let turn1 = TurnKey {
        session: "s1".into(),
        turn: "t1".into(),
    };
    events
        .borrow_mut()
        .push(Event::TurnStarted(None, turn1.clone()));
    app.poll_agent();
    assert_eq!(
        app.agent
            .as_ref()
            .unwrap()
            .current()
            .unwrap()
            .turn_checkpoints
            .get(&turn1)
            .and_then(|cp| cp.dirty_files.get(&root.join("a.txt")))
            .cloned(),
        Some(Some(b"dirty\n".to_vec()))
    );

    std::fs::write(root.join("a.txt"), "t1\n").unwrap();
    std::fs::write(root.join("new.txt"), "created\n").unwrap();
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::Item(
        turn1.clone(),
        Item {
            id: "fc1".into(),
            kind: ItemKind::FileChange,
            text: String::new(),
            output: String::new(),
            status: "completed".into(),
            files: vec![PathBuf::from("a.txt"), PathBuf::from("new.txt")],
            file_stats: Vec::new(),
        },
        true,
    ));
    panel.event(Event::Item(
        turn1.clone(),
        Item {
            id: "m1".into(),
            kind: ItemKind::Message,
            text: "done 1".into(),
            output: String::new(),
            status: "completed".into(),
            files: Vec::new(),
            file_stats: Vec::new(),
        },
        true,
    ));
    panel.event(Event::TurnEnded(turn1.clone(), TurnStatus::Completed));

    // Turn 2: captures "t1\n" and "created\n", overwrites "a.txt" -> "t2\n".
    let turn2 = TurnKey {
        session: "s1".into(),
        turn: "t2".into(),
    };
    events
        .borrow_mut()
        .push(Event::TurnStarted(None, turn2.clone()));
    app.poll_agent();
    let cp2 = app
        .agent
        .as_ref()
        .unwrap()
        .current()
        .unwrap()
        .turn_checkpoints
        .get(&turn2)
        .unwrap();
    assert_eq!(
        cp2.dirty_files.get(&root.join("a.txt")),
        Some(&Some(b"t1\n".to_vec()))
    );
    assert_eq!(
        cp2.dirty_files.get(&root.join("new.txt")),
        Some(&Some(b"created\n".to_vec()))
    );

    std::fs::write(root.join("a.txt"), "t2\n").unwrap();
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::Item(
        turn2.clone(),
        Item {
            id: "fc2".into(),
            kind: ItemKind::FileChange,
            text: String::new(),
            output: String::new(),
            status: "completed".into(),
            files: vec![PathBuf::from("a.txt")],
            file_stats: Vec::new(),
        },
        true,
    ));
    panel.event(Event::Item(
        turn2.clone(),
        Item {
            id: "m2".into(),
            kind: ItemKind::Message,
            text: "done 2".into(),
            output: String::new(),
            status: "completed".into(),
            files: Vec::new(),
            file_stats: Vec::new(),
        },
        true,
    ));
    panel.event(Event::TurnEnded(turn2.clone(), TurnStatus::Completed));

    // Revert actions live only in the Changes tab.
    app.agent.as_mut().unwrap().show_tab(Tab::Changes);
    paint(&mut app);
    let hits = &app.agent.as_ref().unwrap().hits;
    assert!(hits.iter().any(|(_, h)| matches!(h, Hit::RevertAll)));
    assert!(
        hits.iter()
            .any(|(_, h)| matches!(h, Hit::RevertFile(p) if p == &root.join("a.txt")))
    );

    // Chat history never exposes a direct revert action.
    app.agent.as_mut().unwrap().show_tab(Tab::Chat);
    paint(&mut app);
    let hits = &app.agent.as_ref().unwrap().hits;
    assert!(
        hits.iter()
            .all(|(_, hit)| !matches!(hit, Hit::RevertAll | Hit::RevertFile(_)))
    );

    // Revert all from the Changes tab keeps a Git stash recovery point.
    app.agent.as_mut().unwrap().show_tab(Tab::Changes);
    click_hit(&mut app, |h| matches!(h, Hit::RevertAll));
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "t1\n");
    assert_eq!(
        std::fs::read_to_string(root.join("new.txt")).unwrap(),
        "created\n"
    );
    let stashes = std::process::Command::new("git")
        .args(["-C", repo.to_str().unwrap(), "stash", "list"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&stashes.stdout).contains("winc-agent-revert-"),
        "revert must leave a recoverable Git stash"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "unit test creates a temporary local git marker"
)]
fn p0_plan_mode_and_review_flows() {
    let base = test_temp_dir("agent-p0-plan-review");
    std::fs::create_dir_all(base.join(".git")).unwrap();
    let mut app = app_in_dir(&base);
    app.toggle_agent();
    let (provider, commands, _) = RecordingProvider::new();
    {
        let panel = app.agent.as_mut().unwrap();
        panel.provider = Some(Box::new(provider));
        panel.width = 560.0;
        panel.connection = Connection::Ready;
        panel.capabilities = winc_agent::Capabilities {
            plan_mode: true,
            review: true,
            ..Default::default()
        };
        panel.opening = Some(Opening {
            request: 1,
            send: false,
            is_new: true,
        });
        panel.event(Event::SessionOpened(
            1,
            Session {
                id: "s1".into(),
                cwd: base.clone(),
                title: String::new(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ));
    }
    app.git.root = app.agent.as_ref().unwrap().git_repo.clone();
    app.git.branches = vec![
        winc_editor::git::Branch {
            name: "feature".into(),
            remote: false,
            current: true,
            upstream: None,
            gone: false,
            oid: String::new(),
            time: 0,
            local: String::new(),
            ahead: 0,
            behind: 0,
        },
        winc_editor::git::Branch {
            name: "main".into(),
            remote: false,
            current: false,
            upstream: None,
            gone: false,
            oid: String::new(),
            time: 0,
            local: String::new(),
            ahead: 0,
            behind: 0,
        },
    ];

    paint(&mut app);
    assert!(
        !app.agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::StartReview(_)))
    );

    // Plan mode remains available through the slash command.
    app.agent.as_mut().unwrap().field.set_text("/plan");
    app.agent_send();
    assert!(app.agent.as_ref().unwrap().plan_mode());
    assert!(app.agent.as_ref().unwrap().default_plan_mode);

    app.agent.as_mut().unwrap().field.set_text("design api");
    app.agent_send();
    let send_req_1 = commands
        .borrow()
        .iter()
        .rev()
        .find_map(|(id, cmd)| {
            matches!(
                cmd,
                Command::Send { session, text, plan_mode: true, .. }
                    if session == "s1" && text == "design api"
            )
            .then_some(*id)
        })
        .expect("expected Send with plan_mode: true");
    let turn_s1 = TurnKey {
        session: "s1".into(),
        turn: "t1".into(),
    };
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnStarted(Some(send_req_1), turn_s1.clone()));
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnEnded(turn_s1, TurnStatus::Completed));

    // New session inherits default_plan_mode == true.
    app.agent.as_mut().unwrap().new_conversation(false);
    let new_req = commands
        .borrow()
        .iter()
        .rev()
        .find_map(|(id, cmd)| matches!(cmd, Command::NewSession).then_some(*id))
        .expect("expected NewSession");
    app.agent.as_mut().unwrap().event(Event::SessionOpened(
        new_req,
        Session {
            id: "s2".into(),
            cwd: base.clone(),
            title: String::new(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    assert!(app.agent.as_ref().unwrap().plan_mode());

    // `/plan` toggles off, `/plan <prompt>` enables plan mode and submits prompt.
    app.agent.as_mut().unwrap().field.set_text("/plan");
    app.agent_send();
    assert!(!app.agent.as_ref().unwrap().plan_mode());

    app.agent
        .as_mut()
        .unwrap()
        .field
        .set_text("/plan outline steps");
    app.agent_send();
    assert!(app.agent.as_ref().unwrap().plan_mode());
    let send_req_2 = commands
        .borrow()
        .iter()
        .rev()
        .find_map(|(id, cmd)| {
            matches!(
                cmd,
                Command::Send { session, text, plan_mode: true, .. }
                    if session == "s2" && text == "outline steps"
            )
            .then_some(*id)
        })
        .expect("expected `/plan outline steps` submission");
    let turn_s2 = TurnKey {
        session: "s2".into(),
        turn: "t2".into(),
    };
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnStarted(Some(send_req_2), turn_s2.clone()));
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnEnded(turn_s2.clone(), TurnStatus::Completed));

    // Review targets remain available through the slash command.
    app.agent
        .as_mut()
        .unwrap()
        .field
        .set_text("/review base main");
    app.agent_send();
    assert!(commands.borrow().iter().any(|(_, cmd)| matches!(
        cmd,
        Command::Review { session, target }
            if session == "s2"
                && target == &winc_agent::ReviewTarget::BaseBranch("main".into())
    )));

    app.agent
        .as_mut()
        .unwrap()
        .field
        .set_text("/review check edge cases");
    app.agent_send();
    assert!(commands.borrow().iter().any(|(_, cmd)| matches!(
        cmd,
        Command::Review { session, target }
            if session == "s2"
                && target == &winc_agent::ReviewTarget::Custom("check edge cases".into())
    )));

    app.agent.as_mut().unwrap().event(Event::Item(
        turn_s2,
        Item {
            id: "rev-2".into(),
            kind: ItemKind::Message,
            text: "Review ok".into(),
            output: String::new(),
            status: "completed".into(),
            files: Vec::new(),
            file_stats: Vec::new(),
        },
        true,
    ));
    assert!(
        app.agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .cards
            .iter()
            .any(|card| card.item.text == "Review ok")
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn p0_compact_button_slash_guard_and_card() {
    let (mut app, turn) = test_panel(0);
    let (provider, commands, _) = RecordingProvider::new();
    {
        let panel = app.agent.as_mut().unwrap();
        panel.provider = Some(Box::new(provider));
        panel.width = 560.0;
        panel.capabilities.compact = true;
        panel.connection = Connection::Ready;
        panel.event(Event::Tokens(turn.clone(), 95_000, 95_000, Some(100_000)));
    }

    paint(&mut app);
    assert!(
        app.agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(_, h)| matches!(h, Hit::Compact))
    );

    // Button submits Command::Compact once and blocks duplicate requests until acknowledged.
    click_hit(&mut app, |h| matches!(h, Hit::Compact));
    assert!(app.agent.as_ref().unwrap().compacting());
    assert!(!app.agent.as_ref().unwrap().can_compact());
    assert!(!app.agent.as_mut().unwrap().compact_session());
    let compact_reqs: Vec<u64> = commands
        .borrow()
        .iter()
        .filter_map(|(id, cmd)| matches!(cmd, Command::Compact(s) if s == "sample").then_some(*id))
        .collect();
    assert_eq!(compact_reqs.len(), 1);

    app.agent
        .as_mut()
        .unwrap()
        .event(Event::Acknowledged(compact_reqs[0]));
    assert!(!app.agent.as_ref().unwrap().compacting());
    assert!(app.agent.as_ref().unwrap().can_compact());

    // `/compact` triggers another compaction and clears the composer.
    app.agent.as_mut().unwrap().field.set_text("/compact");
    app.agent_send();
    assert_eq!(app.agent.as_ref().unwrap().field.text(), "");
    let compact_count = commands
        .borrow()
        .iter()
        .filter(|(_, cmd)| matches!(cmd, Command::Compact(s) if s == "sample"))
        .count();
    assert_eq!(compact_count, 2);

    // ItemKind::Compaction stays visible even when the preceding process collapses.
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnStarted(None, turn.clone()));
    panel.event(Event::Item(
        turn.clone(),
        Item {
            id: "cmd1".into(),
            kind: ItemKind::Command,
            text: "ls".into(),
            output: String::new(),
            status: "completed".into(),
            files: Vec::new(),
            file_stats: Vec::new(),
        },
        true,
    ));
    panel.event(Event::Item(
        turn.clone(),
        Item {
            id: "cmp1".into(),
            kind: ItemKind::Compaction,
            text: "Context compacted".into(),
            output: String::new(),
            status: "completed".into(),
            files: Vec::new(),
            file_stats: Vec::new(),
        },
        true,
    ));
    panel.event(Event::TurnEnded(turn, TurnStatus::Completed));
    paint(&mut app);

    let compaction = app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .cards
        .iter()
        .find(|card| card.item.kind == ItemKind::Compaction)
        .expect("compaction card in transcript");
    assert!(compaction.display_height() > 0.0);
}

#[test]
fn p0_history_search_focus_rename_archive_and_fork() {
    let mut app = blank_app(false);
    app.toggle_agent();
    let (provider, commands, _) = RecordingProvider::new();
    {
        let panel = app.agent.as_mut().unwrap();
        panel.provider = Some(Box::new(provider));
        panel.width = 560.0;
        panel.connection = Connection::Ready;
        panel.capabilities = winc_agent::Capabilities {
            rename: true,
            archive: true,
            fork: true,
            ..Default::default()
        };
        panel.opening = Some(Opening {
            request: 1,
            send: false,
            is_new: true,
        });
        panel.event(Event::SessionOpened(
            1,
            Session {
                id: "s1".into(),
                cwd: PathBuf::from("/project"),
                title: "Fix login".into(),
                model: None,
                effort: None,
            },
            Vec::new(),
            None,
        ));
        panel.refresh_history();
    }
    let hist_req = commands
        .borrow()
        .iter()
        .rev()
        .find_map(|(id, cmd)| matches!(cmd, Command::History(None)).then_some(*id))
        .expect("history request");
    app.agent.as_mut().unwrap().event(Event::History(
        hist_req,
        vec![
            Session {
                id: "s1".into(),
                cwd: PathBuf::from("/project"),
                title: "Fix login".into(),
                model: None,
                effort: None,
            },
            Session {
                id: "s2".into(),
                cwd: PathBuf::from("/project"),
                title: "Add dark mode".into(),
                model: None,
                effort: None,
            },
        ],
        None,
    ));

    app.agent.as_mut().unwrap().show_tab(Tab::History);
    click_hit(&mut app, |h| matches!(h, Hit::HistorySearchFocus));
    app.agent
        .as_mut()
        .unwrap()
        .active_field_mut()
        .set_text("dark");
    app.composer_changed();
    let filtered: Vec<&str> = app
        .agent
        .as_ref()
        .unwrap()
        .filtered_history()
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(filtered, vec!["s2"]);
    paint(&mut app);
    assert!(
        app.agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(_, h)| matches!(h, Hit::HistorySearchClear))
    );

    // Regression: clicking the composer clears History search focus.
    let composer = app.agent.as_ref().unwrap().field.view.area;
    assert!(app.agent_click(composer.x + composer.w * 0.5, composer.y + composer.h * 0.5));
    assert!(!app.agent.as_ref().unwrap().history_field_focused());

    click_hit(&mut app, |h| matches!(h, Hit::HistorySearchFocus));
    click_hit(&mut app, |h| matches!(h, Hit::HistorySearchClear));
    assert_eq!(app.agent.as_ref().unwrap().filtered_history().len(), 2);

    // Hovering row "s1" reveals Rename, Archive, and Fork actions; rename commits updated title.
    paint(&mut app);
    let row_s1 = app
        .agent
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::ChooseSession(id) if id == "s1").then_some(*r))
        .expect("session s1 row");
    app.pointer.cursor_inside = true;
    app.on_mouse_move(row_s1.x + row_s1.w * 0.5, row_s1.y + row_s1.h * 0.5);
    paint(&mut app);
    let hits = &app.agent.as_ref().unwrap().hits;
    assert!(
        hits.iter()
            .any(|(_, h)| matches!(h, Hit::StartRenameSession(id) if id == "s1"))
    );
    assert!(
        hits.iter()
            .any(|(_, h)| matches!(h, Hit::ArchiveSession(id) if id == "s1"))
    );
    assert!(
        hits.iter()
            .any(|(_, h)| matches!(h, Hit::ForkSession(id) if id == "s1"))
    );

    click_hit(
        &mut app,
        |h| matches!(h, Hit::StartRenameSession(id) if id == "s1"),
    );
    app.agent
        .as_mut()
        .unwrap()
        .active_field_mut()
        .set_text("Renamed login");
    assert!(app.agent.as_mut().unwrap().commit_rename_session());
    assert!(commands.borrow().iter().any(|(_, cmd)| matches!(
        cmd,
        Command::RenameSession { session, title } if session == "s1" && title == "Renamed login"
    )));
    assert_eq!(
        app.agent
            .as_ref()
            .unwrap()
            .history()
            .iter()
            .find(|s| s.id == "s1")
            .map(|s| s.title.as_str()),
        Some("Renamed login")
    );

    // Archive is blocked while active turn is running; once idle it clears selected draft/attachments.
    let busy_turn = TurnKey {
        session: "s1".into(),
        turn: "t-busy".into(),
    };
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnStarted(None, busy_turn.clone()));
    app.agent.as_mut().unwrap().archive_session("s1".into());
    assert!(
        !commands
            .borrow()
            .iter()
            .any(|(_, cmd)| matches!(cmd, Command::ArchiveSession(_)))
    );
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnEnded(busy_turn, TurnStatus::Completed));

    {
        let panel = app.agent.as_mut().unwrap();
        panel.field.set_text("unsent draft");
        panel.push_attachment(editor::Attachment::new(
            "file.rs".into(),
            1,
            1,
            "fn x() {}".into(),
            false,
            false,
        ));
        panel.archive_session("s1".into());
    }
    assert!(
        commands
            .borrow()
            .iter()
            .any(|(_, cmd)| matches!(cmd, Command::ArchiveSession(id) if id == "s1"))
    );
    let panel = app.agent.as_ref().unwrap();
    assert_eq!(panel.selected_id(), None);
    assert!(panel.field.text().is_empty());
    assert!(panel.attachments.is_empty());

    // Fork current session via `/fork`.
    app.agent.as_mut().unwrap().choose("s2".into());
    let resume_req = commands
        .borrow()
        .iter()
        .rev()
        .find_map(|(id, cmd)| matches!(cmd, Command::Resume(s) if s == "s2").then_some(*id))
        .expect("resume s2");
    app.agent.as_mut().unwrap().event(Event::SessionOpened(
        resume_req,
        Session {
            id: "s2".into(),
            cwd: PathBuf::from("/project"),
            title: "Add dark mode".into(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    app.agent.as_mut().unwrap().field.set_text("/fork");
    app.agent_send();
    assert!(
        commands
            .borrow()
            .iter()
            .any(|(_, cmd)| matches!(cmd, Command::ForkSession(id) if id == "s2"))
    );
}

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
