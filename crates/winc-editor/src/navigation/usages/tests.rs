//! `usages` 模块的测试：名字的边界、注释与字符串、无关语言、其他同名定义、大小写、局部变量的
//! 出现位置。

use super::*;

/// 返回 `file` 语言中查找 `name` 时，`text` 里各处出现是否算用法：（行号，列号，是否算）。
fn judge(origin: &str, file: &str, name: &str, text: &str) -> Vec<(usize, usize, bool)> {
    let filter = Filter::new(name, winc_syntax::detect(origin)).unwrap();
    let rope = Rope::from_str(text);
    let found = filter.occurrences(&rope);
    let keep = filter.usages(winc_syntax::detect(file), &rope, &found);
    assert_eq!(keep.len(), found.len(), "{file} ({name}): {text:?}");
    found
        .into_iter()
        .zip(keep)
        .map(|((line, col), keep)| (line, col, keep))
        .collect()
}

#[test]
fn comments_strings_and_other_definitions_are_not_usages() {
    let text = "struct Item0 {}\n// Item0 is old\n/* Item0\n   Item0 */\nlet s = \"Item0\";\nfn f(x: Item0) {}\n";
    assert_eq!(
        judge("a.rs", "b.rs", "Item0", text),
        [
            (0, 7, false),
            (1, 3, false),
            (2, 3, false),
            (3, 3, false),
            (4, 9, false),
            (5, 8, true),
        ]
    );
}

#[test]
fn c_macro_invocations_with_blocks_are_usages() {
    let text = "#define each_index(i, n) for (int i = 0; i < (n); ++i)\n\
                int sum_indexes(void) {\n    each_index(i, 3) { }\n}\n";
    assert_eq!(
        judge("loop.h", "main.c", "each_index", text),
        [(0, 8, false), (2, 4, true)]
    );
}

#[test]
fn unrelated_languages_are_skipped() {
    let filter = Filter::new("helper", winc_syntax::detect("a.ts")).unwrap();
    let rope = Rope::from_str("x = helper() + 1\n");
    for (file, expected) in [
        ("b.js", true),
        ("App.vue", true),
        ("README.md", false),
        ("data.json", false),
        ("x.py", false),
    ] {
        let language = winc_syntax::detect(file);
        assert_eq!(
            filter.usages(language, &rope, &[(0, 4)]),
            [expected],
            "{file}"
        );
    }
    // C 与 C++ 互相引用。
    let filter = Filter::new("run", winc_syntax::detect("a.h")).unwrap();
    assert_eq!(
        filter.usages(
            winc_syntax::detect("b.cpp"),
            &Rope::from_str("run();"),
            &[(0, 0)]
        ),
        [true]
    );
}

#[test]
fn names_follow_the_language() {
    // CSS 类名含 `-`：`my-class-x` 中的 `my-class` 不算；HTML 属性值中的类名算。
    let text = "<div class=\"my-class my-class-x\"></div>\n";
    let filter = Filter::new("my-class", winc_syntax::detect("a.css")).unwrap();
    let rope = Rope::from_str(text);
    let found = filter.occurrences(&rope);
    assert_eq!(found, [(0, 12)]);
    assert_eq!(
        filter.usages(winc_syntax::detect("a.html"), &rope, &found),
        [true]
    );

    // Ruby 的 `valid?` 与 `valid` 是两个名字；PHP 的 `$total` 与函数 `total` 是两个名字。
    assert_eq!(
        judge("a.rb", "a.rb", "valid", "valid? || valid\n"),
        [(0, 10, true)]
    );
    assert_eq!(
        judge("a.php", "a.php", "$total", "$total = total($total);\n"),
        [(0, 0, false), (0, 15, true)]
    );
}

#[test]
fn case_insensitive_languages() {
    // SQL 的表名不区分大小写。
    assert_eq!(
        judge(
            "a.sql",
            "b.sql",
            "users",
            "SELECT * FROM USERS JOIN users_log\n"
        ),
        [(0, 14, true)]
    );
    // PHP 的变量区分大小写，函数不区分。
    let php = winc_syntax::detect("a.php");
    assert!(!Filter::new("$x", php).unwrap().ignore_case());
    assert!(Filter::new("render", php).unwrap().ignore_case());
}

#[test]
fn locals_are_scoped_to_their_function() {
    let scope = |file: &str, text: &str, line: usize| {
        let language = winc_syntax::detect(file);
        let rope = Rope::from_str(text);
        let blocks = crate::scopes::fold_ranges(&rope, language, 4, &mut |_| false);
        function_scope(&rope, language, &blocks, line)
    };
    let rust = "fn a() {\n    let x = 1;\n    if x > 0 {\n        let y = x;\n    }\n}\n\nfn b() {\n    let x = 2;\n}\n";
    assert_eq!(scope("a.rs", rust, 1), Some((0, 4)));
    // `if` 块中的定义取所在的函数，而不是 `if` 块。
    assert_eq!(scope("a.rs", rust, 3), Some((0, 4)));
    assert_eq!(scope("a.rs", rust, 8), Some((7, 8)));

    // Python 中 `if` 里赋值的变量在函数中的其他位置同样可见。
    let python = "def f():\n    if ok:\n        total = 1\n    return total\n";
    assert_eq!(scope("a.py", python, 2), Some((0, 3)));
    // 不在函数中：整个文件。
    assert_eq!(scope("a.py", "total = 1\nprint(total)\n", 0), None);
}

/// C：`enum` 块中的成员是定义，逐行书写的实参和类型名是用法。
#[test]
fn c_enumerators_and_type_names() {
    let text = "typedef enum {\n    STATE_RUN,\n} state_t;\nstatic state_t s;\nvoid f(void) {\n    g(\n        STATE_RUN,\n        s\n    );\n    return s;\n}\n";
    assert_eq!(
        judge("a.c", "b.c", "STATE_RUN", text),
        [(1, 4, false), (6, 8, true)]
    );
    assert_eq!(
        judge("a.c", "b.c", "state_t", text),
        [(2, 2, false), (3, 7, true)]
    );

    let filter = Filter::new("STATE_RUN", winc_syntax::detect("a.c")).unwrap();
    let rope = Rope::from_str(text);
    let c = winc_syntax::detect("b.c");
    assert_eq!(
        filter.definitions(c, &rope, &[(1, 0), (6, 0)]),
        [true, false]
    );
    let filter = Filter::new("s", winc_syntax::detect("a.c")).unwrap();
    assert_eq!(
        filter.definitions(c, &rope, &[(3, 0), (9, 0)]),
        [true, false]
    );
}

/// 按项目搜索同款定义正则（[`super::super::definition::query`]）扫描每行，还原真实命中列。
fn search_def_matches(name: &str, text: &str) -> Vec<(usize, usize)> {
    let query = super::super::definition::query(name, false);
    let re = regex::Regex::new(&query.text).unwrap();
    let mut out = Vec::new();
    for (line_idx, raw) in text.lines().enumerate() {
        for m in re.find_iter(raw) {
            let col = raw[..m.start()].chars().count();
            out.push((line_idx, col));
        }
    }
    out
}

/// 用公共搜索条件构造输入，将确认的定义转换为用户看到的名字位置。
fn definition_names(file: &str, name: &str, text: &str) -> Vec<(usize, usize)> {
    let language = winc_syntax::detect(file);
    let filter = Filter::new(name, language).unwrap();
    let rope = Rope::from_str(text);
    let matches = search_def_matches(name, text);
    let keep = filter.definitions(language, &rope, &matches);
    assert_eq!(keep.len(), matches.len(), "{file} ({name}): {text:?}");
    matches
        .iter()
        .zip(keep)
        .filter_map(|(&(line, col), keep)| {
            if !keep {
                return None;
            }
            let rest: String = rope.line(line).chars().skip(col).collect();
            let at = rest.find(name).unwrap();
            Some((line, col + rest[..at].chars().count()))
        })
        .collect()
}

/// TypeScript 的导入/重导出列表（含多行、换行 `{`、长列表）与注释/字符串不算定义，真实声明才算。
#[test]
fn typescript_type_imports_stay_usages_not_definitions() {
    let text = concat!(
        "import { brandString, type Branded } from '@pkg/brand'\n",
        "export { type Branded }; type Branded = string\n",
        "export type Branded = string\n",
        "export declare type Branded = number\n",
        "namespace A { type Branded = string; } namespace B { type Branded = number; }\n",
        "/*\ntype Branded = ignored;\n*/\n",
        "const s = `\ntype Branded = ignored;\n`;\n",
        "/* type Branded = ignored; */ type Branded = string\n",
    );
    assert_eq!(
        judge("types.ts", "types.ts", "Branded", text),
        [
            (0, 27, true),
            (1, 14, true),
            (1, 30, false),
            (2, 12, false),
            (3, 20, false),
            (4, 19, false),
            (4, 58, false),
            (6, 5, false),
            (9, 5, false),
            (11, 8, false),
            (11, 35, false),
        ]
    );
    assert_eq!(
        definition_names("types.ts", "Branded", text),
        [(1, 30), (2, 12), (3, 20), (4, 19), (4, 58), (11, 35)]
    );

    // 换行 `{` 与超长多行导入/重导出列表里的条目仍是用法，闭合后的声明才是定义。
    for (head, entry_line, decl_line) in [
        ("import\n{ type Branded } from './x';\n".to_owned(), 1, 2),
        (
            "export\n\n// separator\n{ type Branded };\n".to_owned(),
            3,
            4,
        ),
        (
            format!(
                "import {{\n{}  type Branded,\n}} from './x';\n",
                "  item,\n".repeat(300)
            ),
            301,
            303,
        ),
        (
            format!(
                "export {{\n{}  type Branded,\n}} from './x';\n",
                "  item,\n".repeat(300)
            ),
            301,
            303,
        ),
    ] {
        let src = format!("{head}export type Branded = string;");
        assert_eq!(
            judge("a.ts", "a.ts", "Branded", &src),
            [(entry_line, 7, true), (decl_line, 12, false)],
            "{head:?}"
        );
        assert_eq!(
            definition_names("a.ts", "Branded", &src),
            [(decl_line, 12)],
            "{head:?}"
        );
    }
}

/// 对象属性和成员调用中的具名函数是定义，递归与后续调用是用法。
#[test]
fn object_and_member_callbacks_keep_definitions_out_of_usages() {
    for (text, line, decl_col, call_col) in [
        (
            "const o = { select: function pick(x) { return pick(x); } };\npick(1);",
            0,
            29,
            46,
        ),
        (
            "const o = {\n  from: function pick(x) { return pick(x); }\n};\npick(1);",
            1,
            17,
            34,
        ),
        (
            "Array.from([1], function pick(x) { return pick(x); });\npick(1);",
            0,
            25,
            42,
        ),
        (
            "obj.use(function pick(x) { return pick(x); });\npick(1);",
            0,
            17,
            34,
        ),
        (
            "use(function pick(x) { return pick(x); });\npick(1);",
            0,
            13,
            30,
        ),
    ] {
        let final_line = if line == 0 { 1 } else { 3 };
        assert_eq!(
            judge("a.js", "a.js", "pick", text),
            [
                (line, decl_col, false),
                (line, call_col, true),
                (final_line, 0, true)
            ],
            "{text:?}"
        );
        assert_eq!(
            definition_names("a.js", "pick", text),
            [(line, decl_col)],
            "{text:?}"
        );
    }
    // 同一物理行包含多个同名具名回调与注释时，逐个命中均正确确认。
    let multi = "a(function pick() {}); /* function pick() {} */ b(function pick() {}); c(function pick() {});";
    assert_eq!(
        definition_names("a.js", "pick", multi),
        [(0, 11), (0, 59), (0, 82)]
    );
    assert_eq!(
        judge("a.js", "a.js", "pick", multi),
        [
            (0, 11, false),
            (0, 35, false),
            (0, 59, false),
            (0, 82, false)
        ]
    );
}
