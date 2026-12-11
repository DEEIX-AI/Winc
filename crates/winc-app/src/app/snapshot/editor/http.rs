//! `.http` 请求响应的显示位置的测试。

use super::*;
use winc_editor::http::Response;

fn response(body: &str) -> Response {
    Response {
        status_line: "HTTP/1.1 200 OK".into(),
        status: 200,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
        elapsed: std::time::Duration::from_millis(5),
    }
}

/// 开启 `editor.httpResponseBeside` 后，响应放在请求文件向右拆出的窗格里，焦点留在请求文件上；
/// 再发送时更新那个窗格里的标签，不再多出标签。
#[test]
fn a_response_can_open_beside_the_request() {
    let dir = sample_folder("http-response-beside");
    let request = dir.join("a.http");
    std::fs::write(&request, "GET http://localhost/\n").unwrap();
    let mut app = app_with(&request, false);
    let origin = app.editor.panes.focused;
    let names = |app: &App, pane| -> Vec<String> {
        let (tabs, _) = app.editor.pane_tabs(pane);
        let name = |id| app.editor.document(id).map(|d| d.name().into_owned());
        tabs.iter().filter_map(|&id| name(id)).collect()
    };

    // 默认仍是当前窗格里的新标签。
    app.show_response("响应", &response("one"));
    assert!(!app.editor.panes.is_split());
    assert_eq!(app.editor.tab_count(), 2);
    app.close_tab(1);

    app.config.http_split_response = Some(true);
    app.show_response("响应", &response("one"));
    assert!(app.editor.panes.is_split());
    assert_eq!(app.editor.panes.focused, origin, "焦点留在请求文件上");
    assert_eq!(app.editor.active().unwrap().name(), "a.http");
    let beside = (app.editor.panes.tree.panes().into_iter())
        .find(|&pane| pane != origin)
        .unwrap();
    assert_eq!(names(&app, beside), ["响应"]);
    assert_eq!(names(&app, origin), ["a.http"]);

    app.show_response("响应", &response("two"));
    assert_eq!(names(&app, beside), ["响应"]);
    assert_eq!(names(&app, origin), ["a.http"]);
    let shown = app.editor.documents.iter().find(|d| d.title.is_some());
    assert!(
        shown
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap()
            .ends_with("two")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
