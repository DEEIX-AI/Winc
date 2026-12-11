//! 块识别与折叠范围的测试：缩进分块、Markdown 标题分节、粘滞滚动的固定行与结果复用。

use ropey::Rope;

use super::*;

fn language(file: &str) -> &'static Language {
    winc_syntax::detect(file)
}

/// 不复用上一次的结果、不考虑字符串，返回固定的块（最多 5 层，Tab 宽度 4 列）。
fn pin(
    text: &impl Lines,
    language: &Language,
    rows: &[usize],
    partial: bool,
    mut quoted: impl FnMut(usize) -> bool,
) -> Vec<Scope> {
    sticky(
        text,
        language,
        rows,
        partial,
        5,
        4,
        &mut quoted,
        &mut Vec::new(),
    )
}

fn shown(text: &str, file: &str, first: usize) -> Vec<(usize, Option<usize>)> {
    let rope = Rope::from_str(text);
    let rows: Vec<usize> = (first..first + 6).collect();
    pin(&rope, language(file), &rows, false, |_| false)
        .iter()
        .map(|s| (s.start, s.end))
        .collect()
}

const PYTHON: &str = "\
import os

class A:
    # 注释
    def f(self):
        if x:
            a()

            b()
        return 1

    def g(self):
        pass
";

/// 复用上一次的结果与每次从头计算的结果相同：在真实文件中依次向下滚动、向上滚动，
/// 以及按固定步长跳转。
#[test]
fn reusing_earlier_results_changes_nothing() {
    let files = [
        (
            "a.rs",
            include_str!("../../../../winc-app/src/view/editor.rs"),
        ),
        ("a.md", include_str!("sections.md")),
        ("a.py", PYTHON),
    ];
    for (file, text) in files {
        // 对照的结果每一步都从文件开头算起，耗时随行数平方增长，因此只取前 120 行。
        let end = text
            .match_indices('\n')
            .nth(119)
            .map_or(text.len(), |(i, _)| i + 1);
        let rope = Rope::from_str(&text[..end]);
        let lang = language(file);
        let lines = rope.len_lines();
        let mut tops: Vec<usize> = (0..lines).collect();
        tops.extend((0..lines).rev());
        tops.extend((0..lines / 4).map(|i| i * 7919 % lines));
        let mut memo = Vec::new();
        for (i, &top) in tops.iter().enumerate() {
            // 每三次中有一次，屏幕行之间夹着折叠隐藏的行。
            let rows: Vec<usize> = if i % 3 == 0 {
                vec![top, top + 1, top + 9, top + 10, top + 11, top + 12]
            } else {
                (top..top + 6).collect()
            };
            let partial = i % 2 == 0;
            let mut quoted = |_| false;
            let reused = sticky(&rope, lang, &rows, partial, 5, 4, &mut quoted, &mut memo);
            let fresh = pin(&rope, lang, &rows, partial, |_| false);
            assert_eq!(reused, fresh, "{file} 第 {top} 行");
        }
    }
}

#[test]
fn lines_inside_strings_are_not_code() {
    // 顶格书写的多行字符串既不是块的开头，也不会让外层的块提前结束。
    let py = "def f():\n    q = \"\"\"\nSELECT 1\n\"\"\"\n    a()\n    b()\n";
    let quoted = |l: usize| l == 2 || l == 3;
    let rope = Rope::from_str(py);
    let scopes = pin(&rope, language("a.py"), &[4, 5, 6], false, quoted);
    assert_eq!(
        scopes.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(),
        [(0, Some(5))]
    );
    assert_eq!(
        depth(&rope, language("a.py"), 5, 4, &mut { quoted }, &[]),
        1
    );
    // 不知道哪些行在字符串内时，字符串的最后一行会被误当成块的开头。
    assert_eq!(shown(py, "a.py", 4), [(3, Some(5))]);
}

fn folds(text: &str, file: &str) -> Vec<(usize, usize, usize)> {
    let rope = Rope::from_str(text);
    fold_ranges(&rope, language(file), 4, &mut |_| false)
        .iter()
        .map(|r| (r.start, r.end, r.level))
        .collect()
}

#[test]
fn fold_ranges_follow_indentation() {
    // class 到最后一行有内容的行；方法之间的空行不算在前一个方法里；if 在第三层。
    assert_eq!(
        folds(PYTHON, "a.py"),
        [(2, 12, 1), (4, 9, 2), (5, 8, 3), (11, 12, 2)]
    );
    // `}` 留在外面；顶格的 `#ifdef` 不截断函数。
    let c = "void f() {\n    a();\n#ifdef X\n    b();\n#endif\n}\n";
    assert_eq!(folds(c, "a.c"), [(0, 3, 1)]);
    // 注释不开新块：注释下面缩进更深的行不让注释变成一块。
    let rust = "fn f() {\n    // a\n        x();\n}\n";
    assert_eq!(folds(rust, "a.rs"), [(0, 2, 1)]);
    for line in 0..4 {
        let rope = Rope::from_str(rust);
        let starts = starts_block(&rope, language("a.rs"), line, 4, &mut |_| false);
        assert_eq!(starts, line == 0, "第 {line} 行");
    }
    // 字符串内顶格的行不会结束块。
    let py = "def f():\n    q = \"\"\"\nSELECT\n\"\"\"\n    a()\n";
    let rope = Rope::from_str(py);
    let ranges = fold_ranges(&rope, language("a.py"), 4, &mut |l| l == 2 || l == 3);
    assert_eq!(
        ranges,
        [FoldRange {
            start: 0,
            end: 4,
            level: 1
        }]
    );
}

#[test]
fn ends_far_below_are_not_looked_for() {
    // 块很长、末尾超出向下查找范围时，不返回块的末尾。
    let mut text = String::from("fn f() {\n");
    for _ in 0..500 {
        text.push_str("    x();\n");
    }
    text.push_str("}\n");
    let rope = Rope::from_str(&text);
    let scopes = pin(&rope, language("a.rs"), &[10, 11], false, |_| false);
    assert_eq!(
        scopes,
        [Scope {
            start: 0,
            end: None,
            last_row: None,
        }]
    );
    let scopes = pin(&rope, language("a.rs"), &[480, 481], false, |_| false);
    assert_eq!(scopes[0].end, Some(500));
}

#[test]
fn component_blocks_fold_between_their_tags() {
    // 脚本和样式里的代码不缩进：按标签折叠；样式里按缩进找到的块在它里面一层。
    let vue = "<template>\n  <div/>\n</template>\n\n<script setup>\nimport a from 'a'\nconst b = 1\n\
        </script>\n\n<style>\n.a {\n  color: red;\n}\n</style>\n";
    assert_eq!(
        folds(vue, "a.vue"),
        [(0, 1, 1), (4, 6, 1), (9, 12, 1), (10, 11, 2)]
    );
    let rope = Rope::from_str(vue);
    let starts = |line| starts_block(&rope, language("a.vue"), line, 4, &mut |_| false);
    assert!(starts(4) && starts(9));
    // 其他语言里顶格的 `<script>` 不是块。
    assert!(folds("<script>\nlet a;\n</script>\n", "a.txt").is_empty());
    assert_eq!(folds("<script>\nlet a;\n</script>\n", "a.vue"), [(0, 1, 1)]);
}
