//! DecisionCard.tsx and the pinned Electron rules copied verbatim next to this test.
use super::*;
use rune::{Color, Env, Runtime, TextStyle};

const CSS: &str = include_str!("decision_card_port.css");
const ASK: &str =
    "<locust-ask>\nWhich file is right?\n- Keep notes.md :: the newer one\n- Keep NOTES.txt\n</locust-ask>";

fn declaration(selector: &str, name: &str) -> &'static str {
    let (_, after) = CSS
        .split_once(&format!("\n{selector} {{"))
        .unwrap_or_else(|| panic!("{selector}"));
    after.split('}').next().unwrap().lines()
        .find_map(|line| line.trim().strip_prefix(name)?.strip_prefix(':'))
        .unwrap_or_else(|| panic!("{selector}: {name}"))
        .trim()
        .trim_end_matches(';')
}

fn variable(token: &str, dark: bool) -> String {
    let name = token.trim().strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap();
    crate::look::tokens(dark).raw(name)
}

fn px(value: &str) -> f32 {
    let value = if value.starts_with("var(") { variable(value, true) } else { value.into() };
    value.strip_suffix("px").unwrap().parse().unwrap()
}

fn ink(value: &str, dark: bool) -> Color {
    let name = value.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap();
    crate::look::tokens(dark).color(name)
}

fn close(got: f32, wanted: f32) {
    assert!((got - wanted).abs() < 0.08, "got {got}, wanted {wanted}");
}

fn asked() -> State {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm".into(), name: "Wren".into(), role: "Custom".into(), account: None, model: None,
        runtime: Some("claude".into()), runs_in: "ask".into(), folder: Some("/decision-unused".into()), busy: false,
    });
    s.selected = 0;
    s.route_can_run = false; // The real submit path is reached but this fixture can never start a run.
    s.conversations.insert("tm".into(), Conversation {
        conversation_id: None,
        turns: vec![("You".into(), "Which one?".into()), ("Wren".into(), ASK.into())],
    });
    s
}

/// The same message column entry point that Thread uses; no process-wide engine or browser setup.
fn window(s: State, dark: bool) -> Runtime<State> {
    let build = if dark { dark_thread } else { light_thread };
    let text = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = Runtime::with_text(s, build, (800.0, 600.0), Env::new(dark, 1.0), text);
    rt.frame(0.0);
    rt
}

fn dark_thread(s: &State, _: &mut Cx<State>) -> El {
    crate::messages::message_column(&[], "Wren", &Palette::new(true), s)
}

fn light_thread(s: &State, _: &mut Cx<State>) -> El {
    crate::messages::message_column(&[], "Wren", &Palette::new(false), s)
}

fn keyed<'a>(elements: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("Missing {key}"))
}

fn said<'a>(elements: &'a [rune::ElementInfo], words: &str) -> &'a rune::ElementInfo {
    elements.iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("Missing {words}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

// Code-only measurements: shell.css:1681–1718, 1771–1779, 1819–1823 and inherited body styles at :24–29.
#[test]
fn decision_copy_uses_the_cards_own_face_weights_sizes_and_ink() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    fn reference((words, style): &(&'static str, TextStyle), _: &mut Cx<(&'static str, TextStyle)>) -> El {
        col().items_start().child(text(*words).key("css-copy").font(*style).wrap())
    }
    let leading: f32 = crate::look::tokens(true).raw("leading-prose").parse().unwrap();
    for dark in [true, false] {
        let elements = window(asked(), dark).elements();
        let expectation = [
            ("Wren needs a decision to continue", ".lc-decision__title", "var(--lc-text-body)", true, false),
            ("Which file is right?", ".lc-decision__question", "var(--lc-text-ask)", false, false),
            ("Keep notes.md", ".lc-decision__label", "var(--lc-text-said)", true, false),
            ("the newer one", ".lc-decision__note", "var(--lc-text-ask)", false, false),
            ("Or reply below — you are not limited to these", ".lc-decision__foot", "var(--lc-text-ask-foot)", false, true),
        ];
        for (words, selector, size, bold, mono) in expectation {
            let size = px(if selector == ".lc-decision__title" { size } else { declaration(selector, "font-size") });
            let weight = if bold { declaration(selector, "font-weight").parse().unwrap() } else { 400.0 };
            let mut style = TextStyle { size, weight, line_height: size * leading, ..type_::BODY };
            if mono {
                let tracking: f32 = declaration(selector, "letter-spacing").strip_suffix("em").unwrap().parse().unwrap();
                style = style.mono().tracking(size * tracking);
            }
            let got = said(&elements, words);
            assert_eq!(got.text_color, Some(ink(declaration(selector, "color"), dark)), "{words}");
            // TextSystem::measure returns raster heights rounded up to whole pixels. The presented
            // Rune layout boxes under test have fractional heights from the CSS line-height.
            let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
            let mut expected = Runtime::with_text((words, style), reference, (800.0, 600.0), Env::new(dark, 1.0), fonts);
            expected.frame(0.0);
            let reference = expected.elements();
            let [_, _, width, height] = keyed(&reference, "css-copy").rect;
            close(got.rect[3], height);
            // The question deliberately stretches the available measure. Body rows may also stretch.
            if selector == ".lc-decision__title" {
                close(got.rect[2], width);
            }
        }
    }
}

// Code-only measurements: shell.css:1681–1689, 1729–1754, 1801–1816.
#[test]
fn decision_spacing_and_keycaps_use_the_pinned_card_rules() {
    let elements = window(asked(), true).elements();
    let root = keyed(&elements, "decision-card");
    let head = keyed(&elements, "decision-head");
    let question = keyed(&elements, "decision-question");
    let first = keyed(&elements, "decision-option-1");
    let second = keyed(&elements, "decision-option-2");
    let cap = keyed(&elements, "decision-key-1");
    let card_edge = px(declaration(".lc-decision", "border").split_whitespace().next().unwrap());
    let card_padding = px(declaration(".lc-decision", "padding"));
    close(head.rect[0] - root.rect[0], card_edge + card_padding);
    close(head.rect[1] - root.rect[1], card_edge + card_padding);
    close(question.rect[1] - head.rect[1] - head.rect[3], px(declaration(".lc-decision", "gap")));
    close(second.rect[1] - first.rect[1] - first.rect[3], px(declaration(".lc-decision__options", "gap")));
    let rule = ".lc-decision__key,\n.lc-question__key";
    close(cap.rect[2], px(declaration(rule, "min-width")));
    close(cap.rect[3], px(declaration(rule, "height")));
    close(cap.radius, px(declaration(rule, "border-radius")));
    close(cap.border_width, px(declaration(rule, "border-bottom-width")));
    let padding: Vec<_> = declaration(".lc-decision__option", "padding").split_whitespace().collect();
    close(cap.rect[0] - first.rect[0], first.border_width + px(padding[1]));
}

// Code-only state: shell.css:1740–1764. No unhovered option is nominated by a background.
#[test]
fn decision_options_stay_transparent_and_only_the_hovered_option_takes_hover_ink() {
    for dark in [true, false] {
        let mut rt = window(asked(), dark);
        let norm = rt.elements();
        for key in ["decision-option-1", "decision-option-2"] {
            let part = keyed(&norm, key);
            assert_eq!(part.fill, Color::TRANSPARENT);
            assert_eq!(part.border, ink("var(--lc-border-card)", dark));
            close(part.radius, px(declaration(".lc-decision__option", "border-radius")));
        }
        let (x, y) = rt.find("decision-option-2").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..40 { rt.frame(0.02); }
        let hover = rt.elements();
        let part = keyed(&hover, "decision-option-2");
        let rule = ".lc-decision__option:hover:not(:disabled)";
        // ElementInfo only reports the standing colours. Rune composites hover in a paint instance.
        let near_color = |a: [f32; 4], want: Color| {
            a.iter().zip(want.premul(1.0)).all(|(x, y)| (x - y).abs() < 0.002)
        };
        let matches_rect = |paint: [f32; 4], target: [f32; 4]| {
            paint.iter().zip(target).all(|(a, b)| (a - b).abs() < 0.75)
        };
        assert!(part.hover > 0.99);
        let surface = ink(declaration(rule, "background"), dark);
        let border = ink(declaration(rule, "border-color"), dark);
        assert!(rt.instances.iter().any(|i| matches_rect(i.rect, part.rect) && near_color(i.fill, surface)),
            "the hovered option paints the chip background");
        assert!(rt.instances.iter().any(|i| matches_rect(i.rect, part.rect) && near_color(i.border, border)),
            "the hovered option paints the hover border");
        let other = keyed(&hover, "decision-option-1");
        assert_eq!(other.hover, 0.0);
        assert!(!rt.instances.iter().any(|i| matches_rect(i.rect, other.rect) && near_color(i.fill, surface)),
            "the other option does not paint the chip background");
    }
}

// Code-only real press: DecisionCard.tsx:107–118; App.tsx:10629–10637; shared/decision.ts decisionReply.
// Both options answer in the same conversation, but neither authorizes a pending action.
#[test]
fn a_decision_option_reaches_the_same_composer_send_path_as_the_options_own_words() {
    for (key, words) in [
        ("decision-option-1", "Keep notes.md (the newer one). Continue with that."),
        ("decision-option-2", "Keep NOTES.txt. Continue with that."),
    ] {
        let mut rt = window(asked(), true);
        assert!(rt.state.composer_note.is_none());
        press(&mut rt, key);
        assert_eq!(rt.state.draft.text, words);
        assert!(rt.state.composer_note.is_some(), "the route guard in the real composer must run");
        assert!(rt.state.flight.is_none(), "the blocked fixture cannot start a run");
    }
}

#[test]
fn a_decision_option_leaves_a_half_written_message_and_its_file_in_the_box() {
    let mut s = asked();
    s.draft.replace_text("half a thought");
    s.attached = vec!["mine.md".into()];
    let mut rt = window(s, true);
    press(&mut rt, "decision-option-1");
    assert!(rt.state.composer_note.is_some(), "it says why nothing went");
    assert_eq!(rt.state.draft.text, "half a thought");
    assert_eq!(rt.state.attached, ["mine.md"]);
}

#[test]
fn job253_rejected_decision_press_keeps_the_unrelated_message_already_in_the_box() {
    #[inline(never)]
    fn mount() -> Box<Runtime<State>> {
        let text = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
        let mut rt = Box::new(Runtime::with_text(asked(), dark_thread, (800.0, 600.0), Env::new(true, 1.0), text));
        rt.frame(0.0);
        rt
    }
    let mut rt = mount();
    rt.state.draft.replace_text("My unrelated unsent message");
    press(&mut rt, "decision-option-1");
    assert!(rt.state.composer_note.is_some(), "the mounted press reached the route refusal");
    assert!(rt.state.flight.is_none(), "no turn was admitted");
    assert_eq!(rt.state.draft.text, "My unrelated unsent message",
        "a decision answers its own question; it never owns the contents of the box");
}

#[test]
fn a_decision_cannot_replace_the_draft_when_a_reply_is_already_being_sent() {
    let mut rt = window(asked(), true);
    let (x, y) = rt.find("decision-option-1").unwrap();
    rt.pointer_down(x, y);
    let (release, held) = std::sync::mpsc::channel::<()>();
    rt.state.draft.replace_text("my words");
    rt.state.sending.request((), move |()| {
        let _ = held.recv();
        Err("first send still pending".into())
    });
    // The old button was drawn before the send began. Its own press handler must recheck.
    rt.pointer_up(x, y);
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "my words");
    assert!(rt.state.composer_note.is_none());
    assert!(rt.find("decision-card").is_none());
    drop(release);
}

/// Opt-in evidence only; the GPU capture and Rune's headless instrumentation live in a separate test process.
#[test]
fn render_job47_decision_card_evidence() {
    let Some(dir) = std::env::var_os("JOB47_RENDER_DIR") else { return };
    const NAME: &str = "decision_card::decision_card_port_tests::render_job47_decision_card_evidence";
    const CHILD: &str = "JOB47_DECISION_RENDER_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture"])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
        return;
    }
    fn fixture(s: &State, _: &mut Cx<State>) -> El {
        col().w_full().padding(20.0).child(card(s, &Palette::new(true)).expect("decision"))
    }
    let out = std::path::PathBuf::from(dir).join("decision-card.png");
    let app = crate::main_window_look(rune::App::new(rune::AppSpec {
        fonts: crate::look::FONTS,
        families: ("Figtree", "Geist Mono"),
        ..rune::AppSpec::new("Decision card fixture", (600.0, 440.0), asked, fixture)
    }));
    let args = vec![
        "locust-native".into(), "--snap".into(), out.to_string_lossy().into_owned(), "--crop".into(),
        "decision-card".into(), "--size".into(), "600x440".into(), "--theme".into(), "dark".into(),
        "--scale".into(), "1".into(), "--at".into(), "1".into(),
    ];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args));
    assert!(out.is_file(), "capture was not written: {out:?}");
}

fn press_after(rt: &mut Runtime<State>, key: &str, change: impl FnOnce(&mut State)) {
    let (x, y) = rt.find(key).expect("the old choice was drawn");
    rt.pointer_down(x, y);
    rt.state.draft.replace_text("my words");
    change(&mut rt.state);
    rt.pointer_up(x, y);
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "my words");
    assert!(rt.state.composer_note.is_none(), "the stale choice must not enter the composer");
    assert!(rt.state.flight.is_none());
}

// Code-only: App.tsx:10629–10638 binds each answer to the conversation that asked.
#[test]
fn a_late_decision_press_cannot_answer_another_conversation_with_the_same_question() {
    let mut s = asked();
    s.conversations.get_mut("tm").unwrap().conversation_id = Some("first-chat".into());
    let mut rt = window(s, true);
    press_after(&mut rt, "decision-option-1", |s| {
        s.conversations.get_mut("tm").unwrap().conversation_id = Some("second-chat".into());
    });
    assert!(rt.find("decision-option-1").is_some(), "the other chat may ask the same question");
}

// Code-only: DecisionCard.tsx:106–118 binds the choice and its note to the question that was drawn.
#[test]
fn a_late_decision_press_cannot_choose_an_option_from_a_replaced_question() {
    let mut rt = window(asked(), true);
    press_after(&mut rt, "decision-option-1", |s| {
        let turn = s.conversations.get_mut("tm").unwrap().turns.last_mut().unwrap();
        turn.1 = ASK.replace("the newer one", "the older one");
    });
    assert!(rt.find("decision-option-1").is_some(), "this is still an active card");
}

// Code-only: App.tsx:10629–10638 answers the current completed turn only.
#[test]
fn a_late_decision_press_cannot_answer_identical_words_on_a_newer_turn() {
    let mut rt = window(asked(), true);
    press_after(&mut rt, "decision-option-2", |s| {
        s.conversations.get_mut("tm").unwrap().turns.extend([
            ("You".into(), "Show me those options again".into()),
            ("Wren".into(), ASK.into()),
        ]);
    });
    assert!(rt.find("decision-option-2").is_some());
}

// Code-only: App.tsx:10629–10638. Unsaved conversations have no conversation ID; the teammate still owns the reply.
#[test]
fn a_late_decision_press_cannot_answer_another_teammates_unsaved_chat() {
    let mut s = asked();
    s.teammates.push(Teammate {
        id: "other".into(), name: "Sol".into(), role: "Custom".into(), account: None, model: None,
        runtime: Some("claude".into()), runs_in: "ask".into(), folder: Some("/decision-unused".into()), busy: false,
    });
    s.conversations.insert("other".into(), Conversation {
        conversation_id: None,
        turns: vec![("You".into(), "Which one?".into()), ("Sol".into(), ASK.into())],
    });
    let mut rt = window(s, true);
    press_after(&mut rt, "decision-option-1", |s| s.selected = 1);
    assert!(rt.find("decision-option-1").is_some());
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Sol needs a decision to continue")));
}

// Code-only: a recorded conversation keeps its anchor across turns; the ledger tip says which mission asked.
#[test]
fn a_late_decision_press_cannot_answer_an_older_ledger_tip() {
    let mut s = asked();
    s.ledger = Some(LedgerPane {
        header: s.teammates.remove(0),
        conversation: Conversation { conversation_id: Some("anchor".into()), turns: vec![] },
        items: vec![
            ledger::Item::User("Which one?".into()),
            ledger::Item::Assistant { item_id: "ask".into(), text: ASK.into(), r#final: true },
        ],
        dir: Default::default(),
        worker: None,
        snapshot: ledger::Snapshot { tip: "first-mission".into(), ..Default::default() },
        cold_tip: None,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = window(s, true);
    press_after(&mut rt, "decision-option-1", |s| {
        s.ledger.as_mut().unwrap().snapshot.tip = "next-mission".into();
    });
    assert!(rt.find("decision-option-1").is_some());
}

// case: shell.css:1697–1710,9461–9466 — Job232 corrects the actual optical offset while keeping the row.
#[test]
fn the_drawn_decision_header_aligns_title_and_standing_on_the_baseline() {
    const STYLE: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    assert!(STYLE.split(".lc-decision__head {").nth(1).unwrap().split('}').next().unwrap()
        .contains("align-items: baseline"));
    let standing = decision_standing(&asked());
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut rt = window(asked(), dark);
            rt.set_font_smoothing(smoothing);
            rt.frame(0.0);
            let drawn = rt.elements();
            let title=keyed(&drawn,"decision-title-group").rect;
            let meta=said(&drawn,standing).rect;
            close(title[1]+title[3]/2.0,meta[1]+meta[3]/2.0);
            let actual_offset=meta[1]-title[1];
            let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
            let mut reference = Runtime::with_text(standing, |standing, _| {
                let title = TextStyle { weight: 600.0, ..type_::said(px("var(--lc-text-body)")) };
                let meta = type_::said(px("var(--lc-text-mono-caption)")).mono();
                row().w_full().center_y()
                    .child(row().center_y().key("title").child(el().h(13.0))
                        .child(text("Wren needs a decision to continue").font(title)))
                    .child(text(*standing).key("standing").font(meta))
            }, (800.0, 600.0), Env::new(dark, 1.0), fonts);
            reference.set_font_smoothing(smoothing);
            reference.frame(0.0);
            let expected = reference.elements();
            close(actual_offset, keyed(&expected, "standing").rect[1] - keyed(&expected, "title").rect[1]);
        }
    }
}

/// The two share a centre here, yet the row stays as tall as Electron's `align-items: baseline` makes it, or the question
/// and every choice under it move up.
#[test]
fn the_decision_header_is_as_tall_as_a_row_lined_up_on_the_baseline() {
    let standing = decision_standing(&asked());
    for dark in [true, false] {
        let rt = window(asked(), dark);
        let head = keyed(&rt.elements(), "decision-head").rect;
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
        let mut reference = Runtime::with_text(standing, |standing, _| {
            let title = TextStyle { weight: 600.0, ..type_::said(px("var(--lc-text-body)")) };
            let meta = type_::said(px("var(--lc-text-mono-caption)")).mono();
            col().w_full().child(row().key("head").w_full().items_baseline()
                .child(row().center_y().child(rune::icon(&crate::look::icons::DIFF, 13.0))
                    .child(text("Wren needs a decision to continue").font(title)))
                .child(text(*standing).font(meta)))
        }, (800.0, 600.0), Env::new(dark, 1.0), fonts);
        reference.frame(0.0);
        close(head[3], keyed(&reference.elements(), "head").rect[3]);
    }
}

// case: shell.css:1713–1718 — a question uses pretty breaks instead of leaving a word alone on the last line.
#[test]
fn a_long_decision_question_uses_the_referees_pretty_paragraph_rule() {
    const QUESTION: &str = "Do we keep the newer notes and put the old copy in the archive?";
    assert_eq!(declaration(".lc-decision__question", "text-wrap"), "pretty");
    let ask_size = px(declaration(".lc-decision__question", "font-size"));
    let mut s = asked();
    s.conversations.get_mut("tm").unwrap().turns.last_mut().unwrap().1 =
        ASK.replace("Which file is right?", QUESTION);
    let mut rt = Runtime::with_text((s, ask_size), |(s, ask_size), cx| {
        let dark = cx.system_dark();
        let l = crate::look::controls::Look::new(dark);
        let face = type_::said(*ask_size);
        let inset = l.t.px("space-5") + 1.0;
        col().w_full().gap(12.0)
            .child(card(s, &Palette::new(dark)).expect("the fixture has a decision"))
            .child(col().w_full().px(inset).child(text(QUESTION).key("css-pretty").font(face).w_full().pretty_lines()))
            .child(col().w_full().px(inset).child(text(QUESTION).key("css-plain").font(face).w_full().wrap()))
    }, (400.0, 800.0), Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")));
    let glyph_rows = |rt: &Runtime<(State, f32)>, key: &str| {
        let elements = rt.elements();
        let [x, y, w, h] = keyed(&elements, key).rect;
        let mut result = vec![0; (h / type_::said(ask_size).line_px()).round() as usize];
        let line = type_::said(ask_size).line_px();
        for glyph in rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
            && i.rect[0] >= x - 1.0 && i.rect[0] < x + w && i.rect[1] >= y && i.rect[1] < y + h)
        {
            let index = ((glyph.rect[1] - y) / line).floor() as usize;
            result[index] += 1;
        }
        result
    };
    for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
        rt.set_font_smoothing(smoothing);
        let mut distinct = 0;
        for width in 170..=440 {
            rt.set_viewport((width as f32, 800.0), 1.0);
            rt.frame(0.0);
            let pretty = glyph_rows(&rt, "css-pretty");
            if pretty == glyph_rows(&rt, "css-plain") {
                continue;
            }
            distinct += 1;
            assert_eq!(glyph_rows(&rt, "decision-question"), pretty, "at {width} points");
        }
        assert!(distinct > 0, "the fixture must distinguish pretty and plain wrapping");
    }
}

// A decision must not take the live composer words while admission is
// waiting for a reference owned by that same composer.
#[test]
fn job253_pending_reference_refusal_preserves_the_decisions_unrelated_draft() {
    #[inline(never)]
    fn mount() -> Box<Runtime<State>> {
        let mut s = asked();
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
        s.route_can_run = true;
        s.selected_ready = true;
        s.draft.replace_text("My unrelated unsent message");
        s.references_key = crate::composer_wiring::conversation_draft_key(&s).expect("the drawn box owns references");
        s.reference_work.busy = true;
        let text = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
        let mut rt = Box::new(Runtime::with_text(s, dark_thread, (800.0, 600.0), Env::new(true, 1.0), text));
        rt.frame(0.0);
        rt
    }
    let mut rt = mount();
    assert!(crate::reference_chips::pending_here(&rt.state));
    assert!(crate::composer_wiring::send_blocked_now(&rt.state).is_none(), "the route itself is ready");
    press(&mut rt, "decision-option-1");
    assert_eq!(rt.state.composer_note.as_deref(), Some(crate::reference_chips::WAIT_FOR_REFERENCES));
    assert!(rt.state.flight.is_none());
    assert_eq!(rt.state.draft.text, "My unrelated unsent message");
}
