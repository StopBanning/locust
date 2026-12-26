//! Electron TerminalPanel.tsx:115 enables xterm 6.0.0 screen reader mode;
//! AccessibilityManager.ts:177–196 supplies complete rows and their positions.
use super::*;
use serde_json::Value;

#[inline(never)]
fn state() -> State {
    let mut s = State::default();
    s.terminal.open = true;
    let mut parser = terminal::parser(3, 32);
    parser.process(b"\x1b]0;not a buffer row\x07");
    parser.process("older one\r\nolder two\r\nwhole 界 line\r\nlast prompt\r\n".as_bytes());
    s.terminal.preview = Some(parser);
    s
}

fn view(s: &State, _: &mut rune::Cx<State>) -> El {
    super::view_in(s, &Palette::new(true), Some(1400.))
}

#[inline(never)]
fn mounted() -> Box<rune::Runtime<State>> {
    Box::new(rune::Runtime::new(state(), view, (1400., 800.), rune::Env::new(true, 1.)))
}

fn find<'a>(n: &'a Value, key: &str) -> Option<&'a Value> {
    if n["key"] == key {
        return Some(n);
    }
    n["children"].as_array()?.iter().find_map(|c| find(c, key))
}

fn assert_rows(rt: &rune::Runtime<State>, expected: &[(&str, usize)]) {
    let tree = rt.accessibility_json();
    assert!(!tree.to_string().contains("not a buffer row"), "OSC title is not terminal screen output");
    let list = find(&tree, "terminal-output").expect("terminal's visible buffer in accessibility tree");
    assert_eq!(list["role"], "list");
    assert_eq!(list["setSize"], 5);
    let rows = list["children"].as_array().expect("accessible rows");
    assert_eq!(rows.len(), expected.len());
    for (row, &(words, pos)) in rows.iter().zip(expected) {
        assert_eq!(row["role"], "list-item");
        if words == "\u{a0}" {
            // xterm gives an empty row NBSP; Rune's accessibility adapter
            // strips whitespace-only names (a11y/node.rs:135). The blank
            // row still occupies its own place in the retained list.
            assert!(row["name"].is_null());
        } else {
            assert_eq!(row["name"], words);
        }
        assert_eq!(row["position"], pos);
        assert!(row["children"].as_array().is_none_or(|v| v.is_empty()),
            "a whole line is not read again as individual cells: {row}");
    }
}

#[test]
fn terminal_buffer_reads_whole_lines_with_their_retained_positions() {
    let mut rt = mounted();
    rt.frame(0.);
    assert_rows(&rt, &[("whole 界 line", 3), ("last prompt", 4), ("\u{a0}", 5)]);
    // The same mounted pane draws the earlier retained viewport; the
    // accessibility list reports the absolute row indexes rather than 1–3
    // in every viewport. No system terminal or user contents are opened.
    rt.update(|s, _| s.terminal.preview.as_mut().unwrap().screen_mut().set_scrollback(2));
    rt.frame(0.016);
    assert_rows(&rt, &[("older one", 1), ("older two", 2), ("whole 界 line", 3)]);
}

#[cfg(unix)]
#[inline(never)]
fn live_state() -> State {
    let mut s = State::default();
    s.terminal.open = true;
    let term = terminal::Terminal::open(&std::env::temp_dir(), std::path::Path::new("/bin/sh"), &["-c", "printf 'live prompt '; read a; printf 'received'"]).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !crate::invariants::lock(&term.screen).announcement().contains("live prompt") {
        assert!(std::time::Instant::now() < until, "the stand-in printed its prompt");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    s.terminal.tabs.push(term.into());
    // The same existing terminal poll that publishes the worker's receipt.
    super::poll(&mut s);
    s
}

#[cfg(unix)]
fn live_view(s: &State, _: &mut rune::Cx<State>) -> El {
    row().w_full().h_full().child(text("Next").key("outside-terminal")
        .w(100.).h(50.).focusable(true).role("button").on_press(|_: &mut State| {}))
        .child(super::view_in(s, &Palette::new(true), Some(1400.)))
}

#[cfg(unix)]
#[inline(never)]
fn live_mounted() -> Box<rune::Runtime<State>> {
    Box::new(rune::Runtime::new(live_state(), live_view, (1400., 800.), rune::Env::new(true, 1.)))
}

#[test]
#[cfg(unix)]
fn terminal_announces_actual_output_politely_and_clears_on_focus_leaving() {
    let mut rt = live_mounted();
    rt.frame(0.);
    let tree = rt.accessibility_json();
    let wrapper = find(&tree, "terminal-announcement").expect("the actual live region");
    let region = &wrapper["children"][0];
    assert_eq!(region["role"], "status");
    assert_eq!(region["name"], "live prompt ");
    assert!(region["states"].as_array().unwrap().iter().any(|s| s == "live-polite"));
    rt.key(KeyEvent { key: Key::Text("typed-only".into()), mods: Default::default() });
    rt.frame(0.016);
    rt.key(KeyEvent { key: Key::Enter, mods: Default::default() });
    rt.frame(0.016);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        rt.update(|s, _| { super::poll(s); });
        rt.frame(0.016);
        let tree = rt.accessibility_json();
        let region = &find(&tree, "terminal-announcement").unwrap()["children"][0];
        let words = region["name"].as_str().unwrap_or_default();
        assert!(!words.contains("typed-only"), "actual input is not read twice: {words}");
        if words.contains("received") { break; }
        assert!(std::time::Instant::now() < deadline, "the actual key delivered the stand-in answer");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let outside = rt.elements().iter().find(|e| e.key.as_deref() == Some("outside-terminal")).unwrap().rect;
    rt.pointer_down(outside[0]+5., outside[1]+5.);
    rt.pointer_up(outside[0]+5., outside[1]+5.);
    rt.frame(0.016);
    assert!(find(&rt.accessibility_json(), "terminal-announcement").unwrap()["children"][0]["name"].is_null());
}
