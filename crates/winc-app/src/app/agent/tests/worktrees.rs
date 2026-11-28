use super::*;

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

pub(crate) struct RecordingProvider {
    commands: RecordedCommands,
    events: RecordedEvents,
    next_id: u64,
}

impl RecordingProvider {
    pub(super) fn new() -> (Self, RecordedCommands, RecordedEvents) {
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
