//! 内置服务器选择、工作区查找和本机文件 URI 的测试。

use super::*;

/// 在临时目录中创建样本目录树：以 `/` 结尾的项为目录，其余为空文件。
///
/// 测试把返回的目录作为主目录传入，查找不会越出样本，结果不受测试机上级目录中的文件影响。
fn sample_tree(name: &str, entries: &[&str]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("winc-lsp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for entry in entries {
        let path = dir.join(entry);
        if entry.ends_with('/') {
            std::fs::create_dir_all(path).unwrap();
        } else {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
    }
    dir
}

/// Cargo 工作区的成员共用工作区根目录；打开的文件夹限定查找范围。
#[test]
fn workspace_members_resolve_to_the_workspace_root() {
    let dir = sample_tree(
        "workspace",
        &[
            "ws/Cargo.toml",
            "ws/crates/app/Cargo.toml",
            "ws/crates/app/src/main.rs",
            "ws/crates/core/Cargo.toml",
            "ws/crates/core/src/lib.rs",
        ],
    );
    let homes = [dir.clone()];
    let ws = dir.join("ws");
    std::fs::write(
        ws.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\n",
    )
    .unwrap();
    let app = ws.join("crates/app/src/main.rs");
    let core = ws.join("crates/core/src/lib.rs");
    assert_eq!(
        root_for(&app, "rust", None, &homes, RootFs::LOCAL),
        Some(ws.clone())
    );
    assert_eq!(
        root_for(&core, "rust", None, &homes, RootFs::LOCAL),
        Some(ws.clone())
    );
    assert_eq!(
        root_for(&core, "rust", Some(&ws), &homes, RootFs::LOCAL),
        Some(ws.clone())
    );
    // 只打开一个成员时，查找止于该文件夹。
    let member = ws.join("crates/core");
    assert_eq!(
        root_for(&core, "rust", Some(&member), &homes, RootFs::LOCAL),
        Some(member.clone())
    );
    // 不包含该文件的文件夹不限定范围。
    assert_eq!(
        root_for(&app, "rust", Some(&member), &homes, RootFs::LOCAL),
        Some(ws)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// 工作区的 `exclude` 中列出的包不属于该工作区，以包自己的目录为根。
#[test]
fn packages_excluded_from_a_workspace_are_their_own_root() {
    let dir = sample_tree(
        "workspace-exclude",
        &[
            "ws/Cargo.toml",
            "ws/crates/app/Cargo.toml",
            "ws/crates/app/src/main.rs",
            "ws/tools/gen/Cargo.toml",
            "ws/tools/gen/src/main.rs",
        ],
    );
    let homes = [dir.clone()];
    let ws = dir.join("ws");
    let manifest = "[workspace]\nmembers = [\n    \"crates/*\",\n]\nexclude = [\n    \"./tools\",\n]\n\n[workspace.package]\nedition = \"2021\"\n";
    std::fs::write(ws.join("Cargo.toml"), manifest).unwrap();
    let root = |file: &str| root_for(&ws.join(file), "rust", None, &homes, RootFs::LOCAL);
    assert_eq!(root("crates/app/src/main.rs"), Some(ws.clone()));
    assert_eq!(root("tools/gen/src/main.rs"), Some(ws.join("tools/gen")));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Go 的多模块工作区以 `go.work` 所在目录为根，单独的模块以 `go.mod` 所在目录为根。
#[test]
fn go_workspaces_take_precedence_over_modules() {
    let dir = sample_tree(
        "go",
        &[
            "work/go.work",
            "work/api/go.mod",
            "work/api/server.go",
            "single/tool/go.mod",
            "single/tool/main.go",
            "nested/go.mod",
            "nested/tools/go.work",
            "nested/tools/gen/go.mod",
            "nested/tools/gen/main.go",
        ],
    );
    let homes = [dir.clone()];
    let root = |file: &str| root_for(&dir.join(file), "go", None, &homes, RootFs::LOCAL);
    assert_eq!(root("work/api/server.go"), Some(dir.join("work")));
    assert_eq!(root("single/tool/main.go"), Some(dir.join("single/tool")));
    // 嵌在模块中的 `go.work` 仍然优先于外层的 `go.mod`。
    assert_eq!(
        root("nested/tools/gen/main.go"),
        Some(dir.join("nested/tools"))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// 主目录及其上级目录只在作为打开的文件夹时成为根，其中的项目标记和版本库均不起作用。
#[test]
fn root_never_climbs_to_the_home_directory_or_above() {
    let dir = sample_tree(
        "home",
        &[
            "go.mod",
            "home/.git/",
            "home/Cargo.toml",
            "home/package.json",
            "home/notes/",
            "home/project/Cargo.toml",
            "home/project/src/",
            "outside/",
        ],
    );
    let home = dir.join("home");
    let notes = home.join("notes");
    let project = home.join("project");
    let outside = dir.join("outside");
    let homes = [home.clone()];
    let root = |file: &Path, language| root_for(file, language, None, &homes, RootFs::LOCAL);
    assert_eq!(root(&notes.join("a.py"), "python"), Some(notes.clone()));
    assert_eq!(root(&notes.join("a.js"), "javascript"), Some(notes.clone()));
    assert_eq!(root(&home.join("a.py"), "python"), None);
    assert_eq!(root(&dir.join("a.go"), "go"), None);
    assert_eq!(
        root(&project.join("src/a.rs"), "rust"),
        Some(project.clone())
    );
    // 主目录的上级目录中的 `go.mod` 不起作用。
    assert_eq!(root(&outside.join("a.go"), "go"), Some(outside.clone()));
    assert_eq!(
        root_for(
            &home.join("a.py"),
            "python",
            Some(&project),
            &homes,
            RootFs::LOCAL
        ),
        None
    );
    // 不限制主目录时，主目录中的版本库成为查找范围。
    assert_eq!(
        root_for(&notes.join("a.py"), "python", None, &[], RootFs::LOCAL),
        Some(home.clone())
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// 主目录经符号链接访问时，文档路径用链接写法或真实路径都能识别为主目录。
#[cfg(unix)]
#[test]
fn the_home_directory_is_recognised_through_a_symlink() {
    let dir = sample_tree("home-link", &["real-home/.git/", "real-home/notes/"]);
    let real = dir.join("real-home");
    let link = dir.join("home");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let homes = [link.clone(), real.clone()];
    // 只认链接写法时，真实路径下的文件仍会因 `.git` 把主目录选为根。
    assert_eq!(
        root_for(
            &real.join("notes/a.py"),
            "python",
            None,
            &homes[..1],
            RootFs::LOCAL
        ),
        Some(real.clone())
    );
    assert_eq!(
        root_for(
            &real.join("notes/a.py"),
            "python",
            None,
            &homes,
            RootFs::LOCAL
        ),
        Some(real.join("notes"))
    );
    assert_eq!(
        root_for(&real.join("a.py"), "python", None, &homes, RootFs::LOCAL),
        None
    );
    assert_eq!(
        root_for(&link.join("a.py"), "python", None, &homes, RootFs::LOCAL),
        None
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证 Unicode 文件名和 URI 分隔符可往返转换，并拒绝无效地址。
#[test]
fn file_uris_round_trip_unicode_and_uri_delimiters() {
    let path = std::env::current_dir().unwrap().join("a #%中?.rs");
    let uri = file_uri(&path).unwrap();
    assert!(uri.ends_with("/a%20%23%25%E4%B8%AD%3F.rs"));
    assert_eq!(file_path(&uri), Some(path));
    assert_eq!(file_path("https://example.com/file"), None);
    assert_eq!(file_path("file:///bad%2"), None);
    assert_eq!(file_path("file:///bad%00"), None);
    assert_eq!(file_uri(Path::new("relative.rs")), None);
}

/// Windows 路径的 `\\?\` 与 `\\?\UNC\` 前缀不进入 URI，与不带前缀的路径得到相同的地址。
#[test]
fn windows_verbatim_prefixes_are_removed_from_uris() {
    for (path, expected) in [
        (r"C:\x\a.rs", "/C:/x/a.rs"),
        (r"\\?\C:\x\a.rs", "/C:/x/a.rs"),
        (r"\\server\share\a.rs", "server/share/a.rs"),
        (r"\\?\UNC\server\share\a.rs", "server/share/a.rs"),
    ] {
        assert_eq!(windows_uri_path(path), expected, "{path:?}");
    }
}

/// 服务器重新生成的 URI 改写后与发送时的 URI 逐字节相同，诊断才能对应到已打开的文档。
#[test]
fn server_uris_are_rewritten_to_the_sent_form() {
    for (uri, windows, expected) in [
        ("file:///c:/x/a.rs", true, "file:///C:/x/a.rs"),
        ("file:///c%3A/x/a.rs", true, "file:///C:/x/a.rs"),
        ("file:///C%3a/x/a.rs", true, "file:///C:/x/a.rs"),
        // Unix 上 `c:` 只是普通的目录名，大小写有区别。
        ("file:///c:/x/a.rs", false, "file:///c:/x/a.rs"),
        (
            "file:///x/@+()[]!$&'*,;=.rs",
            false,
            "file:///x/%40%2B%28%29%5B%5D%21%24%26%27%2A%2C%3B%3D.rs",
        ),
        ("file:///x/中 a.rs", false, "file:///x/%E4%B8%AD%20a.rs"),
        ("file:///x/%e4%b8%ad.rs", false, "file:///x/%E4%B8%AD.rs"),
        ("file://server/share/a.rs", true, "file://server/share/a.rs"),
        ("file:///x/bad%2", false, "file:///x/bad%2"),
        ("untitled:Untitled-1", false, "untitled:Untitled-1"),
    ] {
        assert_eq!(canonical(uri, windows), expected, "{uri:?}");
    }
    let sent = file_uri(&std::env::current_dir().unwrap().join("a b@中.rs")).unwrap();
    assert_eq!(canonical_uri(&sent), sent);
}

/// `resolve_root` 区分真实项目根、依赖缓存目录与落回文件目录的情况。
#[test]
fn resolve_root_distinguishes_project_roots_and_dependency_caches() {
    let dir = sample_tree(
        "dep-cache",
        &[
            "ws/Cargo.toml",
            "ws/src/main.rs",
            "Library/Caches/tool/sources/Lib.rs",
            ".cargo/registry/src/serde-1.0/Cargo.toml",
            ".cargo/registry/src/serde-1.0/src/lib.rs",
            "scratch/a/Hello.rs",
        ],
    );
    let homes = [dir.clone()];
    let ws = dir.join("ws");
    assert_eq!(
        resolve_root(
            &ws.join("src/main.rs"),
            "rust",
            Some(&ws),
            &homes,
            RootFs::LOCAL
        ),
        ResolvedRoot {
            root: Some(ws.clone()),
            has_project_root: true,
            dependency_cache: false,
        }
    );
    // 工作区之外的依赖缓存即使自带构建清单也标记为依赖缓存。
    let serde = dir.join(".cargo/registry/src/serde-1.0/src/lib.rs");
    assert_eq!(
        resolve_root(&serde, "rust", Some(&ws), &homes, RootFs::LOCAL),
        ResolvedRoot {
            root: Some(dir.join(".cargo/registry/src/serde-1.0")),
            has_project_root: true,
            dependency_cache: true,
        }
    );
    let cached = dir.join("Library/Caches/tool/sources/Lib.rs");
    assert_eq!(
        resolve_root(&cached, "rust", Some(&ws), &homes, RootFs::LOCAL),
        ResolvedRoot {
            root: cached.parent().map(Path::to_path_buf),
            has_project_root: false,
            dependency_cache: true,
        }
    );
    // 明确作为文件夹打开时视为当前工作区，不再视作外部依赖。
    let caches = dir.join("Library/Caches/tool");
    assert!(!resolve_root(&cached, "rust", Some(&caches), &homes, RootFs::LOCAL).dependency_cache);
    // 普通目录之外的无标记文件标记为无项目根、非依赖缓存。
    let scratch = dir.join("scratch/a/Hello.rs");
    assert_eq!(
        resolve_root(&scratch, "rust", Some(&ws), &homes, RootFs::LOCAL),
        ResolvedRoot {
            root: scratch.parent().map(Path::to_path_buf),
            has_project_root: false,
            dependency_cache: false,
        }
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证外部依赖缓存路径判定覆盖常见语言的包缓存与工具链目录。
#[test]
fn is_dependency_source_matches_ecosystem_caches() {
    assert!(is_dependency_source(Path::new(
        "/Users/dev/Library/Caches/lang-tool/sources/Lib.java"
    )));
    assert!(is_dependency_source(Path::new(
        "/Users/dev/.cargo/registry/src/index.crates.io/serde-1.0/src/lib.rs"
    )));
    assert!(is_dependency_source(Path::new(
        "/Users/dev/go/pkg/mod/github.com/example/pkg@v1.0.0/pkg.go"
    )));
    assert!(is_dependency_source(Path::new(
        "/repo/node_modules/@acme/pkg/index.js"
    )));
    assert!(is_dependency_source(Path::new(
        "/usr/lib/python3/site-packages/pkg/__init__.py"
    )));
    assert!(is_dependency_source(Path::new(
        "/Users/dev/.m2/repository/org/example/lib/1.0/lib.java"
    )));
    assert!(!is_dependency_source(Path::new("/repo/src/main.rs")));
}
