use super::*;

fn drain_steps(chunks: &[&str], budget_per_step: f32) -> Vec<String> {
    let mut revealed = String::new();
    let mut out = Vec::new();
    for (idx, chunk) in chunks.iter().enumerate() {
        let mut rest = *chunk;
        let is_last_chunk = idx + 1 == chunks.len();
        while !rest.is_empty() {
            let ctx = LineContext::from_revealed(&revealed);
            match plan_chunk(rest, &ctx, budget_per_step, !is_last_chunk) {
                ChunkPlan::Hold => break,
                ChunkPlan::Release { bytes, .. } => {
                    let part = &rest[..bytes];
                    revealed.push_str(part);
                    out.push(part.to_owned());
                    rest = &rest[bytes..];
                }
            }
        }
    }
    out
}

#[test]
fn complete_markdown_link_releases_atomically_with_label_cost() {
    let link = "[agent.rs](file:///C:/Users/hundo/code/Winc-agent-split/crates/winc-app/src/app/agent.rs#L159-L163)";
    let rest = format!("{link} 说明");
    let ctx = LineContext::default();
    assert_eq!(
        plan_chunk(&rest, &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: link.len(),
            cost: 8.0,
        }
    );
}

#[test]
fn incomplete_markdown_link_holds_when_allowed_and_falls_back_on_timeout() {
    let ctx = LineContext::default();
    assert_eq!(
        plan_chunk("[agent.rs](file:///C:/repo", &ctx, 20.0, true),
        ChunkPlan::Hold
    );
    assert_eq!(plan_chunk("[agent.rs]", &ctx, 20.0, true), ChunkPlan::Hold);
    assert_eq!(
        plan_chunk("[agent.rs](file:///C:/repo", &ctx, 20.0, false),
        ChunkPlan::Release {
            bytes: "[agent.rs](file:///C".len(),
            cost: 20.0,
        }
    );
}

#[test]
fn plain_bracket_followed_by_space_does_not_hold() {
    let ctx = LineContext::default();
    assert_eq!(
        plan_chunk("[auto-sync] skipped", &ctx, 5.0, true),
        ChunkPlan::Release {
            bytes: 1,
            cost: 1.0,
        }
    );
}

#[test]
fn plain_words_release_only_after_they_are_complete() {
    let ctx = LineContext::default();
    assert_eq!(plan_chunk("Answ", &ctx, 20.0, true), ChunkPlan::Hold);
    assert_eq!(
        plan_chunk("Answer next", &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: "Answer ".len(),
            cost: "Answer ".len() as f32,
        }
    );
    assert_eq!(
        plan_chunk("Answ", &ctx, 20.0, false),
        ChunkPlan::Release {
            bytes: 4,
            cost: 4.0,
        }
    );
}

#[test]
fn image_and_nested_paren_link_release_atomically() {
    let ctx = LineContext::default();
    let img = "![diagram](https://example.com/a.png)";
    assert_eq!(
        plan_chunk(&format!("{img} end"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: img.len(),
            cost: 7.0,
        }
    );
    let wiki = "[wiki](https://en.wikipedia.org/wiki/Foo_(bar))";
    assert_eq!(
        plan_chunk(&format!("{wiki} ok"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: wiki.len(),
            cost: 4.0,
        }
    );
}

#[test]
fn inline_code_spans_release_atomically() {
    let ctx = LineContext::default();
    let code = "`STREAM_BASE_COLS_PER_SEC`";
    assert_eq!(
        plan_chunk(&format!("{code} ok"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: code.len(),
            cost: 20.0,
        }
    );
    let dbl = "``a ` b``";
    assert_eq!(
        plan_chunk(&format!("{dbl} ok"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: dbl.len(),
            cost: 4.0,
        }
    );
    assert_eq!(plan_chunk("`unclosed", &ctx, 10.0, true), ChunkPlan::Hold);
}

#[test]
fn inline_styles_release_atomically_and_intraword_underscore_streams_normally() {
    let ctx = LineContext::default();
    for styled in [
        "**同步详情**",
        "~~旧值~~",
        "==重点==",
        "*斜体*",
        "**`agent.rs`**",
        "**[agent.rs](file:///a/b/c.rs)**",
    ] {
        let input = format!("{styled} 后续");
        let plan = plan_chunk(&input, &ctx, 24.0, true);
        assert!(
            matches!(plan, ChunkPlan::Release { bytes, .. } if bytes >= styled.len()),
            "expected atomic release for {styled}, got {plan:?}"
        );
    }

    let ctx_after_word = LineContext::from_revealed("foo");
    assert_eq!(
        plan_chunk("_bar_baz", &ctx_after_word, 4.0, true),
        ChunkPlan::Release {
            bytes: 4,
            cost: 4.0,
        }
    );
}

#[test]
fn block_prefixes_bundle_with_first_content_unit() {
    let ctx = LineContext::default();
    assert_eq!(
        plan_chunk("### 标题", &ctx, 2.0, true),
        ChunkPlan::Release {
            bytes: "### 标".len(),
            cost: 3.0,
        }
    );
    assert_eq!(
        plan_chunk("- 列表", &ctx, 2.0, true),
        ChunkPlan::Release {
            bytes: "- 列".len(),
            cost: 3.0,
        }
    );
    assert_eq!(
        plan_chunk("1. 有序", &ctx, 2.0, true),
        ChunkPlan::Release {
            bytes: "1. 有".len(),
            cost: 3.0,
        }
    );
    assert_eq!(
        plan_chunk("- [x] 任务", &ctx, 2.0, true),
        ChunkPlan::Release {
            bytes: "- [x] 任".len(),
            cost: 3.0,
        }
    );
    assert_eq!(
        plan_chunk("> [!NOTE]\n正文", &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: "> [!NOTE]\n".len(),
            cost: 6.0,
        }
    );
    assert_eq!(
        plan_chunk("---\n下一段", &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: "---\n".len(),
            cost: STREAM_NEWLINE_COLS,
        }
    );
    assert_eq!(plan_chunk("### ", &ctx, 10.0, true), ChunkPlan::Hold);
}

#[test]
fn fenced_code_blocks_release_headers_and_disable_markdown_rules_inside() {
    let open = "```rust\n";
    let body = "#[test]\nlet x = *ptr;\nlet y = [a](b);\n";
    let close = "```\n";
    let mut revealed = String::new();
    let ctx = LineContext::from_revealed(&revealed);
    assert_eq!(
        plan_chunk(&format!("{open}{body}{close}"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: open.len(),
            cost: 6.0,
        }
    );
    revealed.push_str(open);
    let in_code = LineContext::from_revealed(&revealed);
    assert_eq!(in_code.in_fence, Some((b'`', 3)));
    // Inside fence, `#[test]`, `*ptr`, and `[a](b)` do not hold or bundle as Markdown.
    assert_eq!(
        plan_chunk("#[test", &in_code, 1.0, true),
        ChunkPlan::Release {
            bytes: 1,
            cost: 1.0,
        }
    );
    assert_eq!(
        plan_chunk("[a](b", &in_code, 2.0, true),
        ChunkPlan::Release {
            bytes: 2,
            cost: 2.0,
        }
    );

    revealed.push_str(body);
    let before_close = LineContext::from_revealed(&revealed);
    assert_eq!(plan_chunk("``", &before_close, 10.0, true), ChunkPlan::Hold);
    assert_eq!(
        plan_chunk("```\nafter", &before_close, 1.0, true),
        ChunkPlan::Release {
            bytes: close.len(),
            cost: 6.0,
        }
    );
    revealed.push_str(close);
    assert_eq!(LineContext::from_revealed(&revealed).in_fence, None);
}

#[test]
fn markdown_tables_hold_until_the_block_ends_and_release_atomically() {
    let ctx = LineContext::default();
    let header = "| 列1 | 列2 |\n| --- | --- |\n";
    let row = "| 值1 | 值2 |\n";
    let next_row = "| 值3 | 值4 |\n";
    let tail = "\nAfter\n";
    let incomplete = format!("{header}{row}");
    assert_eq!(plan_chunk(&incomplete, &ctx, 10.0, true), ChunkPlan::Hold);
    assert_eq!(
        plan_chunk(&incomplete, &ctx, 10.0, false),
        ChunkPlan::Release {
            bytes: incomplete.len(),
            cost: 24.0,
        }
    );

    assert_eq!(
        plan_chunk(&format!("{header}{row}{tail}"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: header.len() + row.len(),
            cost: 24.0,
        }
    );
    let table = format!("{header}{row}");
    let row_ctx = LineContext::from_revealed(&table);
    assert!(row_ctx.in_table);
    assert_eq!(
        plan_chunk(&format!("{next_row}{tail}"), &row_ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: next_row.len(),
            cost: 24.0,
        }
    );
}

#[test]
fn setext_headings_and_multiline_inline_constructs_release_atomically() {
    let ctx = LineContext::default();
    let heading = "Title\n---\n";
    assert_eq!(
        plan_chunk(heading, &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: heading.len(),
            cost: 5.0,
        }
    );
    assert_eq!(plan_chunk("Title\n-", &ctx, 10.0, true), ChunkPlan::Hold);

    let bold = "**first line\nsecond line**";
    assert_eq!(
        plan_chunk(&format!("{bold} after"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: bold.len(),
            cost: 20.0,
        }
    );
    let code = "`first line\nsecond line`";
    assert_eq!(
        plan_chunk(&format!("{code} after"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: code.len(),
            cost: 20.0,
        }
    );
}

#[test]
fn currency_and_comparisons_do_not_false_trigger_while_math_releases_atomically() {
    let ctx = LineContext::default();
    assert_eq!(
        plan_chunk("$100 到 $200", &ctx, 5.0, true),
        ChunkPlan::Release {
            bytes: 5,
            cost: 5.0,
        }
    );
    assert_eq!(
        plan_chunk("< b", &LineContext::from_revealed("a "), 3.0, false),
        ChunkPlan::Release {
            bytes: 3,
            cost: 3.0,
        }
    );
    let math = "$a + b$";
    assert_eq!(
        plan_chunk(&format!("{math} ok"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: math.len(),
            cost: 5.0,
        }
    );
    let display = "$$E = mc^2$$";
    assert_eq!(
        plan_chunk(&format!("{display} ok"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: display.len(),
            cost: 7.0,
        }
    );
}

#[test]
fn escapes_and_emoji_zwj_sequences_stay_intact() {
    let ctx = LineContext::default();
    assert_eq!(
        plan_chunk("\\*text", &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: 2,
            cost: 1.0,
        }
    );
    let sun = "☀️";
    assert_eq!(
        plan_chunk(&format!("{sun}晴"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: sun.len(),
            cost: 2.0,
        }
    );
    let family = "👨\u{200D}👩\u{200D}👧";
    assert_eq!(
        plan_chunk(&format!("{family}家"), &ctx, 1.0, true),
        ChunkPlan::Release {
            bytes: family.len(),
            cost: 2.0,
        }
    );
}

#[test]
fn hold_state_refreshes_on_growth_and_respects_idle_and_max_timeouts() {
    let t0 = Instant::now();
    let mut hold = None;
    assert!(HoldState::can_hold(&mut hold, t0, 5, true));
    HoldState::mark_held(&mut hold, t0, 5);

    // Growth at 250ms resets the 350ms idle window.
    let t1 = t0 + Duration::from_millis(250);
    assert!(HoldState::can_hold(&mut hold, t1, 10, true));

    // Still held at t1 + 250ms = t0 + 500ms (< 350ms idle, < 1500ms max).
    let t2 = t1 + Duration::from_millis(250);
    assert!(HoldState::can_hold(&mut hold, t2, 10, true));

    // Stalled past 350ms idle -> expires.
    let t3 = t1 + STREAM_HOLD_IDLE_TIMEOUT;
    assert!(!HoldState::can_hold(&mut hold, t3, 10, true));

    // Max timeout expires even under continuous growth.
    let mut long_hold = None;
    HoldState::mark_held(&mut long_hold, t0, 1);
    for step in 1..=6 {
        let now = t0 + Duration::from_millis(step * 240);
        assert!(HoldState::can_hold(
            &mut long_hold,
            now,
            1 + step as usize,
            true
        ));
    }
    let past_max = t0 + STREAM_HOLD_MAX_TIMEOUT;
    assert!(!HoldState::can_hold(&mut long_hold, past_max, 99, true));

    // Once timed out on `**unclosed`, subsequent `*` does not wait another 350ms.
    let steps = drain_steps(&["[a](b)", " ok"], 12.0);
    assert_eq!(steps[0], "[a](b)");
}
