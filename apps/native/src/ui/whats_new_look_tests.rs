//! WhatsNew.tsx drawn as Electron's stylesheet lays it out: the builds `--lc-space-7` apart over hairlines, the date and
//! its badge at either end, the group labels in the round-1 override, Show older versions as a button, the settings
//! note, and the splash as a dialog. Electron's cases for what it says are in whats_new_reads_tests; these measure what
//! its CSS decides, each value read from shell.css and the tokens (the repository's copy matches 3f8b2e0b2 in every rule
//! read here).
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let start = SHELL_CSS.find(&head).unwrap_or_else(|| panic!("no `{selector}` rule in shell.css")) + head.len();
    let body = &SHELL_CSS[start..];
    &body[..body.find('}').expect("a closed rule")]
}

/// The last rule whose selector list names `member` on a line of its own (`member,` or `member {`).
fn listed_rule(member: &str) -> &'static str {
    let mut found = None;
    for (at, _) in SHELL_CSS.match_indices(&format!("\n{member},")).chain(SHELL_CSS.match_indices(&format!("\n{member} {{"))) {
        let open = at + SHELL_CSS[at..].find('{').unwrap() + 1;
        if found.is_none_or(|f| open > f) {
            found = Some(open);
        }
    }
    let open = found.unwrap_or_else(|| panic!("no rule lists `{member}`"));
    let body = &SHELL_CSS[open..];
    &body[..body.find('}').unwrap()]
}

fn decl_in(rule: &str, property: &str) -> String {
    rule.split(';')
        .filter_map(|d| d.split_once(':'))
        .find(|(p, _)| p.trim() == property)
        .map(|(_, v)| v.trim().to_owned())
        .unwrap_or_else(|| panic!("no `{property}` in {rule}"))
}

fn decl(selector: &str, property: &str) -> String {
    decl_in(rule(selector), property)
}

fn px(l: &crate::look::controls::Look, value: &str) -> f32 {
    let value = value.trim();
    if let Some(token) = value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')) {
        return l.t.px(token);
    }
    value.strip_suffix("px").and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{value} is not px"))
}

fn colour(l: &crate::look::controls::Look, value: &str) -> Color {
    let value = value.trim();
    let value = value.rsplit(' ').next().unwrap();
    l.c(value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{value} is not a token")))
}

const NOTES: &str = "## 0.281.0 - 2026-09-23\n\n### New\n\n- **What's new, in Settings.** Every version.\n\n### Improved\n\n- No banner.\n\n## 0.280.0 - 2026-09-22\n\n- An old change.\n\n## 0.279.0\n\n- Undated.\n";

fn whats_new(notes: &str, shown: usize) -> Runtime<State> {
    let mut s = State::default();
    s.settings_panel.open = true;
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::WhatsNew);
    s.home.changelog = changelog::entries(notes);
    s.home.changelog_read = true;
    s.home.changelog_shown = shown;
    let mut rt = Runtime::new(s, crate::view, (1200.0, 3000.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.05);
    }
    rt
}

fn splash(size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    home_scene(&mut s);
    s.home.splash_entries = changelog::entries("## 0.277.0 - 2026-09-22\n<!-- big -->\n\n- **Every teammate is a bot.**\n\n## 0.276.0 - 2026-09-21\n<!-- big -->\n\n- Faces.\n");
    s.home.splash_open = true;
    let mut rt = Runtime::new(s, crate::view, size, Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.05);
    }
    rt
}

fn by_key(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn texted(rt: &Runtime<State>, words: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(words))).unwrap_or_else(|| panic!("no {words:?}"))
}

#[test]
fn the_builds_stand_24_apart_over_a_hairline_and_the_first_starts_8_down_with_none() {
    let rt = whats_new(NOTES, changelog::WHATS_NEW_PAGE);
    let l = crate::look::controls::Look::new(true);
    let [first, second, third] = ["0.281.0", "0.280.0", "0.279.0"].map(|v| by_key(&rt, &format!("release-{v}")));
    // The head's top: the badge, the taller of the two on their one bottom line.
    let [d1, d2, _] = ["0.281.0", "0.280.0", "0.279.0"].map(|v| by_key(&rt, &format!("release-version-{v}")));
    let padding = px(&l, decl(".lc-release", "padding").split_whitespace().next().unwrap());
    let first_top = px(&l, &decl(".lc-release:first-child", "padding-top"));
    assert_eq!(d1.rect[1], first.rect[1] + first_top, "the first build `--lc-space-4` down");
    assert_eq!(d2.rect[1], second.rect[1] + padding, "the others `--lc-space-7` down");
    assert_eq!(second.rect[1], first.rect[1] + first.rect[3], "one build straight after the other");
    assert_eq!(third.rect[1], second.rect[1] + second.rect[3]);
    assert_eq!(decl(".lc-release:first-child", "border-top"), "0");
    assert_eq!(first.border_width, 0.0, "no line over the first");
    assert_eq!(second.border, colour(&l, &decl(".lc-release", "border-top")), "a hairline over the next");
    assert_eq!(second.border_width, px(&l, decl(".lc-release", "border-top").split_whitespace().next().unwrap()), "one pixel of it");
    assert_eq!(third.border, l.c("border-hairline"));
    let list = by_key(&rt, "whats-new");
    assert_eq!(first.rect[1], list.rect[1]);
}

#[test]
fn the_date_is_the_prose_size_at_600_and_the_version_a_mono_badge_at_the_other_end() {
    for dark in [true, false] {
        let mut rt = whats_new(NOTES, changelog::WHATS_NEW_PAGE);
        rt.state.appearance = Some(dark);
        rt.invalidate();
        for _ in 0..20 {
            rt.frame(0.05);
        }
        let l = crate::look::controls::Look::new(dark);
        let date = by_key(&rt, "release-date-0.281.0");
        let badge = by_key(&rt, "release-version-0.281.0");
        let release = by_key(&rt, "release-0.281.0");
        assert_eq!(type_::RELEASE_DATE.size, px(&l, &decl(".lc-release__date", "font-size")));
        assert_eq!(type_::RELEASE_DATE.weight, decl(".lc-release__date", "font-weight").parse::<f32>().unwrap());
        assert_eq!(date.text_color, Some(colour(&l, &decl(".lc-release__date", "color"))));
        assert_eq!(badge.rect[0] + badge.rect[2], release.rect[0] + release.rect[2], "`space-between`: the badge at the end");
        assert!((badge.rect[1] + badge.rect[3] - (date.rect[1] + date.rect[3])).abs() < 0.5, "one line under both");
        assert_eq!(badge.text_color, Some(colour(&l, &decl(".lc-release__version", "color"))));
        assert_eq!(badge.fill, colour(&l, &decl(".lc-release__version", "background")));
        assert_eq!(badge.border, colour(&l, &decl(".lc-release__version", "border")));
        assert_eq!(badge.radius, px(&l, &decl(".lc-release__version", "border-radius")));
        assert_eq!(type_::BODY.size, px(&l, &decl(".lc-release__version", "font-size")));
        let pads: Vec<f32> = decl(".lc-release__version", "padding").split_whitespace().map(|v| px(&l, v)).collect();
        let (w, h) = rune::text::measure("0.281.0", &[], type_::BODY.mono(), None);
        assert!((badge.rect[2] - (w + 2.0 * pads[1])).abs() < 0.5, "`--lc-space-3` either side: {}", badge.rect[2]);
        assert!((badge.rect[3] - (h + 2.0 * pads[0])).abs() < 0.5, "2 over and under: {}", badge.rect[3]);
    }
}

#[test]
fn a_group_says_its_label_in_12_at_600_secondary_4_down_over_its_text_in_secondary() {
    let rt = whats_new(NOTES, changelog::WHATS_NEW_PAGE);
    let l = crate::look::controls::Look::new(true);
    let label = by_key(&rt, "release-label-0.281.0-0");
    let group = by_key(&rt, "release-group-0.281.0-0");
    let late = listed_rule(".lc-release__label");
    assert_eq!(type_::FACT_LABEL.size, px(&l, &decl_in(late, "font-size")));
    assert_eq!(type_::FACT_LABEL.weight, decl_in(late, "font-weight").parse::<f32>().unwrap());
    assert_eq!(decl_in(late, "text-transform"), "none");
    assert_eq!(label.text.as_deref(), Some("New"), "as written, not in capitals");
    assert_eq!(label.text_color, Some(colour(&l, &decl_in(late, "color"))));
    // A block across the group, as `.lc-release__label` is; one line of the UI face at that size.
    let (_, h) = rune::text::measure("New", &[], type_::FACT_LABEL, None);
    assert_eq!(label.rect[3], h, "the UI face at that size");
    assert_eq!(label.rect[2], group.rect[2]);
    assert_eq!(label.rect[1], group.rect[1] + px(&l, decl(".lc-release__label", "margin").split_whitespace().next().unwrap()), "`--lc-space-2` down");
    let words = texted(&rt, "Every version.");
    assert_eq!(words.text_color, Some(colour(&l, &decl(".lc-release__text", "color"))), "the text in secondary ink");
    let text = by_key(&rt, "release-text-0.281.0-0");
    assert!((text.rect[1] - (label.rect[1] + label.rect[3] + px(&l, &decl(".lc-release__group", "gap")))).abs() < 0.5, "`--lc-space-2` under the label");
    let release = by_key(&rt, "release-0.281.0");
    let date = by_key(&rt, "release-date-0.281.0");
    assert!((group.rect[1] - (date.rect[1] + date.rect[3].max(by_key(&rt, "release-version-0.281.0").rect[3]) + px(&l, &decl(".lc-release", "gap")))).abs() < 1.0, "`--lc-space-4` under the head");
    let _ = release;
}

#[test]
fn show_older_versions_is_a_button_on_the_left_16_under_the_last_build() {
    let rt = whats_new(NOTES, 2);
    let l = crate::look::controls::Look::new(true);
    let more = by_key(&rt, "whats-new-more");
    let last = by_key(&rt, "release-0.280.0");
    assert_eq!(more.rect[0], last.rect[0], "`align-self: flex-start`");
    assert_eq!(more.rect[1], last.rect[1] + last.rect[3] + px(&l, &decl(".lc-whatsnew__more", "margin-top")), "`--lc-space-6` under it");
    assert_eq!(more.rect[3], px(&l, &decl(".lc-button", "height")));
    assert_eq!(more.fill, colour(&l, &decl(".lc-button", "background")));
    assert_eq!(more.role, "button");
    let mut rt = rt;
    let (x, y) = rt.find("whats-new-more").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert_eq!(rt.state.home.changelog_shown, 3, "the rest, up to thirty more");
}

#[test]
fn shipped_without_its_changelog_says_so_as_the_settings_note() {
    let rt = whats_new("# Changelog\n", changelog::WHATS_NEW_PAGE);
    let l = crate::look::controls::Look::new(true);
    let note = by_key(&rt, "whats-new-empty");
    assert_eq!(note.text.as_deref(), Some(changelog::EMPTY));
    assert_eq!(note.text_color, Some(colour(&l, &decl(".lc-settings__note", "color"))));
    let (w, _) = rune::text::measure(changelog::EMPTY, &[], type_::BODY, None);
    assert!(note.rect[2] >= w.min(1000.0) - 0.5, "the description size");
    assert_eq!(type_::BODY.size, px(&l, &decl(".lc-settings__note", "font-size")));
}

#[test]
fn the_splash_is_a_620_dialog_or_the_window_less_32_with_the_x_in_its_head() {
    let rt = splash((1215.0, 800.0));
    let l = crate::look::controls::Look::new(true);
    let dialog = by_key(&rt, "whats-new-splash");
    assert_eq!(decl(".lc-whatsnew__splash", "width"), "min(620px, calc(100% - var(--lc-space-8)))");
    assert_eq!(dialog.rect[2], 620.0);
    assert_eq!(dialog.role, "dialog");
    assert_eq!(dialog.fill, colour(&l, &decl(".lc-dialog", "background")));
    assert_eq!(dialog.radius, px(&l, &decl(".lc-dialog", "border-radius")));
    let narrow = splash((560.0, 800.0));
    assert_eq!(by_key(&narrow, "whats-new-splash").rect[2], 560.0 - l.t.px("space-8"));
    let title = by_key(&rt, "dialog-title");
    assert_eq!(title.text.as_deref(), Some(changelog::SPLASH_TITLE));
    let close = by_key(&rt, "whats-new-close");
    assert_eq!(close.rect[2], px(&l, &decl(".lc-dialog__close", "width")));
    assert_eq!(close.rect[0] + close.rect[2], dialog.rect[0] + dialog.rect[2] - 1.0 - 12.0, "the X at the head's end");
    assert!(rt.elements().iter().all(|e| e.text.as_deref() != Some("Close")), "an X, not the word");
    // The body: 18 in from the edge, the builds in it.
    let date = by_key(&rt, "release-date-0.277.0");
    assert_eq!(date.rect[0], dialog.rect[0] + 1.0 + px(&l, &decl(".lc-dialog__body", "padding")));
    let mut rt = rt;
    let (x, y) = rt.find("whats-new-close").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert!(!rt.state.home.splash_open);
    assert_eq!(rt.state.home.seen_version.as_deref(), Some(rt.state.home.current_version.as_str()), "seen once closed");
}

#[test]
fn the_splash_foot_is_see_every_version_then_got_it_filled() {
    let rt = splash((1215.0, 800.0));
    let l = crate::look::controls::Look::new(true);
    let dialog = by_key(&rt, "whats-new-splash");
    let see = by_key(&rt, "whats-new-see-every");
    let got = by_key(&rt, "whats-new-got-it");
    assert_eq!(see.rect[0], dialog.rect[0] + 1.0 + 20.0, "the foot's 20 in");
    assert_eq!(got.rect[0], see.rect[0] + see.rect[2] + 10.0);
    assert_eq!(see.rect[3], px(&l, &decl(".lc-button", "height")));
    assert_eq!(see.border, colour(&l, &decl(".lc-button", "border")));
    assert_eq!(got.rect[3], px(&l, &decl(".lc-primarybutton", "height")));
    assert_eq!(got.fill, colour(&l, &decl(".lc-primarybutton", "background")));
    let words = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(changelog::GOT_IT)).unwrap();
    assert_eq!(words.text_color, Some(colour(&l, &decl(".lc-primarybutton", "color"))));
    // The two builds in the body: the second over a hairline, the first with none.
    assert_eq!(by_key(&rt, "release-0.277.0").border_width, 0.0);
    assert_eq!(by_key(&rt, "release-0.276.0").border, l.c("border-hairline"));
}
