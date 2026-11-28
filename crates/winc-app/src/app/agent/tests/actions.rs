use super::*;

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
