use super::*;

fn role(rt: &rune::Runtime<State>, role: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.role == role).unwrap_or_else(|| panic!("no {role}"))
}

fn theme_token(name: &str) -> &str {
    value(TOKENS_CSS, &format!("--lc-{name}"))
}

// Electron's CSS specifies these measurements, not a named test.
#[test]
fn a_replys_code_card_uses_the_diff_surface_and_secondary_ink() {
    let css = last_rule(".lc-code", "background");
    assert_eq!(value(css, "border"), "1px solid var(--lc-border-card)");
    assert_eq!(value(css, "background"), "var(--lc-diff-surface)");
    assert_eq!(value(css, "color"), "var(--lc-text-secondary)");
    assert_eq!(value(css, "border-radius"), "var(--lc-radius-button)");
    let rt = window("```\ncart.total\n```");
    let card = role(&rt, "code");
    assert_eq!(card.fill, color(theme_token("diff-surface")));
    let border = rt.instances.iter().find(|i| i.params[1] == rune::render::KIND_RECT
        && i.radii[0] == card.radius && i.fill == card.fill.premul(1.0)).expect("painted card");
    let css_width = number(value(css, "border").split_whitespace().next().unwrap());
    let alpha = theme_token("border-card").trim_end_matches(')').rsplit(',').next().unwrap();
    near(border.params[0], css_width, "painted border");
    assert!((border.border[3] - number(alpha)).abs() < 0.001);

    near(card.radius, token("radius-button", None), "code corner");
    assert_eq!(words(&rt, "cart.total").text_color, Some(color(theme_token("text-secondary"))));
}

#[test]
fn a_replys_language_badge_sits_in_the_corner_and_fades_the_code_behind_it() {
    let css = last_rule(".lc-code__lang", "box-shadow");
    let label_size = token("text-mono-label", None);
    assert_eq!(value(css, "font-size"), "var(--lc-text-mono-label)");
    assert_eq!(value(css, "text-transform"), "uppercase");
    assert_eq!(value(css, "box-shadow"), "-14px 0 10px 2px var(--lc-diff-surface)");
    let rt = window("```typescript\ncart.total\n```");
    let card = role(&rt, "code").rect;
    let badge = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("language")).unwrap();
    let [x, y, w, _] = badge.rect;
    near(y - card[1], 1.0 + px(value(css, "top")), "badge top inside the border");
    near(card[0] + card[2] - x - w, 1.0 + px(value(css, "right")), "badge right inside the border");
    near(words(&rt, "TYPESCRIPT").rect[3], label_size * number(value(last_rule(".lc-code", "line-height"), "line-height")), "label height");
    let pose = rt.presented_pose("language").unwrap();
    assert!(pose.shadows().iter().any(|s| s.x == -14.0 && s.blur == 10.0 && s.spread == 2.0));
}

#[test]
fn a_long_code_line_scrolls_inside_its_card_not_the_thread() {
    let css = last_rule(".lc-code", "overflow-x");
    assert_eq!(value(css, "overflow-x"), "auto");
    let line = "only one very long line ".repeat(90) + "ending";
    let mut rt = window(&format!("Before.\n\n```text\n{line}\n```\n\nAfter."));
    let card = role(&rt, "code").rect;
    let prose = words(&rt, "After.").rect;
    let before = words(&rt, &line);
    assert!(before.rect[2] > card[2] * 2.0);
    rt.wheel_xy(card[0] + card[2] / 2.0, card[1] + card[3] / 2.0, -350.0, 0.0);
    rt.frame(0.032);
    rt.frame(0.2);
    assert_ne!(words(&rt, &line).rect[0], before.rect[0], "wheel scrolls code");
    assert_eq!(role(&rt, "code").rect, card);
    assert_eq!(words(&rt, "After.").rect, prose);
}

#[test]
fn code_with_a_language_scrolls_far_enough_to_clear_its_badge() {
    let rule = last_rule(".lc-code:has(.lc-code__lang) code", "padding-right");
    let reserve = number(value(rule, "padding-right"));
    let line = "one very long command ".repeat(70);
    let scrolled = |lang| {
        let mut rt = window(&format!("```{lang}\n{}\n```", line.trim_end()));
        let code = role(&rt, "code");
        let scroll = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("scroll")
            && e.path.starts_with(&(code.path.clone()+"/"))).expect("the code's own viewport");
        let controls = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("reply-code-actions-0")).unwrap();
        assert!(scroll.rect[0] + scroll.rect[2] <= controls.rect[0] + 0.5,
            "the drawn horizontal viewport ends before the new corner actions");
        rt.wheel_xy(scroll.rect[0] + scroll.rect[2] / 2.0, scroll.rect[1] + scroll.rect[3] / 2.0, -100_000.0, 0.0);
        rt.frame(0.032);
        rt.frame(0.2);
        let words = words(&rt, line.trim_end());
        assert!(words.rect[0]+words.rect[2] <= scroll.rect[0]+scroll.rect[2]+0.5,
            "the last code word can actually be read at maximum scroll");
        (words.scrolled[0], scroll.rect[2])
    };
    // shell.css:16306–16308 still requires exactly 96px after a
    // labelled code line. The new corner controls are outside the
    // measured scroll viewport, so its width difference contributes
    // independently to maximum scroll. Subtract it instead of claiming
    // the code viewport's width was unchanged.
    let (labelled, labelled_width) = scrolled("text");
    let (bare, bare_width) = scrolled("");
    near(labelled - bare - (bare_width - labelled_width), reserve, "room after the last code word");
}

// case: reads a fence with no language
#[test]
fn an_unnamed_fence_shows_its_words_without_a_language_badge() {
    let rt = window("```\nplain\n```");
    let code = role(&rt, "code");
    assert!(words(&rt, "plain").path.starts_with(&code.path));
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("language")));
}

// case: pulls a fenced block out of the prose around it
#[test]
fn a_diff_keeps_its_language_and_its_own_card_between_the_words() {
    let rt = window("Here is the patch:\n```diff\n-const a = 1\n+const a = 2\n```\nApply it when ready.");
    let card = role(&rt, "code");
    assert!(words(&rt, "Here is the patch:").rect[1] < card.rect[1]);
    assert!(words(&rt, "-const a = 1\n+const a = 2").path.starts_with(&card.path));
    assert!(words(&rt, "DIFF").path.starts_with(&card.path));
    assert!(words(&rt, "Apply it when ready.").rect[1] > card.rect[1] + card.rect[3]);
}
