//! 交互请求通过真实管道的应用测试。

use winc_editor::Command;
use winc_syntax::{Token, TokenKind};
use winit::keyboard::NamedKey;

use super::*;
use crate::app::editor::definition::PlacesKind;
use crate::app::preview::markdown::suggest::Hit;

/// 等到语言服务器完成初始化和文档登记。
pub(super) fn ready(name: &str) -> (App, PathBuf, PathBuf) {
    let (app, dir, key, trace) = server_app(name, false);
    (attach(app, key), dir, trace)
}

/// 启动服务器，等到文档登记后把光标放在 `main` 之后。
pub(super) fn attach(mut app: App, key: ServerKey) -> App {
    app.enable_lsp(key);
    wait_for(&mut app, |app| app.editor.active().unwrap().lsp_attached());
    app.jump_to(0, 7, 0);
    paint(&mut app);
    app
}

/// 返回解析补全候选时在后台等待 0.5 秒再应答、不阻塞其他请求的服务器脚本。
///
/// 后台的应答可能与主循环的应答同时写出，各条消息加锁整条写出，消息头与正文不会交错。
pub(super) fn slow_resolve() -> String {
    let send = r#"send() {
    printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}"#;
    let locked = r#"send() {
    until mkdir "$trace.lock" 2>/dev/null; do sleep 0.01; done
    printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
    rmdir "$trace.lock"
}"#;
    assert!(SERVER.contains(send), "服务器脚本的 send 已改动");
    let reply = r#""// imported\n"}]}'"#;
    SERVER
        .replace(send, locked)
        .replace(
            "\"completionItem/resolve\"'*)\n            reply",
            "\"completionItem/resolve\"'*)\n            sleep 0.5 && reply",
        )
        .replace(reply, &format!("{reply} &"))
}

/// 推进一次停留计时和相邻的防抖请求。
pub(super) fn idle(app: &mut App) {
    let now = Instant::now();
    app.lsp_feature_tick(now);
    app.lsp_feature_tick(now + Duration::from_secs(1));
}

/// 服务器没有定义位置时，沿用文档内的文本定义查找。
#[test]
fn lsp_navigation_falls_back_when_empty() {
    let (mut app, dir, _) = ready("lsp-empty-nav");
    app.jump_to(1, 4, 0);
    app.run(Command::Insert("main(); ".into()));
    app.jump_to(1, 5, 0);
    app.go_to_definition();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().selection.from() == 3
    });
    finish_server_fixture(app, dir);
}

/// 服务器给出跨行的目标范围（整个文件）时，跳转后只放光标，不选中。
#[test]
fn lsp_definition_of_a_whole_file_places_the_caret() {
    let (mut app, dir, _) = ready("lsp-whole-nav");
    app.jump_to(1, 4, 0);
    app.go_to_definition();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().selection.head == 0
    });
    assert!(app.editor.active().unwrap().selection.is_empty());
    finish_server_fixture(app, dir);
}

/// 光标原本就在定义上时转到定义改为列出用法：当前文件的排在前面，未打开的文件读出那一行作预览。
#[test]
fn lsp_definition_at_the_caret_lists_usages() {
    let (mut app, dir, trace) = ready("lsp-self-nav");
    app.go_to_definition();
    wait_for(&mut app, |app| app.overlays.picker.places.is_some());
    assert!(
        methods(&trace)
            .iter()
            .any(|m| m == "textDocument/references")
    );
    let places = app.overlays.picker.places.as_ref().unwrap();
    assert_eq!(places.kind, PlacesKind::Usages);
    let rows: Vec<_> = (places.items.iter())
        .map(|p| {
            (
                p.relative.as_str(),
                p.line,
                p.preview.as_str(),
                (p.marks.iter())
                    .map(|m| (m.start, m.end))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let line = "println!(\"hello\");";
    assert_eq!(
        rows,
        [
            ("short.rs", 1, line, vec![(0, 7)]),
            ("a.txt", 1, line, vec![(0, 7)]),
        ]
    );
    finish_server_fixture(app, dir);
}

/// 转到实现：单个结果直接跳转，多个结果弹出 Implementations 列表，0 个结果提示未找到且不回退文本查找。
#[test]
fn lsp_go_to_implementation_jumps_lists_or_hints() {
    // 1 个结果：直接跳转到第 2 行第 4 列。
    let (mut app, dir, trace) = ready("lsp-impl-one");
    app.go_to_implementation();
    wait_for(&mut app, |app| {
        let doc = app.editor.active().unwrap();
        doc.text().pos_to_line_col(doc.selection.from()) == (1, 4)
    });
    assert!(
        methods(&trace)
            .iter()
            .any(|m| m == "textDocument/implementation")
    );
    assert!(app.overlays.picker.places.is_none());
    finish_server_fixture(app, dir);

    // 多个结果：弹出 Places 列表，类型为 Implementations。
    let (mut app, dir, _) = ready("lsp-impl-many");
    app.go_to_implementation();
    wait_for(&mut app, |app| app.overlays.picker.places.is_some());
    let places = app.overlays.picker.places.as_ref().unwrap();
    assert_eq!(places.kind, PlacesKind::Implementations);
    assert_eq!(places.items.len(), 2);
    finish_server_fixture(app, dir);

    // 0 个结果：在名字上方给出未找到实现的提示，光标不动、不回退文本查找。
    let (mut app, dir, _) = ready("lsp-impl-empty");
    let before = app.editor.active().unwrap().selection;
    app.go_to_implementation();
    wait_for(&mut app, |app| app.jumps.name_hint.is_some());
    assert_eq!(app.editor.active().unwrap().selection, before);
    assert!(app.overlays.picker.places.is_none());
    finish_server_fixture(app, dir);
}

/// 转到上层声明：过滤自身同文件同行位置，剩余 0 个提示未找到，1 个直跳，多个弹 Declarations 列表。
#[test]
fn lsp_go_to_declaration_filters_self_and_jumps_or_lists() {
    // 仅返回自身同文件第 0 行：过滤后为空，光标不动并弹出提示。
    let (mut app, dir, trace) = ready("lsp-decl-self");
    let before = app.editor.active().unwrap().selection;
    app.go_to_declaration();
    wait_for(&mut app, |app| app.jumps.name_hint.is_some());
    assert!(
        methods(&trace)
            .iter()
            .any(|m| m == "textDocument/declaration")
    );
    assert_eq!(app.editor.active().unwrap().selection, before);
    assert!(app.overlays.picker.places.is_none());
    finish_server_fixture(app, dir);

    // 返回自身第 0 行 + 另一行第 1 行：过滤自身后剩 1 个，直接跳转到第 1 行第 4 列。
    let (mut app, dir, _) = ready("lsp-decl-other");
    app.go_to_declaration();
    wait_for(&mut app, |app| {
        let doc = app.editor.active().unwrap();
        doc.text().pos_to_line_col(doc.selection.from()) == (1, 4)
    });
    assert!(app.overlays.picker.places.is_none());
    finish_server_fixture(app, dir);

    // 返回多处不同位置：弹出 Declarations 列表。
    let (mut app, dir, _) = ready("lsp-decl-many");
    app.go_to_declaration();
    wait_for(&mut app, |app| app.overlays.picker.places.is_some());
    let places = app.overlays.picker.places.as_ref().unwrap();
    assert_eq!(places.kind, PlacesKind::Declarations);
    assert_eq!(places.items.len(), 2);
    finish_server_fixture(app, dir);
}

/// 行号栏双向导航箭头：绘制命中区、悬停切换为 GutterNav，点击 `↑` 直接跳转且不选行。
#[test]
fn lsp_gutter_nav_arrows_hit_test_and_click_navigate() {
    use crate::app::Hover;
    use crate::app::lsp::{GutterNavKind, LineNav};

    let (mut app, dir, _) = ready("lsp-gutter-nav");
    // 在无诊断的第 2 行注入向上箭头，目标指向第 1 行第 4 列。
    let doc = app.editor.active().unwrap();
    let (id, rev) = (doc.id, doc.revision);
    let uri = winc_lsp::file_uri(doc.path.as_deref().unwrap()).unwrap();
    app.set_test_gutter_nav(
        id,
        rev,
        2,
        LineNav {
            impl_pos: None,
            super_targets: Some((
                winc_lsp::PositionEncoding::Utf16,
                vec![winc_lsp::Location {
                    uri,
                    range: winc_lsp::Range {
                        start: winc_lsp::Position {
                            line: 1,
                            character: 4,
                        },
                        end: winc_lsp::Position {
                            line: 1,
                            character: 11,
                        },
                    },
                    selection: winc_lsp::Range {
                        start: winc_lsp::Position {
                            line: 1,
                            character: 4,
                        },
                        end: winc_lsp::Position {
                            line: 1,
                            character: 11,
                        },
                    },
                    origin: None,
                }],
            )),
        },
    );
    paint(&mut app);
    let &(rect, hit) = app
        .hits
        .gutter_nav
        .iter()
        .find(|(_, (line, kind))| *line == 2 && *kind == GutterNavKind::SuperDeclaration)
        .expect("第 2 行应绘制向上导航箭头命中区");
    assert_eq!(hit, (2, GutterNavKind::SuperDeclaration));
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    assert_eq!(
        app.hover_at(cx, cy),
        Hover::GutterNav(2, GutterNavKind::SuperDeclaration)
    );
    // 左键点击箭头直接跳到第 1 行第 4 列，不触发选行。
    click(&mut app, (cx, cy));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()), (1, 4));
    finish_server_fixture(app, dir);
}

/// 确认完整补全在继续输入时本地筛选，接受候选后一次撤销全部修改。
#[test]
fn lsp_completion_filters_locally_and_undoes_as_one_edit() {
    let (mut app, dir, trace) = ready("lsp-completion");
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    // 行中只有名称和靠右的简短类型，完整的签名留给说明卡片。
    let rows: Vec<(&str, &str, &str)> = (app.preview.markdown.suggest.hits.iter())
        .filter_map(|hit| match hit {
            Hit::LanguageServer(row) => Some((&*row.label, &*row.suffix, &*row.detail)),
            _ => None,
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("main_other", "", "Option<String>"),
            ("mainland", "", "Option<Port>")
        ]
    );
    app.run(Command::Insert("l".into()));
    idle(&mut app);
    assert_eq!(app.preview.markdown.suggest.hits.len(), 1);
    assert_eq!(
        methods(&trace)
            .iter()
            .filter(|method| *method == "textDocument/completion")
            .count(),
        1
    );
    paint(&mut app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    wait_for(&mut app, |app| {
        text(app).starts_with("// imported\nfn mainland(")
    });
    assert!(
        methods(&trace)
            .iter()
            .any(|method| method == "completionItem/resolve")
    );
    app.run(Command::Undo);
    assert!(text(&app).starts_with("fn mainl("));
    finish_server_fixture(app, dir);
}

/// 确认接受候选时立即插入，继续输入之后仍补充解析得到的附加修改。
#[test]
fn lsp_completion_inserts_before_the_resolve_response() {
    let (mut app, dir, _) = ready("lsp-completion-resolve");
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    app.run(Command::Insert("l".into()));
    idle(&mut app);
    paint(&mut app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    assert!(text(&app).starts_with("fn mainland("));
    // 解析的应答尚未处理时继续输入，附加修改需要映射过这次输入。
    app.run(Command::Insert("(".into()));
    idle(&mut app);
    wait_for(&mut app, |app| {
        text(app).starts_with("// imported\nfn mainland((")
    });
    finish_server_fixture(app, dir);
}

/// 确认第一次解析尚未应答时再接受一个候选，两次解析得到的附加修改都会应用。
#[test]
fn lsp_completion_applies_every_pending_resolve() {
    let (app, dir, key, _) = server_app("lsp-completion-resolves", false);
    winc_backend::testing::write_script(&key.program, &slow_resolve());
    let mut app = attach(app, key);
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    app.run(Command::Insert("l".into()));
    idle(&mut app);
    paint(&mut app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    app.jump_to(1, 4, 0);
    app.run(Command::Insert("main".into()));
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    paint(&mut app);
    // 第一项是 `main_other`，没有指定编辑范围，替换已输入的前缀。
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    assert!(text(&app).starts_with("fn mainland() {\n    main_otherprintln!"));
    wait_for(&mut app, |app| {
        text(app).starts_with("// imported\n// imported\nfn mainland() {\n    main_other")
    });
    finish_server_fixture(app, dir);
}

/// 确认候选与已输入的名称相同时，解析得到的附加修改单独撤销，不并入之前的输入。
#[test]
fn lsp_completion_resolve_after_an_unchanged_name_undoes_alone() {
    let (mut app, dir, _) = ready("lsp-completion-unchanged");
    app.run(Command::Insert("_other".into()));
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 1);
    paint(&mut app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    wait_for(&mut app, |app| {
        text(app).starts_with("// imported\nfn main_other(")
    });
    app.run(Command::Undo);
    assert!(text(&app).starts_with("fn main_other("));
    finish_server_fixture(app, dir);
}

/// 返回补全说明卡片当前的各行文字。
pub(super) fn doc_texts(app: &App) -> Vec<String> {
    app.lsp_completion_doc()
        .map(|(lines, _)| lines.iter().map(|line| line.text.clone()).collect())
        .unwrap_or_default()
}

/// 按一次方向键并推进选中项的计时，不越过获取说明前的停留时间。
pub(super) fn step(app: &mut App, key: NamedKey) {
    paint(app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(key)));
    app.lsp_feature_tick(Instant::now());
}

/// 返回服务器收到的 `method` 请求数。
pub(super) fn count(trace: &Path, method: &str) -> usize {
    methods(trace).iter().filter(|m| *m == method).count()
}

/// 候选 `mainland` 获取说明后卡片中的各行。
pub(super) const MAINLAND_DOC: [&str; 4] = [
    "fn mainland(route: &Route) -> Option<Port>",
    "",
    "Finds the mainland port on route.",
    "Returns None when the route stays offshore.",
];

/// 确认选中项停留之后才获取说明，签名作为代码行、文档作为正文显示在列表旁，不遮挡光标所在行；
/// 获取过的候选不再请求；列表的一行在右侧显示类型；卡片随列表关闭。
#[test]
fn lsp_completion_doc_card_resolves_the_selected_item_after_a_pause() {
    let (mut app, dir, trace) = ready("lsp-completion-doc");
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    app.lsp_feature_tick(Instant::now());
    // 第一项 `main_other` 没有签名和文档，停留时间未到时不显示卡片，也不请求。
    assert!(app.lsp_completion_doc().is_none());
    step(&mut app, NamedKey::ArrowDown);
    assert_eq!(count(&trace, "completionItem/resolve"), 0);
    idle(&mut app);
    wait_for(&mut app, |app| doc_texts(app) == MAINLAND_DOC);
    assert_eq!(count(&trace, "completionItem/resolve"), 1);
    // 经过尚未获取的候选后回到已获取过的候选：不发出请求，卡片内容不变。
    step(&mut app, NamedKey::ArrowUp);
    assert_eq!(doc_texts(&app), MAINLAND_DOC);
    step(&mut app, NamedKey::ArrowDown);
    idle(&mut app);
    assert_eq!(count(&trace, "completionItem/resolve"), 1);
    paint(&mut app);
    let card = app.hits.suggest_doc.unwrap();
    let list = app.hits.suggest_card.unwrap();
    let caret = app.ime.cursor.unwrap();
    assert_eq!((card.x, card.y), (list.right() + 4.0, list.y));
    assert!(card.y >= caret.bottom());
    // 类型靠右：第一行（`main_other`，未选中）在右侧内边距处有文字。
    let row = app.hits.suggest[0].0;
    let y = row.y + row.h / 2.0;
    let ink = (0..40)
        .map(|dx| list.right() - 4.0 - dx as f32)
        .find(|&x| !near(pixel(&app, (x, y)), app.palette.popup_bg))
        .unwrap();
    assert!(ink >= list.right() - 16.0, "{ink} {}", list.right());
    // 说明卡片的排版跨帧复用，且不占用悬停说明的缓存。
    let (_, cache) = app.lsp_completion_doc().unwrap();
    cache.borrow_mut().width = -1.0;
    paint(&mut app);
    let (_, cache) = app.lsp_completion_doc().unwrap();
    assert_eq!(cache.borrow().width, -1.0);
    assert!(app.lsp_tip_layout().borrow().key.is_none());
    app.dismiss_lsp_completion();
    paint(&mut app);
    assert!(app.lsp_completion_doc().is_none() && app.hits.suggest_doc.is_none());
    finish_server_fixture(app, dir);
}

/// 确认等待说明时卡片保留原有内容；选中项在应答之前改变时取消请求，迟到的应答不生效。
#[test]
fn lsp_completion_doc_cancels_on_selection_change_and_keeps_old_content() {
    let (app, dir, key, trace) = server_app("lsp-completion-doc-cancel", false);
    winc_backend::testing::write_script(&key.program, &slow_resolve());
    let mut app = attach(app, key);
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    step(&mut app, NamedKey::ArrowDown);
    idle(&mut app);
    wait_for(&mut app, |app| doc_texts(app) == MAINLAND_DOC);
    // `main_other` 的请求发出后、应答之前，卡片仍显示 `mainland` 的说明。
    step(&mut app, NamedKey::ArrowUp);
    idle(&mut app);
    wait_for(&mut app, |_| count(&trace, "completionItem/resolve") == 2);
    assert_eq!(doc_texts(&app), MAINLAND_DOC);
    step(&mut app, NamedKey::ArrowDown);
    wait_for(&mut app, |_| count(&trace, "$/cancelRequest") == 1);
    // 被取消的应答到达后仍未记为已获取：再次选中时重新请求。
    std::thread::sleep(Duration::from_millis(600));
    app.poll_lsp(None);
    step(&mut app, NamedKey::ArrowUp);
    idle(&mut app);
    wait_for(&mut app, |_| count(&trace, "completionItem/resolve") == 3);
    wait_for(&mut app, |app| doc_texts(app).len() == 2);
    assert_eq!(doc_texts(&app)[0], MAINLAND_DOC[2]);
    finish_server_fixture(app, dir);
}

/// 确认当前签名参数的位置，调用内输入时不闪烁，离开括号后关闭说明。
#[test]
fn lsp_signature_tracks_the_call() {
    let (mut app, dir, _) = ready("lsp-signature");
    open_signature(&mut app);
    let signature = app.lsp_signature_card().unwrap();
    assert_eq!(
        &signature.lines[0].text[signature.parameter.unwrap()],
        "value: i32"
    );
    assert_eq!(signature.lines[1].text, "Value to display");
    // 第 3 行上方放不下卡片：改放在该行下方，不越过文字区域遮挡标签栏。
    let at = signature.at;
    paint(&mut app);
    let card = app.hits.lsp_card.unwrap();
    let (_, y) = app.anchor_point(at).unwrap();
    assert!(card.y >= y + app.fonts.line_height, "{card:?}");
    assert!(card.bottom() <= app.layout.text.bottom(), "{card:?}");
    // 在同一调用内继续输入时，新结果到达之前保留原有内容。
    app.run(Command::Insert("1".into()));
    app.lsp_feature_tick(Instant::now());
    assert!(app.lsp_signature_card().is_some());
    app.jump_to(0, 0, 0);
    idle(&mut app);
    assert!(app.lsp_signature_card().is_none());
    finish_server_fixture(app, dir);
}

/// 确认操作先显示优先项，并可延迟解析和应答服务器的工作区编辑请求。
#[test]
fn lsp_code_actions_resolve_and_acknowledge_workspace_edits() {
    let (mut app, dir, trace) = ready("lsp-code-actions");
    show_actions(&mut app);
    // 菜单在光标所在行的下方，细边框外沿落在该行的下边界；菜单中没有选项或开关，不留打勾的一列，
    // 菜单项文字离左边 12，与代码的第 0 列对齐。
    paint(&mut app);
    let menu = app.popup().unwrap().levels[0].rect;
    assert_eq!(menu.x + 12.0, app.layout.text.x + app.text_pad());
    let (_, y) = app
        .anchor_point(app.editor.active().unwrap().selection.head)
        .unwrap();
    assert_eq!(menu.y - 1.0, y + app.fonts.line_height, "{menu:?}");
    assert_eq!(
        app.lsp_action_label(0).title,
        "Replace name with a preferred form"
    );
    app.run_menu_command(MenuCommand::LspApplyAction(0));
    wait_for(&mut app, |app| text(app).starts_with("fn fixed("));
    wait_for(&mut app, |_| {
        std::fs::read_to_string(&trace)
            .unwrap_or_default()
            .contains(r#""id":"apply-1","result":{"applied":true}"#)
    });
    let calls = methods(&trace);
    assert!(calls.iter().any(|method| method == "codeAction/resolve"));
    assert!(
        calls
            .iter()
            .any(|method| method == "workspace/executeCommand")
    );
    finish_server_fixture(app, dir);
}

/// 确认不带版本的工作区编辑在文档有尚未发送的修改时被拒绝，并向服务器报告失败。
#[test]
fn lsp_unversioned_workspace_edit_requires_synced_document() {
    let (mut app, dir, trace) = ready("lsp-stale-edit");
    show_actions(&mut app);
    app.run_menu_command(MenuCommand::LspApplyAction(0));
    wait_for(&mut app, |_| {
        methods(&trace)
            .iter()
            .any(|method| method == "workspace/executeCommand")
    });
    // 服务器在 0.5 秒后发出编辑；此前插入的内容尚未发送，编辑的范围依据的是旧文本。
    app.jump_to(0, 0, 0);
    app.run(Command::Insert("x".into()));
    std::thread::sleep(Duration::from_secs(1));
    wait_for(&mut app, |_| {
        std::fs::read_to_string(&trace)
            .unwrap_or_default()
            .contains(r#""id":"apply-1","result":{"applied":false"#)
    });
    assert!(text(&app).starts_with("xfn main("));
    finish_server_fixture(app, dir);
}

/// 确认先查询可见行，全文结果随后用于增量请求。
#[test]
fn lsp_semantic_tokens_refresh_using_delta() {
    let (mut app, dir, trace) = ready("lsp-semantic");
    idle(&mut app);
    wait_for(&mut app, |app| token(app) == Some(TokenKind::Variable));
    wait_for(&mut app, |app| app.lsp_full_semantic_is_current());
    app.jump_to(1, 4, 0);
    app.run(Command::Insert("x".into()));
    assert_eq!(token(&app), Some(TokenKind::Variable));
    idle(&mut app);
    wait_for(&mut app, |app| token(app) == Some(TokenKind::Function));
    let calls = methods(&trace);
    assert!(
        calls
            .iter()
            .any(|method| method == "textDocument/semanticTokens/range")
    );
    assert!(
        calls
            .iter()
            .any(|method| method == "textDocument/semanticTokens/full/delta")
    );
    finish_server_fixture(app, dir);
}

/// 确认新结果到达之前，旧标记随编辑平移，只有编辑所在的行退回词法颜色。
#[test]
fn lsp_semantic_tokens_follow_edits_until_refreshed() {
    let (mut app, dir, _) = ready("lsp-semantic-shift");
    idle(&mut app);
    wait_for(&mut app, |app| app.lsp_full_semantic_is_current());
    app.jump_to(0, 0, 0);
    app.run(Command::Insert("\n".into()));
    assert_eq!(token_at(&app, 0), None);
    assert_eq!(token_at(&app, 1), Some(TokenKind::Variable));
    // 修改位于标记之前的同一行时，该行的标记不再可用。
    app.jump_to(1, 1, 0);
    app.run(Command::Insert("x".into()));
    assert_eq!(token_at(&app, 1), None);
    finish_server_fixture(app, dir);
}

/// 确认符号列表和粘滞滚动共用同一份服务器符号缓存。
#[test]
fn lsp_symbols_feed_the_picker_and_sticky_ranges() {
    let (mut app, dir, _) = ready("lsp-symbols");
    show_symbols(&mut app);
    // 列表的图标列画出与大纲相同的种类图标：函数为函数色的立方体。
    paint(&mut app);
    let row = PickerParts::new(app.layout.picker).row(0, 0.0);
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let x0 = ((row.x + crate::app::PICKER_ICON_X) * SCALE) as usize;
    let x1 = x0 + (crate::icons::FILE_WIDTH * SCALE) as usize;
    let icon = ((row.y * SCALE) as usize..(row.bottom() * SCALE) as usize)
        .flat_map(|y| &image.pixels[y * image.width as usize..][x0..x1])
        .filter(|&&px| near(px, app.palette.syntax_function))
        .count();
    assert!(icon > 0);
    let doc = app.editor.active().unwrap();
    let scopes = app.lsp_sticky(doc, &[1, 2], false, 2).unwrap();
    assert_eq!(scopes.len(), 1);
    assert_eq!(scopes[0].start, 0);
    assert_eq!(scopes[0].end, Some(2));
    finish_server_fixture(app, dir);
}

/// 输入左括号并等到签名可绘制。
pub(super) fn open_signature(app: &mut App) {
    app.jump_to(1, 0, 0);
    app.run(Command::Insert("\n    main\n".into()));
    app.jump_to(2, 8, 0);
    idle(app);
    app.run(Command::Insert("(".into()));
    idle(app);
    wait_for(app, |app| app.lsp_signature_card().is_some());
}

/// 通过实际命令显示快速修复菜单。
fn show_actions(app: &mut App) {
    app.show_lsp_actions();
    wait_for(app, |app| app.overlays.context_menu.is_some());
}

/// 打开现有符号列表，并等到服务器返回结果。
fn show_symbols(app: &mut App) {
    app.open_symbols();
    wait_for(app, |app| {
        app.overlays.picker.symbols.as_ref().is_some_and(|list| {
            list.items
                .first()
                .is_some_and(|item| item.name == "Server symbol")
        })
    });
}

/// 返回第一行的第一个语义标记类别。
fn token(app: &App) -> Option<TokenKind> {
    token_at(app, 0)
}

/// 返回第 `line` 行的第一个语义标记类别。
fn token_at(app: &App, line: usize) -> Option<TokenKind> {
    let doc = app.editor.active().unwrap();
    let mut tokens: Vec<Token> = Vec::new();
    app.lsp_highlight_line(doc, line, 0, 12, &mut tokens, &mut Vec::new());
    tokens.first().map(|token| token.kind)
}

/// 返回当前测试文档的全文。
pub(super) fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

/// 同一语言同时运行两个服务器：两者都登记文档，诊断与补全合并两者的结果，悬停在第一个服务器
/// 没有结果时改问第二个。
#[test]
fn lsp_two_servers_merge_results_and_fall_back_in_order() {
    let (mut app, dir, key, trace) = server_app("lsp-two-servers", false);
    let quiet = dir.join("quiet.jsonl");
    let uri = key.args[0].to_string_lossy();
    let command = |trace: &Path, mode: &str| {
        let program = key.program.display();
        format!("\"{program}\" \"{uri}\" \"{}\" {mode}", trace.display())
    };
    let commands = vec![command(&quiet, "quiet"), command(&trace, "ok")];
    app.config.lsp_commands.insert("rust".into(), commands);
    app.config.lsp_auto_start = Some(true);
    app.forget_lsp_probes();
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    // 两个服务器各发布两条诊断。
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 4
    });
    // 状态栏显示更需要注意的一个（报告了进度的），提示中每个服务器一行。
    assert_eq!(app.lsp_status().as_deref(), Some("fake-ls · 45%"));
    assert_eq!(app.lsp_status_tip().unwrap().lines().count(), 2);

    app.jump_to(0, 7, 0);
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 3);
    let labels: Vec<&str> = (app.preview.markdown.suggest.hits.iter())
        .filter_map(|hit| match hit {
            Hit::LanguageServer(row) => Some(&*row.label),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["main_other", "mainland", "maintain"]);

    app.dismiss_lsp_completion();
    app.show_lsp_hover();
    wait_for(&mut app, |app| app.lsp_hover_card().is_some());
    let hovered = |trace: &Path| methods(trace).iter().any(|m| m == "textDocument/hover");
    assert!(hovered(&quiet) && hovered(&trace));
    finish_server_fixture(app, dir);
}

/// 测试用的 Vue 服务器（`vue-language-server`）与 TypeScript 服务器（`typescript-language-server`）
/// 共用的脚本：把收到的消息记入程序旁的 `<程序名>.jsonl`。Vue 服务器在打开文档时请求执行
/// tsserver 命令，TypeScript 服务器以固定的应答体执行命令。
const VUE_PAIR: &str = r#"#!/bin/sh
export LC_ALL=C
trace="${0}.jsonl"
send() {
    printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
while IFS=' ' read -r header length && IFS= read -r blank; do
    body=$(/bin/dd bs=1 count="${length%?}" 2>/dev/null)
    printf '%s\n' "$body" >> "$trace"
    id=${body#*'"id":'}
    id=${id%%,*}
    case "$body" in
        *'"method":"initialize"'*)
            send '{"jsonrpc":"2.0","id":0,"result":{"capabilities":{"textDocumentSync":1,"executeCommandProvider":{"commands":[]}}}}'
            ;;
        *'"method":"textDocument/didOpen"'*)
            case "$0" in
                *vue-language-server) send '{"jsonrpc":"2.0","method":"tsserver/request","params":[7,"_vue:projectInfo",{"file":"App.vue"}]}' ;;
            esac
            ;;
        *'"method":"workspace/executeCommand"'*)
            send "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"seq\":0,\"body\":{\"configFileName\":\"tsconfig.json\"}}}"
            ;;
        *'"method":"shutdown"'*) send '{"jsonrpc":"2.0","id":1,"result":null}' ;;
        *'"method":"exit"'*) exit 0 ;;
    esac
done
"#;

/// Vue 文档同时使用 Vue 服务器和加载了 Vue 插件的 TypeScript 服务器：后者以插件位置初始化并
/// 打开 `.vue` 文档，前者的 tsserver 命令经后者执行，应答体以原序号回复。
#[test]
fn vue_documents_pair_with_typescript_and_forward_tsserver_requests() {
    let dir = sample_folder("lsp-vue");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for name in ["vue-language-server", "typescript-language-server"] {
        winc_backend::testing::write_script(&bin.join(name), VUE_PAIR);
    }
    let plugin = bin.join("node_modules/@vue/language-server");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(plugin.join("package.json"), "{}").unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{"dependencies":{"vue":"^3.5.0"}}"#,
    )
    .unwrap();
    let file = dir.join("App.vue");
    std::fs::write(
        &file,
        "<script setup>\nconst item = { title: 1 }\n</script>\n",
    )
    .unwrap();

    let mut app = app_with(&file, false);
    app.config.lsp_enabled = Some(true);
    app.config.lsp_auto_start = Some(true);
    app.format.formatter = winc_editor::format::Formatter::with_vars(vec![(
        std::ffi::OsString::from("PATH"),
        bin.clone().into_os_string(),
    )]);
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    let trace = |name: &str| std::fs::read_to_string(bin.join(format!("{name}.jsonl")));
    wait_for(&mut app, |_| {
        trace("vue-language-server").is_ok_and(|text| text.contains("tsserver/response"))
    });

    let vue = trace("vue-language-server").unwrap();
    assert!(
        vue.contains(r#""params":[7,{"configFileName":"tsconfig.json"}]"#),
        "{vue}"
    );
    let typescript = trace("typescript-language-server").unwrap();
    let location = winc_config::Json::String(plugin.display().to_string()).compact();
    assert!(
        typescript.contains(&format!(r#""location":{location}"#)),
        "{typescript}"
    );
    assert!(typescript.contains(r#""languageId":"vue""#), "{typescript}");
    assert!(
        typescript.contains(r#""arguments":["_vue:projectInfo""#),
        "{typescript}"
    );
    finish_server_fixture(app, dir);
}

/// 内联提示：按可见范围请求后放入文档并占用显示宽度；点击提示落在提示之前；停在提示上时获取并
/// 显示说明；双击把提示写进代码；关闭设置时清除。
#[test]
fn inlay_hints_take_width_show_tips_and_insert_on_double_click() {
    let (mut app, dir, key, trace) = server_app("lsp-inlays", false);
    let uri = key.args[0].to_string_lossy();
    let program = key.program.display();
    let command = format!("\"{program}\" \"{uri}\" \"{}\" inlay", trace.display());
    app.config.lsp_commands.insert("rust".into(), vec![command]);
    app.config.lsp_auto_start = Some(true);
    app.forget_lsp_probes();
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    wait_for(&mut app, |app| app.editor.active().unwrap().lsp_attached());
    idle(&mut app);
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().inlays(0..1).next().is_some()
    });
    // 「 -> ()」占 6 列，记在 `{` 之前的空格上。
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.inlay_gaps(0).0, [(9, 6)]);
    paint(&mut app);
    let chip = app.hits.inlays[0].rect;
    let (after, _) = app.anchor_point(9).unwrap();
    assert!(chip.x >= after && chip.right() <= after + 6.0 * app.metrics.cell);
    let middle = (chip.x + chip.w / 2.0, chip.y + chip.h / 2.0);
    assert_eq!(app.pos_at(middle.0, middle.1), Some(9));

    app.pointer.cursor_inside = true;
    app.on_mouse_move(middle.0, middle.1);
    assert!(matches!(app.pointer.hover, crate::app::Hover::Inlay(_)));
    idle(&mut app);
    wait_for(&mut app, |app| app.lsp_hover_card().is_some());
    assert!(methods(&trace).iter().any(|m| m == "inlayHint/resolve"));

    assert!(app.click_lsp_inlay(middle, false, 2));
    assert!(text(&app).starts_with("fn main() -> () {"));

    app.config.lsp_inlay_hints = Some(false);
    app.lsp_inlays_changed();
    assert!(
        app.editor
            .active()
            .unwrap()
            .inlays(0..usize::MAX)
            .next()
            .is_none()
    );
    finish_server_fixture(app, dir);
}
