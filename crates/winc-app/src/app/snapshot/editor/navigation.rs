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
fn side_buttons_go_back_and_forward_without_moving_the_caret_first() {
    let dir = sample_folder("side-buttons");
    let body: String = (0..60).map(|n| format!("line {n}\n")).collect();
    std::fs::write(dir.join("lines.txt"), body).unwrap();
    let mut app = app_with(&dir.join("lines.txt"), false);
    app.focus = Focus::Editor;
    paint(&mut app);
    let line = |app: &App| {
        let doc = app.editor.active().unwrap();
        doc.text().line_of(doc.selection.head)
    };
    app.track_navigation();
    let far = app.editor.active().unwrap().text().line_start(25);
    app.select(far, far);
    app.track_navigation();

    // 鼠标停在远离光标的第 12 行上：侧键只在历史中后退、前进，不先把光标放到鼠标处。
    let press = |app: &mut App, button: MouseButton| {
        let t = app.layout.text;
        let doc = app.editor.active().unwrap();
        let y = t.y + ((12.0 - doc.scroll_line) as f32 + 0.5) * app.fonts.line_height;
        app.on_mouse_move(t.x + TEXT_PAD + 4.0, y);
        app.on_mouse_down(button);
        app.on_mouse_up(button);
        app.track_navigation();
    };
    press(&mut app, MouseButton::Back);
    assert_eq!(line(&app), 0);
    press(&mut app, MouseButton::Forward);
    assert_eq!(line(&app), 25);
    let _ = std::fs::remove_dir_all(&dir);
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

/// 同一文件 10 行以内的转到定义也记入导航历史，后退可回到发起跳转的位置（#1602）。
#[test]
fn short_same_file_go_to_definition_can_go_back() {
    let dir = winc_config::files::canonicalize(sample_folder("short-jump")).unwrap();
    let file = dir.join("main.rs");
    std::fs::write(&file, "fn target() {}\nfn caller() {\n    target();\n}\n").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&file);

    caret_on(&mut app, "target", 1);
    app.track_navigation();
    let origin = app.editor.active().unwrap().selection.head;
    assert_eq!(app.editor.active().unwrap().text().line_of(origin), 2);

    app.go_to_definition();
    let landed = app.editor.active().unwrap().selection.head;
    assert_eq!(app.editor.active().unwrap().text().line_of(landed), 0);

    app.navigate(false);
    let back = app.editor.active().unwrap().selection.head;
    assert_eq!(app.editor.active().unwrap().text().line_of(back), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 开启「只显示匹配行」行过滤时停用粘性滚动，避免外层 JSON 层级遮挡搜索结果（#1622）。
#[test]
fn line_filter_hides_sticky_rows_and_restores_them_when_cleared() {
    let dir = sample_folder("sticky-filter");
    let file = dir.join("data.json");
    let mut json = String::from("{\n  \"outer\": {\n    \"inner\": {\n");
    for i in 0..40 {
        json.push_str(&format!("      \"k{i}\": \"v{i}\",\n"));
    }
    json.push_str("      \"needle\": \"hit\"\n    }\n  }\n}\n");
    std::fs::write(&file, json).unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&file);
    app.editor.active_mut().unwrap().scroll_line = 20.0;

    assert!(
        !app.sticky_rows().is_empty(),
        "未过滤时深层 JSON 应显示粘性滚动行"
    );
    assert!(app.sticky_depth(25) > 0);

    app.open_search(false);
    app.bars.search.query = "needle".into();
    app.search_changed();
    app.press_search_button(SearchButton::Filter);
    assert!(app.editor.active().unwrap().folds().is_filtered());
    assert!(app.sticky_rows().is_empty());
    assert_eq!(app.sticky_depth(25), 0);

    app.press_search_button(SearchButton::Filter);
    app.editor.active_mut().unwrap().scroll_line = 20.0;
    assert!(!app.sticky_rows().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
