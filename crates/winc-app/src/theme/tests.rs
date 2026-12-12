//! `theme` 的测试：文件类型图标的识别顺序，以及内置主题的记号与调色板一致。

use super::*;

#[test]
fn file_kinds_follow_whole_names_then_extensions() {
    use FileGlyph::*;
    let glyph = |name: &str| file_kind(name).0;
    assert_eq!(glyph("photo.HEIC"), Image);
    assert_eq!(glyph("logo.svg"), Image);
    assert_eq!(glyph("song.flac"), Audio);
    assert_eq!(glyph("clip.mov"), Video);
    assert_eq!(glyph("Inter.woff2"), Font);
    assert_eq!(glyph("dist.tar.gz"), Archive);
    assert_eq!(glyph("libfoo.dylib"), Binary);
    assert_eq!(glyph("Cargo.lock"), Lock);
    assert_eq!(glyph("id_ed25519.pub"), Lock);
    // 整个名字先认：没有扩展名的、点开头的、带点的。
    assert_eq!(glyph("Dockerfile"), Docker);
    assert_eq!(glyph("Dockerfile.dev"), Docker);
    assert_eq!(glyph("docker-compose.yml"), Docker);
    assert_eq!(glyph(".dockerignore"), Docker);
    assert_eq!(glyph("Makefile"), Shell);
    assert_eq!(glyph("go.mod"), Package);
    assert_eq!(glyph("package.json"), Package);
    assert_eq!(glyph("Cargo.toml"), Package);
    assert_eq!(glyph(".env.local"), Key);
    assert_eq!(glyph(".gitignore"), Git);
    assert_eq!(glyph(".gitattributes"), Git);
    assert_eq!(glyph("LICENSE"), License);
    assert_eq!(glyph("LICENSE.md"), License);
    assert_eq!(glyph("README.zh-CN.md"), Info);
    assert_eq!(glyph("NOTES.md"), Markdown);
    assert_eq!(glyph("turbo.json"), Json);
    assert_eq!(glyph("config.yaml"), Config);
    assert_eq!(glyph("ruff.toml"), Config);
    assert_eq!(glyph(".editorconfig"), Config);
    // NOTICE 是普通文档，LICENSE 才是许可证。
    assert_eq!(glyph("NOTICE.txt"), Text);
    assert_eq!(glyph("NOTICE"), Text);
    assert_eq!(glyph("COPYING"), License);
    assert_eq!(glyph("COPYING.LESSER"), License);
    assert_eq!(glyph("LICENSE-MIT"), License);
    assert_eq!(glyph("LICENSE_APACHE"), License);
    // 扩展名说明了是什么时不按名字认：这些是代码。
    assert_eq!(glyph("copying.rs"), Letters("RS"));
    assert_eq!(glyph("notice.rs"), Letters("RS"));
    assert_eq!(glyph("readme.py"), Letters("PY"));
    assert_eq!(glyph("license.json"), Json);
    // 扩展名表没有、编辑器能高亮的：按该语言的主扩展名配图标。
    assert_eq!(glyph("BUILD.bzl"), Letters("PY"));
    assert_eq!(file_kind("build.zon"), file_kind("build.zig"));
    assert_eq!(file_kind("main.tftest"), file_kind("main.tf"));
    assert_eq!(file_kind("index.php5"), file_kind("index.php"));
    assert_eq!(glyph("data.tab"), Table);
    assert_eq!(glyph("notes.mkd"), Markdown);
    // 界面文字的翻译、私钥、direnv 的脚本。
    assert_eq!(glyph("menu.ftl"), Data);
    assert_eq!(glyph("zh_CN.po"), Data);
    assert_eq!(glyph("Localizable.xcstrings"), Data);
    assert_eq!(glyph("server.key"), Lock);
    assert_eq!(glyph(".envrc"), Shell);
    assert_eq!(glyph(".env"), Key);
    assert_eq!(glyph("VERSION"), Plain);
    assert_eq!(glyph("README-zh.md"), Info);
}

#[test]
fn every_file_kind_has_a_glyph_in_the_menu_set() {
    let glyph = |name: &str| file_kind(name).0;
    // `file_kind` 给出的每种记号都在 `FileGlyph::ALL` 里：目录菜单按它事先画图标。
    let samples = [
        "a.ts",
        "a.ets",
        "a.tex",
        "a.js",
        "a.py",
        "a.go",
        "a.rs",
        "a.c",
        "a.cpp",
        "a.cs",
        "a.kt",
        "a.rb",
        "a.swift",
        "a.java",
        "a.json",
        "a.yaml",
        "a.toml",
        "a.md",
        "Dockerfile",
        ".gitignore",
        "LICENSE",
        "README",
        ".env",
        "package.json",
        "a.csv",
        "a.sql",
        "a.txt",
        "a.bin",
        "a.png",
        "a.zip",
        "a.mp3",
        "a.mp4",
        "a.ttf",
        "a.lock",
        "a.sh",
        "a.vue",
        "a.xyz",
    ];
    for name in samples {
        assert!(FileGlyph::ALL.contains(&glyph(name)), "{name}");
    }
}

#[test]
fn built_in_tokens_rebuild_the_static_palettes() {
    let themes = Themes::built_in();
    for theme in themes.list(false).iter().chain(themes.list(true)) {
        let base = list::BuiltIn::by_id(&theme.id).unwrap();
        assert_eq!(&base.build(base.tokens), base.palette, "{}", theme.id);
    }
}

#[test]
fn panel_backgrounds_default_to_the_card_color() {
    for tokens in [winc::WINC_NIGHT_TOKENS, winc::WINC_DAY_TOKENS] {
        let palette = Palette::build(tokens);
        assert_eq!(palette.sidebar_bg, tokens.card);
        assert_eq!(palette.editor_bg, tokens.card);
        assert_eq!(palette.terminal_bg, tokens.card);
    }
}
