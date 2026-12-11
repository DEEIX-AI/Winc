use super::*;

#[test]
fn variables_exclude_text_that_shells_read_differently() {
    for (line, expected) in [
        ("echo ${file:path}", None),
        (r#"echo "$HOME" '${file:path}' $_x1 %s ^a !b"#, None),
        ("echo $(date) ${file:name}", Some("$(")),
        ("echo `date` ${file:name}", Some("`")),
        ("echo ${file:name} # note", Some("#")),
        (r"echo a\ b ${file:name}", Some(r"\\")),
        ("echo $((1 + ${file:line}))", Some("((")),
        ("(( x == ${file:line} ))", Some("((")),
        ("[[ a -eq ${file:line} ]]", Some("[[")),
        ("echo $'a' ${file:name}", Some("$'")),
        ("echo $${file:name}", Some("$")),
        ("echo $? ${file:name}", Some("$?")),
        ("a\n${file:name}", Some(r"\n")),
        ("a\r${file:name}", Some(r"\r")),
        ("echo \u{201c}a\u{201d} ${file:name}", Some("\u{201c}")),
        // 没有引用时命令行不受限制。
        ("echo `date` # $(a) \\", None),
    ] {
        assert_eq!(shell_forbidden(line).as_deref(), expected, "{line:?}");
    }
}

#[test]
fn spots_follow_quotes_and_words() {
    let none = None;
    let double = Some('"');
    let single = Some('\'');
    for (line, expected) in [
        ("echo ${file:path}", vec![(none, true)]),
        ("${file:path}", vec![(none, true)]),
        ("echo\t${file:path} x", vec![(none, true)]),
        ("echo a${file:path}", vec![(none, false)]),
        ("echo ${file:path}b", vec![(none, false)]),
        (
            "echo ${file:path}${file:name}",
            vec![(none, false), (none, false)],
        ),
        (r#"echo "${file:path}""#, vec![(double, false)]),
        ("echo 'a ${file:path}'", vec![(single, false)]),
        (r#"echo "it's ${file:path}""#, vec![(double, false)]),
        (r#"echo 'say "${file:path}'"#, vec![(single, false)]),
        (r#"echo "a" ${file:path} 'b'"#, vec![(none, true)]),
        (
            r#"echo "a ${file:name}" '${file:dir}'"#,
            vec![(double, false), (single, false)],
        ),
        (
            "echo ${file:name} ${file:dir}",
            vec![(none, true), (none, true)],
        ),
    ] {
        let spots = shell_spots(line).unwrap();
        let found: Vec<_> = spots.iter().map(|s| (s.delimiter, s.word)).collect();
        assert_eq!(found, expected, "{line:?}");
        let words: Vec<_> = expected.iter().map(|(_, word)| *word).collect();
        assert_eq!(shell_words(line), words, "{line:?}");
    }
    assert_eq!(shell_spots("echo `x` ${file:path}"), None);
    assert!(shell_words("echo `x` ${file:path}").is_empty());
}
