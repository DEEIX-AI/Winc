//! [`files_exclude`](super) 的测试：规则生成、保留注释的文本编辑、位置定位和项目配置写盘。

use super::*;
use crate::Config;

/// 解析结果文本中的 `files.exclude`，断言与预期完全一致。
fn assert_exclude(text: &str, expected: &[&str]) {
    let (config, problems) = Config::parse_at(Path::new(".winc/config.json"), text, true);
    assert!(problems.is_empty(), "{problems:?}");
    let expected = expected.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(config.unwrap().files_exclude, Some(expected));
}

/// 编辑并断言有改动，返回新文本。
fn edit(text: &str, add: &[&str], remove: &[&str]) -> String {
    let add = add.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let remove = remove.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let out = edit_files_exclude(text, &add, &remove).unwrap();
    assert!(out.is_some(), "应当有改动：{text}");
    let out = out.unwrap();
    assert!(Json::parse_jsonc(&out).is_some(), "结果须合法：{out}");
    out
}

/// 编辑并断言没有改动。
fn no_change(text: &str, add: &[&str], remove: &[&str]) {
    let add = add.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let remove = remove.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(edit_files_exclude(text, &add, &remove).unwrap(), None);
}

#[test]
fn exclude_pattern_anchors_paths_relative_to_root() {
    let root = Path::new("/proj");
    assert_eq!(
        exclude_pattern(root, Path::new("/proj/src/main.rs"), false).as_deref(),
        Some("/src/main.rs")
    );
    assert_eq!(
        exclude_pattern(root, Path::new("/proj/target/debug"), true).as_deref(),
        Some("/target/debug/")
    );
    assert_eq!(exclude_pattern(root, Path::new("/proj"), false), None);
    assert_eq!(exclude_pattern(root, Path::new("/other/a.rs"), false), None);
    assert_eq!(
        exclude_pattern(root, Path::new("/proj/a b/#c.md"), false).as_deref(),
        Some("/a b/#c.md")
    );
    assert_eq!(
        exclude_pattern(root, Path::new("/proj/!keep/[x].rs"), false).as_deref(),
        Some("/!keep/\\[x\\].rs")
    );
    assert_eq!(
        exclude_pattern(root, Path::new("/proj/a*b?.txt"), false).as_deref(),
        Some("/a\\*b\\?.txt")
    );
}

/// Windows 的反斜杠分隔符写成 `/`，文件名里的反斜杠转义成 `\\`。
#[cfg(windows)]
#[test]
fn exclude_pattern_uses_forward_slashes_on_windows() {
    let root = Path::new(r"C:\proj");
    assert_eq!(
        exclude_pattern(root, Path::new(r"C:\proj\src\main.rs"), false).as_deref(),
        Some("/src/main.rs")
    );
}

#[test]
fn adding_to_an_empty_object_creates_the_section_and_keeps_comments() {
    let text = "{\n  // 注释\n  \"format\": {\"onSave\": true}\n}";
    let out = edit(text, &["/target/"], &[]);
    assert!(out.contains("// 注释"), "{out}");
    assert!(out.contains(r#""format": {"onSave": true}"#), "{out}");
    assert_exclude(&out, &["/target/"]);
}

#[test]
fn adding_to_files_without_exclude_keeps_other_keys() {
    let text = "{\n  \"files\": {\n    \"trimTrailingWhitespace\": true\n  }\n}";
    let out = edit(text, &["/a", "/b"], &[]);
    assert!(out.contains(r#""trimTrailingWhitespace": true"#), "{out}");
    assert_exclude(&out, &["/a", "/b"]);
}

#[test]
fn appends_are_deduplicated_and_go_last_so_they_beat_negations() {
    let text = r#"{"files": {"exclude": ["*.log", "!keep.log"]}}"#;
    let out = edit(text, &["/build/", "*.log", "/build/", ""], &[]);
    assert_exclude(&out, &["*.log", "!keep.log", "/build/"]);
    // 新规则排在否定规则之后。
    let (keep, build) = (out.find("!keep.log").unwrap(), out.find("/build/").unwrap());
    assert!(keep < build, "{out}");
}

#[test]
fn removing_matches_exact_strings_only() {
    let text = r#"{"files": {"exclude": ["foo", "/foo", "*.log", "/foo/bar"]}}"#;
    let out = edit(text, &[], &["foo", "/foo"]);
    assert_exclude(&out, &["*.log", "/foo/bar"]);
    // 相似的通配与前缀不误删。
    let out = edit(&out, &[], &["/foo/bar", "*.log"]);
    assert_exclude(&out, &[]);
    assert!(out.contains("[]"), "{out}");
    no_change(&out, &[], &["foo"]);
}

#[test]
fn non_string_items_are_left_untouched() {
    let text = r#"{"files": {"exclude": ["a", 3, false]}}"#;
    let out = edit(text, &[], &["a"]);
    assert!(out.contains('3'), "{out}");
    assert!(out.contains("false"), "{out}");
    // 非字符串项会被配置读取器报告为问题并忽略，这里断言字符串部分精确匹配预期。
    let (config, problems) = Config::parse_at(Path::new(".winc/config.json"), &out, true);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert_eq!(config.unwrap().files_exclude, Some(Vec::new()));
}

#[test]
fn comments_in_the_array_survive_edits() {
    let text =
        "{\n  \"files\": {\n    \"exclude\": [\n      \"a\", // note\n      \"b\"\n    ]\n  }\n}";
    let out = edit(text, &["/c"], &["a"]);
    assert!(out.contains("// note"), "{out}");
    assert_exclude(&out, &["b", "/c"]);
    let out = edit(&out, &[], &["b", "/c"]);
    assert_exclude(&out, &[]);
}

#[test]
fn single_line_and_empty_arrays_are_supported() {
    let text = r#"{ "files": { "exclude": [ "a" ] } }"#;
    let out = edit(text, &["b"], &[]);
    assert_exclude(&out, &["a", "b"]);
    let text = r#"{"files": {"exclude": []}}"#;
    let out = edit(text, &["/x"], &[]);
    assert_exclude(&out, &["/x"]);
    no_change(r#"{"files": {"exclude": ["/x"]}}"#, &["/x"], &[]);
    no_change(r#"{"files": {"exclude": ["/x"]}}"#, &[], &["/y"]);
}

#[test]
fn malformed_inputs_are_rejected_without_output() {
    let cases: &[(&str, &[&str], &[&str])] = &[
        ("not json", &["/a"], &[]),
        ("[1]", &["/a"], &[]),
        (r#"{"files": 3}"#, &["/a"], &[]),
        (r#"{"files": {"exclude": "/a"}}"#, &["/a"], &[]),
        (r#"{"files": {"exclude": ["/a"]}"#, &["/b"], &[]),
    ];
    for &(text, add, remove) in cases {
        let add = add.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        let remove = remove.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        let error = edit_files_exclude(text, &add, &remove).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{text}");
    }
}

#[test]
fn span_selects_the_matching_element_or_falls_back() {
    let text = "{\n  \"files\": {\n    \"exclude\": [\"a\", \"/b\"]\n  }\n}";
    let span = files_exclude_span(text, Some("/b")).unwrap();
    assert_eq!(&text[span], r#""/b""#);
    // 找不到该字符串时回退到整个数组。
    let span = files_exclude_span(text, Some("missing")).unwrap();
    assert_eq!(&text[span], "[\"a\", \"/b\"]");
    let span = files_exclude_span(text, None).unwrap();
    assert_eq!(&text[span], "[\"a\", \"/b\"]");
    // 没有 exclude 时回退到 files 对象内部。
    let text = "{\n  \"files\": {\n  }\n}";
    let span = files_exclude_span(text, Some("/b")).unwrap();
    assert_eq!(span.clone().count(), 0);
    assert_eq!(&text[..span.start], "{\n  \"files\": {");
    // 什么都没有时回退到顶层 { 之后。
    let span = files_exclude_span("{}", Some("/b")).unwrap();
    assert_eq!(span, 1..1);
    assert_eq!(files_exclude_span("garbage", None), None);
}

#[test]
fn writing_creates_updates_and_never_clobbers_a_broken_file() {
    let unique = format!(
        "winc-files-exclude-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let dir = std::env::temp_dir().join(unique);
    let root = || dir.as_path();
    std::fs::create_dir_all(&dir).unwrap();

    // 文件不存在且没有要加的规则时不写盘。
    assert!(!write_project_files_exclude(root(), &[], &["/a".into()]).unwrap());
    assert!(!crate::project_config_path(root()).exists());

    // 新建 .winc/config.json。
    assert!(write_project_files_exclude(root(), &["/target/".into()], &[]).unwrap());
    let text = std::fs::read_to_string(crate::project_config_path(root())).unwrap();
    assert_exclude(&text, &["/target/"]);

    // 二次追加与移除。
    assert!(write_project_files_exclude(root(), &["/out/".into()], &[]).unwrap());
    assert!(write_project_files_exclude(root(), &[], &["/target/".into()]).unwrap());
    let text = std::fs::read_to_string(crate::project_config_path(root())).unwrap();
    assert_exclude(&text, &["/out/"]);

    // 无变化时不写盘。
    assert!(!write_project_files_exclude(root(), &["/out/".into()], &[]).unwrap());

    // 文件损坏时报错且不覆盖原文件。
    let path = crate::project_config_path(root());
    std::fs::write(&path, r#"{"files": {"exclude": 3}}"#).unwrap();
    assert!(write_project_files_exclude(root(), &["/x".into()], &[]).is_err());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        r#"{"files": {"exclude": 3}}"#
    );

    std::fs::remove_dir_all(&dir).unwrap();
}
