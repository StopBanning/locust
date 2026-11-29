//! Geometry and colors without a picture-reference update. The interactive
//! cases are driven through the whole window in compact_from_the_ring_tests.
use super::*;

const SOURCE: &str = include_str!("../../../desktop/src/renderer/src/components/ContextRing.tsx");
const CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn colour(name: &str, dark: bool) -> Color {
    let (dark_css, light_css) = CSS.split_once(":root[data-theme='light']").unwrap();
    let css = if dark { dark_css } else { light_css };
    let declaration = format!("--lc-{name}:");
    let value = css.lines()
        .find_map(|line| line.trim().strip_prefix(&declaration))
        .expect("Electron declares this colour in both themes");
    crate::look::parse_color(value.trim().trim_end_matches(';')).unwrap()
}

fn window(dark: bool) -> rune::Runtime<State> {
    let mut s = State::default();
    s.browser.initialized = true;
    s.appearance = Some(dark);
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_wren".into(), name: "Wren".into(), role: String::new(),
            runtime: Some("claude".into()), model: None, account: None, busy: false,
            runs_in: "ask".into(), folder: None },
        conversation: Conversation { conversation_id: Some("m".into()), turns: vec![] },
        items: vec![], dir: Default::default(), worker: None,
        snapshot: ledger::Snapshot {
            context: Some(locust_core::context_usage::Reading { used: 50_000, window: 200_000, percent: 25 }),
            ..Default::default()
        },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 900.0), rune::Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

// Electron has no test for these circle attributes; ContextRing.tsx:73–89
// is the reference. The icon shown on this window must use that geometry.
#[test]
fn the_context_track_keeps_electrons_fractional_stroke_and_own_ink() {
    assert!(SOURCE.contains("const size = 14"));
    assert!(SOURCE.contains(r#"r={6.25} fill="none" stroke="var(--lc-contextring-track)" strokeWidth={1.5}"#));
    assert_eq!(CONTEXT_TRACK.view, 14.0);
    assert!(CONTEXT_TRACK.body.contains(r#"r="6.25" fill="none" stroke="currentColor" stroke-width="1.5""#));
    for dark in [true, false] {
        let rt = window(dark);
        let track = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("context-ring-track"))
            .expect("composer draws the context track");
        assert_eq!(track.rect[2..], [14.0, 14.0]);
        assert_eq!(track.text_color, Some(colour("contextring-track", dark)));
    }
}

// Electron has no separate test for the token switch; ContextRing.tsx:77.
#[test]
fn the_context_slice_uses_its_own_fill_until_four_fifths() {
    assert!(SOURCE.contains("reading.percent >= 80 ? 'var(--lc-amber)' : 'var(--lc-contextring-fill)'"));
    for dark in [true, false] {
        let look = crate::look::controls::Look::new(dark);
        assert_eq!(slice_ink(&look, 79), colour("contextring-fill", dark));
        assert_eq!(slice_ink(&look, 80), colour("amber", dark));
    }
}
