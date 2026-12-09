//! 内置服务器选择、工作区查找和本机文件 URI 的测试。

use super::*;

/// 验证 Python 的候选顺序与自动选择的范围，以及共用服务器的语言与协议标识。
#[test]
fn defaults_preserve_python_priority_and_share_language_servers() {
    let names = |language| {
        servers_for(language)
            .map(|server| server.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names("python"),
        [
            "basedpyright-langserver",
            "pyright-langserver",
            "ty",
            "pylsp",
            "ruff"
        ]
    );
    let auto: Vec<_> = auto_servers("python").map(|server| server.name).collect();
    assert_eq!(auto, &names("python")[..4]);
    assert_eq!(names("c"), ["clangd"]);
    assert_eq!(names("cpp"), names("c"));
    assert_eq!(
        names("javascript"),
        ["typescript-language-server", "tsc", "oxlint"]
    );
    let auto: Vec<_> = auto_servers("javascript").map(|s| s.name).collect();
    assert_eq!(auto, ["typescript-language-server"]);
    assert_eq!(names("typescript"), names("javascript"));
    assert_eq!(names("tsx"), names("typescript"));
    assert_eq!(language_id("tsx", Path::new("a.tsx")), "typescriptreact");
    assert_eq!(
        language_id("javascript", Path::new("a.jsx")),
        "javascriptreact"
    );
    assert_eq!(language_id("python", Path::new("a.py")), "python");
    assert_eq!(names("latex"), ["texlab"]);
    assert!(names("text").is_empty());
}

/// 验证设置中写入的命令带有默认参数，且没有版本参数的只有两个 Pyright 系列与 Vue 的入口。
#[test]
fn servers_spell_their_commands_and_version_queries() {
    let find = |name| SERVERS.iter().find(|server| server.name == name).unwrap();
    assert_eq!(find("rust-analyzer").command_line(), "rust-analyzer");
    assert_eq!(
        find("pyright-langserver").command_line(),
        "pyright-langserver --stdio"
    );
    assert_eq!(find("gopls").version, Some(&["version"][..]));
    // 设置中写入的命令按内置服务器识别，参数不同即为自定义命令。
    let pyright = server_with_command("python", " pyright-langserver --stdio ");
    assert_eq!(
        pyright.map(|server| server.name),
        Some("pyright-langserver")
    );
    assert_eq!(server_with_command("python", "pyright-langserver"), None);
    assert_eq!(server_with_command("go", "rust-analyzer"), None);
    let unversioned: Vec<_> = (SERVERS.iter())
        .filter(|server| server.version.is_none())
        .map(|server| server.name)
        .collect();
    assert_eq!(
        unversioned,
        [
            "basedpyright-langserver",
            "pyright-langserver",
            "vue-language-server"
        ]
    );
}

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

/// 外层只是普通包时不作为根：其中嵌套的独立工作区与包各自成根。
#[test]
fn an_outer_package_does_not_absorb_nested_workspaces() {
    let dir = sample_tree(
        "outer-package",
        &[
            "pkg/Cargo.toml",
            "pkg/src/lib.rs",
            "pkg/fuzz/Cargo.toml",
            "pkg/fuzz/fuzz_targets/a.rs",
        ],
    );
    let homes = [dir.clone()];
    let pkg = dir.join("pkg");
    std::fs::write(pkg.join("Cargo.toml"), "[package]\nname = \"pkg\"\n").unwrap();
    std::fs::write(
        pkg.join("fuzz/Cargo.toml"),
        "[workspace.package]\nedition = \"2021\"\n",
    )
    .unwrap();
    let root = |file: &str| root_for(&pkg.join(file), "rust", None, &homes, RootFs::LOCAL);
    assert_eq!(root("src/lib.rs"), Some(pkg.clone()));
    assert_eq!(root("fuzz/fuzz_targets/a.rs"), Some(pkg.join("fuzz")));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 没有共同外层标记的相邻项目各自成根，没有标记时使用打开的文件夹。
#[test]
fn independent_sibling_projects_keep_separate_roots() {
    let dir = sample_tree(
        "siblings",
        &[
            "code/a/Cargo.toml",
            "code/a/src/lib.rs",
            "code/b/Cargo.toml",
            "code/b/src/lib.rs",
            "code/scratch/c.rs",
        ],
    );
    let homes = [dir.clone()];
    let code = dir.join("code");
    let root = |file: &str| root_for(&code.join(file), "rust", Some(&code), &homes, RootFs::LOCAL);
    assert_eq!(root("a/src/lib.rs"), Some(code.join("a")));
    assert_eq!(root("b/src/lib.rs"), Some(code.join("b")));
    assert_eq!(root("scratch/c.rs"), Some(code.clone()));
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

/// 嵌套 `package.json` 的单体仓库取打开的文件夹内最外层的标记，文件夹以外的标记不起作用。
#[test]
fn nested_packages_resolve_to_the_outermost_within_the_folder() {
    let dir = sample_tree(
        "monorepo",
        &[
            "parent/package.json",
            "parent/mono/package.json",
            "parent/mono/packages/web/package.json",
            "parent/mono/packages/web/tsconfig.json",
            "parent/mono/packages/web/src/app.tsx",
        ],
    );
    let homes = [dir.clone()];
    let mono = dir.join("parent/mono");
    let file = mono.join("packages/web/src/app.tsx");
    assert_eq!(
        root_for(&file, "tsx", Some(&mono), &homes, RootFs::LOCAL),
        Some(mono)
    );
    assert_eq!(
        root_for(&file, "tsx", None, &homes, RootFs::LOCAL),
        Some(dir.join("parent"))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// 没有打开的文件夹时，查找止于最近的版本库根目录；版本库内没有标记时以版本库根目录为根。
#[test]
fn the_repository_root_bounds_the_search_without_a_folder() {
    let dir = sample_tree(
        "repository",
        &[
            "outer/Cargo.toml",
            "outer/git/.git",
            "outer/git/Cargo.toml",
            "outer/git/src/lib.rs",
            "outer/hg/.hg/",
            "outer/hg/src/lib.rs",
            "outer/jj/.jj/",
            "outer/jj/crate/Cargo.toml",
            "outer/jj/crate/src/lib.rs",
            "outer/loose/src/lib.rs",
        ],
    );
    let homes = [dir.clone()];
    let outer = dir.join("outer");
    let root = |file: &str| root_for(&outer.join(file), "rust", None, &homes, RootFs::LOCAL);
    // `.git` 为文件时同样标记版本库，例如 Git 工作树。
    assert_eq!(root("git/src/lib.rs"), Some(outer.join("git")));
    assert_eq!(root("hg/src/lib.rs"), Some(outer.join("hg")));
    assert_eq!(root("jj/crate/src/lib.rs"), Some(outer.join("jj/crate")));
    assert_eq!(root("loose/src/lib.rs"), Some(outer.clone()));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 其他语言的项目标记不起作用；没有内置标记的语言使用打开的文件夹或版本库根目录。
#[test]
fn markers_of_other_languages_are_ignored() {
    let dir = sample_tree(
        "languages",
        &[
            "repo/.git/",
            "repo/package.json",
            "repo/go.mod",
            "repo/crate/Cargo.toml",
            "repo/crate/pyproject.toml",
            "repo/crate/src/lib.rs",
            "repo/crate/src/notes.txt",
        ],
    );
    let homes = [dir.clone()];
    let repo = dir.join("repo");
    let src = repo.join("crate/src");
    let root =
        |file: &str, language| root_for(&src.join(file), language, None, &homes, RootFs::LOCAL);
    assert_eq!(root("lib.rs", "rust"), Some(repo.join("crate")));
    assert_eq!(root("tool.py", "python"), Some(repo.join("crate")));
    assert_eq!(root("main.go", "go"), Some(repo.clone()));
    assert_eq!(root("notes.txt", "text"), Some(repo.clone()));
    assert!(root_markers("text").is_empty());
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

/// 用户打开主目录时，主目录可以成为根，其中的项目标记仍不起作用。
#[test]
fn an_explicitly_opened_home_directory_can_be_the_root() {
    let dir = sample_tree(
        "home-opened",
        &[
            "home/.git/",
            "home/Cargo.toml",
            "home/notes/",
            "home/project/Cargo.toml",
            "home/project/crates/core/Cargo.toml",
            "home/project/crates/core/src/",
        ],
    );
    let home = dir.join("home");
    std::fs::write(home.join("project/Cargo.toml"), "[workspace]\n").unwrap();
    let homes = [home.clone()];
    let root = |file: &str, language| {
        root_for(
            &home.join(file),
            language,
            Some(&home),
            &homes,
            RootFs::LOCAL,
        )
    };
    assert_eq!(root("a.py", "python"), Some(home.clone()));
    assert_eq!(root("notes/a.rs", "rust"), Some(home.clone()));
    assert_eq!(
        root("project/crates/core/src/lib.rs", "rust"),
        Some(home.join("project"))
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
