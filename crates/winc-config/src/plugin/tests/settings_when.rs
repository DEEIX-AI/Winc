//! 设置项的显示条件：读取本插件设置，检查引用的设置与取值。

use super::super::*;

fn manifest(settings: &str) -> String {
    format!(
        r#"{{"id":"acme.fim","name":"FIM","version":"1.0.0","winc":">=0.2.0",
        "contributes":{{"settings":[{settings}]}}}}"#
    )
}

#[test]
fn setting_when_conditions_are_parsed() {
    let text = manifest(
        r#"
        {"key":"provider","title":"Provider","type":"choice",
         "options":["local","remote"],"default":"local"},
        {"key":"localModel","title":"Local model","type":"string","default":"",
         "when":{"settings":{"provider":["local"]}}},
        {"key":"apiKey","title":"API key","type":"secret",
         "when":{"settings":{"provider":"remote"}}},
        {"key":"timeout","title":"Timeout","type":"number","default":30,
         "when":{"settings":{"provider":["local","remote"]}}}
        "#,
    );
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    assert_eq!(plugin.settings.len(), 4);
    assert!(plugin.settings[0].when.settings.is_none());

    let local = plugin.settings[1].when.settings.as_ref().unwrap();
    assert_eq!(
        local.get("provider"),
        Some(&vec![Json::String("local".into())])
    );

    let remote = plugin.settings[2].when.settings.as_ref().unwrap();
    assert_eq!(
        remote.get("provider"),
        Some(&vec![Json::String("remote".into())])
    );

    let both = plugin.settings[3].when.settings.as_ref().unwrap();
    assert_eq!(
        both.get("provider"),
        Some(&vec![
            Json::String("local".into()),
            Json::String("remote".into())
        ])
    );

    let values = [("provider", Json::String("local".into()))];
    let lookup = |key: &str| {
        values
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value)
    };
    assert!(plugin.settings[1].when.settings_hold(&lookup));
    assert!(!plugin.settings[2].when.settings_hold(&lookup));
    assert!(plugin.settings[3].when.settings_hold(&lookup));
}

#[test]
fn invalid_setting_when_conditions_drop_only_the_affected_setting() {
    let text = manifest(
        r#"
        {"key":"provider","title":"Provider","type":"choice",
         "options":["local","remote"],"default":"local"},
        {"key":"token","title":"Token","type":"secret"},
        {"key":"features","title":"Features","type":"flags",
         "options":["a","b"],"default":["a"]},
        {"key":"unknown","title":"Unknown","type":"string","default":"",
         "when":{"settings":{"missing":["x"]}}},
        {"key":"secretRef","title":"Secret ref","type":"string","default":"",
         "when":{"settings":{"token":["x"]}}},
        {"key":"flagsRef","title":"Flags ref","type":"string","default":"",
         "when":{"settings":{"features":["a"]}}},
        {"key":"badValue","title":"Bad value","type":"string","default":"",
         "when":{"settings":{"provider":["other"]}}}
        "#,
    );
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    let keys: Vec<_> = plugin
        .settings
        .iter()
        .map(|setting| setting.key.as_str())
        .collect();
    assert_eq!(keys, ["provider", "token", "features"]);
    assert!(
        plugin
            .problems
            .iter()
            .any(|problem| problem.contains("unknown") || problem.contains("missing")),
        "{:?}",
        plugin.problems
    );
}

#[test]
fn unknown_keys_in_setting_when_are_warnings() {
    let text = manifest(
        r#"
        {"key":"mode","title":"Mode","type":"string","default":"a",
         "when":{"platforms":["windows"]}}
        "#,
    );
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    assert_eq!(plugin.settings.len(), 1);
    assert!(
        !plugin.problems.is_empty(),
        "unknown when key should be reported"
    );
    assert!(plugin.settings[0].when.settings.is_none());
}
