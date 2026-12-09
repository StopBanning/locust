//! Select.tsx's active option is what a keyboard user has moved to, not the stored value.
use super::*;

const KEY: &str = "settings-a11y-fixture";
const OPTIONS: [(&str, &str, bool); 3] = [
    ("cadence-20", "Every 20 minutes", false),
    ("cadence-30", "Every 30 minutes", true),
    ("cadence-60", "Every hour", false),
];

fn draw(s: &State, cx: &mut Cx<State>) -> El {
    let l = Look::new(cx.system_dark());
    let opts = OPTIONS.map(|(key, words, disabled)| SelectOption { key: key.into(), words: words.into(), disabled });
    let spec = || Select {
        key: KEY, label: "How often Scout looks", current: Some(0), options: &opts,
        disabled: false, width: 192.0, choose: |s, i| s.composer_note = Some(OPTIONS[i].1.into()),
    };
    col().w_full().h_full()
        .child(select(&l, s, spec()))
        .children(select_menu(&l, s, spec()))
}

fn node<'a>(tree: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if tree["key"] == key { return Some(tree); }
    tree["children"].as_array()?.iter().find_map(|n| node(n, key))
}

fn select_node(rt: &rune::Runtime<State>) -> serde_json::Value {
    node(&rt.accessibility_json(), KEY).expect("trigger in tree").clone()
}

// case: Select.tsx:329–345 — the expanded combobox points to the highlighted row while focus and committed selection stay on the trigger.
#[test]
fn settings_select_exposes_the_scoped_keyboard_highlight_without_committing_it() {
    for dark in [false, true] {
        let mut rt = rune::Runtime::new(State::default(), draw, (480.0, 480.0), rune::Env::new(dark, 1.0));
        rt.set_tab_visits_controls(true);
        rt.frame(0.0);
        assert!(select_node(&rt)["activeDescendant"].is_null());
        let (x, y) = rt.find(KEY).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        let face = select_node(&rt);
        assert_eq!(face["activeDescendant"], "cadence-20");
        assert_eq!(face["name"], "How often Scout looks");
        assert_eq!(face["value"], "Every 20 minutes");
        assert!(face["states"].as_array().unwrap().iter().any(|state| state == "focused"));

        rt.key(rune::Key::Down.into());
        rt.frame(0.016);
        let face = select_node(&rt);
        assert_eq!(face["activeDescendant"], "cadence-60", "skip the disabled option announced by the list");
        assert_eq!(face["value"], "Every 20 minutes", "ArrowDown is not a commit");
        assert!(rt.state.composer_note.is_none());

        rt.key(rune::Key::Escape.into());
        rt.frame(0.016);
        assert!(select_node(&rt)["activeDescendant"].is_null());
        assert!(!rt.state.settings_panel.select.is_open(KEY));
        assert!(rt.state.composer_note.is_none(), "Escape leaves the old selection");
    }
}

// case: Select.tsx:290–292,339–340 — a hovered enabled option becomes the announced descendant without receiving focus.
#[test]
fn a_hovered_settings_option_becomes_the_active_descendant_not_the_committed_value() {
    let mut rt = rune::Runtime::new(State::default(), draw, (480.0, 480.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let (x,y) = rt.find(KEY).unwrap();
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.016);
    let (x,y) = rt.find("cadence-60").unwrap();
    rt.pointer_move(x,y);
    rt.frame(0.016);
    let face = select_node(&rt);
    assert_eq!(face["activeDescendant"], "cadence-60");
    assert_eq!(face["value"], "Every 20 minutes");
    assert!(face["states"].as_array().unwrap().iter().any(|state| state == "focused"));
    assert!(rt.state.composer_note.is_none());
}
