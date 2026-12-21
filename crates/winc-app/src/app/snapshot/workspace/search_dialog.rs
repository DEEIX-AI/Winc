//! 在文件中查找的对话框和底部面板「搜索」标签的测试：搜索、选择、打开、移动和改变大小、
//! 按设置打开、放进底部面板、文件掩码和范围、预览的缓存、结果列表的滚动条，以及记录模式的
//! 冻结、可见行摊平与折叠。

use super::*;
use crate::app::workspace::search_dialog::records::MAX_FROZEN;
use crate::app::workspace::search_dialog::{DialogPart, DockRow, SearchRecord};

/// 执行一次立即搜索并等它结束，返回后结果与记录列表都已就位。
fn search_now(app: &mut App, query: &str) {
    app.search_dialog.query.set_text(query);
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
}

/// 建一个开着记录模式、以 `dir` 为根的界面。
fn records_app(dir: &Path) -> App {
    let mut app = app_with(dir, false);
    app.config.search_records = Some(true);
    paint(&mut app);
    app
}

/// 换了查询而新的结果还没到时，列表留着上一次的结果（淡色），新的结果到了再换上并回到第一条。
#[test]
fn old_results_stay_until_new_ones_arrive() {
    let dir = search_folder("search-dialog-stale");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("config");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    let before = app.search_dialog.hits.len();
    assert!(before > 1);
    app.search_dialog_select(1);

    app.search_dialog.query.set_text("load_config");
    app.search_dialog_changed(true);
    assert!(app.search_dialog.stale);
    assert_eq!(app.search_dialog.hits.len(), before);
    // 这时回车不打开上一次的结果。
    let opened = app.editor.documents.len();
    app.search_dialog_accept();
    assert!(app.search_dialog.open);
    assert_eq!(app.editor.documents.len(), opened);

    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    assert!(!app.search_dialog.stale);
    assert!(app.search_dialog.hits.len() < before);
    assert_eq!(app.search_dialog.selected, 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 当前文件查找（含无工作区的未命名文档）可直接停靠到底部「搜索」面板，并支持复制全部匹配行
/// 与在编辑器中打开结果。
#[test]
fn dock_find_in_current_file_works_on_untitled_and_exports_or_copies() {
    let mut app = blank_app(false);
    paint(&mut app);
    app.editor.open_untitled_with(
        "app.log",
        "INFO boot\nERROR first ERROR repeat\nWARN skip\nERROR second\n",
    );
    app.open_search(false);
    app.bars.search.query = "ERROR".to_owned();
    app.search_changed();

    app.dock_find_in_current_file();
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());

    assert!(!app.bars.find.open);
    assert!(app.docked_search_shown());
    assert_eq!(
        app.search_dialog.scope,
        crate::app::workspace::search_dialog::SearchScope::File
    );
    assert_eq!(app.search_dialog.hits.len(), 3);
    assert_eq!(
        app.collect_engine_lines(&app.search_dialog.engine),
        "ERROR first ERROR repeat\nERROR second"
    );

    let before_tabs = app.editor.documents.len();
    app.open_docked_results_in_editor();
    assert_eq!(app.editor.documents.len(), before_tabs + 1);
    let exported = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(exported.contains("2: ERROR first ERROR repeat"));
    assert!(exported.contains("4: ERROR second"));
    assert!(!exported.contains("WARN skip"));
}

/// 指定目录查找只返回该目录下的匹配，停靠到底部面板后可导出到编辑器。
#[test]
fn open_search_dialog_in_dir_scopes_results_and_docks_to_panel() {
    let dir = search_folder("search-dialog-dir-dock");
    let sub_a = dir.join("sub_a");
    let sub_b = dir.join("sub_b");
    std::fs::create_dir_all(&sub_a).unwrap();
    std::fs::create_dir_all(&sub_b).unwrap();
    std::fs::write(sub_a.join("a.txt"), "needle in alpha\nother\n").unwrap();
    std::fs::write(sub_b.join("b.txt"), "needle in beta\n").unwrap();

    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.open_search_dialog_in_dir(sub_a.clone());
    app.search_dialog.query.set_text("needle");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());

    app.dock_search_results();
    assert!(app.docked_search_shown());
    assert_eq!(app.search_dialog.hits.len(), 1);
    assert_eq!(
        app.collect_engine_lines(&app.search_dialog.engine),
        "needle in alpha"
    );

    app.open_docked_results_in_editor();
    let exported = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(exported.contains("needle in alpha"));
    assert!(!exported.contains("needle in beta"));

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 搜索浮窗预览区存在超宽行时，点击并拖动底部水平滚动条可横向滚动预览。
#[test]
fn search_dialog_preview_horizontal_scrollbar_drags_to_scroll() {
    let dir = search_folder("search-dialog-preview-hbar");
    let long_line = format!("needle {}", "x".repeat(260));
    std::fs::write(dir.join("wide.txt"), format!("{long_line}\n")).unwrap();

    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("needle");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    paint(&mut app);

    let preview = app
        .hits
        .search_preview
        .expect("preview hit area should be recorded");
    assert!(preview.max > 0.0, "long line should overflow horizontally");
    let track = preview.area;
    let bar_y = track.bottom() - 3.0;
    let start_x = track.x + 12.0;
    let end_x = track.right() - 12.0;

    app.on_mouse_move(start_x, bar_y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.pointer.drag,
        Drag::Scrollbar {
            bar: winc_layout::Scrollbar::SearchPreview,
            ..
        }
    ));
    app.on_mouse_move(end_x, bar_y);
    app.on_mouse_up(MouseButton::Left);

    let scrolled = app
        .search_dialog
        .preview_x
        .expect("dragging preview scrollbar should update preview_x");
    assert!(
        scrolled > preview.max * 0.5,
        "expected preview_x near right end, got {scrolled} (max={})",
        preview.max
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 记录模式下前缀续写不冻结（活动记录原地更新），发散的新查询把当前记录冻结存档，最新的一条
/// 排在最上面。
#[test]
fn records_freeze_on_divergent_queries_and_keep_newest_first() {
    let dir = search_folder("search-records-freeze");
    std::fs::write(dir.join("alpha.txt"), "alpha one\nalpha two\n").unwrap();
    std::fs::write(dir.join("beta.txt"), "beta one\n").unwrap();
    let mut app = records_app(&dir);

    // 第一次搜索：还没有已执行过的查询可冻结。
    search_now(&mut app, "alpha");
    assert!(app.search_dialog.frozen.is_empty());
    assert!(app.search_dialog.hits.len() >= 2);

    // 退格成前缀：不冻结，活动记录原地更新。
    search_now(&mut app, "alph");
    assert!(app.search_dialog.frozen.is_empty());
    assert!(!app.search_dialog.hits.is_empty());

    // 发散：冻结 "alph" 这条记录。
    search_now(&mut app, "beta");
    assert_eq!(app.search_dialog.frozen.len(), 1);
    assert_eq!(app.search_dialog.frozen[0].query, "alph");
    assert!(app.search_dialog.frozen[0].matches > 0);

    // 续写成前缀仍然不冻结。
    search_now(&mut app, "bet");
    assert_eq!(app.search_dialog.frozen.len(), 1);

    // 再发散一次：最新冻结的一条排在最上面。
    search_now(&mut app, "gamma");
    assert_eq!(app.search_dialog.frozen.len(), 2);
    assert_eq!(app.search_dialog.frozen[0].query, "bet");
    assert_eq!(app.search_dialog.frozen[1].query, "alph");

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 冻结记录的折叠状态按记录各自保存：折叠一条既不影响活动记录，也不影响其余冻结的记录。
#[test]
fn folding_one_record_leaves_the_others_alone() {
    let dir = search_folder("search-records-fold");
    std::fs::write(dir.join("alpha.txt"), "alpha one\n").unwrap();
    std::fs::write(dir.join("beta.txt"), "beta one\n").unwrap();
    let mut app = records_app(&dir);

    search_now(&mut app, "alpha");
    search_now(&mut app, "beta");
    search_now(&mut app, "alpha");
    assert_eq!(app.search_dialog.frozen.len(), 2);
    assert_eq!(app.search_dialog.frozen[0].query, "beta");
    assert_eq!(app.search_dialog.frozen[1].query, "alpha");
    // 新搜索前旧记录全部自动折叠（对齐 N++），先全部展开再验证逐条折叠互不影响。
    assert!(
        (app.search_dialog.frozen.iter()).all(|record| record.collapsed),
        "冻结时旧记录应当自动折叠"
    );
    assert!(!app.search_dialog.active_collapsed, "活动记录保持展开");
    app.fold_all_records(false);

    // 折叠最新的一条冻结记录，并折叠它的一个文件。
    let path = app.search_dialog.frozen[0].places()[0].path.clone();
    app.search_dialog.frozen[0].collapsed = true;
    app.search_dialog.frozen[0]
        .collapsed_files
        .insert(path.clone());
    app.rebuild_dock_rows();
    assert!(app.search_dialog.frozen[0].collapsed);
    assert!(!app.search_dialog.frozen[1].collapsed);
    assert!(app.search_dialog.frozen[1].collapsed_files.is_empty());
    assert!(!app.search_dialog.active_collapsed);
    assert!(app.search_dialog.active_collapsed_files.is_empty());

    // 折叠活动记录：两条冻结记录原样不动。
    app.search_dialog.active_collapsed = true;
    app.search_dialog.active_collapsed_files.insert(path);
    app.rebuild_dock_rows();
    assert!(app.search_dialog.active_collapsed);
    assert!(app.search_dialog.frozen[0].collapsed);
    assert!(!app.search_dialog.frozen[1].collapsed);
    assert!(app.search_dialog.frozen[1].collapsed_files.is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 可见行按记录 → 文件 → 匹配摊平；折叠文件、折叠记录后，少掉的行数就是被藏起来的那些行。
#[test]
fn dock_rows_flatten_records_files_and_matches() {
    let dir = search_folder("search-records-rows");
    std::fs::write(dir.join("a.txt"), "needle one\nneedle two\n").unwrap();
    std::fs::write(dir.join("b.txt"), "needle three\n").unwrap();
    let mut app = records_app(&dir);

    search_now(&mut app, "needle");
    // 活动记录：1 条记录行 + 2 个文件行 + 3 处匹配。
    let whole = 1 + 2 + 3;
    assert_eq!(app.search_dialog.dock_rows.len(), whole);
    assert_eq!(app.search_dialog.dock_rows[0], DockRow::Record(0));
    assert_eq!(
        app.search_dialog
            .dock_rows
            .iter()
            .filter(|r| matches!(r, DockRow::Match(..)))
            .count(),
        3
    );

    // 折叠有两处匹配的文件：少掉的正是它的两行匹配。
    let file = (0..app.search_dialog.dock_files[0].len())
        .find(|&i| app.search_dialog.dock_files[0][i].matches == 2)
        .expect("a.txt 应当有两处匹配");
    let at = app
        .search_dialog
        .dock_rows
        .iter()
        .position(|r| *r == DockRow::File(0, file))
        .expect("文件行应当在列表里");
    assert!(
        app.search_dialog.dock_files[0][file]
            .relative
            .ends_with("a.txt")
    );
    app.press_dock_record_row(at, false);
    assert_eq!(app.search_dialog.dock_rows.len(), whole - 2);

    // 折叠整条记录：只剩它自己的那一行。
    app.press_dock_record_row(0, false);
    assert_eq!(app.search_dialog.dock_rows.len(), 1);
    assert_eq!(app.search_dialog.dock_rows[0], DockRow::Record(0));

    // 再点一次展开：折叠过的文件仍然折叠着。
    app.press_dock_record_row(0, false);
    assert_eq!(app.search_dialog.dock_rows.len(), whole - 2);

    // 发散出一条没有匹配的查询：它留一条只有标题行的活动记录（0/0/K），冻结的那条记录在新
    // 搜索前自动折叠，同样只剩一条标题行。
    search_now(&mut app, "gamma");
    assert!(
        app.search_dialog.frozen[0].collapsed,
        "旧记录在新搜索前应当自动折叠"
    );
    let rows = &app.search_dialog.dock_rows;
    assert_eq!(
        rows.len(),
        2,
        "活动记录与折叠的旧记录各一条标题行：{rows:?}"
    );
    assert_eq!(rows[0], DockRow::Record(0));
    assert_eq!(rows[1], DockRow::Record(1));
    assert!(app.search_dialog.hits.is_empty());

    // 展开全部后三层行照旧；选中冻结记录里的一处匹配，预览按它的 Place 取（clone 一份，不动
    // `places`）。
    app.fold_all_records(false);
    let hit = (app.search_dialog.dock_rows.iter())
        .position(|r| matches!(r, DockRow::Match(..)))
        .expect("冻结的记录里应当有匹配行");
    app.set_dock_cursor(hit);
    assert!(app.search_dialog.frozen_preview.is_some());
    assert!(app.search_dialog.record_selected.is_some());
    app.dock_search_results();
    assert!(app.docked_search_shown());
    paint(&mut app);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 0 命中的查询也留记录：发散时把上一条冻结，0 匹配的那条同样冻结（空 `places`、标题 0/0/K，
/// 带扫描文件数），活动记录 0 匹配时也摊出标题行——「搜过了、共扫了多少文件」在列表里留痕。
#[test]
fn an_empty_record_is_frozen_with_zero_counts() {
    let dir = search_folder("search-records-empty");
    std::fs::write(dir.join("a.txt"), "needle\n").unwrap();
    let mut app = records_app(&dir);

    search_now(&mut app, "needle");
    assert!(!app.search_dialog.hits.is_empty());
    assert!(app.search_dialog.frozen.is_empty());

    // 没有匹配的查询：上一条记录冻结，这条 0 匹配的自己占着活动记录的标题行。
    search_now(&mut app, "zzz-nothing-here");
    assert_eq!(app.search_dialog.frozen.len(), 1);
    assert_eq!(app.search_dialog.frozen[0].query, "needle");
    assert!(app.search_dialog.hits.is_empty());
    assert_eq!(app.search_dialog.dock_rows[0], DockRow::Record(0));

    // 空记录再发散一次：0 命中的这条也冻结，places 为空、计数 0/0，扫描数仍带在标题里。
    search_now(&mut app, "yyy-nothing-here");
    assert_eq!(app.search_dialog.frozen.len(), 2);
    let empty = &app.search_dialog.frozen[0];
    assert_eq!(empty.query, "zzz-nothing-here");
    assert!(empty.places().is_empty());
    assert_eq!(empty.files, 0);
    assert_eq!(empty.matches, 0);
    assert!(empty.scanned.is_some(), "标题里要带「总计查找 K 个文件」");
    // 活动记录 0 匹配也摊出标题行。
    assert_eq!(app.search_dialog.dock_rows[0], DockRow::Record(0));

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 冻结的记录超过上限时丢掉最旧的一条，最新的一条仍在最上面。
#[test]
fn frozen_records_are_capped_and_drop_the_oldest() {
    let dir = search_folder("search-records-cap");
    std::fs::write(dir.join("a.txt"), "needle\n").unwrap();
    let mut app = records_app(&dir);

    search_now(&mut app, "needle");
    assert!(app.search_dialog.frozen.is_empty());
    // 先塞满上限条占位记录。
    app.search_dialog.frozen = (0..MAX_FROZEN)
        .map(|i| SearchRecord {
            query: format!("old{i}"),
            ..SearchRecord::default()
        })
        .collect();
    assert_eq!(app.search_dialog.frozen.len(), MAX_FROZEN);

    search_now(&mut app, "gamma");
    assert_eq!(app.search_dialog.frozen.len(), MAX_FROZEN);
    assert_eq!(app.search_dialog.frozen[0].query, "needle");
    assert_eq!(
        app.search_dialog.frozen[MAX_FROZEN - 1].query,
        format!("old{}", MAX_FROZEN - 2)
    );
    assert!(
        (app.search_dialog.frozen.iter())
            .all(|record| record.query != format!("old{}", MAX_FROZEN - 1)),
        "最旧的一条应当被丢掉"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 查询被清空（这个标签上唯一能清掉结果的路径）时，记录列表连带清掉，折叠与选中一并复位。
#[test]
fn clearing_the_query_drops_the_frozen_records() {
    let dir = search_folder("search-records-clear");
    std::fs::write(dir.join("a.txt"), "needle\n").unwrap();
    let mut app = records_app(&dir);

    search_now(&mut app, "needle");
    search_now(&mut app, "gamma");
    assert_eq!(app.search_dialog.frozen.len(), 1);
    app.search_dialog.frozen[0].collapsed = true;
    app.search_dialog.active_collapsed = true;
    app.rebuild_dock_rows();
    assert!(!app.search_dialog.dock_rows.is_empty());

    search_now(&mut app, "");
    assert!(app.search_dialog.frozen.is_empty());
    assert!(!app.search_dialog.active_collapsed);
    assert!(app.search_dialog.active_collapsed_files.is_empty());
    assert!(app.search_dialog.record_selected.is_none());
    assert!(app.search_dialog.dock_rows.is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 发散的新查询启动后、新结果到达前（stale 窗口），旧结果只在刚冻结的那条记录里出现一次：
/// 活动记录此时还没有自己的结果，不再摊平，同一批匹配不会显示两遍。
#[test]
fn stale_window_lists_the_frozen_record_once() {
    let dir = search_folder("search-records-stale");
    std::fs::write(dir.join("alpha.txt"), "alpha one\n").unwrap();
    std::fs::write(dir.join("beta.txt"), "beta one\n").unwrap();
    let mut app = records_app(&dir);

    search_now(&mut app, "alpha");
    assert!(!app.search_dialog.hits.is_empty());

    // 发散到 beta：旧结果冻结进 `frozen[0]`，新结果还没到。
    app.search_dialog.query.set_text("beta");
    app.search_dialog_changed(true);
    assert!(app.search_dialog.stale);
    assert_eq!(app.search_dialog.frozen.len(), 1);
    assert!(
        !app.search_dialog
            .dock_rows
            .iter()
            .any(|row| row.record() == 0),
        "stale 窗口里活动记录不再摊平：{:?}",
        app.search_dialog.dock_rows
    );
    // 旧结果仍列在冻结的那条记录里（新搜索前它自动折叠了，展开后匹配行还在）。
    app.fold_all_records(false);
    assert!(
        (app.search_dialog.dock_rows.iter()).any(|row| matches!(row, DockRow::Match(1, ..))),
        "冻结的记录里应当还有旧结果"
    );

    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    assert!(!app.search_dialog.stale);
    assert!(
        app.search_dialog
            .dock_rows
            .iter()
            .any(|row| row.record() == 0),
        "新结果换上后活动记录重新出现"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 流式重建后光标行与平铺选中一致：列表前部插入一处更早排序的匹配、行号整体右移后，稳定键
/// 找回的行、`selected` 与预览仍是同一处匹配。
#[test]
fn rebuild_keeps_selected_on_the_cursor_row() {
    use crate::app::editor::definition::Place;

    let dir = search_folder("search-records-rebuild");
    std::fs::write(dir.join("a.txt"), "needle one\nneedle two\n").unwrap();
    std::fs::write(dir.join("b.txt"), "needle three\n").unwrap();
    let mut app = records_app(&dir);

    search_now(&mut app, "needle");
    // 选中活动记录里的第二处匹配（a.txt 的第二行）。
    let row = (app.search_dialog.dock_rows.iter())
        .position(|&row| matches!(row, DockRow::Match(0, _, 1)))
        .expect("第二处匹配的行");
    app.set_dock_cursor(row);
    assert_eq!(app.search_dialog.selected, 1);

    // 模拟流式插入：排序更靠前的文件在列表前部多出一处匹配，后面的行号整体右移一位。
    let d = &mut app.search_dialog;
    let place = Place {
        path: dir.join("aa.txt"),
        relative: "aa.txt".to_owned(),
        line: 0,
        col: Some(0),
        protocol_range: None,
        preview: "needle zero".to_owned(),
        marks: std::iter::once(0..6).collect(),
    };
    let places = d.places.as_mut().expect("有结果");
    places.items.insert(0, place);
    d.lens.insert(0, 6);
    d.hits = (0..places.items.len()).collect();
    app.rebuild_dock_rows();

    let d = &app.search_dialog;
    let row = (d.dock_rows.iter())
        .position(|&row| matches!(row, DockRow::Match(0, _, 2)))
        .expect("选中的匹配右移后的行");
    assert_eq!(d.dock_cursor, row, "光标应停在稳定键找回的行上");
    assert_eq!(d.selected, 2, "平铺选中应随行一起右移");
    let sel = d.record_selected.as_ref().expect("选中仍在");
    assert!(sel.path.ends_with("a.txt"));
    assert_eq!(sel.line, 1, "选中的仍是原来那一处匹配");
    assert!(d.frozen_preview.is_none(), "活动记录的匹配走平铺预览");

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 范围「所有打开的文档」只搜打开的文档（含未命名文档），不碰磁盘上没打开的文件，并冻结成一条
/// 记录（`start_in_open` 端到端）；这一段只在记录开关打开时才画得出来（红线：关开关时现有路径
/// 零改动）。
#[test]
fn opened_docs_scope_searches_only_open_documents() {
    let dir = search_folder("search-scope-opened");
    std::fs::write(
        dir.join("closed.txt"),
        "needle in a file that is not open\n",
    )
    .unwrap();
    let mut app = records_app(&dir);
    paint(&mut app);
    app.editor
        .open_untitled_with("open.txt", "needle in the open document\n");
    app.editor
        .open_untitled_with("other.txt", "needle in another open document\n");

    app.open_search_dialog();
    let parts = app.search_dialog_parts();
    assert!(
        parts.scopes[3].w > 0.0,
        "记录开关打开时应当有第四段：{:?}",
        parts.scopes[3]
    );

    app.search_dialog.scope = crate::app::workspace::search_dialog::SearchScope::OpenedDocs;
    paint(&mut app);
    search_now(&mut app, "needle");
    // 两份打开的文档各一处；磁盘上没打开的 closed.txt 一处都没有。
    assert_eq!(app.search_dialog.hits.len(), 2, "只搜两份打开的文档");
    let shown = app.collect_engine_lines(&app.search_dialog.engine);
    assert!(shown.contains("needle in the open document"), "{shown}");
    assert!(shown.contains("needle in another open document"), "{shown}");
    assert!(!shown.contains("not open"), "没打开的文件不搜：{shown}");

    // 发散一次：OpenedDocs 的这批结果冻结成一条记录，内容仍只来自打开的文档。
    search_now(&mut app, "gamma");
    assert_eq!(app.search_dialog.frozen.len(), 1);
    let record = &app.search_dialog.frozen[0];
    assert_eq!(record.query, "needle");
    assert_eq!((record.files, record.matches), (2, 2));
    assert!(
        (record.places().iter())
            .all(|place| { place.relative == "open.txt" || place.relative == "other.txt" }),
        "记录里只有打开的文档：{:?}",
        record.places()
    );

    // 关掉开关：这一段收起来，范围退回整个项目，第四段是点不到的空矩形。
    app.config.search_records = Some(false);
    let parts = app.search_dialog_parts();
    assert_eq!(parts.scopes[3].w, 0.0);
    assert!(parts.scopes[2].w > 0.0, "前三段还在");
    app.search_dialog_changed(true);
    assert_eq!(
        app.search_dialog.scope,
        crate::app::workspace::search_dialog::SearchScope::Project
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

/// `F4` / `⇧F4` 在停靠「搜索」标签的记录列表（含冻结记录）的匹配行之间循环跳转，侧栏没有结果
/// 时也照样走这条路径。
#[test]
fn f4_walks_record_matches_including_frozen_ones() {
    let dir = search_folder("search-records-f4");
    std::fs::write(dir.join("a.txt"), "needle one\nneedle two\n").unwrap();
    std::fs::write(dir.join("b.txt"), "needle three\n").unwrap();
    let mut app = records_app(&dir);

    search_now(&mut app, "needle");
    // 发散到一条 0 匹配的查询：三处匹配都在冻结的记录里，侧栏一条结果都没有。
    search_now(&mut app, "gamma");
    assert!(app.panels.global.engine.results.is_empty());
    app.dock_search_results();
    assert!(app.search_records_list());

    // 旧记录在新搜索前自动折叠着；F4 先全部展开再跳（同侧栏已折叠结果的处理）。
    app.next_result(false);
    let found: Vec<usize> = (app.search_dialog.dock_rows.iter().enumerate())
        .filter(|(_, row)| matches!(row, DockRow::Match(..)))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(found.len(), 3, "展开后三处匹配都在列表里");
    assert_eq!(
        app.search_dialog.dock_cursor, found[0],
        "第一次 F4 落在第一处匹配上"
    );
    app.next_result(false);
    assert_eq!(app.search_dialog.dock_cursor, found[1]);
    app.next_result(false);
    assert_eq!(app.search_dialog.dock_cursor, found[2]);
    // 到头绕回第一处。
    app.next_result(false);
    assert_eq!(app.search_dialog.dock_cursor, found[0]);
    // `⇧F4` 反过来，从第一处绕到最后一处。
    app.next_result(true);
    assert_eq!(app.search_dialog.dock_cursor, found[2]);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 搜索中态的「停止」：取消防抖窗口里还没开始的搜索，已经收到的结果原样留着。
#[test]
fn stop_cancels_a_pending_search_and_keeps_results() {
    let dir = search_folder("search-records-stop");
    std::fs::write(dir.join("a.txt"), "needle\n").unwrap();
    let mut app = records_app(&dir);
    app.open_search_dialog();

    search_now(&mut app, "needle");
    let before = app.search_dialog.hits.len();
    assert!(before > 0);

    // 改了查询但还没到防抖时刻：按「停止」把它取消掉，结果仍是上一次的。
    app.search_dialog.query.set_text("gamma");
    app.search_dialog_changed(false);
    assert!(app.search_dialog.due.is_some());
    // 搜索中态：标题行上的「停止」按钮要画得出来（位置一直留着，见 `DialogParts::stop`）。
    paint(&mut app);
    app.stop_search_dialog();
    assert!(app.search_dialog.due.is_none());
    let later = Instant::now() + crate::app::workspace::global::SEARCH_DELAY * 2;
    app.poll_search_dialog(later);
    assert_eq!(
        app.search_dialog.hits.len(),
        before,
        "取消后仍是上一次的结果"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 「停止」按钮的命中测试：只在记录开关打开、且搜索进行中时点得到，按下分派到
/// `stop_search_dialog`；关着开关时（红线）不占位也点不到。
#[test]
fn stop_button_is_hit_tested_only_while_searching() {
    let dir = search_folder("search-records-stop-hit");
    std::fs::write(dir.join("a.txt"), "needle\n").unwrap();
    let mut app = records_app(&dir);
    app.open_search_dialog();

    // 防抖窗口里（搜索中）：按钮中心点得到「停止」。
    app.search_dialog.query.set_text("needle");
    app.search_dialog_changed(false);
    assert!(app.search_dialog.searching(), "防抖窗口里算搜索中");
    let stop = app.search_dialog_parts().stop;
    let (x, y) = (stop.x + stop.w / 2.0, stop.y + stop.h / 2.0);
    assert_eq!(
        app.search_dialog_part_at(x, y),
        Some(DialogPart::StopSearch),
        "搜索进行中点得到「停止」"
    );
    // 按下分派到停止：还在等的搜索被取消。
    app.press_search_dialog(DialogPart::StopSearch, x, y);
    assert!(app.search_dialog.due.is_none(), "按下后取消还在等的搜索");
    assert!(!app.search_dialog.searching());

    // 非搜索中：同一位置是标题行的空白，点不到「停止」。
    assert_eq!(
        app.search_dialog_part_at(x, y),
        Some(DialogPart::Title),
        "没在搜索时点不到「停止」"
    );

    // 关着开关（红线）：即使搜索中也不占位、点不到。
    app.config.search_records = Some(false);
    app.search_dialog.query.set_text("needle");
    app.search_dialog_changed(false);
    assert!(app.search_dialog.searching());
    let stop = app.search_dialog_parts().stop;
    assert_eq!(stop.w, 0.0, "关开关时「停止」不占位，统计文字仍排到范围");
    assert_ne!(
        app.search_dialog_part_at(x, y),
        Some(DialogPart::StopSearch),
        "关开关时路径零改动"
    );
    app.stop_search_dialog();

    std::fs::remove_dir_all(&dir).unwrap();
}

/// `FocusSearchResults`（N++ 的 F7）：打开或聚焦停靠的「搜索」标签，对话框开着时先关掉；还没有
/// 结果标签、或记录开关关着时（红线）什么都不做。
#[test]
fn focus_search_results_reveals_the_search_tab() {
    use crate::app::Focus;

    let dir = search_folder("search-records-focus");
    std::fs::write(dir.join("a.txt"), "needle\n").unwrap();
    let mut app = records_app(&dir);

    // 一次查找都没停靠过：什么都不做。
    app.focus_search_results();
    assert!(!app.docked_search_shown(), "还没有结果标签");

    search_now(&mut app, "needle");
    app.dock_search_results();
    assert!(app.docked_search_shown());

    // 对话框开着时：先关掉对话框，焦点放进结果列表。
    app.open_search_dialog();
    assert!(app.search_dialog.open);
    app.focus_search_results();
    assert!(!app.search_dialog.open, "先把对话框关掉");
    assert!(app.docked_search_shown());
    assert_eq!(app.focus, Focus::SearchDock, "焦点放进结果列表");

    // 对话框关着时同样聚焦。
    app.set_focus(Focus::Editor);
    app.focus_search_results();
    assert_eq!(app.focus, Focus::SearchDock);

    // 记录开关关着（红线）：什么都不做。
    app.config.search_records = Some(false);
    app.set_focus(Focus::Editor);
    app.focus_search_results();
    assert_eq!(app.focus, Focus::Editor, "关着开关时路径零改动");

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 右键菜单的「全部折叠」「全部展开」作用于活动记录与全部冻结记录（含文件层），「清除全部记录」
/// 只丢冻结的记录并复位折叠，活动结果不动；这三项只在记录开关打开时才列进菜单。
#[test]
fn fold_all_unfold_all_and_clear_records() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, docked_search_menu};

    let with = docked_search_menu(true, true, true, true);
    let fold = |entries: &[MenuEntry], fold: bool| {
        (entries.iter()).any(|entry| {
            matches!(entry, MenuEntry::Item(MenuCommand::FoldSearchRecords(f), _) if *f == fold)
        })
    };
    assert!(fold(&with, true), "开着开关时列出「全部折叠」");
    assert!(fold(&with, false), "开着开关时列出「全部展开」");
    assert!(
        (with.iter())
            .any(|entry| matches!(entry, MenuEntry::Item(MenuCommand::ClearSearchRecords, _))),
        "开着开关时列出「清除全部记录」"
    );
    let without = docked_search_menu(true, true, false, false);
    assert!(
        !fold(&without, true)
            && !fold(&without, false)
            && !(without.iter())
                .any(|entry| matches!(entry, MenuEntry::Item(MenuCommand::ClearSearchRecords, _))),
        "关着开关时右键菜单与现在逐字节相同"
    );

    let dir = search_folder("search-records-fold-all");
    std::fs::write(dir.join("a.txt"), "needle one\nneedle two\n").unwrap();
    std::fs::write(dir.join("b.txt"), "needle three\n").unwrap();
    let mut app = records_app(&dir);

    search_now(&mut app, "needle");
    search_now(&mut app, "gamma");
    search_now(&mut app, "delta");
    assert_eq!(app.search_dialog.frozen.len(), 2);
    app.dock_search_results();

    // 全部折叠：三条记录各只剩一条标题行。
    app.fold_all_records(true);
    let rows = &app.search_dialog.dock_rows;
    assert_eq!(rows.len(), 3, "应当只剩三条标题行：{rows:?}");
    assert!(
        rows.iter().all(|row| matches!(row, DockRow::Record(..))),
        "{rows:?}"
    );

    // 全部展开：文件层的折叠也一并清掉，匹配行全部摊回来。
    app.fold_all_records(false);
    let rows = &app.search_dialog.dock_rows;
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(row, DockRow::Match(..)))
            .count(),
        3
    );
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(row, DockRow::File(..)))
            .count(),
        2
    );

    // 清除全部记录：冻结的两条没了，活动结果（delta，0 匹配）原样留着。
    app.clear_search_records();
    assert!(app.search_dialog.frozen.is_empty());
    assert_eq!(app.search_dialog.query.text(), "delta");
    assert!(app.search_dialog.engine.query().is_some(), "活动结果不动");
    assert!(app.search_dialog.hits.is_empty());
    assert_eq!(app.search_dialog.dock_rows.len(), 1, "只剩活动记录的标题行");

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 「Find All」对齐 N++：用户提交查询的搜索（防抖到点执行的那次）命中>0 就自动关掉浮动对话框
/// （结果进停靠「搜索」标签），0 命中保留对话框；打开对话框带查询、改选项的立即重跑与记录开关
/// 关着时都不关——那些是配置动作，用户还要接着改条件。
#[test]
fn find_all_closes_the_dialog_only_when_it_hits() {
    let later = |app: &mut App| {
        let due = Instant::now() + crate::app::workspace::global::SEARCH_DELAY * 2;
        app.poll_search_dialog(due);
        app.search_dialog.engine.wait();
        app.poll_search_dialog(Instant::now());
    };
    let dir = search_folder("search-records-find-all");
    std::fs::write(dir.join("a.txt"), "needle\n").unwrap();
    let mut app = records_app(&dir);

    // 带查询打开对话框：搜完不关，用户可以在里面改条件（`open_search_dialog_core` 的重跑不算
    // Find All）。
    app.open_search_dialog_with(Some("needle".to_owned()));
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    assert!(app.search_dialog.open, "带查询打开不关窗");
    assert!(!app.search_dialog.hits.is_empty());

    // 改选项（区分大小写）立即重跑：搜完同样不关。
    app.toggle_search_dialog_option(winc_layout::PanelButton::Case);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    assert!(app.search_dialog.open, "改选项不关窗");

    // 用户提交查询：防抖到点执行的这次搜索就是 Find All，命中>0 自动关窗，结果放进停靠的
    // 「搜索」标签。
    app.search_dialog.query.set_text("needle");
    app.search_dialog_changed(false);
    later(&mut app);
    assert!(
        !app.search_dialog.open,
        "命中>0 时自动关闭，结果放进停靠的「搜索」标签"
    );
    assert!(app.docked_search_shown());
    assert!(!app.search_dialog.dock_rows.is_empty());
    // 记录列表与停靠标签的统计行按记录模式画一帧。
    paint(&mut app);

    // 0 命中：对话框留着，让用户改条件。
    app.open_search_dialog();
    assert!(app.search_dialog.open);
    app.search_dialog.query.set_text("zzz-nothing-here");
    app.search_dialog_changed(false);
    later(&mut app);
    assert!(app.search_dialog.open, "0 命中保留对话框");
    assert!(app.search_dialog.hits.is_empty());

    // 记录开关关着：命中>0 也不关。
    app.config.search_records = Some(false);
    app.open_search_dialog();
    app.search_dialog.query.set_text("needle");
    app.search_dialog_changed(false);
    later(&mut app);
    assert!(app.search_dialog.open, "关着开关时路径零改动");

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 记录标题的模式标记：`record_head` 按引擎真正跑过的条件给出普通/正则、区分大小写与全字匹配，
/// 冻结记录读快照里存的选项（标题按 `[模式: 选项]` 拼，见 `draw_record_row`）。
#[test]
fn record_head_carries_the_mode_options() {
    let dir = search_folder("search-records-mode");
    std::fs::write(dir.join("a.txt"), "Needle one\nneedle two\n").unwrap();
    let mut app = records_app(&dir);

    // 区分大小写 + 全字匹配、普通模式搜一次：只命中大写的那处。
    app.search_dialog.case_sensitive = true;
    app.search_dialog.whole_word = true;
    search_now(&mut app, "Needle");
    let head = app.search_dialog.record_head(0).expect("活动记录的标题");
    assert!(!head.regex && head.case_sensitive && head.whole_word);
    assert!(!head.line_filter, "普通记录不带嵌套标记");
    assert_eq!(head.query, "Needle");
    assert_eq!(head.matches, 1, "区分大小写只命中大写的那处");
    // 按记录列表画一帧：标题按 `[普通: 区分大小写/全字匹配]` 拼标记。
    app.dock_search_results();
    paint(&mut app);

    // 换成正则、放开两个选项再发散：上一条的快照保留自己搜索时的选项。
    app.search_dialog.case_sensitive = false;
    app.search_dialog.whole_word = false;
    app.search_dialog.regex = true;
    search_now(&mut app, "ne.dle");
    assert_eq!(app.search_dialog.frozen.len(), 1);
    let old = app.search_dialog.record_head(1).expect("冻结记录的标题");
    assert!(
        !old.regex && old.case_sensitive && old.whole_word,
        "快照保留搜索时的选项"
    );
    let now = app.search_dialog.record_head(0).expect("活动记录的标题");
    assert!(now.regex && !now.case_sensitive && !now.whole_word);
    // 再画一帧：活动记录带 `[正则表达式]`，折叠着的冻结记录带 `[普通: 区分大小写/全字匹配]`。
    paint(&mut app);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// `Delete` 按层级删除：记录行删整条记录（活动记录清其内容），文件行删整个文件分组，匹配行删
/// 这一处；删完重建可见行，标题计数按列出的行算（见 `record_head`），选中与滚动跟着复位。
#[test]
fn delete_removes_records_files_and_matches_by_level() {
    use winit::keyboard::{Key, NamedKey};

    let dir = search_folder("search-records-delete");
    std::fs::write(dir.join("a.txt"), "needle one\nneedle two\n").unwrap();
    std::fs::write(dir.join("b.txt"), "needle three\n").unwrap();
    let mut app = records_app(&dir);

    search_now(&mut app, "needle");
    search_now(&mut app, "gamma");
    app.dock_search_results();
    assert_eq!(app.search_dialog.frozen.len(), 1);
    let delete = |app: &mut App| app.search_records_key(&Key::Named(NamedKey::Delete));

    // 记录行：删掉冻结的 needle 记录，只剩活动记录（gamma，0 匹配）的标题行。
    let row = (app.search_dialog.dock_rows.iter())
        .position(|&row| row == DockRow::Record(1))
        .expect("冻结记录的标题行");
    app.set_dock_cursor(row);
    delete(&mut app);
    assert!(app.search_dialog.frozen.is_empty());
    assert_eq!(app.search_dialog.dock_rows, vec![DockRow::Record(0)]);

    // 活动记录的记录行：清其内容（引擎的条件与结果一起清），标题行也没了；冻结的不受影响。
    delete(&mut app);
    assert!(
        app.search_dialog.engine.query().is_none(),
        "活动记录的内容被清掉"
    );
    assert!(app.search_dialog.dock_rows.is_empty());
    assert!(app.search_dialog.frozen.is_empty());

    // 重新搜一次：活动记录两个文件、三处匹配。
    search_now(&mut app, "needle");
    assert_eq!(app.search_dialog.dock_rows.len(), 1 + 2 + 3);
    let head = app.search_dialog.record_head(0).expect("活动记录的标题");
    assert_eq!((head.files, head.matches), (2, 3));

    // 文件行：删掉 a.txt 的整个分组（两处匹配），标题计数跟着减。
    let file = (0..app.search_dialog.dock_files[0].len())
        .find(|&i| {
            app.search_dialog.dock_files[0][i]
                .relative
                .ends_with("a.txt")
        })
        .expect("a.txt 的文件行");
    let row = (app.search_dialog.dock_rows.iter())
        .position(|&row| row == DockRow::File(0, file))
        .expect("a.txt 文件行的位置");
    app.set_dock_cursor(row);
    delete(&mut app);
    assert_eq!(
        app.search_dialog.dock_rows.len(),
        1 + 1 + 1,
        "标题 + b.txt + 它的一处匹配"
    );
    assert_eq!(app.search_dialog.hits.len(), 1);
    let head = app.search_dialog.record_head(0).expect("活动记录的标题");
    assert_eq!((head.files, head.matches), (1, 1), "标题计数按列出的行算");

    // 匹配行：删掉最后一处，文件组跟着消失，只剩标题行。
    let row = (app.search_dialog.dock_rows.iter())
        .position(|row| matches!(row, DockRow::Match(..)))
        .expect("最后一处匹配的行");
    app.set_dock_cursor(row);
    delete(&mut app);
    assert_eq!(app.search_dialog.dock_rows, vec![DockRow::Record(0)]);
    assert!(app.search_dialog.hits.is_empty());
    let head = app.search_dialog.record_head(0).expect("活动记录的标题");
    assert_eq!((head.files, head.matches), (0, 0));

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 「同一行只显示一条」：摊平层按 (path, line) 去重，同一行的多处命中只留第一处；开关只改显示
/// 的行与文件行计数，标题的搜索统计不合并；关着开关时与现在一样逐条摊开。
#[test]
fn one_entry_per_found_line_merges_same_line_hits() {
    let dir = search_folder("search-records-one-per-line");
    std::fs::write(dir.join("a.txt"), "needle needle\nplain\n").unwrap();
    let mut app = records_app(&dir);
    let count = |app: &App| {
        (app.search_dialog.dock_rows.iter())
            .filter(|row| matches!(row, DockRow::Match(..)))
            .count()
    };

    // 关着开关：同一行的两处命中各占一行。
    search_now(&mut app, "needle");
    assert_eq!(count(&app), 2);

    // 打开开关：只剩一行，文件行的匹配数跟着合并；标题仍是搜索统计的 2。
    app.config.search_one_per_line = Some(true);
    app.refresh_dock_rows();
    assert_eq!(count(&app), 1, "同一行的两处命中合并成一条");
    assert_eq!(app.search_dialog.dock_files[0][0].matches, 1);
    let head = app.search_dialog.record_head(0).expect("活动记录的标题");
    assert_eq!(head.matches, 2, "标题的匹配总数不合并");
    assert_eq!(head.files, 1);
    // 同行其余命中的高亮并进保留的那处（N++ 把后续命中区间 push 进前一条 marking）。
    let row = (app.search_dialog.dock_rows.iter())
        .position(|row| matches!(row, DockRow::Match(..)))
        .expect("合并后唯一的一行");
    let marks = &app.search_dialog.dock_row_marks[row];
    assert_eq!(marks.len(), 2, "两处命中的高亮都并进来了：{marks:?}");
    assert!(
        marks.iter().any(|mark| mark.start == 0),
        "第一处还在：{marks:?}"
    );

    // 冻结的记录同样按开关去重（分组是冻结时算好的，去重在摊平层做）。
    search_now(&mut app, "gamma");
    app.fold_all_records(false);
    assert_eq!(count(&app), 1, "冻结记录里的同命中也合并");

    // 关回去：两行都摊开，合并的高亮不再留着（绘制退回 `Place` 自己的 marks）。
    app.config.search_one_per_line = Some(false);
    app.refresh_dock_rows();
    assert_eq!(count(&app), 2);
    assert!(
        app.search_dialog.dock_row_marks.is_empty(),
        "关着开关时不留合并的高亮"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 「在这些结果中查找」：以右键的冻结记录的 (path, line) 集合过滤当前查询的结果，产出一条带
/// 「[仅限已找到的行]」标记的新记录排在最上面，活动记录与原有记录都不动；菜单在记录开关打开时
/// 才列出这一项，可用与否用灰项区分。
#[test]
fn find_in_these_results_filters_by_found_lines() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, docked_search_menu};

    let dir = search_folder("search-records-nested");
    std::fs::write(dir.join("a.txt"), "needle alpha\nplain\nneedle beta\n").unwrap();
    let mut app = records_app(&dir);

    // 第一次搜 needle 命中第 1、3 行（0 起的第 0、2 行），发散搜 beta 只命中第 3 行。
    search_now(&mut app, "needle");
    search_now(&mut app, "beta");
    assert_eq!(app.search_dialog.frozen.len(), 1);
    assert_eq!(app.search_dialog.hits.len(), 1);
    app.dock_search_results();

    // 菜单：记录开关打开时列出「在这些结果中查找」（可用/灰项），关着开关时与现在逐字节相同。
    assert!(app.find_in_results_available());
    let with = docked_search_menu(true, true, true, true);
    assert!(
        (with.iter()).any(|entry| matches!(
            entry,
            MenuEntry::Item(MenuCommand::FindInSearchResults, true)
        )),
        "可用时列出可用的「在这些结果中查找」"
    );
    let greyed = docked_search_menu(true, true, true, false);
    assert!(
        (greyed.iter()).any(|entry| matches!(
            entry,
            MenuEntry::Item(MenuCommand::FindInSearchResults, false)
        )),
        "不可用时列出但灰着"
    );
    let off = docked_search_menu(true, true, false, false);
    assert!(
        !(off.iter())
            .any(|entry| matches!(entry, MenuEntry::Item(MenuCommand::FindInSearchResults, _))),
        "关着开关时右键菜单与现在逐字节相同"
    );

    // 右键冻结的 needle 记录：过滤集合是它的两行，当前查询 beta 只与第 3 行重合 → 新记录只有
    // 那一处，带嵌套标记，排在最上面。
    let row = (app.search_dialog.dock_rows.iter())
        .position(|&row| row == DockRow::Record(1))
        .expect("冻结记录的标题行");
    app.run_docked_search_command(MenuCommand::FindInSearchResults, row);
    assert_eq!(app.search_dialog.frozen.len(), 2);
    let nested = &app.search_dialog.frozen[0];
    assert!(nested.line_filter, "新记录带「[仅限已找到的行]」标记");
    assert_eq!(nested.query, "beta");
    assert_eq!(nested.places().len(), 1, "只留与 needle 重合的那一行");
    assert_eq!(nested.places()[0].line, 2, "第 3 行（0 起的第 2 行）");
    assert_eq!((nested.files, nested.matches), (1, 1));
    assert!(!nested.collapsed, "新记录排在最上面且展开");
    // 标题信息从快照读出嵌套标记。
    let head = app.search_dialog.record_head(1).expect("新记录的标题");
    assert!(head.line_filter);
    // 活动记录与原来的冻结记录都不动。
    assert_eq!(app.search_dialog.frozen[1].query, "needle");
    assert!(
        app.search_dialog
            .engine
            .query()
            .is_some_and(|query| query.text == "beta"),
        "活动记录不动"
    );
    assert!(
        app.search_dialog.dock_rows.contains(&DockRow::Record(0)),
        "活动记录的标题行还在"
    );
    // 画一帧：嵌套记录的标题带「[仅限已找到的行]」。
    paint(&mut app);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 冻结记录的匹配行按摊平下标取到自己那一处（行号、原文、高亮）：不串到相邻文件，最后一档也
/// 取得到（`row_draw` 的二分曾把「起点 ≤ m」的文件数直接当文件下标用，非末档串行、末档取空）。
#[test]
fn frozen_match_rows_draw_their_own_place() {
    let dir = search_folder("search-records-row-draw");
    std::fs::write(dir.join("a.txt"), "needle one\n").unwrap();
    std::fs::write(dir.join("b.txt"), "needle two\n").unwrap();
    let mut app = records_app(&dir);
    search_now(&mut app, "needle");
    search_now(&mut app, "gamma");
    app.fold_all_records(false);

    let draws: Vec<(usize, String, Vec<std::ops::Range<usize>>)> =
        (app.search_dialog.dock_rows.iter())
            .filter(|row| matches!(row, DockRow::Match(1, ..)))
            .map(|&row| {
                app.search_dialog
                    .row_draw(row)
                    .expect("冻结记录的匹配行取得到自己那一处")
            })
            .collect();
    let texts: Vec<&str> = (draws.iter())
        .map(|(_, preview, _)| preview.as_str())
        .collect();
    assert_eq!(texts, ["needle one", "needle two"], "各取自己文件的原文");
    assert_eq!(draws[0].0, 0, "行号取自己那一处");
    assert_eq!(draws[1].0, 0);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 浮动查找对话框中直接提供「复制全部匹配行」和「在编辑器中打开结果」按钮，无需先停靠到底部。
#[test]
fn floating_search_dialog_exposes_copy_all_and_open_in_editor_buttons() {
    use crate::app::workspace::search_dialog::DialogPart;

    let dir = search_folder("search-dialog-export");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("config");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    paint(&mut app);

    let parts = app.search_dialog_parts();
    assert_eq!(
        app.search_dialog_part_at(
            parts.copy_all.x + parts.copy_all.w / 2.0,
            parts.copy_all.y + parts.copy_all.h / 2.0,
        ),
        Some(DialogPart::CopyAll)
    );
    assert_eq!(
        app.search_dialog_part_at(
            parts.open_in_editor.x + parts.open_in_editor.w / 2.0,
            parts.open_in_editor.y + parts.open_in_editor.h / 2.0,
        ),
        Some(DialogPart::OpenInEditor)
    );

    // 点击「在编辑器中打开结果」：关闭对话框并打开整理好的搜索结果标签页。
    app.press_search_dialog(
        DialogPart::OpenInEditor,
        parts.open_in_editor.x + 1.0,
        parts.open_in_editor.y + 1.0,
    );
    assert!(!app.search_dialog.open);
    let active = app.editor.active().expect("results tab should be active");
    assert!(active.path.is_none());
    let text = active.text_range(0, usize::MAX).unwrap();
    assert!(text.contains("config"));
    std::fs::remove_dir_all(&dir).unwrap();
}
