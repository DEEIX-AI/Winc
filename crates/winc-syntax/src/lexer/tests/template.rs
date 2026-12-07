//! Liquid 与 Nunjucks 的词法测试：`{{ … }}` 输出、`{% … %}` 语句、模板注释，以及之外的 HTML。

use super::*;

#[test]
fn plain_html_ignores_template_tags() {
    let (tokens, _) = lex("index.html", "<p>{% if a %}</p>", FollowingLine::default());
    assert!(tokens.iter().all(|(text, _)| text != "if" && text != "{%"));
}
