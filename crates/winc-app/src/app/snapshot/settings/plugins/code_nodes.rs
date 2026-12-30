//! 页面更新、输入框替换和关闭时的编辑投递。

use super::*;
use crate::app::plugins::page_input::HitKind;
use crate::app::plugins::pages::PageState;

fn page_app(name: &str) -> (App, std::path::PathBuf) {
    let dir = sample_folder(name);
    let mut app = plugin_app(&dir, &dir.join("plugins"));
    app.open_plugin_page("acme.a", "main", "A").unwrap();
    app.code_fake_start("acme.a", "python3 main.py");
    (app, dir)
}

fn render_nodes(app: &mut App, nodes: Vec<Json>) {
    let params = Json::object([("page", text("main")), ("nodes", Json::Array(nodes))]);
    app.code_message("acme.a", &notification("winc/render", params));
}

fn update_node(app: &mut App, id: &str, replacement: Json) {
    let params = Json::object([
        ("page", text("main")),
        ("id", text(id)),
        ("node", replacement),
    ]);
    app.code_message("acme.a", &notification("winc/update", params));
}

fn sent_messages(app: &mut App) -> Vec<Json> {
    app.code_fake_sent("acme.a")
        .into_iter()
        .filter_map(|s| Json::parse(&s))
        .collect()
}

/// 超出输入框数或节点数的替换保留原树及尚未送出的文字。
#[test]
fn page_update_rejects_truncated_children_atomically() {
    let (mut app, dir) = page_app("plugin-page-atomic");
    let doc = app.editor.active().unwrap().id;
    render_nodes(&mut app, vec![node("input", &[("id", text("old"))])]);
    let page = app.plugin_page_mut(doc).unwrap();
    page.inputs[0].field.set_text("local");
    page.inputs[0].changed = true;
    let PageState::Ready(before) = page.state.clone() else {
        panic!()
    };
    let fields = (0..65)
        .map(|i| node("input", &[("id", text(&i.to_string()))]))
        .collect();
    for children in [fields, vec![node("text", &[("text", text("line"))]); 4096]] {
        update_node(
            &mut app,
            "old",
            node("box", &[("children", Json::Array(children))]),
        );
        let page = app.plugin_page(doc).unwrap();
        let PageState::Ready(after) = &page.state else {
            panic!()
        };
        assert!(Arc::ptr_eq(&before, after));
        assert_eq!(page.inputs[0].field.text(), "local");
        assert!(page.inputs[0].changed);
    }
    delete_for_test(&dir).unwrap();
}

/// 关闭前按顺序发送最后的输入、合并后的取值和关闭事件，下一帧不再重复发送。
#[test]
fn page_close_delivers_pending_edits_once_in_order() {
    let (mut app, dir) = page_app("plugin-page-close");
    let doc = app.editor.active().unwrap().id;
    render_nodes(
        &mut app,
        vec![
            node("input", &[("id", text("body"))]),
            node(
                "checkbox",
                &[("id", text("checked")), ("value", Json::Bool(false))],
            ),
        ],
    );
    paint(&mut app);
    app.code_fake_sent("acme.a");
    let toggle = app
        .hits
        .plugin_page
        .iter()
        .position(|(_, h)| h.kind == HitKind::Toggle)
        .unwrap();
    for _ in 0..3 {
        app.click_page_button(toggle);
    }
    let input = &mut app.plugin_page_mut(doc).unwrap().inputs[0];
    input.field.set_text("last");
    input.changed = true;
    app.forget_plugin_page(doc);
    let messages = sent_messages(&mut app);
    let methods: Vec<_> = messages
        .iter()
        .map(|m| m.get("method").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(methods, ["winc/input", "winc/change", "winc/pageClosed"]);
    assert_eq!(
        messages[0].get("params").unwrap().get("value"),
        Some(&text("last"))
    );
    assert_eq!(
        messages[1].get("params").unwrap().get("value"),
        Some(&Json::Bool(true))
    );
    app.flush_page_inputs();
    assert!(app.code_fake_sent("acme.a").is_empty());
    delete_for_test(&dir).unwrap();
}

/// 输入框与代码框沿用替换目标的标识，不得覆盖同名的兄弟输入框。
#[test]
fn replacement_inputs_cannot_take_a_siblings_edits() {
    let (mut app, dir) = page_app("plugin-page-inherited-input");
    let doc = app.editor.active().unwrap().id;
    render_nodes(
        &mut app,
        vec![
            node("button", &[("id", text("a"))]),
            node("input", &[("id", text("b")), ("value", text("kept"))]),
        ],
    );
    for replacement in [
        node("input", &[("id", text("b")), ("value", text("first"))]),
        node(
            "code",
            &[
                ("id", text("b")),
                ("editable", Json::Bool(true)),
                ("text", text("second")),
            ],
        ),
    ] {
        update_node(&mut app, "a", replacement);
        let page = app.plugin_page(doc).unwrap();
        assert_eq!(page.inputs.len(), 2);
        assert_eq!(
            page.inputs
                .iter()
                .find(|f| f.id == "b")
                .unwrap()
                .field
                .text(),
            "kept"
        );
    }
    let page = app.plugin_page(doc).unwrap();
    let code = page.inputs.iter().find(|f| f.id == "a").unwrap();
    assert!(code.language.is_some());
    assert_eq!(code.field.text(), "second");
    delete_for_test(&dir).unwrap();
}

/// submit 为 enter 的多行输入框中回车提交、Shift+回车换行，输入法组字时回车不提交。
#[test]
fn enter_submits_a_multiline_input_unless_composing() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};
    let (mut app, dir) = page_app("plugin-page-enter-submit");
    let doc = app.editor.active().unwrap().id;
    let enter = Key::Named(NamedKey::Enter);
    let press = |app: &mut App, submit: Option<&str>, modifiers, composing: bool| {
        let mut fields = vec![("id", text("msg")), ("multiline", Json::Bool(true))];
        fields.extend(submit.map(|mode| ("submit", text(mode))));
        render_nodes(app, vec![node("input", &fields)]);
        paint(app);
        app.focus_page_field(doc, "msg".into());
        app.focused_page_field().unwrap().field.set_text("");
        app.code_fake_sent("acme.a");
        app.pointer.modifiers = modifiers;
        app.ime.field_preedit = if composing {
            "ni".into()
        } else {
            String::new()
        };
        assert!(app.page_field_key(&enter, false));
        let sent = app.code_fake_sent("acme.a");
        let submits = sent.iter().filter(|s| s.contains("winc/submit")).count();
        (
            submits,
            app.focused_page_field().unwrap().field.text().to_owned(),
        )
    };
    let (none, shift) = (ModifiersState::empty(), ModifiersState::SHIFT);
    assert_eq!(
        press(&mut app, Some("enter"), none, false),
        (1, String::new())
    );
    assert_eq!(
        press(&mut app, Some("enter"), shift, false),
        (0, "\n".into())
    );
    assert_eq!(
        press(&mut app, Some("enter"), none, true),
        (0, String::new())
    );
    assert_eq!(press(&mut app, None, none, false), (0, "\n".into()));
    for input in [
        node("input", &[("id", text("msg"))]),
        node(
            "code",
            &[
                ("id", text("msg")),
                ("editable", Json::Bool(true)),
                ("text", text("")),
            ],
        ),
    ] {
        render_nodes(&mut app, vec![input]);
        app.focus_page_field(doc, "msg".into());
        app.code_fake_sent("acme.a");
        let before = app.focused_page_field().unwrap().field.snapshot();
        app.ime.field_preedit = "ni".into();
        assert!(app.page_field_key(&enter, false));
        assert_eq!(
            app.focused_page_field().unwrap().field.text(),
            before.as_str()
        );
        assert!(
            !app.code_fake_sent("acme.a")
                .iter()
                .any(|s| s.contains("winc/submit"))
        );
        app.ime.field_preedit.clear();
    }
    delete_for_test(&dir).unwrap();
}

/// 声明的按键发给插件而不执行默认动作，未声明的按键不变，组字时从不捕获，声明的回车优先于
/// 回车提交。
#[test]
fn declared_input_keys_go_to_the_plugin() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};
    let (mut app, dir) = page_app("plugin-page-input-keys");
    let doc = app.editor.active().unwrap().id;
    let input = |keys: &[&str]| {
        let keys = keys.iter().map(|k| text(k)).collect();
        node(
            "input",
            &[
                ("id", text("msg")),
                ("multiline", Json::Bool(true)),
                ("submit", text("enter")),
                ("keys", Json::Array(keys)),
            ],
        )
    };
    render_nodes(&mut app, vec![input(&["up", "enter", "shift+tab"])]);
    paint(&mut app);
    app.focus_page_field(doc, "msg".into());
    let field = &mut app.focused_page_field().unwrap().field;
    field.set_text("one\ntwo");
    field.set_caret(7, false);
    let press = |app: &mut App, key: NamedKey, shift: bool, composing: bool| {
        app.code_fake_sent("acme.a");
        app.pointer.modifiers = if shift {
            ModifiersState::SHIFT
        } else {
            ModifiersState::empty()
        };
        app.ime.field_preedit = if composing {
            "ni".into()
        } else {
            String::new()
        };
        assert!(
            app.page_field_key(&Key::Named(key), false) || composing || key == NamedKey::ArrowDown
        );
        sent_messages(app)
            .into_iter()
            .inspect(|m| assert_ne!(m.get("method"), Some(&text("winc/submit"))))
            .filter(|m| m.get("method").and_then(Json::as_str) == Some("winc/key"))
            .filter_map(|m| m.get("params")?.get("key")?.as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    };
    assert_eq!(press(&mut app, NamedKey::ArrowUp, false, false), ["up"]);
    assert_eq!(press(&mut app, NamedKey::Enter, false, false), ["enter"]);
    assert_eq!(press(&mut app, NamedKey::Tab, true, false), ["shift+tab"]);
    assert!(press(&mut app, NamedKey::ArrowUp, false, true).is_empty());
    assert!(press(&mut app, NamedKey::ArrowDown, false, false).is_empty());
    assert!(press(&mut app, NamedKey::Enter, true, false).is_empty());
    assert_eq!(app.focused_page_field().unwrap().field.text(), "one\ntwo\n");
    delete_for_test(&dir).unwrap();
}

/// 声明接收图片的输入框收到剪贴板中的图片，发给插件的是 base64，不插入文字，超过上限的图片
/// 被拒绝。
#[test]
fn pasting_an_image_into_an_accepting_input_sends_it_to_the_plugin() {
    let (mut app, dir) = page_app("plugin-page-paste-image");
    let doc = app.editor.active().unwrap().id;
    render_nodes(
        &mut app,
        vec![
            node(
                "input",
                &[("id", text("msg")), ("images", Json::Bool(true))],
            ),
            node("input", &[("id", text("plain"))]),
            node("button", &[("id", text("send")), ("text", text("Send"))]),
        ],
    );
    paint(&mut app);
    let sent = |app: &mut App| {
        sent_messages(app)
            .into_iter()
            .filter(|m| {
                matches!(
                    m.get("method").and_then(Json::as_str),
                    Some("winc/paste" | "winc/submit" | "winc/click")
                )
            })
            .collect::<Vec<_>>()
    };
    app.focus_page_field(doc, "msg".into());
    app.clipboard.copied = Some("ignored text".into());
    app.clipboard.copied_image = Some(vec![0x89, b'P', b'N', b'G']);
    app.code_fake_sent("acme.a");
    app.paste();
    app.insert_field_text("caption");
    app.page_field_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
        false,
    );
    app.insert_field_text(" next");
    app.code_tick(Instant::now());
    app.wait_page_files("acme.a");
    let events = sent(&mut app);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].get("method"), Some(&text("winc/paste")));
    assert_eq!(events[1].get("method"), Some(&text("winc/submit")));
    assert_eq!(
        events[1].get("params").unwrap().get("value"),
        Some(&text("caption"))
    );
    let params = events[0].get("params").unwrap();
    assert_eq!(params.get("id"), Some(&text("msg")));
    assert_eq!(params.get("mime"), Some(&text("image/png")));
    assert_eq!(params.get("data"), Some(&text("iVBORw==")));
    assert_eq!(
        app.focused_page_field().unwrap().field.text(),
        "caption next"
    );

    app.paste();
    paint(&mut app);
    let at = app
        .hits
        .plugin_page
        .iter()
        .position(|(_, hit)| &*hit.id == "send")
        .unwrap();
    let rect = app.hits.plugin_page[at].0;
    app.pointer.mouse = (rect.x + 1.0, rect.y + 1.0);
    app.click_page_button(at);
    app.wait_page_files("acme.a");
    let events = sent(&mut app);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].get("method"), Some(&text("winc/paste")));
    assert_eq!(events[1].get("method"), Some(&text("winc/click")));
    app.focus_page_field(doc, "msg".into());

    let small = dir.join("small.png");
    let large = dir.join("large.png");
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    winc_backend::fs::write(&small, &png).unwrap();
    png.resize(3_000_001, 0);
    winc_backend::fs::write(&large, &png).unwrap();
    app.clipboard.copied_files = vec![large, small];
    app.paste();
    app.wait_page_files("acme.a");
    let events = sent(&mut app);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].get("method"), Some(&text("winc/paste")));
    assert_eq!(
        app.notices.top().unwrap().text,
        t!("plugin-page-image-too-large")
    );

    // 文件不含图片时，旧操作不能把文字插入后来获得焦点的输入框。
    app.clipboard.copied = Some(" fallback".into());
    app.clipboard.copied_files = vec![dir.join("short.rs")];
    app.clipboard.copied_image = None;
    app.paste();
    app.focus_page_field(doc, "plain".into());
    app.wait_page_files("acme.a");
    assert_eq!(app.focused_page_field().unwrap().field.text(), "");
    app.focus_page_field(doc, "msg".into());
    assert_eq!(
        app.focused_page_field().unwrap().field.text(),
        "caption next fallback"
    );
    app.clipboard.copied_files.clear();
    app.clipboard.copied_image = Some(png);
    app.paste();
    app.wait_page_files("acme.a");
    assert!(sent(&mut app).is_empty());
    assert_eq!(
        app.focused_page_field().unwrap().field.text(),
        "caption next fallback"
    );

    app.focus_page_field(doc, "plain".into());
    app.clipboard.copied = Some("ignored text".into());
    app.clipboard.copied_image = Some(vec![0x89, b'P', b'N', b'G']);
    app.paste();
    assert!(sent(&mut app).is_empty());
    assert_eq!(
        app.focused_page_field().unwrap().field.text(),
        "ignored text"
    );
    delete_for_test(&dir).unwrap();
}

fn tree(items: Vec<Json>) -> Json {
    node(
        "tree",
        &[("id", text("tree")), ("items", Json::Array(items))],
    )
}

fn tree_item(id: &str, expanded: Option<bool>, items: Vec<Json>) -> Json {
    let mut fields = vec![
        ("id", text(id)),
        ("text", text(id)),
        ("items", Json::Array(items)),
    ];
    fields.extend(expanded.map(|value| ("expanded", Json::Bool(value))));
    Json::object(fields)
}

fn tree_leaf(id: &str) -> Json {
    tree_item(id, None, Vec::new())
}

/// 本帧列表中各行的标识和中心。
fn tree_rows(app: &App) -> Vec<(String, (f32, f32))> {
    (app.hits.plugin_page.iter().enumerate())
        .filter_map(|(index, (rect, _))| {
            let at = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            let (_, _, item) = app.page_tree_row(index, at)?;
            Some((item.to_string(), at))
        })
        .collect()
}

fn tree_ids(app: &App) -> Vec<String> {
    tree_rows(app).into_iter().map(|(id, _)| id).collect()
}

/// 自上次调用以来发出的列表事件：方法、项的标识或选中的项、展开状态。
fn tree_events(app: &mut App) -> Vec<String> {
    app.flush_page_inputs();
    (sent_messages(app).iter())
        .filter_map(|message| {
            let params = message.get("params")?;
            let item = params.get("item").and_then(Json::as_str).unwrap_or("-");
            match message.get("method")?.as_str()? {
                "winc/click" => Some(format!("click {item}")),
                "winc/change" => {
                    let property = params.get("property")?.as_str()?;
                    let value = params.get("value")?.compact();
                    Some(format!("{property} {item} {value}"))
                }
                _ => None,
            }
        })
        .collect()
}

/// 重新渲染后按标识保留用户的展开和选中状态，插件给出与上次不同的取值时才改用新值。选中项
/// 消失后改选上级并告知插件，内容有误的替换不改变列表。
#[test]
fn tree_state_follows_item_ids_across_renders() {
    let (mut app, dir) = page_app("plugin-page-tree-state");
    let groups = |a: Option<bool>, b: &[&str]| {
        vec![
            tree_item("a", a, vec![tree_leaf("x"), tree_leaf("y")]),
            tree_item("b", None, b.iter().map(|id| tree_leaf(id)).collect()),
        ]
    };
    render_nodes(&mut app, vec![tree(groups(Some(true), &["z"]))]);
    paint(&mut app);
    assert_eq!(tree_ids(&app), ["a", "x", "y", "b"]);
    app.code_fake_sent("acme.a");

    for id in ["a", "b", "z"] {
        let rows = tree_rows(&app);
        app.pointer.mouse = rows.iter().find(|(row, _)| row == id).unwrap().1;
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        paint(&mut app);
    }
    assert_eq!(tree_ids(&app), ["a", "b", "z"]);
    assert_eq!(
        tree_events(&mut app),
        [
            r#"selected - "a""#,
            "expanded a false",
            "click a",
            r#"selected - "b""#,
            "expanded b true",
            "click b",
            r#"selected - "z""#,
            "click z",
        ]
    );

    let mut items = groups(Some(true), &["new", "z"]);
    items.reverse();
    render_nodes(&mut app, vec![tree(items)]);
    let repeated = tree_item("b", None, vec![tree_leaf("z"), tree_leaf("z")]);
    update_node(&mut app, "tree", tree(vec![repeated]));
    paint(&mut app);
    assert_eq!(tree_ids(&app), ["b", "new", "z", "a"]);
    assert!(tree_events(&mut app).is_empty());

    update_node(&mut app, "tree", tree(groups(None, &["new"])));
    paint(&mut app);
    assert_eq!(tree_ids(&app), ["a", "b", "new"]);
    assert_eq!(tree_events(&mut app), [r#"selected - "b""#]);

    update_node(&mut app, "tree", tree(groups(Some(true), &["new"])));
    paint(&mut app);
    assert_eq!(tree_ids(&app), ["a", "x", "y", "b", "new"]);
    assert!(tree_events(&mut app).is_empty());
    delete_for_test(&dir).unwrap();
}

/// 按下之后插件重绘列表时，松开只作用于按下的那一项，不会落到移到指针下的另一项上。
#[test]
fn tree_click_never_lands_on_another_item() {
    let (mut app, dir) = page_app("plugin-page-tree-press");
    let show = |app: &mut App, ids: &[&str]| {
        render_nodes(
            app,
            vec![tree(ids.iter().map(|id| tree_leaf(id)).collect())],
        );
        paint(app);
    };
    show(&mut app, &["x", "y"]);
    app.code_fake_sent("acme.a");

    app.pointer.mouse = tree_rows(&app)[1].1;
    app.on_mouse_down(MouseButton::Left);
    show(&mut app, &["x", "y", "z"]);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(tree_events(&mut app), [r#"selected - "y""#, "click y"]);

    app.on_mouse_down(MouseButton::Left);
    show(&mut app, &["w", "x", "y"]);
    app.on_mouse_up(MouseButton::Left);
    assert!(tree_events(&mut app).is_empty());
    delete_for_test(&dir).unwrap();
}

/// 树形列表的行内动作只在悬浮时出现，移到按钮上仍保持可见并发出按钮标识。
#[test]
fn tree_row_actions_reveal_on_hover_and_click() {
    let (mut app, dir) = page_app("plugin-page-tree-action");
    let task = Json::object([
        ("id", text("task")),
        ("text", text("你好")),
        (
            "actions",
            Json::Array(vec![Json::object([
                ("id", text("archive:task")),
                ("icon", text("winc:archive")),
                ("tooltip", text("归档")),
            ])]),
        ),
    ]);
    render_nodes(&mut app, vec![tree(vec![task])]);
    paint(&mut app);
    let action = |app: &App| {
        app.hits
            .plugin_page
            .iter()
            .find(|(_, hit)| hit.id.as_ref() == "archive:task")
            .map(|(rect, _)| *rect)
    };
    assert!(action(&app).is_none(), "动作默认隐藏");
    let row = tree_rows(&app)
        .into_iter()
        .find(|(id, _)| id == "task")
        .unwrap()
        .1;
    app.on_mouse_move(row.0, row.1);
    paint(&mut app);
    let button = action(&app).expect("悬浮行后显示动作");
    app.on_mouse_move(button.x + button.w / 2.0, button.y + button.h / 2.0);
    paint(&mut app);
    let button = action(&app).expect("移到动作上仍保持显示");
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    let messages = sent_messages(&mut app);
    assert!(messages.iter().any(|message| {
        message.get("method") == Some(&text("winc/click"))
            && message.get("params").and_then(|params| params.get("id"))
                == Some(&text("archive:task"))
    }));
    let _ = button;
    delete_for_test(&dir).unwrap();
}

/// 按住期间插件更新页面时，松开仍点击按下的控件，不点击已换掉、禁用或移到指针下的控件。
#[test]
fn page_clicks_follow_the_pressed_control_across_updates() {
    let (mut app, dir) = page_app("plugin-page-click-update");
    let button = |id: &str, off: bool| {
        let fields = [("id", text(id)), ("disabled", Json::Bool(off))];
        node("button", &[&fields[..], &[("text", text("Run"))]].concat())
    };
    let tabs = |titles: [&str; 2]| {
        let child = node("text", &[("text", text("body"))]);
        let fields = [
            ("id", text("tabs")),
            ("titles", Json::Array(titles.map(text).to_vec())),
            ("children", Json::Array(vec![child.clone(), child])),
        ];
        node("tabs", &fields)
    };
    let stream = node("text", &[("text", text("more"))]);
    // 前后的内容、按下的命中范围、松开后发出的消息。
    let run = || button("run", false);
    let cases = [
        (run(), vec![run(), stream], 0, Some("winc/click")),
        (run(), vec![button("run", true)], 0, None),
        (run(), vec![button("other", false)], 0, None),
        (
            tabs(["a", "b"]),
            vec![tabs(["a", "b"]), run()],
            1,
            Some("winc/change"),
        ),
        (tabs(["a", "b"]), vec![tabs(["b", "c"])], 1, None),
    ];
    for (at, (before, after, index, expected)) in cases.into_iter().enumerate() {
        for redrawn in [false, true] {
            render_nodes(&mut app, vec![before.clone()]);
            paint(&mut app);
            let rect = app.hits.plugin_page[index].0;
            app.pointer.mouse = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            app.code_fake_sent("acme.a");
            app.on_mouse_down(MouseButton::Left);
            render_nodes(&mut app, after.clone());
            if redrawn {
                paint(&mut app);
            }
            app.on_mouse_up(MouseButton::Left);
            app.flush_page_inputs();
            let messages = sent_messages(&mut app);
            let method = (messages.iter())
                .filter_map(|message| message.get("method")?.as_str())
                .find(|name| matches!(*name, "winc/click" | "winc/change"));
            assert_eq!(method, expected, "case {at}, redrawn {redrawn}");
        }
    }
    delete_for_test(&dir).unwrap();
}

/// 窗口缩小时优先缩短下拉框的显示值，末端的操作按钮保持对齐且不换行。
#[test]
fn compact_toolbar_keeps_trailing_button_on_resize() {
    let (mut app, dir) = page_app("compact-toolbar");
    let nodes=Json::parse(r#"[
        {"type":"box","style":"card","maxWidth":680,"children":[
            {"type":"input","multiline":true,"id":"prompt"},
            {"type":"box","direction":"row","style":"toolbar","gap":4,"children":[
                {"type":"select","compact":true,"id":"model","value":0,"options":["A very long model name with a context size and a long provider name that cannot fit a narrow pane"]},
                {"type":"box"},
                {"type":"button","style":"chip","id":"usage","text":"3%","ring":0.03},
                {"type":"button","compact":true,"icon":"winc:send","primary":true,"id":"send","text":"Send"}
            ]}
        ]}
    ]"#).unwrap();
    render_nodes(&mut app, nodes.as_array().unwrap().to_vec());
    for width in [1330., 855., 660.] {
        app.frame.renderer = Some(offscreen(&app, (width, 760.), 1.));
        shoot_if_asked(&mut app, &format!("usage-toolbar-{width}"));
        let rect = |id: &str| {
            app.hits
                .plugin_page
                .iter()
                .find(|(_, hit)| hit.id.as_ref() == id)
                .unwrap()
                .0
        };
        let (model, send, prompt) = (rect("model"), rect("send"), rect("prompt"));
        assert_eq!(model.y, send.y);
        let usage = rect("usage");
        assert!(model.right() <= usage.x);
        assert_eq!(usage.right() + 4., send.x);
        assert_eq!(usage.y + usage.h / 2., send.y + send.h / 2.);
        assert_eq!(send.right(), prompt.right());
        assert!(prompt.w <= 660.);
    }
    delete_for_test(&dir).unwrap();
}

/// 对话保持窄列，滚动轨道贴着编辑区右缘。
#[test]
fn conversation_scrollbar_stays_at_page_edge() {
    let (mut app, dir) = page_app("plugin-chat-edge-scroll");
    let doc = app.editor.active().unwrap().id;
    let history = text(&"long conversation\n".repeat(100)).compact();
    let nodes = Json::parse(&format!(r#"[
        {{"type":"box","id":"log","grow":true,"anchor":"end","maxWidth":900,"children":[
            {{"type":"code","text":{history}}},
            {{"type":"box","id":"message","click":true,"children":[{{"type":"text","text":"Hello"}}]}}
        ]}},
        {{"type":"box","maxWidth":900,"children":[{{"type":"input","id":"prompt"}}]}}
    ]"#)).unwrap();
    let params = Json::object([
        ("page", text("main")),
        ("width", text("wide")),
        ("nodes", nodes),
    ]);
    app.code_message("acme.a", &notification("winc/render", params));
    let bar = |app: &App| {
        let (revision, view, ..) = app.page_hit_stamp(doc);
        let bar = app
            .preview
            .pages
            .bars(doc, revision, view)
            .find(|bar| bar.end)
            .unwrap();
        let editor = app.layout.editor;
        let message = agent_hit(app, "message").unwrap();
        let prompt = agent_hit(app, "prompt").unwrap();
        assert_eq!(bar.track.right(), editor.right());
        assert!(bar.thumb.x > message.right());
        assert_eq!((message.x, message.w), (prompt.x, prompt.w));
        assert_eq!(message.w, (editor.w - 64.).min(900.));
        (bar.thumb, bar.max)
    };
    for width in [1100., 1800.] {
        app.frame.renderer = Some(offscreen(&app, (width, 760.), 1.));
        paint(&mut app);
        bar(&app);
    }
    let (thumb, max) = bar(&app);
    let (x, y) = (thumb.x + thumb.w / 2., thumb.y + thumb.h / 2.);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(app.pointer.drag, Drag::Scrollbar { .. }));
    app.on_mouse_move(x, y - 40.);
    paint(&mut app);
    assert!(app.plugin_page(doc).unwrap().view.offset("log", max, true) < max);
    app.on_mouse_up(MouseButton::Left);
    delete_for_test(&dir).unwrap();
}

#[test]
fn nested_output_thumb_follows_downward_drag() {
    let (mut app, dir) = page_app("plugin-output-drag");
    let doc = app.editor.active().unwrap().id;
    // 交替模拟任务结构更新和单条回复增长，保留正在拖动的工具输出框。
    let history = text(&"chat\n".repeat(65)).compact();
    let output = text(&"example output\n".repeat(56)).compact();
    let log = |step: usize| {
        Json::parse(&format!(r#"{{
            "type":"box","id":"log","grow":true,"anchor":"end","children":[
                {{"type":"code","text":{history}}},
                {{"type":"tabs","kind":"disclosure","id":"tool-0","selected":0,"titles":["Run"],"children":[
                    {{"type":"box","id":"body-tool-0","maxHeight":320,"children":[{{"type":"code","text":{output}}}]}}
                ]}},
                {{"type":"text","id":"reply","text":"streaming {step}"}}
            ]
        }}"#)).unwrap()
    };
    render_nodes(
        &mut app,
        vec![
            log(0),
            node(
                "input",
                &[("id", text("prompt")), ("multiline", Json::Bool(true))],
            ),
        ],
    );
    paint(&mut app);
    let thumb = |app: &App| {
        let (revision, view, ..) = app.page_hit_stamp(doc);
        app.preview
            .pages
            .bars(doc, revision, view)
            .find(|b| b.key.is_some() && !b.end)
            .expect("inner track")
            .thumb
    };
    let first = thumb(&app);
    let (x, y) = (first.x + first.w / 2., first.y + first.h / 2.);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(app.pointer.drag, Drag::Scrollbar { .. }));
    for i in 1..=20 {
        let dy = i as f32 * 5.;
        app.on_mouse_move(x, y + dy);
        paint(&mut app);
        let pos = thumb(&app).y;
        assert!(
            (pos - first.y - dy).abs() < 1.,
            "drag {dy}: initial {}, now {pos}",
            first.y
        );
        if i % 2 == 0 {
            update_node(&mut app, "log", log(i));
        } else {
            update_node(
                &mut app,
                "reply",
                node(
                    "text",
                    &[("id", text("reply")), ("text", text("line one\nline two"))],
                ),
            );
        }
        paint(&mut app);
        assert_eq!(
            thumb(&app).y,
            pos,
            "thumb jumped on redraw after dragging down {dy}"
        );
    }
    app.on_mouse_up(MouseButton::Left);
    delete_for_test(&dir).unwrap();
}

#[test]
fn conversation_follows_only_after_scrolling_back_to_end() {
    let (mut app, dir) = page_app("plugin-follow");
    let doc = app.editor.active().unwrap().id;
    let log = |n| {
        node(
            "box",
            &[
                ("id", text("log")),
                ("grow", Json::Bool(true)),
                ("anchor", text("end")),
                (
                    "children",
                    Json::Array(vec![node("code", &[("text", text(&"line\n".repeat(n)))])]),
                ),
            ],
        )
    };
    render_nodes(&mut app, vec![log(75)]);
    paint(&mut app);
    let state = |app: &App| {
        let (revision, view, ..) = app.page_hit_stamp(doc);
        let bar = app
            .preview
            .pages
            .bars(doc, revision, view)
            .find(|b| b.end)
            .unwrap();
        let offset = app
            .plugin_page(doc)
            .unwrap()
            .view
            .offset("log", bar.max, true);
        ((bar.track.x + 10., bar.track.y + 30.), offset, bar.max)
    };
    let (at, start, max) = state(&app);
    assert_eq!(start, max);
    app.scroll_page_boxes(doc, at, 90.);
    paint(&mut app);
    let (_, up, _) = state(&app);
    assert!(up < start);
    update_node(&mut app, "log", log(80));
    paint(&mut app);
    assert_eq!(state(&app).1, up);
    app.scroll_page_boxes(doc, at, -10000.);
    paint(&mut app);
    update_node(&mut app, "log", log(90));
    paint(&mut app);
    let (_, end, max) = state(&app);
    assert_eq!(end, max);
    assert!(end > start);
    delete_for_test(&dir).unwrap();
}

/// 操作行仅在悬浮上一个兄弟行（文本气泡）时展示，移到操作上保持展示，离开后收起。
#[test]
fn hover_reveal_previous_shows_actions_for_bubble() {
    let (mut app, dir) = page_app("plugin-hover-previous");
    let bubble = node(
        "box",
        &[
            ("style", text("surface")),
            ("align", text("end")),
            ("maxWidth", Json::Number(660.)),
            ("hover", Json::Bool(true)),
            (
                "children",
                Json::Array(vec![node("text", &[("text", text("hello"))])]),
            ),
        ],
    );
    let actions = node(
        "box",
        &[
            ("direction", text("row")),
            ("style", text("toolbar")),
            ("gap", Json::Number(4.)),
            ("reveal", text("previous")),
            (
                "children",
                Json::Array(vec![
                    node("box", &[]),
                    node(
                        "button",
                        &[
                            ("id", text("copy")),
                            ("text", text("复制")),
                            ("icon", text("winc:copy")),
                            ("compact", Json::Bool(true)),
                            ("subtle", Json::Bool(true)),
                        ],
                    ),
                    node(
                        "button",
                        &[
                            ("id", text("edit")),
                            ("text", text("编辑重发")),
                            ("icon", text("winc:edit")),
                            ("compact", Json::Bool(true)),
                            ("subtle", Json::Bool(true)),
                        ],
                    ),
                ]),
            ),
        ],
    );
    render_nodes(
        &mut app,
        vec![node(
            "box",
            &[
                ("gap", Json::Number(4.)),
                ("children", Json::Array(vec![bubble, actions])),
            ],
        )],
    );
    paint(&mut app);
    let has_copy = |app: &App| {
        app.hits
            .plugin_page
            .iter()
            .any(|(_, hit)| hit.id.as_ref() == "copy")
    };
    assert!(!has_copy(&app), "操作默认不展示");
    let bubble = app
        .hits
        .plugin_page
        .iter()
        .filter(|(_, hit)| hit.kind == HitKind::Inert)
        .min_by(|a, b| a.0.y.total_cmp(&b.0.y))
        .map(|(rect, _)| *rect)
        .expect("气泡接收悬停");
    app.on_mouse_move(bubble.x + bubble.w / 2., bubble.y + bubble.h / 2.);
    paint(&mut app);
    assert!(has_copy(&app), "悬浮气泡后展示操作");
    let target = app
        .hits
        .plugin_page
        .iter()
        .find(|(_, hit)| hit.id.as_ref() == "copy")
        .unwrap()
        .0;
    let edit = app
        .hits
        .plugin_page
        .iter()
        .find(|(_, hit)| hit.id.as_ref() == "edit")
        .unwrap()
        .0;
    assert_eq!((target.w, target.h), (28.0, 28.0), "图标按钮只画图标");
    assert_eq!((edit.w, edit.h), (28.0, 28.0), "编辑图标按钮只画图标");
    app.on_mouse_move(target.x + target.w / 2., target.y + target.h / 2.);
    paint(&mut app);
    assert!(has_copy(&app), "移到操作上保持展示");
    app.on_mouse_move(0.0, 0.0);
    paint(&mut app);
    assert!(!has_copy(&app), "离开后收起");
    delete_for_test(&dir).unwrap();
}

/// 渲染 `winc-agent` 的测试导出的一份页面样本。`action` 是要等到图标画出来的按钮。
fn agent_fixture(app: &mut App, dir: &std::path::Path, name: &str, width: usize, action: &str) {
    agent_page(app, dir, name, width, action, name);
}

/// 同 [`agent_fixture`]，截图另存为 `shot`。
fn agent_page(
    app: &mut App,
    dir: &std::path::Path,
    name: &str,
    width: usize,
    action: &str,
    shot: &str,
) {
    agent_scaled(app, dir, name, width, action, shot, 1.);
}

/// 同 [`agent_page`]，离屏渲染的比例为 `scale`（放大看图标时用）。
fn agent_scaled(
    app: &mut App,
    dir: &std::path::Path,
    name: &str,
    width: usize,
    action: &str,
    shot: &str,
    scale: f32,
) {
    let content = std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap();
    let nodes = Json::parse(&content).unwrap();
    app.frame.renderer = Some(offscreen(app, (width as f32 + 310., 740.), scale));
    app.code_message(
        "acme.a",
        &notification(
            "winc/render",
            Json::object([
                ("page", text("main")),
                ("width", text("wide")),
                ("nodes", nodes),
            ]),
        ),
    );
    // 图标由后台栅格化。等到按钮中央出现与底色不同的图标像素再验收。
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        paint(app);
        let rect = agent_hit(app, action).unwrap_or_else(|| panic!("{name}: {action}"));
        let snap = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
        let scale = scale as usize;
        let x = (rect.x + rect.w / 2.) as usize * scale;
        let y = (rect.y + rect.h / 2.) as usize * scale;
        let pixel = |x: usize, y: usize| snap.pixels[y * snap.width as usize + x];
        let bg = pixel(x - 10 * scale, y);
        if (y - 6 * scale..=y + 6 * scale)
            .any(|j| (x - 6 * scale..=x + 6 * scale).any(|i| pixel(i, j) != bg))
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "missing icon: {name}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    shoot_if_asked(app, shot);
}

/// 页面上标识为 `id` 的节点的区域。
fn agent_hit(app: &App, id: &str) -> Option<Rect> {
    app.hits
        .plugin_page
        .iter()
        .find(|(_, hit)| hit.id.as_ref() == id)
        .map(|(rect, _)| *rect)
}

/// 页面 `doc` 上标识为 `id` 的输入框的文字，输入框不在页面上时为空。
fn page_field_text(app: &App, doc: DocumentId, id: &str) -> Option<String> {
    app.plugin_page(doc)?
        .inputs
        .iter()
        .find(|field| field.id == id)
        .map(|field| field.field.text().to_owned())
}

/// 输入框带 `focus` 时，头一次出现在用户正在操作的页面上就取得焦点，光标落到文字末尾；之后
/// 同样的内容再渲染不抢焦点，禁用的输入框和后台标签页里的输入框不取得焦点。
#[test]
fn focus_input_takes_the_keyboard_when_it_arrives() {
    let (mut app, dir) = page_app("plugin-input-focus");
    let doc = app.editor.active().unwrap().id;
    let field = |id: &str, extra: &[(&str, Json)]| {
        let mut fields = vec![("id", text(id))];
        fields.extend(extra.iter().cloned());
        node("input", &fields)
    };
    let wants = [("focus", Json::Bool(true))];
    let focused = |app: &mut App| app.focused_page_field().map(|field| field.id.clone());
    render_nodes(&mut app, vec![field("a", &[])]);
    paint(&mut app);
    assert_eq!(focused(&mut app), None);
    // 定位只属于最近操作过的页面：相当于用户刚在这个页面上点了编辑图标。
    app.page_interaction(Some(doc));
    let hello = [("focus", Json::Bool(true)), ("value", text("hello"))];
    update_node(&mut app, "a", field("b", &hello));
    paint(&mut app);
    let typing = app.focused_page_field().expect("新来的输入框取得焦点");
    assert_eq!(typing.id, "b");
    // 光标落在文字末尾，接着输入就是修改。
    assert_eq!(typing.field.caret(), "hello".len());
    // 焦点移到别处后，同样的内容再渲染一次不会把它抢回来。
    app.leave_page_field(doc);
    update_node(&mut app, "b", field("b", &wants));
    paint(&mut app);
    assert_eq!(focused(&mut app), None);
    let disabled = [("focus", Json::Bool(true)), ("disabled", Json::Bool(true))];
    update_node(&mut app, "b", field("c", &disabled));
    paint(&mut app);
    assert_eq!(focused(&mut app), None);
    // 页面在后台标签页里时，新来的输入框不取得焦点。
    app.open_plugin_page("acme.a", "other", "B").unwrap();
    render_nodes(&mut app, vec![field("d", &wants)]);
    paint(&mut app);
    let page_focus = app
        .plugin_page(doc)
        .and_then(|page| page.focus.as_ref().map(|id| id.to_string()));
    assert_ne!(page_focus.as_deref(), Some("d"));
    delete_for_test(&dir).unwrap();
}

/// 带 `focus` 的输入框出现在视口之外时（点了较早消息的编辑图标），页面滚到它可见。
#[test]
fn focus_input_out_of_view_scrolls_the_page_to_it() {
    let (mut app, dir) = page_app("plugin-input-focus-scroll");
    app.frame.renderer = Some(offscreen(&app, (900., 600.), 1.));
    let doc = app.editor.active().unwrap().id;
    let composer = |id: &str, focus: bool| {
        node(
            "box",
            &[
                ("id", text("composer")),
                (
                    "children",
                    Json::Array(vec![node(
                        "input",
                        &[("id", text(id)), ("focus", Json::Bool(focus))],
                    )]),
                ),
            ],
        )
    };
    render_nodes(
        &mut app,
        vec![
            node("code", &[("text", text(&"line\n".repeat(200)))]),
            composer("draft", false),
        ],
    );
    paint(&mut app);
    // 视口外的节点不登记可点区域。
    let area = app.page_area(doc);
    assert!(agent_hit(&app, "draft").is_none(), "输入框起初在视口之外");
    app.page_interaction(Some(doc));
    update_node(&mut app, "composer", composer("edit", true));
    paint(&mut app);
    let shown = agent_hit(&app, "edit").expect("输入框滚入视野");
    assert!(
        shown.y >= area.y && shown.bottom() <= area.bottom(),
        "{shown:?} {area:?}"
    );
    let typing = app.focused_page_field().unwrap();
    assert_eq!(typing.id, "edit");
    delete_for_test(&dir).unwrap();
}

/// 局部替换把一个输入框换成另一个标识的输入框、再换回来时文字各归各位：离开的输入框再出现时
/// 取节点给出的文字。
#[test]
fn update_can_swap_page_inputs_and_restore_their_text() {
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = page_app("plugin-swap-inputs");
    let doc = app.editor.active().unwrap().id;
    let composer = |id: &str, value: &str, focus: bool| {
        node(
            "box",
            &[
                ("id", text("composer")),
                (
                    "children",
                    Json::Array(vec![node(
                        "input",
                        &[
                            ("id", text(id)),
                            ("value", text(value)),
                            ("multiline", Json::Bool(true)),
                            ("submit", text("enter")),
                            ("focus", Json::Bool(focus)),
                        ],
                    )]),
                ),
            ],
        )
    };
    render_nodes(&mut app, vec![composer("prompt", "", false)]);
    paint(&mut app);
    app.focus_page_field(doc, "prompt".into());
    app.focused_page_field()
        .unwrap()
        .field
        .set_text("unsent draft");
    app.page_interaction(Some(doc));
    update_node(&mut app, "composer", composer("revision", "hello", true));
    paint(&mut app);
    assert_eq!(page_field_text(&app, doc, "prompt"), None);
    assert_eq!(
        page_field_text(&app, doc, "revision").as_deref(),
        Some("hello")
    );
    // 换进来的输入框接过键盘焦点，回车提交的是它自己的标识和文字。
    let typing = app.focused_page_field().unwrap();
    assert_eq!(typing.id, "revision");
    typing.field.set_text("modified");
    app.code_fake_sent("acme.a");
    app.page_field_key(&Key::Named(NamedKey::Enter), false);
    let sent = app.code_fake_sent("acme.a");
    assert!(
        sent.iter()
            .any(|m| m.contains("winc/submit") && m.contains("revision") && m.contains("modified")),
        "{sent:?}"
    );
    // 草稿框回来时不要求焦点：焦点随离开的编辑框一起离开页面。
    update_node(
        &mut app,
        "composer",
        composer("prompt", "unsent draft", false),
    );
    paint(&mut app);
    assert!(app.focused_page_field().is_none(), "输入框离开后不再有焦点");
    assert_eq!(page_field_text(&app, doc, "revision"), None);
    assert_eq!(
        page_field_text(&app, doc, "prompt").as_deref(),
        Some("unsent draft")
    );
    delete_for_test(&dir).unwrap();
}

/// 一条提示条：带图标的说明、空白和文字样的“取消”。`pad` 为空时用容器的默认留白。
fn strip(pad: Option<f64>, label: &str) -> Vec<Json> {
    let mut fields = vec![
        ("id", text("strip")),
        ("style", text("surface")),
        (
            "children",
            Json::Array(vec![node(
                "box",
                &[
                    ("direction", text("row")),
                    ("style", text("toolbar")),
                    ("gap", Json::Number(4.)),
                    (
                        "children",
                        Json::Array(vec![
                            node(
                                "text",
                                &[
                                    ("id", text("label")),
                                    ("text", text(label)),
                                    ("muted", Json::Bool(true)),
                                    ("icon", text("winc:edit")),
                                ],
                            ),
                            node("box", &[]),
                            node(
                                "button",
                                &[
                                    ("id", text("cancel")),
                                    ("text", text("Cancel")),
                                    ("subtle", Json::Bool(true)),
                                ],
                            ),
                        ]),
                    ),
                ],
            )]),
        ),
    ];
    if let Some(pad) = pad {
        fields.push(("pad", Json::Number(pad)));
    }
    vec![node("box", &fields)]
}

/// 提示条的像素几何。
struct StripInk {
    /// 条的高度。
    height: usize,
    /// 说明左边最左一列图标墨迹和其后第一列文字墨迹的横坐标，图标还没有画出来时为空。
    ink: Option<(f32, f32)>,
    /// 条的左沿和右沿（窗口坐标）。
    edges: (f32, f32),
}

/// 从提示条里的“取消”按钮 `cancel` 量出条的像素几何，`last` 是条里最右边的按钮。图标由后台
/// 栅格化，等到它出现或超时。
fn strip_ink(app: &mut App, cancel: Rect, last: Rect) -> StripInk {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        paint(app);
        let snap = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
        let pixel = |x: i32, y: i32| snap.pixels[y as usize * snap.width as usize + x as usize];
        // `cancel` 左边 60 像素是条里的空白。
        let (cx, cy) = (cancel.x as i32 - 60, (cancel.y + cancel.h / 2.) as i32);
        let fill = pixel(cx, cy);
        // 最右边的按钮与条的右沿之间是留白：向右数到底色之外的第一列就是右沿；再往右是条外的
        // 底色。
        let right = (1..4000)
            .find(|d| pixel(last.right() as i32 + 2 + d, cy) != fill)
            .map_or(0, |d| last.right() as i32 + 1 + d);
        let outside = pixel(right + 6, cy);
        // 沿按钮所在的这一行向左数到条外就是左沿，说明折成几行都不受影响。离左沿 5 像素的一列
        // 上没有墨迹：从这一列向上下数到条外就是上下沿。
        let left = (1..4000)
            .find(|d| pixel(cx - d, cy) == outside)
            .map_or(0, |d| cx - d + 1);
        let (above, below) = (
            (1..400)
                .find(|d| pixel(left + 5, cy - d) == outside)
                .unwrap_or(0)
                - 1,
            (1..400)
                .find(|d| pixel(left + 5, cy + d) == outside)
                .unwrap_or(0)
                - 1,
        );
        // 条的上下各留 6 像素不找墨迹：圆角的过渡色在那里，图标和文字都不在。
        let ink = |x: i32| (cy - above + 6..cy + below - 5).any(|y| pixel(x, y) != fill);
        // 说明左边最靠左的墨迹是图标：在左沿之后的这一段里找，免得把后面的文字当成图标。
        let Some(icon) = (3..30).find(|dx| ink(left + dx)) else {
            assert!(std::time::Instant::now() < deadline, "说明左边没有画出图标");
            std::thread::sleep(std::time::Duration::from_millis(5));
            continue;
        };
        let word = (icon + 19..icon + 60).find(|x| ink(left + x));
        return StripInk {
            height: (above + below + 1) as usize,
            ink: word.map(|word| ((left + icon) as f32, (left + word) as f32)),
            edges: (left as f32, right as f32 + 1.0),
        };
    }
}

/// `rect`（逻辑像素）里与其中最常见的颜色不同的像素的 RGB，即图标和它抗锯齿边缘的墨迹。
fn ink_pixels(app: &App, rect: Rect, scale: f32) -> Vec<(u8, u8, u8)> {
    let snap = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let (x0, y0) = (
        ((rect.x + 3.) * scale) as usize,
        ((rect.y + 3.) * scale) as usize,
    );
    let (w, h) = (
        ((rect.w - 6.) * scale) as usize,
        ((rect.h - 6.) * scale) as usize,
    );
    let at = |x: usize, y: usize| snap.pixels[y * snap.width as usize + x];
    let mut counts: std::collections::HashMap<u32, usize> = Default::default();
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            *counts.entry(at(x, y)).or_default() += 1;
        }
    }
    let bg = counts
        .iter()
        .max_by_key(|(_, n)| **n)
        .map_or(0, |(px, _)| *px);
    (y0..y0 + h)
        .flat_map(|y| (x0..x0 + w).map(move |x| at(x, y)))
        .filter(|px| *px != bg)
        .map(|px| ((px >> 16) as u8, (px >> 8) as u8, px as u8))
        .collect()
}

/// 复制前后和过渡途中的复制按钮：位置和大小不变，对勾用成功色，过渡途中旧图标淡出、新图标
/// 露出来。页面和按钮都来自 `winc-agent` 的 `title_states_for_wide_and_narrow_windows`，过渡停在
/// 中途（固定的时钟）。
#[test]
#[ignore = "requires WINC_AGENT_FIXTURES from winc-agent"]
fn agent_copy_fixtures() {
    use crate::app::animation::Clock;
    use crate::app::plugins::pages::Tone;
    let dir = std::path::PathBuf::from(std::env::var_os("WINC_AGENT_FIXTURES").unwrap());
    let (mut app, root) = page_app("agent-copy");
    for width in [310, 940] {
        agent_fixture(
            &mut app,
            &dir,
            &format!("history-{width}"),
            width,
            "archive",
        );
        let cancel = agent_hit(&app, "history-cancel").expect("取消回滚");
        let confirm = agent_hit(&app, "history-confirm").expect("确认回滚");
        assert!(cancel.right() <= confirm.x && confirm.right() <= app.layout.window.right());
    }
    let doc = app.editor.active().unwrap().id;
    // 放大一倍渲染，截图里看得清图标。
    const SCALE: f32 = 2.;
    let load = |name: &str| {
        Json::parse(&std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap()).unwrap()
    };
    fn find<'a>(nodes: &'a [Json], id: &str) -> Option<&'a Json> {
        nodes.iter().find_map(|node| {
            if node.get("id").and_then(Json::as_str) == Some(id) {
                return Some(node);
            }
            find(node.get("children").and_then(Json::as_array)?, id)
        })
    }
    let button = |page: &str| {
        let page = load(page);
        let nodes = page.as_array().unwrap();
        find(nodes, "copy-user-0")
            .cloned()
            .unwrap_or_else(|| panic!("{page:?}"))
    };
    let rgb = |colour: cpui_render::Color| {
        [colour.r, colour.g, colour.b].map(|part| (part * 255.).round() as u8)
    };
    let greenish = |&(r, g, b): &(u8, u8, u8)| i32::from(g) - i32::from(r).max(i32::from(b)) > 6;
    let near = |a: (u8, u8, u8), b: [u8; 3]| {
        [a.0, a.1, a.2]
            .iter()
            .zip(b)
            .all(|(x, y)| x.abs_diff(y) <= 3)
    };
    let swaps = |app: &App| app.plugin_page(doc).unwrap().view.swaps.len();
    let target = |app: &App| agent_hit(app, "copy-user-0").expect("复制按钮");
    let frozen = |app: &mut App, at: std::time::Duration, shot: &str| {
        // 位图画好之后过渡才开始计时；把时钟停在 `at` 处，这一帧就是确定的中途画面。
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !app
            .plugin_page(doc)
            .unwrap()
            .view
            .swaps
            .get("copy-user-0")
            .is_some_and(|swap| swap.clock.is_some())
        {
            assert!(
                std::time::Instant::now() < deadline,
                "{shot}: 图标没有画出来"
            );
            paint(app);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.plugin_page_mut(doc)
            .unwrap()
            .view
            .swaps
            .get_mut("copy-user-0")
            .unwrap()
            .clock = Some(Clock::frozen(at, crate::app::animation::ICON_SWAP));
        paint_once(app);
        shoot_if_asked(app, shot);
    };
    // 把时钟拨到过渡的终点，这一帧之后就不再有过渡。
    let settle = |app: &mut App, shot: &str| {
        if let Some(swap) = app
            .plugin_page_mut(doc)
            .and_then(|page| page.view.swaps.get_mut("copy-user-0"))
        {
            swap.clock = Some(Clock::frozen(
                crate::app::animation::ICON_SWAP,
                crate::app::animation::ICON_SWAP,
            ));
        }
        paint(app);
        assert_eq!(swaps(app), 0, "{shot}: 过渡结束");
        shoot_if_asked(app, shot);
    };
    for (_, widths, label) in [((), vec![310, 940], "light"), ((), vec![940], "dark")] {
        for width in widths {
            let name = format!("copy-{label}-{width}");
            let (idle, copied) = (
                button(&format!("title-{width}")),
                button(&format!("copied-{width}")),
            );
            agent_scaled(
                &mut app,
                &dir,
                &format!("title-{width}"),
                width,
                "archive",
                &format!("{name}-page"),
                SCALE,
            );
            // 悬停自己的消息，操作行显现出来，再把鼠标移到复制按钮上。
            let regions: Vec<Rect> = app
                .hits
                .plugin_page
                .iter()
                .filter(|(_, hit)| hit.kind == HitKind::Inert)
                .map(|(rect, _)| *rect)
                .collect();
            for rect in regions {
                app.on_mouse_move(rect.x + rect.w / 2., rect.y + rect.h / 2.);
                paint(&mut app);
                if agent_hit(&app, "copy-user-0").is_some() {
                    break;
                }
            }
            let place = target(&app);
            app.on_mouse_move(place.x + place.w / 2., place.y + place.h / 2.);
            paint(&mut app);
            let place = target(&app);
            shoot_if_asked(&mut app, &format!("{name}-idle"));
            let success = rgb(Tone::Success.color(&app.palette));
            assert!(
                !ink_pixels(&app, place, SCALE).iter().any(greenish),
                "{name}: 复制图标不带绿色"
            );
            // 复制之后换成对勾。过渡的前半段旧图标还在淡出，随后新图标露出来。
            update_node(&mut app, "copy-user-0", copied.clone());
            frozen(
                &mut app,
                std::time::Duration::from_millis(40),
                &format!("{name}-swap-1"),
            );
            assert_eq!(target(&app), place, "{name}: 位置和大小不变");
            let early = ink_pixels(&app, place, SCALE);
            assert!(!early.is_empty(), "{name}: 旧图标还在");
            frozen(
                &mut app,
                std::time::Duration::from_millis(70),
                &format!("{name}-swap-2"),
            );
            let middle = ink_pixels(&app, place, SCALE);
            assert!(
                middle.iter().any(greenish),
                "{name}: 新图标露出来：{middle:?}"
            );
            // 过渡结束：按钮里只剩成功色的对勾。
            frozen(
                &mut app,
                std::time::Duration::from_millis(200),
                &format!("{name}-copied"),
            );
            let ink = ink_pixels(&app, place, SCALE);
            assert!(
                ink.iter().any(|pixel| near(*pixel, success)),
                "{name}: 对勾用成功色 {success:?}：{ink:?}"
            );
            assert_eq!(target(&app), place, "{name}: 位置和大小不变");
            settle(&mut app, &format!("{name}-copied"));
            // 停留够了时间换回复制图标，同样过渡一次。
            update_node(&mut app, "copy-user-0", idle);
            frozen(
                &mut app,
                std::time::Duration::from_millis(70),
                &format!("{name}-back"),
            );
            settle(&mut app, &format!("{name}-restored"));
            let ink = ink_pixels(&app, target(&app), SCALE);
            assert!(!ink.iter().any(greenish), "{name}: 换回了复制图标：{ink:?}");
        }
        app.apply_theme(winc_config::ThemeChoice::Dark);
    }
    delete_for_test(&root).unwrap();
}

/// 段落带图标时，图标画在第一行文字的左侧，文字右移一列；容器给出 `pad` 时上下留白随之改变。
#[test]
fn text_icon_and_box_pad() {
    let (mut app, dir) = page_app("plugin-text-icon");
    app.frame.renderer = Some(offscreen(&app, (900., 600.), 1.));
    for (pad, height) in [(None, 44), (Some(2.), 32), (Some(0.), 28)] {
        render_nodes(&mut app, strip(pad, "menu"));
        paint(&mut app);
        let cancel = agent_hit(&app, "cancel").unwrap_or_else(|| panic!("pad {pad:?}"));
        let StripInk {
            height: measured,
            ink,
            ..
        } = strip_ink(&mut app, cancel, cancel);
        assert_eq!(measured, height, "pad {pad:?}: 上下留白");
        let (icon, word) = ink.expect("说明左边有图标");
        // 量的是墨迹，图标和字形各有不到 1 像素的边距。
        assert!(
            (20.0..=24.0).contains(&(word - icon)),
            "pad {pad:?}: 文字在图标右边 22 像素，实为 {}",
            word - icon
        );
    }
    // 拖动选区时指针落到图标上，选区的端点停在文字开头。
    render_nodes(&mut app, strip(Some(2.), "menu"));
    paint(&mut app);
    let cancel = agent_hit(&app, "cancel").unwrap();
    let (icon, word) = strip_ink(&mut app, cancel, cancel).ink.unwrap();
    let y = cancel.y + cancel.h / 2.;
    app.on_mouse_move(word + 16., y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(icon + 13., y);
    app.on_mouse_up(MouseButton::Left);
    let doc = app.editor.active().unwrap().id;
    let range = app
        .plugin_page(doc)
        .and_then(|page| page.view.selection.as_ref().map(|s| s.range()))
        .unwrap_or_else(|| panic!("拖动后留下选区"));
    assert_eq!(range.start, 0, "选区从文字开头起");
    assert!(
        (1..4).contains(&range.end),
        "选区到按下的位置为止：{range:?}"
    );
    delete_for_test(&dir).unwrap();
}

/// 悬浮弹层贴着锚点：默认两者的右沿对齐，`floatAlign` 为 `start` 时左沿对齐，锚点在正文列的
/// 最右边、放不下时整块左移。`float` 为 `above` 时只画在锚点上方，上方不够高就压扁；为 `auto`
/// 时上方放得下仍在上方，放不下改画到锚点下方。
#[test]
fn float_popover_follows_its_anchor() {
    /// 锚点按钮在它那一行里的位置。
    #[derive(Clone, Copy)]
    enum Place {
        Left,
        Middle,
        Right,
    }
    let (mut app, dir) = page_app("plugin-float");
    app.frame.renderer = Some(offscreen(&app, (900., 600.), 1.));
    // 一行控件，按钮在 `place` 说的地方：占满剩余宽度的空白把它挤到中间或最右边。
    let line = |place: Place| {
        let button = node("button", &[("id", text("target")), ("text", text("Go"))]);
        let children = match place {
            Place::Left => vec![button],
            Place::Middle => vec![node("box", &[]), button, node("box", &[])],
            Place::Right => vec![node("box", &[]), button],
        };
        node(
            "box",
            &[
                ("direction", text("row")),
                ("children", Json::Array(children)),
            ],
        )
    };
    let popover = |float: &str, start: bool| {
        let mut fields = vec![
            ("id", text("pop")),
            ("float", text(float)),
            ("floatAnchor", text("target")),
            ("maxWidth", Json::Number(160.)),
            (
                "children",
                Json::Array(vec![
                    node("text", &[("text", text("Sure?"))]),
                    node("button", &[("id", text("ok")), ("text", text("OK"))]),
                ]),
            ),
        ];
        if start {
            fields.push(("floatAlign", text("start")));
        }
        node("box", &fields)
    };
    // `filler` 行说明把锚点行推到页面中间；为 0 时锚点行就是页面的第一行。锚点和弹层放在同一个
    // 顶层节点里：锚点是按块登记的，弹层只能找到同一个块里排在它前面的控件。
    let show = |app: &mut App, filler: usize, place: Place, float: &str, start: bool| {
        let mut nodes: Vec<Json> = (0..filler)
            .map(|_| node("text", &[("text", text("Earlier message."))]))
            .collect();
        nodes.push(line(place));
        nodes.push(popover(float, start));
        render_nodes(app, vec![node("box", &[("children", Json::Array(nodes))])]);
        paint(app);
    };
    let rects = |app: &App| {
        let target = agent_hit(app, "target").expect("锚点按钮");
        let (pop, _) = app.hits.page_popovers.last().expect("悬浮弹层");
        (target, *pop)
    };
    // 正文列的右沿：按钮在行最右边时的位置。
    show(&mut app, 0, Place::Right, "auto", false);
    let (far_right, _) = rects(&app);

    // 锚点在行的中间，两边都放得下：弹层完整地画在它上方，下沿离锚点 6 像素；默认右沿对齐，
    // `floatAlign` 为 `start` 时左沿对齐。
    show(&mut app, 10, Place::Middle, "auto", false);
    let (target, pop) = rects(&app);
    assert_eq!(pop.right(), target.right(), "默认右沿对齐");
    assert_eq!((target.y - pop.bottom()).abs(), 6.0, "画在锚点上方");
    let whole = pop.h;
    assert!(whole > 40., "弹层没有被压扁：{whole}");
    show(&mut app, 10, Place::Middle, "auto", true);
    let (target, pop) = rects(&app);
    assert_eq!((pop.x, pop.w, pop.h), (target.x, 160., whole), "左沿对齐");

    // 贴着正文列边上的控件：左对齐的弹层在列的最左边时与按钮对齐，在列的最右边时放不下，整块
    // 左移，右沿停在列的右沿。
    show(&mut app, 10, Place::Left, "auto", true);
    let (target, pop) = rects(&app);
    assert_eq!(pop.x, target.x, "左沿对齐");
    show(&mut app, 10, Place::Right, "auto", true);
    let (target, pop) = rects(&app);
    assert_eq!(
        (pop.right(), pop.x),
        (far_right.right(), far_right.right() - 160.),
        "右边放不下，整块左移：{pop:?} {target:?}"
    );
    assert!(pop.x < target.x);
    // 右对齐的弹层照旧贴着按钮右沿，哪怕伸出正文列的左边。
    show(&mut app, 10, Place::Left, "auto", false);
    let (target, pop) = rects(&app);
    assert_eq!(pop.right(), target.right());

    // 锚点是页面的第一行，上方放不下：`above` 压扁了也留在上方，`auto` 改到锚点下方。
    show(&mut app, 0, Place::Left, "above", true);
    let (target, pop) = rects(&app);
    assert!(
        pop.bottom() <= target.y && pop.h < whole,
        "above 留在上方：{pop:?}"
    );
    show(&mut app, 0, Place::Left, "auto", true);
    let (target, pop) = rects(&app);
    assert!(pop.y >= target.bottom(), "auto 改到锚点下方：{pop:?}");
    assert!(
        (pop.h - whole).abs() <= 1.0,
        "改到下方后仍是完整高度：{pop:?}"
    );
    assert_eq!(pop.x, target.x);

    // 弹层盖住了锚点上面一行的按钮：点被盖住的按钮什么也不发给插件，点弹层里的按钮才发给插件。
    let mut covered = vec![
        node(
            "button",
            &[("id", text("covered")), ("text", text("Under"))],
        ),
        line(Place::Left),
        popover("auto", true),
    ];
    covered.extend((0..10).map(|_| node("text", &[("text", text("Earlier message."))])));
    covered.rotate_right(10);
    render_nodes(
        &mut app,
        vec![node("box", &[("children", Json::Array(covered))])],
    );
    paint(&mut app);
    let pop = rects(&app).1;
    let covered = agent_hit(&app, "covered").expect("被盖住的按钮");
    let ok = agent_hit(&app, "ok").expect("弹层里的按钮");
    assert!(
        pop.y <= covered.y
            && pop.bottom() >= covered.bottom()
            && pop.x <= covered.x
            && pop.right() >= covered.right(),
        "弹层盖住了上面的按钮：{pop:?} {covered:?}"
    );
    assert!(pop.y <= ok.y && ok.bottom() <= pop.bottom());
    // 「OK」正压在被盖住按钮的中间：点这里点的是「OK」。点被盖住按钮露在「OK」外面的那一角，
    // 什么也不发给插件。
    let centre = (covered.x + covered.w / 2., covered.y + covered.h / 2.);
    assert!(
        ok.x <= centre.0 && centre.0 <= ok.right() && ok.y <= centre.1 && centre.1 <= ok.bottom(),
        "「OK」压在被盖住的按钮上：{ok:?} {centre:?}"
    );
    app.code_fake_sent("acme.a");
    let corner = (covered.x + 3., covered.y + 3.);
    assert!(ok.x > corner.0, "{ok:?} {corner:?}");
    click(&mut app, corner);
    let sent = app.code_fake_sent("acme.a");
    assert!(
        sent.iter().all(|m| !m.contains("winc/click")),
        "点弹层里没有控件的地方不发给插件：{sent:?}"
    );
    click(&mut app, centre);
    let sent = app.code_fake_sent("acme.a");
    assert!(
        sent.iter()
            .any(|m| m.contains("winc/click") && m.contains("\"ok\""))
            && sent.iter().all(|m| !m.contains("covered")),
        "点弹层里的按钮发给插件，被盖住的按钮不点：{sent:?}"
    );
    delete_for_test(&dir).unwrap();
}

/// 可选的跨进程页面验收：回滚和重跑的确认是贴着点过的那个按钮的悬浮层，不在页面顶部。数据来自
/// `winc-agent` 的 `title_states_for_wide_and_narrow_windows` 和
/// `confirm_popover_fixtures_for_a_long_conversation`。
#[test]
#[ignore = "requires WINC_AGENT_FIXTURES from winc-agent"]
fn agent_confirm_fixtures() {
    let dir = std::path::PathBuf::from(std::env::var_os("WINC_AGENT_FIXTURES").unwrap());
    let (mut app, root) = page_app("agent-confirm");
    let hit = |app: &App, id: &str| agent_hit(app, id).unwrap_or_else(|| panic!("缺少 {id}"));
    let popover = |app: &App| {
        assert_eq!(app.hits.page_popovers.len(), 1, "只有一个确认弹层");
        app.hits.page_popovers[0].0
    };
    let inside = |app: &App, pop: Rect| {
        let area = app.page_area(app.editor.active().unwrap().id);
        assert!(
            pop.x >= area.x && pop.right() <= area.right(),
            "弹层在页面内：{pop:?} {area:?}"
        );
        let (cancel, confirm) = (hit(app, "history-cancel"), hit(app, "history-confirm"));
        assert!(cancel.right() <= confirm.x, "取消在确认左边");
        assert!(
            pop.x <= cancel.x
                && confirm.right() <= pop.right()
                && pop.y <= cancel.y
                && confirm.bottom() <= pop.bottom() + 0.5,
            "按钮在弹层里：{pop:?} {cancel:?} {confirm:?}"
        );
    };
    // 回复下面：每一档宽度下弹层都在「重新生成回复」上方 6 像素处，左沿与按钮对齐。没有等待
    // 确认的页面没有弹层，自己消息下面的操作行也要悬停才显示。
    for width in [310, 390, 480, 940] {
        agent_fixture(&mut app, &dir, &format!("title-{width}"), width, "archive");
        assert!(
            app.hits.page_popovers.is_empty(),
            "title-{width}: 没有等待确认时没有弹层"
        );
        assert!(
            agent_hit(&app, "user-rerun-0").is_none(),
            "title-{width}: 操作行悬停才显示"
        );
        let name = format!("history-{width}");
        agent_fixture(&mut app, &dir, &name, width, "archive");
        let (button, pop) = (hit(&app, "regenerate-1"), popover(&app));
        assert_eq!(button.y - pop.bottom(), 6.0, "{name}: 弹层在按钮上方");
        assert_eq!(pop.x, button.x, "{name}: 左沿与按钮对齐");
        inside(&app, pop);
        // 自己的消息下面：点「从此处重新运行」之后操作行一直显示，弹层贴着按钮上方；窄窗口里
        // 弹层折成三行高，这一行离页面顶部又近，上方放不下就改到按钮下方，高度不变。
        let name = format!("rerun-{width}");
        agent_fixture(&mut app, &dir, &name, width, "archive");
        let (button, pop) = (hit(&app, "user-rerun-0"), popover(&app));
        assert!(
            (button.y - pop.bottom()).abs() == 6.0 || pop.y >= button.bottom(),
            "{name}: 弹层贴着按钮上方或下方：{pop:?} {button:?}"
        );
        assert!(
            pop.x <= button.x && pop.right() >= button.right(),
            "{name}: 弹层盖住按钮上方：{pop:?} {button:?}"
        );
        inside(&app, pop);
    }
    // 长对话：锚点滚出视野时没有弹层。滚到顶部后，最旧一轮的弹层画在按钮上方；把这一行滚到
    // 紧贴标题下面时上方放不下，弹层改到按钮下方，仍是完整高度。
    agent_fixture(&mut app, &dir, "history-long-35", 940, "archive");
    let whole = popover(&app).h;
    // 点弹层里的「重新运行」，发给插件的就是它。
    let confirm = hit(&app, "history-confirm");
    app.code_fake_sent("acme.a");
    click(
        &mut app,
        (confirm.x + confirm.w / 2., confirm.y + confirm.h / 2.),
    );
    let sent = app.code_fake_sent("acme.a");
    assert!(
        sent.iter()
            .any(|m| m.contains("winc/click") && m.contains("history-confirm")),
        "{sent:?}"
    );
    agent_fixture(&mut app, &dir, "history-long-2", 940, "archive");
    assert!(
        app.hits.page_popovers.is_empty(),
        "锚点不在视野里时没有弹层"
    );
    let doc = app.editor.active().unwrap().id;
    let area = app.page_area(doc);
    let over = (area.x + area.w / 2., area.y + area.h / 2.);
    app.scroll_page_boxes(doc, over, f32::MAX);
    paint(&mut app);
    let (button, pop) = (hit(&app, "regenerate-2"), popover(&app));
    assert!(
        pop.bottom() <= button.y,
        "滚到顶部后画在按钮上方：{pop:?} {button:?}"
    );
    assert!((pop.h - whole).abs() <= 1.0, "完整高度：{} {whole}", pop.h);
    shoot_if_asked(&mut app, "history-long-2-top");
    let header = hit(&app, "archive");
    app.scroll_page_boxes(doc, over, header.bottom() + 14. - button.y);
    paint(&mut app);
    let (button, pop) = (hit(&app, "regenerate-2"), popover(&app));
    assert!(
        pop.y >= button.bottom(),
        "上方放不下，改到按钮下方：{pop:?} {button:?}"
    );
    assert!(
        (pop.h - whole).abs() <= 1.0,
        "改到下方后仍是完整高度：{pop:?}"
    );
    inside(&app, pop);
    shoot_if_asked(&mut app, "history-long-2-flipped");
    // 回到对话底部，再放大一倍渲染（Retina 屏幕）：位置按逻辑像素算，关系不变。
    app.scroll_page_boxes(doc, over, f32::MIN);
    paint(&mut app);
    agent_scaled(
        &mut app,
        &dir,
        "history-long-35",
        940,
        "archive",
        "history-long-35-2x",
        2.,
    );
    let (button, pop) = (hit(&app, "regenerate-35"), popover(&app));
    assert_eq!(
        (button.y - pop.bottom(), pop.x - button.x),
        (6.0, 0.0),
        "放大一倍：{pop:?} {button:?}"
    );
    inside(&app, pop);
    // 深色配色和英文下位置关系不变。
    app.apply_theme(winc_config::ThemeChoice::Dark);
    for name in [
        "history-940",
        "rerun-940",
        "history-long-35",
        "history-long-en-35",
        "history-long-en-2",
    ] {
        agent_page(
            &mut app,
            &dir,
            name,
            940,
            "archive",
            &format!("{name}-dark"),
        );
        if name.ends_with("-2") {
            assert!(app.hits.page_popovers.is_empty(), "{name}: 锚点不在视野里");
        } else {
            inside(&app, popover(&app));
        }
    }
    delete_for_test(&root).unwrap();
}

/// 可选的跨进程页面验收。使用 `winc-agent` 的 `composer_states_for_wide_and_narrow_windows` 生成数据。
#[test]
#[ignore = "requires WINC_AGENT_FIXTURES from winc-agent"]
fn agent_composer_fixtures() {
    use winit::keyboard::{Key, NamedKey};
    let dir = std::path::PathBuf::from(std::env::var_os("WINC_AGENT_FIXTURES").unwrap());
    let (mut app, root) = page_app("agent-composer");
    for action in ["stop", "send"] {
        for width in [310, 390, 480, 940] {
            let name = format!("{action}-{width}");
            agent_fixture(&mut app, &dir, &name, width, action);
            let rect = |id| agent_hit(&app, id).unwrap_or_else(|| panic!("{name}: {id}"));
            let button = rect(action);
            assert_eq!(button.right(), rect("prompt").right(), "{name}");
            assert_eq!(button.y, rect("config-0").y, "{name}");
            if width >= 380 {
                let usage = rect("usage");
                assert_eq!(usage.right() + 4., button.x, "{name}");
                assert_eq!(usage.y + usage.h / 2., button.y + button.h / 2., "{name}");
            }
        }
    }
    for width in [390, 480, 940] {
        let name = format!("usage-{width}");
        agent_fixture(&mut app, &dir, &name, width, "archive");
        assert!(
            !app.hits.page_popovers.is_empty(),
            "{name}: 上下文弹窗没有进入悬浮层绘制队列"
        );
        let usage = agent_hit(&app, "usage").unwrap();
        let (popover, _) = app.hits.page_popovers.last().unwrap();
        assert!(
            (usage.y - popover.bottom()).abs() <= 8.0,
            "{name}: 上下文弹窗没有贴着用量按钮，按钮上沿 {}，弹窗下沿 {}",
            usage.y,
            popover.bottom()
        );
        assert!(
            (usage.right() - popover.right()).abs() <= 8.0,
            "{name}: 上下文弹窗没有贴着用量按钮右侧，按钮 x={} w={} 右沿 {}，弹窗 x={} w={} 右沿 {}",
            usage.x,
            usage.w,
            usage.right(),
            popover.x,
            popover.w,
            popover.right()
        );
    }
    // 编辑消息：提示条在主输入区上方，是上下各留 4 像素的细条，铅笔图标从提示条左缘画起，
    // “取消”贴着提示条右缘，工具栏仍在最下面。
    for width in [310, 390, 480, 940] {
        let name = format!("edit-{width}");
        agent_fixture(&mut app, &dir, &name, width, "send");
        let rect = |id| agent_hit(&app, id).unwrap_or_else(|| panic!("{name}: {id}"));
        let (cancel, field, send) = (rect("discard-edit"), rect("revision"), rect("send"));
        assert!(cancel.bottom() <= field.y, "{name}: 提示条在输入区上方");
        assert_eq!(
            cancel.right() + 10.,
            send.right(),
            "{name}: 取消贴着提示条右缘"
        );
        assert!(send.y >= field.bottom(), "{name}: 工具栏在输入区下面");
        assert_eq!(field.right(), send.right(), "{name}: 输入区与工具栏同宽");
        let StripInk { height, ink, .. } = strip_ink(&mut app, cancel, cancel);
        assert_eq!(height, 36, "{name}: 提示条上下各留 4 像素");
        let (icon, _) = ink.unwrap_or_else(|| panic!("{name}: 说明左边没有画出铅笔"));
        // 量的是墨迹，离图标的左边有 1 到 2 像素的边距。
        assert!(
            (icon - field.x - 10.).abs() <= 2.5,
            "{name}: 铅笔从提示条左缘画起，实为 {icon}"
        );
    }
    // 用辅助程序画出的输入区走一遍切换。点编辑图标、回车提交和点“取消”都是页面上的一次操作。
    let composer = |name: &str| {
        let page = Json::parse(&std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap())
            .unwrap();
        page.as_array()
            .unwrap()
            .iter()
            .find(|n| n.get("id").and_then(Json::as_str) == Some("composer"))
            .cloned()
            .unwrap()
    };
    let (editing, idle, back) = (
        composer("edit-940"),
        composer("send-940"),
        composer("back-940"),
    );
    let typing = |app: &mut App| app.focused_page_field().map(|field| field.id.clone());
    agent_fixture(&mut app, &dir, "send-940", 940, "send");
    let doc = app.editor.active().unwrap().id;
    app.focus_page_field(doc, "prompt".into());
    app.focused_page_field()
        .unwrap()
        .field
        .set_text("unsent draft");
    // 点编辑图标：草稿输入框让位给编辑框，焦点交给它，回车提交的是它自己的文字。
    app.page_interaction(Some(doc));
    update_node(&mut app, "composer", editing.clone());
    paint(&mut app);
    assert_eq!(page_field_text(&app, doc, "prompt"), None);
    assert_eq!(
        page_field_text(&app, doc, "revision").as_deref(),
        Some("hello")
    );
    assert_eq!(typing(&mut app).as_deref(), Some("revision"));
    shoot_if_asked(&mut app, "edit-focused-940");
    app.focused_page_field().unwrap().field.set_text("modified");
    app.code_fake_sent("acme.a");
    app.page_field_key(&Key::Named(NamedKey::Enter), false);
    let sent = app.code_fake_sent("acme.a");
    assert!(
        sent.iter()
            .any(|m| m.contains("winc/submit") && m.contains("revision") && m.contains("modified")),
        "{sent:?}"
    );
    // 结束编辑后草稿框回来并接过焦点；再点一次编辑图标，焦点又交给编辑框。
    app.page_interaction(Some(doc));
    update_node(&mut app, "composer", back);
    paint(&mut app);
    assert_eq!(page_field_text(&app, doc, "revision"), None);
    assert_eq!(typing(&mut app).as_deref(), Some("prompt"));
    app.page_interaction(Some(doc));
    update_node(&mut app, "composer", editing);
    paint(&mut app);
    assert_eq!(typing(&mut app).as_deref(), Some("revision"));
    // 草稿框已经在页面上时，之后的绘制不再动焦点。
    app.leave_page_field(doc);
    app.page_interaction(Some(doc));
    update_node(&mut app, "composer", idle);
    paint(&mut app);
    assert_eq!(
        page_field_text(&app, doc, "prompt").as_deref(),
        Some(r#"@"src/host/pages.rs" @"tests/""#)
    );
    assert_eq!(typing(&mut app), None);
    delete_for_test(&root).unwrap();
}

/// 键盘焦点在一个按钮上时，带 `focus` 的输入框沿用它的标识顶替它。焦点请求要等下一帧排出
/// 位置才能交过去，中间界面照例核对焦点的那一拍不能报告“焦点离开”，否则插件会以为用户已经
/// 离开了刚出现的输入框。
#[test]
fn arriving_focus_holds_a_replaced_control_until_the_next_frame() {
    let (mut app, dir) = page_app("plugin-focus-handover");
    let doc = app.editor.active().unwrap().id;
    let focused = |app: &mut App| app.focused_page_field().map(|field| field.id.clone());
    let notices = |app: &mut App| -> Vec<String> {
        app.code_fake_sent("acme.a")
            .into_iter()
            .filter(|m| m.contains("winc/focused"))
            .collect()
    };
    render_nodes(
        &mut app,
        vec![node(
            "button",
            &[("id", text("title")), ("text", text("hello"))],
        )],
    );
    paint(&mut app);
    // 点一下名称：点击发给插件，按钮成为焦点所在的控件。
    app.page_interaction(Some(doc));
    app.click_page_button(0);
    app.report_page_focus();
    assert_eq!(notices(&mut app).len(), 1, "按钮成为焦点所在的控件");
    assert!(app.code_fake_sent("acme.a").is_empty());
    // 插件把按钮换成输入框。重绘之前界面照例再核对一次焦点：不能报成离开。
    update_node(
        &mut app,
        "title",
        node(
            "input",
            &[
                ("id", text("title")),
                ("value", text("hello")),
                ("focus", Json::Bool(true)),
            ],
        ),
    );
    app.report_page_focus();
    assert!(notices(&mut app).is_empty(), "输入框正要接过焦点，不算离开");
    paint(&mut app);
    assert_eq!(focused(&mut app).as_deref(), Some("title"));
    app.report_page_focus();
    assert!(notices(&mut app).is_empty(), "焦点还是同一个控件");
    // 焦点真的离开时照常报告。
    app.leave_page_field(doc);
    app.report_page_focus();
    assert_eq!(notices(&mut app).len(), 1);
    delete_for_test(&dir).unwrap();
}

/// 按钮换了图标时旧图标留在页面里，等新图标的位图画好再从它过渡到新图标，过渡结束后清除；
/// 图标没换、按钮是新出现的、按钮已经不在或者关掉了动画时不留。
#[test]
fn icon_changes_swap_from_the_previous_glyph() {
    let (mut app, dir) = page_app("plugin-icon-swap");
    let doc = app.editor.active().unwrap().id;
    let button = |icon: &str, tone: Option<&str>| {
        let mut fields = vec![
            ("id", text("copy")),
            ("text", text("复制")),
            ("icon", text(icon)),
            ("compact", Json::Bool(true)),
            ("subtle", Json::Bool(true)),
        ];
        if let Some(tone) = tone {
            fields.push(("tone", text(tone)));
        }
        node("button", &fields)
    };
    let swap = |app: &App| {
        app.plugin_page(doc)
            .unwrap()
            .view
            .swaps
            .get("copy")
            .cloned()
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let settle = |app: &mut App, done: &dyn Fn(&App) -> bool, what: &str| {
        while !done(app) {
            assert!(std::time::Instant::now() < deadline, "{what}");
            paint(app);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    render_nodes(&mut app, vec![button("winc:copy", None)]);
    assert!(swap(&app).is_none(), "按钮头一次出现，没有旧图标");
    update_node(&mut app, "copy", button("winc:copy", None));
    assert!(swap(&app).is_none(), "图标没换");
    update_node(&mut app, "copy", button("winc:check", Some("success")));
    let waiting = swap(&app).expect("换成对勾时旧图标留在页面里");
    assert!(waiting.clock.is_none(), "新图标的位图画好之前不开始过渡");
    assert!(waiting.tone.is_none());
    settle(&mut app, &|app| swap(app).is_none(), "过渡结束后清除记录");
    // 关掉了动画：直接换成新图标。
    app.config.ui_animations = Some(false);
    update_node(&mut app, "copy", button("winc:copy", None));
    assert!(swap(&app).is_none(), "不播放动画时没有过渡");
    // 按钮已经不在：记录随之清除。
    app.config.ui_animations = None;
    update_node(&mut app, "copy", button("winc:check", Some("success")));
    assert!(swap(&app).is_some());
    update_node(&mut app, "copy", node("text", &[("text", text("gone"))]));
    assert!(swap(&app).is_none());
    delete_for_test(&dir).unwrap();
}

/// 插件收到的第 `needle` 条消息的序号。
fn sent_at(sent: &[String], needle: &str) -> usize {
    sent.iter()
        .position(|m| m.contains(needle))
        .unwrap_or_else(|| panic!("{needle}: {sent:?}"))
}

/// 只显示图标的轻量按钮，`id` 是点击时发回的标识。
fn icon_button(id: &str) -> Json {
    node(
        "button",
        &[
            ("id", text(id)),
            ("text", text("x")),
            ("icon", text("winc:copy")),
            ("subtle", Json::Bool(true)),
            ("compact", Json::Bool(true)),
        ],
    )
}

/// 横排的工具栏容器，子节点之间相距 4 像素。
fn toolbar_row(children: Vec<Json>) -> Vec<Json> {
    vec![node(
        "box",
        &[
            ("direction", text("row")),
            ("style", text("toolbar")),
            ("gap", Json::Number(4.)),
            ("children", Json::Array(children)),
        ],
    )]
}

/// 横排放不下时，声明了 `shrink` 的按钮缩短自己，文字以省略号结束，同排的图标留在这一排；
/// 没有声明的按钮保持自然宽度，后面的图标被挤到下一排。缩到 64 像素后不再让。
#[test]
fn shrinking_button_keeps_its_row_on_one_line() {
    let (mut app, dir) = page_app("plugin-shrink-button");
    // 页面宽 310：名称的自然宽度加上两个图标放不下。
    app.frame.renderer = Some(offscreen(&app, (620., 600.), 1.));
    let title = |shrink: bool| {
        let mut fields = vec![
            ("id", text("title")),
            (
                "text",
                text("一个很长很长的名称，一行根本放不下，要缩短才留得下"),
            ),
            ("subtle", Json::Bool(true)),
        ];
        if shrink {
            fields.push(("shrink", Json::Bool(true)));
        }
        node("button", &fields)
    };
    let page = |shrink: bool, icons: usize| {
        let mut children = vec![
            node("text", &[("text", text("Claude Code   ·"))]),
            title(shrink),
        ];
        children.extend((0..icons).map(|i| icon_button(&format!("icon-{i}"))));
        toolbar_row(children)
    };
    let centre = |app: &App, id: &str| {
        let rect = agent_hit(app, id).unwrap();
        rect.y + rect.h / 2.
    };
    // 不声明的按钮保持自然宽度：占满一排，智能体名和两个图标各自被挤到别的排。
    render_nodes(&mut app, page(false, 2));
    paint(&mut app);
    let (plain, first) = (
        agent_hit(&app, "title").unwrap(),
        agent_hit(&app, "icon-0").unwrap(),
    );
    assert!(plain.w >= 280.0, "{}", plain.w);
    assert!(first.y >= plain.bottom(), "图标在名称的下面");
    let full = plain.w;
    // 声明了 `shrink`：名称缩短，四个节点都在同一排。
    render_nodes(&mut app, page(true, 2));
    paint(&mut app);
    let [title, first, last] = ["title", "icon-0", "icon-1"].map(|id| centre(&app, id));
    assert!(
        title == first && first == last,
        "名称让出宽度，图标留在这一排"
    );
    let (short, first, last) = (
        agent_hit(&app, "title").unwrap(),
        agent_hit(&app, "icon-0").unwrap(),
        agent_hit(&app, "icon-1").unwrap(),
    );
    assert!(short.w < full - 100., "名称缩短了：{}", short.w);
    assert_eq!((first.x, last.x), (short.right() + 4., first.right() + 4.));
    // 图标自己就放不下时名称让到 64 像素为止，多出的图标照常换行。
    render_nodes(&mut app, page(true, 10));
    paint(&mut app);
    let short = agent_hit(&app, "title").unwrap();
    assert_eq!(short.w, 64.0);
    assert!(agent_hit(&app, "icon-9").unwrap().y >= short.bottom());
    delete_for_test(&dir).unwrap();
}

/// 宽度随文字的输入框的预期宽度：文字、两侧留白 20 和余量 24，至少 120。
fn field_fit(app: &App, value: &str) -> f32 {
    let font = cpui_render::Font::ui(app.fonts.ui);
    (app.fonts().measure(font, value) + 44.0).max(120.0).ceil()
}

/// 带 `autoWidth` 的输入框宽度随节点给出的文字，横排和纵排里都一样，最窄 120 像素；横排放不下
/// 时让出宽度，同排的图标不换行；输入时不随文字变宽变窄。没有声明时横排里是 200 像素，纵排里
/// 占满一列。
#[test]
fn auto_width_input_follows_its_text_and_yields() {
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = page_app("plugin-auto-width");
    let doc = app.editor.active().unwrap().id;
    let field = |id: &str, auto: bool, value: &str| {
        let mut fields = vec![("id", text(id)), ("value", text(value))];
        if auto {
            fields.push(("autoWidth", Json::Bool(true)));
        }
        node("input", &fields)
    };
    let long = "修复登录后偶尔回到登录页的问题，并补上回归测试";
    // 宽裕的横排：宽度是文字需要的。
    app.frame.renderer = Some(offscreen(&app, (900. + 310., 600.), 1.));
    for (id, auto, value, expected) in [
        ("a", true, "hello", field_fit(&app, "hello")),
        ("b", true, "", 120.0),
        ("c", false, "hello", 200.0),
    ] {
        render_nodes(
            &mut app,
            toolbar_row(vec![
                node("text", &[("text", text("Name"))]),
                field(id, auto, value),
                icon_button("after"),
            ]),
        );
        paint(&mut app);
        assert_eq!(agent_hit(&app, id).unwrap().w, expected, "{id}");
    }
    // 输入时宽度不变。
    render_nodes(
        &mut app,
        toolbar_row(vec![field("d", true, "hello"), icon_button("after")]),
    );
    paint(&mut app);
    let before = agent_hit(&app, "d").unwrap().w;
    app.focus_page_field(doc, "d".into());
    for text in [String::new(), long.to_owned()] {
        app.focused_page_field().unwrap().field.set_text(&text);
        app.page_field_edited();
        paint(&mut app);
        assert_eq!(agent_hit(&app, "d").unwrap().w, before);
    }
    app.leave_page_field(doc);
    // 纵排里也只占文字需要的宽度，没有声明时占满一列。
    let (auto, plain) = (field("e", true, "hello"), field("e", false, "hello"));
    render_nodes(&mut app, vec![auto]);
    paint(&mut app);
    assert_eq!(agent_hit(&app, "e").unwrap().w, field_fit(&app, "hello"));
    render_nodes(&mut app, vec![plain]);
    paint(&mut app);
    assert!(agent_hit(&app, "e").unwrap().w > 300.0);
    // 页面宽 310 的横排：长文字的输入框让出宽度，图标留在这一排。
    app.frame.renderer = Some(offscreen(&app, (310. + 310., 600.), 1.));
    render_nodes(
        &mut app,
        toolbar_row(vec![
            node("text", &[("text", text("Claude Code   ·"))]),
            field("f", true, long),
            icon_button("after"),
        ]),
    );
    paint(&mut app);
    let (field, after) = (
        agent_hit(&app, "f").unwrap(),
        agent_hit(&app, "after").unwrap(),
    );
    assert_eq!(after.x, field.right() + 4.);
    assert_eq!(after.y + after.h / 2., field.y + field.h / 2.);
    assert!(
        field.w < field_fit(&app, long) && field.w >= 64.0,
        "{}",
        field.w
    );
    assert!(agent_hit(&app, "after").unwrap().right() <= app.page_area(doc).right());
    // 回车提交的是自己的标识和文字。
    app.focus_page_field(doc, "f".into());
    app.focused_page_field().unwrap().field.set_text("改名");
    app.code_fake_sent("acme.a");
    app.page_field_key(&Key::Named(NamedKey::Enter), false);
    let sent = app.code_fake_sent("acme.a");
    assert!(
        sent.iter()
            .any(|m| m.contains("winc/submit") && m.contains("\"f\"") && m.contains("改名")),
        "{sent:?}"
    );
    delete_for_test(&dir).unwrap();
}

/// 可选的跨进程页面验收：标题在名称后面带归档和删除图标，点名称改名。数据来自 `winc-agent`
/// 的 `title_states_for_wide_and_narrow_windows`。
#[test]
#[ignore = "requires WINC_AGENT_FIXTURES from winc-agent"]
fn agent_title_fixtures() {
    use winit::keyboard::{Key, NamedKey};
    let dir = std::path::PathBuf::from(std::env::var_os("WINC_AGENT_FIXTURES").unwrap());
    let (mut app, root) = page_app("agent-title");
    let load = |name: &str| {
        Json::parse(&std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap()).unwrap()
    };
    let part = |page: &Json, id: &str| {
        page.as_array()
            .unwrap()
            .iter()
            .find(|n| n.get("id").and_then(Json::as_str) == Some(id))
            .cloned()
            .unwrap_or_else(|| panic!("缺少 {id}"))
    };
    let title = "修复登录后偶尔回到登录页的问题，并补上回归测试";
    let typing = |app: &mut App| app.focused_page_field().map(|field| field.id.clone());
    let hit = |app: &App, id: &str| agent_hit(app, id).unwrap_or_else(|| panic!("{id}"));
    // 鼠标点击：按下松开之后界面照例核对一次焦点所在的控件。
    let click = |app: &mut App, id: &str| {
        app.click_page_button(
            app.hits
                .plugin_page
                .iter()
                .position(|(_, hit)| hit.id.as_ref() == id)
                .unwrap_or_else(|| panic!("没有可点的 {id}")),
        );
        app.report_page_focus();
    };
    // 名称、归档和删除图标在四档宽度下都在同一行，名称再长也只缩短自己。
    for width in [310, 390, 480, 940] {
        let name = format!("title-{width}");
        agent_fixture(&mut app, &dir, &name, width, "archive");
        let (name_field, archive, delete) = (
            hit(&app, "rename"),
            hit(&app, "archive"),
            hit(&app, "delete"),
        );
        assert_eq!(
            (archive.w, archive.h, delete.w, delete.h),
            (28.0, 28.0, 28.0, 28.0),
            "{name}: 图标按钮只画图标"
        );
        assert_eq!(
            (archive.y + archive.h / 2., delete.y + delete.h / 2.),
            (
                name_field.y + name_field.h / 2.,
                name_field.y + name_field.h / 2.
            ),
            "{name}: 同一行"
        );
        assert_eq!(
            (archive.x, delete.x),
            (name_field.right() + 4., archive.right() + 4.),
            "{name}: 图标紧跟名称"
        );
        let doc = app.editor.active().unwrap().id;
        assert!(delete.right() <= app.page_area(doc).right(), "{name}");
    }
    // 悬停提示：名称是“重命名”，图标各自说明作用；归档后同一个图标是“恢复任务”。
    let tip = |app: &mut App, id: &str| {
        let rect = hit(app, id);
        app.on_mouse_move(rect.x + rect.w / 2., rect.y + rect.h / 2.);
        paint(app);
        app.page_tip().map(|(_, tip)| tip.to_string())
    };
    agent_fixture(&mut app, &dir, "title-940", 940, "archive");
    assert_eq!(tip(&mut app, "rename").as_deref(), Some("重命名"));
    assert_eq!(tip(&mut app, "archive").as_deref(), Some("归档"));
    assert_eq!(tip(&mut app, "delete").as_deref(), Some("删除"));
    agent_fixture(&mut app, &dir, "archived-940", 940, "archive");
    assert_eq!(tip(&mut app, "archive").as_deref(), Some("恢复任务"));
    // 改名：输入框的宽度跟着名称走，图标留在右边。
    for width in [310, 940] {
        let name = format!("rename-{width}");
        agent_fixture(&mut app, &dir, &name, width, "archive");
        let (field, archive, delete) = (
            hit(&app, "rename"),
            hit(&app, "archive"),
            hit(&app, "delete"),
        );
        assert!(field.h >= 28.0, "{name}: 输入框不比图标矮");
        assert_eq!(archive.x, field.right() + 4., "{name}");
        assert_eq!(delete.x, archive.right() + 4., "{name}");
        assert_eq!(
            archive.y + archive.h / 2.,
            field.y + field.h / 2.,
            "{name}: 同一行"
        );
        let doc = app.editor.active().unwrap().id;
        assert!(delete.right() <= app.page_area(doc).right(), "{name}");
        assert_eq!(
            page_field_text(&app, doc, "rename").as_deref(),
            Some(title),
            "{name}: 输入框里是当前名称"
        );
        if width == 940 {
            assert_eq!(field.w, field_fit(&app, title), "{name}: 宽度随名称");
        } else {
            assert!(field.w < field_fit(&app, title), "{name}: 放不下时让出宽度");
        }
    }
    // 确认删除：标题那一行不变，下面是一条上下各留 4 像素的细提示条（窄窗口里说明折行，条
    // 跟着变高），删除图标画在条里说明的开头，「取消」「删除」靠右，离条的右沿留 10 像素。
    for width in [310, 940] {
        let name = format!("delete-{width}");
        agent_fixture(&mut app, &dir, &name, width, "delete-confirm");
        let (row, cancel, confirm) = (
            hit(&app, "rename"),
            hit(&app, "delete-cancel"),
            hit(&app, "delete-confirm"),
        );
        assert!(cancel.y >= row.bottom(), "{name}: 确认条在标题下面");
        assert_eq!(
            cancel.y + cancel.h / 2.,
            confirm.y + confirm.h / 2.,
            "{name}"
        );
        assert!(confirm.x >= cancel.right(), "{name}: 删除在取消右边");
        let StripInk {
            height,
            ink,
            edges: (left, right),
        } = strip_ink(&mut app, cancel, confirm);
        if width == 940 {
            assert_eq!(height, 36, "{name}: 确认条上下各留 4 像素");
        } else {
            assert!(height > 36, "{name}: 说明折成两行，条跟着变高");
        }
        let (icon, _) = ink.unwrap_or_else(|| panic!("{name}: 说明左边没有画出删除图标"));
        // 说明在条里缩进 10 像素，图标画在说明的开头；量的是墨迹，有 1 到 2 像素的出入。
        assert!(
            (icon - left - 12.5).abs() <= 2.5,
            "{name}: 删除图标画在确认条里说明的开头，实为 {}",
            icon - left
        );
        assert_eq!(
            confirm.right() + 10.,
            right,
            "{name}: 删除按钮贴着确认条右缘"
        );
    }
    // 新任务的名称那一行在输入区下面，右边是名称和两个图标；确认条和输入区一样宽。
    agent_fixture(&mut app, &dir, "welcome-940", 940, "archive");
    let (send, place, name, archive, delete) = (
        hit(&app, "send"),
        hit(&app, "place"),
        hit(&app, "rename"),
        hit(&app, "archive"),
        hit(&app, "delete"),
    );
    assert!(send.bottom() <= place.y, "输入区下面才是名称那一行");
    // 左边是工作目录和分支，右边是名称和两个图标。
    assert!(place.right() < name.x, "{} {}", place.right(), name.x);
    assert_eq!(name.y + name.h / 2., archive.y + archive.h / 2.);
    assert_eq!(delete.x, archive.right() + 4.);
    assert!((place.y + place.h / 2. - name.y - name.h / 2.).abs() <= 1.5);
    agent_fixture(&mut app, &dir, "welcome-delete-940", 940, "delete-confirm");
    let (send, draft, cancel, confirm) = (
        hit(&app, "send"),
        hit(&app, "prompt"),
        hit(&app, "delete-cancel"),
        hit(&app, "delete-confirm"),
    );
    assert!(cancel.y >= send.bottom(), "确认条在输入区下面");
    let StripInk {
        edges: (left, right),
        ..
    } = strip_ink(&mut app, cancel, confirm);
    // 输入区的文字和最右边的按钮离输入区边缘各 10 像素，确认条里的按钮也是。
    assert_eq!((left, confirm.right()), (draft.x - 10., send.right()));
    assert_eq!(
        right - left,
        send.right() + 10. - left,
        "确认条和输入区一样宽"
    );
    // 用辅助程序画出的标题走一遍改名。点名称、回车、Esc 和点到别处都是页面上的一次操作。
    // 插件发来新的标题时，界面先装上新内容并照例核对一次焦点，到重绘时才把焦点交给新来的
    // 输入框，和真实窗口里每一帧的次序一样。
    let arrive = |app: &mut App, header: &Json| {
        update_node(app, "header", header.clone());
        app.report_page_focus();
        paint(app);
    };
    let notices = |app: &mut App| -> Vec<String> {
        app.code_fake_sent("acme.a")
            .into_iter()
            .filter(|m| m.contains("winc/focused"))
            .collect()
    };
    let (idle, editing) = (
        part(&load("title-940"), "header"),
        part(&load("rename-940"), "header"),
    );
    agent_fixture(&mut app, &dir, "title-940", 940, "delete");
    let doc = app.editor.active().unwrap().id;
    app.on_mouse_move(0.0, 0.0);
    app.page_interaction(Some(doc));
    click(&mut app, "rename");
    let sent = app.code_fake_sent("acme.a");
    assert!(
        sent.iter()
            .any(|m| m.contains("winc/click") && m.contains("rename")),
        "{sent:?}"
    );
    // 名称换成输入框：接管键盘焦点，光标在末尾。换的过程中不报焦点离开，否则插件会以为
    // 用户已经离开了输入框。
    arrive(&mut app, &editing);
    assert!(notices(&mut app).is_empty(), "焦点交接期间不报离开");
    assert_eq!(page_field_text(&app, doc, "rename").as_deref(), Some(title));
    {
        let input = app.focused_page_field().expect("名称输入框取得焦点");
        assert_eq!(input.id, "rename");
        assert_eq!(input.field.caret(), title.len());
    }
    shoot_if_asked(&mut app, "title-focused-940");
    // 回车提交自己的标识和文字。
    app.focused_page_field().unwrap().field.set_text("新的名称");
    app.code_fake_sent("acme.a");
    app.page_field_key(&Key::Named(NamedKey::Enter), false);
    let sent = app.code_fake_sent("acme.a");
    assert!(
        sent.iter()
            .any(|m| m.contains("winc/submit") && m.contains("rename") && m.contains("新的名称")),
        "{sent:?}"
    );
    app.page_interaction(Some(doc));
    arrive(&mut app, &idle);
    assert_eq!(page_field_text(&app, doc, "rename"), None);
    // Esc 交给插件，焦点还在输入框里。
    app.page_interaction(Some(doc));
    arrive(&mut app, &editing);
    app.code_fake_sent("acme.a");
    app.page_field_key(&Key::Named(NamedKey::Escape), false);
    let sent = app.code_fake_sent("acme.a");
    assert!(
        sent.iter()
            .any(|m| m.contains("winc/key") && m.contains("escape")),
        "{sent:?}"
    );
    assert_eq!(typing(&mut app).as_deref(), Some("rename"));
    // 插件放弃改名，输入框离开，焦点随之离开页面。
    app.page_interaction(Some(doc));
    arrive(&mut app, &idle);
    assert_eq!(typing(&mut app), None);
    // 再点名称进入改名。点到输入框以外的按钮：先送出输入框里的文字，然后是点击和焦点通知。
    app.page_interaction(Some(doc));
    arrive(&mut app, &editing);
    assert_eq!(typing(&mut app).as_deref(), Some("rename"));
    app.focused_page_field()
        .unwrap()
        .field
        .set_text("改名到一半");
    app.page_field_edited();
    app.code_fake_sent("acme.a");
    click(&mut app, "archive");
    let sent = app.code_fake_sent("acme.a");
    let at = |needle: &str| sent_at(&sent, needle);
    assert!(at("winc/input") < at("winc/click") && at("winc/click") < at("winc/focused"));
    assert!(sent[at("winc/input")].contains("改名到一半"));
    assert!(sent[at("winc/focused")].contains("archive"));
    // 键盘离开了输入框（例如点了页面上的空白处）：同样先送出文字，再报焦点离开。
    app.page_interaction(Some(doc));
    arrive(&mut app, &idle);
    app.page_interaction(Some(doc));
    arrive(&mut app, &editing);
    assert_eq!(typing(&mut app).as_deref(), Some("rename"));
    app.focused_page_field().unwrap().field.set_text("切走之前");
    app.page_field_edited();
    app.code_fake_sent("acme.a");
    app.set_focus(Focus::Editor);
    app.report_page_focus();
    let sent = app.code_fake_sent("acme.a");
    let at = |needle: &str| sent_at(&sent, needle);
    assert!(at("winc/input") < at("winc/focused"), "{sent:?}");
    assert!(sent[at("winc/input")].contains("切走之前"));
    assert!(sent[at("winc/focused")].contains("null"));
    // 再换成空闲的标题：输入框离开后不再有焦点。
    app.page_interaction(Some(doc));
    arrive(&mut app, &idle);
    assert_eq!(page_field_text(&app, doc, "rename"), None);
    // 深色配色下同样的几个状态：位置关系不变，图标照样画出来。
    app.apply_theme(winc_config::ThemeChoice::Dark);
    for (name, width, action) in [
        ("title-940", 940, "archive"),
        ("title-310", 310, "archive"),
        ("rename-940", 940, "archive"),
        ("archived-940", 940, "archive"),
        ("delete-940", 940, "delete-confirm"),
        ("delete-310", 310, "delete-confirm"),
        ("welcome-940", 940, "archive"),
        ("welcome-delete-940", 940, "delete-confirm"),
    ] {
        agent_page(&mut app, &dir, name, width, action, &format!("{name}-dark"));
        let (title, archive, delete) = (
            hit(&app, "rename"),
            hit(&app, "archive"),
            hit(&app, "delete"),
        );
        assert_eq!(archive.x, title.right() + 4., "{name}-dark");
        assert_eq!(delete.x, archive.right() + 4., "{name}-dark");
        assert_eq!(
            archive.y + archive.h / 2.,
            title.y + title.h / 2.,
            "{name}-dark"
        );
    }
    delete_for_test(&root).unwrap();
}

/// 由 winc-agent 的 `path_popup` 测试导出实际对话页，核对候选层和键盘焦点。
#[test]
#[ignore = "requires WINC_AGENT_FIXTURES from winc-agent"]
fn agent_path_popup() {
    use winit::keyboard::{Key, NamedKey};
    let dir = std::path::PathBuf::from(std::env::var_os("WINC_AGENT_FIXTURES").unwrap());
    let (mut app, root) = page_app("agent-path-popup");
    let doc = app.editor.active().unwrap().id;
    for (width, name, action) in [
        (310, "paths", "stop"),
        (940, "paths", "stop"),
        (940, "new-paths", "archive"),
    ] {
        agent_page(
            &mut app,
            &dir,
            name,
            width,
            action,
            &format!("{name}-{width}"),
        );
        let prompt = agent_hit(&app, "prompt").unwrap();
        let (popup, _) = app.hits.page_popovers.last().unwrap();
        assert!((prompt.y - popup.bottom()).abs() <= 12.);
        assert!(popup.contains(prompt.x + 8., agent_hit(&app, "mention-3").unwrap().y));
        assert!(agent_hit(&app, "browse-3").is_some());
        app.focus_page_field(doc, "prompt".into());
        app.code_fake_sent("acme.a");
        assert!(app.page_field_key(&Key::Named(NamedKey::ArrowDown), false));
        assert!(
            sent_messages(&mut app)
                .iter()
                .any(|msg| msg.get("method") == Some(&text("winc/key")))
        );
        app.code_message(
            "acme.a",
            r#"{"id":21,"method":"winc/reveal","params":{"page":"main","id":"mention-10"}}"#,
        );
        paint(&mut app);
        shoot_if_asked(&mut app, &format!("{name}-scroll-{width}"));
        let file = agent_hit(&app, "mention-10").unwrap_or_else(|| panic!("{name}-{width}"));
        app.on_mouse_move(file.x + 35., file.y + file.h / 2.);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        assert!(
            sent_messages(&mut app)
                .iter()
                .any(|msg| msg.get("method") == Some(&text("winc/click"))
                    && msg.get("params").and_then(|p| p.get("id")) == Some(&text("mention-10")))
        );
        app.code_message(
            "acme.a",
            r#"{"id":22,"method":"winc/focus","params":{"page":"main","id":"prompt","at":"keep"}}"#,
        );
        paint(&mut app);
        assert_eq!(
            app.plugin_page(doc).unwrap().focus.as_deref(),
            Some("prompt")
        );
    }
    delete_for_test(&root).unwrap();
}

/// 使用 `inline_paths` 导出的草稿，验证行内标签的定位、移除和撤销。
#[test]
#[ignore = "requires WINC_AGENT_FIXTURES from winc-agent"]
fn agent_inline_paths() {
    let dir = std::path::PathBuf::from(std::env::var_os("WINC_AGENT_FIXTURES").unwrap());
    for width in [940, 310] {
        let (mut app, root) = page_app("agent-inline-paths");
        let doc = app.editor.active().unwrap().id;
        agent_page(
            &mut app,
            &dir,
            "inline",
            width,
            "send",
            &format!("inline-{width}"),
        );
        app.focus_page_field(doc, "prompt".into());
        paint(&mut app);
        let field = &mut app.focused_page_field().unwrap().field;
        let original = field.text().to_owned();
        let geometry = field.view.cached.upgrade().unwrap();
        let (close, range) = geometry.chip_buttons[0].clone();
        assert!(close.w > 0. && close.h > 0.);
        assert!(
            !geometry
                .stops
                .iter()
                .any(|(at, _)| *at > range.start && *at < range.end)
        );
        field.set_caret(range.end, false);
        field.move_caret(crate::field::Unit::Char, false, false);
        assert_eq!(field.caret(), range.start);
        app.on_mouse_move(close.x + close.w / 2., close.y + close.h / 2.);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        let field = &mut app.focused_page_field().unwrap().field;
        assert_eq!(field.text(), "引用测试  继续");
        assert!(field.undo());
        assert_eq!(field.text(), original);
        field.set_caret(range.end, false);
        assert!(field.delete(crate::field::Unit::Char, false));
        assert_eq!(field.text(), "引用测试  继续");
        delete_for_test(&root).unwrap();
    }
}

/// 指令高亮随会话更新，留白计入光标位置，后面的路径仍保留自己的删除按钮。
#[test]
fn command_chip_keeps_text_editable_and_path_separate() {
    let (mut app, dir) = page_app("plugin-command-chip");
    let doc = app.editor.active().unwrap().id;
    let draft = r#"/plan @"crates/" 继续"#;
    let prompt = |command: &str| {
        node(
            "input",
            &[
                ("id", text("prompt")),
                ("multiline", Json::Bool(true)),
                ("pathChips", Json::Bool(true)),
                ("commandChip", text(command)),
                ("value", text(draft)),
            ],
        )
    };
    render_nodes(&mut app, vec![prompt("")]);
    app.focus_page_field(doc, "prompt".into());
    paint(&mut app);
    let geometry = |app: &mut App| {
        app.focused_page_field()
            .unwrap()
            .field
            .view
            .cached
            .upgrade()
            .unwrap()
    };
    let plain = geometry(&mut app);
    update_node(&mut app, "prompt", prompt("/plan"));
    shoot_if_asked(&mut app, "command-chip");
    let styled = geometry(&mut app);
    let end = "/plan".len();
    assert!(styled.x_of(end) > plain.x_of(end));
    assert_eq!(styled.chip_buttons.len(), 1);
    assert_eq!(&draft[styled.chip_buttons[0].1.clone()], r#"@"crates/""#);
    let field = &mut app.focused_page_field().unwrap().field;
    field.set_caret(end, false);
    field.move_caret(crate::field::Unit::Char, false, false);
    assert_eq!(field.caret(), end - 1);
    assert_eq!(field.text(), draft);
    update_node(&mut app, "prompt", prompt("/pla"));
    paint(&mut app);
    assert_eq!(geometry(&mut app).x_of(end), plain.x_of(end));
    delete_for_test(&dir).unwrap();
}

#[test]
#[ignore = "requires WINC_AGENT_FIXTURES from winc-agent"]
fn agent_inline_command() {
    let dir = std::path::PathBuf::from(std::env::var_os("WINC_AGENT_FIXTURES").unwrap());
    for width in [940, 310] {
        let (mut app, root) = page_app("agent-inline-command");
        agent_scaled(
            &mut app,
            &dir,
            "command-inline",
            width,
            "send",
            &format!("command-inline-{width}"),
            2.,
        );
        let doc = app.editor.active().unwrap().id;
        app.focus_page_field(doc, "prompt".into());
        paint(&mut app);
        let field = &app.focused_page_field().unwrap().field;
        let geometry = field.view.cached.upgrade().unwrap();
        let (close, span) = geometry.chip_buttons[0].clone();
        assert_eq!(&field.text()[span], r#"@"crates/""#);
        app.on_mouse_move(close.x + close.w / 2., close.y + close.h / 2.);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        assert_eq!(
            page_field_text(&app, doc, "prompt").as_deref(),
            Some("/review  继续")
        );
        delete_for_test(&root).unwrap();
    }
}

/// 由 `slash_commands` 导出的 ACP 指令在弹窗中选择，回车只触发补全。
#[test]
#[ignore = "requires WINC_AGENT_FIXTURES from winc-agent"]
fn agent_command_popup() {
    use winit::keyboard::{Key, NamedKey};
    let dir = std::path::PathBuf::from(std::env::var_os("WINC_AGENT_FIXTURES").unwrap());
    let (mut app, root) = page_app("agent-command-popup");
    let doc = app.editor.active().unwrap().id;
    agent_fixture(&mut app, &dir, "commands", 940, "send");
    let cmd = agent_hit(&app, "command-1").unwrap();
    let (popup, _) = app.hits.page_popovers.last().unwrap();
    assert!(popup.contains(cmd.x, cmd.y));
    app.focus_page_field(doc, "prompt".into());
    app.code_fake_sent("acme.a");
    assert!(app.page_field_key(&Key::Named(NamedKey::Enter), false));
    let messages = sent_messages(&mut app);
    assert!(
        messages
            .iter()
            .any(|m| m.get("method") == Some(&text("winc/key")))
    );
    assert!(
        !messages
            .iter()
            .any(|m| m.get("method") == Some(&text("winc/submit")))
    );
    delete_for_test(&root).unwrap();
}
