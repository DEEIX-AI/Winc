//! 安装说明的测试：每个预设都有安装方式、本机可用的命令排在前面、项目内安装优先、路径引用，
//! 以及缺少已知工具时的处理。

use super::*;
#[cfg(unix)]
use crate::test_util::scratch;

#[test]
fn paths_are_quoted_for_the_shell() {
    assert_eq!(shell_quote("/Users/me/my-app"), "/Users/me/my-app");
    assert_eq!(shell_quote("/Users/me/my app"), "'/Users/me/my app'");
    assert_eq!(shell_quote("/tmp/it's"), r"'/tmp/it'\''s'");
}

#[cfg(unix)] // 用不带扩展名的脚本冒充工具；Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn project_dependencies_come_first() {
    let root = scratch("install-project");
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        root.join("package.json"),
        r#"{"devDependencies": {"prettier": "^3"}}"#,
    )
    .unwrap();
    std::fs::write(root.join("pnpm-lock.yaml"), "").unwrap();

    let text = guide(&["prettier"], &src, |_| true).unwrap();
    let project = text.find("pnpm install").unwrap();
    assert!(
        project < text.find("npm install --global").unwrap(),
        "{text}"
    );
    assert!(text.contains("package.json 已声明此依赖"));
    assert!(text.contains(&format!("cd {}\n", root.display())), "{text}");
    // 依赖中没有声明该包：说明改为添加开发依赖。
    let text = guide(&["biome"], &src, |_| true).unwrap();
    assert!(
        text.contains("pnpm add --save-dev @biomejs/biome"),
        "{text}"
    );

    std::fs::write(root.join("pyproject.toml"), "[project]\nname = \"x\"\n").unwrap();
    assert!(!guide(&["ruff"], &src, |_| true).unwrap().contains("--dev"));
    std::fs::write(root.join("uv.lock"), "").unwrap();
    assert!(
        guide(&["ruff"], &src, |_| true)
            .unwrap()
            .contains("uv add --dev ruff")
    );
}
