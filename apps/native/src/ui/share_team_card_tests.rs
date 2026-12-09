use super::*;
use std::sync::mpsc;
use std::time::Duration;

fn window() -> rune::Runtime<State> {
    let mut s = State::default();
    s.people_panel.team = json!({"teammates": [{
        "teammateId": "tm_secret_owner", "name": "Wren", "role": "Custom", "roleTitle": "Shows receipts",
        "hue": "lime", "avatar": {"headwear": 0, "accessory": 0, "mouth": 0,
            "bot": {"shape":"triangle", "face":"eyes"}},
        "route": {"runtime":"codex", "model":"gpt-5", "mode":"ask", "account":"private account"},
        "folder": "private folder", "monthlyLimitUsd": 30, "instructions": "Read first.", "starters": ["Start here."],
        "keys": {"SAMPLE":"private key"}
    }, {
        "teammateId":"tm_other", "name":"Newt", "role":"Docs & QA", "hue":"blue",
        "route":{"runtime":"opencode", "model":"own-abc123/private-model", "mode":"ask"}
    }]});
    open_share_card(&mut s);
    let mut rt = rune::Runtime::new(s, |s, _| if s.people_panel.share_card_open {
        share_card_dialog(s, &Palette::new(true))
    } else { el() }, (1000.0, 800.0), rune::Env::new(true, 1.0));
    frame(&mut rt);
    rt
}
fn frame(rt: &mut rune::Runtime<State>) {
    for _ in 0..4 { rt.frame(0.0); }
}
fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frame(rt);
}
fn words(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().iter().filter_map(|e| e.text.clone()).collect()
}

// case: TeamCard.tsx:25–48 and shared/ipc.ts:4364–4367 — heading, count, face, name, custom role
// and marked model in order, with no model of your own.
#[test]
fn the_team_picture_names_its_public_teammates_roles_and_models_in_order() {
    let rt = window();
    let said = words(&rt);
    let exact = ["LOCUST", "2 teammates", "Wren", "Shows receipts", "GPT-5", "Newt", "Docs & QA",
        "To add this team, open this image in Locust with Add team from image."];
    let mut at = 0;
    for word in exact {
        at += said[at..].iter().position(|w| w == word).unwrap_or_else(|| panic!("missing {word} from {said:?}")) + 1;
    }
    assert!(crate::look::faces::drawn_still_body("tm_share_0").is_some(), "the member has a real lit bot body");
    let (rect, _) = rt.presented("bot-static-tm_share_0-44").expect("Wren's bot is in the picture");
    assert_eq!([rect[2], rect[3]], [44.0, 44.0]);
    assert!(rt.find("team-share-model-tm_share_0").is_some());
    assert!(rt.find("team-share-model-tm_share_1").is_none());
    assert!(!said.join(" ").contains("private-model"));
}

// case: TeamCard.tsx:84–86,92–106 — the exact inclusion and exclusion claim, then Close and Save image;
// the header Close is an accessible glyph and does not save.
#[test]
fn the_share_claim_and_close_explain_what_the_image_leaves_behind() {
    let mut rt = window();
    assert!(words(&rt).iter().any(|w| w == "The image carries each teammate’s name, role, look and model, the instructions they work by and the first messages they offer, and their routines in this folder, so anyone with Locust can add the team from it with Add team from image. Routines arrive paused, and a path on this computer becomes something they fill in. Nothing else goes with it: no conversations, memories, folders, limits, schedules or keys, and not a model of your own."));
    let ax = rt.accessibility_tree();
    let close = ax.nodes.iter().find(|(_, n)| n.author_id() == Some("team-card-close")).unwrap();
    assert_eq!(close.1.label(), Some("Close"));
    let said = words(&rt);
    assert_eq!(said.iter().filter(|word| word.as_str() == "Close").count(), 1, "the header is a glyph, only the footer says Close");
    assert!(said.iter().position(|word| word == "Close").unwrap() < said.iter().position(|word| word == "Save image").unwrap());
    press(&mut rt, "team-card-close");
    assert!(!rt.state.people_panel.share_card_open);
    assert!(rt.file_dialog().is_none());
}

// case: TeamCard.tsx:63–77,98–105; main/index.ts:5165–5173; a-team-travels-as-a-picture.test.ts:64–73.
// Keep the public frame frozen, disable the save while the real dispatch is pending, and write its
// public payload once at the chosen path. Only the offscreen GPU painter is replaced by a test PNG.
#[test]
fn an_in_flight_team_save_writes_the_frozen_public_picture_once_and_stays_open() {
    let mut rt = window();
    let output = std::env::temp_dir().join(format!("locust-export-team-{}.png", locust_core::invariants::unique_nanos()));
    struct Output(std::path::PathBuf);
    impl Drop for Output { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }
    let output = Output(output);
    let ui = std::thread::current().id();
    let (began, started) = mpsc::channel();
    let (release, finish) = mpsc::channel();
    let finish = std::sync::Mutex::new(finish);
    rt.state.people_panel.share_card_draw = Some(std::sync::Arc::new(move |picture, p| {
        began.send((std::thread::current().id(), picture.payload.clone())).unwrap();
        finish.lock().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
        std::fs::write(p, locust_core::png_text::render_team_card_png(picture.payload["teammates"].as_array().unwrap()))
    }));
    let (wake, settle) = mpsc::channel();
    rt.state.people_panel.share_card_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    // Commit the fake painter before capturing the real press. Private roster changes are irrelevant.
    rt.update(|s, _| s.people_panel.team["teammates"][0]["name"] = json!("Changed after preview"));
    press(&mut rt, "team-card-save");
    let (kind, options) = rt.file_dialog().expect("the real Save image press opens the OS chooser");
    assert_eq!(kind, rune::FileDialogKind::Save);
    assert_eq!(options.title, "Save your team as an image");
    assert_eq!(options.file_name.as_deref(), Some("Locust team.png"));
    assert_eq!(options.filters, [("PNG image".into(), vec!["png".into()])]);
    assert_eq!(options.directory, rune::dirs::AppDirs::new("com.locust.app").and_then(|d| d.downloads().map(std::path::Path::to_owned)));
    assert!(!output.0.exists());
    rt.resolve_file_dialog(Some(output.0.clone())).unwrap();
    frame(&mut rt);
    let (worker, drawn) = started.recv_timeout(Duration::from_secs(10)).expect("the export worker painted");
    assert_ne!(worker, ui, "render and write occur off the window thread");
    frame(&mut rt);
    let ax = rt.accessibility_tree();
    let save = ax.nodes.iter().find(|(_, n)| n.author_id() == Some("team-card-save")).unwrap();
    assert!(save.1.is_disabled());
    press(&mut rt, "team-card-save");
    assert!(rt.file_dialog().is_none(), "pending save cannot queue another chooser");
    assert!(!output.0.exists());
    release.send(()).unwrap();
    settle.recv_timeout(Duration::from_secs(10)).expect("write completion woke the window");
    rt.update(|s, _| { assert!(poll_share_card(s)); });
    frame(&mut rt);
    assert!(rt.state.people_panel.share_card_open);
    let path = output.0.canonicalize().unwrap();
    let receipt = format!("Saved to {}. Anyone with Locust can add this team from it.", path.display());
    assert!(words(&rt).contains(&receipt));
    let png = std::fs::read(path).unwrap();
    let card = locust_core::png_text::read_text_chunk(&png, locust_core::team_card::TEAM_CARD_KEYWORD).unwrap();
    let carried: Value = serde_json::from_str(&card).unwrap();
    assert_eq!(carried, drawn, "the same public card is painted and embedded");
    assert_eq!(carried["teammates"][0]["name"], "Wren");
    assert_eq!(carried["teammates"][0]["instructions"], "Read first.");
    assert_eq!(carried["teammates"][0]["starters"], json!(["Start here."]));
    assert!(carried["teammates"][1].get("route").is_none());
    for excluded in ["tm_secret_owner", "private", "monthlyLimitUsd", "folder", "keys"] {
        assert!(!card.contains(excluded), "public PNG must not expose {excluded}");
    }
    assert!(started.try_recv().is_err());
}

// case: TeamCard.tsx:63–77,104–106 — the disabled Save image exposes no activation while the save promise is pending.
#[test]
fn a_pending_team_save_refuses_a_stale_accessibility_click_without_dispatching() {
    let mut rt = window();
    let (began, started) = mpsc::channel();
    let (release, finish) = mpsc::channel();
    let finish = std::sync::Mutex::new(finish);
    rt.state.people_panel.share_card_draw = Some(std::sync::Arc::new(move |_, _| {
        began.send(()).unwrap();
        finish.lock().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
        Err(std::io::Error::other("test refusal"))
    }));
    let (wake, settled) = mpsc::channel();
    rt.state.people_panel.share_card_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    let press_from_accessibility = |rt: &mut rune::Runtime<State>| {
        rt.accessibility_action("team-card-save", rune::accesskit::Action::Click, None)
    };

    assert!(press_from_accessibility(&mut rt), "Save image accepts activation when enabled");
    frame(&mut rt);
    let output = std::env::temp_dir().join(format!("locust-ax-team-{}.png", locust_core::invariants::unique_nanos()));
    rt.resolve_file_dialog(Some(output.clone())).unwrap();
    frame(&mut rt);
    started.recv_timeout(Duration::from_secs(10)).expect("the save worker started and remains paused");
    assert!(rt.state.people_panel.share_card_busy);
    let ax = rt.accessibility_tree();
    let (_, save) = ax.nodes.iter().find(|(_, n)| n.author_id() == Some("team-card-save")).unwrap();
    assert!(save.is_disabled());
    assert!(rt.file_dialog().is_none(), "the first chooser closed before the second request");

    // A client which saw the old enabled tree can still send Click. Reject it at dispatch,
    // not merely in start_share_save's second guard after queuing the press.
    let accepted = press_from_accessibility(&mut rt);
    frame(&mut rt);
    let reopened = rt.file_dialog().is_some();
    release.send(()).unwrap();
    settled.recv_timeout(Duration::from_secs(10)).expect("the single worker finished");
    rt.update(|s, _| { assert!(poll_share_card(s)); });
    frame(&mut rt);
    assert!(!accepted, "disabled Save image must not enqueue an accessibility Click");
    assert!(!reopened, "a pending save cannot open another chooser");
    assert!(started.try_recv().is_err(), "only the first activation reached the painter");
    assert!(!output.exists(), "the refused save wrote nothing");
}

// case: TeamCard.tsx:71–77,98–105 and main/index.ts:5171–5176 — cancelling is quiet; a failed
// save leaves the dialog open, announces the exact sentence and re-enables Save.
#[test]
fn a_cancelled_team_save_is_quiet_and_a_refused_save_restores_the_button() {
    let mut rt = window();
    press(&mut rt, "team-card-save");
    rt.resolve_file_dialog(None).unwrap();
    frame(&mut rt);
    assert!(rt.state.people_panel.share_card_open);
    assert!(!rt.state.people_panel.share_card_busy);
    assert!(rt.state.people_panel.share_card_said.is_none());
    rt.state.people_panel.share_card_draw = Some(std::sync::Arc::new(|_, _| Err(std::io::Error::other("test refusal"))));
    let (wake, settle) = mpsc::channel();
    rt.state.people_panel.share_card_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    press(&mut rt, "team-card-save");
    let target = std::env::temp_dir().join(format!("locust-refused-team-{}.png", locust_core::invariants::unique_nanos()));
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    frame(&mut rt);
    settle.recv_timeout(Duration::from_secs(10)).expect("failure woke the window");
    rt.update(|s, _| { assert!(poll_share_card(s)); });
    frame(&mut rt);
    assert!(rt.state.people_panel.share_card_open);
    assert!(!target.exists());
    assert!(words(&rt).contains(&"The team card could not be saved. Nothing was written.".to_owned()));
    let ax = rt.accessibility_tree();
    assert!(!ax.nodes.iter().find(|(_, n)| n.author_id() == Some("team-card-save")).unwrap().1.is_disabled());
}

// case: TeamCard.tsx:53–77 — pending and receipt belong to the dialog instance, not a reopened share card.
#[test]
fn a_reopened_team_card_can_save_and_ignores_the_closed_cards_completion() {
    let mut rt = window();
    let (began, started) = mpsc::channel();
    let (release, finish) = mpsc::channel();
    let finish = std::sync::Mutex::new(finish);
    rt.state.people_panel.share_card_draw = Some(std::sync::Arc::new(move |_, _| {
        began.send(()).unwrap();
        finish.lock().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
        Err(std::io::Error::other("old export refused"))
    }));
    let (wake, settle) = mpsc::channel();
    rt.state.people_panel.share_card_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    press(&mut rt, "team-card-save");
    let first = std::env::temp_dir().join(format!("locust-old-team-{}.png", locust_core::invariants::unique_nanos()));
    rt.resolve_file_dialog(Some(first.clone())).unwrap();
    frame(&mut rt);
    started.recv_timeout(Duration::from_secs(10)).unwrap();
    press(&mut rt, "team-card-close");
    assert!(!rt.state.people_panel.share_card_open);
    rt.update(|s, _| open_share_card(s));
    frame(&mut rt);
    assert!(!rt.state.people_panel.share_card_busy, "the reopened dialog is ready while the old export finishes");
    press(&mut rt, "team-card-save");
    assert!(rt.state.people_panel.share_card_busy && rt.file_dialog().is_some());
    release.send(()).unwrap();
    settle.recv_timeout(Duration::from_secs(10)).unwrap();
    rt.update(|s, _| { let _ = poll_share_card(s); });
    frame(&mut rt);
    assert!(!first.exists());
    assert!(rt.state.people_panel.share_card_busy, "old receipt cannot clear the new chooser's pending state");
    assert!(rt.state.people_panel.share_card_said.is_none(), "it cannot speak in the new dialog either");
    rt.resolve_file_dialog(None).unwrap();
    frame(&mut rt);
    assert!(!rt.state.people_panel.share_card_busy);
}
