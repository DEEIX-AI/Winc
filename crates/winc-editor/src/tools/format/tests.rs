//! 格式化与修复的测试：换行符转换与 BOM、占位符与工作目录、各类失败原因的提示、超时、
//! 工具的选择与部分格式化，以及结果作为一次可撤销的修改应用。

use super::*;
use crate::test_util::scratch;

/// 不测试超时的地方给模拟工具的时间（60 秒）。
///
/// 新生成的脚本第一次运行时 macOS 要先检查一遍，空闲时约 0.5 秒，同时运行多套测试时排队会超过
/// 10 秒，因此留出足够的余量。
#[cfg_attr(not(unix), allow(dead_code))] // 只有 Unix 上的测试用到
pub(crate) const TOOL_TIMEOUT: Duration = Duration::from_secs(60);

/// 在 `dir` 里写一个模拟格式化工具的 `#!/bin/sh` 脚本。
pub(crate) fn fake_tool(dir: &Path, name: &str, body: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    winc_backend::testing::write_script(&path, &format!("#!/bin/sh\n{body}\n"));
    path
}

fn language(id: &str) -> &'static Language {
    winc_syntax::find(id).unwrap()
}

/// 创建 `PATH` 依次为 `bin` 和系统目录的 `Formatter`（模拟工具的脚本里要用 `tr`、`cat`）。
#[cfg_attr(not(unix), allow(dead_code))] // 只有 Unix 上的测试用到
fn formatter(bin: &Path) -> Formatter {
    let path = std::env::join_paths([bin, Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
    Formatter::with_vars(vec![
        (OsString::from("PATH"), path),
        (OsString::from("HOME"), OsString::from("/nowhere")),
    ])
}

#[cfg_attr(not(unix), allow(dead_code))] // 只有 Unix 上的测试用到
fn format(
    formatter: &Formatter,
    file: &Path,
    command: &str,
    text: &str,
) -> Result<String, FormatError> {
    let plan = Plan::new(language("python"), file, None, Some(command))?;
    format_with_plan(formatter, plan, Rope::from_str(text))
}

fn format_with_plan(
    formatter: &Formatter,
    plan: Plan,
    mut text: Rope,
) -> Result<String, FormatError> {
    let job = Job {
        plan,
        text: text.clone(),
        line_ending: LineEnding::detect(&text),
        timeout: TOOL_TIMEOUT,
    };
    let formatted = formatter.run(job, &Cancel::default())?;
    for change in &formatted.changes {
        text.remove(change.start..change.start + change.removed.chars().count());
        text.insert(change.start, &change.inserted);
    }
    Ok(text.to_string())
}

#[cfg(unix)] // 用不带扩展名的脚本冒充工具；Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn in_place_tools_work_on_a_temp_file_and_leave_the_file_alone() {
    let dir = scratch("temp-file");
    let bin = dir.join("bin");
    let file = dir.join("a.py");
    std::fs::write(&file, "on disk\n").unwrap();
    let formatter = formatter(&bin);
    let leftovers = || {
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };

    // 改写临时文件，标准输出里只有提示；用的是编辑器里的内容，临时文件有原文件的扩展名。
    fake_tool(
        &bin,
        "inplace",
        "case \"$1\" in *.py) ;; *) exit 1;; esac\n\
         tr a-z A-Z < \"$1\" > \"$1.out\" && mv \"$1.out\" \"$1\"; echo \"Processed $1\"",
    );
    assert_eq!(
        format(&formatter, &file, "inplace {temp-file}", "a=1\nb=2\n").unwrap(),
        "A=1\nB=2\n"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "on disk\n");
    assert_eq!(leftovers(), ["a.py", "bin"]);

    // 工具失败时不留下临时文件。
    fake_tool(&bin, "broken", "echo 'bad input' >&2; exit 1");
    assert!(format(&formatter, &file, "broken {temp-file}", "a=1\n").is_err());
    assert_eq!(leftovers(), ["a.py", "bin"]);

    // 不支持只格式化所选内容。
    let range = FormatRange::new(&Rope::from_str("a=1\n"), 0, 1);
    let mut plan = Plan::new(language("python"), &file, None, Some("inplace {temp-file}")).unwrap();
    assert!(matches!(
        plan.restrict(&range),
        Err(FormatError::Unavailable(_))
    ));
}

#[cfg(unix)] // 用不带扩展名的脚本冒充工具；Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn a_tool_that_edits_the_file_on_disk_is_never_taken_for_the_result() {
    let dir = scratch("in-place");
    let bin = dir.join("bin");
    let file = dir.join("a.py");
    let text = "a=1\nb=2\nc=3\n";
    std::fs::write(&file, text).unwrap();
    let formatter = formatter(&bin);

    // 改写文件后在标准输出里打印提示：报错并指出该用 `{temp-file}`，而不是把提示当作结果。
    fake_tool(
        &bin,
        "inplace",
        "printf 'a = 1\\n' > \"$1\"; echo \"Processing $1\"",
    );
    let error = format(&formatter, &file, "inplace {file}", text).unwrap_err();
    assert!(error.to_string().contains("{temp-file}"), "{error}");
}

#[cfg(unix)] // 用不带扩展名的脚本冒充工具；Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn failures_leave_the_text_alone_and_say_why() {
    let dir = scratch("fail");
    let bin = dir.join("bin");
    let formatter = formatter(&bin);
    let file = dir.join("main.py");
    let error = |command: &str, body: &str| {
        fake_tool(&bin, command, body);
        format(&formatter, &file, command, "x = 1\n").unwrap_err()
    };
    let message = |error: FormatError| match error {
        FormatError::Tool { message, .. } => message,
        other => panic!("{other:?}"),
    };

    assert_eq!(
        message(error(
            "gofmt",
            "echo '<standard input>:2:20: expected operand' >&2; exit 2"
        )),
        "main.py:2:20: expected operand"
    );
    // 前缀和颜色控制符去掉；位置在第二行时补在末尾。
    assert_eq!(
        message(error(
            "rustfmt",
            "printf '\\033[1;31merror\\033[0m: expected expression\\n --> <stdin>:1:18\\n' >&2; exit 1"
        )),
        "expected expression（1:18）"
    );
    assert_eq!(
        message(error(
            "jq",
            "echo 'jq: error: parse error at line 2' >&2; exit 5"
        )),
        "parse error at line 2"
    );
    assert_eq!(
        message(error("quiet", "exit 3")),
        "「quiet」运行失败（退出码 3）"
    );

    // 完整记录：运行的命令、工作目录、退出码，以及原样的标准错误。
    let FormatError::Tool { output, .. } = error(
        "verbose",
        "echo 'line one' >&2; echo '  line two' >&2; exit 4",
    ) else {
        panic!()
    };
    assert_eq!(
        output,
        "$ verbose < main.py\n（工作目录：文件所在目录，退出码 4）\n\nline one\n  line two\n"
    );
    // 没有输出、标准错误里说明了原因（例如被配置排除的文件）：完整记录中也能看到该说明。
    assert!(matches!(
        error("silent", "echo 'skipped: excluded' >&2"),
        FormatError::Tool { message, output }
            if message == "「silent」未返回任何输出" && output.contains("skipped: excluded")
    ));
    assert_eq!(
        error("empty", "cat > /dev/null"),
        FormatError::Failed("「empty」未返回任何输出".to_owned())
    );
    assert_eq!(
        error("binary", "printf '\\377\\376'"),
        FormatError::Failed("「binary」的输出不是 UTF-8 文本".to_owned())
    );
    assert_eq!(
        format(&formatter, &file, "nope", "x\n").unwrap_err(),
        FormatError::Missing {
            message: "未找到「nope」".to_owned(),
            tools: Vec::new()
        }
    );

    // 标准错误里有内容、退出码是 0：仍然算成功。
    fake_tool(&bin, "noisy", "echo 'All done!' >&2; tr x y");
    assert_eq!(format(&formatter, &file, "noisy", "x\n").unwrap(), "y\n");
}

#[cfg(unix)] // 用不带扩展名的脚本冒充工具；Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn plans_prefer_the_projects_own_programs() {
    let root = scratch("plan");
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let file = src.join("app.ts");
    let local = fake_tool(&root.join("node_modules/.bin"), "prettier", "cat");
    std::fs::write(root.join(".prettierrc"), "{}").unwrap();

    let plan = Plan::new(language("typescript"), &file, Some(&root), None).unwrap();
    assert_eq!(
        plan.program,
        Program::Project {
            path: local,
            folder: root.clone(),
            searchable: true
        }
    );
    assert_eq!(
        plan.auto,
        Some(("Prettier", Some(".prettierrc".to_owned())))
    );
    assert_eq!(plan.tool(), "prettier");

    // 选了「使用系统中安装的」：到 `PATH` 里找同名程序，找不到时说明项目用的是什么。
    let mut system = plan.clone();
    system.use_system();
    assert_eq!(system.program, Program::Search("prettier".to_owned()));
    let job = Job {
        plan: system,
        text: Rope::from_str("x\n"),
        line_ending: LineEnding::Lf,
        timeout: Duration::from_secs(5),
    };
    assert_eq!(
        formatter(&root.join("empty-bin")).run(job, &Cancel::default()),
        Err(FormatError::Missing {
            message: "项目使用 Prettier（.prettierrc），但未找到「prettier」".to_owned(),
            tools: vec!["prettier".to_owned()]
        })
    );

    // 命令里写的相对路径从打开的目录起算，同样是项目自带的程序，不能改到 `PATH` 里找。
    let mut relative =
        Plan::new(language("typescript"), &file, Some(&root), Some("./fmt.sh")).unwrap();
    relative.use_system();
    assert_eq!(
        relative.program,
        Program::Project {
            path: root.join("./fmt.sh"),
            folder: root.clone(),
            searchable: false
        }
    );
    assert_eq!(
        Plan::new(language("typescript"), &file, None, Some("/opt/x/fmt"))
            .unwrap()
            .program,
        Program::Path(PathBuf::from("/opt/x/fmt"))
    );
}

#[cfg(unix)] // 用不带扩展名的脚本冒充工具；Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn only_tools_that_can_format_part_of_a_file_are_restricted() {
    let dir = scratch("range");
    let bin = dir.join("bin");
    fake_tool(&bin, "clang-format", "printf '%s ' \"$@\"; echo");
    let formatter = formatter(&bin);
    let file = dir.join("a.c");
    let text = Rope::from_str("int a;\nint b;\nint c;\n");
    let range = FormatRange::new(&text, 7, 10);

    let mut plan = Plan::new(
        language("c"),
        &file,
        None,
        Some("clang-format --style=llvm"),
    )
    .unwrap();
    plan.restrict(&range).unwrap();
    assert!(plan.is_restricted());
    let job = Job {
        plan,
        text: text.clone(),
        line_ending: LineEnding::Lf,
        timeout: TOOL_TIMEOUT,
    };
    let out = formatter.run(job, &Cancel::default()).unwrap();
    assert_eq!(out.changes[0].inserted, "--style=llvm --lines=2:2 \n");

    let table = Rope::from_str("|A|B|\n|---|---|\n|1|2|\n");
    let file = dir.join("a.md");
    let mut plan = Plan::new(language("markdown"), &file, None, Some("clang-format")).unwrap();
    plan.restrict(&FormatRange::new(&table, 0, table.len_chars()))
        .unwrap();
    assert_eq!(
        format_with_plan(&formatter, plan, table).unwrap(),
        "--lines=1:3 \n"
    );

    // 自动选择的工具没有区段参数：提示原因，不改为格式化整个文件。
    let mut gofmt = Plan::new(language("go"), &dir.join("a.go"), None, None).unwrap();
    assert_eq!(
        gofmt.restrict(&range),
        Err(FormatError::Unavailable(
            "「gofmt」不支持格式化所选内容".to_owned()
        ))
    );
    assert!(!gofmt.is_restricted());

    // 区段参数只属于格式化的子命令：`ruff check` 不认识 `--range`。
    let ruff = |command: &str| {
        let file = dir.join("a.py");
        let mut plan = Plan::new(language("python"), &file, None, Some(command)).unwrap();
        plan.restrict(&range).unwrap();
        plan.fragment
    };
    assert!(!ruff("ruff format --stdin-filename {file} -"));
    assert!(ruff(
        "ruff check --select I --fix --stdin-filename {file} -"
    ));
}

#[cfg(unix)]
fn markdown_selection(name: &str, before: &str, selected: &str, after: &str) -> String {
    markdown_command(name, before, selected, after, None)
}

#[cfg(unix)]
fn markdown_command(
    name: &str,
    before: &str,
    selected: &str,
    after: &str,
    command: Option<&str>,
) -> String {
    let dir = scratch(name);
    let bin = dir.join("bin");
    let formatter = formatter(&bin);
    let file = dir.join("notes.md");
    fake_tool(
        &bin,
        "prettier",
        r#"case "$1 $2" in
  "--no-config $WINC_FILE"|"--single-quote $WINC_FILE") cat "$2"; exit ;;
esac
case "$*" in
  *--range-start=*--range-end=*) cat ;;
  *--range-start=*|*--range-end=*) exit 17 ;;
  *) cat >/dev/null; printf '%s\n' '| A   | B   |' '| --- | --- |' '| 1   | 2   |' ;;
esac"#,
    );
    let source = format!("{before}{selected}{after}");
    std::fs::write(&file, &source).unwrap();
    let text = Rope::from_str(&source);
    let start = before.chars().count();
    let range = FormatRange::new(&text, start, start + selected.chars().count());
    let mut plan = Plan::new(language("markdown"), &file, None, command).unwrap();
    plan.restrict(&range).unwrap();
    format_with_plan(&formatter, plan, text).unwrap()
}

#[cfg(unix)]
#[test]
fn markdown_prettier_formats_a_selected_table_as_a_fragment() {
    let table = "|A|B|\n|---|---|\n|1|2|";
    let formatted = "| A   | B   |\n| --- | --- |\n| 1   | 2   |";
    let blank = "\n".repeat(18);
    assert_eq!(
        markdown_selection("markdown-eof", &blank, table, ""),
        format!("{blank}{formatted}")
    );
    assert_eq!(
        markdown_selection("markdown-tail", "", &format!("{table}{blank}"), ""),
        format!("{formatted}{blank}")
    );
    assert_eq!(
        markdown_selection("markdown-lf", "", &format!("{table}\n"), "\n后文"),
        format!("{formatted}\n\n后文")
    );
    let before = "前文📚\r\n\r\n";
    let after = "  \r\n\r\n后文\r\n";
    let selected = table.replace('\n', "\r\n");
    assert_eq!(
        markdown_selection("markdown-crlf", before, &selected, after),
        format!("{before}{}{after}", formatted.replace('\n', "\r\n"))
    );
}

#[cfg(unix)]
#[test]
fn markdown_prettier_preserves_indentation_before_the_selection() {
    for (first, later) in [("  ", ""), ("   ", " "), ("", "  ")] {
        let selected = format!("|A|B|\n{later}|---|---|\n{later}|1|2|");
        assert_eq!(
            markdown_selection("markdown-indent", first, &selected, "\n"),
            format!("{first}| A   | B   |\n{later}| --- | --- |\n{later}| 1   | 2   |\n")
        );
    }
}

#[cfg(unix)]
#[test]
fn markdown_prettier_keeps_range_arguments_inside_code_fences() {
    let example = "|A|B|\n|---|---|\n|1|2|";
    assert_eq!(
        markdown_selection("markdown-fence", "```md\n", example, "\n```\n"),
        format!("```md\n{example}\n```\n")
    );
}

#[cfg(unix)]
#[test]
fn markdown_prettier_keeps_range_arguments_for_part_of_a_table() {
    let selected = "|A|B|\n|---|---|\n|1|2|\n";
    assert_eq!(
        markdown_selection("markdown-part", "", selected, "|3|4|\n"),
        format!("{selected}|3|4|\n")
    );
    assert_eq!(
        markdown_selection("markdown-no-start", "|", &selected[1..], ""),
        selected
    );
}

#[cfg(unix)]
#[test]
fn markdown_prettier_keeps_range_arguments_for_front_matter() {
    let metadata = "---\ntitle: A | B\n---";
    assert_eq!(
        markdown_selection("markdown-yaml", "", metadata, "\n\n正文\n"),
        format!("{metadata}\n\n正文\n")
    );
}

#[cfg(unix)]
#[test]
fn markdown_prettier_keeps_range_arguments_for_mixed_selections() {
    let mixed = "|A|B|\n|---|---|\n|1|2|\n\n```ts\nconst value=1;\n";
    assert_eq!(
        markdown_selection("markdown-mixed", "", mixed, "```\n"),
        format!("{mixed}```\n")
    );
    let mixed = "正文\n\n|A|B|\n|---|---|\n|1|2|";
    assert_eq!(markdown_selection("markdown-prose", "", mixed, ""), mixed);
}

#[cfg(unix)]
#[test]
fn markdown_prettier_keeps_range_arguments_for_nested_tables() {
    for (before, table) in [
        ("> ", "|A|B|\n> |---|---|\n> |1|2|"),
        ("- ", "|A|B|\n  |---|---|\n  |1|2|"),
        ("- 前文\n\n  ", "|A|B|\n  |---|---|\n  |1|2|"),
    ] {
        assert_eq!(
            markdown_selection("markdown-nested", before, table, "\n"),
            format!("{before}{table}\n")
        );
    }
}

#[cfg(unix)]
#[test]
fn markdown_prettier_respects_ignore_comments_outside_the_selection() {
    let table = "|A|B|\n|---|---|\n|1|2|";
    for before in [
        "<!-- prettier-ignore -->\n",
        "<!--prettier-ignore-->\n\n",
        "<!--\tprettier-ignore \t-->\n\n",
        "<!--\nprettier-ignore\n-->\n\n",
        "<!-- prettier-ignore-start -->\n\n正文\n\n",
    ] {
        assert_eq!(
            markdown_selection("markdown-ignore", before, table, "\n"),
            format!("{before}{table}\n")
        );
    }
    let mixed = format!("<!-- prettier-ignore -->\n\n{table}");
    assert_eq!(
        markdown_selection("markdown-comment", "", &mixed, ""),
        mixed
    );
}

#[cfg(unix)]
#[test]
fn markdown_prettier_obeys_multiline_ignore_ranges() {
    let table = "|A|B|\n|---|---|\n|1|2|";
    let before = "<!--\nprettier-ignore-start\n-->\n\n正文\n\n";
    let after = "\n\n<!-- prettier-ignore-end -->\n";
    assert_eq!(
        markdown_selection("markdown-multiline-start", before, table, after),
        format!("{before}{table}{after}")
    );
    let before = "<!-- prettier-ignore-start -->\n\n正文\n\n<!--\nprettier-ignore-end\n-->\n\n";
    assert_eq!(
        markdown_selection("markdown-multiline-end", before, table, "\n"),
        format!("{before}| A   | B   |\n| --- | --- |\n| 1   | 2   |\n")
    );
}

#[cfg(unix)]
fn malformed_ignore_comments(directive: &str) -> [String; 5] {
    [
        format!(" <!-- {directive} -->"),
        format!("  <!-- {directive} -->"),
        format!("   <!-- {directive} -->"),
        format!("<!-- {directive} -->   "),
        format!("<!-- {directive} -->\t"),
    ]
}

#[cfg(unix)]
#[test]
fn markdown_prettier_formats_tables_after_malformed_ignore_comments() {
    let table = "|A|B|\n|---|---|\n|1|2|";
    let formatted = "| A   | B   |\n| --- | --- |\n| 1   | 2   |";
    for directive in ["prettier-ignore", "prettier-ignore-start"] {
        for comment in malformed_ignore_comments(directive) {
            let before = format!("{comment}\n\n");
            assert_eq!(
                markdown_selection("markdown-ignore-syntax", &before, table, "\n"),
                format!("{before}{formatted}\n")
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn markdown_prettier_keeps_ignore_ranges_across_malformed_end_comments() {
    let table = "|A|B|\n|---|---|\n|1|2|";
    let after = "\n\n<!-- prettier-ignore-end -->\n";
    for comment in malformed_ignore_comments("prettier-ignore-end") {
        let before = format!("<!-- prettier-ignore-start -->\n\n{comment}\n\n");
        assert_eq!(
            markdown_selection("markdown-ignore-end-syntax", &before, table, after),
            format!("{before}{table}{after}")
        );
    }
}

#[cfg(unix)]
#[test]
fn markdown_prettier_only_obeys_top_level_ignore_comments() {
    let table = "|A|B|\n|---|---|\n|1|2|";
    let formatted = "| A   | B   |\n| --- | --- |\n| 1   | 2   |";
    for prefix in ["    ", "> ", "- 正文\n\n  ", "[^1]: "] {
        for directive in ["prettier-ignore", "prettier-ignore-start"] {
            let before = format!("{prefix}<!-- {directive} -->\n\n");
            assert_eq!(
                markdown_selection("markdown-ignore-example", &before, table, "\n"),
                format!("{before}{formatted}\n")
            );
        }
    }
    let before = "<!-- prettier-ignore-start -->\n\n正文\n\n<!-- prettier-ignore-end -->\n\n";
    assert_eq!(
        markdown_selection("markdown-after-ignore", before, table, "\n"),
        format!("{before}{formatted}\n")
    );
}

#[cfg(unix)]
#[test]
fn markdown_prettier_keeps_ignore_ranges_across_nested_comments() {
    let table = "|A|B|\n|---|---|\n|1|2|";
    let after = "\n\n<!-- prettier-ignore-end -->\n";
    for nested in [
        "    <!-- prettier-ignore-end -->",
        "> <!-- prettier-ignore-end -->",
        "- 正文\n\n  <!-- prettier-ignore-end -->",
        "<details>\n\n<!-- prettier-ignore-end -->\n\n</details>",
        "<!-- prettier-ignore-start -->\n\n<!-- prettier-ignore-end -->",
    ] {
        let before = format!("<!-- prettier-ignore-start -->\n\n正文\n\n{nested}\n\n");
        assert_eq!(
            markdown_selection("markdown-nested-end", &before, table, after),
            format!("{before}{table}{after}")
        );
    }
}

#[cfg(unix)]
#[test]
fn markdown_prettier_only_splices_the_output_of_stdin_commands() {
    let before = "before\n\n";
    let table = "|A|B|\n|---|---|\n|1|2|";
    let after = "\n\nafter\n";
    let run = |command| markdown_command("markdown-command", before, table, after, Some(command));
    for command in [
        "prettier --no-config {file}",
        "prettier --single-quote {file}",
        "prettier --unknown {file}",
        "prettier --no-config notes.md",
        "prettier --write --stdin-filepath {file}",
        "prettier --check --stdin-filepath {file}",
    ] {
        assert_eq!(run(command), format!("{before}{table}{after}"), "{command}");
    }
    for command in [
        "prettier --single-quote --stdin-filepath {file}",
        "prettier --no-config --stdin-filepath={file}",
        "prettier --parser markdown",
    ] {
        let expected = format!("{before}| A   | B   |\n| --- | --- |\n| 1   | 2   |{after}");
        assert_eq!(run(command), expected, "{command}");
    }
}

#[test]
fn results_apply_as_one_undo_step_and_follow_the_text() {
    use crate::{Command, DocumentId};

    let old = "fn a() {\n  call(x)\n}\n";
    let new = "fn a() {\n    call(x);\n}\n";
    let mut doc = Document::from_text(DocumentId(1), old);
    doc.set_language("a.rs");
    doc.detected_indent = winc_core::indent::detect(doc.text());
    doc.selection = Selection::new(old.find("call").unwrap(), old.find("(x)").unwrap());
    let sent = doc.format_source().unwrap();

    let top = doc.apply_formatted(&sent, diff::line_changes(old, new), old.find('}').unwrap());
    assert_eq!(top, new.find('}'), "窗口第一行跟着一起换算");
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), new);
    assert_eq!(
        doc.selection,
        Selection::new(new.find("call").unwrap(), new.find("(x)").unwrap())
    );
    assert_eq!(
        doc.indent(),
        winc_core::Indent::Spaces(4),
        "缩进跟着重新识别"
    );

    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), old, "⌘Z 一次就还原");
    assert!(!doc.is_dirty());

    // 送去格式化之后文档又被修改：不改动。
    let sent = doc.format_source().unwrap();
    doc.execute(Command::Insert("y".into()), 10, 4);
    let typed = doc.text_range(0, usize::MAX).unwrap();
    assert_eq!(
        doc.apply_formatted(&sent, diff::line_changes(old, new), 0),
        None
    );
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), typed);

    // 只读文档不提供格式化的内容。
    doc.readonly = true;
    assert!(doc.format_source().is_err());
}

#[test]
fn fixers_are_only_picked_when_the_project_uses_them() {
    let dir = scratch("fix-auto");
    let file = dir.join("a.py");
    let fix = |file: &Path| Plan::for_task(Task::Fix, language("python"), file, None, None);

    // 项目里没有迹象：修复工具不像格式化工具那样装了就使用。
    let Err(FormatError::Unset(message)) = fix(&file) else {
        panic!("没有迹象时不该选中");
    };
    assert_eq!(
        message,
        "项目未配置 Python 的修复工具（Ruff），可在设置中指定"
    );

    std::fs::write(
        dir.join("pyproject.toml"),
        "[tool.ruff]\nline-length = 100\n",
    )
    .unwrap();
    let plan = fix(&file).unwrap();
    assert_eq!(plan.auto, Some(("Ruff", Some("pyproject.toml".to_owned()))));
    assert_eq!(plan.task(), Task::Fix);
    assert_eq!(plan.args[..3], ["ruff", "check", "--fix"]);
    // 格式化仍使用 `ruff format`。
    let plan = Plan::new(language("python"), &file, None, None).unwrap();
    assert_eq!(plan.args[..2], ["ruff", "format"]);

    let Err(FormatError::Unset(message)) =
        Plan::for_task(Task::Fix, language("go"), &dir.join("a.go"), None, None)
    else {
        panic!("Go 没有修复工具的预设");
    };
    assert_eq!(message, "Go 无可自动使用的修复工具，请在设置中指定命令");

    std::fs::write(dir.join("eslint.config.mjs"), "export default [];\n").unwrap();
    let plan = Plan::for_task(
        Task::Fix,
        language("typescript"),
        &dir.join("a.ts"),
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        plan.auto,
        Some(("ESLint", Some("eslint.config.mjs".to_owned())))
    );
}

#[cfg(unix)] // 用不带扩展名的脚本冒充工具；Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn eslint_fixes_come_from_its_json_results() {
    let dir = scratch("fix-eslint");
    let bin = dir.join("bin");
    let formatter = formatter(&bin);
    let file = dir.join("a.js");
    let fix = |text: &str| {
        let command = "eslint --stdin --stdin-filename {file} --fix-dry-run --format json";
        let job = Job {
            plan: Plan::for_task(
                Task::Fix,
                language("javascript"),
                &file,
                None,
                Some(command),
            )
            .unwrap(),
            text: Rope::from_str(text),
            line_ending: LineEnding::Lf,
            timeout: TOOL_TIMEOUT,
        };
        formatter.run(job, &Cancel::default())
    };

    // 已修复，但仍有无法自动修复的问题（退出码 1）：使用 `output`。
    fake_tool(
        &bin,
        "eslint",
        r#"cat >/dev/null; printf '[{"filePath":"a.js","messages":[{"ruleId":"no-undef","severity":2}],"output":"let a = 1;\\n"}]'; exit 1"#,
    );
    let fixed = fix("var a = 1;\n").unwrap();
    assert_eq!((fixed.lines, fixed.tool.as_str()), (1, "eslint"));
    assert_eq!(fixed.changes[0].inserted, "let a = 1;\n");

    // 没有可修复的问题：没有 `output`。
    fake_tool(
        &bin,
        "eslint",
        r#"cat >/dev/null; printf '[{"filePath":"a.js","messages":[]}]'"#,
    );
    assert!(fix("let a = 1;\n").unwrap().changes.is_empty());

    // 文件无法解析（语法错误）。
    fake_tool(
        &bin,
        "eslint",
        r#"cat >/dev/null; printf '[{"messages":[{"fatal":true,"message":"Parsing error: Unexpected token","line":3,"column":7}]}]'; exit 1"#,
    );
    assert_eq!(
        fix("let = ;\n").unwrap_err(),
        FormatError::Failed("Parsing error: Unexpected token（3:7）".to_owned())
    );

    // 配置出错（退出码 2）仍然是失败。
    fake_tool(
        &bin,
        "eslint",
        "cat >/dev/null; echo 'Oops! Something went wrong!' >&2; exit 2",
    );
    assert!(matches!(fix("let a;\n"), Err(FormatError::Tool { .. })));
}

#[cfg(unix)]
#[test]
fn markdown_selection_uses_fragment_instead_of_prettier_range_args() {
    let dir = scratch("md-range");
    let bin = dir.join("bin");
    // 确认未收到 `--range-start`，且只收到选中的表格片段。
    fake_tool(
        &bin,
        "prettier",
        r#"case "$*" in *--range-start*) exit 2;; esac; sed 's/|a|b|/| a | b |/g'"#,
    );
    let formatter = formatter(&bin);
    let file = dir.join("doc.md");
    let raw = "# Title\n\n|a|b|\n|---|---|\n|1|2|\n\nTail\n";
    let text = Rope::from_str(raw);
    let start = raw.find("|a|b|").unwrap();
    let end = raw.find("\n\nTail").unwrap();
    let range = FormatRange::new(&text, start, end);

    let mut plan = Plan::new(language("markdown"), &file, None, None).unwrap();
    plan.restrict(&range).unwrap();
    let out = formatter
        .run(
            Job {
                plan,
                text,
                line_ending: LineEnding::Lf,
                timeout: TOOL_TIMEOUT,
            },
            &Cancel::default(),
        )
        .unwrap();
    assert!(!out.changes.is_empty());
    assert_eq!(out.changes[0].inserted, "| a | b |\n");
}
