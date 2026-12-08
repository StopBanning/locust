//! Measured Settings layout; Electron's tests don't measure the rows' boxes.
use super::*;

#[test]
fn the_account_rows_inherit_the_css_leading_and_keep_buttons_inside_their_borders() {
    // AgentAccountsSettings.tsx:60–86; shell.css:24–29,686–696,24732–24770.
    // Electron measured 60.828125 for a one-line-account row including its lower hairline.
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let (mut fixture, host, _, _) = super::account_runtime_mount_tests::fixture();
            let mut s = std::mem::take(&mut fixture.state);
            s.appearance = Some(dark);
            let account = host.add("claude", "Studio").unwrap();
            reload(&mut s);
            let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
            let mut text = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            text.set_font_smoothing(smoothing);
            let mut window = rune::Runtime::with_text(s, |s, cx| crate::settings_panel::view(s, &Palette::new(cx.system_dark())),
                (976.0, 1800.0), rune::Env::new(dark, 1.0), text);
            window.frame(0.0);
            let nodes = window.elements();
            let get = |key: &str| nodes.iter().find(|n| n.key.as_deref() == Some(key)).unwrap();
            let short = &account.id[8..16];
            let row = get(&format!("account-{short}"));
            let line = get(&format!("account-rule-{short}"));
            let btn = get(&format!("account-rename-{short}"));
            let index = nodes.iter().position(|n| n.key == btn.key).unwrap();
            let label = nodes.iter().find(|n| n.parent == Some(index) && n.text.as_deref() == Some("Rename")).unwrap();
            let outer = &nodes[row.parent.unwrap()]; // The native padding is on the account's outer column.
            assert!((outer.rect[3] + line.rect[3] - 60.828125).abs() < 0.08, "{outer:?}");
            assert_eq!(line.rect[3], 1.0);
            assert_eq!(btn.rect[3], 28.0);
            assert!((label.rect[0] - btn.rect[0] - 9.0).abs() < 0.05, "{btn:?} {label:?}");
            assert!((btn.rect[2] - label.rect[2] - 18.0).abs() < 0.05, "{btn:?} {label:?}");
        }
    }
}

// case: AgentAccountsSettings.tsx:68–72,97–104; shell.css:10846–10862,24740–24744,24770–24780.
#[test]
fn the_activated_account_field_paints_the_focus_edge_glow_and_muted_add_note() {
    use super::account_runtime_mount_tests::{fixture, held_press};

    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let focused = css.split_once(".lc-input:focus-visible {").unwrap().1.split_once('}').unwrap().0;
    assert!(focused.contains("border-color: var(--lc-focus-edge)"));
    assert!(focused.contains("box-shadow: 0 0 0 3px var(--lc-focus-glow)"));
    assert!(css.contains("width: 200px;\n  height: 28px;"));
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let (mut fixture, _, _, _) = fixture();
            let mut s = std::mem::take(&mut fixture.state);
            s.appearance = Some(dark);
            let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            fonts.set_font_smoothing(smoothing);
            let mut rt = rune::Runtime::with_text(s, |s, cx| crate::settings_panel::view(s, &Palette::new(cx.system_dark())),
                (1215.0, 1800.0), rune::Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            held_press(&mut rt, "account-add-another-claude", |_| {});
            rt.update(|_, tx| tx.scroll_into_view("account-name"));
            for _ in 0..12 { rt.frame(0.02); }
            let l = crate::look::controls::Look::new(dark);
            let nodes = rt.elements();
            let field = nodes.iter().find(|n| n.key.as_deref() == Some("account-name")).expect("in-place name field");
            assert!(field.focused);
            assert!(field.visible[2] > 0.0 && field.visible[3] > 0.0, "field must be painted: {field:?}");
            assert_eq!([field.rect[2], field.rect[3]], [200.0, 28.0]);
            for (width, token) in [(1.0, "focus-edge"), (3.0, "focus-glow")] {
                // The form's entering opacity multiplies both outlines in the paint instance.
                let color = l.c(token).premul(field.opacity);
                assert!(rt.instances.iter().any(|i| {
                    i.fill == [0.0; 4] && i.params[0] == width
                        && i.border.iter().zip(color).all(|(a, b)| (*a - b).abs() < 0.002)
                        && (i.rect[0] - field.rect[0]).abs() <= 3.0
                        && (i.rect[1] - field.rect[1]).abs() <= 4.0
                }), "{token} is painted around the focused account field in dark={dark}");
            }
            let note = nodes.iter().find(|n| n.key.as_deref() == Some("account-add-note")).expect("add note is drawn");
            assert_eq!(note.text_color, Some(l.c("text-muted")), "add note takes the account-state ink");
        }
    }
}

// case: AgentAccountsSettings.tsx:85–92 and shell.css:24788–24798,25731–25736.
#[test]
fn the_account_home_under_the_removal_question_fits_the_mono_note_measure() {
    use super::account_runtime_mount_tests::{fixture, held_press};

    // The app draws with its own families: measure the 58ch cap with the same ones the window used.
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let (mut rt, service, _, _) = fixture();
    let account = service.add("claude", "Studio").unwrap();
    rt.update(|s, _| reload(s));
    rt.frame(0.02);
    held_press(&mut rt, &format!("account-remove-{}", &account.id[8..16]), |_| {});
    assert_eq!(rt.state.agent_accounts.form(Agent::Claude).removing.as_ref(), Some(&account),
        "the on-screen Remove button opens the confirmation");
    let nodes = rt.elements();
    let get = |key| nodes.iter().find(|n| n.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"));
    let home = get("account-remove-home");
    let confirm = get("account-remove-confirm");
    assert_eq!(home.text.as_deref(), service.home_for(&account.id).to_str());
    assert_eq!(nodes[home.parent.unwrap()].key, confirm.key);
    let style = rune::TextStyle {
        size: 12.0, line_height: 12.0 * 1.42, ..type_::BODY.mono()
    };
    let lines = (home.rect[3] / style.line_height).round();
    assert!(lines >= 1.0 && (home.rect[3] - lines * style.line_height).abs() < 0.02,
        "Settings note line height through every line of the home path: {home:?}");
    assert!(home.rect[2] <= 58.0 * rune::text::advance("0", style) + 0.01, "58ch cap: {home:?}");
}

// case: AgentAccountsSettings.tsx:94 and shell.css:24758–24760 — the existing UsageMeters take a full row.
#[test]
fn only_the_matching_accounts_usage_is_given_a_full_line_before_the_rule() {
    use super::account_runtime_mount_tests::fixture;

    let (mut rt, service, _, _) = fixture();
    let reported = service.add("codex", "Studio").unwrap();
    let other = service.add("codex", "Personal").unwrap();
    rt.update(|s, _| {
        reload(s);
        s.usage_readings.insert(
            locust_core::agent_accounts::usage_key("codex", Some(&reported.id)),
            "weekly window 64% used · 5-hour window 15% left".into(),
        );
    });
    rt.frame(0.0);
    let nodes = rt.elements();
    let get = |key: &str| nodes.iter().find(|n| !n.exiting && n.key.as_deref() == Some(key));
    let short = &reported.id[8..16];
    let row = get(&format!("account-{short}")).expect("account still present");
    let band = get(&format!("account-usage-{short}")).expect("the existing usage meters are mounted");
    let rule = get(&format!("account-rule-{short}")).expect("row rule");
    assert_eq!(band.rect[2], row.rect[2], "usage must take a full account line");
    assert!(band.rect[1] >= row.rect[1] + row.rect[3]);
    assert!(band.rect[1] + band.rect[3] <= rule.rect[1]);
    let index = nodes.iter().position(|e| e.path == band.path).unwrap();
    assert!(nodes.iter().any(|e| e.parent == Some(index) && e.key.as_deref() == Some("usage-meters")));
    assert!(get(&format!("account-usage-{}", &other.id[8..16])).is_none(), "no reading, no usage row");
}
