use super::*;

fn expand(source: &str) -> Expansion {
    Snippet::parse(source).expand("", "    ", |_| Variable::Unknown)
}

#[test]
fn snippet_expands_nested_mirrors_and_choices() {
    let expansion = expand(r"$1 / ${1:a ${2:机}} ${2} ${3|x\,y,z\|t,q\\s|} $0");
    assert_eq!(expansion.text, "a 机 / a 机 机 x,y ");
    let stops: Vec<_> = expansion
        .stops
        .iter()
        .map(|s| (s.number, s.range.clone()))
        .collect();
    assert_eq!(
        stops,
        [
            (1, 0..3),
            (2, 2..3),
            (1, 6..9),
            (2, 8..9),
            (2, 10..11),
            (3, 12..15),
            (0, 16..16)
        ]
    );
    assert_eq!(expansion.stops[5].choices, [r"x,y", r"z|t", r"q\s"]);
}

#[test]
fn snippet_resolves_a_mirrored_default_once() {
    let source = Snippet::parse(r"$1 ${1:${2:$NAME}} ${2} ${1/(.*)/$1/}");
    let mut count = 0;
    let expansion = source.expand("", "    ", |_| {
        count += 1;
        Variable::Value(count.to_string())
    });
    assert_eq!(count, 1);
    assert_eq!(expansion.text, "1 1 1 1");
    assert_eq!(expansion.stops.len(), 6);
}

#[test]
fn snippet_preserves_malformed_text_and_escaped_metacharacters() {
    let source = r"\$1 \} \\ $ ${ ${2|broken} ${1:unclosed $4";
    let expansion = expand(source);
    assert_eq!(expansion.text, r"$1 } \ $ ${ ${2|broken} ${1:unclosed ");
    assert_eq!(expansion.stops[0].number, 4);
    let expansion = expand(&"${1:".repeat(2000));
    assert_eq!(expansion.text, "${1:".repeat(2000));
}

#[test]
fn snippet_expands_context_and_tracks_character_indentation() {
    let source = Snippet::parse("$NAME\r\n\t\t${2:文}\t\n\t${MISSING:${3:默认}} $UNKNOWN");
    let resolve = |name: &str| match name {
        "NAME" => Variable::Value("é".into()),
        "MISSING" => Variable::Unavailable,
        _ => Variable::Unknown,
    };
    let tabs = source.expand("  ", "\t", resolve);
    assert_eq!(tabs.text, "é\r\n  \t\t文\t\n  \t默认 UNKNOWN");
    assert_eq!(tabs.stops[0].range, 7..8);
    assert_eq!(tabs.stops[1].range, 13..15);
    let spaces = source.expand("  ", "    ", resolve);
    assert_eq!(spaces.text, "é\r\n          文\t\n      默认 UNKNOWN");
    assert_eq!(spaces.stops[0].range, 13..14);
    assert_eq!(spaces.stops[1].range, 22..24);
    assert_eq!(spaces.stops[2].range, 25..32);
    let unknown = expand(r"${MISSING:default} ${UNKNOWN/(.*)/${1:/downcase}/}");
    assert_eq!(unknown.text, "default UNKNOWN");
    assert_eq!(unknown.stops[0].range, 8..15);
}

#[test]
fn snippet_applies_variable_transforms() {
    let cases = [
        (r"${X/(\w+) (\w+)/$2-${1}/}", "foo bar", "bar-foo"),
        (r"${X/(.*)/${1:/upcase}/}", "éFoO", "ÉFOO"),
        (r"${X/(.*)/${1:/downcase}/}", "FoO", "foo"),
        (r"${X/(.*)/${1:/capitalize}/}", "élan", "Élan"),
        (r"${X/(.*)/${1:/camelcase}/}", "Foo-bar_baz", "fooBarBaz"),
        (r"${X/(.*)/${1:/pascalcase}/}", "foo-bar_baz", "FooBarBaz"),
        (r"${X/(.*)/${1:/camelcase}/}", "_", "_"),
        (r"${X/(a)?b/${1:+yes}/g}", "ab b", "yes "),
        (r"${X/(a)?b/${1:-no}/g}", "ab b", "a no"),
        (r"${X/(a)?b/${1:?yes:no}/g}", "ab b", "yes no"),
        (r"${X/(a)?b/${1:no}/g}", "ab b", "a no"),
        (r"${X/^a/!/gim}", "A\na\nAa", "!\n!\n!a"),
        (r"${X/(a.b)/<$1>/s}", "a\nb", "<a\nb>"),
        (r"${X/a\/b/x\/y/}", "a/b", "x/y"),
        (r"${X/(?<=a)(b)/$1!/}", "ab", "ab!"),
        (r"${X/(a)/${1:-no}/}", "b", "no"),
    ];
    for (source, value, expected) in cases {
        let expansion = Snippet::parse(source).expand("", "  ", |_| Variable::Value(value.into()));
        assert_eq!(expansion.text, expected, "{source}");
    }
}

#[test]
fn snippet_defers_tab_stop_transforms() {
    let expansion = expand(r"${1:one} + ${1/(.*)/${1:/upcase}/}");
    assert_eq!(expansion.text, "one + one");
    assert!(expansion.stops[0].transform.is_none());
    assert_eq!(
        expansion.stops[1].transform.as_ref().unwrap().apply("two"),
        "TWO"
    );
}

#[test]
fn snippet_expansion_stops_growing_at_its_limits() {
    // 每一层的默认内容引用下一层两次，不设上限时展开量是 2 的层数次方。
    let nested = (1..40).fold("x".to_owned(), |inner, n| format!("${{{n}:{inner}}}${n}"));
    for source in [nested.clone(), nested.replace('x', &"x".repeat(1000))] {
        let expanded = expand(&source);
        assert!(expanded.text.len() < 4 << 20, "{}", expanded.text.len());
        assert!(expanded.stops.len() < 4000, "{}", expanded.stops.len());
    }
}
