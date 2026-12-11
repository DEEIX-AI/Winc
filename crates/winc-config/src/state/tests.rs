//! [`State`] 的测试：多进程读改写、容错读入、徽章颜色、现场与工具选择的记录。

use super::terminal::read_terminal_groups;
use super::*;

#[test]
fn several_windows_keep_each_others_changes() {
    let dir = std::env::temp_dir().join(format!("winc-state-merge-{}", std::process::id()));
    let path = dir.join("state.json");
    let (x, y) = (Path::new("/p/x"), Path::new("/p/y"));

    // 模拟两个进程先后读改写同一个文件：第一个记下 X 的现场与书签，第二个打开 Y。
    let (_, ok) = State::update(&path, &State::default(), |s| s.remember(x));
    ok.unwrap();
    let (_, ok) = State::update(&path, &State::default(), |s| {
        s.set_session(Session {
            folder: x.to_path_buf(),
            bookmarks: vec![(x.join("a.rs"), vec![3])],
            ..Session::default()
        });
    });
    ok.unwrap();
    let (_, ok) = State::update(&path, &State::default(), |s| {
        s.remember(y);
        s.last = Some(y.to_path_buf());
    });
    ok.unwrap();

    // 每次写入前重新读取，因此两次修改都保留在文件中。
    let state = State::load_from(&path);
    assert_eq!(state.recent, [y, x]);
    assert_eq!(state.session_for(x).unwrap().bookmarks.len(), 1);
    assert_eq!(state.last.as_deref(), Some(y));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 状态文件读不出来时不写回空状态；内容损坏时留一份副本，在内存中的状态上重建。
#[test]
fn an_unreadable_or_damaged_file_is_not_overwritten_with_an_empty_state() {
    let dir = std::env::temp_dir().join(format!("winc-state-damaged-{}", std::process::id()));
    let path = dir.join("state.json");
    let (x, y) = (Path::new("/p/x"), Path::new("/p/y"));
    let mut current = State::default();
    current.remember(x);

    // 路径上是一个目录：读取失败（不是「不存在」），不写回，返回在内存状态上修改的结果。
    std::fs::create_dir_all(&path).unwrap();
    assert!(State::read(&path).is_err());
    let (state, result) = State::update(&path, &current, |s| s.remember(y));
    assert!(result.is_err());
    assert_eq!(state.recent, [y, x]);
    assert!(path.is_dir());
    std::fs::remove_dir(&path).unwrap();

    // 没有文件、空文件：从空状态开始。
    assert_eq!(State::read(&path).unwrap(), None);
    std::fs::write(&path, "\n").unwrap();
    assert_eq!(State::read(&path).unwrap(), None);

    // 内容损坏：原文件留作副本，写入的是内存中的状态加上这次修改。
    std::fs::write(&path, "{\"recent\": [\"/p/old\"").unwrap();
    let invalid = State::read(&path).unwrap_err();
    assert_eq!(invalid.kind(), std::io::ErrorKind::InvalidData);
    let (state, result) = State::update(&path, &current, |s| s.remember(y));
    result.unwrap();
    assert_eq!(state.recent, [y, x]);
    assert_eq!(State::read(&path).unwrap().unwrap().recent, [y, x]);
    let kept = std::fs::read_to_string(path.with_extension("damaged")).unwrap();
    assert!(kept.contains("/p/old"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn editor_placement_is_optional_and_bad_placement_keeps_the_shells() {
    let parse = |placement: &str| {
        let text = format!(
            r#"{{"session":{{"folder":"/p","files":[],"terminal":{{
            "tabs":["/p","/p/src"],"names":["one","two"],"shells":["/bin/sh","/bin/bash"],
            "groups":[{{"tabs":1,"share":0.5,"editor":{placement}}},{{"tabs":1,"share":1}}]
        }}}}}}"#
        );
        State::parse(&text)
            .session_for(Path::new("/p"))
            .unwrap()
            .terminal
            .clone()
            .unwrap()
    };
    let expected = TerminalEditor {
        pane: 1,
        tab: 2,
        active: false,
    };
    assert_eq!(
        parse(r#"{"pane":1,"tab":2}"#).groups[0].editor,
        Some(expected)
    );
    for bad in [
        r#"{"pane":-1,"tab":0}"#,
        r#"{"pane":1.5,"tab":0}"#,
        r#"{"pane":0,"tab":-1}"#,
        r#"{"pane":0,"tab":0.5}"#,
        r#"{"pane":1e100,"tab":0}"#,
        r#"{"pane":0}"#,
        r#"{"pane":0,"tab":0,"active":"yes"}"#,
        "null",
    ] {
        let terminal = parse(bad);
        assert_eq!(
            terminal.tabs,
            [PathBuf::from("/p"), PathBuf::from("/p/src")]
        );
        assert_eq!(terminal.names, ["one", "two"]);
        assert_eq!(terminal.shells, ["/bin/sh", "/bin/bash"]);
        assert_eq!(terminal.groups.len(), 2);
        assert_eq!(terminal.groups[0].editor, None, "{bad}");
    }
}

#[test]
fn legacy_terminal_groups_keep_their_original_json_shape() {
    let groups = [
        TerminalGroup {
            other_dock: false,
            tabs: 1,
            share: 1.0,
            editor: None,
        },
        TerminalGroup {
            other_dock: false,
            tabs: 2,
            share: 0.5,
            editor: None,
        },
    ];
    let json = Json::parse(r#"[{"tabs":1,"share":1},{"tabs":2,"share":0.5}]"#).unwrap();
    assert_eq!(terminal_groups_json(&groups), Some(json.clone()));
    assert_eq!(terminal_groups_json(&groups[..1]), None);
    let object = Json::object(vec![("groups", json)]);
    assert_eq!(read_terminal_groups(object.as_object().unwrap(), 3), groups);
    assert!(read_terminal_groups(object.as_object().unwrap(), 4).is_empty());
    let singleton = Json::object(vec![(
        "groups",
        Json::Array(vec![Json::object(vec![
            ("tabs", Json::Number(1.0)),
            ("share", Json::Number(1.0)),
        ])]),
    )]);
    assert!(read_terminal_groups(singleton.as_object().unwrap(), 1).is_empty());
}

#[test]
fn places_are_kept_most_recent_first_and_capped() {
    let mut state = State::default();
    let file = |i: usize| PathBuf::from(format!("/a/{i}.rs"));
    for i in 0..MAX_PLACES + 5 {
        state.set_place(&file(i), |place| place.text = Some((i, 0, i)));
    }
    // 超出上限时丢掉最久没有用到的；再次用到的移到最前，其余部分保留。
    assert_eq!(state.places.len(), MAX_PLACES);
    assert_eq!(state.places[0].0, file(MAX_PLACES + 4));
    assert_eq!(state.place_of(&file(4)), None);
    state.set_place(&file(5), |place| place.view = Some((3, 0.25)));
    assert_eq!(state.places[0].0, file(5));
    let both = FilePlace {
        text: Some((5, 0, 5)),
        view: Some((3, 0.25)),
    };
    assert_eq!(state.place_of(&file(5)), Some(both));
    // 什么都不剩的记录去掉。
    state.set_place(&file(5), |place| *place = FilePlace::default());
    assert_eq!(state.place_of(&file(5)), None);
    assert_eq!(state.places.len(), MAX_PLACES - 1);

    // 改名：文件和目录下的各文件都改记在新路径上。
    state.move_places(&file(10), Path::new("/a/ten.rs"));
    state.move_places(Path::new("/a"), Path::new("/b"));
    assert!(state.place_of(Path::new("/b/ten.rs")).is_some());
    assert!(state.places.iter().all(|(path, _)| path.starts_with("/b")));

    // 写出再读入不变。
    assert_eq!(State::parse(&state.to_json()).places, state.places);
}

#[test]
fn malformed_and_earlier_places_are_read() {
    // 读不出的部分当作没有，什么都没有的记录和重复的路径跳过。
    let text = r#"{"places": [
        {"path": "/a/a.rs", "caret": [12, 4], "top": 3},
        {"path": "/a/b.pdf", "view": [2, 0.5], "caret": [1]},
        {"path": "/a/c.rs", "caret": [-1, 0]}, {"path": "/a/a.rs", "caret": [1, 1]},
        {"path": "", "caret": [1, 1]}, {"caret": [1, 1]}, 7]}"#;
    let text_at = |place| FilePlace {
        text: Some(place),
        view: None,
    };
    let view_at = |place| FilePlace {
        text: None,
        view: Some(place),
    };
    let places = [
        (PathBuf::from("/a/a.rs"), text_at((12, 4, 3))),
        (PathBuf::from("/a/b.pdf"), view_at((2, 0.5))),
    ];
    assert_eq!(State::parse(text).places, places);

    // 早先记在各目录现场里的阅读位置并入，已有记录的文件以新的为准；页号为负数或小数、比例
    // 不是数字、缺少一项的跳过。
    let text = r#"{"places": [{"path": "/a/a.pdf", "view": [9, 0.25]}],
        "session": {"folder": "/a", "files": [], "pdfPlaces":
        {"/a/a.pdf": [2, 0.5], "/a/b.pdf": [-1, 0], "/a/c.pdf": [1.5, 0], "/a/d.pdf": [3],
         "/a/e.pdf": [0, "x"], "/a/f.pdf": 4, "": [1, 0], "/a/g.pdf": [4, 0.5]},
        "bookPlaces": {"/a/h.epub": [340, 0.5]}}}"#;
    let places = [
        (PathBuf::from("/a/a.pdf"), view_at((9, 0.25))),
        (PathBuf::from("/a/g.pdf"), view_at((4, 0.5))),
        (PathBuf::from("/a/h.epub"), view_at((340, 0.5))),
    ];
    let state = State::parse(text);
    assert_eq!(state.places, places);
    // 写出时不再写在现场里。
    assert!(!state.to_json().contains("pdfPlaces"));
}

#[test]
fn recent_list_moves_to_front_and_is_capped() {
    let mut state = State::default();
    for i in 0..MAX_RECENT + 5 {
        state.remember(Path::new(&format!("/p{i}")));
    }
    assert_eq!(state.recent.len(), MAX_RECENT);
    assert_eq!(
        state.recent[0],
        PathBuf::from(format!("/p{}", MAX_RECENT + 4))
    );

    state.remember(Path::new("/p10"));
    assert_eq!(state.recent[0], PathBuf::from("/p10"));
    assert_eq!(
        state
            .recent
            .iter()
            .filter(|p| **p == Path::new("/p10"))
            .count(),
        1
    );
}

#[test]
fn pinned_folders_stay_in_front_and_survive_a_reload() {
    let mut state = State::default();
    let [a, b, c] = ["/a", "/b", "/c"].map(PathBuf::from);
    for folder in [&a, &b, &c] {
        state.remember(folder);
    }
    // 最近的在前：c、b、a。置顶 a 后排到最前面。
    state.set_recent_pinned(&a, true);
    assert_eq!(state.recent, [a.clone(), c.clone(), b.clone()]);
    // 打开别的目录排在置顶的之后；打开置顶的目录它仍在原处。
    state.remember(&b);
    state.remember(&a);
    assert_eq!(state.recent, [a.clone(), b.clone(), c.clone()]);

    let reloaded = State::parse(&state.to_json());
    assert_eq!(reloaded.recent, state.recent);
    assert!(reloaded.recent_pinned(&a) && !reloaded.recent_pinned(&b));

    // 取消置顶：排到置顶的目录之后；移出最近列表时置顶一并去掉。
    state.set_recent_pinned(&a, false);
    assert_eq!(state.recent, [a.clone(), b.clone(), c.clone()]);
    state.set_recent_pinned(&c, true);
    state.remove_recent_folder(&c);
    assert!(!state.recent_pinned(&c));
}

#[test]
fn window_frames_need_a_usable_size_and_may_have_no_position() {
    let read = |text: &str| State::parse(text).window;
    let frame = read(r#"{"window":{"width":800,"height":600,"scale":1}}"#).unwrap();
    assert_eq!(frame.position, None);
    assert!(!frame.maximized);
    assert_eq!(
        read(r#"{"window":{"width":0,"height":600,"scale":1}}"#),
        None
    );
    assert_eq!(read(r#"{"window":{"width":800,"height":600}}"#), None);
    assert_eq!(read(r#"{"window":"nothing"}"#), None);
}

#[test]
fn plugin_sources_ignore_invalid_urls_and_commits() {
    let text = r#"{
        "pluginSources": {
            "acme.ok": {
                "url": "https://example.com/plugin.git",
                "commit": "0123456789abcdef0123456789abcdef01234567"
            },
            "acme.cjk": {
                "url": "https://example.com/插件",
                "commit": "0123456789abcdef0123456789abcdef01234567"
            },
            "acme.http": {
                "url": "http://example.com/plugin.git",
                "commit": "0123456789abcdef0123456789abcdef01234567"
            },
            "acme.secret": {
                "url": "https://user:token@example.com/plugin.git",
                "commit": "0123456789abcdef0123456789abcdef01234567"
            },
            "acme.file": {
                "url": "file:///tmp/plugin",
                "commit": "0123456789abcdef0123456789abcdef01234567"
            },
            "acme.badcommit": {
                "url": "https://example.com/plugin.git",
                "commit": "not-a-hash"
            }
        }
    }"#;
    let state = State::parse(text);
    assert_eq!(
        state.plugin_source("acme.ok"),
        Some(&PluginSource {
            url: "https://example.com/plugin.git".into(),
            commit: "0123456789abcdef0123456789abcdef01234567".into(),
            path: None,
        })
    );
    for id in ["acme.http", "acme.secret", "acme.file", "acme.badcommit"] {
        assert_eq!(state.plugin_source(id), None, "{id}");
    }
    assert!(state.has_plugin_source_url("https://example.com/plugin.git"));
    assert!(state.has_plugin_source_url("https://EXAMPLE.COM/plugin"));
    assert!(state.has_plugin_source_url("https://example.com/plugin.git/"));
    assert!(state.has_plugin_source_url("https://example.com/插件"));
    assert!(state.has_plugin_source_url("https://EXAMPLE.COM/插件.GIT/"));
    assert!(!state.has_plugin_source_url("https://example.com/other.git"));
    assert!(!state.has_plugin_source_url("https://example.com/其他插件"));
    // GitHub 的所有者和仓库名不区分大小写，其他主机的路径区分。
    let source = |url: &str| PluginSource {
        url: url.into(),
        commit: "0123456789abcdef0123456789abcdef01234567".into(),
        path: None,
    };
    assert!(
        source("https://github.com/Acme/Plugins")
            .same_repository("https://GitHub.com/acme/plugins.git")
    );
    assert!(
        !source("https://example.com/Acme/Plugins")
            .same_repository("https://example.com/acme/plugins")
    );
}

#[test]
fn approved_plugins_round_trip_empty_permissions() {
    let mut state = State::default();
    state.approve_plugin("acme.theme", "1.0.0", &[]);
    let parsed = State::parse(&state.to_json());
    assert_eq!(
        parsed.plugin_grants("acme.theme", "1.0.0", &[]),
        Some(&[][..])
    );
    assert_eq!(parsed.plugin_grants("acme.theme", "1.1.0", &[]), None);
}

/// 版本变化后再次批准时，仍声明的已撤销权限保持撤销，新声明的权限被授予。
#[test]
fn approving_again_keeps_revoked_permissions() {
    use crate::plugin::Permission;
    let (git, make) = (
        Permission::Program("git".into()),
        Permission::Program("make".into()),
    );
    let mut state = State::default();
    let first = std::slice::from_ref(&git);
    state.approve_plugin("acme.cpp", "1.0.0", first);
    state.set_plugin_grant("acme.cpp", "1.0.0", first, &git, false);
    let declared = [git.clone(), make.clone()];
    state.approve_plugin("acme.cpp", "1.1.0", &declared);
    assert_eq!(
        state.plugin_grants("acme.cpp", "1.1.0", &declared),
        Some(&[make][..])
    );
}

#[test]
fn plugin_inputs_round_trip_and_limit_to_fifty_projects() {
    let mut state = State::default();
    let project_a = PathBuf::from("/work/alpha");
    let project_b = PathBuf::from("/work/beta");
    let warn = Json::Array(vec![Json::String("-Wall".into())]);
    state.remember_plugin_inputs(
        Some(&project_a),
        "acme.cpp",
        BTreeMap::from([
            ("output".into(), Json::String("build/main".into())),
            ("jobs".into(), Json::Number(8.0)),
            ("debug".into(), Json::Bool(true)),
            ("warn".into(), warn.clone()),
        ]),
        false,
    );
    state.remember_plugin_inputs(
        None,
        "acme.cpp",
        BTreeMap::from([("target".into(), Json::String("standalone".into()))]),
        false,
    );
    state.remember_plugin_inputs(
        Some(&project_a),
        "acme.cpp",
        BTreeMap::from([("std".into(), Json::String("c++20".into()))]),
        false,
    );

    let parsed = State::parse(&state.to_json());
    let saved_a = parsed.plugin_inputs(Some(&project_a), "acme.cpp").unwrap();
    assert_eq!(
        saved_a.get("output"),
        Some(&Json::String("build/main".into()))
    );
    assert_eq!(saved_a.get("jobs"), Some(&Json::Number(8.0)));
    assert_eq!(saved_a.get("debug"), Some(&Json::Bool(true)));
    assert_eq!(saved_a.get("warn"), Some(&warn));
    assert_eq!(saved_a.get("std"), Some(&Json::String("c++20".into())));
    assert_eq!(
        parsed
            .plugin_inputs(None, "acme.cpp")
            .and_then(|map| map.get("target")),
        Some(&Json::String("standalone".into()))
    );

    // 超过 50 个项目时按最近使用顺序淘汰最旧的项目。
    let mut lru = State::default();
    for i in 0..=MAX_PLUGIN_INPUT_PROJECTS {
        let dir = PathBuf::from(format!("/work/p{i}"));
        lru.remember_plugin_inputs(
            Some(&dir),
            "acme.cpp",
            BTreeMap::from([("target".into(), Json::String(format!("t{i}")))]),
            true,
        );
    }
    let parsed_lru = State::parse(&lru.to_json());
    assert!(
        parsed_lru
            .plugin_inputs(Some(Path::new("/work/p0")), "acme.cpp")
            .is_none()
    );
    assert!(
        parsed_lru
            .plugin_inputs(Some(Path::new("/work/p1")), "acme.cpp")
            .is_some()
    );
    assert!(
        parsed_lru
            .plugin_inputs(
                Some(Path::new(&format!("/work/p{MAX_PLUGIN_INPUT_PROJECTS}"))),
                "acme.cpp"
            )
            .is_some()
    );

    // 重新访问旧项目后再新增项目，被访问的旧项目不会被淘汰。
    lru.touch_plugin_inputs(Some(Path::new("/work/p1")));
    lru.remember_plugin_inputs(
        Some(&project_b),
        "acme.cpp",
        BTreeMap::from([("target".into(), Json::String("beta".into()))]),
        true,
    );
    assert!(
        lru.plugin_inputs(Some(Path::new("/work/p1")), "acme.cpp")
            .is_some()
    );
    assert!(
        lru.plugin_inputs(Some(Path::new("/work/p2")), "acme.cpp")
            .is_none()
    );

    lru.forget_plugin_inputs(Some(&project_b), "acme.cpp");
    assert!(lru.plugin_inputs(Some(&project_b), "acme.cpp").is_none());

    // 空的记住值表示该项目已确认过输入，写回后仍然保留。
    lru.remember_plugin_inputs(Some(&project_b), "acme.cpp", BTreeMap::new(), true);
    let confirmed = State::parse(&lru.to_json());
    assert_eq!(
        confirmed.plugin_inputs(Some(&project_b), "acme.cpp"),
        Some(&BTreeMap::new())
    );

    // 容错读取忽略非法插件标识、非法键和非法值类型。
    let dirty = r#"{
        "pluginInputs": [
            {
                "project": "/work/clean",
                "plugins": {
                    "BadID": { "ok": "x" },
                    "acme.cpp": {
                        "ok": "hello",
                        "1bad": "no",
                        "nested": { "a": 1 },
                        "flag": false,
                        "count": 4
                    }
                }
            },
            "ignored"
        ]
    }"#;
    let tolerant = State::parse(dirty);
    let values = tolerant
        .plugin_inputs(Some(Path::new("/work/clean")), "acme.cpp")
        .unwrap();
    assert_eq!(values.len(), 3);
    assert_eq!(values.get("ok"), Some(&Json::String("hello".into())));
    assert_eq!(values.get("flag"), Some(&Json::Bool(false)));
    assert_eq!(values.get("count"), Some(&Json::Number(4.0)));
}
