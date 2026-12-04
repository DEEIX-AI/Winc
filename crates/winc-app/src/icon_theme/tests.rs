#![allow(clippy::disallowed_methods, reason = "测试在本机的临时目录中准备文件")]

use super::parse::{font_character, font_scale, from_text, hex_color, resolve};
use super::store::{Files, Folder, install, installed, remove};
use super::*;

/// 一个小主题：各种对应各有一项，`light` 改掉其中几项。
const THEME: &str = r##"{
    // 主题文件可以带注释。
    "iconDefinitions": {
        "file": { "iconPath": "./icons/file.svg" },
        "rust": { "iconPath": "./icons/rust.svg" },
        "dts": { "iconPath": "./icons/dts.svg" },
        "ts": { "iconPath": "./icons/ts.svg" },
        "cargo": { "iconPath": "./icons/cargo.svg" },
        "python": { "iconPath": "./icons/python.svg" },
        "shell": { "iconPath": "./icons/shell.svg" },
        "folder": { "iconPath": "./icons/folder.svg" },
        "folder-open": { "iconPath": "./icons/folder-open.svg" },
        "src": { "iconPath": "./icons/src.svg" },
        "src-open": { "iconPath": "./icons/src-open.svg" },
        "test": { "iconPath": "./icons/test.svg" },
        "light-rust": { "iconPath": "./icons/light-rust.svg" },
        "outside": { "iconPath": "../../../outside.svg" }
    },
    "file": "file",
    "folder": "folder",
    "folderExpanded": "folder-open",
    "fileExtensions": { "RS": "rust", "d.ts": "dts", "ts": "ts", "gone": "missing" },
    "fileNames": { "Cargo.toml": "cargo" },
    "languageIds": { "python": "python", "shellscript": "shell" },
    "folderNames": { "src": "src", "tests": "test" },
    "folderNamesExpanded": { "src": "src-open" },
    "light": { "fileExtensions": { "rs": "light-rust" } }
}"##;

fn theme() -> IconTheme {
    from_text("demo", THEME, Path::new("/ext"), "").unwrap()
}

/// 图标 `icon` 的文件名，便于断言。
fn file_of(theme: &IconTheme, icon: Option<u32>) -> Option<String> {
    match &theme.definitions[icon? as usize] {
        Definition::File(path) => Some(path.file_name()?.to_str()?.to_owned()),
        Definition::Glyph { .. } => None,
    }
}

#[test]
fn paths_stay_inside_the_extension() {
    assert_eq!(
        resolve("dist", "./../icons/git.svg").as_deref(),
        Some("icons/git.svg")
    );
    assert_eq!(resolve("", "./icons/a.svg").as_deref(), Some("icons/a.svg"));
    assert_eq!(resolve("a/b", "c\\d.svg").as_deref(), Some("a/b/c/d.svg"));
    assert_eq!(resolve("dist", "../../etc/passwd"), None);
    assert_eq!(resolve("", "/etc/passwd"), None);
    assert_eq!(resolve("", "C:/Windows/x.svg"), None);
    assert_eq!(resolve("", "."), None);
}

#[test]
fn files_match_names_then_extensions_then_languages() {
    let theme = theme();
    let file = |name: &str| file_of(&theme, theme.file_icon(name, true));
    assert_eq!(file("Cargo.toml").as_deref(), Some("cargo.svg"));
    assert_eq!(file("CARGO.TOML").as_deref(), Some("cargo.svg"));
    // 扩展名不区分大小写，长的先于短的。
    assert_eq!(file("main.rs").as_deref(), Some("rust.svg"));
    assert_eq!(file("lib.d.ts").as_deref(), Some("dts.svg"));
    assert_eq!(file("app.ts").as_deref(), Some("ts.svg"));
    // 扩展名表中没有的，按 Winc 识别的语言查 VS Code 的语言 id。
    assert_eq!(file("setup.pyw").as_deref(), Some("python.svg"));
    assert_eq!(file("build.sh").as_deref(), Some("shell.svg"));
    assert_eq!(file("notes.unknown").as_deref(), Some("file.svg"));
    // 指向不存在的图标、指到扩展外面的定义都不要。
    assert_eq!(file("x.gone").as_deref(), Some("file.svg"));
    assert_eq!(theme.definitions.len(), 13);
}

#[test]
fn light_palettes_check_the_light_section_first() {
    let theme = theme();
    let light = theme.file_icon("main.rs", false);
    assert_eq!(file_of(&theme, light).as_deref(), Some("light-rust.svg"));
    let dark = theme.file_icon("main.rs", true);
    assert_eq!(file_of(&theme, dark).as_deref(), Some("rust.svg"));
    // 没有被 `light` 改掉的照常用主题本身的。
    let cargo = theme.file_icon("Cargo.toml", false);
    assert_eq!(file_of(&theme, cargo).as_deref(), Some("cargo.svg"));
}

#[test]
fn folders_use_named_icons_and_their_open_variants() {
    let theme = theme();
    let folder = |name: &str, open: bool| file_of(&theme, theme.folder_icon(name, open, true));
    assert_eq!(folder("src", false).as_deref(), Some("src.svg"));
    assert_eq!(folder("SRC", true).as_deref(), Some("src-open.svg"));
    // 没有展开时专用的图标时，展开的目录仍用同名的图标。
    assert_eq!(folder("tests", true).as_deref(), Some("test.svg"));
    assert_eq!(folder("docs", false).as_deref(), Some("folder.svg"));
    assert_eq!(folder("docs", true).as_deref(), Some("folder-open.svg"));
}

#[test]
fn a_theme_without_defaults_leaves_the_rest_to_winc() {
    let text = r#"{ "iconDefinitions": { "r": { "iconPath": "r.svg" } },
                    "fileExtensions": { "rs": "r" } }"#;
    let theme = from_text("t", text, Path::new("/ext"), "").unwrap();
    assert!(theme.file_icon("main.rs", true).is_some());
    assert_eq!(theme.file_icon("main.c", true), None);
    assert_eq!(theme.folder_icon("src", false, true), None);
}

#[test]
fn rejects_what_is_not_an_icon_theme() {
    assert!(from_text("t", "[1, 2]", Path::new("/ext"), "").is_err());
    assert!(from_text("t", "{ not json", Path::new("/ext"), "").is_err());
}

#[test]
fn reads_font_icon_fields() {
    assert_eq!(font_character("\\E001"), Some('\u{E001}'));
    assert_eq!(font_character("A"), Some('A'));
    assert_eq!(font_character("AB"), None);
    assert_eq!(hex_color("#519aba"), Some(0x519ABA));
    assert_eq!(hex_color("#fff"), Some(0xFFFFFF));
    assert_eq!(hex_color("#11223344"), Some(0x112233));
    assert_eq!(hex_color("red"), None);
    assert_eq!(font_scale("16px"), Some(1.0));
    let scale = font_scale("150%").unwrap();
    assert!((scale - 1.5 * 13.0 / 16.0).abs() < 1e-6);
    assert_eq!(font_scale("1000%"), Some(2.0));
    assert_eq!(font_scale("large"), None);
}

#[test]
fn font_definitions_pick_their_font() {
    let text = r##"{
        "fonts": [
            { "id": "a", "src": [{ "path": "./a.woff2", "format": "woff2" }, { "path": "./a.woff", "format": "woff" }], "size": "150%" },
            { "id": "b", "src": [{ "path": "./b.ttf", "format": "truetype" }] }
        ],
        "iconDefinitions": {
            "x": { "fontCharacter": "\\E001", "fontColor": "#519aba" },
            "y": { "fontCharacter": "Y", "fontId": "b", "fontSize": "16px" },
            "z": { "fontCharacter": "Z", "fontId": "nope" }
        },
        "file": "x"
    }"##;
    let theme = from_text("t", text, Path::new("/ext"), "icons").unwrap();
    assert_eq!(theme.fonts.len(), 2);
    assert_eq!(theme.fonts[0].path, Path::new("/ext/icons/a.woff"));
    assert_eq!(theme.definitions.len(), 2);
    assert!(theme.definitions.contains(&Definition::Glyph {
        font: 0,
        ch: '\u{E001}',
        color: Some(0x519ABA),
        scale: None,
    }));
    assert!(theme.definitions.contains(&Definition::Glyph {
        font: 1,
        ch: 'Y',
        color: None,
        scale: Some(1.0),
    }));
}

/// 写一个带图标主题的扩展目录：清单、`package.nls.json`、主题文件、图标，外加不该被安装的
/// 说明文件。
fn write_extension(root: &Path) {
    let write = |path: &str, text: &str| {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write(
        "package.json",
        r#"{ "publisher": "Demo", "name": "demo-icons",
             "contributes": { "iconThemes": [
                 { "id": "demo-icons", "label": "%themeLabel%", "path": "./dist/theme.json" }
             ] } }"#,
    );
    write("package.nls.json", r#"{ "themeLabel": "Demo Icons" }"#);
    write(
        "dist/theme.json",
        r#"{ "iconDefinitions": {
                 "file": { "iconPath": "./../icons/file.svg" },
                 "rust": { "iconPath": "./../icons/rust.svg" },
                 "lost": { "iconPath": "./../icons/lost.svg" },
                 "escape": { "iconPath": "../../../secret.svg" }
             },
             "file": "file", "fileExtensions": { "rs": "rust" } }"#,
    );
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="2" y="2" width="12" height="12" fill="#ff0000"/></svg>"##;
    write("icons/file.svg", svg);
    write("icons/rust.svg", svg);
    write("README.md", "# not needed");
}

#[test]
fn installs_only_the_theme_and_the_icons_it_uses() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    let dir = temp.path().join("icon-themes");
    write_extension(&source);

    let themes = install(&Folder(source.clone()), &dir).unwrap();
    assert_eq!(themes.len(), 1);
    let theme = &themes[0];
    assert_eq!(theme.id, "demo-icons");
    assert_eq!(theme.label, "Demo Icons");
    assert_eq!(theme.extension, "Demo.demo-icons");
    let root = dir.join("Demo.demo-icons");
    assert!(root.join("icons/rust.svg").is_file());
    assert!(root.join("package.nls.json").is_file());
    assert!(!root.join("README.md").exists());
    assert!(!root.join("icons/lost.svg").exists());
    assert_eq!(installed(&dir), themes);

    // 装好的主题能读、能画。
    let loaded = IconTheme::load(&theme.id, &theme.path, &theme.root).unwrap();
    let icon = loaded.file_icon("main.rs", true).unwrap();
    let pixels = loaded.pixels(icon, 32, true).unwrap();
    assert_eq!((pixels.width, pixels.height), (32, 32));
    let center = ((16 * 32 + 16) * 4) as usize;
    assert_eq!(&pixels.rgba[center..center + 4], &[255, 0, 0, 255]);
    // 画不出来的图标（文件没装上）记为没有，由调用方画自带的图标。
    let lost = loaded
        .definitions
        .iter()
        .position(|d| matches!(d, Definition::File(p) if p.ends_with("icons/lost.svg")))
        .unwrap();
    assert!(loaded.pixels(lost as u32, 32, true).is_none());

    // 再装一次替换旧的，不留下临时目录。
    install(&Folder(source), &dir).unwrap();
    let names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["Demo.demo-icons"]);

    remove(&dir, "Demo.demo-icons").unwrap();
    assert!(installed(&dir).is_empty());
    assert!(remove(&dir, "..").is_err());
}

#[test]
fn refuses_extensions_without_icon_themes() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(
        temp.path().join("package.json"),
        r#"{ "publisher": "a", "name": "b", "contributes": { "themes": [] } }"#,
    )
    .unwrap();
    let dir = temp.path().join("out");
    assert!(install(&Folder(temp.path().to_owned()), &dir).is_err());
    assert!(install(&Folder(temp.path().join("missing")), &dir).is_err());
    assert!(!dir.exists());
}

/// 只读内存中文件的扩展：检查安装时读了哪些路径。
struct Memory(Vec<(&'static str, &'static str)>, RefCell<Vec<String>>);

impl Files for Memory {
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        self.1.borrow_mut().push(path.to_owned());
        let found = self.0.iter().find(|(name, _)| *name == path);
        Ok(found.map(|(_, text)| text.as_bytes().to_vec()))
    }
}

#[test]
fn never_reads_outside_the_extension() {
    let files = Memory(
        vec![
            (
                "package.json",
                r#"{ "publisher": "p", "name": "n", "contributes": { "iconThemes": [
                     { "id": "t", "path": "../t.json" }, { "id": "u", "path": "u.json" } ] } }"#,
            ),
            (
                "u.json",
                r#"{ "iconDefinitions": { "a": { "iconPath": "../../a.svg" } },
                     "fonts": [{ "id": "f", "src": [{ "path": "/abs.woff" }] }] }"#,
            ),
        ],
        RefCell::default(),
    );
    let temp = tempfile::tempdir().unwrap();
    let themes = install(&files, temp.path()).unwrap();
    assert_eq!(themes.len(), 1);
    assert!(
        files
            .1
            .borrow()
            .iter()
            .all(|p| !p.contains("..") && !p.starts_with('/')),
        "{:?}",
        files.1.borrow()
    );
}

/// 把 sfnt 字体 `sfnt` 写成 WOFF：每张表用 zlib 压缩（压缩后不变小的原样存放）。
fn to_woff(sfnt: &[u8]) -> Vec<u8> {
    let u16_at = |at: usize| u16::from_be_bytes([sfnt[at], sfnt[at + 1]]);
    let u32_at = |at: usize| u32::from_be_bytes(sfnt[at..at + 4].try_into().unwrap());
    let count = usize::from(u16_at(4));
    let mut directory = Vec::new();
    let mut data = Vec::new();
    let start = 44 + count * 20;
    for i in 0..count {
        let record = 12 + i * 16;
        let (tag, checksum) = (u32_at(record), u32_at(record + 4));
        let (offset, length) = (u32_at(record + 8) as usize, u32_at(record + 12) as usize);
        let table = &sfnt[offset..offset + length];
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(table, 6);
        let stored = if compressed.len() < length {
            compressed
        } else {
            table.to_vec()
        };
        directory.extend(tag.to_be_bytes());
        directory.extend(((start + data.len()) as u32).to_be_bytes());
        directory.extend((stored.len() as u32).to_be_bytes());
        directory.extend((length as u32).to_be_bytes());
        directory.extend(checksum.to_be_bytes());
        data.extend(&stored);
        data.resize(data.len().next_multiple_of(4), 0);
    }
    let mut woff = Vec::new();
    woff.extend(0x774F_4646u32.to_be_bytes());
    woff.extend(u32_at(0).to_be_bytes());
    woff.extend(((start + data.len()) as u32).to_be_bytes());
    woff.extend((count as u16).to_be_bytes());
    woff.extend([0; 2]);
    woff.extend((sfnt.len() as u32).to_be_bytes());
    woff.extend([0; 24]);
    woff.extend(directory);
    woff.extend(data);
    woff
}

#[test]
fn draws_font_icons_from_woff_fonts() {
    let ttf = include_bytes!("../../../winc-typeset/tests/fonts/kerning.ttf");
    let sfnt = font::woff_to_sfnt(&to_woff(ttf)).unwrap();
    let font = swash::FontRef::from_index(&sfnt, 0).unwrap();
    let ch = ['A', 'V', 'a', 'o']
        .into_iter()
        .find(|&c| font.charmap().map(c) != 0)
        .expect("测试字体中有拉丁字母");
    let pixels = raster::glyph(&sfnt, ch, 24.0, 32, 0x519ABA).unwrap();
    assert_eq!((pixels.width, pixels.height), (32, 32));
    let inked = pixels.rgba.chunks(4).filter(|p| p[3] > 128).count();
    assert!(inked > 20, "{inked}");
    assert!(
        pixels
            .rgba
            .chunks(4)
            .filter(|p| p[3] > 0)
            .all(|p| p[..3] == [0x51, 0x9A, 0xBA])
    );
    assert!(font::woff_to_sfnt(b"wOFF").is_none());
}

#[test]
fn applying_a_missing_theme_falls_back_to_winc_icons() {
    let temp = tempfile::tempdir().unwrap();
    assert!(apply(Some(temp.path()), Some("nope")).is_err());
    assert!(current().is_none());
    assert!(apply(Some(temp.path()), None).is_ok());
    assert!(current().is_none());
}

/// 用下载的真实主题检查解析和绘制，并量一下读入的耗时：
/// `WINC_ICON_THEME_VSIX=/path/x.vsix cargo test -p winc-app real_vsix -- --ignored --nocapture`。
#[test]
#[ignore = "需要下载好的 .vsix"]
fn real_vsix() {
    let Ok(path) = std::env::var("WINC_ICON_THEME_VSIX") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let started = std::time::Instant::now();
    let themes = install(&store::Vsix::open(&bytes).unwrap(), temp.path()).unwrap();
    eprintln!("install: {:?}", started.elapsed());
    for theme in themes {
        let started = std::time::Instant::now();
        let loaded = IconTheme::load(&theme.id, &theme.path, &theme.root).unwrap();
        eprintln!(
            "{} ({}): {} icons, load {:?}",
            theme.label,
            theme.id,
            loaded.definitions.len(),
            started.elapsed()
        );
        let names = [
            "main.rs",
            "Cargo.toml",
            "package.json",
            "README.md",
            "index.tsx",
            ".gitignore",
            "x.unknown",
        ];
        let started = std::time::Instant::now();
        for name in names {
            let icon = loaded.file_icon(name, true);
            let drawn = icon
                .and_then(|icon| loaded.pixels(icon, 32, true))
                .is_some();
            eprintln!("  {name}: {icon:?} drawn={drawn}");
        }
        for (name, open) in [("src", false), ("src", true), ("node_modules", false)] {
            let icon = loaded.folder_icon(name, open, true);
            let drawn = icon
                .and_then(|icon| loaded.pixels(icon, 32, true))
                .is_some();
            eprintln!("  {name}/ open={open}: {icon:?} drawn={drawn}");
        }
        eprintln!("  draw {} icons: {:?}", names.len() + 3, started.elapsed());
    }
}
