//! 监视模式的解码、监视范围和变化通知的编码。

use super::*;

/// 用 `json` 中的 `FileSystemWatcher` 解码一条模式，服务器根目录为 `/work`。
fn rule(json: &str) -> Rule {
    Rule::parse(Value::parse(json).unwrap(), Path::new("/work")).unwrap()
}

/// 相对模式以根目录为起点，`*` 不跨目录，`**` 跨任意层。
#[test]
fn relative_patterns_start_at_the_root() {
    let rs = rule(r#"{"globPattern":"**/*.rs"}"#);
    assert_eq!(rs.base, Path::new("/work"));
    assert!(rs.recursive);
    assert!(rs.matches(Path::new("/work/a.rs")));
    assert!(rs.matches(Path::new("/work/src/deep/b.rs")));
    assert!(!rs.matches(Path::new("/other/a.rs")));
    assert!(!rs.matches(Path::new("/work/a.rsx")));

    let top = rule(r#"{"globPattern":"*.toml"}"#);
    assert!(!top.recursive);
    assert!(top.matches(Path::new("/work/Cargo.toml")));
    assert!(!top.matches(Path::new("/work/crate/Cargo.toml")));
}

/// 绝对模式取不含通配符的前几段为起点；全是字面量时起点是文件所在的目录。
#[test]
fn absolute_patterns_split_off_their_literal_directory() {
    let cargo = rule(r#"{"globPattern":"/elsewhere/crate/**/Cargo.{toml,lock}"}"#);
    assert_eq!(cargo.base, Path::new("/elsewhere/crate"));
    assert!(cargo.recursive);
    assert!(cargo.matches(Path::new("/elsewhere/crate/sub/Cargo.lock")));
    assert!(!cargo.matches(Path::new("/elsewhere/crate/sub/Cargo.json")));

    let file = rule(r#"{"globPattern":"/home/me/.config/tool.toml"}"#);
    assert_eq!(file.base, Path::new("/home/me/.config"));
    assert!(!file.recursive);
    assert!(file.matches(Path::new("/home/me/.config/tool.toml")));

    let everything = rule(r#"{"globPattern":"/**/*.py"}"#);
    assert_eq!(everything.base, Path::new("/"));
}

/// 相对模式对象的起点可以是 URI，也可以是工作区目录对象；`kind` 缺省时报告全部三类。
#[test]
fn relative_pattern_objects_and_kinds() {
    let uri = rule(r#"{"globPattern":{"baseUri":"file:///work/sub","pattern":"*.go"},"kind":4}"#);
    assert_eq!(uri.base, Path::new("/work/sub"));
    assert_eq!(uri.kinds, DELETE);
    let folder = rule(
        r#"{"globPattern":{"baseUri":{"uri":"file:///work","name":"work"},"pattern":"go.mod"}}"#,
    );
    assert_eq!(folder.base, Path::new("/work"));
    assert_eq!(folder.kinds, CREATE | CHANGE | DELETE);
}

/// 被递归监视覆盖的目录不再单独监视；根目录的上级目录只监视这一层。
#[test]
fn the_plan_drops_covered_directories_and_never_recurses_above_the_root() {
    let rules = vec![(
        "w".to_owned(),
        vec![
            rule(r#"{"globPattern":"**/*.rs"}"#),
            rule(r#"{"globPattern":"src/*.rs"}"#),
            rule(r#"{"globPattern":"/work/sub/**/*.toml"}"#),
            rule(r#"{"globPattern":"/elsewhere/**/*.rs"}"#),
            rule(r#"{"globPattern":"/**/*.rs"}"#),
        ],
    )];
    assert_eq!(
        plan(&rules, &[PathBuf::from("/work")]),
        [
            (PathBuf::from("/"), false),
            (PathBuf::from("/elsewhere"), true),
            (PathBuf::from("/work"), true),
        ]
    );

    let second = PathBuf::from("/other");
    let patterns = [(
        "w".to_owned(),
        vec![
            rule(r#"{"globPattern":"/**/*.rs"}"#),
            rule(r#"{"globPattern":"**/*.rs"}"#),
            Rule {
                base: second.clone(),
                ..rule(r#"{"globPattern":"**/*.rs"}"#)
            },
        ],
    )];
    assert_eq!(
        plan(&patterns, &[PathBuf::from("/work"), second.clone()]),
        [
            (PathBuf::from("/"), false),
            (second, true),
            (PathBuf::from("/work"), true)
        ]
    );
}

/// 不存在的文件记为删除，新建或改名到这里的记为新建，其余记为修改；不匹配的路径和类型不报告。
#[test]
fn changes_are_classified_by_what_is_on_disk() {
    let dir = std::env::temp_dir().join(format!("winc-lsp-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (created, changed, gone, other) = (
        dir.join("new.rs"),
        dir.join("old.rs"),
        dir.join("gone.rs"),
        dir.join("notes.txt"),
    );
    for path in [&created, &changed, &other] {
        std::fs::write(path, "").unwrap();
    }
    let watcher = format!(r#"{{"globPattern":"{}/*.rs","kind":7}}"#, dir.display());
    let rules = Rules {
        registered: vec![(
            "w".into(),
            vec![Rule::parse(Value::parse(&watcher).unwrap(), &dir).unwrap()],
        )],
        roots: Vec::new(),
        watched: Vec::new(),
    };
    let batch = Batch {
        paths: HashMap::from([
            (created.clone(), true),
            (changed.clone(), false),
            (gone.clone(), true),
            (other.clone(), true),
        ]),
        lost: false,
    };
    let message = notification(&rules, batch).unwrap();
    let uri = |path: &Path| crate::file_uri(path).unwrap();
    assert_eq!(
        message,
        format!(
            r#"{{"jsonrpc":"2.0","method":"workspace/didChangeWatchedFiles","params":{{"changes":[{{"uri":"{}","type":3}},{{"uri":"{}","type":1}},{{"uri":"{}","type":2}}]}}}}"#,
            uri(&gone),
            uri(&created),
            uri(&changed),
        )
    );

    // 只要删除时，修改和新建都不报告。
    let rules = Rules {
        registered: vec![(
            "w".into(),
            vec![Rule {
                kinds: DELETE,
                ..rules.registered[0].1[0].clone()
            }],
        )],
        roots: Vec::new(),
        watched: Vec::new(),
    };
    let batch = Batch {
        paths: HashMap::from([(changed.clone(), false)]),
        lost: false,
    };
    assert_eq!(notification(&rules, batch), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 系统按真实路径报告的变化换回模式中写的路径。
#[test]
fn real_paths_are_reported_under_the_written_directory() {
    let rules = Rules {
        registered: Vec::new(),
        roots: Vec::new(),
        watched: vec![Watched {
            base: PathBuf::from("/tmp/work"),
            real: Some(PathBuf::from("/private/tmp/work")),
            recursive: true,
        }],
    };
    assert_eq!(
        rules.local(PathBuf::from("/private/tmp/work/src/a.rs")),
        Path::new("/tmp/work/src/a.rs")
    );
    assert_eq!(
        rules.local(PathBuf::from("/else/a.rs")),
        Path::new("/else/a.rs")
    );
}
