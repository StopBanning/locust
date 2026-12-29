//! TeammateSetup.tsx: exercise the mounted Setup panel against the pinned renderer's cases and CSS.
use super::*;
use locust_core::store::Store;
use locust_core::teammate_setup::{
    FolderKind, FolderSetup, LastTurnSetup, MemorySetup, PersonalSkillsSetup, RuntimeFileSetup, SkillsSetup,
};
use rune::{Env, Runtime};

const ID: &str = "tm_ada";
const MODEL: &str = "Claude Code / Haiku 5.5 · Auto";
const PROBLEM: &str = "This teammate’s setup could not be read. Nothing was changed.";

fn ada() -> Teammate {
    Teammate {
        id: ID.into(), name: "Ada".into(), role: "Research & Briefs".into(), runtime: Some("claude".into()),
        model: Some("haiku".into()), account: None, busy: false, runs_in: "auto".into(), folder: None,
    }
}

fn card() -> SetupCard {
    SetupCard {
        opening: std::sync::Arc::new(()), teammate_id: ID.into(), setup: None, problem: None,
    }
}

// a-teammates-setup-is-one-command-away.test.tsx:13–29, the same fixture.
fn setup() -> TeammateSetup {
    TeammateSetup {
        teammate_id: ID.into(),
        folder: FolderSetup { name: "locust".into(), kind: FolderKind::Project },
        locust_md: None,
        runtime_file: Some(RuntimeFileSetup { name: "CLAUDE.md".into(), lines: Some(3) }),
        group: None,
        instructions: 49,
        about_you: true,
        memory: MemorySetup { on: false, count: 0 },
        skills: Some(SkillsSetup {
            own: vec!["evidence-first".into()], project: 2, project_folders: Vec::new(),
            personal: PersonalSkillsSetup { count: 5, lent: true, found_itself: false }, library: 0,
        }),
        connectors: Some(vec!["Gmail".into()]),
        lessons: 0,
        last_turn: Some(LastTurnSetup { version: Some("2.1.310".into()), tools: Some(21), skills: Some(8), mcp_servers: None, agents: None }),
    }
}

fn state(open: Option<SetupCard>) -> State {
    let mut s = State::default();
    if crate::pages::is(&s, crate::pages::Page::Home) {
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
    }
    s.teammates.push(ada());
    s.selected = 0;
    s.conversations.insert(ID.into(), Conversation::default());
    s.setup_card = open;
    s
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1100.0, 720.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..25 { rt.frame(0.016); }
}

fn item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn seen(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

fn queue_press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is not drawn"));
    assert!(rt.element_at(x, y).is_some_and(|hit| hit.key() == Some(key) || hit.path().contains(key)),
        "press must hit the actual {key} control");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

// case: says the model first, then each layer under its section
#[test]
fn says_the_model_first_then_each_layer_under_its_section() {
    let mut c = card();
    c.setup = Some(setup());
    let rt = draw(state(Some(c)));
    let said = seen(&rt);
    assert_eq!(item(&rt, "setup-card").label.as_deref(), Some("Ada’s setup"));
    assert!(said.find(MODEL).unwrap() < said.find("Every turn").unwrap());
    for expected in ["Every turn", "When the work matches", "Only when you tune it", "Its last turn here",
        "3 lines, read by Claude Code itself", "evidence-first", "5 skills", "On: Gmail", "21 tools, 8 skills"] {
        assert!(said.contains(expected), "{expected} missing from {said}");
    }
    assert_eq!(item(&rt, "setup-edit").label.as_deref(), Some("Edit teammate"));
}

// case: opens before a teammate’s first turn too, for the teammate the box is addressed to (0.813)
#[test]
fn opens_before_a_teammates_first_turn_for_the_teammate_the_box_addresses() {
    let mut rt = draw(state(None));
    assert!(rt.state.conversations[ID].turns.is_empty());
    queue_press(&mut rt, "composer");
    settle(&mut rt);
    rt.paste("/setup");
    rt.frame(0.016);
    rt.key(rune::Key::Enter.into());
    settle(&mut rt);
    assert_eq!(rt.state.setup_card.as_ref().map(|c| c.teammate_id.as_str()), Some(ID));
    assert!(rt.state.conversations[ID].turns.is_empty(), "/setup does not start a run");
    assert_eq!(item(&rt, "setup-card").label.as_deref(), Some("Ada’s setup"));
}

// case: says it is reading, or why it could not, and nothing else
#[test]
fn says_it_is_reading_or_why_it_could_not_and_nothing_else() {
    let mut c = card();
    let loading = draw(state(Some(c.clone())));
    assert_eq!(item(&loading, "setup-reading").role, "status");
    assert!(seen(&loading).contains("Reading what shapes Ada’s turns…"));
    assert!(!seen(&loading).contains("Every turn"));
    c.problem = Some(PROBLEM.into());
    let failed = draw(state(Some(c)));
    let error = item(&failed, "setup-error");
    assert_eq!(error.role, "alert");
    assert_eq!(error.text.as_deref(), Some(PROBLEM));
    assert_eq!(error.text_color, Some(color("#ee9188"))); // Electron tokens.css:310, --lc-red-text (dark).
    assert!(!seen(&failed).contains("Every turn"));
    assert!(!seen(&failed).contains("Reading what shapes"));
}

// Electron has no CSS dimensions case. shell.css:10705–10783,11262–11340,25083–25087 at 3f8b2e0b2.
#[test]
fn the_mounted_frame_has_the_electron_header_fact_cells_and_footer() {
    // Choose a short value so the 14px / 21px row at our narrower mount measures one text line.
    // The named Electron case still measures the full model label separately.
    let mut s = state(Some(card()));
    s.teammates[0].runtime = Some("codex".into());
    s.teammates[0].model = Some("o3".into());
    s.teammates[0].runs_in = "ask".into();
    let rt = draw(s);
    let frame = item(&rt, "setup-card");
    let head = item(&rt, "setup-head");
    let close = item(&rt, "setup-close");
    let foot = item(&rt, "setup-foot");
    let ghost = item(&rt, "setup-close-foot");
    let edit = item(&rt, "setup-edit");
    let model = item(&rt, "setup-model");
    let fact = item(&rt, "setup-model-row-0");
    let label = item(&rt, "setup-model-label-0");
    assert_eq!(frame.role, "dialog");
    assert_eq!(frame.radius, 14.0);
    assert_eq!(frame.fill, color("#1b1e1f"));
    assert_eq!(frame.border_width, 1.0);
    assert_eq!(head.rect[3], 56.0);
    assert_eq!(head.border_width, 1.0);
    assert_eq!(close.rect[2..], [28.0, 28.0]);
    assert_eq!(close.label.as_deref(), Some("Close"));
    assert_eq!(model.radius, 7.0);
    assert_eq!(model.border_width, 1.0);
    assert_eq!(model.fill, color("#191c1d"));
    assert_eq!(label.rect[3], 21.0);
    assert_eq!(fact.rect[3], 4.0 + 21.0 + 4.0);
    // The old 380px side mount hit the 120px minimum. Electron shell.css:25098
    // uses the 34% track at this width, counting the fact's horizontal padding out.
    let row = setup_css_value(".lc-setup__row", "grid-template-columns");
    let (min, share) = row.strip_prefix("minmax(").unwrap().split_once("px, ").unwrap();
    let min = min.parse::<f32>().unwrap();
    let share = share.split_once('%').unwrap().0.parse::<f32>().unwrap() / 100.0;
    assert!((label.rect[2] - ((fact.rect[2] - 2.0 * 6.0) * share).max(min)).abs() < 0.5);
    let mut short_model = state(Some(card()));
    short_model.teammates[0].runtime = Some("codex".into());
    short_model.teammates[0].model = Some("o3".into());
    short_model.teammates[0].runs_in = "ask".into();
    let narrow = draw_at(short_model, 450.0, 720.0, true);
    assert!((item(&narrow, "setup-model-label-0").rect[2] - min).abs() < 0.5,
        "the same mounted dialog uses the 120px minimum when its grid narrows");
    assert!((label.rect[0] - fact.rect[0] - 6.0).abs() < 0.5);
    assert_eq!(ghost.rect[3], 32.0);
    assert_eq!(edit.rect[3], 32.0);
    assert_eq!(foot.border_width, 1.0);
    assert!((edit.rect[0] - (ghost.rect[0] + ghost.rect[2]) - 10.0).abs() < 0.5);
    assert!((foot.rect[0] + foot.rect[2] - (edit.rect[0] + edit.rect[2]) - 16.0).abs() < 0.5);
}

// No Electron press cases; follow TeammateSetup.tsx:29,57,58 and App.tsx:11606.
#[test]
fn the_header_close_closes_setup_without_opening_the_teammate_form() {
    let mut rt = draw(state(Some(card())));
    queue_press(&mut rt, "setup-close");
    settle(&mut rt);
    assert!(rt.state.setup_card.is_none());
    assert!(!rt.state.people_panel.form_open);
}

#[test]
fn the_footer_close_closes_setup_without_opening_the_teammate_form() {
    let mut rt = draw(state(Some(card())));
    queue_press(&mut rt, "setup-close-foot");
    settle(&mut rt);
    assert!(rt.state.setup_card.is_none());
    assert!(!rt.state.people_panel.form_open);
}

#[test]
fn edit_opens_the_form_without_saving_a_teammate() {
    struct Profile(std::path::PathBuf);
    impl Drop for Profile {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let dir = Profile(std::env::temp_dir().join(format!("locust-setup-port-{}", locust_core::invariants::unique_nanos())));
    let store = Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let before = serde_json::json!({
        "schemaVersion": 1, "missionOwners": {}, "settings": {},
        "teammates": [{"teammateId": ID, "name": "Ada", "role": "Research & Briefs", "createdAt": "2026-09-16T08:00:00.000Z"}],
    });
    store.save_json("teammates.json", &before).unwrap();
    let mut s = state(Some(card()));
    s.data = Some(store.clone());
    let path = store.root().join("teammates.json");
    let original = std::fs::read(&path).unwrap();
    let mut rt = draw(s);
    queue_press(&mut rt, "setup-edit");
    settle(&mut rt);
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    settle(&mut rt);
    assert!(rt.state.setup_card.is_none());
    assert!(rt.state.people_panel.form_open);
    assert_eq!(rt.state.people_panel.entry["teammateId"], ID);
    assert_eq!(std::fs::read(path).unwrap(), original, "Edit only opens a form; it does not write the teammate");
}

#[test]
fn an_old_edit_press_does_not_open_the_form_for_a_new_setup() {
    let mut rt = draw(state(Some(card())));
    // Install a new opening for the same teammate, then press the still-mounted old button.
    rt.state.setup_card = Some(card());
    queue_press(&mut rt, "setup-edit");
    settle(&mut rt);
    assert!(rt.state.setup_card.is_some());
    assert!(!rt.state.people_panel.form_open);
}

#[test]
fn a_removed_teammates_old_edit_press_cannot_open_a_create_form() {
    let mut rt = draw(state(Some(card())));
    rt.state.teammates.clear();
    queue_press(&mut rt, "setup-edit");
    settle(&mut rt);
    assert!(!rt.state.people_panel.form_open);
}

// Electron useModal.ts:48–89. No renderer case drives the keyboard.
#[test]
fn setup_traps_keyboard_focus_and_escape_dismisses_it() {
    let mut rt = draw(state(Some(card())));
    assert!(item(&rt, "composer").inert, "the conversation cannot take input behind setup");
    for _ in 0..4 {
        rt.key(rune::Key::Tab.into());
        settle(&mut rt);
        assert!(rt.elements().into_iter().any(|e| e.focused && e.key.as_deref().is_some_and(|key| key.starts_with("setup-"))));
    }
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(rt.state.setup_card.is_none());
    assert!(!item(&rt, "composer").inert);
}

fn mounted_pretty_note(c: SetupCard, name: &str, dark: bool, smoothing: rune::FontSmoothing) -> Runtime<State> {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut s = state(Some(c));
    s.teammates[0].name = name.into();
    let mut rt = Runtime::with_text(s, |s, cx| {
        let p = Palette::new(cx.system_dark());
        // These fixtures' Electron line lengths were measured in a 380px dialog.
        // A narrow host still gives the same CSS body and keeps the wrapping witness.
        col().w_full().h_full()
            .child(col().w(380.0).h_full().children(super::view(s, &p)))
    }, (800.0, 800.0), Env::new(dark, 1.0), fonts);
    settle(&mut rt);
    rt
}

fn line_glyphs(rt: &Runtime<State>, key: &str) -> Vec<usize> {
    let [x, y, w, h] = item(rt, key).rect;
    let mut out = vec![0; (h / 19.5).round() as usize];
    for glyph in rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH) {
        let [gx, gy, gw, gh] = glyph.rect;
        let gx = gx + gw * 0.5;
        let gy = gy + gh * 0.5;
        if gx >= x && gx < x + w && gy >= y && gy < y + h {
            if let Some(line) = out.get_mut(((gy - y) / 19.5).floor() as usize) {
                *line += 1;
            }
        }
    }
    out
}

fn assert_electron_lines(c: &SetupCard, name: &str, key: &str, expected: &[&str]) {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let window = mounted_pretty_note(c.clone(), name, dark, smoothing);
            assert_eq!(item(&window, key).text.as_deref(), Some(expected.join(" ").as_str()));
            // These ASCII words and the smart apostrophe/ellipsis have one glyph per non-space
            // character in Figtree. Count their actual painted line, not an unwrapped string.
            let count: Vec<_> = expected.iter().map(|s| s.chars().filter(|c| !c.is_whitespace()).count()).collect();
            assert_eq!(line_glyphs(&window, key), count, "{dark:?} / {smoothing:?}");
        }
    }
}

// Measured from TeammateSetup.tsx:44 under shell.css:11248–54, in Electron with Figtree loaded.
#[test]
fn a_setup_section_avoids_an_orphan_in_the_drawn_note() {
    let mut c = card();
    c.setup = Some(setup());
    assert_electron_lines(&c, "Ada Ada Ada Ada Ada", "setup-note-0", &[
        "What Ada Ada Ada Ada Ada is given on every turn, in",
        "this order.",
    ]);
}

// TeammateSetup.tsx:40 shares the same rule while the setup is being read.
#[test]
fn the_loading_note_uses_the_dialog_note_breaks_too() {
    let c = card();
    assert_electron_lines(&c, "Ada Ada Ada Ada Ada Ada Ada", "setup-reading", &[
        "Reading what shapes Ada Ada Ada Ada Ada Ada",
        "Ada’s turns…",
    ]);
}

#[test]
#[ignore = "optional Job 74 visual proof; run alone with LOCUST_SETUP_WRAP_SNAP"]
fn draw_the_real_setup_note_for_the_side_by_side() {
    let Ok(path) = std::env::var("LOCUST_SETUP_WRAP_SNAP") else { return };
    let mut c = card();
    c.setup = Some(setup());
    let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Setup wrapping", (438.0, 800.0), State::default, |s, cx| {
            let p = Palette::new(cx.system_dark());
            col().w_full().h_full().items_center().fill(p.bg)
                .child(col().w(380.0).children(super::view(s, &p)))
        })
    };
    let tree = std::path::Path::new(&path).with_extension("json");
    let args = ["--snap", &path, "--tree", tree.to_str().unwrap(), "--scale", "1", "--theme", "dark"];
    let app = rune::App::new(spec).init(move || {
        let mut s = state(Some(c));
        s.teammates[0].name = "Ada Ada Ada Ada Ada".into();
        s
    }).srgb_blend(true)
        .font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

// case: TeammateSetup.tsx:24–26; shell.css:10670–10680 — the setup modal overlays the window, not the thread's pane.
#[test]
fn setup_scrim_covers_the_window_without_reflowing_the_conversation() {
    let mut rt = draw(state(None));
    let thread = item(&rt, "app-panes").rect;
    rt.update(|s, _| s.setup_card = Some(card()));
    settle(&mut rt);
    let scrim = item(&rt, "dialog-scrim-setup").rect;
    let dialog = item(&rt, "setup-card").rect;
    let titlebar = crate::look::controls::Look::new(true).t.px("titlebar-height");
    // Electron shell.css:10663 places the absolute scrim below the titlebar.
    assert_eq!(scrim, [0.0, titlebar, 1100.0, 720.0 - titlebar]);
    assert!((dialog[0] + dialog[2] * 0.5 - (scrim[0] + scrim[2] * 0.5)).abs() < 1.0);
    assert_eq!(item(&rt, "app-panes").rect, thread, "the dialog must not consume thread width");
    assert!(item(&rt, "composer").inert);
    queue_press(&mut rt, "setup-close");
    settle(&mut rt);
    assert!(rt.find("dialog-scrim-setup").is_none());
    assert!(!item(&rt, "composer").inert);
}

// case: App.tsx:4931–4935; TeammateSetup.tsx:38–40 — show Reading after the real /setup press, then the host refusal.
#[test]
fn slash_setup_draws_reading_until_the_worker_answer_is_polled() {
    let mut rt = draw(state(None));
    let (wake, landed) = std::sync::mpsc::channel();
    rt.state.setup_card_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    queue_press(&mut rt, "composer");
    settle(&mut rt);
    rt.paste("/setup");
    rt.frame(0.016);
    rt.key(rune::Key::Enter.into());
    settle(&mut rt);
    let reading = item(&rt, "setup-reading");
    assert_eq!(reading.role, "status");
    assert_eq!(reading.text.as_deref(), Some("Reading what shapes Ada’s turns…"));
    assert!(rt.find("setup-error").is_none());
    landed.recv_timeout(std::time::Duration::from_secs(5)).expect("Setup worker did not wake the window");
    rt.update(|s, _| assert!(poll(s)));
    settle(&mut rt);
    assert!(rt.find("setup-reading").is_none());
    assert_eq!(item(&rt, "setup-error").text.as_deref(), Some(PROBLEM));
    assert_eq!(item(&rt, "setup-error").role, "alert");
    assert!(rt.state.conversations[ID].turns.is_empty(), "/setup does not send work");
}

// case: App.tsx:4933–4935 — a response for an earlier opening cannot replace the current dialog.
#[test]
fn a_setup_worker_answer_for_an_earlier_opening_is_discarded() {
    let mut rt = draw(state(None));
    let (wake, landed) = std::sync::mpsc::channel();
    rt.state.setup_card_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    rt.update(|s, _| open_for_teammate(s, ID));
    settle(&mut rt);
    landed.recv_timeout(std::time::Duration::from_secs(5)).expect("Setup worker did not wake the window");
    // Replacing the modal changes identity even when it shows the same teammate.
    rt.update(|s, _| s.setup_card = Some(card()));
    rt.update(|s, _| assert!(!poll(s), "a stale answer must not change the new opening"));
    settle(&mut rt);
    assert_eq!(item(&rt, "setup-reading").text.as_deref(), Some("Reading what shapes Ada’s turns…"));
    assert!(rt.find("setup-error").is_none());
}

// case: App.tsx:11614–11621, routeName.ts:248–259,273–284 — use the saved route's display name and mode, never the model id.
#[test]
fn setup_names_the_current_saved_route_before_the_details_not_its_raw_model_id() {
    let mut s = state(None);
    s.teammates[0].runtime = Some("codex".into());
    s.teammates[0].model = Some("synthetic-model".into());
    s.teammates[0].runs_in = "approve-each".into();
    crate::setup_card::open_for_teammate(&mut s, ID);
    let mut rt = draw(s);
    assert_eq!(item(&rt, "setup-model-label-0").text.as_deref(), Some("Model"));
    assert_eq!(item(&rt, "setup-model-value-0").text.as_deref(), Some("Codex CLI / Synthetic Model · Approve each action"));
    rt.update(|s, _| {
        s.teammates[0].name = "Ada Lovelace".into();
        s.teammates[0].runtime = Some("claude".into());
        s.teammates[0].model = Some("haiku".into());
        s.teammates[0].runs_in = "auto".into();
    });
    settle(&mut rt);
    assert_eq!(item(&rt, "setup-card").label.as_deref(), Some("Ada Lovelace’s setup"));
    assert_eq!(item(&rt, "setup-model-value-0").text.as_deref(), Some(MODEL));
}

// case: App.tsx:11617–11621 — a teammate with no saved route names the actual composer pick, without borrowing its mode.
#[test]
fn setup_without_a_saved_route_names_the_chat_box_pick_and_does_not_imply_a_mode() {
    let mut s = state(None);
    s.teammates[0].runtime = None;
    s.teammates[0].model = None;
    s.teammates[0].runs_in = "approve-each".into();
    crate::pick_composer_model(&mut s, ID, TurnPick {
        runtime: Some("claude".into()), model: "haiku".into(), effort: None, account: None
    });
    crate::setup_card::open_for_teammate(&mut s, ID);
    let rt = draw(s);
    assert_eq!(item(&rt, "setup-model-value-0").text.as_deref(), Some(
        "Claude Code / Haiku 5.5 — the chat box’s, as it has none of its own"
    ));
}

// case: App.tsx:11614–11621 — removing a teammate drops that setup instead of silently mounting another name.
#[test]
fn the_setup_dialog_disappears_when_its_teammate_leaves_the_current_roster() {
    let mut rt = draw(state(Some(card())));
    assert_eq!(item(&rt, "setup-card").label.as_deref(), Some("Ada’s setup"));
    rt.update(|s, _| {
        let mut other = ada();
        other.id = "tm_other".into();
        other.name = "Other".into();
        s.conversations.insert(other.id.clone(), Conversation::default());
        s.teammates = vec![other];
    });
    settle(&mut rt);
    assert!(rt.find("setup-card").is_none() && rt.find("setup-edit").is_none());
    assert!(!item(&rt, "composer").inert);
    assert!(!rt.state.people_panel.form_open);
}

// case: App.tsx:4923–4933 — /setup refuses a conversation whose teammate is no longer on the roster, without reading setup.
#[test]
fn slash_setup_refuses_a_deleted_teammate_in_the_still_open_conversation() {
    let mut s = state(None);
    // A conversation opened from the ledger retains its header until the window refreshes.
    s.ledger = Some(crate::LedgerPane {
        header: ada(),
        conversation: Conversation { conversation_id: Some("mission_ada".into()), turns: Vec::new() },
        items: Vec::new(),
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { tip: "mission_ada".into(), ..Default::default() },
        cold_tip: None,
        due: f64::INFINITY,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = draw(s);
    queue_press(&mut rt, "composer");
    settle(&mut rt);
    rt.paste("/setup");
    rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "/setup");

    // Removal arrives before the next frame; the mounted composer still belongs to Ada.
    rt.state.teammates.clear();
    assert_eq!(crate::selected_conversation(&rt.state).map(|(mate, _)| mate.id.as_str()), Some(ID));
    rt.key(rune::Key::Enter.into());
    settle(&mut rt);

    assert_eq!(
        rt.state.composer_note.as_deref(),
        Some("Open a teammate’s conversation to see its setup."),
        "the mounted request must refuse before attempting to read the removed teammate's setup",
    );
    assert!(rt.state.setup_card.is_none() && rt.find("setup-card").is_none());
    assert!(!rt.state.people_panel.form_open && rt.state.flight.is_none());
    assert!(rt.state.ledger.as_ref().unwrap().conversation.turns.is_empty(), "/setup does not send work");
}

// Electron main/a-teammates-setup-is-read-fresh.test.ts:265–271; index.ts:5790–5819.
// case: answers only the window, reads the conversation only when it is the teammate’s, and writes nothing
#[test]
fn mounted_setup_reads_an_owned_turn_fresh_and_does_not_seed_or_write_either_profile() {
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;
    struct Profile(PathBuf);
    impl Drop for Profile {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let profile = Profile(std::env::temp_dir().join(format!("locust-setup-ownership-{}", locust_core::invariants::unique_nanos())));
    let source = profile.0.join("electron");
    let native = profile.0.join("native");
    let work = profile.0.join("work");
    fs::create_dir_all(source.join("mission-ledger")).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::write(work.join(".git"), "A setup sandbox boundary.").unwrap();
    fs::write(work.join("LOCUST.md"), "Check the output.\n").unwrap();
    let store = Store::new(native.clone(), source.clone()).unwrap();
    let team = json!({
        "schemaVersion":1,
        "teammates":[
            {"teammateId":ID,"name":"Ada","role":"Research & Briefs","route":{"runtime":"claude","model":"haiku","mode":"auto"}},
            {"teammateId":"tm_other","name":"Other","role":"Research & Briefs"}
        ],
        "missionOwners":{"m_setup_owner":ID,"m_setup_other":"tm_other"},
        "settings":{"memoryMode":"project"}
    }).to_string();
    let groups = json!({"schemaVersion":1,
        "groups":[{"groupId":"grp_setup","name":"Release","instructions":"Ship once a day.","createdAt":"2026-10-21T12:00:00Z"}],
        "members":{"m_setup_owner":"grp_setup","m_setup_other":"grp_setup"}
    }).to_string();
    let memories = json!({"schemaVersion":1,"memories":[
        {"memoryId":"mem_setup","text":"Use local fixtures.","scope":"global","status":"kept","enabled":true},
        {"memoryId":"mem_disabled","text":"Do not count this.","scope":"global","status":"kept","enabled":false},
        {"memoryId":"mem_elsewhere","text":"Do not count another folder.","scope":"workspace","workspaceId":"not-the-workspace","status":"kept","enabled":true}
    ]}).to_string();
    for (name, contents) in [("teammates.json", &team), ("groups.json", &groups), ("memories.json", &memories)] {
        fs::write(source.join(name), contents).unwrap();
    }
    let events = |id: &str, tools: u32| {
        let header = json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
            "missionId":id,"runtime":"claude","model":"haiku","prompt":"Local Setup fixture","createdAt":"2026-10-21T12:00:00Z"
        }});
        let start = json!({"schemaVersion":27,"recordType":"mission.event","event":{
            "sequence":1,"occurredAt":"2026-10-21T12:00:01Z","type":"run.started","payload":{"runtimeThreadId":"s","evidence":{
                "raw":{"claude_code_version":"2.1.310","toolCount":tools,"skillCount":0},"redacted":true
            }}
        }});
        format!("{header}\n{start}\n")
    };
    let own = events("m_setup_owner", 21);
    let other = events("m_setup_other", 99);
    fs::write(source.join("mission-ledger/m_setup_owner.jsonl"), &own).unwrap();
    fs::write(source.join("mission-ledger/m_setup_other.jsonl"), &other).unwrap();

    let mut s = state(None);
    s.data = Some(store);
    s.home.folder_path = Some(work.to_string_lossy().into_owned());
    s.ledger = Some(crate::LedgerPane {
        header: ada(),
        conversation: Conversation { conversation_id: Some("m_setup_owner".into()), turns: Vec::new() },
        items: Vec::new(), dir: source.join("mission-ledger"), worker: None,
        snapshot: ledger::Snapshot { tip: "m_setup_owner".into(), ..Default::default() },
        cold_tip: None, due: f64::INFINITY, loading: false,
        after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    // Mount the real Setup surface without the surrounding thread's independent
    // team-file reader (view_memo::team seeds a first Native copy).
    let mut rt = Runtime::new(
        s, |s, _| view(s, &Palette::new(true)).unwrap_or_else(col), (1100.0, 720.0),
        Env::new(true, 1.0),
    );
    settle(&mut rt);
    assert!(!native.join("teammates.json").exists(), "the fixture starts before any Native team migration");
    let (wake, landed) = std::sync::mpsc::channel();
    rt.state.setup_card_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    let request = |rt: &mut Runtime<State>| {
        rt.update(|s, _| crate::setup_card::open_from_composer(s));
        landed.recv_timeout(std::time::Duration::from_secs(5)).expect("Setup worker writes back");
        rt.update(|s, _| assert!(poll(s)));
        settle(rt);
    };
    request(&mut rt);
    let setup = rt.state.setup_card.as_ref().and_then(|c| c.setup.as_ref()).unwrap();
    assert_eq!(setup.last_turn.as_ref().and_then(|last| last.tools), Some(21), "the window caller reads the owned ledger's startup record");
    assert_eq!(setup.group.as_ref().map(|g| g.name.as_str()), Some("Release"));
    assert_eq!(setup.memory, MemorySetup { on: true, count: 1 });
    assert_eq!(setup.locust_md.as_ref().map(|md| md.lines), Some(1));
    assert!(seen(&rt).contains("21 tools, 0 skills"));

    fs::write(work.join("LOCUST.md"), "The reread sees this.\nA second line.\n").unwrap();
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.tip = "m_setup_other".into());
    request(&mut rt);
    let setup = rt.state.setup_card.as_ref().and_then(|c| c.setup.as_ref()).unwrap();
    assert!(setup.last_turn.is_none(), "another teammate’s turn never leaks into Setup");
    assert!(setup.group.is_none(), "another teammate’s group must not be read");
    assert_eq!(setup.locust_md.as_ref().map(|md| md.lines), Some(2), "each opening re-reads its workspace");
    assert!(!seen(&rt).contains("99 tools"));
    assert!(rt.state.conversations[ID].turns.is_empty());

    for (name, bytes) in [("teammates.json", &team), ("groups.json", &groups), ("memories.json", &memories),
        ("mission-ledger/m_setup_owner.jsonl", &own), ("mission-ledger/m_setup_other.jsonl", &other)] {
        assert_eq!(fs::read_to_string(source.join(name)).unwrap(), *bytes);
        assert!(!native.join(name).exists(), "opening Setup must not seed {name}");
    }
}

// TeammateSetup.tsx:25–32; shell.css:10661–10717,25092.
const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
fn setup_css_value<'a>(selector: &str, property: &str) -> &'a str {
    let start = format!("{selector} {{");
    CSS.split_once(&start).unwrap().1.split_once('}').unwrap().0
        .split(';').filter_map(|d| d.trim().split_once(':'))
        .find(|(name, _)| name.trim() == property).unwrap().1.trim()
}

fn draw_at(s: State, w: f32, h: f32, dark: bool) -> Runtime<State> {
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, crate::view, (w, h), Env::new(dark, 1.0), fonts);
    settle(&mut rt);
    rt
}

#[test]
fn setup_scrim_blurs_the_workroom_in_both_themes() {
    // Electron: TeammateSetup.tsx:25 mounts .lc-scrim; shell.css:10666 uses
    // backdrop-filter: blur(var(--lc-scrim-blur)), defined in tokens.css:777.
    let property = setup_css_value(".lc-scrim", "backdrop-filter");
    let token = property.strip_prefix("blur(var(").unwrap().strip_suffix("))").unwrap();
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let expected = tokens.lines().filter_map(|line| line.trim().split_once(':'))
        .find(|(name, _)| *name == token).unwrap().1.trim()
        .strip_suffix("px;").unwrap().parse::<f32>().unwrap();

    for dark in [true, false] {
        let rt = draw_at(state(Some(card())), 1100.0, 720.0, dark);
        let scrim = item(&rt, "dialog-scrim-setup").rect;
        let mut passes = rt.instances.iter().filter(|pass|
            pass.params[1] == rune::render::KIND_BACKDROP_BLUR && pass.rect == scrim);
        let blur = passes.next().expect("mounted Setup scrim must blur the workroom behind it");
        assert_eq!(blur.params[0] / blur.params[3], expected, "Setup uses Electron's scrim blur radius");
        assert!(passes.next().is_none(), "the Setup scrim should draw one backdrop blur");
    }
}

#[test]
fn setup_matches_electrons_content_height_and_centers_below_the_titlebar() {
    assert!(setup_css_value(".lc-scrim", "inset").starts_with("var(--lc-titlebar-height)"));
    let width = setup_css_value(".lc-setup", "width");
    let (wide, rest) = width.strip_prefix("min(").unwrap().split_once("px").unwrap();
    let wide = wide.parse::<f32>().unwrap();
    let edge = rest.split_once("100vw - ").unwrap().1.split_once("px").unwrap().0.parse::<f32>().unwrap();
    let titlebar = crate::look::controls::Look::new(true).t.px("titlebar-height");
    for (w, h, dark) in [(1100.0, 720.0, true), (560.0, 520.0, false)] {
        let rt = draw_at(state(Some(card())), w, h, dark);
        let scrim = item(&rt, "dialog-scrim-setup");
        assert_eq!(scrim.rect, [0.0, titlebar, w, h - titlebar]);
        let l = crate::look::controls::Look::new(dark);
        assert_eq!(scrim.fill, l.c("overlay-scrim"));
        let [x, y, width, height] = item(&rt, "setup-card").rect;
        assert_eq!(width, wide.min(w - edge));
        assert!((x + width / 2.0 - w / 2.0).abs() < 1.0);
        assert!((y + height / 2.0 - (h + titlebar) / 2.0).abs() < 1.0);
        let head = item(&rt, "setup-head").rect;
        let foot = item(&rt, "setup-foot").rect;
        assert!(head[1] >= titlebar && foot[1] + foot[3] < h);
        assert!(height < 220.0, "the short Reading body must not stretch to fill the window");
    }
}

#[test]
fn setup_only_scrolls_the_facts_when_the_window_is_short() {
    // TeammateSetup.tsx:27–58; shell.css:10705–10726,10784–10794,11262–11271.
    let mut c = card();
    c.setup = Some(setup());
    let mut rt = draw_at(state(Some(c)), 680.0, 420.0, true);
    let scrim = item(&rt, "dialog-scrim-setup").rect;
    let frame = item(&rt, "setup-card").rect;
    let head = item(&rt, "setup-head").rect;
    let foot = item(&rt, "setup-foot").rect;
    let limit = crate::look::controls::Look::new(true).t.px("space-8");
    assert!((frame[3] - (scrim[3] - limit)).abs() < 1.0);
    assert!(head[1] >= frame[1]);
    assert!(foot[1] > head[1] + head[3]);
    assert!(foot[1] + foot[3] <= frame[1] + frame[3]);
    assert!(item(&rt, "setup-body").rect[3] > foot[1] - head[1] - head[3]);
    let before = item(&rt, "setup-model").rect;
    let (x, y) = rt.find("setup-scroll").expect("body has a viewport");
    rt.wheel(x, y, -120.0);
    settle(&mut rt);
    assert!(item(&rt, "setup-model").rect[1] < before[1] - 10.0, "the real body scrolls");
    assert_eq!(item(&rt, "setup-head").rect, head, "scrolling the facts does not move the header");
    assert_eq!(item(&rt, "setup-foot").rect, foot, "scrolling the facts does not move the footer");
}

#[test]
fn setup_header_uses_electrons_close_character() {
    let rt = draw_at(state(Some(card())), 1100.0, 720.0, true);
    let component = include_str!("../../../desktop/src/renderer/src/components/TeammateSetup.tsx");
    let x = component.lines().find(|line| line.contains("lc-dialog__close")).unwrap()
        .split_once("onClick={onClose}>").unwrap().1.split_once("</button>").unwrap().0;
    assert_eq!(item(&rt, "setup-close-glyph").text.as_deref(), Some(x));
}

fn setup_paint_matches(rt: &Runtime<State>, key: &str, tint: Color) -> bool {
    rt.painted_fill(key).is_some_and(|paint|
        paint.premul(1.0).into_iter().zip(tint.premul(1.0)).all(|(a,b)| (a - b).abs() < 0.0005))
}

// TeammateSetup.tsx:30; shell.css:10753–10783; controls use the common keyboard ring from tokens.css:1007–1022.
#[test]
fn header_close_matches_rest_hover_held_and_keyboard() {
    for dark in [true, false] {
        let mut rt = draw_at(state(Some(card())), 1100.0, 720.0, dark);
        let l = crate::look::controls::Look::new(dark);
        for (selector, token) in [(".lc-dialog__close:hover", "hover-surface-strong"), (".lc-dialog__close:active", "lime-tint-strong")] {
            assert_eq!(setup_css_value(selector, "background"), format!("var(--lc-{token})"));
        }
        assert_eq!(item(&rt, "setup-close-glyph").text_color, Some(l.c("text-muted")));
        assert!(!setup_paint_matches(&rt, "setup-close", l.c("hover-surface-strong")));
        let (x, y) = rt.find("setup-close").unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert!(setup_paint_matches(&rt, "setup-close", l.c("hover-surface-strong")), "the close hover paints the CSS wash");
        rt.pointer_down(x, y);
        settle(&mut rt);
        assert!(setup_paint_matches(&rt, "setup-close", l.c("lime-tint-strong")), "holding replaces the hover wash");
        assert!(rt.state.setup_card.is_some(), "the down event does not close the modal");
        rt.pointer_move(2.0, 2.0);
        rt.pointer_up(2.0, 2.0);
        settle(&mut rt);
        let mut rt = draw_at(state(Some(card())), 1100.0, 720.0, dark);
        for _ in 0..4 {
            if item(&rt, "setup-close").focus_visible { break; }
            rt.key(rune::Key::Tab.into());
            settle(&mut rt);
        }
        assert!(item(&rt, "setup-close").focus_visible);
        assert!(!setup_paint_matches(&rt, "setup-close", l.c("hover-surface-strong")), "keyboard focus uses a ring, not the pointer wash");
        let [x, y, w, h] = item(&rt, "setup-close").rect;
        // tokens.css:1007–1015: a 2px ring with a 2px clear offset, outside the snapped target.
        let ring = [x.round() - 4.0, y.round() - 4.0, (x + w).round() - x.round() + 8.0, (y + h).round() - y.round() + 8.0];
        assert!(rt.instances.iter().any(|i| i.params[0] == 2.0 && i.fill == [0.0; 4]
            && i.rect.into_iter().zip(ring).all(|(a,b)| (a - b).abs() < 0.6)
            && i.border.into_iter().zip(l.c("focus-ring").premul(1.0)).all(|(a,b)| (a - b).abs() < 0.002)),
            "keyboard focus paints the CSS outline");
    }
}

// TeammateSetup.tsx:56–59; shell.css:11262–11288,11317–11337.
// No disabled state is rendered by this component; both actions are always available.
#[test]
fn setup_footer_uses_each_buttons_own_electron_ink_on_hover_and_hold() {
    for dark in [true, false] {
        let mut rt = draw_at(state(Some(card())), 1100.0, 720.0, dark);
        let l = crate::look::controls::Look::new(dark);
        assert_eq!(setup_css_value(".lc-ghostbutton:hover", "background"), "var(--lc-hover-surface-strong)");
        assert_eq!(setup_css_value(".lc-primarybutton:hover:not(:disabled)", "background"), "var(--lc-primary-bg-hover)");
        assert!(!setup_paint_matches(&rt, "setup-close-foot", l.c("hover-surface-strong")));
        assert!(setup_paint_matches(&rt, "setup-edit", l.c("primary-bg")));
        let (x, y) = rt.find("setup-close-foot").unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert!(setup_paint_matches(&rt, "setup-close-foot", l.c("hover-surface-strong")));
        rt.pointer_down(x, y);
        settle(&mut rt);
        assert!(setup_paint_matches(&rt, "setup-close-foot", l.c("hover-surface-strong")));
        assert_eq!(item(&rt, "setup-close-foot").scale, 1.0, "Electron’s ghost button does not shrink while held");
        let (x, y) = rt.find("setup-edit").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert!(setup_paint_matches(&rt, "setup-edit", l.c("primary-bg-hover")));
        rt.pointer_down(x, y);
        settle(&mut rt);
        assert!(setup_paint_matches(&rt, "setup-edit", l.c("primary-bg-hover")));
        let active_scale = setup_css_value(".lc-primarybutton:active:not(:disabled)", "transform")
            .strip_prefix("scale(").unwrap().strip_suffix(')').unwrap().parse::<f32>().unwrap();
        assert!((item(&rt, "setup-edit").scale - active_scale).abs() < 0.003, "the active primary action uses Electron's scale");
        assert!(rt.state.setup_card.is_some(), "neither pointer-down dispatches the action");
    }
}

// Optional visual proof; production app view on bg-window, like the Electron fixture.
#[test]
#[ignore = "optional Job 157 screenshot, run with LOCUST_JOB157_SETUP_PNG"]
fn draw_job157_setup_dialog() {
    let Ok(path) = std::env::var("LOCUST_JOB157_SETUP_PNG") else { return };
    let theme = std::env::var("LOCUST_JOB157_SETUP_THEME").unwrap_or("dark".into());
    let show = std::env::var("LOCUST_JOB157_SETUP_STATE").unwrap_or("rest".into());
    let size = match show.as_str() { "narrow" => (560.0, 520.0), "scroll" => (680.0, 420.0), _ => (1100.0, 720.0) };
    let mut c = card();
    if !matches!(show.as_str(), "reading" | "error" | "fallback") {
        c.setup = Some(setup());
    }
    if show == "error" { c.problem = Some(PROBLEM.to_owned()); }
    let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Teammate setup", size, State::default, |s, cx| {
            let p = Palette::new(cx.system_dark());
            // The window ground, not the sidebar or an artificial comparison colour.
            col().w_full().h_full().fill(p.bg).children(super::layer(s, &p))
        })
    };
    let tree = std::path::Path::new(&path).with_extension("json");
    let mut args = vec!["--snap", &path, "--tree", tree.to_str().unwrap(), "--at", "0.65", "--scale", "1", "--theme", &theme];
    let script = std::env::var("LOCUST_JOB157_SETUP_SCRIPT").ok();
    if let Some(script) = &script { args.extend(["--script", script]); }
    let app = rune::App::new(spec).init(move || {
        let mut s = state(Some(c));
        if show == "fallback" {
            s.teammates[0].runtime = None;
            s.teammates[0].model = None;
            crate::pick_composer_model(&mut s, ID, TurnPick {
                runtime: Some("claude".into()), model: "haiku".into(), effort: None, account: None
            });
        }
        s
    }).srgb_blend(true).tab_visits_controls(true)
        .font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.into_iter().map(str::to_owned).collect()));
}

// Electron useModal.ts:43–54,68–87; App.tsx:4948–4959. Restoring focus is part
// of dismissing /setup, and must restore the field that actually opened it.
#[test]
fn slash_setup_gives_the_keyboard_back_to_its_composer() {
    let mut rt = draw(state(None));
    queue_press(&mut rt, "composer");
    settle(&mut rt);
    let focused = |rt: &Runtime<State>| rt.elements().into_iter()
        .find(|e| !e.exiting && e.focused).map(|e| e.path);
    let opener = focused(&rt).filter(|p| p.contains("composer")).expect("composer has focus");
    rt.paste("/setup");
    rt.frame(0.016);
    rt.key(rune::Key::Enter.into());
    settle(&mut rt);
    assert!(rt.state.setup_card.is_some(), "/setup opens for the composer’s teammate");
    assert!(focused(&rt).is_some_and(|p| p.contains("setup-card")), "focus moves into Setup");
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(rt.state.setup_card.is_none());
    assert_eq!(focused(&rt).as_deref(), Some(opener.as_str()));
}

// case: TeammateSetup.tsx:32–44; shell.css:10785–10794,11248–11254,18077–18085.
// An overflow-only scroll lane changes the measure available to the actual pretty-wrapped note.
#[test]
fn job171_setup_notes_reflow_only_inside_the_overflowing_dialog_body() {
    let decl = |selector, property| {
        let start = format!("\n{selector} {{");
        CSS.split_once(&start).unwrap().1.split_once('}').unwrap().0
            .split(';').filter_map(|d| d.trim().split_once(':'))
            .find(|(name, _)| name.trim() == property).unwrap().1.trim()
    };
    let px = |selector, property| {
        decl(selector, property).strip_suffix("px").unwrap().parse::<f32>().unwrap()
    };
    assert_eq!(decl(".lc-dialog__body", "overflow-y"), "auto");
    assert_eq!(decl(".lc-dialog__note", "text-wrap"), "pretty");
    let pad = px(".lc-dialog__body", "padding");
    let gutter = px("::-webkit-scrollbar", "width");
    for (h, overflowing, dark) in [(800.0, true, true), (1250.0, false, false)] {
        let mut c = card();
        c.setup = Some(setup());
        let mut s = state(Some(c));
        s.teammates[0].name = "W".repeat(40); // a legal 40-unit name that makes the first real note wrap
        let rt = draw_at(s, 1219.0, h, dark);
        let viewport = item(&rt, "setup-scroll").rect;
        let body = item(&rt, "setup-body").rect;
        let note = item(&rt, "setup-note-0").rect;
        assert_eq!(body[3] + 2.0 * pad > viewport[3] + 0.1, overflowing);
        assert!((note[0] - viewport[0] - pad).abs() < 0.1, "the scroll lane belongs on the right");
        let expected = viewport[2] - 2.0 * pad - if overflowing { gutter } else { 0.0 };
        assert!((note[2] - expected).abs() < 0.1, "mounted wrapping measure {}, expected {expected}", note[2]);
        let line = crate::look::controls::Look::new(dark).t.px("text-description")
            * decl(".lc-dialog__note", "line-height").parse::<f32>().unwrap();
        assert!((note[3] - 2.0 * line).abs() < 0.1, "two authored lines");
    }
}
