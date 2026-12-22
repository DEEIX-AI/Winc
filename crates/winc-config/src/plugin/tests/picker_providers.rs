//! `contributes.pickerProviders`：解析、变量限制、触发前缀与目标检查。

use super::super::authoring::check;
use super::super::*;

/// 拼出含一个选取器的清单。`provider` 不含最外层花括号。
fn manifest(provider: &str) -> String {
    format!(
        r#"{{"id":"acme.pickers","name":"Pickers","version":"1.0.0","winc":">=0.2.0",
        "permissions":[{{"kind":"process","command":"scan"}}],
        "contributes":{{"pickerProviders":[{provider}]}}}}"#
    )
}

fn provider(mode: &str, trigger: &str, command: &str, accept: &str) -> String {
    format!(
        r#"{{"id":"endpoints","title":"Endpoints","trigger":{trigger},"mode":"{mode}",
        "command":{command},"accept":{accept}}}"#
    )
}

const LOAD: &str = r#"{"command":"scan","args":["--root","${project:root}"],"shell":false}"#;
const QUERY: &str =
    r#"{"command":"scan","args":["--root","${project:root}","${picker:query}"],"shell":false}"#;
const ACCEPT: &str = r#"{"command":"scan","args":["${picker:value}","${picker:label}","${picker:detail}"],"shell":false}"#;

#[test]
fn load_and_query_providers_parse() {
    for (mode, trigger, command) in [("load", r#""?""#, LOAD), ("query", r#""api:""#, QUERY)] {
        let plugin = Plugin::parse(
            &manifest(&provider(mode, trigger, command, ACCEPT)),
            "0.2.500",
        )
        .unwrap();
        assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
        assert_eq!(plugin.picker_providers.len(), 1);
        let provider = &plugin.picker_providers[0];
        assert_eq!(provider.id, "endpoints");
        assert_eq!(provider.title, "Endpoints");
        assert_eq!(
            provider.trigger.as_deref(),
            Some(if mode == "load" { "?" } else { "api:" })
        );
        assert_eq!(
            provider.mode,
            if mode == "load" {
                PickerProviderMode::Load
            } else {
                PickerProviderMode::Query
            }
        );
        assert_eq!(provider.commands.len(), 1);
        assert_eq!(provider.accept_commands.len(), 1);
        assert!(!provider.commands[0].terminal);
    }
}

#[test]
fn rejects_picker_variables_outside_their_mode() {
    let cases = [
        (
            "load",
            LOAD.replace("--root", "${picker:query}"),
            ACCEPT.to_owned(),
        ),
        (
            "load",
            LOAD.to_owned(),
            ACCEPT.replace("${picker:value}", "${picker:query}"),
        ),
        (
            "query",
            LOAD.replace("--root", "${picker:value}"),
            ACCEPT.to_owned(),
        ),
        (
            "query",
            LOAD.replace("--root", "${file:path}"),
            ACCEPT.to_owned(),
        ),
    ];
    for (mode, command, accept) in cases {
        let plugin = Plugin::parse(
            &manifest(&provider(mode, r#""?""#, &command, &accept)),
            "0.2.500",
        )
        .unwrap();
        assert!(
            !plugin.problems.is_empty(),
            "expected variable problem for {mode}: {command} / {accept}"
        );
        assert!(plugin.picker_providers.is_empty());
    }
}

#[test]
fn rejects_bad_triggers_and_duplicates() {
    for trigger in [r#""""#, r#""? x""#, r#"">cmd""#, r#""123456789""#] {
        let plugin = Plugin::parse(
            &manifest(&provider("load", trigger, LOAD, ACCEPT)),
            "0.2.500",
        )
        .unwrap();
        assert!(!plugin.problems.is_empty(), "trigger {trigger}");
        assert!(plugin.picker_providers.is_empty());
    }
    let duplicate = format!(
        "{},{}",
        provider("load", r#""?""#, LOAD, ACCEPT),
        provider("query", r#""?""#, QUERY, ACCEPT).replace("\"endpoints\"", "\"orders\"")
    );
    let plugin = Plugin::parse(&manifest(&duplicate), "0.2.500").unwrap();
    assert!(!plugin.problems.is_empty());
    assert_eq!(plugin.picker_providers.len(), 1);
}

#[test]
fn picker_targets_are_checked() {
    let template = |target: &str| {
        format!(
            r#"{{"id":"acme.pickers","name":"Pickers","version":"1.0.0","winc":">=0.2.0",
            "permissions":[{{"kind":"process","command":"scan"}}],
            "contributes":{{
                "pickerProviders":[{}],
                "buttons":[{{"where":"toolbar","title":"Endpoints","command":"{target}"}}]
            }}}}"#,
            provider("load", r#""?""#, LOAD, ACCEPT)
        )
    };
    let known = check(&template("picker:acme.pickers.endpoints"), "0.2.500");
    assert!(known.is_empty(), "{known:?}");
    let unknown = check(&template("picker:acme.pickers.missing"), "0.2.500");
    assert!(!unknown.is_empty());
}

#[test]
fn picker_provider_fields_require_known_keys() {
    let provider = provider("load", r#""?""#, LOAD, ACCEPT).replace(
        "\"title\":\"Endpoints\",",
        "\"title\":\"Endpoints\",\"unknown\":1,",
    );
    let plugin = Plugin::parse(&manifest(&provider), "0.2.500").unwrap();
    assert!(!plugin.problems.is_empty());
    assert_eq!(plugin.picker_providers.len(), 1);
}

#[test]
fn provider_commands_reject_unknown_fields() {
    for (command, accept) in [
        (r#"{"command":"scan","stdin":"selection"}"#, ACCEPT),
        (
            LOAD,
            r#"{"command":"scan","args":["${picker:value}"],"output":"replaceDocument"}"#,
        ),
    ] {
        let plugin = Plugin::parse(
            &manifest(&provider("load", r#""?""#, command, accept)),
            "0.2.500",
        )
        .unwrap();
        assert!(!plugin.problems.is_empty(), "{command} / {accept}");
        assert!(plugin.picker_providers.is_empty());
    }
}
