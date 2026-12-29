//! The parity harness (notes/PICTURES.md, "The element compare"): the element compare against Electron
//! (scripts/parity-compare.mjs), the in-tree register (parity/differences.tsv), the ratchet (scripts/parity-ratchet.mjs)
//! and the picture-commit check (scripts/parity-pictures.mjs). Each test drives the real script with node on a made-up
//! Rust tree and Electron dump, so none needs Electron, a release binary or a GPU.

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const NATIVE: &str = env!("CARGO_MANIFEST_DIR");

fn script(name: &str) -> PathBuf {
    Path::new(NATIVE).join("scripts").join(name)
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("locust-parity-{}-{n}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, body: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        path
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `body` (an async function body over `c`, `r` and `p`: the compare, ratchet and pictures modules, and `input`)
/// and returns what it returns, as JSON.
fn js(body: &str, input: Value) -> Value {
    let url = |name: &str| format!("file://{}", script(name).display());
    let code = format!(
        "import * as c from '{}'; import * as r from '{}'; import * as p from '{}'; import {{ readFileSync }} from 'node:fs';\n\
         const input = JSON.parse(readFileSync(0, 'utf8'));\n\
         const out = await (async () => {{ {body} }})();\n\
         process.stdout.write(JSON.stringify(out === undefined ? null : out));",
        url("parity-compare.mjs"),
        url("parity-ratchet.mjs"),
        url("parity-pictures.mjs"),
    );
    let mut child = Command::new("node")
        .args(["--input-type=module", "-e", &code])
        .current_dir(NATIVE)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("node");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)))
}

fn run(name: &str, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new("node");
    cmd.arg(script(name))
        .args(args)
        .current_dir(NATIVE)
        .env_remove("PARITY_REGISTER_APPROVED");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().expect("node")
}
fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/* A made-up pair, shaped as the two dumps are: a Rust `--tree` (paths, keys, #rrggbbaa) and an Electron element dump. */

fn rust_el(
    path: &str,
    rect: [f64; 4],
    fill: &str,
    text: Option<(&str, &str)>,
    key: Option<&str>,
) -> Value {
    let mut e = json!({"path": path, "role": "text", "rect": rect, "opacity": 1.0, "fill": fill});
    if let Some((words, colour)) = text {
        e["text"] = json!(words);
        e["color"] = json!(colour);
    }
    if let Some(k) = key {
        e["key"] = json!(k);
    }
    e
}

/// The Rust window of the pair: a title bar, a sidebar with two places, a header, a plan line, a live step whose peek
/// reads "step 2 of 3", a composer with its send button.
fn rust_tree() -> Value {
    json!({"viewport": [1215.0, 800.0], "elements": [
        rust_el("app-window", [0.0, 0.0, 1215.0, 800.0], "#121415ff", None, Some("app-window")),
        rust_el("app-window/titlebar", [0.0, 0.0, 1215.0, 38.0], "#16191aff", None, Some("titlebar")),
        rust_el("app-window/titlebar/#1", [587.0, 11.0, 41.0, 16.0], "#00000000", Some(("Locust", "#8b9190ff")), None),
        rust_el("app-window/app-body/sidebar", [0.0, 38.0, 268.0, 762.0], "#17191aff", None, Some("sidebar")),
        rust_el("app-window/app-body/sidebar/#2/sidebar-place-rooms", [139.0, 134.0, 38.0, 15.0], "#00000000", Some(("Rooms", "#c7c3bcff")), Some("sidebar-place-rooms")),
        rust_el("app-window/app-body/sidebar/#2/sidebar-place-routines", [208.0, 134.0, 48.0, 15.0], "#00000000", Some(("Routines", "#c7c3bcff")), Some("sidebar-place-routines")),
        rust_el("app-window/app-body/app-panes/#0/#0/#0/#1/#0/thread-header-name", [340.0, 48.0, 45.0, 19.0], "#00000000", Some(("Codec", "#f4f1ebff")), Some("thread-header-name")),
        rust_el("app-window/app-body/app-panes/#0/#0/#0/#1/#1/thread-header-route", [340.0, 70.0, 121.0, 15.0], "#00000000", Some(("GPT-6.1 Sol · running", "#8b9190ff")), Some("thread-header-route")),
        rust_el("app-window/app-body/app-panes/#0/#0/#1/messages/#0", [381.0, 229.0, 742.0, 17.0], "#00000000", Some(("Read the fixture", "#c7c3bcff")), None),
        rust_el("app-window/app-body/app-panes/#0/#0/#1/messages/#1", [556.0, 382.0, 76.0, 15.0], "#00000000", Some(("step 2 of 3", "#8b9190ff")), Some("live-step-peek-words")),
        rust_el("app-window/app-body/app-panes/#0/#0/#5/composer-column", [304.0, 686.0, 874.0, 114.0], "#00000000", None, Some("composer-column")),
        rust_el("app-window/app-body/app-panes/#0/#0/#5/composer-column/composer-box", [328.0, 686.0, 826.0, 56.0], "#1d1d1dff", None, Some("composer-box")),
        rust_el("app-window/app-body/app-panes/#0/#0/#5/composer-column/composer-box/send", [1107.0, 706.0, 40.0, 40.0], "#2b2f30ff", None, Some("send")),
    ]})
}

fn dom_el(text: &str, rect: [f64; 4], colour: &str, ground: &str, wh: &str) -> Value {
    json!({"kind": "text", "text": text, "rect": rect, "color": colour, "ground": ground, "align": "left", "where": wh})
}

/// Electron's twin of rust_tree, drawn the same.
fn electron_dump() -> Value {
    json!({"referee": "3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f", "viewport": [1215, 800], "elements": [
        dom_el("Locust", [587.0, 11.5, 41.0, 15.0], "#8b9190ff", "#0d0e10ff", "lc-shell > lc-titlebar > lc-titlebar__title"),
        dom_el("Rooms", [139.0, 134.0, 37.0, 15.0], "#c7c3bcff", "#0d0e10ff", "lc-shell > lc-body > lc-sidebar > lc-sidebar__nav.lc-sidebar__places"),
        dom_el("Routines", [208.0, 134.0, 47.0, 15.0], "#c7c3bcff", "#0d0e10ff", "lc-shell > lc-body > lc-sidebar > lc-sidebar__nav.lc-sidebar__places"),
        dom_el("Codec", [340.0, 48.5, 43.0, 18.0], "#f4f1ebff", "#121415ff", "lc-body > lc-workroom > lc-workroom__header > lc-workroom__name"),
        dom_el("GPT-6.1 Sol · running", [340.0, 70.0, 121.0, 15.0], "#8b9190ff", "#121415ff", "lc-body > lc-workroom > lc-workroom__header > lc-workroom__mission"),
        dom_el("Read the fixture", [381.0, 229.0, 123.0, 17.0], "#c7c3bcff", "#121415ff", "lc-workroom > lc-thread > lc-plancard > lc-plan > lc-plan__step"),
        dom_el("step 2 of 3", [556.0, 382.0, 76.0, 15.0], "#8b9190ff", "#121415ff", "lc-workroom > lc-thread > lc-livestep > lc-livestep__step"),
        {"kind": "keyed", "key": "send", "rect": [1107.0, 706.0, 40.0, 40.0], "fill": "#2b2f30ff", "ground": "#2b2f30ff",
         "where": "lc-workroom > lc-composer > lc-composer__box > lc-send"},
    ]})
}

/// Mismatches of the pair after `edit` changes the Rust tree (a JS statement over `tree`).
fn mismatches_after(edit: &str) -> Vec<Value> {
    let out = js(
        &format!(
            "const tree = input.tree; {edit}; return c.compareScene(tree, input.dom, 'made-up')"
        ),
        json!({"tree": rust_tree(), "dom": electron_dump()}),
    );
    out.as_array().unwrap().clone()
}
fn kinds(list: &[Value]) -> Vec<(String, String)> {
    list.iter()
        .map(|m| {
            (
                m["kind"].as_str().unwrap().to_owned(),
                m["subject"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}
const AT: &str =
    "const at = (words) => tree.elements.find((e) => e.text === words || e.key === words)";

/* ---------------------------------------------------------------- part 1: the element compare ----------------- */

#[test]
fn a_pair_drawn_alike_has_no_mismatch_and_no_percentage() {
    let list = mismatches_after("");
    assert!(list.is_empty(), "{list:#?}");
    let result = js(
        "return c.writeResult(input.dir, 'made-up', c.compareScene(input.tree, input.dom, 'made-up'))",
        json!({"tree": rust_tree(), "dom": electron_dump(), "dir": Temp::new().0}),
    );
    // The result is a list and its counts, never a share of pixels to rank by.
    let keys: Vec<&String> = result.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["scene", "referee", "counts", "shifts", "mismatches"]);
}

/// Electron's badges raise their first letter with CSS ::first-letter, which its dump cannot hold (shell.css:26142).
#[test]
fn a_badges_first_letter_is_raised_as_electron_shows_it_and_nothing_else_is() {
    let badge = |words: &str, wh: &str| {
        dom_el(words, [460.0, 609.0, 54.0, 14.0], "#8b9190ff", "#121415ff", wh)
    };
    let words = js(
        "return c.electronItems({ elements: input }).map((e) => e.text)",
        json!([
            badge("cancelled", "lc-receipt > lc-tag"),
            badge("not working", "lc-card > lc-connectorhealth__state.lc-connectorhealth__state--red"),
            badge("step 2 of 3", "lc-receipt > lc-tagline"),
            badge("inside", "lc-tag > lc-words"),
        ]),
    );
    assert_eq!(words, json!(["Cancelled", "Not working", "step 2 of 3", "inside"]));
}

#[test]
fn words_gone_from_rust_are_missing() {
    // The step pill's words removed (break 1).
    let list = mismatches_after(&format!("{AT}; at('step 2 of 3').text = ''"));
    assert_eq!(
        kinds(&list),
        [("missing".into(), "step 2 of 3".into())],
        "{list:#?}"
    );
    assert_eq!(list[0]["region"], "content");
}

#[test]
fn words_only_rust_shows_are_extra_and_two_words_in_one_spot_are_one_words_mismatch() {
    let list = mismatches_after(
        "tree.elements.push({path: 'app-window/app-body/app-panes/#0/#0/#1/messages/#9', rect: [700, 500, 60, 15], opacity: 1, fill: '#00000000', text: 'Only Rust', color: '#8b9190ff'})",
    );
    assert_eq!(kinds(&list), [("extra".into(), "Only Rust".into())]);
    let list = mismatches_after(&format!("{AT}; at('step 2 of 3').text = 'step 2'"));
    assert_eq!(
        kinds(&list),
        [("words".into(), "step 2 of 3".into())],
        "{list:#?}"
    );
    assert_eq!(list[0]["detail"], "Rust: step 2");
}

#[test]
fn swapped_labels_are_caught() {
    // Break 2: the sidebar's Rooms reads Routines. Both words still exist in Rust, so each is matched to the wrong place.
    let list = mismatches_after(&format!("{AT}; at('sidebar-place-rooms').text = 'Routines'; at('sidebar-place-routines').text = 'Rooms'"));
    let found = kinds(&list);
    assert!(
        found.contains(&("moved".into(), "Rooms".into()))
            && found.contains(&("moved".into(), "Routines".into())),
        "{list:#?}"
    );
}

#[test]
fn a_keyed_element_moved_6px_is_moved_and_2px_is_not() {
    // Break 3: the send button 6 px right.
    let list = mismatches_after(&format!("{AT}; at('send').rect[0] += 6"));
    assert_eq!(
        kinds(&list),
        [("moved".into(), "key:send".into())],
        "{list:#?}"
    );
    assert_eq!(list[0]["measure"], json!([6, 0]));
    assert!(
        mismatches_after(&format!("{AT}; at('send').rect[0] += 2")).is_empty(),
        "2 px is within the tolerance"
    );
    let list = mismatches_after(&format!("{AT}; at('send').rect[2] += 6"));
    assert_eq!(kinds(&list), [("resized".into(), "key:send".into())]);
}

#[test]
fn words_moved_past_2px_are_moved_and_within_are_not() {
    assert!(mismatches_after(&format!("{AT}; at('Read the fixture').rect[1] += 2")).is_empty());
    let list = mismatches_after(&format!("{AT}; at('Read the fixture').rect[1] += 2.5"));
    assert_eq!(kinds(&list), [("moved".into(), "Read the fixture".into())]);
    // A Rust row wider than the words (its allotted width) is not a size difference; narrower words are.
    assert!(mismatches_after(&format!("{AT}; at('Read the fixture').rect[2] = 900")).is_empty());
    let list = mismatches_after(&format!("{AT}; at('Read the fixture').rect[2] = 100"));
    assert_eq!(
        kinds(&list),
        [("resized".into(), "Read the fixture".into())]
    );
}

/// The pair with a third line in the content, so the region has the SHIFT_MIN words a median needs; `edit` runs after.
fn shifted_after(edit: &str) -> Vec<Value> {
    let out = js(
        &format!(
            "const tree = input.tree, dom = input.dom;\
             tree.elements.push({{path: 'app-window/app-body/app-panes/#0/#0/#1/messages/#2', rect: [381, 300, 742, 17], opacity: 1, fill: '#00000000', text: 'Run the tests', color: '#c7c3bcff'}});\
             dom.elements.push({{kind: 'text', text: 'Run the tests', rect: [381, 300, 90, 17], color: '#c7c3bcff', ground: '#121415ff', align: 'left', where: 'lc-workroom > lc-thread > lc-msg'}});\
             const content = tree.elements.filter((e) => e.path.includes('/messages/'));\
             {edit}; return c.compareScene(tree, dom, 'made-up')"
        ),
        json!({"tree": rust_tree(), "dom": electron_dump()}),
    );
    out.as_array().unwrap().clone()
}

#[test]
fn a_region_shifted_as_one_is_one_shifted_item_not_a_cascade() {
    assert!(shifted_after("").is_empty());
    // Fix 1 (Big Brother's harness review): every content line 30 px low is one offset, reported once, and no line in
    // it is `moved`.
    let list = shifted_after("content.forEach((e) => { e.rect[1] += 30 })");
    assert_eq!(
        kinds(&list),
        [("shifted".into(), "region:content".into())],
        "{list:#?}"
    );
    assert_eq!(list[0]["measure"], json!([0, 30]));
    // Each pair is measured after the shift: one line 6 px further is its own move of 6, not of 36.
    let list = shifted_after("content.forEach((e) => { e.rect[1] += 30 }); content[0].rect[1] += 6");
    assert_eq!(
        kinds(&list),
        [
            ("shifted".into(), "region:content".into()),
            ("moved".into(), "Read the fixture".into())
        ],
        "{list:#?}"
    );
    assert_eq!(list[1]["measure"], json!([0, 6]));
    // Within 2 px the region is not shifted, and a median of two words is no shift: one moved word would drag the other.
    assert!(shifted_after("content.forEach((e) => { e.rect[1] += 2 })").is_empty());
    let list = mismatches_after(&format!("{AT}; at('Read the fixture').rect[1] += 30; at('step 2 of 3').rect[1] += 30"));
    assert!(list.iter().all(|m| m["kind"] == "moved"), "{list:#?}");
}

#[test]
fn a_region_with_few_words_is_shifted_by_all_its_matched_elements() {
    // The second run (2 Dec): the thread header has one word Electron also shows and three toggles with no words, all
    // about 30 px low. Counting only words left the header with no shift and four moves; every matched element counts.
    let out = js(
        "const tree = input.tree, dom = input.dom;\
         tree.elements.push({path: 'app-window/app-body/app-panes/#0/#0/#0/#1/#2/terminal-toggle', key: 'terminal-toggle', role: 'button', rect: [1101, 51, 30, 30], opacity: 1, fill: '#00000000', label: 'Terminal'});\
         dom.elements.push({kind: 'labelled', label: 'Terminal', rect: [1101, 51, 30, 30], fill: '#00000000', ground: '#121415ff', where: 'lc-workroom > lc-workroom__header > lc-control'});\
         for (const e of tree.elements) if (/thread-header|terminal-toggle/.test(e.path)) e.rect[1] += 30;\
         return c.compareScene(tree, dom, 'made-up')",
        json!({"tree": rust_tree(), "dom": electron_dump()}),
    );
    let list = out.as_array().unwrap();
    assert_eq!(kinds(list), [("shifted".into(), "region:header".into())], "{list:#?}");
    assert_eq!(list[0]["measure"], json!([0, 30]));
}

#[test]
fn a_clock_pushed_along_by_shorter_words_is_its_own_move_and_never_a_shift_of_the_region() {
    // 29 Dec: a live line with its set-up left out is shorter, so the clock behind it stands further left. With the
    // prompt a few points off as well, the median of four said the whole region had moved, and every line with it.
    let run = |edit: &str| {
        let out = js(
            &format!(
                "const line = (side, text, x, y) => side === 'r'\
                   ? {{path: 'app-window/app-body/app-panes/#0/#0/#1/messages/#' + y + x, rect: [x, y, 60, 15], opacity: 1, fill: '#00000000', text, color: '#8b9190ff'}}\
                   : {{kind: 'text', text, rect: [x, y, 60, 15], color: '#8b9190ff', ground: '#121415ff', align: 'left', where: 'lc-thread'}};\
                 const both = (side, words, clock, prompt) => [line(side, 'The prompt', prompt, 100), line(side, 'An answer', 300, 140), line(side, 'Codec', 300, 180), line(side, words, 340, 180), line(side, '8m 4s', clock, 180)];\
                 const tree = {{viewport: [1215, 800], elements: [{{path: 'app-window', rect: [0,0,1215,800], opacity: 1, fill: '#121415ff'}}, ...both('r', 'Running cargo test', 500, 783)]}};\
                 const dom = {{elements: both('e', 'Running export X=1', 670, 800)}};\
                 {edit}; return c.compareScene(tree, dom, 'x')"
            ),
            json!({}),
        );
        kinds(out.as_array().unwrap())
    };
    let of = |list: &[(&str, &str)]| list.iter().map(|(k, s)| ((*k).to_owned(), (*s).to_owned())).collect::<Vec<_>>();
    let mut own = run("");
    own.sort();
    assert_eq!(own, of(&[("moved", "8m 4s"), ("moved", "The prompt"), ("words", "Running export X=1")]));
    // A real shift is still one: everything else moved together, the clock too.
    let shifted = run("tree.elements.slice(1).forEach((e) => { e.rect[0] += 40 })");
    assert!(shifted.contains(&("shifted".to_owned(), "region:content".to_owned())), "{shifted:?}");
    // The same words on both sides push nothing: a clock that moves by itself has its say, as before.
    let same = run("tree.elements[4].text = 'Running export X=1'; tree.elements.splice(2, 2); dom.elements.splice(1, 2)");
    assert!(same.contains(&("shifted".to_owned(), "region:content".to_owned())), "{same:?}");
}

#[test]
fn a_recoloured_text_is_caught_beyond_8_levels() {
    // Break 4: one label's colour.
    let list = mismatches_after(&format!("{AT}; at('Routines').color = '#d9775cff'"));
    assert_eq!(
        kinds(&list),
        [("text-colour".into(), "Routines".into())],
        "{list:#?}"
    );
    assert!(
        mismatches_after(&format!("{AT}; at('Routines').color = '#cfcbc4ff'")).is_empty(),
        "8 levels pass"
    );
    // Gradient words (background-clip: text) have no DOM colour to compare.
    let out = js(
        "input.dom.elements[2].color = '#00000000'; return c.compareScene(input.tree, input.dom, 'x')",
        json!({"tree": rust_tree(), "dom": electron_dump()}),
    );
    assert_eq!(out, json!([]));
}

#[test]
fn the_ground_is_compared_except_where_the_region_masks_it() {
    // Content: the ground behind the plan line is the app window's, laid over by nothing.
    let list = mismatches_after(&format!("{AT}; at('app-window').fill = '#303030ff'"));
    let found = kinds(&list);
    assert!(
        found.contains(&("ground".into(), "Read the fixture".into())),
        "{list:#?}"
    );
    // The sidebar's ground never is: the hidden Electron window cannot draw its vibrancy.
    assert!(
        !found.iter().any(|(_, s)| s == "Rooms" || s == "Locust"),
        "{list:#?}"
    );
    let list = mismatches_after(&format!("{AT}; at('sidebar').fill = '#ff0000ff'"));
    assert!(list.is_empty(), "{list:#?}");
}

#[test]
fn the_sidebar_ground_is_masked_only_where_electron_fell_back_to_the_theme_ground() {
    // Fix 5 (Big Brother's harness review): the sidebar's whole ground was masked, so a missing selected-row fill passed.
    // Now only where Electron's ground fell back to the theme ground with no layer of its own (the sidebar's wash is
    // the region's, not the row's) is it masked.
    let wash = json!([{"color": "#1313156b", "at": "lc-sidebar"}]);
    let row = json!([{"color": "#ffffff1a", "at": "lc-convrow.is-selected"}, {"color": "#1313156b", "at": "lc-sidebar"}]);
    let run = |rooms: Value, edit: &str| {
        let out = js(
            &format!("const tree = input.tree, dom = input.dom; Object.assign(dom.elements[1], input.rooms); {AT}; {edit}; return c.compareScene(tree, dom, 'x')"),
            json!({"tree": rust_tree(), "dom": electron_dump(), "rooms": rooms}),
        );
        kinds(out.as_array().unwrap())
    };
    let rooms_ground = vec![("ground".to_owned(), "Rooms".to_owned())];
    // Fell back, the sidebar's own wash only: masked, whatever Rust draws.
    assert!(run(json!({"groundFallback": true, "groundLayers": wash}), "at('sidebar').fill = '#ff0000ff'").is_empty());
    // Selected: an opaque row fill of the page's own is compared, and Rust's row without it is caught.
    assert_eq!(run(json!({"ground": "#1e2223ff", "groundFallback": false}), ""), rooms_ground);
    assert!(run(json!({"ground": "#1e2223ff", "groundFallback": false}), "at('sidebar-place-rooms').fill = '#1e2223ff'").is_empty());
    // A translucent row fill over the fallback is laid over Rust's sidebar ground: missing in Rust is caught, drawn passes.
    assert_eq!(run(json!({"groundFallback": true, "groundLayers": row}), ""), rooms_ground);
    assert!(run(json!({"groundFallback": true, "groundLayers": row}), "at('sidebar-place-rooms').fill = '#ffffff1a'").is_empty());
}

#[test]
fn repeated_words_pair_in_order_within_a_region_and_a_split_across_regions_is_ambiguous() {
    let two = js(
        "const add = (side, region, y) => side === 'r' ? {path: region === 's' ? 'app-window/app-body/sidebar/#' + y : 'app-window/app-body/app-panes/#0/#0/#1/messages/#' + y, rect: [300, y, 50, 15], opacity: 1, fill: '#00000000', text: 'Codec', color: '#8b9190ff'} \
           : {kind: 'text', text: 'Codec', rect: [300, y, 50, 15], color: '#8b9190ff', ground: '#121415ff', align: 'left', where: region === 's' ? 'lc-sidebar' : 'lc-thread'};\
         const tree = {viewport: [1215, 800], elements: [{path: 'app-window', rect: [0,0,1215,800], opacity: 1, fill: '#121415ff'}]};\
         const same = {elements: []}, split = {elements: []};\
         tree.elements.push(add('r', 'c', 300), add('r', 'c', 400));\
         same.elements.push(add('e', 'c', 300), add('e', 'c', 400));\
         split.elements.push(add('e', 's', 300), add('e', 'c', 400));\
         return [c.compareScene(tree, same, 'x'), c.compareScene(tree, split, 'x')]",
        json!({}),
    );
    assert_eq!(two[0], json!([]), "two in one region pair in order");
    let split = two[1].as_array().unwrap();
    assert_eq!(split.len(), 1, "{split:#?}");
    assert_eq!(split[0]["kind"], "ambiguous", "never guessed");
}

#[test]
fn the_step_pill_rust_draws_where_electron_draws_plain_words_is_an_extra_element() {
    // The running step's "step 2 of 3": Rust's pill (a button keyed live-step-peek) where Electron, with the plan card on
    // screen, draws the words alone (ThreadItems.tsx PlanPeek). The words match; the pill is the difference.
    let pill = "tree.elements.push({path: 'app-window/app-body/app-panes/#0/#0/#1/messages/live-step-peek', key: 'live-step-peek', role: 'button', rect: [550, 380, 100, 20], opacity: 1, fill: '#00000000'})";
    let list = mismatches_after(pill);
    assert_eq!(
        kinds(&list),
        [("extra".into(), "key:live-step-peek".into())],
        "{list:#?}"
    );
    // Rust's words-only form of the key is not the pill.
    let list = mismatches_after(&pill.replace("role: 'button'", "role: 'text'"));
    assert!(list.is_empty(), "{list:#?}");
}

/// The pair with the sidebar's Codec face (selected: Electron draws its focus edge) and Electron's mic, both elements
/// with no words; `edit` runs after over `tree`, `dom`, `face` (Rust's) and `mic` (Electron's).
fn labelled_after(edit: &str) -> Vec<Value> {
    let out = js(
        &format!(
            "const tree = input.tree, dom = input.dom;\
             const face = {{path: 'app-window/app-body/sidebar/sidebar-faces/teammate-codec', key: 'teammate-codec', role: 'button', rect: [86, 165, 36, 36], opacity: 1, fill: '#1e2223ff', label: 'Codec — open their conversation'}};\
             tree.elements.push(face, {{path: face.path + '/#0/bot-roster-codec', key: 'bot-roster-codec', role: 'image', rect: [88, 167, 32, 32], opacity: 1, fill: '#00000000'}});\
             dom.elements.push({{kind: 'labelled', label: 'Codec — open their conversation', rect: [86, 165, 36, 36], fill: '#1e2223ff', ground: '#1e2223ff', ring: {{color: '#5a5f60ff', width: 1}}, where: 'lc-sidebar > lc-faces > lc-faces__one.is-on'}});\
             const mic = {{kind: 'labelled', label: 'Voice typing', rect: [1062, 711, 28, 28], fill: '#00000000', ground: '#1d1d1dff', where: 'lc-workroom > lc-composer > lc-voice > lc-control.lc-voice__button'}};\
             dom.elements.push(mic);\
             {edit}; return c.compareScene(tree, dom, 'made-up')"
        ),
        json!({"tree": rust_tree(), "dom": electron_dump()}),
    );
    out.as_array().unwrap().clone()
}

#[test]
fn rings_measure_the_stroke_width_not_the_elements_box() {
    let list = labelled_after("face.border = '#5a5f60ff'; face.borderWidth = 2");
    let ring = list.iter().find(|m| m["subject"] == "ring:Codec — open their conversation").unwrap();
    assert_eq!(ring["kind"], "resized");
    assert_eq!(ring["measure"], json!([1]));
    assert_eq!(ring["rust"]["ring"], json!({"color": "#5a5f60ff", "width": 2}));
    let list = labelled_after("face.border = '#5a5f60ff'; face.borderWidth = 1.01");
    assert!(list.iter().all(|m| m["subject"] != "ring:Codec — open their conversation"));
}

#[test]
fn elements_with_no_words_are_matched_by_their_label() {
    // Fix 4 (Big Brother's harness review): apart from the keyed send button, elements with no words went unchecked,
    // so the empty scene listed nothing for Electron's mic (VoiceButton, Composer.tsx:2298 at the referee, aria-label
    // "Voice typing") or the selected face's ring. A legacy Rust tree has no border field, so the ring is missing and
    // says why.
    let list = labelled_after("");
    assert_eq!(
        kinds(&list),
        [
            ("missing".into(), "ring:Codec — open their conversation".into()),
            ("missing".into(), "label:Voice typing".into())
        ],
        "{list:#?}"
    );
    assert_eq!(list[0]["region"], "sidebar");
    assert!(
        list[0]["detail"].as_str().unwrap().contains("the Rust tree carries no border"),
        "{list:#?}"
    );
    assert_eq!(list[1]["region"], "composer");
    // A Rust mic and the serialized ring on the face pair with Electron's.
    let both = "tree.elements.push({path: 'app-window/app-body/app-panes/#0/#0/#5/composer-column/composer-box/mic', role: 'button', rect: [1062, 711, 28, 28], opacity: 1, fill: '#00000000', label: 'Voice typing'});\
                face.border = '#5a5f60ff'; face.borderWidth = 1";
    assert_eq!(labelled_after(both), Vec::<Value>::new());
    // Paired by label, compared by box: the face 6 px down is a move, and a ring of another colour a fill.
    let list = labelled_after(&format!("{both}; face.rect[1] += 6; face.border = '#d9775cff'"));
    assert_eq!(
        kinds(&list),
        [
            ("moved".into(), "label:Codec — open their conversation".into()),
            ("fill".into(), "ring:Codec — open their conversation".into())
        ],
        "{list:#?}"
    );
    // An element whose label its own words already say is anchored by the words, not counted twice.
    let list = labelled_after(&format!("{both}; tree.elements.find((e) => e.key === 'sidebar-place-rooms').label = 'Rooms'"));
    assert_eq!(list, Vec::<Value>::new());
}

#[test]
fn words_that_differ_only_in_their_numbers_are_flagged_as_the_fixture() {
    let list = mismatches_after(&format!("{AT}; at('step 2 of 3').text = 'step 0 of 3'"));
    assert_eq!(list[0]["kind"], "words");
    assert_eq!(list[0]["fixture"], true);
}

#[test]
fn every_region_is_named_on_both_sides() {
    let out = js(
        "return [c.electronRegion('lc-shell > lc-titlebar > lc-titlebar__title'), c.electronRegion('lc-sidebar > lc-sidebar__footer > x'),\
          c.electronRegion('lc-body > lc-sidebar > lc-convlist'), c.electronRegion('lc-workroom > lc-workroom__header > y'),\
          c.electronRegion('lc-screen > lc-screen__header'), c.electronRegion('lc-workroom > lc-composer > lc-send'), c.electronRegion('lc-workroom > lc-thread'),\
          c.rustRegion('app-window/titlebar/#1'), c.rustRegion('app-window/app-body/sidebar/sidebar-footer/x'), c.rustRegion('app-window/app-body/sidebar/#1'),\
          c.rustRegion('app-window/app-body/app-panes/#0/people-screen/team-header/team-heading'), c.rustRegion('a/app-panes/#0/#0/#0/#1', 'a/app-panes/#0/#0/#0'),\
          c.rustRegion('a/composer-column/composer-box/send'), c.rustRegion('a/app-panes/#0/#0/#1/messages/#0', 'a/app-panes/#0/#0/#0'),\
          c.electronRegion('lc-settings > lc-settings__nav > lc-settings__navitem'), c.rustRegion('a/settings-nav/#0')]",
        json!({}),
    );
    assert_eq!(
        out,
        json!([
            "title", "foot", "sidebar", "header", "header", "composer", "content", "title", "foot",
            "sidebar", "header", "header", "composer", "content", "settings-nav", "settings-nav"
        ])
    );
}

#[test]
fn the_compare_command_writes_its_list_and_applies_the_register() {
    let t = Temp::new();
    let mut tree = rust_tree();
    tree["elements"][9]["text"] = json!("");
    let rust = t.write("rust/x.tree.json", &tree.to_string());
    let dom = t.write("electron/x.dom.json", &electron_dump().to_string());
    let register = t.write(
        "register.tsv",
        "scene\telement\tdifference\twhy\tdecided_by\tdate\nx\tstep * of *\tmissing\tmade up\tBig Brother\t2026-12-02\n",
    );
    let out = run(
        "parity-compare.mjs",
        &[
            "--rust",
            rust.to_str().unwrap(),
            "--electron",
            dom.to_str().unwrap(),
            "--scene",
            "x",
            "--register",
            register.to_str().unwrap(),
        ],
        &[],
    );
    assert!(out.status.success(), "{}", said(&out));
    assert!(
        said(&out).contains("x: 0 open, 1 approved"),
        "{}",
        said(&out)
    );
    let tsv = std::fs::read_to_string(t.0.join("compare/x.mismatches.tsv")).unwrap();
    assert!(
        tsv.contains("content\tmissing\tstep 2 of 3\t") && tsv.contains("differences.tsv:2"),
        "{tsv}"
    );
}

#[test]
fn a_register_row_that_approves_nothing_is_a_warning() {
    // Fix 6 (Big Brother's harness review): a row that approves nothing today will one day approve something nobody
    // looked at. The compare and the ratchet name each one; a behaviour row (what no picture shows) is not one.
    let t = Temp::new();
    let mut tree = rust_tree();
    tree["elements"][9]["text"] = json!("");
    let rust = t.write("rust/x.tree.json", &tree.to_string());
    let dom = t.write("electron/x.dom.json", &electron_dump().to_string());
    let register = t.write(
        "register.tsv",
        &format!("{HEADER}x\tstep * of *\tmissing\tused\tBig Brother\t2026-12-02\n*\tregion:title/Locust *\twords\tdead\tBig Brother\t2026-12-02\n*\tbehaviour:running-elsewhere\tbehaviour\tw\tBig Brother\t2026-11-30\n"),
    );
    let out = run(
        "parity-compare.mjs",
        &["--rust", rust.to_str().unwrap(), "--electron", dom.to_str().unwrap(), "--scene", "x", "--register", register.to_str().unwrap()],
        &[],
    );
    let text = said(&out);
    assert!(out.status.success(), "{text}");
    assert!(
        text.contains("WARNING: register row differences.tsv:3 approves nothing in the 1 scene(s) compared (x): *\tregion:title/Locust *\twords"),
        "{text}"
    );
    assert_eq!(text.matches("WARNING").count(), 1, "the used row and the behaviour row are not dead: {text}");
    // The ratchet warns the same, and still passes: a dead row is a warning, not a failure.
    let rows = std::fs::read_to_string(&register).unwrap();
    let list = json!({"x": [mm("x", "missing", "step 2 of 3", json!(null))]});
    let (code, out) = ratchet_with(list.clone(), list, Some(&rows), Some(&rows), &[]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("WARNING: register row differences.tsv:3 approves nothing"), "{out}");
    assert_eq!(out.matches("WARNING").count(), 1, "{out}");
}

/* ---------------------------------------------------------------- part 2: the register ----------------------- */

#[test]
fn the_register_in_the_tree_reads_cleanly_and_holds_only_approved_rows() {
    // LANES NEVER WRITE A REGISTER ROW. This list changes only in the change the main chat names as approved with Big
    // Brother (or by Colin), with the same rows added to parity/differences.tsv. A lane that finds a difference
    // proposes the row in its report; adding it here to pass a check is the slip this harness exists to stop.
    let rows = js("return c.readRegister().map((r) => [r.scene, r.element, r.difference, r.decided_by, r.date])", json!({}));
    assert_eq!(
        rows,
        json!([
            [
                "*",
                "behaviour:running-elsewhere",
                "behaviour",
                "Big Brother",
                "2026-11-30"
            ],
            [
                "*",
                "region:title/Locust 0.883.0",
                "words",
                "Big Brother",
                "2026-12-02"
            ],
            [
                "*",
                "region:header/* · *",
                "words",
                "Big Brother, for Colin",
                "2026-12-02"
            ],
            [
                "*",
                "key:folder-chip",
                "behaviour",
                "Big Brother",
                "2026-12-02"
            ],
            [
                "thread-plan,thread-rich,thread-rich-light",
                "region:content/region:content",
                "shifted",
                "Big Brother",
                "2026-12-23"
            ],
            [
                "thread-plan,thread-rich,thread-rich-light",
                "region:content/region:content from Write the report",
                "stepped",
                "Big Brother",
                "2026-12-23"
            ],
            [
                "thread-plan,thread-rich,thread-rich-light",
                "region:content/Inspect this synthetic fixture.",
                "moved",
                "Big Brother",
                "2026-12-19"
            ],
            [
                "thread-plan,thread-rich,thread-rich-light",
                "region:content/PLAN",
                "moved",
                "Big Brother",
                "2026-12-23"
            ],
            [
                "thread-plan,thread-rich,thread-rich-light",
                "region:content/1 of 3 done",
                "moved",
                "Big Brother",
                "2026-12-23"
            ],
            [
                "thread-plan,thread-rich,thread-rich-light",
                "region:content/Read the fixture",
                "moved",
                "Big Brother",
                "2026-12-23"
            ],
            [
                "thread-files,thread-files-light,thread-files-seen,thread-files-seen-light",
                "region:content/region:content",
                "shifted",
                "Big Brother",
                "2026-12-19"
            ],
            [
                "thread-files,thread-files-light,thread-files-seen,thread-files-seen-light",
                "region:content/region:content from The receipt module is tidied and the plan is in notes/plan.md.",
                "stepped",
                "Big Brother",
                "2026-12-19"
            ],
            [
                "thread-stopped",
                "region:content/codex / gpt-6.1-sol no checkpoints",
                "words",
                "Big Brother",
                "2026-12-19"
            ],
            [
                "thread-stopped",
                "region:content/PLAN",
                "moved",
                "Big Brother",
                "2026-12-19"
            ],
            [
                "thread-stopped",
                "region:content/1 of 3 done",
                "moved",
                "Big Brother",
                "2026-12-19"
            ],
            [
                "thread-stopped",
                "region:content/2 not checked off",
                "moved",
                "Big Brother",
                "2026-12-19"
            ],
            [
                "thread-stopped",
                "region:content/·",
                "moved",
                "Big Brother",
                "2026-12-19"
            ],
            [
                "thread-files,thread-files-light,thread-files-seen,thread-files-seen-light",
                "region:content/Edited 2 files, created a file",
                "moved",
                "Big Brother",
                "2026-12-19"
            ],
            [
                "thread-files,thread-files-light,thread-files-seen,thread-files-seen-light",
                "region:content/Edited 2 files, created a file",
                "resized",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "thread-stopped",
                "region:content/Run the test suite",
                "moved",
                "Big Brother",
                "2026-12-23"
            ],
            [
                "*",
                "behaviour:team-last-run-unknown",
                "behaviour",
                "Big Brother",
                "2026-12-23"
            ],
            [
                "*",
                "behaviour:away-words-without-marks",
                "behaviour",
                "Big Brother",
                "2026-12-23"
            ],
            [
                "*",
                "behaviour:quit-anyway-quits",
                "behaviour",
                "Big Brother, confirmed by Colin",
                "2026-12-23"
            ],
            [
                "*",
                "behaviour:five-diagram-kinds-stay-code",
                "behaviour",
                "Big Brother",
                "2026-12-24"
            ],
            [
                "settings,settings-light",
                "region:content/region:content from Code font",
                "stepped",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/Reply font",
                "extra",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/Figtree",
                "extra",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/Geist",
                "extra",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/Inter",
                "extra",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/Atkinson",
                "extra",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/System",
                "extra",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/The face for messages, replies and documents.",
                "extra",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/Paper",
                "extra",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/Geist Mono",
                "words",
                "Big Brother",
                "2026-12-25"
            ],
            [
                "settings,settings-light",
                "region:content/Paper Mono",
                "words",
                "Big Brother",
                "2026-12-25"
            ],
            [
                "settings,settings-light",
                "region:content/The face for code, paths and commands. Replies and the rest of the app keep theirs.",
                "resized",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/Send button",
                "missing",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/On hover. Silver, still until you point at it.",
                "missing",
                "Big Brother, confirmed by Colin",
                "2026-12-11"
            ],
            [
                "settings,settings-light",
                "region:content/Standard. The size a reply has always been set at.",
                "words",
                "Big Brother",
                "2026-12-25"
            ],
            [
                "*",
                "region:content/label:Copy code block *",
                "extra",
                "Big Brother",
                "2026-12-25"
            ],
            [
                "menu-folder,menu-mode,menu-model,menu-plus,thread-next",
                "region:content/×",
                "moved",
                "Big Brother",
                "2026-12-25"
            ],
            [
                "thread-stopped",
                "region:content/ran 2 commands · 1 did not report",
                "moved",
                "Big Brother",
                "2026-12-25"
            ],
            [
                "thread-code-path,thread-code-path-light",
                "region:content/region:content from Nothing else moved.",
                "stepped",
                "Colin",
                "2026-12-27"
            ],
            [
                "thread-code-path,thread-code-path-light",
                "region:content/export const total = *",
                "moved",
                "Colin",
                "2026-12-27"
            ],
            [
                "thread-code-path,thread-code-path-light",
                "region:content/SRC/RECEIPT.TS",
                "moved",
                "Colin",
                "2026-12-27"
            ],
            [
                "thread-command",
                "region:content/Running export CARGO_TARGET_DIR=/tmp/locust-tar…",
                "words",
                "Big Brother",
                "2026-12-29"
            ],
            [
                "thread-command",
                "region:content/8m 4s",
                "moved",
                "Big Brother",
                "2026-12-29"
            ],
        ])
    );
    let text = std::fs::read_to_string(Path::new(NATIVE).join("parity/differences.tsv")).unwrap();
    assert!(
        text.contains("LANES NEVER WRITE A ROW HERE"),
        "the file says who may write it"
    );
    assert!(
        !text.contains('"') && !text.contains('“'),
        "no quotes in the public register: they stay in the private docs"
    );
}

#[test]
fn a_register_row_approves_by_scene_element_and_difference() {
    let out = js(
        "const rows = c.parseRegister(input.tsv).rows; const m = (scene, kind, subject, region, surface) => ({scene, kind, subject, region, surface});\
         return [m('settings', 'words', 'Locust 0.883.0', 'title'), m('settings', 'moved', 'Locust', 'title'), m('empty', 'ground', 'send', 'composer', 'composer-box'),\
           m('empty-light', 'ground', 'send', 'composer', 'composer-box'), m('thread-plan', 'missing', 'step 2 of 3', 'content'), m('people', 'missing', 'step 2 of 3', 'content')]\
           .map((x) => c.approvedBy(x, rows)?.line ?? null)",
        json!({"tsv": "scene\telement\tdifference\twhy\tdecided_by\tdate\n*\tregion:title\twords\tw\tBig Brother\t2026-12-02\n*,!*-light\tsurface:composer-box\tground|fill\tw\tColin\t2026-12-02\nthread-*\tstep * of *\tmissing\tw\tColin\t2026-12-02\n"}),
    );
    assert_eq!(out, json!([2, null, 3, null, 4, null]));
}

#[test]
fn a_region_scoped_row_approves_its_subject_inside_that_region_only() {
    // Fix 3 (Big Brother's harness review): a subject glob applied in every region, and `region:X` approves every
    // mismatch of its kinds there. `region:NAME/<glob>` ties the glob to one region.
    let out = js(
        "const rows = c.parseRegister(input.tsv).rows; const m = (kind, subject, region) => ({scene: 'settings', kind, subject, region});\
         return [m('words', 'Locust 0.883.0', 'title'), m('words', 'Locust 0.883.0', 'header'), m('words', 'Send button', 'title'),\
           m('moved', 'Locust 0.883.0', 'title'), m('words', 'Anything at all', 'header'), m('words', 'Codec', 'content')]\
           .map((x) => c.approvedBy(x, rows)?.line ?? null)",
        json!({"tsv": format!("{HEADER}*\tregion:title/Locust *\twords\tw\tBig Brother\t2026-12-02\n*\tregion:header\twords\tw\tBig Brother\t2026-12-02\n")}),
    );
    // Title words only in the title; the header row alone approves any words in the header: it is wide.
    assert_eq!(out, json!([2, 3, null, null, 3, null]));
    let bad = js(
        "return input.map((t) => c.parseRegister(t).errors)",
        json!([
            format!("{HEADER}x\tregion:nowhere/Locust *\twords\tw\tColin\t2026-12-02\n"),
            format!("{HEADER}x\tregion:title/\twords\tw\tColin\t2026-12-02\n"),
            format!("{HEADER}x\tregion:title/Locust *\twords\tw\tColin\t2026-12-02\n"),
        ]),
    );
    assert_eq!(bad[0].as_array().unwrap().len(), 1, "{bad}");
    assert_eq!(bad[1].as_array().unwrap().len(), 1, "{bad}");
    assert_eq!(bad[2], json!([]));
}

#[test]
fn a_malformed_register_is_an_error_never_a_skipped_row() {
    let bad = js(
        "return input.map((t) => c.parseRegister(t).errors.length)",
        json!([
            "scene\telement\tdifference\twhy\tdecided_by\tdate\nx\ty\tbetter\tw\tColin\t2026-12-02\n",
            "scene\telement\tdifference\twhy\tdecided_by\tdate\nx\ty\tmoved\tw\ta lane\t2026-12-02\n",
            "scene\telement\tdifference\twhy\tdecided_by\tdate\nx\ty\tmoved\tw\tColin\t2 Dec\n",
            "scene\telement\tdifference\twhy\tdecided_by\tdate\nx\ty\tmoved\tw\tColin\n",
            "scene\telement\tkind\twhy\tdecided_by\tdate\n",
            "scene\telement\tdifference\twhy\tdecided_by\tdate\nx\tregion:nowhere\tmoved\tw\tColin\t2026-12-02\n",
            "scene\telement\tdifference\twhy\tdecided_by\tdate\nx\ty\tmoved\tw\tColin\t2026-12-02\n",
        ]),
    );
    assert_eq!(bad, json!([1, 1, 1, 1, 1, 1, 0]));
}

/* ---------------------------------------------------------------- part 3: the ratchet ------------------------- */

fn result(scene: &str, mismatches: Value) -> String {
    json!({"scene": scene, "referee": "3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f", "mismatches": mismatches}).to_string()
}
fn mm(scene: &str, kind: &str, subject: &str, measure: Value) -> Value {
    json!({"scene": scene, "kind": kind, "region": "content", "subject": subject, "detail": format!("{kind} {measure}"), "measure": measure, "id": format!("{scene}|{kind}|{subject}|1")})
}
const HEADER: &str = "scene\telement\tdifference\twhy\tdecided_by\tdate\n";

/// The ratchet command on two result folders, with the base's register and HEAD's (header only when None).
fn ratchet_with(
    base: Value,
    head: Value,
    base_register: Option<&str>,
    head_register: Option<&str>,
    env: &[(&str, &str)],
) -> (i32, String) {
    let t = Temp::new();
    for (side, list) in [("base", &base), ("head", &head)] {
        std::fs::create_dir_all(t.0.join(side)).unwrap();
        for (scene, mismatches) in list.as_object().unwrap() {
            t.write(
                &format!("{side}/{scene}.mismatches.json"),
                &result(scene, mismatches.clone()),
            );
        }
    }
    let head_reg = t.write("head.tsv", head_register.unwrap_or(HEADER));
    let (b, h) = (t.0.join("base"), t.0.join("head"));
    let mut args = vec![
        "--base".to_owned(),
        b.display().to_string(),
        "--head".to_owned(),
        h.display().to_string(),
        "--register".to_owned(),
        head_reg.display().to_string(),
    ];
    // The base's register is always named: the command never falls back to HEAD's own (fix 2).
    args.extend([
        "--base-register".to_owned(),
        t.write("base.tsv", base_register.unwrap_or(HEADER)).display().to_string(),
    ]);
    let args: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    let out = run("parity-ratchet.mjs", &args, env);
    (out.status.code().unwrap_or(-1), said(&out))
}
fn ratchet(base: Value, head: Value) -> (i32, String) {
    ratchet_with(base, head, None, None, &[])
}

#[test]
fn the_ratchet_passes_what_the_base_had_and_fails_what_is_new() {
    let base =
        json!({"settings": [mm("settings", "words", "Send button", json!(["Boot screen"]))]});
    let (code, out) = ratchet(base.clone(), base.clone());
    assert_eq!(code, 0, "{out}");
    let head = json!({"settings": [mm("settings", "words", "Send button", json!(["Boot screen"])), mm("settings", "missing", "step 2 of 3", json!(null))]});
    let (code, out) = ratchet(base.clone(), head);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("NEW: settings\tcontent\tmissing\tstep 2 of 3"),
        "{out}"
    );
    // Fewer is always fine.
    let (code, out) = ratchet(base, json!({"settings": []}));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("1 gone"), "{out}");
}

#[test]
fn a_mismatch_that_gets_worse_is_new() {
    let base = json!({"empty": [mm("empty", "moved", "key:send", json!([0.0, -11.5]))]});
    let (code, _) = ratchet(
        base.clone(),
        json!({"empty": [mm("empty", "moved", "key:send", json!([1.5, -11.5]))]}),
    );
    assert_eq!(code, 0, "within the region's 2 px of the base's own offset");
    let (code, out) = ratchet(
        base,
        json!({"empty": [mm("empty", "moved", "key:send", json!([6.0, -11.5]))]}),
    );
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("(base: moved [0.0,-11.5])"), "{out}");
    let colour = |c: &str| json!({"x": [mm("x", "text-colour", "Team", json!([c]))]});
    assert_eq!(ratchet(colour("#8b9190ff"), colour("#8e9493ff")).0, 0);
    assert_eq!(ratchet(colour("#8b9190ff"), colour("#d9775cff")).0, 1);
    let words = |w: &str| json!({"x": [mm("x", "words", "Send button", json!([w]))]});
    assert_eq!(ratchet(words("Boot screen"), words("Something else")).0, 1);
}

#[test]
fn a_move_is_judged_signed_and_a_fixed_shift_is_one_item_getting_better() {
    // Fix 1: noWorse read |head| <= |base| + 2, so an element 30 px low that jumped to 30 px high (a 60 px move) passed.
    let moved = |v: f64| json!({"x": [mm("x", "moved", "Team", json!([0.0, v]))]});
    let (code, out) = ratchet(moved(-30.0), moved(30.0));
    assert_eq!(code, 1, "a -30 px element jumping to +30 is worse: {out}");
    assert_eq!(ratchet(moved(-30.0), moved(-29.0)).0, 0, "within 2 px of the base's own residual");
    assert_eq!(ratchet(moved(-30.0), moved(-1.5)).0, 0, "within 2 px of zero");
    assert_eq!(ratchet(moved(-30.0), moved(-20.0)).0, 1, "neither: it moved 10 px");
    // A region's shift: no farther from zero, and not flipped to the other side.
    let shifted = |v: f64| {
        let mut m = mm("x", "shifted", "region:content", json!([0.0, v]));
        m["id"] = json!("x|shifted|region:content|1");
        json!({"x": [m]})
    };
    assert_eq!(ratchet(shifted(30.0), shifted(12.0)).0, 0, "nearer zero");
    let (code, out) = ratchet(shifted(30.0), shifted(-30.0));
    assert_eq!(code, 1, "flipped: {out}");
    assert_eq!(ratchet(shifted(30.0), shifted(31.0)).0, 1, "farther");
    assert_eq!(ratchet(shifted(30.0), shifted(-3.0)).0, 1, "flipped, even nearer zero");
    // Fixing the 30 px source: the shift is gone and nothing is new.
    let (code, out) = ratchet(shifted(30.0), json!({"x": []}));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("0 new, 1 gone"), "{out}");
}

#[test]
fn a_mismatch_that_moves_to_another_region_is_new_even_at_the_same_size() {
    // The same subject, kind and offset, but HEAD finds it in another region: the element moved somewhere else
    // entirely, so the base's mismatch does not cover it (parity-ratchet.mjs noWorse).
    let in_region = |region: &str| {
        let mut m = mm("thread-rich", "moved", "Team", json!([3.0, 0.0]));
        m["region"] = json!(region);
        json!({"thread-rich": [m]})
    };
    assert_eq!(ratchet(in_region("sidebar"), in_region("sidebar")).0, 0);
    let (code, out) = ratchet(in_region("sidebar"), in_region("content"));
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("NEW: thread-rich\tcontent\tmoved\tTeam"),
        "{out}"
    );
}

#[test]
fn clearing_a_sidebar_title_does_not_make_the_same_prompt_mismatch_in_the_thread_new() {
    let place = |region: &str, ordinal: u8, dx: f64| {
        let mut m = mm("x", "moved", "Check the build.", json!([dx, 0.0]));
        m["id"] = json!(format!("x|moved|Check the build.|{ordinal}"));
        m["region"] = json!(region);
        m
    };
    let base = json!({"x": [place("sidebar", 1, 4.0), place("content", 2, 16.0)]});
    let (code, out) = ratchet(base.clone(), json!({"x": [place("content", 1, 16.0)]}));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("0 new, 1 gone"), "{out}");
    assert_eq!(ratchet(base, json!({"x": [place("content", 1, 24.0)]})).0, 1, "a worse prompt still fails");
}

#[test]
fn a_scene_the_base_compared_cannot_be_dropped() {
    let (code, out) = ratchet(json!({"a": [], "b": []}), json!({"a": []}));
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("LOST: b"), "{out}");
}

#[test]
fn a_register_row_a_lane_writes_is_refused_and_not_applied() {
    let new = json!({"x": [mm("x", "missing", "step 2 of 3", json!(null))]});
    let row = format!("{HEADER}x\tstep 2 of 3\tmissing\tw\tBig Brother\t2026-12-02\n");
    let (code, out) = ratchet_with(json!({"x": []}), new.clone(), Some(HEADER), Some(&row), &[]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("REGISTER: 1 row(s) added or changed without an approval")
            && out.contains("NEW: x"),
        "the base's rows applied: {out}"
    );
    let (code, out) = ratchet_with(
        json!({"x": []}),
        new,
        Some(HEADER),
        Some(&row),
        &[(
            "PARITY_REGISTER_APPROVED",
            "main chat with Big Brother, 2 Dec",
        )],
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("approved as: main chat with Big Brother, 2 Dec"),
        "{out}"
    );
}

#[test]
fn the_ratchet_takes_the_base_register_from_the_base_and_never_from_head() {
    // Fix 2 (Big Brother's harness review): with --base-ref optional, a run without it applied HEAD's rows as the base's,
    // so a row a lane added approved its own mismatch silently. With neither option the base is HEAD's merge-base with
    // stopbanning/exec/native-engine; with no base to be found the run fails.
    let (repo, native, git) = small_repo();
    std::fs::write(native.join("parity/differences.tsv"), HEADER).unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "base"]);
    git(&["update-ref", "refs/remotes/stopbanning/exec/native-engine", "HEAD"]);
    let row = format!("{HEADER}x\tstep 2 of 3\tmissing\tw\tBig Brother\t2026-12-02\n");
    std::fs::write(native.join("parity/differences.tsv"), &row).unwrap();
    git(&["commit", "-qam", "a lane writes a row"]);
    let results = Temp::new();
    results.write("base/x.mismatches.json", &result("x", json!([])));
    results.write(
        "head/x.mismatches.json",
        &result("x", json!([mm("x", "missing", "step 2 of 3", json!(null))])),
    );
    let ratchet = |extra: &[&str]| {
        let out = Command::new("node")
            .arg(native.join("scripts/parity-ratchet.mjs"))
            .args(["--base", results.0.join("base").to_str().unwrap(), "--head", results.0.join("head").to_str().unwrap()])
            .args(extra)
            .current_dir(&native)
            .env_remove("PARITY_REGISTER_APPROVED")
            .output()
            .unwrap();
        (out.status.code(), said(&out))
    };
    let (code, out) = ratchet(&[]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.contains("(merge-base with stopbanning/exec/native-engine)")
            && out.contains("REGISTER: 1 row(s) added or changed without an approval")
            && out.contains("NEW: x\tcontent\tmissing\tstep 2 of 3"),
        "the merge-base's rows applied, not HEAD's: {out}"
    );
    let (code, out) = ratchet(&["--base-ref", "HEAD~1"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("NEW: x"), "{out}");
    // No base to be found: the run itself fails, never HEAD's register in its place.
    git(&["update-ref", "-d", "refs/remotes/stopbanning/exec/native-engine"]);
    let (code, out) = ratchet(&[]);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("pass --base-ref REF or --base-register TSV"), "{out}");
    let (code, out) = ratchet(&["--base-ref", "no-such-ref"]);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("base no-such-ref is not a commit here"), "{out}");
    drop(repo);
}

#[test]
fn a_look_decided_to_differ_needs_an_approval_and_the_dumps_must_be_drawn_with_it() {
    // parity/decided.css moves the referee itself, so a lane that wrote there would approve its own look.
    let (_repo, native, git) = small_repo();
    git(&["add", "."]);
    git(&["commit", "-qm", "base"]);
    let results = Temp::new();
    for side in ["base", "head"] {
        results.write(&format!("{side}/x.mismatches.json"), &result("x", json!([])));
    }
    let ratchet = |approval: Option<&str>| {
        let mut command = Command::new("node");
        command.arg(native.join("scripts/parity-ratchet.mjs"))
            .args(["--base", results.0.join("base").to_str().unwrap(), "--head", results.0.join("head").to_str().unwrap(), "--base-ref", "HEAD"])
            .current_dir(&native).env_remove("PARITY_REGISTER_APPROVED");
        if let Some(words) = approval { command.env("PARITY_REGISTER_APPROVED", words); }
        let out = command.output().unwrap();
        (out.status.code(), said(&out))
    };
    assert_eq!(ratchet(None).0, Some(0), "nothing changed");
    std::fs::write(native.join("parity/decided.css"), ".lc-bubble { font-size: 30px !important; }\n").unwrap();
    let (code, out) = ratchet(None);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("DECIDED: parity/decided.css changed without an approval"), "{out}");
    assert_eq!(ratchet(Some("Colin, 25 Dec")).0, Some(0));
    // A dump says which text it was drawn with; one drawn with another is refused, never compared.
    let said = js(
        "const at = (dom) => { try { c.assertDump(dom, 'x', input.css); return 'fit' } catch (e) { return e.message } };\
         const good = {referee: input.referee, decided: c.decidedMark(input.css)};\
         return [at(good), at({...good, decided: c.decidedMark(input.css + ' ')}), at({referee: input.referee}), at({...good, referee: '0000000'}),\
           (() => { try { c.assertDump({referee: input.referee}, 'x', ''); return 'fit' } catch (e) { return e.message } })()]",
        json!({"css": ".lc-bubble { color: red; }", "referee": "3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f"}),
    );
    assert_eq!(said[0], "fit", "{said}");
    for n in [1, 2] {
        assert!(said[n].as_str().unwrap().contains("without this parity/decided.css"), "{said}");
    }
    assert!(said[3].as_str().unwrap().contains("not the referee"), "{said}");
    assert_eq!(said[4], "fit", "a base from before decided.css keeps its unmarked dumps: {said}");
}

#[test]
fn results_drawn_against_another_referee_are_refused() {
    let t = Temp::new();
    t.write(
        "base/x.mismatches.json",
        &json!({"scene": "x", "referee": "0000000", "mismatches": []}).to_string(),
    );
    t.write("head/x.mismatches.json", &result("x", json!([])));
    let out = run(
        "parity-ratchet.mjs",
        &[
            "--base",
            t.0.join("base").to_str().unwrap(),
            "--head",
            t.0.join("head").to_str().unwrap(),
            "--base-register",
            t.write("base.tsv", HEADER).to_str().unwrap(),
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(2), "{}", said(&out));
    assert!(said(&out).contains("not the referee"), "{}", said(&out));
}

/// A small git repository holding this checkout's parity scripts and register at apps/native, for the commands that read
/// git (the ratchet's base register, the picture check's commits). Returns it, its apps/native and a git runner.
fn small_repo() -> (Temp, PathBuf, impl Fn(&[&str]) -> String) {
    let repo = Temp::new();
    let native = repo.0.join("apps/native");
    for dir in ["scripts", "parity", "pictures"] {
        std::fs::create_dir_all(native.join(dir)).unwrap();
    }
    for name in [
        "parity-compare.mjs",
        "parity-ratchet.mjs",
        "parity-pictures.mjs",
        "electron-refs.mjs",
    ] {
        std::fs::copy(script(name), native.join("scripts").join(name)).unwrap();
    }
    for name in ["differences.tsv", "decided.css"] {
        std::fs::copy(Path::new(NATIVE).join("parity").join(name), native.join("parity").join(name)).unwrap();
    }
    let root = repo.0.clone();
    let git = move |args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", said(&out));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    git(&["init", "-q"]);
    (repo, native, git)
}

/* ---------------------------------------------------------------- part 5: a picture commit is a parity event -- */

#[test]
fn a_re_pin_passes_the_ratchet_against_the_base_carries_its_compare_and_is_zero_open_once_judged() {
    // Fix 7 (Big Brother's harness review, Q4): a re-pin passes when its scene passes the ratchet against the base (no
    // new id, none worse) and the commit carries the compare; a scene in parity/judged.tsv must be zero-open.
    let out = js(
        "const rows = c.parseRegister(input.reg).rows; const twins = ['settings', 'people', 'empty', 'thread-rich', 'thread-plan'];\
         const carried = {settings: {open: 1}, people: {open: 0}, 'thread-rich': {open: 2}, 'thread-plan': {open: 1}, empty: {open: 1}};\
         const ok = (judged, carriedHere) => p.judge(['settings', 'people', 'kit', 'empty', 'thread-rich', 'thread-plan'], input, rows, twins, judged, carriedHere)\
           .map((v) => [v.scene, v.ok, v.open.length, v.failures.length]);\
         return [ok([], carried), ok(['settings', 'people'], carried), ok([], {...carried, settings: undefined, people: {open: 3}})]",
        json!({
            "reg": format!("{HEADER}people\tregion:title/Locust *\twords\tw\tColin\t2026-12-02\n"),
            "base": {
                "settings": [mm("settings", "words", "Send button", json!(["Boot screen"]))],
                "people": [],
                "thread-rich": [mm("thread-rich", "moved", "Team", json!([0.0, 3.0]))],
                "thread-plan": [],
            },
            "head": {
                "settings": [mm("settings", "words", "Send button", json!(["Boot screen"]))],
                "people": [{"scene": "people", "kind": "words", "region": "title", "subject": "Locust 0.883.0", "id": "people|words|Locust 0.883.0|1"}],
                "empty": [mm("empty", "moved", "Team", json!([0.0, 3.0]))],
                "thread-rich": [mm("thread-rich", "moved", "Team", json!([0.0, 9.0])), mm("thread-rich", "missing", "Codec", json!(null))],
                "thread-plan": [mm("thread-plan", "missing", "step 2 of 3", json!(null))],
            },
        }),
    );
    assert_eq!(
        out[0],
        json!([
            ["settings", true, 1, 0],    // the base had it: the re-pin adds nothing
            ["people", true, 0, 0],      // approved by a register row
            ["kit", false, 0, 0],        // no Electron twin
            ["empty", false, 0, 0],      // no compare on the base
            ["thread-rich", false, 2, 2], // a move 6 px worse and a new missing
            ["thread-plan", false, 1, 1]  // new against the base
        ]),
        "{out}"
    );
    // Once re-judged, open mismatches fail even when the base had them.
    assert_eq!(out[1][0], json!(["settings", false, 1, 0]), "{out}");
    assert_eq!(out[1][1], json!(["people", true, 0, 0]), "{out}");
    // The commit must carry the compare, with the count this check finds.
    assert_eq!(out[2][0], json!(["settings", false, 1, 0]), "{out}");
    assert_eq!(out[2][1], json!(["people", false, 0, 0]), "{out}");
    let picked = js(
        "return p.pinnedPictures(input)",
        json!([
            "apps/native/pictures/settings.png",
            "apps/native/pictures/electron/settings.png",
            "apps/native/pictures/README.md",
            "apps/native/pictures/settings.new.png",
            "apps/native/pictures/thread-rich-light.png"
        ]),
    );
    assert_eq!(picked, json!(["settings", "thread-rich-light"]));
    // The judged list in the tree reads cleanly; no scene has been re-judged yet.
    let judged = js("return p.parseJudged(input)", json!(std::fs::read_to_string(Path::new(NATIVE).join("parity/judged.tsv")).unwrap()));
    assert_eq!(judged, json!({"scenes": [], "errors": []}));
}

#[test]
fn the_commit_that_pinned_boot_screen_into_settings_would_have_been_stopped() {
    // f90ae91ea pinned settings.png while Appearance showed Boot screen where Electron has Send button (Big Brother's
    // review, "How today's three slipped through"). Its body named the difference in prose and carried no compare, so
    // the re-pin rule stops it; and once settings is re-judged, the Boot screen row alone stops it even with a compare.
    let t = Temp::new();
    let boot = json!([{"scene": "settings", "kind": "words", "region": "content", "subject": "Send button", "detail": "Rust: Boot screen", "measure": ["Boot screen"], "id": "settings|words|Send button|1"}]);
    for side in ["base", "head"] {
        for scene in ["settings", "settings-light", "people", "people-light"] {
            t.write(
                &format!("{side}/{scene}.mismatches.json"),
                &result(scene, if scene == "settings" { boot.clone() } else { json!([]) }),
            );
        }
    }
    // CI checks out one commit, so f90ae91ea is not there to diff: replay its change in a small repo instead. It
    // re-pinned the four settings and people pictures; the scripts and register are this checkout's own.
    let (_repo, native, git) = small_repo();
    let pictures = ["settings", "settings-light", "people", "people-light"];
    for scene in pictures {
        std::fs::write(native.join(format!("pictures/{scene}.png")), b"before").unwrap();
    }
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "before"]);
    let pin = |body: &str, judged: Option<&str>| {
        for scene in pictures {
            std::fs::write(native.join(format!("pictures/{scene}.png")), format!("after {body}")).unwrap();
        }
        if let Some(j) = judged {
            std::fs::write(native.join("parity/judged.tsv"), j).unwrap();
        }
        git(&["add", "."]);
        git(&["commit", "-q", "-m", body]);
        let out = Command::new("node")
            .arg(native.join("scripts/parity-pictures.mjs"))
            .args(["--commit", "HEAD", "--base-results", t.0.join("base").to_str().unwrap(), "--results", t.0.join("head").to_str().unwrap()])
            .current_dir(&native)
            .env_remove("PARITY_REGISTER_APPROVED")
            .output()
            .unwrap();
        (out.status.code(), said(&out))
    };
    let (code, text) = pin("Pin settings and people. Boot screen against Electron's Send button card is logged in the port plan.", None);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("FAIL: settings: the commit does not carry the compare") && text.contains("FAIL: people: the commit does not carry the compare"),
        "{text}"
    );
    // The same pin carrying its compare passes the ratchet: the Boot screen row was already on the base.
    let carried = "Pin settings and people.\n\ncompare: settings 1 open, 0 approved\ncompare: settings-light 0 open, 0 approved\ncompare: people 0 open, 0 approved\ncompare: people-light 0 open, 0 approved";
    let (code, text) = pin(carried, None);
    assert_eq!(code, Some(0), "{text}");
    // Once settings is re-judged, it must be zero-open: the Boot screen row stops the pin.
    let (code, text) = pin(&format!("{carried}\n"), Some("scene\tdate\nsettings\t2026-12-03\n"));
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("FAIL: settings: re-judged (parity/judged.tsv), so it must have no open mismatch: 1 open")
            && text.contains("open: content\twords\tSend button\tRust: Boot screen")
            && text.contains("ok: people:"),
        "{text}"
    );
    // A range with no picture in it has nothing to judge.
    let out = run("parity-pictures.mjs", &["--range", "HEAD..HEAD"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
}

fn step_case(name: &str) {
    let out = Command::new("node")
        .arg(Path::new(NATIVE).join("tests/parity_steps.mjs"))
        .arg(name)
        .current_dir(NATIVE)
        .output()
        .expect("node");
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
}

#[test]
fn a_sustained_step_is_one_item_and_only_its_suffix_is_corrected() {
    step_case("a_sustained_step_is_one_item_and_only_its_suffix_is_corrected");
}

#[test]
fn a_single_moved_element_is_not_a_step() {
    step_case("a_single_moved_element_is_not_a_step");
}

#[test]
fn a_step_that_grows_or_flips_is_worse_in_the_ratchet() {
    step_case("a_step_that_grows_or_flips_is_worse_in_the_ratchet");
}

#[test]
fn a_control_row_is_not_a_step_down_the_reading_flow() {
    step_case("a_control_row_is_not_a_step_down_the_reading_flow");
}

#[test]
fn fixed_word_holders_keep_their_geometry_when_the_fixture_words_change() {
    step_case("fixed_word_holders_keep_their_geometry_when_the_fixture_words_change");
}

#[test]
fn anchored_popups_keep_their_own_region_in_the_element_compare() {
    let out = Command::new("node")
        .args(["--test", "tests/parity_popups.mjs"])
        .current_dir(NATIVE)
        .output()
        .expect("node");
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
}
