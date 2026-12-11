//! 命令行 `winc plugin new`、`winc plugin check`、`winc plugin pack` 与 `winc plugin import-vscode`
//! 的测试。

use std::ffi::OsString;

use winc_backend::fs;
use winc_preview::zip::Archive;

use super::*;
use crate::app::plugins::{MAX_OVERVIEW_BYTES, run_command};
use crate::cli::plugin::Command;

/// 执行子命令，返回退出码、标准输出与标准错误的文字。
fn run(command: &Command) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_command(command, &mut out, &mut err);
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (code, text(out), text(err))
}

#[test]
fn plugin_check_locates_problems_in_every_file_and_sets_the_exit_code() {
    let dir = search_folder("plugin-cli-check");
    let folder = dir.join("acme.check");
    fs::create_dir_all(folder.join("themes")).unwrap();
    fs::create_dir_all(folder.join("snippets")).unwrap();
    let manifest = r#"{
  "id": "acme.check", "name": "Check", "version": "1.0.0", "winc": ">=0.2.0",
  "colour": "blue",
  "contributes": {
    "themes": ["themes/night.json"],
    "snippets": [{"language": "rust", "path": "snippets/rust.json"}],
    "languages": [{"id": "acme-lang", "grammar": "acme.syntax"}]
  }
}"#;
    fs::write(folder.join("plugin.json"), manifest.as_bytes()).unwrap();
    fs::write(folder.join("themes/night.json"), br#"{"base": "nope"}"#).unwrap();
    fs::write(folder.join("snippets/rust.json"), b"{\n  \"a\": {\n").unwrap();
    // 规则能解析但无法编译，窗口只在后台编译时发现。
    let grammar = "language acme-lang\nmode code\n  /n(?=a)/ keyword\n";
    fs::write(folder.join("acme.syntax"), grammar.as_bytes()).unwrap();

    let check = Command::Check {
        folder: Some(folder.clone()),
    };
    let (code, out, err) = run(&check);
    assert_eq!((code, err.as_str()), (1, ""));
    let path = |file: &str| folder.join(file).display().to_string();
    let (error, warning) = (t!("cmd-cli-plugin-error"), t!("cmd-cli-plugin-warning"));
    let lines: Vec<&str> = out.lines().collect();
    let colour = winc_config::plugin::authoring::check(manifest, winc_version::VERSION)
        .into_iter()
        .find(|problem| problem.message.contains("colour"))
        .unwrap()
        .message;
    let expected = [
        format!("{}:3:3: {warning}: {colour}", path("plugin.json")),
        format!(
            "{}: {warning}: {}",
            path("themes/night.json"),
            t!("config-custom-theme-unknown-base", value = "nope")
        ),
        format!(
            "{}:3:1: {error}: {}",
            path("snippets/rust.json"),
            t!(
                "settings-plugin-snippet-problem",
                problem = t!("settings-plugin-snippet-json")
            )
        ),
    ];
    assert_eq!(lines.len(), 5, "{out}");
    assert_eq!(lines[..2], expected[..2], "{out}");
    let compile = format!("{}:3:1: {error}: ", path("acme.syntax"));
    assert!(lines[2].starts_with(&compile), "{out}");
    assert_eq!(lines[3], expected[2], "{out}");
    let summary = t!("cmd-cli-plugin-summary", errors = 2, warnings = 2);
    assert_eq!(lines[4], summary);

    // 只剩警告时退出码为 0。
    fs::write(folder.join("snippets/rust.json"), b"{}").unwrap();
    let grammar = "language acme-lang\nmode code\n  /name/ keyword\n";
    fs::write(folder.join("acme.syntax"), grammar.as_bytes()).unwrap();
    let (code, out, _) = run(&check);
    assert_eq!(code, 0, "{out}");
    let summary = t!("cmd-cli-plugin-summary", errors = 0, warnings = 2);
    assert_eq!(out.lines().last(), Some(summary.as_str()));

    // 目录无法读取时退出码为 2，原因写到标准错误。
    let missing = Command::Check {
        folder: Some(dir.join("missing")),
    };
    let (code, out, err) = run(&missing);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(
        err.contains(&dir.join("missing").display().to_string()),
        "{err}"
    );
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_check_reports_each_plugin_of_a_folder_and_pack_refuses_it() {
    let dir = search_folder("plugin-cli-several");
    let folder = dir.join("bundle");
    let manifests = [
        (
            "a",
            r#"{"id": "acme.a", "name": "A", "version": "1.0.0", "winc": ">=0.2.0", "colour": 1}"#,
        ),
        ("b", r#"{"id": "acme.b", "name": "B", "version": "one"}"#),
        (".hidden", "{"),
    ];
    for (name, text) in manifests {
        fs::create_dir_all(folder.join(name)).unwrap();
        fs::write(folder.join(name).join("plugin.json"), text.as_bytes()).unwrap();
    }

    // 每个插件的问题与单独检查它时相同，写在注明其目录的一行之下，最后一行汇总全部插件。
    let single = |name: &str| {
        let (code, out, _) = run(&Command::Check {
            folder: Some(folder.join(name)),
        });
        let lines: Vec<&str> = out.lines().collect();
        let body: Vec<String> = lines[..lines.len() - 1]
            .iter()
            .map(|line| (*line).to_owned())
            .collect();
        (code, body)
    };
    let ((code_a, body_a), (code_b, body_b)) = (single("a"), single("b"));
    assert_eq!((code_a, code_b), (0, 1));
    let count = |severity: &str| {
        let mark = format!(": {severity}: ");
        (body_a.iter().chain(&body_b))
            .filter(|line| line.contains(&mark))
            .count()
    };
    let (errors, warnings) = (
        count(t!("cmd-cli-plugin-error")),
        count(t!("cmd-cli-plugin-warning")),
    );
    assert!(errors > 0 && warnings > 0);
    let header = |name: &str| {
        let path = folder.join(name).display().to_string();
        t!("cmd-cli-plugin-checking", path = path)
    };
    let mut expected = vec![header("a")];
    expected.extend(body_a);
    expected.push(header("b"));
    expected.extend(body_b);
    expected.push(t!(
        "cmd-cli-plugin-summary",
        errors = errors,
        warnings = warnings
    ));
    let (code, out, err) = run(&Command::Check {
        folder: Some(folder.clone()),
    });
    assert_eq!((code, err.as_str()), (1, ""));
    assert_eq!(out.lines().collect::<Vec<_>>(), expected);

    // 一个压缩包只含一个插件，含有多个插件的目录不打包。
    let output = dir.join("bundle.zip");
    let (code, out, err) = run(&Command::Pack {
        folder: Some(folder),
        output: Some(output.clone()),
    });
    assert_eq!((code, out.as_str()), (1, ""));
    assert_eq!(err.trim_end(), t!("cmd-cli-plugin-pack-several"));
    assert!(!fs::exists(output));
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_pack_is_reproducible_and_installs_through_the_installer() {
    let dir = search_folder("plugin-cli-pack");
    let root = dir.join("plugins");
    let folder = dir.join("work");
    fs::create_dir_all(folder.join("themes")).unwrap();
    fs::create_dir_all(folder.join("locales")).unwrap();
    let manifest = r#"{
  "id": "acme.pack", "name": "%name%", "version": "1.2.0", "winc": ">=0.2.0",
  "contributes": {"themes": ["themes/night.json"]}
}"#;
    for (file, text) in [
        ("plugin.json", manifest),
        (
            "themes/night.json",
            r#"{"name": "Night", "base": "winc-night"}"#,
        ),
        ("themes/unused.json", "{}"),
        ("locales/en-US.json", r#"{"name": "Acme Pack"}"#),
        ("locales/notes.txt", "not a locale"),
        ("README.md", "readme"),
        ("Overview.md", "intro"),
        ("LICENSE", "license"),
        ("notes.txt", "notes"),
        (".env", "secret"),
    ] {
        fs::write(folder.join(file), text.as_bytes()).unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("a.txt"), folder.join("CHANGELOG.md")).unwrap();
    // 清单引用之外的文件中只有说明文件进包，用其中一个检查可执行位的往返。
    #[cfg(unix)]
    set_mode(&folder.join("README.md"), 0o755);

    let pack = |name: &str| {
        let output = dir.join(name);
        let command = Command::Pack {
            folder: Some(folder.clone()),
            output: Some(output.clone()),
        };
        let (code, out, err) = run(&command);
        assert_eq!((code, err.as_str()), (0, ""), "{out}");
        fs::read(output).unwrap()
    };
    let bytes = pack("first.zip");
    assert_eq!(bytes, pack("second.zip"));
    let zip = Archive::open(&bytes).unwrap();
    let names: Vec<&str> = zip.names().collect();
    assert_eq!(
        names,
        [
            "LICENSE",
            "Overview.md",
            "README.md",
            "locales/en-US.json",
            "plugin.json",
            "themes/night.json"
        ]
    );

    // 经设置页面的安装过程安装压缩包，安装后的插件读取时没有问题。
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    let load = |root: &Path| Arc::new(PluginCatalog::load(root.to_path_buf(), &[], || true));
    app.receive_plugins(Some(load(&root)));
    app.prepare_plugin(dir.join("first.zip"), true);
    let installed = root.join("acme.pack");
    for name in names {
        let source = fs::read(folder.join(name)).unwrap();
        assert_eq!(fs::read(installed.join(name)).unwrap(), source, "{name}");
    }
    #[cfg(unix)]
    for (name, executable) in [("README.md", true), ("LICENSE", false)] {
        let mode = fs::symlink_metadata(installed.join(name)).unwrap().unix;
        assert_eq!(mode.unwrap().mode & 0o100 != 0, executable, "{name}");
    }
    app.receive_plugins(Some(load(&root)));
    assert_eq!(app.plugin_row(0).unwrap().0, "Acme Pack");
    let problems = &app.settings.listed.plugin_details_page[0].problems;
    assert!(problems.is_empty(), "{problems:?}");

    // 介绍超过 64 KiB 时检查报告错误，也不打包。
    let big = vec![b'#'; MAX_OVERVIEW_BYTES as usize + 1];
    fs::write(folder.join("Overview.md"), &big).unwrap();
    let (code, out, _) = run(&Command::Check {
        folder: Some(folder.clone()),
    });
    assert_eq!(code, 1);
    let line = format!(
        "{}: {}: {}",
        folder.join("Overview.md").display(),
        t!("cmd-cli-plugin-error"),
        t!("cmd-cli-plugin-overview-too-large")
    );
    assert!(out.lines().any(|text| text == line), "{out}");
    fs::write(folder.join("Overview.md"), b"intro").unwrap();

    // 超过 1 MiB 的清单不读入，检查直接报告。
    let padded = format!("{manifest}{}", " ".repeat(1 << 20));
    fs::write(folder.join("plugin.json"), padded.as_bytes()).unwrap();
    let (code, out, _) = run(&Command::Check {
        folder: Some(folder.clone()),
    });
    assert_eq!(code, 1);
    assert!(
        out.contains(t!("settings-plugin-manifest-too-large")),
        "{out}"
    );
    fs::write(folder.join("plugin.json"), manifest.as_bytes()).unwrap();

    // 清单引用的文件位于符号链接之后时不打包，即使链接指向插件目录之内。
    #[cfg(unix)]
    {
        fs::rename(folder.join("themes"), folder.join("styles")).unwrap();
        std::os::unix::fs::symlink(folder.join("styles"), folder.join("themes")).unwrap();
        let command = Command::Pack {
            folder: Some(folder.clone()),
            output: Some(dir.join("third.zip")),
        };
        let (code, _, err) = run(&command);
        assert_eq!(code, 1);
        let refused = t!("cmd-cli-plugin-pack-unpackable", file = "themes/night.json");
        assert_eq!(err.trim_end(), refused);
        assert!(!fs::exists(dir.join("third.zip")));
    }
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_import_vscode_converts_snippets_languages_and_themes_into_a_valid_plugin() {
    let dir = search_folder("plugin-cli-import");
    let folder = dir.join("ext");
    fs::create_dir_all(folder.join("snippets")).unwrap();
    fs::create_dir_all(folder.join("themes")).unwrap();
    let manifest = r#"{
  "name": "Acme-Lang", "publisher": "Acme", "displayName": "%display%", "version": "1.4.2",
  "contributes": {
    "languages": [
      {"id": "acmelang", "aliases": ["Acme"], "extensions": [".acme"],
       "configuration": "./language-configuration.json"},
      {"id": "shellscript", "extensions": [".acmesh"]}
    ],
    "snippets": [{"language": "acmelang", "path": "./snippets/acme.json"}],
    "themes": [{"label": "Acme Night", "uiTheme": "vs-dark", "path": "./themes/night.json"}],
    "grammars": [{"language": "acmelang", "path": "./acme.tmLanguage.json"}]
  }
}"#;
    let configuration = r#"{
  // 注释
  "comments": {"lineComment": "//", "blockComment": ["/*", "*/"]},
  "brackets": [["{", "}"]],
  "autoClosingPairs": [{"open": "'", "close": "'"}],
  "indentationRules": {"increaseIndentPattern": "^.*:\\s*$"},
}"#;
    let snippets = r#"{
  "Function": {"prefix": "fn", "body": ["fn ${1:name}() {", "\t$0", "}"]},
  "Upper": {"prefix": "up", "body": "${1/(.*)/${1:/upcase}/u}"}
}"#;
    let theme = r##"{
  "colors": {"editor.background": "#202020", "editor.selectionBackground": "#FFFFFF80"},
  "tokenColors": [
    {"scope": ["keyword", "storage.type"], "settings": {"foreground": "#BB9AF7"}},
    {"scope": "keyword.control", "settings": {"foreground": "#FF79C6"}}
  ]
}"##;
    for (file, text) in [
        ("package.json", manifest),
        ("package.nls.json", r#"{"display": "Acme Language"}"#),
        ("language-configuration.json", configuration),
        ("snippets/acme.json", snippets),
        ("themes/night.json", theme),
    ] {
        fs::write(folder.join(file), text.as_bytes()).unwrap();
    }

    let output = dir.join("out");
    let import = Command::ImportVscode {
        folder: folder.clone(),
        output: Some(output.clone()),
    };
    let (code, out, err) = run(&import);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let skipped = t!(
        "cmd-cli-plugin-import-snippet-syntax",
        name = "Upper",
        file = "snippets/acme.json"
    );
    assert!(out.lines().any(|line| line == skipped), "{out}");
    let unconverted = t!("cmd-cli-plugin-import-not-converted", items = "grammars");
    assert!(out.lines().any(|line| line == unconverted), "{out}");
    let summary = t!("cmd-cli-plugin-summary", errors = 0, warnings = 0);
    assert_eq!(out.lines().last(), Some(summary.as_str()));

    let read = |file: &str| fs::read_to_string(output.join(file)).unwrap();
    let plugin =
        winc_config::plugin::Plugin::parse(&read("plugin.json"), winc_version::VERSION).unwrap();
    assert_eq!(
        (plugin.id.as_str(), plugin.name.as_str()),
        ("acme.acme-lang", "Acme Language")
    );
    let language = &plugin.definitions[0].definition;
    assert_eq!(
        (language.id.as_str(), language.name.as_str()),
        ("acmelang", "Acme")
    );
    assert_eq!(language.line_comments, ["//"]);
    assert_eq!(language.block_comments, [("/*".into(), "*/".into())]);
    assert_eq!(language.indent_after, ['{', ':']);
    assert!(language.single_quotes && !language.backticks);
    assert_eq!(plugin.languages[0].language, "shell");
    let snippet_file = plugin.snippets[0].path.to_string_lossy().into_owned();
    assert_eq!(plugin.snippets[0].language, "acmelang");
    assert!(read(&snippet_file).contains("\"Function\""));
    assert!(!read(&snippet_file).contains("\"Upper\""));
    // 半透明的选区叠在编辑区背景上，关键字取更具体的 `keyword.control`。
    let theme = read(&plugin.themes[0].to_string_lossy());
    for expected in [
        r##""card": "#202020""##,
        r##""selection": "#909090""##,
        r##""keyword": "#FF79C6""##,
        r#""dark": true"#,
    ] {
        assert!(theme.contains(expected), "{expected}: {theme}");
    }

    // 输出目录不为空时不写入，退出码为 2。
    let (code, _, err) = run(&import);
    assert_eq!(code, 2);
    let path = output.display().to_string();
    let occupied = t!("cmd-cli-plugin-import-occupied", path = path);
    assert_eq!(err.trim_end(), occupied);
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_new_writes_a_clean_plugin_named_after_its_id() {
    let dir = search_folder("plugin-cli-new");
    let folder = dir.join("tools");
    let parse = |args: &[&str]| {
        let args = ["plugin", "new"].iter().chain(args).map(OsString::from);
        crate::cli::plugin::parse(args.collect::<Vec<_>>()).unwrap()
    };
    assert!(parse(&[]).is_err());
    assert!(parse(&["Acme Tools"]).is_err());
    let output = folder.to_string_lossy().into_owned();
    let command = parse(&["acme.zig-tools", "-o", &output]).unwrap();

    let (code, out, err) = run(&command);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let summary = t!("cmd-cli-plugin-summary", errors = 0, warnings = 0);
    assert_eq!(out.lines().last(), Some(summary.as_str()));
    let locale = fs::read_to_string(folder.join("locales/en-US.json")).unwrap();
    assert!(locale.contains(r#""plugin.name": "Zig Tools""#), "{locale}");
    for file in [
        "locales/zh-CN.json",
        "icons/git-status.svg",
        "OVERVIEW.md",
        "CHANGELOG.md",
    ] {
        assert!(folder.join(file).exists(), "{file}");
    }

    // 目录不为空时不覆盖。
    let (code, _, err) = run(&command);
    assert_eq!(code, 2);
    assert!(!err.is_empty());
    delete_for_test(&dir).unwrap();
}

#[cfg(unix)]
#[allow(clippy::disallowed_methods, reason = "只修改本机临时目录")]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}
