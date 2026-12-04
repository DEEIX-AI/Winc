//! LaTeX 专注模式分段的测试。

use super::*;

#[test]
fn focus_covers_paragraphs_items_and_table_rows() {
    let sample = concat!(
        "% !TeX root = main.tex\n",          // 0
        "\\section{引言}\n",                 // 1
        "\\label{sec:intro}\n",              // 2
        "\n",                                // 3
        "第一行正文，\n",                    // 4
        "\\emph{强调}开头的第二行。\n",      // 5
        "\\begin{enumerate}\n",              // 6
        "  \\item 第一项\n",                 // 7
        "    第一项的续行\n",                // 8
        "  \\item 第二项\n",                 // 9
        "\\end{enumerate}\n",                // 10
        "\\begin{tabular}{ll}\n",            // 11
        "  \\toprule\n",                     // 12
        "  A & B \\\\\n",                    // 13
        "  C &\n",                           // 14
        "  D \\\\[4pt] % 注释\n",            // 15
        "  50\\% & 60\\% % 注释里的 \\\\\n", // 16
        "  \\bottomrule\n",                  // 17
    );
    let rope = ropey::Rope::from_str(sample);
    // 光标所在的行，专注的首行和末行。
    let cases = [
        (0, (0, 0)),
        (1, (1, 1)),
        (2, (2, 2)),
        (3, (3, 3)),
        (4, (4, 5)),
        (5, (4, 5)),
        (6, (6, 6)),
        (7, (7, 8)),
        (8, (7, 8)),
        (9, (9, 9)),
        (13, (13, 13)),
        (14, (14, 15)),
        (15, (14, 15)),
        (16, (16, 16)),
    ];
    for (line, range) in cases {
        let at = rope.line_to_char(line);
        assert_eq!(paragraph_lines(&rope, at), range, "第 {line} 行");
    }
}
