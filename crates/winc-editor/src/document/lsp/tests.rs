//! 文档增量同步、全文重载及诊断位置跟踪的测试。

use super::*;
use crate::{Command, DocumentId, Encoding};
use winc_core::Selection;
use winc_core::text::EditBuffer;
use winc_lsp::{Position, Severity};

/// 测试中服务器的标识。
const SERVER: u64 = 1;

/// 创建含给定文本和本机路径的测试文档。
fn document(text: &str) -> Document {
    let mut doc = Document::from_text(DocumentId(1), text);
    doc.path = Some(std::env::current_dir().unwrap().join("test.rs"));
    doc
}

/// 取走并重放增量改动，确认独立的文本副本与文档一致。
fn apply_changes(doc: &mut Document, shadow: &mut Rope, encoding: PositionEncoding) -> Vec<Change> {
    let Some(DocumentChanges::Incremental(changes)) = doc.drain_lsp_changes(SERVER) else {
        panic!("expected incremental changes");
    };
    for change in &changes {
        let range = encoding.char_range(shadow, change.range).unwrap();
        shadow.replace(range.start, range.len(), &change.text);
    }
    assert_eq!(doc.text.rope(), Some(&*shadow));
    assert!(doc.drain_lsp_changes(SERVER).is_none());
    changes
}

/// 验证多光标替换及撤销、重做均可按 UTF-16 在副本上重放。
#[test]
fn multi_cursor_edits_undo_and_redo_keep_a_utf16_shadow_in_sync() {
    let initial = "中🙂a\r\n文🦀b\r\n尾";
    let mut doc = document(initial);
    let encoding = PositionEncoding::Utf16;
    let mut shadow = doc
        .attach_lsp(SERVER, encoding, SyncKind::Incremental)
        .unwrap();
    doc.set_selections(vec![Selection::new(1, 2), Selection::new(6, 7)], 1);
    doc.execute(Command::Insert("新🙂".into()), 10, 4);
    let changes = apply_changes(&mut doc, &mut shadow, encoding);
    assert_eq!(changes.len(), 2);
    for change in changes {
        assert_eq!(change.range.start.character, 1);
        assert_eq!(change.range.end.character, 3);
    }
    assert_eq!(shadow, "中新🙂a\r\n文新🙂b\r\n尾");
    doc.execute(Command::Undo, 10, 4);
    apply_changes(&mut doc, &mut shadow, encoding);
    assert_eq!(shadow, initial);
    doc.execute(Command::Redo, 10, 4);
    apply_changes(&mut doc, &mut shadow, encoding);
    assert_eq!(shadow, "中新🙂a\r\n文新🙂b\r\n尾");
}

/// 验证连续改动的 UTF-32 坐标各自取自该次改动之前的文本。
#[test]
fn consecutive_utf32_edits_use_each_intermediate_text() {
    let mut doc = document("🙂a\r\n中");
    let encoding = PositionEncoding::Utf32;
    let mut shadow = doc
        .attach_lsp(SERVER, encoding, SyncKind::Incremental)
        .unwrap();
    doc.selection = Selection::point(1);
    doc.execute(Command::Insert("语".into()), 10, 4);
    doc.execute(Command::Insert("🙂".into()), 10, 4);
    let changes = apply_changes(&mut doc, &mut shadow, encoding);
    assert_eq!(
        changes[0].range.start,
        Position {
            line: 0,
            character: 1
        }
    );
    assert_eq!(
        changes[1].range.start,
        Position {
            line: 0,
            character: 2
        }
    );
    assert_eq!(shadow, "🙂语🙂a\r\n中");
}

/// 验证插入使用同一个 UTF-16 起止位置，并可在副本上重放。
#[test]
fn utf16_insertion_emits_identical_endpoints_after_a_surrogate_pair() {
    let mut doc = document("a\r\n🙂文z");
    let encoding = PositionEncoding::Utf16;
    let mut shadow = doc
        .attach_lsp(SERVER, encoding, SyncKind::Incremental)
        .unwrap();
    doc.selection = Selection::point(5);
    doc.execute(Command::Insert("字".into()), 10, 4);
    let position = Position {
        line: 1,
        character: 3,
    };
    assert_eq!(
        apply_changes(&mut doc, &mut shadow, encoding),
        [Change {
            range: winc_lsp::Range {
                start: position,
                end: position,
            },
            text: "字".into(),
        }]
    );
    assert_eq!(shadow, "a\r\n🙂文字z");
}

/// 验证全文同步和跨 CRLF 内部边界的编辑均返回当前快照。
#[test]
fn full_sync_and_crlf_boundary_fallback_use_current_snapshot() {
    let mut doc = document("a\r\nb");
    let encoding = PositionEncoding::Utf16;
    let original = doc
        .attach_lsp(SERVER, encoding, SyncKind::Incremental)
        .unwrap();
    let selection = Selection::point(2);
    let change = winc_core::Change {
        start: 2,
        removed: String::new(),
        inserted: "新".into(),
    };
    doc.apply(winc_core::Transaction::new(
        vec![change],
        selection,
        selection,
        winc_core::EditKind::Typing,
    ));
    let Some(DocumentChanges::Full(text)) = doc.drain_lsp_changes(SERVER) else {
        panic!("expected a full snapshot");
    };
    assert_eq!(text, "a\r新\nb");
    assert_eq!(original, "a\r\nb");

    doc.attach_lsp(SERVER, encoding, SyncKind::Full).unwrap();
    doc.selection = Selection::point(0);
    doc.execute(Command::Insert("头".into()), 10, 4);
    let Some(DocumentChanges::Full(text)) = doc.drain_lsp_changes(SERVER) else {
        panic!("expected full synchronisation");
    };
    assert_eq!(text, "头a\r新\nb");
    assert!(doc.drain_lsp_changes(SERVER).is_none());
    doc.detach_lsp(SERVER);
    doc.execute(Command::Insert("x".into()), 10, 4);
    assert!(doc.drain_lsp_changes(SERVER).is_none());
}

/// 验证重读磁盘内容后以全文替换待发送的改动，并清除旧版本的诊断。
#[test]
fn reload_supersedes_pending_edits_and_diagnostics() {
    let dir = crate::test_util::scratch("lsp-reload");
    let path = dir.join("test.rs");
    std::fs::write(&path, "🙂old\r\n").unwrap();
    let mut doc = document("🙂old\r\n");
    doc.path = Some(path.clone());
    doc.attach_lsp(SERVER, PositionEncoding::Utf16, SyncKind::Incremental)
        .unwrap();
    doc.execute(Command::Insert("edit".into()), 10, 4);
    let previous = doc.revision;
    assert!(doc.set_lsp_diagnostics(SERVER, previous, vec![item(0, 0, 0, 4, "old")]));
    std::fs::write(&path, "新🙂\r\n").unwrap();
    doc.reopen_with_encoding(Encoding::Utf8).unwrap();
    let Some(DocumentChanges::Full(text)) = doc.drain_lsp_changes(SERVER) else {
        panic!("expected a reload snapshot");
    };
    assert_eq!(text, "新🙂\r\n");
    assert_eq!(doc.lsp_diagnostics(0..3).count(), 0);
    assert!(!doc.set_lsp_diagnostics(SERVER, previous, Vec::new()));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 构造带指定范围和说明的警告。
fn item(line: usize, start: usize, last: usize, end: usize, message: &str) -> Diagnostic {
    Diagnostic {
        range: winc_lsp::Range {
            start: Position {
                line,
                character: start,
            },
            end: Position {
                line: last,
                character: end,
            },
        },
        severity: Some(Severity::Warning),
        message: message.into(),
        source: None,
        code: None,
        tags: Default::default(),
    }
}

/// 验证诊断随编辑移动，可见行查询包含跨行范围及文档末尾的空范围。
#[test]
fn diagnostics_shift_and_visible_queries_keep_overlapping_and_empty_ranges() {
    let mut doc = document("🙂a\r\n中文\r\nend");
    doc.attach_lsp(SERVER, PositionEncoding::Utf16, SyncKind::Incremental)
        .unwrap();
    let rev = doc.revision;
    assert!(doc.set_lsp_diagnostics(
        SERVER,
        rev,
        vec![
            item(2, 3, 2, 3, "eof"),
            item(1, 0, 1, 2, "middle"),
            item(0, 2, 2, 1, "spans"),
            item(0, 0, 0, 2, "first"),
            item(0, 1, 0, 2, "invalid"),
        ]
    ));
    let visible = |doc: &Document, lines| {
        doc.lsp_diagnostics(lines)
            .map(|(range, item)| (range, item.message.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        visible(&doc, 1..2),
        [(1..9, "spans".into()), (4..6, "middle".into())]
    );
    assert_eq!(
        visible(&doc, 2..3),
        [(1..9, "spans".into()), (11..11, "eof".into())]
    );
    assert!(visible(&doc, 3..4).is_empty());

    doc.selection = Selection::point(0);
    doc.execute(Command::Insert("前".into()), 10, 4);
    assert!(!doc.set_lsp_diagnostics(SERVER, rev, Vec::new()));
    assert_eq!(
        visible(&doc, 1..2),
        [(2..10, "spans".into()), (5..7, "middle".into())]
    );
    doc.selection = Selection::new(4, 10);
    doc.execute(Command::Backspace { word: false }, 10, 4);
    assert_eq!(doc.text.rope().unwrap(), &Rope::from_str("前🙂a\rnd"));
    assert_eq!(
        visible(&doc, 1..2),
        [(4..4, "middle".into()), (6..6, "eof".into())]
    );
    assert_eq!(
        visible(&doc, 0..1),
        [(1..2, "first".into()), (2..4, "spans".into())]
    );
}

/// 比较端点索引和逐项移动的结果，覆盖多次交叠编辑及范围查询。
#[test]
fn diagnostic_endpoint_index_matches_sequential_shifts() {
    let mut expected: Vec<_> = (0..170)
        .map(|i| {
            let start = i * 3 % 113;
            (start..start + (i * 17 % 33), i.to_string())
        })
        .collect();
    expected.sort_by_key(|(range, _)| range.start);
    let mut diagnostics = Diagnostics::new(
        expected
            .iter()
            .map(|(range, message)| (range.clone(), item(0, 0, 0, 0, message), SERVER)),
    );
    for (start, end, replacement) in [
        (0, 0, "abc"),
        (18, 47, ""),
        (19, 19, "文🙂"),
        (20, 29, "短"),
        (1, 32, ""),
        (0, 0, "head"),
    ] {
        diagnostics.edit(start, end, replacement);
        let delta = replacement.chars().count() as isize - (end - start) as isize;
        let shift = |point: usize| {
            if point < start {
                point
            } else if point < end {
                start
            } else {
                point.saturating_add_signed(delta)
            }
        };
        for (range, _) in &mut expected {
            *range = shift(range.start)..shift(range.end);
        }
        for from in (0..130).step_by(7) {
            let to = from + 5;
            let actual: Vec<_> = diagnostics
                .intersect(from, to, false)
                .map(|(range, item)| (range, &item.message))
                .collect();
            let expected: Vec<_> = expected
                .iter()
                .filter(|(range, _)| {
                    range.start < to
                        && (range.end > from || (range.is_empty() && range.start == from))
                })
                .map(|(range, message)| (range.clone(), message))
                .collect();
            assert_eq!(actual, expected);
        }
    }
}

/// 返回不经缓存、由当前诊断直接统计的错误和警告所在行。
fn fresh_problem_lines(doc: &Document) -> ProblemLines {
    let text = doc.text.rope().unwrap();
    ProblemLines::collect(text, doc.lsp_diagnostics(0..usize::MAX))
}

/// 验证缓存的问题行按级别分组、同行取最严重一级、不含信息和提示，并在编辑后与直接统计的
/// 结果一致。
#[test]
fn problem_lines_cache_matches_a_fresh_count_after_edits() {
    let mut doc = document("a\r\nb\nc\nd\ne\n");
    doc.attach_lsp(SERVER, PositionEncoding::Utf16, SyncKind::Incremental)
        .unwrap();
    let with = |severity, line| Diagnostic {
        severity,
        ..item(line, 0, line, 1, "x")
    };
    let items = vec![
        with(Some(Severity::Warning), 0),
        with(Some(Severity::Error), 0),
        with(None, 1),
        with(Some(Severity::Information), 2),
        with(Some(Severity::Hint), 3),
        with(Some(Severity::Information), 4),
        with(Some(Severity::Warning), 4),
    ];
    assert!(doc.set_lsp_diagnostics(SERVER, doc.revision, items));
    let lines = doc.lsp_problem_lines().unwrap();
    assert_eq!(lines.errors, [0]);
    assert_eq!(lines.warnings, [1, 4]);

    // 行内修改、插入换行、删除跨行内容、拆开和合并 CRLF 之后，缓存与直接统计一致。
    let edits: [(usize, usize, &str); 5] = [
        (4, 4, "xy"),
        (3, 3, "\n\n"),
        (2, 6, ""),
        (1, 1, "z"),
        (1, 2, ""),
    ];
    for (from, to, text) in edits {
        doc.selection = Selection::new(from, to);
        if text.is_empty() {
            doc.execute(Command::Backspace { word: false }, 10, 4);
        } else {
            doc.execute(Command::Insert(text.into()), 10, 4);
        }
        assert_eq!(
            doc.lsp_problem_lines().unwrap(),
            &fresh_problem_lines(&doc),
            "{:?}",
            doc.text.rope()
        );
    }
    doc.detach_lsp(SERVER);
    assert!(doc.lsp_problem_lines().is_none());
}

/// 验证两个服务器各按自己的编码收到改动，诊断合并查询，替换或解除一个服务器不影响另一个。
#[test]
fn servers_sync_and_publish_diagnostics_independently() {
    let mut doc = document("🙂a\nb");
    let other = SERVER + 1;
    let mut utf16 = doc
        .attach_lsp(SERVER, PositionEncoding::Utf16, SyncKind::Incremental)
        .unwrap();
    doc.attach_lsp(other, PositionEncoding::Utf32, SyncKind::Full)
        .unwrap();
    doc.selection = Selection::point(1);
    doc.execute(Command::Insert("文".into()), 10, 4);
    let changes = apply_changes(&mut doc, &mut utf16, PositionEncoding::Utf16);
    assert_eq!(changes[0].range.start.character, 2);
    let Some(DocumentChanges::Full(text)) = doc.drain_lsp_changes(other) else {
        panic!("expected full synchronisation for the second server");
    };
    assert_eq!(text, "🙂文a\nb");

    let messages = |doc: &Document| {
        let items = doc
            .lsp_diagnostics(0..2)
            .map(|(range, item)| (range, item.message.clone()));
        items.collect::<Vec<_>>()
    };
    let rev = doc.revision;
    assert!(doc.set_lsp_diagnostics(SERVER, rev, vec![item(0, 2, 0, 3, "a")]));
    assert!(doc.set_lsp_diagnostics(other, rev, vec![item(1, 0, 1, 1, "b")]));
    assert_eq!(messages(&doc), [(1..2, "a".into()), (4..5, "b".into())]);
    assert!(doc.set_lsp_diagnostics(other, rev, vec![item(0, 0, 0, 1, "c")]));
    assert_eq!(messages(&doc), [(0..1, "c".into()), (1..2, "a".into())]);

    doc.detach_lsp(other);
    assert!(doc.lsp_attached() && !doc.lsp_attached_to(other));
    assert_eq!(messages(&doc), [(1..2, "a".into())]);
    doc.detach_lsp(SERVER);
    assert!(!doc.lsp_attached());
}

/// 验证运行命令的诊断不创建语言服务器的状态，随编辑移动，与服务器诊断按起点合并，服务器报告了
/// 同一行时让位，该行被改动时移除。
#[test]
fn run_diagnostics_stay_apart_from_language_servers() {
    let mut doc = document("ab\ncd\nef");
    assert!(doc.set_run_diagnostics(7, vec![item(1, 1, 1, 2, "run")]));
    assert!(!doc.lsp_attached() && doc.has_diagnostics());
    let messages = |doc: &Document| {
        let items = (doc.diagnostics(0..9)).map(|(range, item)| (range, item.message.clone()));
        items.collect::<Vec<_>>()
    };
    assert_eq!(messages(&doc), [(4..5, "run".into())]);

    doc.attach_lsp(SERVER, PositionEncoding::Utf32, SyncKind::Full)
        .unwrap();
    assert!(doc.set_lsp_diagnostics(SERVER, doc.revision, vec![item(2, 0, 2, 1, "lsp")]));
    // 在行首插入整行不改变各行的内容。
    doc.selection = Selection::point(0);
    doc.execute(Command::Insert("x\n".into()), 10, 4);
    assert_eq!(messages(&doc), [(6..7, "run".into()), (8..9, "lsp".into())]);

    assert!(doc.set_lsp_diagnostics(SERVER, doc.revision, vec![item(2, 0, 2, 1, "same")]));
    assert_eq!(messages(&doc), [(5..6, "same".into())]);
    let marks = |doc: &Document| {
        let lines = doc
            .problem_lines()
            .map(|p| p.errors.len() + p.warnings.len());
        lines.sum::<usize>()
    };
    assert_eq!(marks(&doc), 1);
    doc.detach_all_lsp();
    assert_eq!(messages(&doc), [(6..7, "run".into())]);

    // 在行尾换行不改变该行；改动该行才移除。
    doc.selection = Selection::point(7);
    doc.execute(Command::Insert("\n".into()), 10, 4);
    assert_eq!(messages(&doc).len(), 1);
    doc.selection = Selection::point(5);
    doc.execute(Command::Insert("y".into()), 10, 4);
    assert!(messages(&doc).is_empty());
}

/// 验证同一服务器发布的和拉取的诊断分开替换，结果标识与拉取的诊断一同清除。
#[test]
fn published_and_pulled_diagnostics_replace_only_their_own() {
    let mut doc = document("ab\ncd");
    doc.attach_lsp(SERVER, PositionEncoding::Utf32, SyncKind::Full)
        .unwrap();
    let rev = doc.revision;
    let id = Some("r1".to_owned());
    assert!(doc.set_lsp_diagnostics(SERVER, rev, vec![item(0, 0, 0, 1, "published")]));
    assert!(doc.set_pulled_diagnostics(SERVER, rev, id, vec![item(1, 0, 1, 1, "pulled")]));
    assert_eq!(doc.lsp_diagnostics(0..2).count(), 2);
    assert!(doc.set_pulled_diagnostics(SERVER, rev, Some("r2".into()), Vec::new()));
    let left: Vec<_> = (doc.lsp_diagnostics(0..2))
        .map(|(_, item)| item.message.as_str())
        .collect();
    assert_eq!(left, ["published"]);
    assert_eq!(doc.pulled_result_id(SERVER), Some("r2"));
    doc.reset_lsp_text();
    assert_eq!(doc.pulled_result_id(SERVER), None);
}
