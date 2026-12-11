//! 作为整个参数引用的布尔开关与多选：解析、引用位置与权限。

use super::super::authoring::check;
use super::super::issue::{Expected, Issue, Reason};
use super::super::*;
use super::expect;

/// 用权限、设置、输入与命令拼出清单。
fn manifest(permissions: &str, settings: &str, inputs: &str, commands: &str) -> String {
    format!(
        r#"{{"id":"acme.cc","name":"CC","version":"1.0.0","winc":">=0.2.0",
        "permissions":{permissions},"contributes":{{"settings":[{settings}],
        "inputs":[{inputs}],"commands":[{commands}]}}}}"#
    )
}

const SETTINGS: &str = r#"
    {"key":"opt","title":"Opt","type":"boolean","default":true,"flag":"-O2",
     "offFlag":["-O0","-g"]},
    {"key":"plain","title":"Plain","type":"boolean","default":false},
    {"key":"name","title":"Name","type":"string","default":"a"}"#;

const INPUTS: &str = r#"{"key":"verbose","title":"Verbose","type":"boolean","flag":["-v"]}"#;

fn parse(commands: &str) -> Plugin {
    let text = manifest(r#"["process"]"#, SETTINGS, INPUTS, commands);
    Plugin::parse(&text, "0.2.500").unwrap()
}

fn shell_text(text: &str) -> Issue {
    Issue::from(Reason::ShellText(text.to_owned()))
}

fn whole(name: &str) -> Issue {
    Issue::from(Reason::WholeArgument(name.to_owned()))
}

#[test]
fn flags_parse_on_booleans_and_reject_other_shapes() {
    let plugin = parse("");
    assert_eq!(plugin.problems, Vec::<String>::new());
    let opt = &plugin.settings[0];
    let flag = Flag {
        on: vec!["-O2".to_owned()],
        off: vec!["-O0".to_owned(), "-g".to_owned()],
    };
    assert_eq!(opt.flag.as_ref(), Some(&flag));
    assert_eq!(
        opt.arguments(&Json::Bool(true)),
        Some(vec!["-O2".to_owned()])
    );
    assert_eq!(opt.arguments(&Json::Bool(false)), Some(flag.off.clone()));
    assert!(opt.whole_only());
    assert_eq!(plugin.settings[1].arguments(&Json::Bool(true)), None);
    assert!(!plugin.settings[1].whole_only());
    let verbose = &plugin.inputs[0];
    assert_eq!(verbose.arguments(&Json::Bool(false)), Some(Vec::new()));

    let flag = |value: &str| format!(r#""flag":{value}"#);
    for (setting, issue) in [
        (
            r#""type":"boolean","default":true,"offFlag":"-x""#.to_owned(),
            Issue::from(Reason::Requires("flag")).at("offFlag"),
        ),
        (
            format!(r#""type":"string","default":"",{}"#, flag(r#""-x""#)),
            Issue::from(Reason::NotForType("string".to_owned())).at("flag"),
        ),
        (
            format!(r#""type":"boolean","default":true,{}"#, flag(r#""""#)),
            Issue::from(Reason::Empty).at("flag"),
        ),
        (
            format!(r#""type":"boolean","default":true,{}"#, flag("[]")),
            Issue::from(Reason::Empty).at("flag"),
        ),
        (
            format!(
                r#""type":"boolean","default":true,{}"#,
                flag(r#"["-a",""]"#)
            ),
            Issue::from(Reason::Empty).index(1).at("flag"),
        ),
        (
            format!(r#""type":"boolean","default":true,{}"#, flag("3")),
            Issue::from(Reason::Type(Expected::StringOrStrings)).at("flag"),
        ),
        (
            format!(
                r#""type":"boolean","default":true,{}"#,
                flag(r#""-I${file:dir}""#)
            ),
            Issue::from(Reason::FlagVariable("${file:dir}".to_owned())).at("flag"),
        ),
    ] {
        let settings = format!(r#"{{"key":"x","title":"X",{setting}}}"#);
        let plugin = Plugin::parse(&manifest("[]", &settings, "", ""), "0.2.500").unwrap();
        assert!(plugin.settings.is_empty(), "{setting}");
        assert_eq!(plugin.problems, [expect::named("settings", 1, "x", issue)]);
    }
    let inputs = r#"{"key":"n","title":"N","type":"number","flag":"-n"}"#;
    let plugin = Plugin::parse(&manifest("[]", "", inputs, ""), "0.2.500").unwrap();
    let issue = Issue::from(Reason::NotForType("number".to_owned())).at("flag");
    assert_eq!(plugin.problems, [expect::named("inputs", 1, "n", issue)]);
}

#[test]
fn whole_arguments_stand_alone_in_args_and_shell_words() {
    for command in [
        r#""command":"cc","shell":false,"args":["${setting:opt}","${input:verbose}","a.c"]"#,
        r#""command":"cc ${setting:opt}	${input:verbose} a.c""#,
        r#""command":"cc","args":["${setting:opt}"],"env":{"PLAIN":"${setting:plain}"}"#,
        r#""command":"cc -DDEBUG=${setting:plain} ${setting:name}x""#,
    ] {
        let plugin = parse(&format!(
            r#"{{"id":"c","title":"C","in":"terminal",{command}}}"#
        ));
        assert_eq!(plugin.problems, Vec::<String>::new(), "{command}");
        assert_eq!(plugin.commands.len(), 1);
    }
    let opt = "${setting:opt}";
    let verbose = "${input:verbose}";
    for (command, issue) in [
        (
            r#""command":"cc","args":["-x${setting:opt}"]"#,
            whole(opt).index(0).at("args"),
        ),
        (
            r#""command":"cc \"${setting:opt}\"""#,
            whole(opt).at("command"),
        ),
        (
            r#""command":"cc -${setting:opt}""#,
            whole(opt).at("command"),
        ),
        (
            r#""command":"sh -c 'cc ${input:verbose}'""#,
            whole(verbose).at("command"),
        ),
        (
            r#""command":"cc \\${setting:opt}""#,
            shell_text(r"\\").at("command"),
        ),
        (
            r#""command":"cc a\\ ${setting:opt}""#,
            shell_text(r"\\").at("command"),
        ),
        (
            r#""command":"cc a` ${setting:opt}""#,
            shell_text("`").at("command"),
        ),
        (
            r#""command":"${setting:opt}","shell":false"#,
            whole(opt).at("command"),
        ),
        (
            r#""command":"cc","cwd":"${setting:opt}""#,
            whole(opt).at("cwd"),
        ),
        (
            r#""command":"cc","env":{"V":"${input:verbose}"}"#,
            whole(verbose).at("V").at("env"),
        ),
    ] {
        let plugin = parse(&format!(
            r#"{{"id":"c","title":"C","in":"terminal",{command}}}"#
        ));
        assert!(plugin.commands.is_empty(), "{command}");
        assert_eq!(plugin.problems, [expect::named("commands", 1, "c", issue)]);
    }
    let open = r#"{"id":"c","title":"C","in":"background","command":"cc",
        "output":{"to":"open","path":"out/${setting:opt}.txt"}}"#;
    let issue = whole(opt).at("path").at("output");
    assert_eq!(
        parse(open).problems,
        [expect::named("commands", 1, "c", issue)]
    );

    let text = format!(
        r#"{{"id":"acme.cc","name":"CC","version":"1.0.0","winc":">=0.2.0",
        "permissions":["process"],"contributes":{{"settings":[{SETTINGS}],
        "languageServers":[{{"language":"c","command":"clangd ${{setting:opt}}"}}]}}}}"#
    );
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    let issue = whole(opt).at("command");
    assert_eq!(
        plugin.problems,
        [expect::named("languageServers", 1, "c", issue)]
    );
    let inputs = r#"{"key":"t","title":"T","type":"text","default":"-${setting:opt}"}"#;
    let plugin = Plugin::parse(&manifest("[]", SETTINGS, inputs, ""), "0.2.500").unwrap();
    let issue = whole(opt).at("default");
    assert_eq!(plugin.problems, [expect::named("inputs", 1, "t", issue)]);

    // 问题标出参数中的引用本身。
    let text = manifest(
        r#"["process"]"#,
        SETTINGS,
        "",
        r#"{"id":"c","title":"C","in":"terminal","command":"cc","args":["-x${setting:opt}"]}"#,
    );
    let problems = check(&text, "0.2.500");
    let line = text.lines().nth(problems[0].start.line).unwrap();
    let start: String = line.chars().skip(problems[0].start.column).collect();
    assert!(start.starts_with(opt), "{start}");
}

#[test]
fn whole_arguments_follow_each_system_value() {
    let text = manifest(
        r#"["process"]"#,
        SETTINGS,
        INPUTS,
        r#"{"id":"c","title":"C","in":"terminal","shell":false,"command":"cc",
          "args":{"windows":["/O2","${input:verbose}"],"default":["${setting:opt}","x"]}}"#,
    );
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    assert_eq!(plugin.problems, Vec::<String>::new());
    let mut args: Vec<_> = (plugin.commands.iter())
        .map(|command| command.run.args.clone())
        .collect();
    args.sort();
    assert_eq!(
        args,
        [vec!["${setting:opt}", "x"], vec!["/O2", "${input:verbose}"]]
    );
    let bad = text.replace(r#""${input:verbose}"]"#, r#""-${input:verbose}"]"#);
    let plugin = Plugin::parse(&bad, "0.2.500").unwrap();
    assert!(plugin.commands.is_empty());
    let issue = whole("${input:verbose}").index(1).at("windows").at("args");
    assert_eq!(plugin.problems, [expect::named("commands", 1, "c", issue)]);
}

#[test]
fn flag_arguments_never_satisfy_a_permission_prefix() {
    let permissions = r#"[{"kind":"process","command":"tool","args":["--safe"]},
        {"kind":"process","command":"cc"}]"#;
    let boolean = r#"{"key":"mode","title":"Mode","type":"boolean","default":true,
        "flag":"--safe","offFlag":"--unsafe"}"#;
    let flags = r#"{"key":"mode","title":"Mode","type":"flags","default":["--safe"],
        "options":["--safe","--unsafe"]}"#;
    for (settings, on) in [(boolean, Json::Bool(true)), (flags, strings(&["--safe"]))] {
        let parse = |command: &str| {
            let command = format!(r#"{{"id":"c","title":"C","in":"terminal",{command}}}"#);
            Plugin::parse(&manifest(permissions, settings, "", &command), "0.2.500").unwrap()
        };
        let line = r#""command":"tool","shell":false,"args":["--safe","${setting:mode}"]"#;
        assert_eq!(parse(line).problems, Vec::<String>::new(), "{settings}");
        // 开关与多选的参数不算作权限要求的开头参数，即使展开后与之相同。
        let plugin = parse(r#""command":"tool","shell":false,"args":["${setting:mode}","x"]"#);
        let safe = Some(vec!["--safe".to_owned()]);
        assert_eq!(plugin.settings[0].arguments(&on), safe, "{settings}");
        let start = vec!["--safe".to_owned()];
        let issue = Issue::from(Reason::InvocationArgs("tool".to_owned(), start)).at("command");
        let expected = [expect::named("commands", 1, "c", issue)];
        assert_eq!(plugin.problems, expected, "{settings}");
        let line = r#""command":"cc ${setting:mode} a.c""#;
        assert_eq!(parse(line).problems, Vec::<String>::new(), "{settings}");
        // 位于开头的开关或多选可能展开为空，使后面的词成为程序，只有 `process` 权限能覆盖。
        let plugin = parse(r#""command":"${setting:mode} cc a.c""#);
        let issue = Issue::from(Reason::UncoveredLine).at("command");
        let expected = [expect::named("commands", 1, "c", issue)];
        assert_eq!(plugin.problems, expected, "{settings}");
    }
}

#[test]
fn an_empty_choice_drops_only_whole_arguments() {
    let settings = r#"{"key":"std","title":"Std","type":"choice","default":"",
        "options":["","c11"],"optionLabels":["Default","C11"]}"#;
    let inputs = r#"{"key":"arch","title":"Arch","type":"choice","options":["x86",""]}"#;
    let commands = r#"{"id":"c","title":"C","in":"terminal","command":"cc ${setting:std}",
        "args":["${setting:std}","-std=${setting:std}"],"env":{"STD":"${setting:std}"}}"#;
    let text = manifest(r#"["process"]"#, settings, inputs, commands);
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    assert_eq!(plugin.problems, Vec::<String>::new());
    let empty = Json::String(String::new());
    assert_eq!(plugin.inputs[0].arguments(&empty), Some(Vec::new()));
    let std = &plugin.settings[0];
    assert_eq!(std.label_for(""), "Default");
    assert_eq!(std.arguments(&empty), Some(Vec::new()));
    assert_eq!(std.arguments(&Json::String("c11".to_owned())), None);
    assert!(!std.whole_only());
}

const LISTS: &str = r#"
    {"key":"warn","title":"Warn","type":"flags","default":["-Wextra","-Wall"],
     "options":["-Wall","-Wextra","-Werror"],"optionLabels":["All","Extra","Errors"]},
    {"key":"name","title":"Name","type":"string","default":"a"}"#;

const LIST_INPUTS: &str = r#"
    {"key":"extra","title":"Extra","type":"flags","default":"${setting:warn}",
     "options":["-Wall","-Wextra","-Werror"]},
    {"key":"more","title":"More","type":"flags","options":["-v","-q"]}"#;

/// 由不重复的字符串组成的 JSON 数组。
fn strings(items: &[&str]) -> Json {
    Json::Array(
        items
            .iter()
            .map(|item| Json::String((*item).to_owned()))
            .collect(),
    )
}

#[test]
fn flags_parse_and_expand_in_options_order() {
    let text = manifest("[]", LISTS, LIST_INPUTS, "");
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    assert_eq!(plugin.problems, Vec::<String>::new());
    let warn = &plugin.settings[0];
    assert_eq!(warn.kind, SettingType::Flags);
    assert_eq!(warn.default, strings(&["-Wall", "-Wextra"]));
    assert!(warn.whole_only());
    let picked = warn.arguments(&strings(&["-Werror", "-Wall"]));
    assert_eq!(picked, Some(vec!["-Wall".to_owned(), "-Werror".to_owned()]));
    assert_eq!(warn.arguments(&strings(&[])), Some(Vec::new()));
    assert!(warn.accepts(&strings(&["-Werror"])));
    assert!(!warn.accepts(&strings(&["-Wall", "-Wall"])));
    assert!(!warn.accepts(&strings(&["-Wnope"])));
    assert!(!warn.accepts(&Json::String("-Wall".to_owned())));

    let extra = &plugin.inputs[0];
    assert!(extra.whole_only());
    let setting = |_: &str| Some(r#"["-Werror"]"#.to_owned());
    let resolved = extra.resolve_default(setting, |text| text.to_owned());
    assert_eq!(resolved, Some(strings(&["-Werror"])));
    let more = &plugin.inputs[1];
    assert_eq!(more.default, None);
    assert_eq!(
        more.arguments(&strings(&["-q", "-v"])),
        Some(vec!["-v".into(), "-q".into()])
    );
}

#[test]
fn flags_reject_bad_options_defaults_and_conditions() {
    let many: Vec<String> = (0..=MAX_FLAG_ITEMS).map(|n| format!(r#""-{n}""#)).collect();
    let many = format!(r#""default":[],"options":[{}]"#, many.join(","));
    let options = |list: &str| format!(r#""default":[],"options":{list}"#);
    for (fields, issue) in [
        (
            r#""default":[]"#.to_owned(),
            Issue::from(Reason::Missing("options")),
        ),
        (options("[]"), Issue::from(Reason::Empty).at("options")),
        (
            many,
            Issue::from(Reason::TooMany(MAX_FLAG_ITEMS)).at("options"),
        ),
        (
            options(r#"["-a",""]"#),
            Issue::from(Reason::Empty).index(1).at("options"),
        ),
        (
            options(r#"["-a",3]"#),
            Issue::from(Reason::Type(Expected::String))
                .index(1)
                .at("options"),
        ),
        (
            options(r#"["-a","-a"]"#),
            Issue::from(Reason::Duplicate(r#""-a""#.to_owned()))
                .index(1)
                .at("options"),
        ),
        (
            options(r#"["-I${file:dir}"]"#),
            Issue::from(Reason::FlagVariable("${file:dir}".to_owned()))
                .index(0)
                .at("options"),
        ),
        (
            r#""options":["-a"]"#.to_owned(),
            Issue::from(Reason::Missing("default")),
        ),
        (
            r#""default":"-a","options":["-a"]"#.to_owned(),
            Issue::from(Reason::Type(Expected::Strings)).at("default"),
        ),
        (
            r#""default":["-b"],"options":["-a"]"#.to_owned(),
            Issue::from(Reason::NotAnOption(
                r#""-b""#.to_owned(),
                vec!["-a".to_owned()],
            ))
            .at("default"),
        ),
        (
            r#""default":["-a","-a"],"options":["-a"]"#.to_owned(),
            Issue::from(Reason::Duplicate(r#""-a""#.to_owned())).at("default"),
        ),
        (
            r#""default":[],"options":["-a"],"flag":"-x""#.to_owned(),
            Issue::from(Reason::NotForType("flags".to_owned())).at("flag"),
        ),
    ] {
        let settings = format!(r#"{{"key":"x","title":"X","type":"flags",{fields}}}"#);
        let plugin = Plugin::parse(&manifest("[]", &settings, "", ""), "0.2.500").unwrap();
        assert!(plugin.settings.is_empty(), "{fields}");
        assert_eq!(
            plugin.problems,
            [expect::named("settings", 1, "x", issue)],
            "{fields}"
        );
    }
    for (fields, issue) in [
        (
            r#""default":"${setting:name}""#,
            Issue::from(Reason::DefaultSetting("name".to_owned())).at("default"),
        ),
        (
            r#""default":["-z"]"#,
            Issue::from(Reason::NotAnOption(
                r#""-z""#.to_owned(),
                vec!["-a".to_owned()],
            ))
            .at("default"),
        ),
    ] {
        let inputs =
            format!(r#"{{"key":"x","title":"X","type":"flags","options":["-a"],{fields}}}"#);
        let plugin = Plugin::parse(&manifest("[]", LISTS, &inputs, ""), "0.2.500").unwrap();
        assert!(plugin.inputs.is_empty(), "{fields}");
        assert_eq!(
            plugin.problems,
            [expect::named("inputs", 1, "x", issue)],
            "{fields}"
        );
    }

    // 条件比较单个取值，读取多选的条件是清单错误。
    let condition = |key: &str| Issue::from(Reason::FlagsCondition(key.to_owned()));
    let commands = r#"{"id":"c","title":"C","in":"terminal","command":"cc",
        "when":{"settings":{"warn":["-Wall"]}}}"#;
    let plugin = Plugin::parse(&manifest(r#"["process"]"#, LISTS, "", commands), "0.2.500");
    let issue = condition("warn").at("warn").at("settings").at("when");
    let expected = expect::named("commands", 1, "c", issue);
    assert_eq!(plugin.unwrap().problems, [expected]);
    for key in ["warn", "extra"] {
        let text = format!(
            r#"{{"id":"acme.cc","name":"CC","version":"1.0.0","winc":">=0.2.0",
            "contributes":{{"settings":[{LISTS}],"inputs":[{LIST_INPUTS}],
            "dialogs":[{{"id":"main","title":"Main","fields":["warn","extra",
              {{"key":"name","when":{{"values":{{"{key}":["-Wall"]}}}}}}],
              "footer":{{"right":[{{"action":"apply"}}]}}}}]}}}}"#
        );
        let plugin = Plugin::parse(&text, "0.2.500").unwrap();
        assert!(plugin.dialogs.is_empty(), "{key}");
        let issue = condition(key)
            .at(key)
            .at("values")
            .at("when")
            .index(2)
            .at("fields");
        assert_eq!(
            plugin.problems,
            [expect::named("dialogs", 1, "main", issue)],
            "{key}"
        );
    }
}

#[test]
fn flags_stand_alone_in_args_and_shell_words() {
    let parse = |command: &str| {
        let command = format!(r#"{{"id":"c","title":"C","in":"terminal",{command}}}"#);
        let text = manifest(r#"["process"]"#, LISTS, LIST_INPUTS, &command);
        Plugin::parse(&text, "0.2.500").unwrap()
    };
    for command in [
        r#""command":"cc","shell":false,"args":["${setting:warn}","${input:extra}","a.c"]"#,
        r#""command":"cc ${setting:warn} ${input:more} a.c""#,
    ] {
        let plugin = parse(command);
        assert_eq!(plugin.problems, Vec::<String>::new(), "{command}");
    }
    let warn = "${setting:warn}";
    let extra = "${input:extra}";
    for (command, issue) in [
        (
            r#""command":"cc","args":["-x${setting:warn}"]"#,
            whole(warn).index(0).at("args"),
        ),
        (
            r#""command":"cc '${input:extra}'""#,
            whole(extra).at("command"),
        ),
        (
            r#""command":"cc","env":{"W":"${setting:warn}"}"#,
            whole(warn).at("W").at("env"),
        ),
        (
            r#""command":"cc","cwd":"${input:extra}""#,
            whole(extra).at("cwd"),
        ),
    ] {
        let plugin = parse(command);
        assert!(plugin.commands.is_empty(), "{command}");
        assert_eq!(
            plugin.problems,
            [expect::named("commands", 1, "c", issue)],
            "{command}"
        );
    }
}
