//! 工具自动选择的测试：总是使用的预设、最近的迹象优先、只按声明的依赖判断、项目内程序的查找，
//! 以及 Rust 版次的判定。

use super::*;
use crate::test_util::scratch;
use crate::tools::format::tests::fake_tool;

/// 查找项目在用哪个工具：从 `dir` 向上，每次使用新的 [`Survey`]。
fn detected(task: Task, language: &str, dir: &Path) -> Detected {
    detect(&mut Survey::default(), task, language, dir)
}

#[test]
fn package_json_counts_only_declared_dependencies() {
    let root = scratch("detect-package");
    std::fs::write(
        root.join("package.json"),
        r#"{"name": "x", "devDependencies": {"eslint": "^9"}}"#,
    )
    .unwrap();
    // 间接依赖被安装进 `node_modules/.bin`，不算在使用。
    fake_tool(&root.join("node_modules/.bin"), "prettier", "cat");
    assert!(matches!(
        detected(Task::Format, "javascript", &root),
        Detected::Installed(_)
    ));

    std::fs::write(
        root.join("package.json"),
        r#"{"devDependencies": {"prettier": "^3"}}"#,
    )
    .unwrap();
    assert!(matches!(
        detected(Task::Format, "css", &root),
        Detected::Preset(p, Some(r)) if p.name == "Prettier" && r == "package.json"
    ));

    std::fs::write(
        root.join("package.json"),
        r#"{"prettier": "@company/style"}"#,
    )
    .unwrap();
    assert!(matches!(
        detected(Task::Format, "yaml", &root),
        Detected::Preset(p, _) if p.name == "Prettier"
    ));
    std::fs::write(root.join("package.json"), "{ 不是 JSON").unwrap();
    assert!(matches!(
        detected(Task::Format, "yaml", &root),
        Detected::Installed(_)
    ));
}

#[cfg(unix)] // 用不带扩展名的脚本冒充工具；Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn black_is_preferred_when_the_project_configures_both() {
    let root = scratch("detect-python");
    std::fs::write(
        root.join("pyproject.toml"),
        "[tool.ruff]\nline-length = 100\n\n[tool.black]\nline-length = 100\n",
    )
    .unwrap();
    assert!(matches!(
        detected(Task::Format, "python", &root),
        Detected::Preset(p, _) if p.name == "Black"
    ));

    std::fs::write(
        root.join("pyproject.toml"),
        "[tool.ruff.lint]\nselect = []\n",
    )
    .unwrap();
    assert!(matches!(
        detected(Task::Format, "python", &root),
        Detected::Preset(p, _) if p.name == "Ruff"
    ));

    std::fs::remove_file(root.join("pyproject.toml")).unwrap();
    fake_tool(&root.join(".venv/bin"), "black", "cat");
    assert!(matches!(
        detected(Task::Format, "python", &root),
        Detected::Preset(p, Some(r)) if p.name == "Black" && r == ".venv"
    ));
}

#[test]
fn plugin_folders_replace_the_default_ones_and_find_windows_scripts() {
    let root = scratch("find-local-bin");
    let deep = root.join("a/b");
    std::fs::create_dir_all(&deep).unwrap();
    let script = |dir: &str, name: &str| fake_tool(&root.join(dir), name, "cat");
    let bins = ["tools/bin".to_owned()];
    let find = |name| search_project(&mut Files::default(), name, &deep, true, Some(&bins));
    script("node_modules/.bin", "fmt.exe");
    assert_eq!(find("fmt.exe"), None);
    // Windows 上 `bin` 也按 `Scripts` 查找，`.exe` 之外也试 `.cmd`、`.bat`。
    let scripts = script("a/tools/Scripts", "fmt.cmd");
    assert_eq!(find("fmt.exe"), Some((scripts, root.join("a"))));
    let bin = script("a/tools/bin", "fmt.bat");
    assert_eq!(find("fmt.exe"), Some((bin, root.join("a"))));
}

#[test]
fn rust_edition_follows_cargo_then_rustfmt_toml() {
    let root = scratch("edition");
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.package]\nedition = \"2024\"\n",
    );
    write(
        "crates/a/Cargo.toml",
        "[package]\nname = \"a\"\nedition.workspace = true\n",
    );
    write(
        "crates/b/Cargo.toml",
        "[package]\nname = \"b\"\nedition = { workspace = true }\n",
    );
    write(
        "crates/c/Cargo.toml",
        "[package]\nname = \"c\" # edition = \"2018\"\nedition = '2021'\n",
    );
    write("crates/d/Cargo.toml", "[package]\nname = \"d\"\n");
    write(
        "solo/Cargo.toml",
        "[workspace]\n\n[workspace.package]\nedition = \"2021\"\n\n[package]\nname = \"solo\"\nedition.workspace = true\n",
    );

    let edition = |dir: &str| rust_edition(&root.join(dir));
    assert_eq!(edition("crates/a/src").as_deref(), Some("2024"));
    assert_eq!(edition("crates/b/src").as_deref(), Some("2024"));
    assert_eq!(edition("crates/c/src").as_deref(), Some("2021"));
    // 没写 edition 的 crate 为 2015（Cargo 清单格式的缺省值）。
    assert_eq!(edition("crates/d").as_deref(), Some("2015"));
    // 工作区的根本身就是该 crate。
    assert_eq!(edition("solo/src").as_deref(), Some("2021"));

    let alone = scratch("edition-alone");
    std::fs::create_dir_all(alone.join("loose")).unwrap();
    std::fs::write(alone.join("loose/rustfmt.toml"), "edition = \"2018\"\n").unwrap();
    assert_eq!(rust_edition(&alone.join("loose")).as_deref(), Some("2018"));
    assert_eq!(rust_edition(&alone), None);
}
