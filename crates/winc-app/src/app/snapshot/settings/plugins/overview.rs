//! 插件介绍（`OVERVIEW.md`）：社区插件仓库的目录树解析与介绍标签，已安装插件的「查看介绍」。

use winc_editor::Reading;

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::plugins::{
    CommunityError, MAX_OVERVIEW_BYTES, OverviewSlot, overview_text, parse_tree, raw_url, tree_url,
};
use crate::layout::PluginDoc;

/// 目录树中的一项：路径、类型、模式与大小。
fn entry(path: &str, kind: &str, mode: &str, size: u64) -> String {
    format!(r#"{{"path":"{path}","type":"{kind}","mode":"{mode}","size":{size}}}"#)
}

fn tree(entries: &[String]) -> Vec<u8> {
    format!(
        r#"{{"sha":"x","tree":[{}],"truncated":false}}"#,
        entries.join(",")
    )
    .into_bytes()
}

fn slot(folder: &str, overview: Option<&str>) -> OverviewSlot {
    OverviewSlot {
        folder: folder.into(),
        overview: overview.map(str::to_owned),
    }
}

/// 根目录有 `plugin.json` 时整个仓库是一个插件，子目录中的清单不算。否则按目录名列出第一层中
/// 含有普通 `plugin.json` 的目录：以点号开头的目录、清单是符号链接的目录和更深的目录不算。
/// 介绍的文件名不区分大小写，超过 64 KiB 或是符号链接时按没有介绍处理。
#[test]
fn repository_tree_lists_plugin_folders_like_installation() {
    let blob = |path: &str| entry(path, "blob", "100644", 10);
    let folder = |path: &str| entry(path, "tree", "040000", 0);
    let root = tree(&[
        blob("Overview.md"),
        blob("plugin.json"),
        folder("zig"),
        blob("zig/plugin.json"),
    ]);
    assert_eq!(parse_tree(&root).unwrap(), [slot("", Some("Overview.md"))]);

    let big = MAX_OVERVIEW_BYTES + 1;
    let several = tree(&[
        blob("README.md"),
        folder(".github"),
        blob(".github/plugin.json"),
        folder("docs"),
        blob("docs/OVERVIEW.md"),
        folder("linked"),
        entry("linked/plugin.json", "blob", "120000", 10),
        folder("nord"),
        blob("nord/plugin.json"),
        entry("nord/OVERVIEW.md", "blob", "100644", big),
        folder("zig"),
        blob("zig/plugin.json"),
        blob("zig/overview.md"),
        folder("zig/nested"),
        blob("zig/nested/plugin.json"),
        blob("zig/nested/OVERVIEW.md"),
        folder("alpha"),
        blob("alpha/plugin.json"),
        entry("alpha/OVERVIEW.md", "blob", "120000", 10),
    ]);
    assert_eq!(
        parse_tree(&several).unwrap(),
        [
            slot("alpha", None),
            slot("nord", None),
            slot("zig", Some("zig/overview.md"))
        ]
    );

    let mut many: Vec<String> = Vec::new();
    for index in 0..65 {
        many.push(folder(&format!("p{index:02}")));
        many.push(blob(&format!("p{index:02}/plugin.json")));
    }
    assert!(parse_tree(&tree(&many)).is_err());
    many.truncate(64 * 2);
    assert_eq!(parse_tree(&tree(&many)).unwrap().len(), 64);
    assert!(parse_tree(br#"{"tree":[],"truncated":true}"#).is_err());
    assert!(parse_tree(b"{}").is_err());
    assert_eq!(parse_tree(&tree(&[blob("README.md")])).unwrap(), []);

    assert_eq!(
        tree_url("acme/winc-zig").as_deref(),
        Some("https://api.github.com/repos/acme/winc-zig/git/trees/HEAD?recursive=1")
    );
    assert_eq!(tree_url("acme/../x"), None);
    assert_eq!(
        raw_url("acme/winc-zig", "my zig/OVERVIEW.md").as_deref(),
        Some("https://raw.githubusercontent.com/acme/winc-zig/HEAD/my%20zig/OVERVIEW.md")
    );
}

/// 一个插件时标签中是它的介绍本身。多个插件时每个目录名是一个标题，没有介绍的目录写一行
/// 「没有介绍」。都没有介绍时标签只说明仓库没有介绍。标签只打开一次，未能取回时提示原因。
#[test]
fn community_overview_tab_shows_one_or_several_plugins() {
    let one = [(String::new(), Some("Zig tools.\n".to_owned()))];
    assert_eq!(overview_text(&one), "Zig tools.\n");
    let several = [
        (
            "nord_theme".to_owned(),
            Some("Arctic colors.\n\n".to_owned()),
        ),
        ("zig*".to_owned(), None),
    ];
    let missing = t!("settings-plugin-community-overview-missing");
    assert_eq!(
        overview_text(&several),
        format!("# nord\\_theme\n\nArctic colors.\n\n# zig\\*\n\n*{missing}*\n")
    );
    let none = [("a".to_owned(), None), ("b".to_owned(), None)];
    let empty = t!("settings-plugin-community-overview-none");
    assert_eq!(overview_text(&none), empty);
    assert_eq!(overview_text(&[]), empty);

    let dir = sample_folder("settings-plugin-community-overview");
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    app.open_community_plugins();
    app.load_community_body_for_test(
        br#"{"items":[{"full_name":"acme/winc-zig","html_url":"https://github.com/acme/winc-zig",
        "clone_url":"https://github.com/acme/winc-zig.git"}]}"#,
    );
    let tabs = app.editor.documents.len();
    app.open_community_overview(0);
    assert!(!app.settings.open);
    let doc = app.editor.active().unwrap();
    let tab = doc.id;
    let title = t!(
        "settings-plugin-community-overview-title",
        repo = "acme/winc-zig"
    );
    assert_eq!(doc.name(), title);
    assert_eq!(doc.reading, Some(Reading::Loading));

    let text = overview_text(&several);
    app.community_overview_loaded(tab, Ok(text.clone()));
    let reading = app.editor.active().unwrap().reading.clone();
    assert_eq!(reading, Some(Reading::Ready(text.into())));
    assert_eq!(app.plugin_doc_root(), None);
    app.open_community_overview(0);
    assert_eq!(app.editor.documents.len(), tabs + 1);
    assert_eq!(app.editor.active().unwrap().id, tab);

    let limited = CommunityError::RateLimited {
        without_token: true,
    };
    app.community_overview_loaded(tab, Err(limited));
    assert_eq!(app.editor.active().unwrap().reading, Some(Reading::Failed));
    assert_eq!(
        app.notices.take_text().as_deref(),
        Some(t!("settings-plugin-community-rate-limited-hint"))
    );
    app.run_placeholder_action(crate::app::PlaceholderAction::Retry);
    assert_eq!(app.editor.active().unwrap().reading, Some(Reading::Loading));
    delete_for_test(&dir).unwrap();
}

/// 已安装插件只在目录顶层有不超过 64 KiB 的普通 `OVERVIEW.md` 时提供「查看介绍」，菜单与插件
/// 设置页标题行的按钮相同，打开后在阅读标签中显示。
#[test]
fn installed_plugin_offers_the_overview_within_the_cap() {
    let dir = sample_folder("settings-plugin-overview");
    let root = dir.join("plugins");
    let plugin = |id: &str| {
        let text = format!(r#"{{"id":"{id}","name":"{id}","version":"1.0.0","winc":">=0.2.0"}}"#);
        manifest(&root, id, &text);
        root.join(id)
    };
    let big = plugin("acme.big");
    let short = plugin("acme.short");
    std::fs::write(
        big.join("OVERVIEW.md"),
        vec![b'#'; MAX_OVERVIEW_BYTES as usize + 1],
    )
    .unwrap();
    std::fs::write(short.join("overview.MD"), "Short intro.\n").unwrap();
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);

    // 排序按 id：0 = acme.big，1 = acme.short。
    let item = MenuEntry::Item(MenuCommand::ViewPluginOverview, true);
    assert!(!app.plugin_menu_entries(&big).contains(&item));
    assert!(app.plugin_menu_entries(&short).contains(&item));
    assert!(app.settings.listed.plugin_details_page[0].docs.is_empty());
    assert_eq!(
        app.settings.listed.plugin_details_page[1].docs,
        [PluginDoc::Overview]
    );
    app.open_plugin_doc(&short, PluginDoc::Overview);
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.name(),
        t!("settings-plugin-overview-title", name = "acme.short")
    );
    assert_eq!(doc.reading, Some(Reading::Ready("Short intro.\n".into())));
    delete_for_test(&dir).unwrap();
}
