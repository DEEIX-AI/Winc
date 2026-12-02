//! 导航与键位的测试：命令面板（⇧⌘P）、转到定义（F12）、查找引用（⇧F12）、转到符号（⌘F12、⇧⌘O）、
//! 后退与前进、快捷键、编辑命令，以及粘滞滚动。

use super::*;
use crate::app::editor::definition::PlacesKind;

/// 创建一个小型 Python 项目并返回其目录。
///
/// `main.py` 使用 `helper`，而 `helper` 定义在 `lib/util.py` 中；`load` 在 `lib/util.py`
/// 和 `lib/other.py` 中都有定义。
pub(in crate::app::snapshot) fn navigation_folder(name: &str) -> PathBuf {
    let dir = winc_config::files::canonicalize(sample_folder(name)).unwrap();
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(
        dir.join("main.py"),
        "from lib.util import helper\n\ndef run():\n    total = 1\n    return helper(total)\n\nload()\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("lib/util.py"),
        "def helper(x):\n    return x\n\ndef load():\n    pass\n",
    )
    .unwrap();
    std::fs::write(dir.join("lib/other.py"), "def load():\n    pass\n").unwrap();
    dir
}

/// 将光标放在当前文档中 `word` 第 `nth` 次出现（从 0 起）的位置，偏移为词首之后 1 个字符。
fn caret_on(app: &mut App, word: &str, nth: usize) {
    let text = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap();
    let at = text.match_indices(word).nth(nth).unwrap().0;
    let pos = text[..at].chars().count() + 1;
    app.select(pos, pos);
}

fn selected_text(app: &App) -> String {
    let doc = app.editor.active().unwrap();
    let s = doc.selection;
    doc.text_range(s.from(), s.to()).unwrap()
}

fn active_name(app: &App) -> String {
    app.editor.active().unwrap().name().into_owned()
}

#[test]
fn go_to_definition_tries_this_file_then_the_project() {
    let dir = navigation_folder("definition");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));

    // 定义在当前文件中的局部变量：跳转到其上方的定义处。
    caret_on(&mut app, "total", 1);
    app.go_to_definition();
    assert_eq!(active_name(&app), "main.py");
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()), (3, 4));
    assert_eq!(selected_text(&app), "total");

    // 定义在其他文件中且只有一处：直接打开该文件，并选中名字。
    caret_on(&mut app, "helper", 1);
    app.go_to_definition();
    assert_eq!(active_name(&app), "util.py");
    assert_eq!(selected_text(&app), "helper");
    assert_eq!(app.focus, Focus::Editor);

    // 光标已在定义处：改为列出用法（全字匹配，不含定义本身），可以筛选，回车跳转并选中名字。
    app.go_to_definition();
    assert!(app.overlays.picker.open);
    let places = app.overlays.picker.places.clone().unwrap();
    assert_eq!(places.kind, PlacesKind::Usages);
    let listed: Vec<(&str, usize)> = places
        .items
        .iter()
        .map(|p| (p.relative.as_str(), p.line))
        .collect();
    assert_eq!(listed, [("main.py", 0), ("main.py", 4)]);
    app.overlays.picker.input.set_text("return");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits, [1]);
    app.picker_accept();
    assert_eq!(active_name(&app), "main.py");
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()), (4, 11));
    assert_eq!(selected_text(&app), "helper");

    // 已定义但没有其他用法：在名字上方弹出提示气泡，不写入状态栏。
    caret_on(&mut app, "run", 0);
    app.go_to_definition();
    assert!(!app.overlays.picker.open);
    assert_eq!(
        app.jumps.name_hint.as_ref().map(|h| h.text.as_str()),
        Some("未找到「run」的其他用法")
    );

    // 有多处定义：列在卡片中，同一目录的排在前面；可以筛选，回车跳转。
    app.open_path(&dir.join("main.py"));
    caret_on(&mut app, "load", 0);
    app.go_to_definition();
    assert!(app.overlays.picker.open);
    let places = app.overlays.picker.places.clone().unwrap();
    let listed: Vec<&str> = places.items.iter().map(|p| p.relative.as_str()).collect();
    assert_eq!(listed, ["lib/other.py", "lib/util.py"]);
    app.overlays.picker.input.set_text("util");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits, [1]);
    app.picker_accept();
    assert!(!app.overlays.picker.open && app.overlays.picker.places.is_none());
    assert_eq!(active_name(&app), "util.py");
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()), (3, 4));

    // 两种失败情形：找不到定义；光标处不是名称。
    app.open_path(&dir.join("main.py"));
    caret_on(&mut app, "import", 0);
    app.go_to_definition();
    assert_eq!(
        app.jumps.name_hint.as_ref().map(|h| h.text.as_str()),
        Some("未找到「import」的定义")
    );
    app.select(1, 1);
    app.run(Command::Insert("  ".into()));
    caret_on(&mut app, "  ", 0);
    app.go_to_definition();
    assert_eq!(
        app.jumps.name_hint.as_ref().map(|h| h.text.as_str()),
        Some("光标处无可查找的名称")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 后接代码块的 C 宏调用跳到头文件中的 `#define`；从定义查找用法时列出各处调用。
#[test]
fn c_macro_calls_jump_to_the_header_and_remain_in_references() {
    let dir = sample_folder("c-macro-navigation");
    let file = dir.join("main.c");
    let main = "#include \"loop.h\"\n\nint sum_indexes(void) {\n    int sum = 0;\n\
                    each_index(i, 3) {\n        sum += i;\n    }\n\
                    each_index(i, 2) {\n        sum += i;\n    }\n    return sum;\n}\n";
    std::fs::write(&file, main).unwrap();
    std::fs::write(
        dir.join("loop.h"),
        "#define each_index(i, n) for (int i = 0; i < (n); ++i)\n",
    )
    .unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&file);

    caret_on(&mut app, "each_index", 0);
    app.go_to_definition();
    assert_eq!(active_name(&app), "loop.h");
    assert_eq!(selected_text(&app), "each_index");

    app.go_to_definition();
    let places = app.overlays.picker.places.as_ref().unwrap();
    assert_eq!(places.kind, PlacesKind::Usages);
    let listed: Vec<_> = places
        .items
        .iter()
        .map(|p| (p.relative.as_str(), p.line))
        .collect();
    assert_eq!(listed, [("main.c", 4), ("main.c", 7)]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 转到定义和查找用法一并搜索附加的目录，其中的文件和快速打开一样以目录名开头。
#[test]
fn definitions_and_usages_reach_added_folders() {
    let main = winc_config::files::canonicalize(sample_folder("definition-main")).unwrap();
    let vendor = winc_config::files::canonicalize(sample_folder("definition-vendor")).unwrap();
    std::fs::write(main.join("app.py"), "w = Widget()\n").unwrap();
    std::fs::write(
        vendor.join("lib.py"),
        "class Widget:\n    pass\n\ndef build():\n    count = 1\n    count += 1\n    return count\n",
    )
    .unwrap();
    std::fs::write(vendor.join("use.py"), "x = Widget()\n").unwrap();
    let mut app = app_with(&main, false);
    app.add_folder(&vendor);
    app.open_path(&main.join("app.py"));

    // 定义只在附加目录中：直接跳过去。
    caret_on(&mut app, "Widget", 0);
    app.go_to_definition();
    assert_eq!(
        app.editor.active().unwrap().path,
        Some(vendor.join("lib.py"))
    );

    // 在定义处列出用法：根目录和附加目录中的都在。
    app.go_to_definition();
    let places = app.overlays.picker.places.clone().unwrap();
    assert_eq!(places.kind, PlacesKind::Usages);
    let mut listed: Vec<&str> = places.items.iter().map(|p| p.relative.as_str()).collect();
    listed.sort_unstable();
    assert_eq!(listed, ["app.py", "definition-vendor/use.py"]);
    app.close_picker();

    // 当前文件在附加目录中时，它里面的位置也以目录名开头。
    caret_on(&mut app, "count", 0);
    app.go_to_definition();
    let places = app.overlays.picker.places.clone().unwrap();
    assert!(
        (places.items.iter()).all(|p| p.relative == "definition-vendor/lib.py"),
        "{:?}",
        places.items.iter().map(|p| &p.relative).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&main);
    let _ = std::fs::remove_dir_all(&vendor);
}

/// 回归：光标在 `struct Item0` 上列出用法时，其他文件中各自定义的同名 `struct Item0` 被当成
/// 用法；注释、字符串和文档中的同名文字也被列出；局部变量在整个项目中查找。
/// 终端在右侧时，定义的浮窗仍在名字下方，不挪到编辑区正中，也不伸到终端上。
#[cfg(unix)]
#[test]
fn the_places_popup_stays_by_the_name_with_the_terminal_right() {
    let dir = navigation_folder("places-terminal-right");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));
    crate::app::snapshot::terminal::show_terminal(&mut app, "$ ");
    app.config.terminal_right = Some(true);
    app.focus = Focus::Editor;
    app.relayout();

    caret_on(&mut app, "load", 0);
    app.go_to_definition();
    assert!(app.overlays.picker.places.is_some());
    paint(&mut app);
    let anchor = app.overlays.picker.places.as_ref().unwrap().anchor;
    let (x, _) = app.anchor_point(anchor).unwrap();
    let (picker, editor) = (app.layout.picker, app.layout.editor);
    let right = editor.right() - crate::theme::SCROLLBAR_HIT - 8.0;
    let near = (x - 12.0).min(right - picker.w).max(editor.x + 8.0).round();
    assert_eq!(picker.x, near);
    assert!(picker.right() <= editor.right());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 项目里找不到定义时到被忽略的依赖目录（`node_modules`）里找，很快找到时不提示正在查找；那里也
/// 没有时才提示找不到。
#[test]
fn definitions_fall_back_to_dependency_folders() {
    let dir = winc_config::files::canonicalize(sample_folder("definition-deps")).unwrap();
    let lib = dir.join("node_modules/left-pad");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(dir.join(".ignore"), "node_modules/\n").unwrap();
    std::fs::write(
        lib.join("index.js"),
        "function leftPad(text, n) {\n  return text;\n}\n",
    )
    .unwrap();
    std::fs::write(dir.join("main.js"), "leftPad('a', 2);\nmissingThing();\n").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.js"));

    // 很快找到时直接跳过去，不留下「正在依赖目录中查找」的提示。
    caret_on(&mut app, "leftPad", 0);
    app.go_to_definition();
    assert_eq!(active_name(&app), "index.js");
    assert_eq!(selected_text(&app), "leftPad");
    assert!(app.jumps.name_hint.is_none());

    app.open_path(&dir.join("main.js"));
    caret_on(&mut app, "missingThing", 0);
    app.go_to_definition();
    assert_eq!(active_name(&app), "main.js");
    let hint = app.jumps.name_hint.as_ref().map(|h| h.text.clone());
    let expected = winc_i18n::t!("editor-definition-not-found", name = "missingThing");
    assert_eq!(hint, Some(expected));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn usages_skip_other_definitions_comments_and_unrelated_files() {
    let dir = winc_config::files::canonicalize(sample_folder("usages")).unwrap();
    std::fs::write(
        dir.join("large.rs"),
        "//! 自动生成的测试文件。\nuse std::collections::HashMap;\n\nstruct Item0 {\n    name: String,\n}\n\
         // Item0 is documented in README\nfn make() -> Item0 { let s = \"Item0\"; todo!() }\n\
         fn run() {\n    let value_13 = 1;\n    let y = value_13 + 1;\n}\n\
         fn second() {\n    let value_13 = 3;\n    let w = value_13;\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("huge.rs"),
        "struct Item0 {\n}\nfn other() {\n    let value_13 = 2;\n    let z = value_13;\n}\n",
    )
    .unwrap();
    std::fs::write(dir.join("medium.rs"), "struct Item0 {\n}\n").unwrap();
    std::fs::write(dir.join("user.rs"), "fn use_it(x: Item0) {}\n").unwrap();
    std::fs::write(dir.join("README.md"), "Item0 is a struct.\n").unwrap();
    std::fs::write(
        dir.join("again.py"),
        "def f():\n    total = 1\n    total = 2\n    return total\n",
    )
    .unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("large.rs"));

    // 同名定义、注释、字符串和 Markdown 中的 `Item0` 都不是用法。
    caret_on(&mut app, "Item0", 0);
    app.go_to_definition();
    assert!(app.overlays.picker.open);
    let places = app.overlays.picker.places.clone().unwrap();
    assert_eq!(places.kind, PlacesKind::Usages);
    let listed: Vec<(&str, usize)> = places
        .items
        .iter()
        .map(|p| (p.relative.as_str(), p.line))
        .collect();
    assert_eq!(listed, [("large.rs", 7), ("user.rs", 0)]);
    app.close_picker();

    // 局部变量只在所在的函数中查找：唯一的用法直接跳转；其他文件或同一文件其他函数中的同名
    // 局部变量均不计入。
    caret_on(&mut app, "value_13", 0);
    app.go_to_definition();
    assert!(!app.overlays.picker.open);
    assert_eq!(active_name(&app), "large.rs");
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()), (10, 12));

    // 重新赋值不算定义：跳到之前的定义。
    app.open_path(&dir.join("again.py"));
    caret_on(&mut app, "total", 1);
    app.go_to_definition();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()), (1, 4));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn find_references_is_a_whole_word_project_search() {
    let dir = navigation_folder("references");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));
    caret_on(&mut app, "helper", 1);

    app.find_references();
    assert_eq!(app.panels.global.query.text(), "helper");
    assert!(
        app.panels.global.whole_word
            && app.panels.global.case_sensitive
            && !app.panels.global.regex
    );
    assert_eq!(app.focus, Focus::Results);
    app.panels.global.engine.wait();
    app.poll_global();
    let files: Vec<&str> = app
        .panels
        .global
        .engine
        .results
        .iter()
        .map(|f| f.relative.as_str())
        .collect();
    assert_eq!(files, ["lib/util.py", "main.py"]);
    assert_eq!(app.panels.global.engine.total(), 3);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn command_palette_runs_commands_and_remembers_them() {
    let dir = navigation_folder("palette");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));

    // ⇧⌘P：复用快速打开的卡片，输入框预填 `>`，列出的是命令。
    app.open_palette();
    assert!(app.overlays.picker.open && app.picker_lists_commands());
    assert_eq!(app.overlays.picker.input.text(), ">");
    // 输入的字符接在 `>` 之后。
    app.edit_field(|f| f.insert("撤"));
    assert_eq!(app.overlays.picker.input.text(), ">撤");
    assert_eq!(palette()[app.overlays.picker.hits[0]].title(), "撤销");
    app.overlays.picker.input.set_text(">");
    app.picker_refresh();
    // 模块关闭时（Git）其命令不列出；开发构建没有要安装的 `winc` 命令，同样不列出。
    // Markdown 的写作命令只在编辑 Markdown 时列出，预览显示方式只在能预览的文件中列出。
    let installable = |a: &&crate::keymap::Action| {
        use crate::keymap::Action::{
            DiffCopyToLeft, DiffCopyToRight, InstallShellCommand, MoveToSplitDown,
            MoveToSplitRight, NextPane, PreviousPane, SendHttpRequest, ShowPreviewOnly,
            ShowPreviewSource, ShowPreviewSplit, ToggleExpandedPane, UninstallShellCommand,
            Unsplit,
        };
        // 窗格、HTTP 请求和复制改动的命令按当前标签和界面状态显示。
        !a.markdown_only()
            && !matches!(
                a,
                InstallShellCommand
                    | UninstallShellCommand
                    | Unsplit
                    | NextPane
                    | PreviousPane
                    | ToggleExpandedPane
                    | MoveToSplitRight
                    | MoveToSplitDown
                    | SendHttpRequest
                    | ShowPreviewSource
                    | ShowPreviewSplit
                    | ShowPreviewOnly
                    | DiffCopyToLeft
                    | DiffCopyToRight
            )
    };
    let always = (palette().iter())
        .filter(|a| a.module().is_none())
        .filter(installable)
        .count();
    assert_eq!(app.overlays.picker.hits.len(), always);

    // 中文名和英文名都能搜索；回车执行选中的命令。
    app.overlays.picker.input.set_text(">toggle comment");
    app.picker_refresh();
    assert_eq!(palette()[app.overlays.picker.hits[0]].title(), "切换行注释");
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap()
            .starts_with("# from lib")
    );

    // 再次打开：最近执行过的命令排在最前面。
    app.open_palette();
    assert_eq!(palette()[app.overlays.picker.hits[0]].title(), "切换行注释");
    assert_eq!(app.overlays.picker.recent, 1);

    // 删除 `>`：回到文件列表。
    app.overlays.picker.input.set_text("util");
    app.picker_refresh();
    assert!(!app.picker_lists_commands());
    let first = app
        .overlays
        .picker
        .index
        .file(app.overlays.picker.hits[0])
        .unwrap()
        .path
        .to_owned();
    assert!(first.ends_with("util.py"), "{first}");
    app.close_picker();

    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回当前文档的名称和光标所在的行号（从 0 起）。
fn where_am_i(app: &App) -> (String, usize) {
    let doc = app.editor.active().unwrap();
    (
        active_name(app),
        doc.text().pos_to_line_col(doc.selection.head).0,
    )
}

#[test]
fn back_and_forward_retrace_jumps() {
    let dir = navigation_folder("back-forward");
    let long: String = (0..200).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("long.txt"), long).unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));
    app.track_navigation();

    // 转到定义跳到另一个文件，再跳到较远的第 150 行，之后在附近小幅移动到第 153 行
    // （此处行号从 1 起，与界面一致）。
    caret_on(&mut app, "helper", 1);
    app.track_navigation();
    app.go_to_definition();
    app.track_navigation();
    app.open_path(&dir.join("long.txt"));
    app.track_navigation();
    app.goto_line("150");
    app.track_navigation();
    app.goto_line("153");
    app.track_navigation();

    app.navigate(false);
    assert_eq!(where_am_i(&app), ("long.txt".to_owned(), 0));
    app.navigate(false);
    assert_eq!(where_am_i(&app), ("util.py".to_owned(), 0));
    app.navigate(false);
    // 回到跳离之前光标所在的位置。
    assert_eq!(where_am_i(&app), ("main.py".to_owned(), 4));
    assert_eq!(app.focus, Focus::Editor);
    // 已到历史起点：位置不变。
    app.navigate(false);
    assert_eq!(where_am_i(&app), ("main.py".to_owned(), 4));

    app.navigate(true);
    app.navigate(true);
    app.navigate(true);
    // 附近的小幅移动并入了跳转的那一条记录：前进回到的是最后停留的那一行。
    assert_eq!(where_am_i(&app), ("long.txt".to_owned(), 152));
    let doc = app.editor.active().unwrap();
    let visible = app.visible_lines() as f64;
    assert!((doc.scroll_line..doc.scroll_line + visible).contains(&152.0));

    // 标签已关闭时，后退会重新打开；文件已不存在的记录被跳过。
    app.navigate(false);
    app.navigate(false);
    assert_eq!(active_name(&app), "util.py");
    let util = app.editor.active.unwrap();
    app.close_tab(util);
    app.track_navigation();
    std::fs::remove_file(dir.join("long.txt")).unwrap();
    let long = app
        .editor
        .documents
        .iter()
        .position(|d| d.name() == "long.txt")
        .unwrap();
    app.close_tab(long);
    app.track_navigation();
    app.navigate(false);
    assert_eq!(active_name(&app), "util.py");
    app.navigate(true);
    assert_eq!(where_am_i(&app).0, "main.py");
    assert!(!app.jumps.navigation.can_go(true));

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 在 `dir` 中创建一个很长的 Python 文件并返回其路径。
///
/// 开头是一个类，中间隔着 200 行赋值语句，最后是两个函数。
pub(in crate::app::snapshot) fn long_python(dir: &Path) -> PathBuf {
    let mut text = String::from("class Shop:\n    def total(self):\n        pass\n");
    for i in 0..200 {
        text.push_str(&format!("x{i} = {i}\n"));
    }
    text.push_str("def render():\n    pass\n\ndef main():\n    pass\n");
    let path = dir.join("shop.py");
    std::fs::write(&path, text).unwrap();
    path
}

fn symbol_names(app: &App) -> Vec<String> {
    let list = app.overlays.picker.symbols.as_ref().unwrap();
    app.overlays
        .picker
        .hits
        .iter()
        .map(|&i| list.items[i].name.clone())
        .collect()
}

#[test]
fn go_to_symbol_previews_filters_and_jumps() {
    let dir = navigation_folder("symbols");
    let path = long_python(&dir);
    // 没有打开目录时同样可用。
    let mut app = blank_app(false);
    app.editor.open(&path);
    app.relayout();
    caret_on(&mut app, "pass", 0);

    app.open_symbols();
    assert!(app.overlays.picker.open && app.picker_lists_symbols());
    assert_eq!(app.overlays.picker.input.text(), "@");
    let names = symbol_names(&app);
    assert_eq!(&names[..3], ["Shop", "total", "x0"]);
    assert_eq!(&names[names.len() - 2..], ["render", "main"]);
    // 查询为空时选中光标所在的符号，并按层级缩进各行。
    assert_eq!(names[app.overlays.picker.selected], "total");
    assert!(app.overlays.picker.symbols.as_ref().unwrap().indented);

    // 筛选：选中靠后的函数时，编辑区同步滚动到该函数，光标位置不变。
    app.overlays.picker.input.set_text("@ren");
    app.picker_refresh();
    assert_eq!(symbol_names(&app), ["render"]);
    // 按匹配度重排后不再缩进，归属由行尾的上级符号表示。
    assert!(!app.overlays.picker.symbols.as_ref().unwrap().indented);
    let scrolled = app.editor.active().unwrap().scroll_line;
    assert!(scrolled > 100.0, "{scrolled}");
    assert_eq!(where_am_i(&app).1, 2);

    // Esc：滚动位置恢复为打开前的值，光标位置不变。
    app.close_picker();
    assert_eq!(app.editor.active().unwrap().scroll_line, 0.0);
    assert_eq!(where_am_i(&app).1, 2);
    assert!(app.overlays.picker.symbols.is_none());
    // 删掉 `@` 回到文件列表时同样清理符号列表，重新进入时再按文件顺序缩进。
    app.open_symbols();
    app.overlays.picker.input.set_text("@render");
    app.picker_refresh();
    assert!(!app.overlays.picker.symbols.as_ref().unwrap().indented);
    app.overlays.picker.input.set_text("@");
    app.picker_refresh();
    assert!(app.overlays.picker.symbols.as_ref().unwrap().indented);
    app.close_picker();

    // 在快速打开中手动输入 `@` 同样进入符号列表；回车跳转并选中名字。
    app.open_symbols();
    app.overlays.picker.input.set_text("@main");
    app.picker_refresh();
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(where_am_i(&app), ("shop.py".to_owned(), 206));
    assert_eq!(selected_text(&app), "main");
    let doc = app.editor.active().unwrap();
    assert!(doc.scroll_line > 100.0);

    // 删除 `@` 回到文件列表，滚动位置同样恢复。
    app.select(0, 0);
    app.editor.active_mut().unwrap().scroll_line = 0.0;
    app.open_symbols();
    app.overlays.picker.input.set_text("@ren");
    app.picker_refresh();
    app.overlays.picker.input.set_text("ren");
    app.picker_refresh();
    assert!(app.overlays.picker.symbols.is_none());
    assert_eq!(app.editor.active().unwrap().scroll_line, 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 模拟一次按键，返回该按键是否被当作快捷键处理。
///
/// `mods` 为修饰键名称：`"cmd"`、`"ctrl"`、`"shift"`、`"alt"`，以及终端自己的命令的 `"term"`。
/// `"cmd"` 在 macOS 上是 `⌘`；`"term"` 在 macOS 上是 `⌘`，在其他系统上是 `Ctrl+Shift`。
///
/// # Panics
///
/// `mods` 中出现其他名称时 panic。
pub(in crate::app::snapshot) fn press(
    app: &mut App,
    mods: &[&str],
    key: crate::keymap::KeyCode,
) -> bool {
    use crate::keymap::{Mods, Os, Stroke};
    let mut m = Mods::NONE;
    for name in mods {
        m = m | match *name {
            "cmd" | "term" if Os::CURRENT == Os::Mac => Mods::META,
            "term" => Mods::CTRL | Mods::SHIFT,
            "cmd" | "ctrl" => Mods::CTRL,
            "shift" => Mods::SHIFT,
            "alt" => Mods::ALT,
            other => panic!("{other}"),
        };
    }
    app.on_shortcut(Stroke { key, mods: m })
}

#[test]
fn shortcuts_come_from_the_keymap() {
    crate::app::snapshot::use_vscode_keys();
    use crate::keymap::KeyCode::{self, Char};

    let dir = navigation_folder("keymap");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));

    // 两段组合键：按下第一段后在状态栏提示等待第二段，`⌘K ⌘S` 打开设置中的「快捷键」页。
    assert!(press(&mut app, &["cmd"], Char('k')));
    assert!(app.pending_chord.is_some());
    assert!(app.chord_hint().unwrap().contains("请按第二个键"));
    assert!(press(&mut app, &["cmd"], Char('s')));
    assert!(app.pending_chord.is_none());
    assert!(app.settings.open);
    assert_eq!(
        app.settings.selected.page(),
        crate::layout::SettingsPage::Keys
    );
    app.close_settings();
    app.focus = Focus::Editor;

    // 第二个键不匹配：只在状态栏提示，不执行其他操作；Esc 放弃组合键，且不给提示。
    press(&mut app, &["cmd"], Char('k'));
    press(&mut app, &[], Char('x'));
    assert!(
        app.status
            .message
            .as_deref()
            .unwrap()
            .ends_with("未分配任何命令")
    );
    press(&mut app, &["cmd"], Char('k'));
    press(&mut app, &[], KeyCode::Escape);
    assert_eq!(app.status.message, None);

    // 不是快捷键的按键不拦截：字符仍然输入编辑区。
    assert!(!press(&mut app, &[], Char('g')));

    // 编辑区命令：⇧⌘K 删除行。
    let lines = |app: &App| app.editor.active().unwrap().text().line_count();
    let before = lines(&app);
    assert!(press(&mut app, &["cmd", "shift"], Char('k')));
    assert_eq!(lines(&app), before - 1);

    // 文件树中：空格打开文件，焦点仍留在文件树。
    app.open_path(&dir.join("lib/util.py"));
    app.show_files();
    let main = row_of(&app, "main.py");
    app.editor.workspace.as_mut().unwrap().selected = Some(main);
    assert!(press(&mut app, &[], KeyCode::Space));
    assert_eq!(active_name(&app), "main.py");
    assert_eq!(app.focus, Focus::Tree);

    // 同一个键在编辑区和文件树中的含义不同（macOS 上 ⌘⌫：编辑区删除到行首，文件树删除文件）。
    if cfg!(target_os = "macos") {
        app.focus = Focus::Editor;
        let end = app.editor.active().unwrap().text().line_len(0);
        app.select(end, end);
        assert!(press(&mut app, &["cmd"], KeyCode::Backspace));
        assert_eq!(app.editor.active().unwrap().text().line_len(0), 0);
        // 文件树中 ↩ 触发重命名。
        app.focus = Focus::Tree;
        assert!(press(&mut app, &[], KeyCode::Enter));
        assert!(
            app.panels
                .name_input
                .as_ref()
                .is_some_and(|n| n.rename.is_some())
        );
    }

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 两段组合键的第一段按下后，焦点不变的点击不影响等待；点击移走焦点后等待作废，提示撤下，
/// 后续按键按原来的含义处理。
#[test]
fn a_pending_chord_ends_when_focus_moves() {
    crate::app::snapshot::use_vscode_keys();
    use crate::keymap::KeyCode::{self, Char};

    let dir = navigation_folder("chord-focus");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));
    app.show_files();
    app.focus = Focus::Editor;
    paint(&mut app);

    let editor = app.layout.editor;
    press(&mut app, &["cmd"], Char('k'));
    super::click(&mut app, (editor.x + editor.w / 2.0, editor.y + 40.0));
    paint(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.pending_chord.is_some());
    press(&mut app, &[], KeyCode::Escape);

    // 点文件树最后一行下面的空白处：焦点移到文件树，不打开文件。
    press(&mut app, &["cmd"], Char('k'));
    let rows = app.editor.workspace.as_ref().unwrap().rows().len();
    let (x, y) = super::tree_row_center(&app, rows);
    assert!(y < app.layout.tree.bottom());
    super::click(&mut app, (x, y));
    paint(&mut app);
    assert_eq!(app.focus, Focus::Tree);
    assert!(app.pending_chord.is_none());
    assert_eq!(app.chord_hint(), None);

    // 焦点由命令移走、尚未重新布局时，下一次按键同样不作为第二段。
    press(&mut app, &["cmd"], Char('k'));
    app.focus = Focus::Editor;
    assert!(!press(&mut app, &[], Char('x')));
    assert!(app.pending_chord.is_none());

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 在 `dir` 中创建一个较长的 Python 文件并返回其路径。
///
/// 类中有两个方法，第一个方法有 60 行语句。
pub(super) fn sticky_file(dir: &Path) -> PathBuf {
    let mut text = String::from("import os\n\nclass Store:\n    def load(self):\n");
    for i in 0..60 {
        text.push_str(&format!("        x{i} = {i}\n"));
    }
    text.push_str("\n    def save(self):\n        pass\n");
    let path = dir.join("store.py");
    std::fs::write(&path, text).unwrap();
    path
}

/// 返回当前提示气泡所挂的字符偏移。
fn hint_anchor(app: &App) -> usize {
    app.jumps.name_hint.as_ref().unwrap().anchor
}

/// 核对挂在 `anchor` 处的提示气泡：小三角高 6，尖端离名字所在行 2，横坐标在名字开头右侧 6；
/// 卡片左边在名字开头左侧 20；小三角两侧的细边框与卡片的细边框颜色相同，没有另画的阴影。
fn bubble_is_unchanged(app: &App, anchor: usize) {
    let (card, (tip_x, tip_y)) = app.hits.name_hint.unwrap();
    let (name_x, top) = app.anchor_point(anchor).unwrap();
    let line_h = app.fonts.line_height;
    let (edge, dir) = if card.bottom() <= top {
        assert_eq!(tip_y, top - 2.0);
        (card.bottom(), 1.0)
    } else {
        assert_eq!(tip_y, top + line_h + 2.0);
        (card.y, -1.0)
    };
    assert_eq!((tip_y - edge) * dir, 6.0);
    assert_eq!(tip_x, (name_x + 6.0).round());
    assert_eq!(card.x, (name_x - 20.0).round());

    // 小三角左侧的细边框（见 `draw_bubble`）：外沿离尖端每远 1 向外斜出 `slope`，水平宽 `shift`。
    // 在离尖端约 3 的一行中只取整个落在边框内的像素：边缘的像素只覆盖一部分，透出下面的文字。
    let slope = (6.0 + 2f32.sqrt()) / 6.0;
    let shift = (1.0 + slope * slope).sqrt();
    let y = edge + dir * 3.0;
    let row = (y * SCALE).floor() / SCALE;
    let ends = [(tip_y - row).abs(), (tip_y - row - 1.0 / SCALE).abs()];
    let (near, far) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
    let first = ((tip_x - near * slope) * SCALE).ceil() as i32;
    let last = ((tip_x - far * slope + shift) * SCALE).floor() as i32 - 1;
    assert!(first <= last, "{first} {last}");
    // 卡片的细边框取左边的中点：小三角只在上下两边。
    let ring = pixel(app, (card.x - 0.25, card.y + card.h / 2.0));
    let channels = |c: u32| [(c >> 16) & 0xff, (c >> 8) & 0xff, c & 0xff];
    for i in first..=last {
        let side = pixel(app, ((i as f32 + 0.5) / SCALE, y));
        let diff = (channels(ring).into_iter().zip(channels(side))).map(|(a, b)| a.abs_diff(b));
        assert!(diff.max().unwrap() <= 2, "{ring:06x} {side:06x}");
    }
}

/// 截取「未找到其他用法」的提示气泡，浅色与深色各一张（`name-hint-light`、`name-hint-dark`）。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_name_hint() {
    for dark in [false, true] {
        let dir = navigation_folder("name-hint-shot");
        let mut app = app_with(&dir, dark);
        app.open_path(&dir.join("main.py"));
        caret_on(&mut app, "run", 0);
        app.go_to_definition();
        let tag = if dark { "dark" } else { "light" };
        shoot(&mut app, &format!("name-hint-{tag}"));
        bubble_is_unchanged(&app, hint_anchor(&app));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn switching_tabs_closes_lists_that_belong_to_the_old_file() {
    let dir = navigation_folder("switch-closes");
    let path = long_python(&dir);
    let other = dir.join("other.py");
    std::fs::write(&other, "x = 1\n").unwrap();
    let mut app = blank_app(false);
    app.editor.open(&path);
    app.editor.open(&other);
    app.activate_tab(0);

    // 符号列表属于 `shop.py`：切到其他标签后关闭，回车不会在 `other.py` 中跳到 `shop.py` 的行号。
    app.open_symbols();
    assert!(app.overlays.picker.open);
    app.activate_tab(1);
    assert!(!app.overlays.picker.open);
    assert_eq!(app.focus, Focus::Editor);

    // 由面板自身打开文件的操作（⌘P 选中文件）仍然生效：先关闭面板，再切换标签。
    app.open_symbols();
    app.picker_accept();
    assert!(!app.overlays.picker.open);
}

#[test]
fn a_member_call_goes_to_the_receiver_type_not_the_same_name_here() {
    let dir = winc_config::files::canonicalize(sample_folder("definition-receiver")).unwrap();
    let controller = "class LoginController {
    private final LoginService loginService;
    private final AuditLog audit;
    private final Clock clock;

    public Result loginVerify(String token) {
        audit.record(token);
        clock.record(token);
        return Help.ok(loginService.loginVerify(token), this.loginVerify(token));
    }

    void record(String token) {
    }
}
";
    for (name, text) in [
        ("LoginController.java", controller),
        (
            "LoginService.java",
            "interface LoginService {\n    Token loginVerify(String token);\n}\n",
        ),
        (
            "LoginServiceImpl.java",
            "class LoginServiceImpl implements LoginService {\n    public Token loginVerify(String token) {\n        return null;\n    }\n}\n",
        ),
        (
            "Recorder.java",
            "class Recorder {\n    public void record(String token) {\n    }\n}\n",
        ),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let mut app = app_with(&dir, false);
    let open = |app: &mut App| app.open_path(&dir.join("LoginController.java"));
    let listed = |app: &App| -> Vec<(String, usize)> {
        let places = app.overlays.picker.places.as_ref().unwrap();
        assert_eq!(places.kind, PlacesKind::Definitions);
        places
            .items
            .iter()
            .map(|p| (p.relative.clone(), p.line))
            .collect()
    };

    // 接收者的类型是 `LoginService`：只列出以该类型命名的文件，接口中的声明在前；
    // 不列出本类中的同名方法。
    open(&mut app);
    caret_on(&mut app, "loginVerify", 1);
    app.go_to_definition();
    assert_eq!(
        listed(&app),
        [
            ("LoginService.java".to_owned(), 1),
            ("LoginServiceImpl.java".to_owned(), 1),
        ]
    );
    app.close_picker();

    // `this.` 之后的调用仍然跳到本类中的方法。
    caret_on(&mut app, "loginVerify", 2);
    app.go_to_definition();
    assert_eq!(active_name(&app), "LoginController.java");
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()).0, 5);

    // 没有以接收者类型命名的文件：本类和其他文件中的同名方法一并列出，本类在前。
    caret_on(&mut app, "record", 0);
    app.go_to_definition();
    assert_eq!(
        listed(&app),
        [
            ("LoginController.java".to_owned(), 11),
            ("Recorder.java".to_owned(), 1),
        ]
    );
    app.close_picker();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deferred_c_definitions_prefer_ordinary_dependencies_then_dirty_project_headers() {
    let dir = sample_folder("deferred-c-definitions");
    let caller = dir.join("main.cpp");
    let header = dir.join("api.hpp");
    let dep = dir.join("node_modules/lib.hpp");
    std::fs::create_dir_all(dep.parent().unwrap()).unwrap();
    std::fs::write(dir.join(".ignore"), "node_modules/\n").unwrap();
    std::fs::write(
        &caller,
        "void use(Api& api) { normal(); target(); api.dep_only(); }\n",
    )
    .unwrap();
    std::fs::write(&header, "").unwrap();
    std::fs::write(
        &dep,
        "void normal();\nvoid\ntarget();\nstruct Api {\n    void\n    dep_only();\n};\n",
    )
    .unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&header);
    app.run(Command::Insert(
        "/*\nint\ndep_only();\n*/\nunsigned long /* 名字 */ target\n(int, int);\nint\nnormal();\n"
            .into(),
    ));
    app.open_path(&caller);
    caret_on(&mut app, "normal", 0);
    app.go_to_definition();
    assert_eq!(active_name(&app), "lib.hpp");
    assert_eq!(selected_text(&app), "normal");

    app.open_path(&caller);
    caret_on(&mut app, "target", 0);
    app.go_to_definition();
    assert_eq!(active_name(&app), "api.hpp");
    assert_eq!(selected_text(&app), "target");
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()), (4, 23));
    app.go_to_definition();
    assert_eq!(active_name(&app), "main.cpp");
    assert_eq!(selected_text(&app), "target");

    // 项目中的候选位于块注释内，继续复核依赖。
    caret_on(&mut app, "dep_only", 0);
    app.go_to_definition();
    assert_eq!(active_name(&app), "lib.hpp");
    assert_eq!(selected_text(&app), "dep_only");
    std::fs::remove_dir_all(dir).unwrap();
}
