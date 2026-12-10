//! [`Config`] 的测试：各节的读入、校验、问题报告、序列化，以及写回时保留不认识的键。

use super::*;

#[test]
fn whitespace_modes_round_trip() {
    for (value, mode) in [
        ("boundary", RenderWhitespace::Boundary),
        ("leading", RenderWhitespace::Leading),
    ] {
        let input = format!(r#"{{"editor":{{"renderWhitespace":"{value}"}}}}"#);
        let (config, problems) = Config::parse(&input);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(config.render_whitespace, Some(mode));
        assert_eq!(Json::parse(&config.to_json()), Json::parse(&input));
    }
}

#[test]
fn auto_pair_switches_round_trip_independently() {
    for pair in AutoPair::ALL {
        for enabled in [false, true] {
            let mut config = Config::default();
            config.auto_pairs.set(pair, Some(enabled));
            assert!(config.is_set(pair.key()));
            assert_eq!(Config::parse(&config.to_json()), (config.clone(), vec![]));
            for other in AutoPair::ALL {
                assert_eq!(config.auto_pairs.enabled(other), other != pair || enabled);
            }
            config.unset(pair.key());
            assert_eq!(config, Config::default());
        }
    }

    let (config, problems) = Config::parse(r#"{"editor":{"autoPairBrackets":"false"}}"#);
    assert_eq!(config, Config::default());
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains(AutoPair::Brackets.key()));
}

/// `editor.autoSave` 读三个取值，也读早先版本的开关。
#[test]
fn auto_save_reads_its_values_and_the_old_switch() {
    for (value, expected) in [
        (r#""off""#, AutoSave::Off),
        (r#""onFocusChange""#, AutoSave::OnFocusChange),
        (r#""afterDelay""#, AutoSave::AfterDelay),
        ("true", AutoSave::OnFocusChange),
        ("false", AutoSave::Off),
    ] {
        let (config, problems) = Config::parse(&format!(r#"{{"editor":{{"autoSave":{value}}}}}"#));
        assert!(problems.is_empty(), "{value}");
        assert_eq!(config.auto_save, Some(expected));
        assert_eq!(Config::parse(&config.to_json()).0, config);
    }
    let (config, problems) = Config::parse(r#"{"editor":{"autoSave":"always"}}"#);
    assert_eq!(config.auto_save, None);
    assert!(!problems.is_empty());
}

/// `editor.smoothCaretMovement` 读三个取值，其他值报告问题并忽略。
#[test]
fn smooth_caret_movement_reads_its_values() {
    assert_eq!(Config::default().smooth_caret_movement, None);
    for (value, expected) in [
        ("off", SmoothCaret::Off),
        ("snappy", SmoothCaret::Snappy),
        ("gliding", SmoothCaret::Gliding),
    ] {
        let text = format!(r#"{{"editor":{{"smoothCaretMovement":"{value}"}}}}"#);
        let (config, problems) = Config::parse(&text);
        assert!(problems.is_empty(), "{value}");
        assert_eq!(config.smooth_caret_movement, Some(expected));
        assert_eq!(Config::parse(&config.to_json()).0, config);
    }
    let (config, problems) = Config::parse(r#"{"editor":{"smoothCaretMovement":"smooth"}}"#);
    assert_eq!(config.smooth_caret_movement, None);
    assert!(!problems.is_empty());
}

/// `tree.sortOrder` 读 `name` 和 `modified`，缺省为默认（`Name`），其他值报告问题并忽略。
#[test]
fn tree_sort_order_reads_its_values_and_defaults_to_name() {
    let (empty, problems) = Config::parse("{}");
    assert!(problems.is_empty());
    assert_eq!(empty.tree_sort_order, None);
    assert_eq!(
        empty.tree_sort_order.unwrap_or_default(),
        TreeSortOrder::Name
    );

    for (value, expected) in [
        ("name", TreeSortOrder::Name),
        ("modified", TreeSortOrder::Modified),
    ] {
        let text = format!(r#"{{"tree":{{"sortOrder":"{value}"}}}}"#);
        let (config, problems) = Config::parse(&text);
        assert!(problems.is_empty(), "{value}: {problems:?}");
        assert_eq!(config.tree_sort_order, Some(expected));
        assert_eq!(Config::parse(&config.to_json()), (config, Vec::new()));
    }

    let (config, problems) = Config::parse(r#"{"tree":{"sortOrder":"size"}}"#);
    assert_eq!(config.tree_sort_order, None);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("tree.sortOrder"), "{problems:?}");
}

#[test]
fn copy_path_separators_keep_valid_settings_when_one_is_invalid() {
    let (config, problems) =
        Config::parse(r#"{"tree":{"copyPathSeparator":"auto","copyRelativePathSeparator":true}}"#);
    assert_eq!(
        config.tree_copy_path_separator,
        Some(CopyPathSeparator::Auto)
    );
    assert_eq!(config.tree_copy_relative_path_separator, None);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("tree.copyRelativePathSeparator"));
    assert_eq!(
        Json::parse(&config.to_json()),
        Json::parse(r#"{"tree":{"copyPathSeparator":"auto"}}"#)
    );
}

/// `editor.findInFiles` 读 `sidebar` 和 `dialog`，其他值报告问题并忽略。
#[test]
fn find_in_files_reads_its_values() {
    for (value, expected) in [
        ("sidebar", SearchStyle::Sidebar),
        ("dialog", SearchStyle::Dialog),
    ] {
        let text = format!(r#"{{"editor":{{"findInFiles":"{value}"}}}}"#);
        let (config, problems) = Config::parse(&text);
        assert!(problems.is_empty(), "{value}");
        assert_eq!(config.find_in_files, Some(expected));
        assert_eq!(Config::parse(&config.to_json()).0, config);
    }
    let (config, problems) = Config::parse(r#"{"editor":{"findInFiles":"popup"}}"#);
    assert_eq!(config.find_in_files, None);
    assert!(!problems.is_empty());
}

#[test]
fn terminal_cursor_settings_round_trip_and_reject_invalid_values() {
    let default = Config::default();
    assert_eq!(default.terminal_cursor_style, None);
    assert_eq!(default.terminal_cursor_blinking, None);
    for (style, expected) in [
        ("line", CursorStyle::Line),
        ("block", CursorStyle::Block),
        ("underline", CursorStyle::Underline),
    ] {
        for blink in [true, false] {
            let text =
                format!(r#"{{"terminal":{{"cursorStyle":"{style}","cursorBlinking":{blink}}}}}"#);
            let (config, problems) = Config::parse(&text);
            assert!(problems.is_empty(), "{problems:?}");
            assert_eq!(config.terminal_cursor_style, Some(expected));
            assert_eq!(config.terminal_cursor_blinking, Some(blink));
            assert_eq!(Config::parse(&config.to_json()), (config, Vec::new()));
        }
    }
    let (invalid, problems) =
        Config::parse(r#"{"terminal":{"cursorStyle":"bar","cursorBlinking":"false"}}"#);
    assert_eq!(invalid, default);
    assert_eq!(problems.len(), 2);
    for name in ["terminal.cursorStyle", "terminal.cursorBlinking"] {
        assert!(
            problems.iter().any(|problem| problem.contains(name)),
            "{problems:?}"
        );
    }
}

#[test]
fn empty_and_partial_configs_fall_back_to_defaults() {
    let (config, problems) = Config::parse("{}");
    assert_eq!(config, Config::default());
    assert!(problems.is_empty());

    let (config, problems) = Config::parse(r#"{"editor": {"size": 16}}"#);
    assert_eq!(config.editor_size, Some(16.0));
    assert_eq!(config.tab_width, None);
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn reads_every_field() {
    let (config, problems) = Config::parse(
        r#"{
                "editor": {
                    "font": "Helvetica Neue",
                    "size": 14.5,
                    "lineHeight": 1.5,
                    "tabWidth": 2
                },
                "ui": {
                    "font": "/System/Library/Fonts/SFNS.ttf",
                    "size": 12,
                    "zoom": 125
                },
                "tree": { "confirmDragAndDrop": false },
                "format": {
                    "onSave": true,
                    "onSaveExclude": ["Markdown"],
                    "commands": { "JSON": "jq --indent 4 .", "c++": " clang-format ", "rust": "" }
                },
                "theme": "light"
            }"#,
    );

    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(config.editor_font.as_deref(), Some("Helvetica Neue"));
    assert_eq!(config.editor_size, Some(14.5));
    assert_eq!(config.editor_line_height, Some(1.5));
    assert_eq!(config.tab_width, Some(2));
    assert_eq!(
        config.ui_font.as_deref(),
        Some("/System/Library/Fonts/SFNS.ttf")
    );
    assert_eq!(config.ui_size, Some(12.0));
    assert_eq!(config.ui_zoom, Some(125));
    assert_eq!(config.theme, Some(ThemeChoice::Light));
    assert_eq!(config.confirm_drag_and_drop, Some(false));
    // 语言写名字（`JSON`）也能识别并存成 id；空命令视为没写，因此 `rust` 一项不出现。
    assert_eq!(config.format_on_save, Some(true));
    assert_eq!(config.format_on_save_exclude, ["markdown"]);
    assert_eq!(
        config.format_commands,
        BTreeMap::from([
            ("cpp".to_string(), "clang-format".to_string()),
            ("json".to_string(), "jq --indent 4 .".to_string()),
        ])
    );
}

#[test]
fn bad_values_are_reported_and_ignored() {
    let (config, problems) = Config::parse(
        r#"{
                "editor": {
                    "size": 99,
                    "tabWidth": "宽",
                    "fnot": "打错字了"
                },
                "theme": "blue",
                "tree": { "confirmDragAndDrop": "no" },
                "uii": {}
            }"#,
    );

    assert_eq!(config.editor_size, None);
    assert_eq!(config.tab_width, None);
    assert_eq!(config.theme, None);
    assert_eq!(config.confirm_drag_and_drop, None);
    assert_eq!(problems.len(), 6, "{problems:?}");
    let (whitespace, why) = Config::parse(r#"{"editor": {"renderWhitespace": "invalid"}}"#);
    assert_eq!(whitespace.render_whitespace, None);
    assert!(
        why[0].contains("none、boundary、selection、leading、trailing 或 all"),
        "{why:?}"
    );
    let (fraction, why) = Config::parse(r#"{"editor": {"tabWidth": 2.5}}"#);
    assert_eq!(fraction.tab_width, None);
    assert!(why[0].contains("应为整数"), "{why:?}");
    // 界面缩放：超出范围时忽略并报告，小数取整。
    let (zoom, why) = Config::parse(r#"{"ui": {"zoom": 300}}"#);
    assert_eq!(zoom.ui_zoom, None);
    assert!(why[0].contains("超出界面缩放范围（70–200）"), "{why:?}");
    let (zoom, why) = Config::parse(r#"{"ui": {"zoom": 117.5}}"#);
    assert_eq!((zoom.ui_zoom, why.len()), (Some(118), 0));
    // 请求头：名称不是记号、值为空或带换行的逐项忽略，其余照用。
    let (headers, why) = Config::parse(
        r#"{"ai": {"headers": {
            "X-Session": " s1 ", "a b": "v", "X-Empty": " ", "X-Split": "a\nb"
        }}}"#,
    );
    let kept = BTreeMap::from([("X-Session".to_owned(), "s1".to_owned())]);
    assert_eq!((headers.ai_headers, why.len()), (kept, 3), "{why:?}");
    assert!(
        problems
            .iter()
            .any(|p| p.contains("tree.confirmDragAndDrop 应为 true 或 false"))
    );
    assert!(problems[0].contains("无法识别 editor.fnot"), "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("无法识别 editor.fnot")));
    assert!(problems.iter().any(|p| p.contains("无法识别 uii")));
}

#[test]
fn bad_format_settings_are_reported_one_by_one() {
    let (config, problems) = Config::parse(
        r#"{"format": {
                "onSave": "yes",
                "onSaveExclude": ["cobol", 3, "md", "markdown"],
                "commands": { "cobol": "cobc", "go": 1, "JSON": "jq .", "json": "jq -S ." },
                "fixCommands": { "go": true, "Python": "", "typescript": " eslint " },
                "onsave": true
            }}"#,
    );
    assert_eq!(config.format_on_save, None);
    assert_eq!(config.format_on_save_exclude, ["markdown"]);
    // 同一种语言写了两遍（`JSON` 和 `json`）：按键名排序后靠后的一条生效，并报告该问题。
    assert_eq!(
        config.format_commands,
        BTreeMap::from([("json".to_string(), "jq -S .".to_string())])
    );
    assert_eq!(
        config.fix_commands,
        BTreeMap::from([("typescript".to_string(), "eslint".to_string())])
    );
    for expected in [
        "format.onSave 应为 true 或 false",
        "format.onSaveExclude 中有无法识别的语言「cobol」",
        "format.onSaveExclude 中有无法识别的语言「md」",
        "format.onSaveExclude 中的项应为字符串",
        "format.commands 中有无法识别的语言「cobol」",
        "format.commands.go 应为字符串",
        "format.commands 中「json」与另一项指向同一种语言",
        "format.fixCommands.go 应为字符串",
        "无法识别 format.onsave",
    ] {
        assert!(
            problems.iter().any(|p| p.contains(expected)),
            "{expected}：{problems:?}"
        );
    }
    assert_eq!(problems.len(), 9, "{problems:?}");
}

/// `lsp.commands` 的值可以是一条命令或按顺序排列的多条命令。空白和重复的命令略过，空数组表示
/// 不启动服务器。
#[test]
fn lsp_commands_accept_a_command_or_a_list() {
    let (config, problems) = Config::parse(
        r#"{"lsp": {"commands": {
                "python": ["ty server", " ", 3, "ruff server", "ty server"],
                "rust": " rust-analyzer ",
                "go": 1,
                "lua": []
            }}}"#,
    );
    assert_eq!(
        config.lsp_commands,
        BTreeMap::from([
            (
                "python".to_owned(),
                vec!["ty server".to_owned(), "ruff server".to_owned()]
            ),
            ("rust".to_owned(), vec!["rust-analyzer".to_owned()]),
            ("lua".to_owned(), Vec::new()),
        ])
    );
    for expected in [
        "lsp.commands.python 中的项应为字符串",
        "lsp.commands.go 应为字符串或字符串数组",
    ] {
        assert!(
            problems.iter().any(|p| p.contains(expected)),
            "{expected}：{problems:?}"
        );
    }
    assert_eq!(problems.len(), 2, "{problems:?}");
}

/// `lsp.servers` 的每一项中写错的部分逐项报告并略过，其余部分照常读入。
#[test]
fn lsp_servers_keep_the_parts_written_correctly() {
    let (config, problems) = Config::parse(
        r#"{"lsp": {"servers": {
                "gopls": {"settings": [], "env": {"GOFLAGS": "-tags=dev"}, "trace": 1},
                "clangd": {"initializationOptions": null, "env": {"A": 1}},
                "ty": "server"
            }}}"#,
    );
    let gopls = LspServer {
        env: BTreeMap::from([("GOFLAGS".to_owned(), "-tags=dev".to_owned())]),
        ..LspServer::default()
    };
    let clangd = LspServer {
        initialization_options: Some(Json::Null),
        ..LspServer::default()
    };
    let expected = BTreeMap::from([("clangd".to_owned(), clangd), ("gopls".to_owned(), gopls)]);
    assert_eq!(config.lsp_servers, expected);
    for expected in [
        "lsp.servers.gopls.settings 应为对象",
        "无法识别 lsp.servers.gopls.trace",
        "lsp.servers.clangd.env 应为值为字符串的对象",
        "lsp.servers.ty 应为对象",
    ] {
        assert!(
            problems.iter().any(|p| p.contains(expected)),
            "{expected}：{problems:?}"
        );
    }
    assert_eq!(problems.len(), 4, "{problems:?}");
}

/// `remote.localFolders`：键规范为 `目标:/路径`（空段、`.`、`..` 与远端位置的比较方式相同），
/// 写法不对、目标无效、规范后重复的项逐项报告。
#[test]
fn remote_local_folders_are_normalised_and_checked() {
    let (config, problems) = Config::parse(
        r#"{"remote": {"localFolders": {
                "devbox:/home//me/./proj/../": "Z:\\",
                "devbox:/home/me": "W:\\",
                "devbox:2222:/": " /mnt/devbox ",
                "devbox:/srv": "",
                "devbox": "Y:\\",
                "/srv": "X:\\",
                "-oProxyCommand=x:/": "V:\\",
                "devbox:/opt": 3
            }}}"#,
    );
    assert_eq!(
        config.remote_local_folders,
        BTreeMap::from([
            ("devbox:/home/me".to_string(), r"Z:\".to_string()),
            ("devbox:2222:/".to_string(), "/mnt/devbox".to_string()),
        ])
    );
    for expected in [
        "remote.localFolders.devbox：键应写成「主机:/远端目录」",
        "remote.localFolders./srv：键应写成「主机:/远端目录」",
        "remote.localFolders.-oProxyCommand=x:/：键应写成「主机:/远端目录」",
        "remote.localFolders.devbox:/home/me：与前面的一项是同一个远端目录",
        "remote.localFolders.devbox:/opt 应为字符串",
    ] {
        assert!(
            problems.iter().any(|p| p.contains(expected)),
            "{expected}：{problems:?}"
        );
    }
    assert_eq!(problems.len(), 5, "{problems:?}");
    let (wrong, problems) = Config::parse(r#"{"remote": {"localFolders": ["Z:"]}}"#);
    assert!(wrong.remote_local_folders.is_empty());
    assert!(
        problems[0].contains("remote.localFolders 应为对象"),
        "{problems:?}"
    );
}

/// `editor.extensionLanguages`：扩展名去掉开头的点、转成小写，语言写名字也存成 id；不是扩展名
/// 的键、认不出的语言和不是字符串的值逐项报告。
#[test]
fn extension_languages_are_normalised_and_checked() {
    let (config, problems) = Config::parse(
        r#"{"editor": {"extensionLanguages": {
                ".UX": "Vue",
                "tpl": "html",
                "d.ts": "typescript",
                "": "json",
                "mdx2": "cobol",
                "conf": 1
            }}}"#,
    );
    assert_eq!(
        config.extension_languages,
        BTreeMap::from([
            ("tpl".to_string(), "html".to_string()),
            ("ux".to_string(), "vue".to_string()),
        ])
    );
    for expected in [
        "editor.extensionLanguages 中的「d.ts」不是扩展名",
        "editor.extensionLanguages 中的「」不是扩展名",
        "editor.extensionLanguages 中有无法识别的语言「cobol」",
        "editor.extensionLanguages.conf 应为字符串",
    ] {
        assert!(
            problems.iter().any(|p| p.contains(expected)),
            "{expected}：{problems:?}"
        );
    }
    assert_eq!(problems.len(), 4, "{problems:?}");
}

#[test]
fn project_configs_only_read_the_format_and_files_sections() {
    let (config, problems) = Config::parse_project(
        r#"{
                "format": { "onSave": true, "commands": { "TypeScript": "biome format --stdin-file-path={file}" } },
                "files": { "exclude": ["**/.vscode", 3] },
                "editor": { "size": 30 }
            }"#,
    );
    assert_eq!(config.files_exclude, Some(vec!["**/.vscode".to_owned()]));
    assert_eq!(config.format_on_save, Some(true));
    assert_eq!(
        config.format_commands.get("typescript").map(String::as_str),
        Some("biome format --stdin-file-path={file}")
    );
    assert_eq!(config.editor_size, None, "项目改不了编辑器的字号");
    let expected = [
        "项目设置仅支持 format 和 files，已忽略 editor",
        "files.exclude 中的项应为字符串，已忽略",
    ];
    assert_eq!(problems, expected);
    assert!(!Config::parse_project("[]").1.is_empty());

    let dir = std::env::temp_dir().join(format!("winc-project-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(Config::load_project(&dir).is_none());
    std::fs::create_dir_all(dir.join(".winc")).unwrap();
    std::fs::write(
        project_config_path(&dir),
        r#"{"format": {"onSave": false}}"#,
    )
    .unwrap();
    let (config, problems) = Config::load_project(&dir).unwrap();
    assert_eq!((config.format_on_save, problems.len()), (Some(false), 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn malformed_json_does_not_panic() {
    for text in [
        "",
        "{",
        "[]",
        "null",
        r#"{"a" 1}"#,
        r#"{"a": }"#,
        r#"{"editor": {"size": 14}} 后面还有东西"#,
        // 扁平的点号键不被识别：报告中出现「无法识别 editor.size」。
        r#"{"editor.size": 14}"#,
        "{\"editor.font\": \"Menlo\n\"}",
    ] {
        let (config, problems) = Config::parse(text);
        assert!(!problems.is_empty(), "{text:?} 应该报错");
        assert_eq!(config, Config::default(), "{text:?} 应该退回默认值");
    }
}

#[test]
fn round_trips_through_json() {
    let config = Config {
        editor_font: Some("Menlo".to_string()),
        editor_size: Some(14.0),
        editor_line_height: Some(1.6),
        editor_font_weight: Some(500),
        editor_font_ligatures: Some(true),
        editor_italic_comments: Some(false),
        editor_rulers: vec![80, 120],
        render_line_endings: Some(true),
        inline_diagnostics: Some(true),
        hover_above: Some(true),
        color_decorators: Some(false),
        cursor_style: Some(CursorStyle::Underline),
        cursor_blinking: Some(false),
        ui_font: Some("「带引号」的字体".to_string()),
        ui_size: Some(12.5),
        ui_zoom: Some(150),
        ui_native_title_bar: Some(true),
        ui_animations: Some(false),
        smooth_scrolling: Some(false),
        smooth_caret_movement: Some(SmoothCaret::Gliding),
        ui_font_weight: Some(500),
        ui_background_image: Some("/图片/壁纸.jpg".to_string()),
        ui_background_opacity: Some(20.0),
        ui_background_fit: Some(BackgroundFit::Tile),
        tab_width: Some(8),
        auto_save: Some(AutoSave::AfterDelay),
        hot_exit: Some(false),
        close_without_saving: Some(true),
        confirm_close: Some(true),
        quit_on_last_window_close: Some(true),
        close_when_empty: Some(true),
        restore_folder: Some(false),
        startup_view: Some(StartupView::Terminal),
        record_recent_folders: Some(false),
        record_recent_files: Some(false),
        default_language: Some("markdown".to_string()),
        extension_languages: BTreeMap::from([("ux".to_string(), "vue".to_string())]),
        detect_language_on_paste: Some(false),
        drag_and_drop: Some(false),
        auto_pairs: AutoPairs::default(),
        open_folder_in_new_window: Some(true),
        open_files_in_new_window: Some(true),
        sticky_scroll: Some(false),
        word_wrap: Some(true),
        align_columns: Some(false),
        whole_lines: Some(true),
        minimap: Some(true),
        mark_unsaved_changes: Some(true),
        outline: Some(false),
        outline_position: Some(OutlinePosition::Bottom),
        render_whitespace: Some(RenderWhitespace::Trailing),
        bracket_pair_guides: Some(BracketGuides::Active),
        bracket_pair_guides_horizontal: Some(BracketGuides::All),
        highlight_active_bracket_pair: Some(false),
        diff_inline: Some(true),
        diff_collapse_unchanged: Some(false),
        line_numbers: Some(false),
        status_bar: Some(false),
        full_tab_names: Some(false),
        close_tab_on_double_click: Some(true),
        new_file_on_double_click: Some(true),
        restore_window: Some(false),
        theme: Some(ThemeChoice::Dark),
        light_theme: Some("paper".to_string()),
        dark_theme: Some("ember".to_string()),
        language: Some(LocaleChoice::Fixed(winc_i18n::Locale::EnUs)),
        markdown_remote_images: Some(false),
        markdown_text_width: Some(TextWidth::Wide),
        markdown_fit_tables: Some(true),
        split_preview_position: Some(SplitPosition::Top),
        markdown_font: Some("LXGW Neo XiHei".to_string()),
        markdown_size: Some(14.0),
        markdown_line_numbers: Some(false),
        markdown_strict_breaks: Some(true),
        markdown_outline: Some(false),
        markdown_number_headings: Some(true),
        markdown_drag: Some(true),
        markdown_shortcuts: Some(false),
        markdown_focus: Some(true),
        markdown_typewriter: Some(true),
        markdown_selection_toolbar: Some(false),
        markdown_image_folder: Some("${filename}.assets".to_string()),
        markdown_image_name: Some("${date}".to_string()),
        latex_path: Some("/Library/TeX/texbin/latexmk".to_string()),
        latex_focus: Some(true),
        update_auto_check: Some(false),
        confirm_drag_and_drop: Some(false),
        compact_folders: Some(false),
        preview_on_click: Some(true),
        tree_auto_reveal: Some(false),
        tree_sort_order: Some(TreeSortOrder::Modified),
        tree_copy_path_separator: Some(CopyPathSeparator::Slash),
        tree_copy_relative_path_separator: Some(CopyPathSeparator::Backslash),
        tree_show_details: Some(true),
        ui_expand_long_names: Some(false),
        external_terminal: Some("test-terminal".to_string()),
        vim_enabled: Some(true),
        vim_clipboard: Some(VimClipboard::Always),
        vim_find_bar: Some(true),
        vim_ignore_case: Some(true),
        vim_smart_case: Some(false),
        vim_scroll_off: Some(3),
        vim_handle_keys: vec![("ctrl+f".to_owned(), true)],
        vim_relative_number: Some(true),
        vim_yank_highlight: Some(0),
        vim_timeout_len: Some(500),
        vim_leader: Some("<Space>".to_owned()),
        vim_keys: vec![VimMapping {
            mode: VimMapMode::Insert,
            keys: "jk".to_owned(),
            to: "<Esc>".to_owned(),
        }],
        terminal_enabled: Some(true),
        terminal_font: Some("Menlo".to_owned()),
        terminal_size: Some(12.0),
        terminal_font_weight: Some(450),
        terminal_cursor_style: Some(CursorStyle::Line),
        terminal_cursor_blinking: Some(false),
        terminal_scrollback: Some(5000),
        option_as_meta: Some(OptionAsMeta::Both),
        terminal_minimum_contrast: Some(4.5),
        terminal_shell: Some("wsl.exe -d Ubuntu".to_owned()),
        terminal_start_folder: Some("~/work".to_owned()),
        terminal_shell_integration: Some(false),
        terminal_mark_errors: Some(true),
        terminal_confirm_close: Some(false),
        terminal_restore_output: Some(false),
        terminal_prompt: Some(false),
        terminal_git_editor: Some(true),
        terminal_copy_on_select: Some(true),
        terminal_right_click: Some(TerminalRightClick::CopyOrPaste),
        terminal_bold_is_bright: Some(true),
        terminal_right: Some(true),
        terminal_vertical_tabs: Some(true),
        terminal_application_priority: Some(true),
        git_enabled: Some(true),
        git_confirm_push: Some(false),
        drop_folder: Some(FolderDrop::Add),
        find_in_files: Some(SearchStyle::Dialog),
        git_remember_credentials: Some(false),
        git_trust_all_repositories: Some(true),
        system_proxy: Some(false),
        network_proxy: Some("socks5h://proxy.example:1080".to_owned()),
        git_inline_blame: Some(false),
        git_commit_history: Some(true),
        git_line_counts: Some(false),
        git_auto_fetch: Some(true),
        git_forges: BTreeMap::from([("git.corp.com".into(), "gitlab".into())]),
        git_staging_area: Some(true),
        git_confirm_commit_all: Some(false),
        git_combined_diff: Some(true),
        repository_scan_depth: Some(4),
        git_worktree_root: Some("~/worktrees".to_string()),
        git_open_worktree: Some(WorktreeOpen::NewWindow),
        git_pull: Some(PullMode::Rebase),
        git_log_placement: Some(LogPlacement::Editor),
        git_path: Some("C:\\Tools\\wslgit.exe".to_string()),
        remote_enabled: Some(true),
        remote_remember_passwords: Some(false),
        remote_local_folders: BTreeMap::from([
            ("devbox:2222:/home/me".to_string(), r"Z:\".to_string()),
            ("me@build:/".to_string(), "~/mnt/build".to_string()),
        ]),
        remote_git_identity: Some(true),
        remote_hosts: BTreeMap::from([
            (
                "me@build:2222".to_owned(),
                RemoteHost {
                    lsp_commands: BTreeMap::from([("rust".to_owned(), Vec::new())]),
                    format_commands: BTreeMap::from([("python".to_owned(), NO_TOOL.to_owned())]),
                    shell: Some("/bin/zsh".to_owned()),
                    env: BTreeMap::from([("PATH".to_owned(), "/opt/x/bin:$PATH".to_owned())]),
                    server_dir: Some("/scratch/winc".to_owned()),
                    forward_ports: vec![ForwardPort {
                        host: "db.internal".to_owned(),
                        port: 5432,
                        local: Some(15432),
                    }],
                },
            ),
            ("devbox".to_owned(), RemoteHost::default()),
        ]),
        keymap: Some("eclipse".to_owned()),
        shortcuts: [
            ("quickOpen".to_owned(), vec!["cmd+p".to_owned()]),
            ("format".to_owned(), Vec::new()),
        ]
        .into(),
        git_worktree_copy: vec![".env*".to_string(), "config/local.toml".to_string()],
        git_generate_commit_message: Some(true),
        ai_protocol: Some(AiProtocol::Messages),
        ai_base_url: Some("http://localhost:11434/v1".to_string()),
        ai_model: Some("qwen3".to_string()),
        ai_reasoning_effort: Some("low".to_string()),
        ai_api_key: Some("sk-test".to_string()),
        ai_timeout: Some(120),
        ai_verify_certificate: Some(false),
        ai_headers: BTreeMap::from([("x-opencode-session".into(), "winc".into())]),
        files_exclude: Some(vec![".git".to_string(), "!.github".to_string()]),
        files_trim_trailing_whitespace: Some(true),
        files_insert_final_newline: Some(false),
        format_on_save: Some(false),
        format_on_save_exclude: vec!["markdown".to_string(), "yaml".to_string()],
        format_commands: BTreeMap::from([(
            "python".to_string(),
            "sh -c 'ruff format - | cat'".to_string(),
        )]),
        fix_on_save: Some(true),
        fix_commands: BTreeMap::from([("python".to_string(), "ruff check --fix -".to_string())]),
        lsp_enabled: Some(false),
        lsp_auto_start: Some(true),
        lsp_inlay_hints: Some(false),
        lsp_commands: BTreeMap::from([
            (
                "python".to_owned(),
                vec!["ty server".to_owned(), "ruff server".to_owned()],
            ),
            ("rust".to_owned(), vec!["rust-analyzer".to_owned()]),
        ]),
        lsp_servers: BTreeMap::from([
            (
                "rust-analyzer".to_owned(),
                LspServer {
                    settings: Json::parse(r#"{"rust-analyzer":{"check":{"command":"clippy"}}}"#),
                    initialization_options: Some(Json::Bool(true)),
                    env: BTreeMap::from([("RA_LOG".to_owned(), "info".to_owned())]),
                },
            ),
            ("clangd".to_owned(), LspServer::default()),
        ]),
    };

    let (parsed, problems) = Config::parse(&config.to_json());
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(parsed, config);

    // 手写的小数写回后保持原样：`f32` 按最短十进制写法输出，不补成 `12.300000190734863`。
    let odd = Config {
        editor_size: Some(12.3),
        ..Config::default()
    };
    assert!(
        odd.to_json().contains("\"size\": 12.3\n"),
        "{}",
        odd.to_json()
    );
}

#[test]
fn escapes_round_trip() {
    let text = r#"{"editor": {"font": "a\"b\\c\nd\u4e2d\ud83d\ude00"}}"#;
    let (config, problems) = Config::parse(text);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(config.editor_font.as_deref(), Some("a\"b\\c\nd中😀"));
}

#[test]
fn save_to_round_trips_and_creates_the_directory() {
    let dir = std::env::temp_dir().join(format!("winc-config-test-{}", std::process::id()));
    let path = dir.join("nested").join("config.json");
    let _ = std::fs::remove_dir_all(&dir);

    let config = Config {
        editor_font: Some("Menlo".to_string()),
        editor_size: Some(15.0),
        tab_width: Some(2),
        theme: Some(ThemeChoice::Dark),
        ..Config::default()
    };
    let saved = config
        .save_to(&path, &Config::default())
        .expect("写得进临时目录");
    assert_eq!(
        saved,
        Saved {
            config: config.clone(),
            backup: None
        }
    );

    let (loaded, problems) = Config::load_from(&path);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(loaded, config);
    // 改名后不应残留临时文件。
    assert!(!path.with_extension("json.tmp").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn to_json_writes_sections_in_a_fixed_order() {
    let config = Config {
        theme: Some(ThemeChoice::Auto),
        git_enabled: Some(true),
        editor_size: Some(13.0),
        editor_font: Some("Menlo".to_string()),
        format_commands: BTreeMap::from([("json".to_string(), "jq .".to_string())]),
        ..Config::default()
    };
    assert_eq!(
        config.to_json(),
        "{\n  \"editor\": {\n    \"font\": \"Menlo\",\n    \"size\": 13\n  },\n  \"git\": {\n    \
             \"enabled\": true\n  },\n  \"format\": {\n    \"commands\": {\n      \"json\": \
             \"jq .\"\n    }\n  },\n  \"theme\": \"auto\"\n}\n"
    );
    assert_eq!(Config::default().to_json(), "{}\n");
}

/// 挪过位置的设置：旧的位置仍然读入，写回时只写新的位置。
#[test]
fn moved_settings_are_read_from_the_old_place_and_written_to_the_new_one() {
    let (config, problems) = Config::parse(r#"{"git":{"systemProxy":false,"enabled":true}}"#);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(config.system_proxy, Some(false));
    // 两处都写了时以新的位置为准。
    let both = r#"{"git":{"systemProxy":false},"network":{"systemProxy":true}}"#;
    assert_eq!(Config::parse(both).0.system_proxy, Some(true));
    // 改名的设置同样处理，旧的开关值换成对应的选项。
    let renamed = Config::parse(r#"{"editor":{"newFileOnStartup":true}}"#).0;
    assert_eq!(renamed.startup_view, Some(StartupView::NewFile));
    let both = r#"{"editor":{"newFileOnStartup":true,"startupView":"terminal"}}"#;
    assert_eq!(
        Config::parse(both).0.startup_view,
        Some(StartupView::Terminal)
    );

    let dir = std::env::temp_dir().join(format!("winc-config-moved-{}", std::process::id()));
    let path = dir.join("config.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let old = r#"{"git":{"systemProxy":false,"enabled":true}}"#;
    std::fs::write(&path, old).unwrap();
    // 改了别的项：这一项搬到新的位置，值不变。
    let edited = Config {
        tab_width: Some(2),
        ..config.clone()
    };
    edited.save_to(&path, &config).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        Json::parse_jsonc(&text).unwrap().0,
        Json::parse_jsonc(
            r#"{"editor":{"tabWidth":2},"git":{"enabled":true},"network":{"systemProxy":false}}"#
        )
        .unwrap()
        .0
    );
    // 改了这一项本身。
    let base = Config::load_from(&path).0;
    let on = Config {
        system_proxy: Some(true),
        ..base.clone()
    };
    on.save_to(&path, &base).unwrap();
    assert_eq!(Config::load_from(&path).0.system_proxy, Some(true));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_keeps_keys_this_version_does_not_know() {
    let dir = std::env::temp_dir().join(format!("winc-config-merge-{}", std::process::id()));
    let path = dir.join("config.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        &path,
        r#"{"editor": {"size": 99, "font": "Menlo", "future": [1]}, "ui": 3, "later": {"a": 1}}"#,
    )
    .unwrap();

    let (mut config, problems) = Config::load_from(&path);
    assert_eq!(problems.len(), 4, "{problems:?}");
    let base = config.clone();
    config.editor_font = None;
    config.tab_width = Some(2);
    assert_eq!(config.save_to(&path, &base).unwrap().backup, None);

    let text = std::fs::read_to_string(&path).unwrap();
    let root = Json::parse(&text).unwrap();
    let root = root.as_object().unwrap();
    let editor = root["editor"].as_object().unwrap();
    // 不认识的键原样保留。修改过的项以内存中的设置为准：改了值的写新值，清除的不再写出。
    // 读入时忽略的值（`size: 99`）没有修改，原样保留，下次启动时仍然报告。
    assert_eq!(editor["future"], Json::Array(vec![Json::Number(1.0)]));
    assert_eq!(editor["tabWidth"], Json::Number(2.0));
    assert!(!editor.contains_key("font"));
    assert_eq!(editor["size"], Json::Number(99.0));
    assert_eq!(root["ui"], Json::Number(3.0));
    assert_eq!(root["later"], Json::object([("a", Json::Number(1.0))]));
    assert!(!path.with_extension("json.bak").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_writes_only_what_changed_and_keeps_edits_made_meanwhile() {
    let dir = std::env::temp_dir().join(format!("winc-config-edits-{}", std::process::id()));
    let path = dir.join("config.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&path, r#"{"editor": {"size": 13, "font": "Menlo"}}"#).unwrap();
    let (mut config, _) = Config::load_from(&path);
    let base = config.clone();

    // 程序运行期间，用户在其他位置修改了文件：改了字号，删除了字体，增加了主题。
    let edited = r#"{"editor": {"size": 16}, "theme": "dark", "ui": {"size": 14}}"#;
    std::fs::write(&path, edited).unwrap();
    // 设置页同时修改了自动换行和界面字号：只写入这两项，手动修改的项保留。
    // 两边都修改的项（界面字号）以设置页的值为准。
    config.word_wrap = Some(true);
    config.ui_size = Some(12.0);
    let saved = config.save_to(&path, &base).unwrap();

    let expected = Config {
        editor_size: Some(16.0),
        ui_size: Some(12.0),
        word_wrap: Some(true),
        theme: Some(ThemeChoice::Dark),
        ..Config::default()
    };
    assert_eq!(
        saved,
        Saved {
            config: expected.clone(),
            backup: None
        }
    );
    assert_eq!(Config::load_from(&path), (expected, Vec::new()));

    // 文件已被删除：只写入修改的那一项，内存中的其余设置不再写回。
    std::fs::remove_file(&path).unwrap();
    let mut config = saved.config.clone();
    config.tab_width = Some(4);
    let saved = config.save_to(&path, &saved.config).unwrap();
    let expected = Config {
        tab_width: Some(4),
        ..Config::default()
    };
    assert_eq!(saved.config, expected);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected.to_json());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_over_an_unreadable_file_backs_it_up_first() {
    let dir = std::env::temp_dir().join(format!("winc-config-backup-{}", std::process::id()));
    let path = dir.join("config.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // 缺少右括号：整份文件无法解析，读入时退回默认设置。
    let broken = "{\"editor\": {\"font\": \"Menlo\"}";
    std::fs::write(&path, broken).unwrap();

    let (mut config, problems) = Config::load_from(&path);
    assert_eq!(config, Config::default());
    assert_eq!(problems.len(), 1);
    let base = config.clone();
    config.word_wrap = Some(true);
    let backup = config.save_to(&path, &base).unwrap().backup.unwrap();

    assert_eq!(backup.path, path.with_extension("json.bak"));
    assert!(!backup.comments);
    assert_eq!(std::fs::read_to_string(&backup.path).unwrap(), broken);
    assert_eq!(Config::load_from(&path), (config.clone(), Vec::new()));
    // 新文件能读懂，之后的保存不再备份。
    assert_eq!(config.save_to(&path, &config).unwrap().backup, None);

    // 只有空白的文件没有可丢的内容，不备份。
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&path, " \n").unwrap();
    assert_eq!(config.save_to(&path, &base).unwrap().backup, None);
    assert!(!path.with_extension("json.bak").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn configs_are_read_as_jsonc_and_comments_are_kept_aside_when_writing() {
    let dir = std::env::temp_dir().join(format!("winc-config-jsonc-{}", std::process::id()));
    let path = dir.join("config.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // 按 JSONC 解析：允许注释、最后一项后面的逗号和开头的 BOM。
    let text = "\u{feff}{\n  // 写代码用的字号\n  \"editor\": {\"size\": 16,},\n}\n";
    std::fs::write(&path, text).unwrap();
    let (mut config, problems) = Config::load_from(&path);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(config.editor_size, Some(16.0));

    // 写出的文件不保留注释：先另存原文件，再正常写入设置。
    let base = config.clone();
    config.word_wrap = Some(true);
    let saved = config.save_to(&path, &base).unwrap();
    let backup = saved.backup.unwrap();
    assert!(backup.comments);
    assert_eq!(std::fs::read_to_string(&backup.path).unwrap(), text);
    assert_eq!(saved.config, config);
    assert_eq!(Config::load_from(&path), (config.clone(), Vec::new()));
    // 文件中已没有注释，之后不再另存；只有末尾逗号的文件同样不另存。
    assert_eq!(config.save_to(&path, &config).unwrap().backup, None);
    std::fs::write(&path, "{\"editor\": {\"size\": 16,},}").unwrap();
    assert_eq!(config.save_to(&path, &config).unwrap().backup, None);

    let (project, problems) =
        Config::parse_project("{\n  // 团队用的\n  \"format\": {\"onSave\": true,},\n}");
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(project.format_on_save, Some(true));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn config_path_lands_in_the_platform_directory() {
    let path = config_path().expect("总能算出配置路径");
    assert!(path.ends_with("winc/config.json"), "{}", path.display());
    assert_eq!(themes_dir(), Some(path.with_file_name("themes")));

    if cfg!(target_os = "macos") {
        assert!(path.to_string_lossy().contains("Application Support"));
    }
}

#[test]
fn the_vim_section_reads_writes_and_reports_bad_values() {
    let (config, problems) = Config::parse(
        r#"{ "vim": { "enabled": true, "clipboard": "yank",
             "ignoreCase": true, "smartCase": true, "scrollOff": 5,
             "handleKeys": { "Ctrl+F": "vim", "ctrl+d": "app" } } }"#,
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(config.vim_enabled, Some(true));
    assert_eq!(config.vim_clipboard, Some(VimClipboard::Yank));
    assert_eq!(
        (config.vim_ignore_case, config.vim_smart_case),
        (Some(true), Some(true))
    );
    assert_eq!(config.vim_scroll_off, Some(5));
    // 按键的名字统一为小写，按名字排序。
    assert_eq!(
        config.vim_handle_keys,
        [("ctrl+d".to_owned(), false), ("ctrl+f".to_owned(), true)]
    );
    let (again, problems) = Config::parse(&config.to_json());
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(again, config);

    // 默认关闭；写法有误的项逐个报告并忽略。
    assert_eq!(Config::default().vim_enabled, None);
    let (config, problems) = Config::parse(
        r#"{ "vim": { "enabled": "yes", "clipboard": "all",
             "handleKeys": { "ctrl+f": "vim", "ctrl+d": 1 } } }"#,
    );
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(
        problems[2].starts_with("vim.handleKeys.ctrl+d"),
        "{problems:?}"
    );
    assert_eq!((config.vim_enabled, config.vim_clipboard), (None, None));
    assert_eq!(config.vim_handle_keys, [("ctrl+f".to_owned(), true)]);
    let (config, problems) = Config::parse(r#"{ "vim": { "handleKeys": [] } }"#);
    assert_eq!((problems.len(), config.vim_handle_keys.len()), (1, 0));
    // 保留的行数：非整数与超出范围的值各报告一次。
    let (config, problems) = Config::parse(r#"{ "vim": { "scrollOff": 2.5 } }"#);
    assert_eq!((problems.len(), config.vim_scroll_off), (1, None));
    let (config, problems) = Config::parse(r#"{ "vim": { "scrollOff": 1000, "smartCase": 1 } }"#);
    assert_eq!((problems.len(), config.vim_scroll_off), (2, None));
    assert_eq!(config.vim_smart_case, None);
}

#[test]
fn vim_mappings_are_read_in_order_and_bad_items_are_reported() {
    let (config, problems) = Config::parse(
        r#"{ "vim": { "timeoutLen": 300, "leader": ",", "relativeNumber": true,
             "yankHighlight": 200,
             "keys": [ { "mode": "insert", "keys": "jk", "to": "<Esc>" },
                       { "mode": "normal", "keys": "<Leader>w", "to": "Save" },
                       { "mode": "operator", "keys": "L", "to": "$" } ] } }"#,
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        (config.vim_timeout_len, config.vim_leader.as_deref()),
        (Some(300), Some(","))
    );
    let modes: Vec<VimMapMode> = config.vim_keys.iter().map(|mapping| mapping.mode).collect();
    assert_eq!(
        modes,
        [VimMapMode::Insert, VimMapMode::Normal, VimMapMode::Operator]
    );
    assert_eq!(config.vim_keys[1].to, "Save");
    assert_eq!(
        (config.vim_relative_number, config.vim_yank_highlight),
        (Some(true), Some(200))
    );
    let (again, problems) = Config::parse(&config.to_json());
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(again, config);

    // 缺少字段或模式写错的项逐个报告，其余的项保留。
    let (config, problems) = Config::parse(
        r#"{ "vim": { "timeoutLen": 1.5, "leader": "",
             "keys": [ { "mode": "select", "keys": "a", "to": "b" },
                       { "mode": "visual", "keys": "Q", "to": "d" },
                       { "mode": "normal", "keys": "x" } ] } }"#,
    );
    assert_eq!(problems.len(), 4, "{problems:?}");
    assert!(problems[0].starts_with("vim.keys[0]"), "{problems:?}");
    assert_eq!((config.vim_timeout_len, config.vim_leader), (None, None));
    assert_eq!(config.vim_keys.len(), 1);
    let (config, problems) = Config::parse(r#"{ "vim": { "keys": {} } }"#);
    assert_eq!((problems.len(), config.vim_keys.len()), (1, 0));
}

#[test]
fn open_worktree_reads_its_three_values_and_rejects_others() {
    for (text, expected) in [
        ("ask", WorktreeOpen::Ask),
        ("newWindow", WorktreeOpen::NewWindow),
        ("currentWindow", WorktreeOpen::CurrentWindow),
    ] {
        let json = format!(r#"{{ "git": {{ "openWorktree": "{text}" }} }}"#);
        let (config, problems) = Config::parse(&json);
        assert_eq!(config.git_open_worktree, Some(expected));
        assert!(problems.is_empty(), "{problems:?}");
    }
    let (config, problems) = Config::parse(r#"{ "git": { "openWorktree": "tab" } }"#);
    assert_eq!(config.git_open_worktree, None);
    assert_eq!(problems.len(), 1);
}

#[test]
fn pull_reads_its_three_values_and_rejects_others() {
    for (text, expected) in [
        ("config", PullMode::Config),
        ("merge", PullMode::Merge),
        ("rebase", PullMode::Rebase),
    ] {
        let json = format!(r#"{{ "git": {{ "pull": "{text}" }} }}"#);
        let (config, problems) = Config::parse(&json);
        assert_eq!(config.git_pull, Some(expected));
        assert!(problems.is_empty(), "{problems:?}");
    }
    let (config, problems) = Config::parse(r#"{ "git": { "pull": "ff" } }"#);
    assert_eq!(config.git_pull, None);
    assert_eq!(problems.len(), 1);
}

#[test]
fn log_placement_reads_panel_or_editor_and_rejects_others() {
    for (text, expected) in [
        ("panel", LogPlacement::Panel),
        ("editor", LogPlacement::Editor),
    ] {
        let json = format!(r#"{{ "git": {{ "logPlacement": "{text}" }} }}"#);
        let (config, problems) = Config::parse(&json);
        assert_eq!(config.git_log_placement, Some(expected));
        assert!(problems.is_empty(), "{problems:?}");
    }
    let (config, problems) = Config::parse(r#"{ "git": { "logPlacement": "tab" } }"#);
    assert_eq!(config.git_log_placement, None);
    assert_eq!(problems.len(), 1);
}

#[test]
fn a_setting_can_be_checked_and_unset_by_name() {
    let text = r#"{"editor": {"size": 15, "minimap": true}, "theme": "dark"}"#;
    let (mut config, problems) = Config::parse(text);
    assert!(problems.is_empty());
    assert!(config.is_set("editor.size") && config.is_set("editor.minimap"));
    assert!(config.is_set("theme"));
    assert!(!config.is_set("editor.wordWrap") && !config.is_set("editor.unknown"));
    config.unset("editor.size");
    config.unset("theme");
    assert_eq!((config.editor_size, config.theme), (None, None));
    assert_eq!(config.minimap, Some(true));
    // 写出再读入不改变内容。
    let mut same = config.clone();
    same.unset("editor.wordWrap");
    assert_eq!(same, config);
}

/// 写有接口密钥或代理地址的配置文件只有本人可以读写；都没有时保持原有的权限。
#[cfg(unix)]
#[test]
fn a_config_with_credentials_is_private() {
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!("winc-config-key-{}", std::process::id()));
    let path = dir.join("config.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&path, "{}").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;

    let plain = Config {
        tab_width: Some(2),
        ..Config::default()
    };
    plain.save_to(&path, &Config::default()).unwrap();
    assert_eq!(mode(&path), 0o644);
    let keyed = Config {
        ai_api_key: Some("sk-test".into()),
        ..plain.clone()
    };
    keyed.save_to(&path, &plain).unwrap();
    assert_eq!(mode(&path), 0o600);
    // 代理地址可能带着用户名和密码。
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let proxied = Config {
        network_proxy: Some("http://u:p@proxy.example:8080".into()),
        ..plain.clone()
    };
    proxied.save_to(&path, &plain).unwrap();
    assert_eq!(mode(&path), 0o600);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 代理地址：协议省略时补上 HTTP 并且必须写端口，末尾可以带 `/`；无效的地址留在配置中供修改，
/// 报告的问题不带地址本身。
#[test]
fn proxy_addresses_are_checked_and_bare_ones_use_http() {
    for (address, used) in [
        ("127.0.0.1:7890", "http://127.0.0.1:7890"),
        ("http://127.0.0.1:7890/", "http://127.0.0.1:7890/"),
        ("https://proxy.example", "https://proxy.example"),
        (
            "socks5h://u:p%40ss@[::1]:1080",
            "socks5h://u:p%40ss@[::1]:1080",
        ),
    ] {
        assert_eq!(Config::proxy_address(address).as_deref(), Some(used));
    }
    for address in [
        "",
        "proxy.example",
        "http://:8080",
        "gopher://proxy.example:70",
        "http://proxy.example:0",
        "http://proxy.example:65536",
        "http://proxy.example:80/path",
        "http://proxy.example:80?query",
        "https://user:secret@",
        "http://[bad]:80",
        "http://proxy.example:80 ",
    ] {
        assert_eq!(Config::proxy_address(address), None, "{address}");
    }

    let (config, problems) = Config::parse(r#"{"network":{"proxy":"https://user:secret@"}}"#);
    assert_eq!(
        config.network_proxy.as_deref(),
        Some("https://user:secret@")
    );
    assert_eq!(problems.len(), 1);
    assert!(!problems[0].contains("secret"));
}

/// 长行参考线的列：整数且在范围内的项按出现的顺序保留，重复的只留一个，其余的项忽略并逐项报告。
#[test]
fn rulers_keep_valid_columns_in_order() {
    let (config, problems) =
        Config::parse(r#"{"editor": {"rulers": [120, 0, "80", 80.5, 80, 1001, 120]}}"#);
    assert_eq!(config.editor_rulers, [120, 80]);
    assert_eq!(problems.len(), 4, "{problems:?}");
    assert!(problems[0].contains("editor.rulers"), "{problems:?}");
    let (config, problems) = Config::parse(r#"{"editor": {"rulers": 80}}"#);
    assert!(config.editor_rulers.is_empty());
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn split_preview_position_defaults_to_right_and_round_trips() {
    let (unset, problems) = Config::parse("{}");
    assert!(problems.is_empty());
    assert_eq!(unset.split_preview_position, None);
    assert_eq!(
        unset.split_preview_position.unwrap_or_default(),
        SplitPosition::Right
    );
    assert!(!unset.to_json().contains("splitPreviewPosition"));

    for (value, position) in ["right", "left", "bottom", "top"]
        .iter()
        .zip(SplitPosition::ALL)
    {
        let json = format!(r#"{{"markdown":{{"splitPreviewPosition":"{value}"}}}}"#);
        let (config, problems) = Config::parse(&json);
        assert!(problems.is_empty());
        assert_eq!(config.split_preview_position, Some(position));
        let saved = config.to_json();
        assert!(saved.contains(&format!(r#""splitPreviewPosition": "{value}""#)));
        assert_eq!(Config::parse(&saved), (config, Vec::new()));
    }

    let (invalid, problems) = Config::parse(r#"{"markdown":{"splitPreviewPosition":"below"}}"#);
    assert_eq!(invalid.split_preview_position, None);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("markdown.splitPreviewPosition"));
}

/// `editor.bracketPairGuides` 和 `editor.bracketPairGuidesHorizontal` 读三个取值。
#[test]
fn bracket_guides_read_their_values() {
    for (value, expected) in [
        ("false", BracketGuides::Off),
        ("true", BracketGuides::All),
        (r#""active""#, BracketGuides::Active),
    ] {
        let text = format!(
            r#"{{"editor":{{"bracketPairGuides":{value},"bracketPairGuidesHorizontal":{value}}}}}"#
        );
        let (config, problems) = Config::parse(&text);
        assert!(problems.is_empty(), "{value}: {problems:?}");
        assert_eq!(config.bracket_pair_guides, Some(expected));
        assert_eq!(config.bracket_pair_guides_horizontal, Some(expected));
        assert_eq!(Config::parse(&config.to_json()).0, config);
    }
    let (config, problems) = Config::parse(r#"{"editor":{"bracketPairGuides":"all"}}"#);
    assert_eq!(config.bracket_pair_guides, None);
    assert!(!problems.is_empty());
}

/// `remote.hosts` 中写错的主机、重复的主机、不认识的键和不可用的变量名各报告一次，其余仍然读入。
#[test]
fn remote_hosts_report_each_mistake_and_keep_the_rest() {
    let (config, problems) = Config::parse(
        r#"{"remote":{"hosts":{
            "me@build:2222":{"shell":" /bin/zsh ","env":{"JAVA_HOME":"/opt/jdk","A=B":"x"},"color":1},
            "me@build:2222 ":{},
            "not a host":{}
        }}}"#,
    );
    assert_eq!(problems.len(), 4, "{problems:?}");
    let host = config.host("me@build:2222").unwrap();
    assert_eq!(host.shell.as_deref(), Some("/bin/zsh"));
    assert_eq!(host.env.keys().collect::<Vec<_>>(), ["JAVA_HOME"]);
    assert_eq!(config.remote_hosts.len(), 1);
}

/// 转发的端口写法：端口、主机加端口、方括号中的 IPv6 地址；不合法的写法认不出，且不能含可以
/// 改变 `-L` 参数的字符。
#[test]
fn forwarded_ports_are_parsed_from_their_remote_side() {
    let parsed = |text: &str| ForwardPort::parse(text).map(|p| (p.host, p.port));
    assert_eq!(parsed("5173"), Some(("localhost".into(), 5173)));
    assert_eq!(
        parsed(" db.internal:5432 "),
        Some(("db.internal".into(), 5432))
    );
    assert_eq!(parsed("[::1]:80"), Some(("::1".into(), 80)));
    for bad in [
        "",
        "0",
        "65536",
        "::1:80",
        "a b:1",
        "a/b:1",
        "me@host:1",
        "host:",
        ":80",
    ] {
        assert_eq!(parsed(bad), None, "{bad:?}");
    }
    assert_eq!(ForwardPort::parse("[::1]:80").unwrap().remote(), "[::1]:80");
    assert_eq!(ForwardPort::parse("localhost:80").unwrap().remote(), "80");
}
