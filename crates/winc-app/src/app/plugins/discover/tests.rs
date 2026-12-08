//! 菜单各项：写短的路径与其他项相同时换回完整的路径，项目不在本机时不列出「浏览…」。

use super::*;

#[test]
fn a_short_label_that_matches_another_entry_shows_the_full_path() {
    let row = |value: &str, title: &str| Row::Value(value.to_owned(), title.to_owned(), None);
    let mut rows = vec![
        row("", "Auto"),
        row("venv/bin/python", "venv/bin/python"),
        row("/p/venv/bin/python", "venv/bin/python"),
        row("/p/.venv/bin/python", ".venv/bin/python"),
        Row::Browse,
    ];
    distinct(&mut rows, &[2, 3]);
    assert_eq!(rows[1], row("venv/bin/python", "venv/bin/python"));
    assert_eq!(rows[2], row("/p/venv/bin/python", "/p/venv/bin/python"));
    assert_eq!(rows[3], row("/p/.venv/bin/python", ".venv/bin/python"));
}

/// 本机的选择面板选不到 WSL 与远端主机上的路径：项目在这些位置时菜单不列出「浏览…」。
#[test]
fn browse_is_listed_only_for_a_local_project() {
    let plugin = plugin::Plugin::parse(
        r#"{"id":"acme.cc","name":"Cc","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"inputs":[{"key":"cc","title":"Compiler","type":"choice",
                "discover":{"path":["cc"],"browse":"file"}}]}}"#,
        winc_version::VERSION,
    )
    .unwrap();
    let remote = ToolPlace::Remote(winc_backend::Target::new("build-host").unwrap());
    let wsl = ToolPlace::Wsl("Ubuntu".to_owned());
    for (place, listed) in [(ToolPlace::Local, true), (remote, false), (wsl, false)] {
        let mut menu = DiscoverMenu {
            target: MenuTarget::PluginInputChoice(0),
            spec: plugin.inputs[0].clone(),
            stored: String::new(),
            round: 0,
            cancel: Cancel::default(),
            pending: 0,
            files: Vec::new(),
            listed: Vec::new(),
            stored_file: None,
            need: None,
            rows: Vec::new(),
            place,
            places: Places::default(),
            platform: None,
            queued: Vec::new(),
        };
        menu.arrange();
        assert_eq!(menu.rows.contains(&Row::Browse), listed, "{:?}", menu.place);
    }
}
