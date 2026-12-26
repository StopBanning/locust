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
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = rune::Runtime::with_text(s, |s, _| if s.people_panel.share_card_open {
        share_card_dialog(s, &Palette::new(true))
    } else { el() }, (1000.0, 800.0), rune::Env::new(true, 1.0), fonts);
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

// case: apps/desktop/src/renderer/src/components/TeamCard.tsx:22–49,63–70;
// apps/desktop/src/renderer/src/shell.css:22284–22361; apps/desktop/src/main/index.ts:5213–5222.
// Electron photographs the artwork, not the roster JSON or the dialog around it.
#[test]
fn save_image_exports_the_team_cards_real_art_at_electrons_size_and_order() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let css_px = |selector: &str, name: &str| -> f32 {
        let (_, rule) = CSS.split_once(&format!("{selector} {{")).unwrap();
        let (_, value) = rule.split_once(&format!("{name}: ")).unwrap();
        value.split_once("px;").unwrap().0.parse().unwrap()
    };
    let width = css_px(".lc-teamcard", "width");
    let radius = css_px(".lc-teamcard", "border-radius");
    let spacing = css_px(".lc-teamcard__text", "gap");
    let mut rt = window();
    rt.update(|s, _| {
        s.people_panel.team["teammates"][1]["avatar"] = json!({
            "headwear": 0, "accessory": 0, "mouth": 0,
            "bot": {"shape": "square", "face": "eyes", "screen": false}
        });
        open_share_card(s);
    });
    frame(&mut rt);
    let picture = share_card_picture(&rt.state, &rt.state.people_panel.share_card_payload, true);
    let (art, height) = share_card_frame(&picture);
    let elements = art.elements();
    let find = |word: &str| elements.iter().find(|e| e.text.as_deref() == Some(word))
        .unwrap_or_else(|| panic!("missing {word:?} from exported artwork"));
    let card = elements.iter().find(|e| e.key.as_deref() == Some("team-share-preview")).unwrap();
    let look = crate::look::controls::Look::new(true);
    assert_eq!(card.rect[2], width);
    assert_eq!(card.radius, radius);
    assert_eq!(card.fill, look.c("bg-raised"));
    assert_eq!(card.border, look.c("border-card"));
    let count = find("2 teammates");
    let brand = find("LOCUST");
    assert!(brand.rect[0] < count.rect[0]);
    let leading = look.t.raw("leading-prose").parse::<f32>().unwrap();
    // One two-column row: Wren has a model line and is taller than either face.
    // shell.css:22284–22293,22326–22361: border-box, two section gaps, its
    // three line boxes and two text gaps, then the footer border/padding/line.
    let border = CSS.split_once(".lc-teamcard {").unwrap().1
        .split_once("border: ").unwrap().1.split_once("px solid").unwrap().0.parse::<f32>().unwrap();
    let expected_height = (
        2.0 * (look.t.px("space-7") + border + look.t.px("space-6"))
        + look.t.px("title-size") * leading
        + (look.t.px("text-control") + look.t.px("text-description") + look.t.px("text-mono-caption")) * leading
        + 2.0 * spacing
        + border + look.t.px("space-5") + look.t.px("text-mono-caption") * leading
    ).round();
    assert!((brand.rect[3] - look.t.px("title-size") * leading).abs() < 1.0);
    assert!((count.rect[3] - look.t.px("text-mono-caption") * leading).abs() < 1.0);
    let left = ["Wren", "Shows receipts", "GPT-5"];
    let right = ["Newt", "Docs & QA"];
    for words in [&left[..2], &right[..]] {
        let name = find(words[0]);
        let role = find(words[1]);
        assert_eq!(name.rect[0], role.rect[0]);
        assert!((role.rect[1] - (name.rect[1] + name.rect[3]) - spacing).abs() < 1.0);
        assert_eq!(name.text_color, Some(look.c("text-primary")));
        assert_eq!(role.text_color, Some(look.c("text-secondary")));
        assert!((name.rect[3] - look.t.px("text-control") * leading).abs() < 1.0);
        assert!((role.rect[3] - look.t.px("text-description") * leading).abs() < 1.0);
    }
    assert!(find(left[0]).rect[0] < find(right[0]).rect[0]);
    assert!(find(left[2]).rect[1] > find(left[1]).rect[1]);
    let foot = find("To add this team, open this image in Locust with Add team from image.");
    assert!(foot.rect[1] > find(left[2]).rect[1]);
    assert!((foot.rect[3] - look.t.px("text-mono-caption") * leading).abs() < 1.0);
    let row_x = [find(left[0]).rect[0], find(right[0]).rect[0]];
    let column_stride = (width + look.t.px("space-7")) / 2.0 - (look.t.px("space-7") + card.border_width);
    assert!(((row_x[1] - row_x[0]) - column_stride).abs() < 1.0);
    let faces = ["bot-static-tm_share_0-44", "bot-static-tm_share_1-44"];
    assert!(art.find(faces[0]).is_some() && art.find(faces[1]).is_some());
    assert!(elements.iter().all(|node| node.text.as_deref() != Some("Save image")));

    if let Err(reason) = rune::render::Gpu::try_new(rune::render::Gpu::instance(), None) {
        // The actual exporter layout is still checked above on hosts without a graphics device.
        eprintln!("Team card PNG pixels not checked (no Rune capture device): {reason}");
        return;
    }
    let output = std::env::temp_dir().join(format!("locust-team-card-pixels-{}.png", locust_core::invariants::unique_nanos()));
    struct Output(std::path::PathBuf);
    impl Drop for Output {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let output = Output(output);
    let (wake, settled) = mpsc::channel();
    rt.state.people_panel.share_card_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    press(&mut rt, "team-card-save");
    rt.resolve_file_dialog(Some(output.0.clone())).expect("the window Save image opens a picker");
    frame(&mut rt);
    settled.recv_timeout(Duration::from_secs(20)).expect("the real artwork was exported");
    rt.update(|s, _| { assert!(poll_share_card(s)); });
    let image = image::open(&output.0).expect("the real saved picture is a PNG").to_rgba8();
    assert_eq!(height, expected_height, "the fixture occupies Electron’s complete card height");
    assert_eq!(image.dimensions(), (width as u32, expected_height as u32));
    // Sample the gap between the slots for the surface colour. The exact words
    // were identified in the real paint layout above. Each of their rectangles
    // must also contain visible ink in the actual exported (decoded) PNG.
    let bg = image.get_pixel(image.width() / 2, image.height() / 2);
    let edge = image.get_pixel(image.width() / 2, 0);
    let border = look.c("border-card");
    // Chromium composites the token's translucent edge over the raised fill
    // in sRGB. A linear-light render makes this single pixel much brighter.
    for (channel, ink) in [border.r, border.g, border.b].into_iter().enumerate() {
        let target = (bg[channel] as f32 * (1.0 - border.a)
            + 255.0 * rune::color::srgb_encode(ink) * border.a).round() as u8;
        assert!(edge[channel].abs_diff(target) <= 2, "the {channel} border channel is {}, Electron is {target}", edge[channel]);
    }
    for word in left.into_iter().chain(right) {
        let [x, y, w, h] = find(word).rect;
        let ink = (y.ceil() as u32..((y+h).floor() as u32).min(image.height()))
            .flat_map(|row| (x.ceil() as u32..((x+w).floor() as u32).min(image.width()))
                .map(move |col| (col, row)))
            .filter(|&(col, row)| image.get_pixel(col, row).0[..3].iter().zip(&bg.0[..3])
                .any(|(a, b)| a.abs_diff(*b) > 30))
            .count();
        assert!(ink > 5, "{word:?} must have visible glyph pixels in its own exported slot");
    }
    for key in faces {
        let [x, y, w, h] = elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect;
        let body = (y.ceil() as u32..((y+h).floor() as u32).min(image.height()))
            .flat_map(|row| (x.ceil() as u32..((x+w).floor() as u32).min(image.width()))
                .map(move |col| (col, row)))
            .filter(|&(col, row)| {
                let rgba = image.get_pixel(col, row);
                let rgb = &rgba.0[..3];
                rgb.iter().max().unwrap().abs_diff(*rgb.iter().min().unwrap()) > 35
            }).count();
        assert!(body > 15, "{key} must show the painted bot body, not only its eyes");
    }
    if let Some(path) = std::env::var_os("LOCUST_TEAM_CARD_TEST_PICTURE") {
        std::fs::copy(&output.0, path).unwrap();
    }
}

#[test]
fn the_shared_team_preview_and_export_draw_the_teammates_worn_pet() {
    const TEAM_CARD: &str = include_str!("../../../desktop/src/renderer/src/components/TeamCard.tsx");
    let face = TEAM_CARD.lines().find(|line| line.contains("<TeammateBot") && line.contains("avatar={teammate.avatar}")).unwrap();
    let size: f32 = face.split_once("size={").unwrap().1.split_once('}').unwrap().0.parse().unwrap();
    let mut rt = window();
    rt.update(|s, _| {
        s.people_panel.share_card_payload["teammates"][0]["avatar"]["pet"] =
            json!({"id": "hoodie-cat", "source": "bundled"});
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let image = cache.rgba(2, 2, vec![255; 16]);
        s.pet_faces.sheets.borrow_mut().insert("bundled/hoodie-cat".into(), crate::pet_faces::Sheet::Ready {
            cells: [((0, 0), image)].into(),
            rows: 11,
            tweens: 1,
            puppet: None,
        });
    });
    frame(&mut rt);

    let key = "pet-team-share-face-tm_share_0";
    let (preview, _) = rt.presented(key).expect("the picture preview draws the pet");
    assert_eq!([preview[2], preview[3]], [size, size]);
    let mut picture = share_card_picture(&rt.state, &rt.state.people_panel.share_card_payload, true);
    picture.pet_sheets = rt.state.pet_faces.snapshot(picture.looks.values().filter_map(|look| look.pet.as_ref()));
    let (art, _) = share_card_frame(&picture);
    let (export, _) = art.presented(key).expect("the exported picture draws the same pet");
    assert_eq!([export[2], export[3]], [size, size]);
}

/// The saved picture is drawn on a worker, where the window's pets are not: Save image hands them over with the rest.
#[test]
fn save_image_takes_the_pets_the_window_has_drawn() {
    let mut rt = window();
    rt.update(|s, _| {
        s.people_panel.share_card_payload["teammates"][0]["avatar"]["pet"] = json!({"id": "hoodie-cat", "source": "bundled"});
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let image = cache.rgba(2, 2, vec![255; 16]);
        s.pet_faces.sheets.borrow_mut().insert("bundled/hoodie-cat".into(), crate::pet_faces::Sheet::Ready {
            cells: [((0, 0), image)].into(), rows: 11, tweens: 1, puppet: None,
        });
    });
    frame(&mut rt);
    let (began, started) = mpsc::channel();
    rt.state.people_panel.share_card_draw = Some(std::sync::Arc::new(move |picture, _| {
        began.send(picture.clone()).unwrap();
        Err(std::io::Error::other("only the picture is wanted here"))
    }));
    press(&mut rt, "team-card-save");
    rt.resolve_file_dialog(Some(std::env::temp_dir().join(format!("locust-pets-{}.png", locust_core::invariants::unique_nanos())))).unwrap();
    frame(&mut rt);
    let picture = started.recv_timeout(Duration::from_secs(10)).expect("the export worker was given the picture");
    assert!(share_card_frame(&picture).0.presented("pet-team-share-face-tm_share_0").is_some(), "the saved picture draws the pet");
}

#[test]
fn the_team_header_actions_use_electrons_ghost_hover_fill_and_tooltips() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let hover = css.split_once(".lc-ghostbutton:hover {").unwrap().1.split_once('}').unwrap().0;
    let fill = hover.split_once("background: var(--lc-").unwrap().1.split_once(");").unwrap().0;
    let look = crate::look::controls::Look::new(true);
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Team);
    s.people_panel.team = json!({"teammates": [{"teammateId":"fixture","name":"Wren","role":"Custom"}]});
    let mut rt = rune::Runtime::new(s, |s, _| view(s, &Palette::new(true)),
        (852.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    for (key, title) in [
        ("team-import-image", "Add the teammates on a Locust team card"),
        ("team-share", "Save your team as an image anyone with Locust can add"),
    ] {
        let (x, y) = rt.find(key).unwrap();
        let rest = rt.painted_fill(key).unwrap().premul(1.0);
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(0.05);
        let mid = rt.painted_fill(key).unwrap().premul(1.0);
        let end = look.c(fill).premul(1.0);
        assert_ne!(mid, rest);
        assert_ne!(mid, end);
        for _ in 0..12 { rt.frame(0.05); }
        let painted = rt.painted_fill(key).unwrap().premul(1.0);
        assert!(painted.into_iter().zip(end).all(|(a,b)| (a-b).abs() < 0.002));
        rt.frame(1.0);
        assert_eq!(rt.help_tooltip().map(|(text, _)| text), Some(title));
        rt.pointer_leave();
        for _ in 0..8 { rt.frame(0.05); }
    }
}

#[test]
fn share_status_uses_the_description_line_height_and_secondary_ink() {
    let mut rt = window();
    rt.update(|s, _| s.people_panel.share_card_said = Some("Saved.".into()));
    frame(&mut rt);
    let nodes = rt.elements();
    let claim = nodes.iter().find(|node| node.key.as_deref() == Some("team-card-claim")).unwrap();
    let status = nodes.iter().find(|node| node.key.as_deref() == Some("team-card-said")).unwrap();
    let look = crate::look::controls::Look::of(&Palette::new(true));
    // shell.css:22273–22282 and tokens.css:545, plus the shell's inherited leading.
    let line_height = 13.0 * 1.55;
    assert!((status.rect[3] - line_height).abs() < 0.5, "{:?}", status.rect);
    assert!((claim.rect[3] / line_height - (claim.rect[3] / line_height).round()).abs() < 0.05);
    assert_eq!(claim.text_color, Some(look.c("text-muted")));
    assert_eq!(status.text_color, Some(look.c("text-secondary")));
}


// TeamCard.tsx:92–98 / shell.css:22273–22282. The final (orphan) line is
// measured from real painted glyphs, against the independent greedy and
// pretty references at the actual current paragraph width. No source flag.
fn shared_paragraph_last_ink(rt: &rune::Runtime<State>, rect: [f32; 4]) -> f32 {
    let [x,y,w,h]=rect;
    let bottom=y+h;
    let line=type_::BODY.line_px();
    let bounds=rt.instances.iter().filter(|i| {
        let [left,top,wide,high]=i.rect;
        i.params[1]==rune::render::KIND_GLYPH && i.fill[3]>0.0
            && left>=x-2.0 && left+wide<=x+w+2.0
            && top+high/2.0>=bottom-line && top+high/2.0<bottom
    }).fold((f32::INFINITY,f32::NEG_INFINITY),|(lo,hi),i|
        (lo.min(i.rect[0]),hi.max(i.rect[0]+i.rect[2])));
    assert!(bounds.0.is_finite() && bounds.1.is_finite(),"no ink in last line {rect:?}");
    bounds.1-bounds.0
}

#[inline(never)]
fn share_pretty_window() -> Box<rune::Runtime<State>> {
    let mut s=State::default();
    s.people_panel.team=json!({"teammates":[
        {"teammateId":"tm_share_fixture_a","name":"Wren","role":"Custom","roleTitle":"Shows receipts","hue":"lime"},
        {"teammateId":"tm_share_fixture_b","name":"Newt","role":"Docs & QA","hue":"blue"}
    ]});
    open_share_card(&mut s);
    let fonts=rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    let mut rt=Box::new(rune::Runtime::with_text(s,|s,_|share_card_dialog(s,&Palette::new(true)),
        (1000.0,800.0),rune::Env::new(true,1.0),fonts));
    frame(&mut rt);
    rt
}

#[inline(never)]
fn share_pretty_reference(
    rt:&rune::Runtime<State>,key:&str,types:&mut rune::text::TextSystem,
) -> Option<(f32,f32,[f32;4])> {
    let found=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
    let value=found.text.as_deref().unwrap();
    let width=found.rect[2];
    let options=rune::text::RichLayoutOptions::new();
    let greedy=types.layout_rich_with(value,&[],type_::BODY,1.0,Some(width),options);
    let pretty=types.layout_rich_with(value,&[],type_::BODY,1.0,Some(width),options.pretty_lines());
    let g=greedy.lines().last().map(|l|l.metrics().advance-l.metrics().hanging_advance).unwrap_or_default();
    let p=pretty.lines().last().map(|l|l.metrics().advance-l.metrics().hanging_advance).unwrap_or_default();
    (p>g+13.0).then_some((g,p,found.rect))
}

#[test]
fn job235_share_claim_uses_pretty_breaks_at_a_constrained_dialog_width() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let mut rt=share_pretty_window();
    let mut reference=rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    // The dialog itself has max640; the same mounted frame can be narrower
    // in a constrained test viewport. The words and art are the real dialog.
    for width in (420..=720).rev().step_by(4) {
        rt.set_viewport((width as f32,1000.0),1.0);
        for _ in 0..4 {rt.frame(0.05);}
        if let Some((greedy,pretty,rect))=share_pretty_reference(&rt,"team-card-claim",&mut reference) {
            let drawn=shared_paragraph_last_ink(&rt,rect);
            assert!((drawn-pretty).abs()<(drawn-greedy).abs(),"claim at {width}: ink {drawn}, pretty {pretty}, plain {greedy}");
            eprintln!("share claim {width}: measured {:?}, last line ink {drawn}, pretty {pretty}, plain {greedy}",rect);
            return;
        }
    }
    panic!("no width at which the claim's orphan can move");
}

#[test]
fn job235_share_status_uses_pretty_breaks_at_the_normal_dialog_width() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let mut rt=share_pretty_window();
    rt.set_viewport((1120.0,1000.0),1.0);
    let mut reference=rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    for words in 1..=48 {
        let message=format!("The team image was saved. {} The copy is ready to share.", "Review the saved image. ".repeat(words));
        rt.update(|s,_|s.people_panel.share_card_said=Some(message));
        for _ in 0..4 {rt.frame(0.05);}
        if let Some((greedy,pretty,rect))=share_pretty_reference(&rt,"team-card-said",&mut reference) {
            let drawn=shared_paragraph_last_ink(&rt,rect);
            assert!((drawn-pretty).abs()<(drawn-greedy).abs(),"status: ink {drawn}, pretty {pretty}, plain {greedy}");
            eprintln!("share status measured {:?}, last line ink {drawn}, pretty {pretty}, plain {greedy}",rect);
            return;
        }
    }
    panic!("no ordinary status whose orphan can move");
}
