//! The handoff seam against Electron at main 3f8b2e0b2: HandoffDivider.tsx and shell.css `.lc-handoff*`
//! (:15389-15474 at 3f8b2e0b2), the labels' group rule (:25936) and `.lc-tone-amber` (:19019); the rules are the same
//! text in this tree's shell.css, which the tests read. Electron's cases for the models either side are here; the
//! rest measure what its code and stylesheet decide, through the seam as the conversation draws it.
use super::*;
use rune::Color;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// A declaration as the cascade gives it: the last top-level rule, alone or in a list of selectors, that names
/// `selector` and sets `prop` (comments taken out, rules inside `@media` left aside).
fn css(selector: &str, prop: &str) -> String {
    let mut sheet = SHELL.to_owned();
    while let Some(open) = sheet.find("/*") {
        let close = sheet[open..].find("*/").map_or(sheet.len(), |c| open + c + 2);
        sheet.replace_range(open..close, "");
    }
    let mut found = None;
    let mut at = 0;
    while let Some(open) = sheet[at..].find('{').map(|o| at + o) {
        let head = sheet[at..open].trim();
        if head.starts_with('@') {
            // Skip the whole block, nested rules and all.
            let mut depth = 0;
            let mut end = open;
            for (k, c) in sheet[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + k;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            at = end + 1;
            continue;
        }
        let close = open + sheet[open..].find('}').unwrap();
        if head.split(',').any(|s| s.trim() == selector) {
            if let Some(value) = sheet[open + 1..close].split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
                found = Some(value.trim().to_owned());
            }
        }
        at = close + 1;
    }
    found.unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn var(value: &str) -> Option<&str> {
    value.strip_prefix("var(--lc-")?.strip_suffix(')')
}

fn length(value: &str) -> f32 {
    if let Some(name) = var(value) {
        return length(&crate::look::tokens(true).raw(name));
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return crate::look::tokens(true).color(name);
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.6, "{what}: {a} against Electron's {b}");
}

/// The thread's own text: `body { font-size: var(--lc-text-body); line-height: var(--lc-leading-prose) }` (shell.css:24-31).
fn thread_size() -> f32 {
    length(&css("body", "font-size"))
}

fn leading() -> f32 {
    crate::look::tokens(true).raw(var(&css("body", "line-height")).unwrap()).parse().unwrap()
}

fn meta(mission_id: &str, runtime: &str, model: &str) -> ledger::Metadata {
    ledger::Metadata {
        mission_id: mission_id.into(),
        run_id: None,
        prompt: "Ask".into(),
        runtime: runtime.into(),
        model: model.into(),
        effort: None,
        created_at: String::new(),
        parent: None,
        checkpoint_epoch: None,
        checkpoint_unsettled: Default::default(),
        check_fix: None,
        side: false,
        cli_version: None,
        resolved_route_id: String::new(),
        sandbox: "read-only".into(),
        mode: Some("ask".into()),
        continues_reason: None,
        edited: false,
        started_by_kind: None,
        started_by_voice: false,
        started_by_hop: None,
        started_by_routine: None,
        started_by_step: None,
        relay: None,
        omitted_briefing: vec![],
        left_out_by_you: vec![],
        carried_on_for: None,
        cwd: None,
        cloud_computer: false,
        codex_cloud: false,
        workspace_id: None,
    }
}

/// A switch from `from` to `to`, with `tweak` for the rest of the receiving turn.
fn switch(from: (&str, &str), to: (&str, &str), tweak: impl FnOnce(&mut ledger::Metadata)) -> (ledger::Metadata, ledger::Metadata) {
    let mut after = meta("m2", to.0, to.1);
    after.continues_reason = Some("route-switch".into());
    // As Locust records every switch: a checkpoint, and how many actions it left in doubt.
    after.checkpoint_epoch = Some(1);
    tweak(&mut after);
    let mut before = meta("m1", from.0, from.1);
    before.checkpoint_unsettled.insert(1, 0);
    (before, after)
}

type Rt = rune::Runtime<(ledger::Metadata, ledger::Metadata)>;

/// The app's fonts, glyphs rasterised as `smoothing` has it: `On` is macOS's default (CoreText's dilation, which grows
/// each glyph's mask by a radius set by its ink and size), `Off` the default elsewhere.
fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    // TextSystem::new notes its families for rune::text::measure process-wide; scoped, so a test measuring on another
    // thread of the same process keeps its own (scripts/linux-tests.sh runs a whole test binary in one process).
    let _scope = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

/// Both ways glyphs are rasterised, so a test that holds here holds on the Mac too.
const SMOOTHINGS: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

/// The seam between two blocks, in a conversation `w` wide.
fn drawn(turns: (ledger::Metadata, ledger::Metadata), w: f32) -> Rt {
    drawn_in(turns, w, rune::FontSmoothing::default())
}

/// The seam, its glyphs rasterised as `smoothing` has it.
fn drawn_in(turns: (ledger::Metadata, ledger::Metadata), w: f32, smoothing: rune::FontSmoothing) -> Rt {
    let mut rt = rune::Runtime::with_text(
        turns,
        |(from, to), _| {
            col()
                .w_full()
                .child(el().key("above").w_full().h(10.0))
                .child(view(Some(from), to, &Palette::new(true)).expect("a seam").key("seam"))
                .child(el().key("below").w_full().h(10.0))
        },
        (w, 600.0),
        rune::Env::new(true, 1.0),
        fonts(smoothing),
    );
    rt.frame(0.0);
    rt
}

fn info(rt: &Rt, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn said(rt: &Rt, words: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words:?}"))
}

/// The glyphs painted over `e`'s box, left to right: where each mask starts from the box's left edge, and how wide
/// and tall it is (a mask may stand past the box by font smoothing's dilation, so any that overlaps it counts).
fn painted(rt: &Rt, e: &rune::ElementInfo) -> Vec<[f32; 3]> {
    let glyphs = glyphs_over(&rt.instances, e.rect);
    assert!(!glyphs.is_empty(), "{:?} draws", e.text);
    glyphs
}

fn glyphs_over(instances: &[rune::render::Instance], r: [f32; 4]) -> Vec<[f32; 3]> {
    let mut glyphs: Vec<[f32; 3]> = instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .filter(|i| i.rect[0] < r[0] + r[2] && i.rect[0] + i.rect[2] > r[0] && i.rect[1] < r[1] + r[3] && i.rect[1] + i.rect[3] > r[1])
        .map(|i| [i.rect[0] - r[0], i.rect[2], i.rect[3]])
        .collect();
    glyphs.sort_by(|a, b| a[0].total_cmp(&b[0]));
    glyphs
}

/// The glyphs Electron's `words` paint in Electron's `style` and `ink`, starting `at` across the window as the drawn
/// words start, their masks rasterised as `smoothing` has it, in `painted`'s terms. A mask is whole pixels, grown on
/// the Mac by a dilation set by its ink and size, and placed by where its pen falls in the pixel; so the edges of a
/// run measured apart from the screen cannot tell a weight or a half point apart on every platform, but words painted
/// alike paint the same masks at the same places, and differ from the drawn words only where the style does.
fn painted_as(words: &str, style: rune::TextStyle, ink: Color, at: f32, smoothing: rune::FontSmoothing) -> Vec<[f32; 3]> {
    let mut probe = rune::Runtime::with_text(
        (words.to_owned(), style, ink, at),
        |(words, style, ink, at): &(String, rune::TextStyle, Color, f32), _| {
            row().pl(*at).child(text(words.clone()).key("probe").font(*style).color(*ink).no_wrap())
        },
        (900.0, 100.0),
        rune::Env::new(true, 1.0),
        fonts(smoothing),
    );
    probe.frame(0.0);
    let r = probe.elements().into_iter().find(|e| e.key.as_deref() == Some("probe")).expect("the probe").rect;
    assert!((r[0] - at).abs() < 1e-3, "the probe starts where the words do");
    glyphs_over(&probe.instances, r)
}

fn alike(drawn: &[[f32; 3]], electron: &[[f32; 3]], what: &str) {
    let same = drawn.len() == electron.len() && drawn.iter().zip(electron).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01));
    assert!(same, "{what}: painted {drawn:?} against Electron's {electron:?}");
}

fn unlike(a: &[[f32; 3]], b: &[[f32; 3]], what: &str) {
    let same = a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01));
    assert!(!same, "the probe tells {what} apart");
}

thread_local! {
    static CH: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// CSS's `ch` in `style`: the advance of its "0", read while a window drawn in the app's fonts is being built.
fn ch_in(style: rune::TextStyle) -> f32 {
    let mut probe = rune::Runtime::with_text(
        style,
        |style: &rune::TextStyle, _| {
            CH.with(|ch| ch.set(rune::text::advance("0", *style)));
            col()
        },
        (400.0, 100.0),
        rune::Env::new(true, 1.0),
        { let _scope = rune::text::with_families("Figtree", "Geist Mono"); rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")) },
    );
    probe.frame(0.0);
    CH.with(std::cell::Cell::get)
}

/// The 13-point marks drawn, left to right.
fn marks(rt: &Rt, size: f32) -> Vec<rune::ElementInfo> {
    let mut m: Vec<_> = rt.elements().into_iter().filter(|e| (e.rect[2] - size).abs() < 0.01 && (e.rect[3] - size).abs() < 0.01).collect();
    m.sort_by(|a, b| a.rect[0].partial_cmp(&b.rect[0]).unwrap());
    m
}

// `.lc-handoff` (shell.css:15389-15396): `grid-template-columns: 1fr auto 1fr`, `gap: var(--lc-space-5)`, `margin:
// var(--lc-space-3) 0`; `.lc-handoff__rule` (:15398-15401) a 1 `--lc-border-hairline`; `.lc-handoff__body`
// (:15411-15419) a centred column no wider than 46ch with its text centred. A seam, not a card: no box, no ground.
#[test]
fn the_handoff_is_a_hairline_either_side_of_its_centred_words_not_a_card() {
    assert_eq!(css(".lc-handoff", "grid-template-columns"), "1fr auto 1fr");
    let gap = length(&css(".lc-handoff", "gap"));
    let margin: Vec<f32> = css(".lc-handoff", "margin").split_whitespace().map(length).collect();
    assert_eq!(css(".lc-handoff__body", "max-width"), "46ch");
    assert_eq!(css(".lc-handoff__body", "text-align"), "center");
    let rt = drawn(
        switch(("codex", ""), ("claude", ""), |to| {
            to.omitted_briefing = vec!["earlier".into(), "settled".into()];
            to.left_out_by_you = vec!["summary".into()];
        }),
        1400.0,
    );
    // 46 of the thread's "0", laid out in the window's own fonts.
    let ch = ch_in(rune::TextStyle { size: thread_size(), ..type_::BODY_INHERITED });
    let (above, seam, below) = (info(&rt, "above").rect, info(&rt, "seam").rect, info(&rt, "below").rect);
    near(seam[1] - (above[1] + above[3]), margin[0], "above the seam");
    near(below[1] - (seam[1] + seam[3]), margin[0], "below the seam");
    let body = info(&rt, "handoff-body");
    let rules: Vec<rune::ElementInfo> = rt.elements().into_iter().filter(|e| (e.rect[3] - 1.0).abs() < 0.01 && e.rect[2] > 20.0).collect();
    assert_eq!(rules.len(), 2, "a rule either side");
    for rule in &rules {
        assert_eq!(rule.rect[3], length(&css(".lc-handoff__rule", "height")));
        assert_eq!(rule.fill, colour(&css(".lc-handoff__rule", "background")), "a hairline");
        near(rule.rect[1] + 0.5, body.rect[1] + body.rect[3] / 2.0, "the rule through the middle of the words");
    }
    near(body.rect[0] - (rules[0].rect[0] + rules[0].rect[2]), gap, "from the first rule to the words");
    near(rules[1].rect[0] - (body.rect[0] + body.rect[2]), gap, "from the words to the second rule");
    near(rules[0].rect[0], seam[0], "the first rule from the column's edge");
    near(rules[1].rect[0] + rules[1].rect[2], seam[0] + seam[2], "the second to the other edge");
    near(rules[0].rect[2], rules[1].rect[2], "the rules share what is left");
    near(body.rect[2], 46.0 * ch, "long notes fill 46ch and wrap");
    let mid = |r: [f32; 4]| r[0] + r[2] / 2.0;
    near(mid(body.rect), mid(seam), "the words in the middle of the column");
    let notes: Vec<rune::ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| e.text.as_deref().is_some_and(|t| t == "Nothing left half-done." || t.starts_with("Left out of the summary") || t.starts_with("You left out ")))
        .collect();
    assert_eq!(notes.len(), 3, "the three notes");
    for note in &notes {
        near(mid(note.rect), mid(body.rect), "each note centred");
    }
    assert_eq!(body.border_width, 0.0, "no edge");
    assert_eq!(body.fill.a, 0.0, "no ground");
    assert!(
        !rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_RECT && i.rect[2] > 2.0 && i.rect[3] > 2.0 && (i.fill[3] > 0.0 || i.params[0] > 0.0)),
        "nothing boxed: the seam draws only its rules, marks and words"
    );
}

// `.lc-handoff__side` (shell.css:15439-15447): the interface's 13.5 (`--lc-text-body`) at weight 500, its mark 0.4em
// before its name; `.lc-handoff__from` secondary, `.lc-handoff__to` primary, Claude's own `--lc-mark-claude`
// (:15449-15460); `<RuntimeMark size={13} />` (HandoffDivider.tsx:84,92), Claude's in its brand (shell.css:415).
#[test]
fn each_side_is_its_mark_at_thirteen_then_its_name_at_the_bodys_size_the_receiving_side_brighter() {
    let size = length(&css(".lc-handoff__side", "font-size"));
    let weight: f32 = css(".lc-handoff__side", "font-weight").parse().unwrap();
    let apart = css(".lc-handoff__side", "gap").strip_suffix("em").unwrap().parse::<f32>().unwrap() * size;
    assert_eq!(css(".lc-handoff__side", "white-space"), "nowrap");
    let style = rune::TextStyle { size, weight, ..type_::BODY_INHERITED };
    for ((from, to, to_ink), smoothing) in [("codex", "claude", ".lc-handoff__to[data-runtime='claude']"), ("claude", "codex", ".lc-handoff__to")].into_iter().flat_map(|side| SMOOTHINGS.map(|m| (side, m))) {
        let rt = drawn_in(switch((from, ""), (to, ""), |_| {}), 900.0, smoothing);
        // HandoffDivider.tsx:10-14 `RUNTIME_LABEL`.
        let label = |runtime: &str| if runtime == "codex" { "Codex" } else { "Claude Code" };
        let names = [label(from), label(to)];
        let drawn_marks = marks(&rt, 13.0);
        assert_eq!(drawn_marks.len(), 2, "{from} to {to}: a 13 mark each side");
        for (k, name) in names.iter().enumerate() {
            let words = said(&rt, name);
            let mark = &drawn_marks[k];
            near(words.rect[0] - (mark.rect[0] + mark.rect[2]), apart, "the mark 0.4em before the name");
            let ink = colour(&css(if k == 0 { ".lc-handoff__from" } else { to_ink }, "color"));
            let electron = painted_as(name, style, ink, words.rect[0], smoothing);
            alike(&painted(&rt, &words), &electron, &format!("{name} at 13.5, weight 500 ({smoothing:?})"));
            unlike(&electron, &painted_as(name, rune::TextStyle { size: size - 0.5, ..style }, ink, words.rect[0], smoothing), "half a point");
            near(mark.rect[1] + mark.rect[3] / 2.0, words.rect[1] + words.rect[3] / 2.0, "the mark on the name's line");
            assert_eq!(words.text_color, Some(ink), "{name}'s colour");
            let mark_ink = if [from, to][k] == "claude" { colour(&css(".lc-runtimemark[data-runtime='claude']", "color")) } else { ink };
            assert_eq!(mark.text_color, Some(mark_ink), "{name}'s mark");
        }
    }
}

// The labels' group rule (shell.css:25936-25969, the last to name `.lc-handoff__label`) over :15431-15436: "Handed
// off" in the interface's 12 at weight 600, untracked, as written, in secondary.
#[test]
fn handed_off_is_the_interfaces_twelve_at_six_hundred_in_secondary() {
    assert_eq!(css(".lc-handoff__label", "font-family"), "var(--lc-font-ui)");
    assert_eq!(css(".lc-handoff__label", "text-transform"), "none");
    assert_eq!(css(".lc-handoff__label", "letter-spacing"), "0");
    let size = length(&css(".lc-handoff__label", "font-size"));
    let weight: f32 = css(".lc-handoff__label", "font-weight").parse().unwrap();
    let style = rune::TextStyle { size, weight, ..type_::LABEL };
    let ink = colour(&css(".lc-handoff__label", "color"));
    for smoothing in SMOOTHINGS {
        let rt = drawn_in(switch(("codex", ""), ("claude", ""), |_| {}), 900.0, smoothing);
        let label = said(&rt, "Handed off");
        assert_eq!(label.text_color, Some(ink));
        // Electron's words in Electron's style, painted as the label is; and the same at the body's 400 and half a
        // point under, which is what a label drawn at the wrong weight or size would paint.
        let electron = painted_as("Handed off", style, ink, label.rect[0], smoothing);
        alike(&painted(&rt, &label), &electron, &format!("at 12, weight 600 ({smoothing:?})"));
        unlike(&electron, &painted_as("Handed off", rune::TextStyle { weight: 400.0, ..style }, ink, label.rect[0], smoothing), "the weights");
        unlike(&electron, &painted_as("Handed off", rune::TextStyle { size: size - 0.5, ..style }, ink, label.rect[0], smoothing), "half a point");
        near(label.rect[3], size * leading(), "on the thread's line");
        // It leads the line, 6 before the first side's mark (`.lc-handoff__title { gap: var(--lc-space-2) var(--lc-space-3) }`).
        let column_gap = length(css(".lc-handoff__title", "gap").split_whitespace().nth(1).unwrap());
        near(marks(&rt, 13.0)[0].rect[0] - (label.rect[0] + label.rect[2]), column_gap, "6 to the first side");
    }
}

// `.lc-handoff__arrow` and `.lc-handoff__time` (shell.css:15462-15474) muted, at the title's inherited 13.5.
#[test]
fn the_arrow_and_the_time_are_muted_at_the_bodys_size() {
    let size = thread_size();
    let style = rune::TextStyle { size, ..type_::BODY_INHERITED };
    for smoothing in SMOOTHINGS {
        let rt = drawn_in(switch(("codex", ""), ("claude", ""), |to| to.created_at = "2026-10-16T14:05:00.000Z".into()), 900.0, smoothing);
        let arrow = said(&rt, "→");
        assert_eq!(arrow.text_color, Some(colour(&css(".lc-handoff__arrow", "color"))));
        near(arrow.rect[3], size * leading(), "the arrow on the thread's line");
        let muted = colour(&css(".lc-handoff__arrow", "color"));
        alike(&painted(&rt, &arrow), &painted_as("→", style, muted, arrow.rect[0], smoothing), &format!("the arrow at 13.5 ({smoothing:?})"));
        let time = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("· "))).expect("the time");
        assert_eq!(time.text_color, Some(colour(&css(".lc-handoff__time", "color"))));
        near(time.rect[3], size * leading(), "the time on the thread's line");
        let words = time.text.clone().unwrap();
        let muted = colour(&css(".lc-handoff__time", "color"));
        let electron = painted_as(&words, style, muted, time.rect[0], smoothing);
        alike(&painted(&rt, &time), &electron, &format!("the time at 13.5 ({smoothing:?})"));
        unlike(&electron, &painted_as(&words, rune::TextStyle { size: size - 0.5, ..style }, muted, time.rect[0], smoothing), "half a point");
    }
}

// `<span className="lc-handoff__note lc-tone-amber">` (HandoffDivider.tsx:113) takes `.lc-tone-amber.lc-tone-amber`'s
// `--lc-amber-text` (shell.css:19019); every note is `--lc-text-description` (:15466-15470). A side named by its model
// is titled with its runtime (HandoffDivider.tsx:81,85 `title={name === label ? undefined : label}`).
#[test]
fn left_out_to_fit_is_in_amber_words_and_a_side_named_by_its_model_is_titled_with_its_runtime() {
    let note_size = length(&css(".lc-handoff__note", "font-size"));
    let rt = drawn(switch(("codex", "gpt-6.1-sol"), ("claude", "account-default"), |to| to.omitted_briefing = vec!["earlier".into()]), 900.0);
    let left = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Left out of the summary to fit: "))).expect("the note");
    assert_eq!(left.text_color, Some(colour(&css(".lc-tone-amber.lc-tone-amber", "color"))), "the amber words colour");
    // Colin's yes, 2026-12-02, docs/PLAN-port-not-trace-2026-11-29.md replaces HandoffDivider.tsx:105.
    let calm = said(&rt, "Nothing left half-done.");
    assert_eq!(calm.text_color, Some(colour(&css(".lc-handoff__note", "color"))));
    for note in [&left, &calm] {
        let lines = (note.rect[3] / (note_size * leading())).round();
        near(note.rect[3], lines * note_size * leading(), "a note on 13's lines");
    }
    let titled: Vec<String> = rt.elements().into_iter().filter_map(|e| e.help).collect();
    assert_eq!(titled, vec!["Codex".to_owned()], "the model's side titled with its runtime, the runtime's own side not titled");
}

// --- a-handoff-names-the-models-either-side.test.tsx ---

// case: draws each side’s mark beside the model it ran, the receiving side in its brand
#[test]
fn draws_each_sides_mark_beside_the_model_it_ran_the_receiving_side_in_its_brand() {
    let rt = drawn(switch(("codex", "gpt-6.1-sol"), ("claude", "claude-opus-5-5"), |to| to.created_at = "2026-10-16T14:05:00.000Z".into()), 900.0);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Handed off")));
    let drawn_marks = marks(&rt, 13.0);
    assert_eq!(drawn_marks.len(), 2, "a mark each side");
    let names: Vec<rune::ElementInfo> = rt.elements().into_iter().filter(|e| e.text.is_some() && e.rect[0] > drawn_marks[0].rect[0]).collect();
    let from = names.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("GPT-6.1") && t.ends_with("Sol"))).expect("the model Codex ran");
    let to = names.iter().find(|e| e.text.as_deref().is_some_and(|t| t.contains("Opus 5.5"))).expect("the model Claude Code ran");
    assert!(drawn_marks[0].rect[0] < from.rect[0] && from.rect[0] < drawn_marks[1].rect[0] && drawn_marks[1].rect[0] < to.rect[0], "each mark beside its model");
    assert_eq!(to.text_color, Some(crate::look::tokens(true).color("mark-claude")), "the receiving side in Claude's brand");
}

// case: says it whole to a screen reader: the model, and the runtime it ran on
#[test]
fn says_it_whole_to_a_screen_reader_the_model_and_the_runtime_it_ran_on() {
    let rt = drawn(switch(("codex", "gpt-6.1-sol"), ("claude", "claude-opus-5-5"), |_| {}), 900.0);
    let label = info(&rt, "seam").label.expect("a spoken label");
    let rest = label.strip_prefix("Handed off from GPT-6.1").unwrap_or_else(|| panic!("{label}"));
    let (from, to) = rest.split_once(" to ").unwrap_or_else(|| panic!("{label}"));
    assert!(from.ends_with("Sol on Codex") && to.ends_with("Opus 5.5 on Claude Code"), "{label}");
    assert_eq!(info(&rt, "seam").role, "separator");
}

// case: a side with no model recorded, or on the account default, is the runtime’s name, as before
#[test]
fn a_side_with_no_model_recorded_or_on_the_account_default_is_the_runtimes_name_as_before() {
    let rt = drawn(switch(("codex", ""), ("opencode", "account-default"), |_| {}), 900.0);
    assert_eq!(info(&rt, "seam").label.as_deref(), Some("Handed off from Codex to OpenCode"));
}
