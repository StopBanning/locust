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
