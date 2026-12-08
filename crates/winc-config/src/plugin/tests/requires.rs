//! 需要的程序（`requires`）的读取、问题的位置，以及命令列表与插件列表的合并。

use super::super::authoring::check;
use super::super::*;

/// 拼出清单：顶层 `requires` 为 `top`（第 2 行），命令 `run` 的 `requires` 为 `own`（第 7 行）。
fn manifest(top: &str, own: &str) -> String {
    format!(
        r#"{{"id":"acme.py","name":"Py","version":"1.0.0","winc":">=0.2.0",
"requires":{top},
"permissions":["process"],"contributes":{{"settings":[
  {{"key":"python","title":"Python","type":"file","default":""}},
  {{"key":"mode","title":"Mode","type":"string","default":""}}],
  "commands":[{{"id":"run","title":"Run","command":"run","in":"background",
"requires":{own}}}]}}}}"#
    )
}

fn requirement(program: &str) -> Requirement {
    Requirement {
        program: program.to_owned(),
        setting: None,
        fallback: None,
        auto: None,
        message: None,
        url: None,
    }
}

#[test]
fn commands_require_the_plugin_list_with_their_own_entries_replacing_the_same_program() {
    let text = manifest(
        r#"[{"program":"cargo","message":"m","url":"https://rustup.rs/"},
  {"program":"${setting:python}","fallback":"python3"}]"#,
        r#"[{"program":"cargo","message":"own"},{"program":"ruff"}]"#,
    );
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    assert_eq!(plugin.problems, Vec::<String>::new());
    let python = plugin.requires[1].clone();
    assert_eq!(python.setting.as_deref(), Some("python"));
    assert_eq!(python.unset(None), Some("python3"));
    let cargo = Requirement {
        message: Some("m".to_owned()),
        url: Some("https://rustup.rs/".to_owned()),
        ..requirement("cargo")
    };
    assert_eq!(plugin.requires, [cargo, python.clone()]);
    let own = Requirement {
        message: Some("own".to_owned()),
        ..requirement("cargo")
    };
    assert_eq!(
        merged(&plugin.requires, &plugin.commands[0].requires),
        [own, python.clone(), requirement("ruff")]
    );

    // 设置为空时查找 `fallback`，程序名按名称查找，其余按路径检查。
    let wanted = |value: &str| python.wanted(|_| Some(value), None);
    assert_eq!(wanted(" "), Some(Wanted::Program("python3".to_owned())));
    assert_eq!(
        wanted("python3.12"),
        Some(Wanted::Program("python3.12".to_owned()))
    );
    assert_eq!(
        wanted("~/py/bin/python"),
        Some(Wanted::Path("~/py/bin/python".to_owned()))
    );
    let bare = Requirement {
        fallback: None,
        ..python
    };
    assert_eq!(bare.wanted(|_| Some(""), None), None);
}

#[test]
fn an_empty_setting_looks_up_fallback_for_the_host_system_then_the_setting_auto() {
    let text = r#"{"id":"acme.py","name":"Py","version":"1.0.0","winc":">=0.2.0",
"requires":[{"program":"${setting:python}"},
  {"program":"${setting:other}","fallback":{"windows":"py"}}],
"permissions":["process"],"contributes":{"settings":[
  {"key":"python","title":"Python","type":"choice","discover":{"path":["python3*"],
    "auto":{"windows":"py","default":"~/py/bin/python3"}}},
  {"key":"other","title":"Other","type":"choice","discover":{"path":["python3*"],
    "auto":"python"}}]}}"#;
    let plugin = Plugin::parse(text, "0.2.500").unwrap();
    assert_eq!(plugin.problems, Vec::<String>::new());
    let unset = |index: usize, platform| plugin.requires[index].wanted(|_| Some(""), platform);
    let program = |name: &str| Some(Wanted::Program(name.to_owned()));
    // 没有 `fallback` 时查找设置在该系统上的 `auto`，路径按路径检查。
    assert_eq!(unset(0, Some(Platform::Windows)), program("py"));
    let path = Some(Wanted::Path("~/py/bin/python3".to_owned()));
    assert_eq!(unset(0, Some(Platform::Linux)), path);
    // `fallback` 有该系统的值时优先，没有时仍查找 `auto`。
    assert_eq!(unset(1, Some(Platform::Windows)), program("py"));
    assert_eq!(unset(1, Some(Platform::Macos)), program("python"));
    let chosen = plugin.requires[0].wanted(|_| Some("python3.12"), Some(Platform::Windows));
    assert_eq!(chosen, program("python3.12"));
}

#[test]
fn requires_problems_point_at_the_field() {
    let none = "[]";
    // 清单片段，问题所在的行，以及问题开始处的文字（取最后一处）。
    let cases = [
        (
            r#"[{"program":"cargo","path":"bin"}]"#,
            none,
            2,
            r#""path""#,
        ),
        (r#"[{"program":""}]"#, none, 2, r#""""#),
        (r#"[{"program":"bin/cargo"}]"#, none, 2, r#""bin/cargo""#),
        (
            r#"[{"program":"cargo","url":"http://rustup.rs"}]"#,
            none,
            2,
            r#""http:"#,
        ),
        (
            r#"[{"program":"cargo"},{"program":"cargo"}]"#,
            none,
            2,
            r#""cargo""#,
        ),
        (r#"[{"program":"${setting:mode}"}]"#, none, 2, r#""${"#),
        (r#"[{"program":"${setting:nope}"}]"#, none, 2, r#""${"#),
        (r#"[{"program":"py ${setting:python}"}]"#, none, 2, r#""py"#),
        (
            r#"[{"program":"cargo","fallback":"python3"}]"#,
            none,
            2,
            r#""fallback""#,
        ),
        (
            none,
            r#"[{"program":"ruff","url":"ftp://x"}]"#,
            7,
            r#""ftp:"#,
        ),
    ];
    for (top, own, line, start) in cases {
        let text = manifest(top, own);
        let column = text.lines().nth(line - 1).unwrap().rfind(start).unwrap() + 1;
        let found: Vec<_> = (check(&text, "0.2.500").iter())
            .map(|problem| {
                (
                    problem.start.line + 1,
                    problem.start.column + 1,
                    problem.error,
                )
            })
            .collect();
        assert_eq!(found, [(line, column, true)], "{top} {own}");
    }
}
