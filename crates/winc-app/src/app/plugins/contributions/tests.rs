//! 检查跨平台的工具、命令和快捷键选择，以及命令条件的冲突判定。

use super::*;

fn manifest(id: &str, entries: &str) -> InstalledPlugin {
    let text = r#"{"id":"ID","name":"ID","version":"1.0.0","winc":">=0.2.0",
        "permissions":["process"],"contributes":ENTRIES}"#
        .replace("ID", id)
        .replace("ENTRIES", entries);
    InstalledPlugin {
        folder: PathBuf::new(),
        raw_manifest: None,
        locales: Arc::default(),
        manifest: Plugin::parse(&text, winc_version::VERSION),
        assets: Arc::default(),
        development: false,
        overridden: false,
        duplicate: None,
        docs: Default::default(),
        reads: Arc::default(),
    }
}

#[test]
fn platform_disjoint_entries_coexist_and_only_overlapping_entries_conflict() {
    let alpha = manifest(
        "alpha",
        r#"{
            "languageServers":[
                {"language":"rust","command":"rust-mac","platforms":["macos"]},
                {"language":"rust","command":"rust-linux","platforms":["linux"]},
                {"language":"rust","command":"rust-win","platforms":["windows"]}
            ],
            "formatters":[{"language":"rust","command":"format-mac","platforms":["macos"]}],
            "fixers":[{"language":"rust","command":"fix-linux","platforms":["linux"]}],
            "commands":[
                {"id":"open","title":"Open Linux","command":"open-linux","in":"terminal","platforms":["linux"]},
                {"id":"open","title":"Open Windows","command":"open-win","in":"terminal","platforms":["windows"]},
                {"id":"open","title":"Overlap","command":"overlap","in":"terminal","platforms":["windows"]}
            ],
            "keybindings":[
                {"key":"ctrl+alt+j","command":"alpha.open","platforms":["linux"]},
                {"key":"ctrl+alt+j","command":"alpha.open","platforms":["windows"]},
                {"key":"ctrl+alt+j","command":"alpha.open","platforms":["windows"]}
            ]
        }"#,
    );
    let beta = manifest(
        "beta",
        r#"{"formatters":[
            {"language":"rust","command":"format-win","platforms":["windows"]},
            {"language":"rust","command":"overlap","platforms":["macos"]}
        ]}"#,
    );
    let plugins = Plugins {
        catalog: Some(Arc::new(PluginCatalog {
            folder: PathBuf::new(),
            locale: crate::current_locale(),
            plugins: vec![alpha, beta],
            problem: None,
        })),
        on: vec![PluginStatus::On, PluginStatus::On],
        ..Plugins::default()
    };
    let mut state = State::default();
    for id in ["alpha", "beta"] {
        state.approve_plugin(id, "1.0.0", &[Permission::Process]);
    }
    let (active, notes, _) = Contributions::collect(
        &plugins,
        &Config::default(),
        &state,
        Some(Platform::Windows),
    );
    let format = |platform| active.tool(Task::Format, "rust", Some(platform));
    assert_eq!(
        format(Platform::Macos).map(|(cmd, _)| cmd.as_str()),
        Some("format-mac")
    );
    assert_eq!(
        format(Platform::Windows).map(|(cmd, _)| cmd.as_str()),
        Some("format-win")
    );
    assert!(format(Platform::Linux).is_none());
    for (platform, server) in [
        (Platform::Macos, "rust-mac"),
        (Platform::Linux, "rust-linux"),
        (Platform::Windows, "rust-win"),
    ] {
        let (commands, _) = tool_on(&active.lsp, "rust", Some(platform)).unwrap();
        assert_eq!(commands, &[server]);
    }
    assert!(
        active
            .tool(Task::Fix, "rust", Some(Platform::Windows))
            .is_none()
    );
    assert!(
        active
            .tool(Task::Fix, "rust", Some(Platform::Linux))
            .is_some()
    );
    let indices = &active.command_ids["alpha.open"];
    assert_eq!(indices.len(), 2);
    for (index, platform) in indices.iter().zip([Platform::Linux, Platform::Windows]) {
        assert!(active.commands[*index].platforms.contains(platform));
    }
    let (stroke, second) = crate::keymap::parse_spec("ctrl+alt+j").unwrap();
    assert_eq!(
        active.shortcuts.has_key(stroke, second),
        Platform::LOCAL != Platform::Macos
    );
    assert_eq!(
        notes[0],
        [
            repeated("commands", "alpha.open"),
            conflict("keybindings", "ctrl+alt+j")
        ]
    );
    assert_eq!(notes[1], [conflict("formatters", "rust")]);
}

#[test]
fn same_id_commands_with_mutually_exclusive_conditions_coexist() {
    let alpha = manifest(
        "alpha",
        r#"{
            "settings":[
                {"key":"cCompiler","title":"C compiler","type":"choice",
                 "options":["cc","gcc","clang"],"default":"cc"},
                {"key":"cxxCompiler","title":"C++ compiler","type":"choice",
                 "options":["c++","g++","clang++"],"default":"c++"}
            ],
            "commands":[
                {"id":"compile-file","title":"Compile File","command":"cc","in":"background",
                 "when":{"extensions":["c"],"settings":{"cCompiler":"cc"}}},
                {"id":"compile-file","title":"Compile File","command":"gcc","in":"background",
                 "when":{"extensions":["c"],"settings":{"cCompiler":"gcc"}}},
                {"id":"compile-file","title":"Compile File","command":"clang","in":"background",
                 "when":{"extensions":["c"],"settings":{"cCompiler":"clang"}}},
                {"id":"compile-file","title":"Compile File","command":"c++","in":"background",
                 "when":{"extensions":["cpp","cc","cxx","c++"],"settings":{"cxxCompiler":"c++"}}},
                {"id":"compile-file","title":"Compile File","command":"g++","in":"background",
                 "when":{"extensions":["cpp","cc","cxx","c++"],"settings":{"cxxCompiler":"g++"}}},
                {"id":"compile-file","title":"Compile File","command":"clang++","in":"background",
                 "when":{"extensions":["cpp","cc","cxx","c++"],"settings":{"cxxCompiler":"clang++"}}},
                {"id":"overlap","title":"Overlap","command":"gcc","in":"background",
                 "when":{"extensions":["C"],"settings":{"cCompiler":["gcc","cc"]}}},
                {"id":"overlap","title":"Overlap","command":"clang","in":"background",
                 "when":{"extensions":["c"],"settings":{"cCompiler":["clang","cc"]}}},
                {"id":"mixed-fields","title":"Mixed Fields","command":"gcc","in":"background",
                 "when":{"extensions":["c"]}},
                {"id":"mixed-fields","title":"Mixed Fields","command":"clang","in":"background",
                 "when":{"languages":["cpp"]}},
                {"id":"by-language","title":"By Language","command":"gcc","in":"background",
                 "when":{"languages":["c"]}},
                {"id":"by-language","title":"By Language","command":"g++","in":"background",
                 "when":{"languages":["cpp"]}},
                {"id":"by-name","title":"By Name","command":"gcc","in":"background",
                 "when":{"fileNames":["É.c"],"platforms":["linux"]}},
                {"id":"by-name","title":"By Name","command":"clang","in":"background",
                 "when":{"fileNames":["é.c"]}},
                {"id":"by-name","title":"By Name","command":"cc","in":"background",
                 "when":{"fileNames":["other.c"]}},
                {"id":"by-name","title":"By Name","command":"c++","in":"background",
                 "when":{"fileNames":["É.C"]}}
            ]
        }"#,
    );
    assert!(alpha.manifest.as_ref().unwrap().problems.is_empty());
    let plugins = Plugins {
        catalog: Some(Arc::new(PluginCatalog {
            folder: PathBuf::new(),
            locale: crate::current_locale(),
            plugins: vec![alpha],
            problem: None,
        })),
        on: vec![PluginStatus::On],
        ..Plugins::default()
    };
    let mut state = State::default();
    state.approve_plugin("alpha", "1.0.0", &[Permission::Process]);
    let (active, notes, _) =
        Contributions::collect(&plugins, &Config::default(), &state, Some(Platform::LOCAL));
    let programs = |id: &str| {
        active.command_ids[id]
            .iter()
            .map(|&index| active.commands[index].command.run.command.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        programs("alpha.compile-file"),
        ["cc", "gcc", "clang", "c++", "g++", "clang++"]
    );
    assert_eq!(programs("alpha.overlap"), ["gcc"]);
    assert_eq!(programs("alpha.mixed-fields"), ["gcc"]);
    assert_eq!(programs("alpha.by-language"), ["gcc", "g++"]);
    assert_eq!(programs("alpha.by-name"), ["gcc", "clang", "cc"]);
    assert_eq!(
        notes,
        [[
            repeated("commands", "alpha.overlap"),
            repeated("commands", "alpha.mixed-fields"),
            repeated("commands", "alpha.by-name")
        ]]
    );
}

#[test]
fn tool_commands_expand_home_in_path_settings() {
    let tools = manifest(
        "tools",
        r#"{
            "settings":[{"key":"path","title":"Path","type":"file","default":"~/bin/ruff"}],
            "formatters":[{"language":"python","command":"${setting:path} format -"}]
        }"#,
    );
    let plugins = Plugins {
        catalog: Some(Arc::new(PluginCatalog {
            folder: PathBuf::new(),
            locale: crate::current_locale(),
            plugins: vec![tools],
            problem: None,
        })),
        on: vec![PluginStatus::On],
        ..Plugins::default()
    };
    let mut state = State::default();
    state.approve_plugin("tools", "1.0.0", &[Permission::Process]);
    let (active, notes, _) =
        Contributions::collect(&plugins, &Config::default(), &state, Some(Platform::LOCAL));
    assert_eq!(notes, [Vec::<String>::new()]);
    let (command, _) = active
        .tool(Task::Format, "python", Some(Platform::LOCAL))
        .unwrap();
    let home = std::env::home_dir().unwrap();
    let ruff = plugin::expand_home("~/bin/ruff", home.to_str().unwrap());
    assert!(!ruff.starts_with('~'));
    assert_eq!(
        winc_config::split_tool_command(command, None).unwrap(),
        [ruff.as_str(), "format", "-"]
    );
}
