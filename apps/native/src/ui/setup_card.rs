//! A TEAMMATE'S SETUP (`TeammateSetup.tsx`, `App.tsx` `openSetup`).
//!
//! `/setup` in its conversation reads what shapes its turns
//! fresh from disk, in the order a turn is given them. It changes nothing; Edit teammate is
//! one press away.

use super::*;
use locust_core::teammate_setup::{
    TeammateSetup, read_teammate_setup_in_conversation, setup_sections,
};

#[derive(Clone, Debug)]
pub(super) struct SetupCard {
    opening: std::sync::Arc<()>,
    pub(super) teammate_id: String,
    pub(super) setup: Option<TeammateSetup>,
    pub(super) problem: Option<String>,
}

/// Tests never read the person's real home folder (its skill folders): they get an empty one of their own.
#[cfg(test)]
fn home_dir() -> std::path::PathBuf {
    let home = std::env::temp_dir().join(format!("locust-test-home-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    home
}

#[cfg(not(test))]
fn home_dir() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

fn project_dir(s: &State) -> std::path::PathBuf {
    s.home
        .folder_path
        .as_deref()
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

pub(super) type SetupAnswer = (std::sync::Arc<()>, Result<TeammateSetup, String>);

/// Only the opening that asked can display these facts (App.tsx:4933–4935).
pub(super) fn poll(s: &mut State) -> bool {
    let Some((opening, result)) = s.setup_card_job.take() else { return false };
    let Some(card) = s.setup_card.as_mut() else { return false };
    if !std::sync::Arc::ptr_eq(&card.opening, &opening) {
        return false;
    }
    if !s.teammates.iter().any(|mate| mate.id == card.teammate_id) {
        s.setup_card = None;
        return true;
    }
    match result {
        Ok(setup) => card.setup = Some(setup),
        Err(problem) => card.problem = Some(problem),
    }
    true
}

// App.tsx:11600–11608: only a real saved route earns a mode suffix. A teammate
// without one reads the same route the conversation's composer can offer now.
fn setup_route(s: &State, teammate: &Teammate) -> (String, String) {
    use locust_core::{carry_on::display_name, teammate_tooltip::route_model_name};
    if let Some((runtime, model)) = teammate.runtime.as_deref().zip(teammate.model.as_deref())
        .filter(|(runtime, model)| !runtime.is_empty() && !model.is_empty())
    {
        let runtime = runtime.to_owned();
        let named = route_model_name(&runtime, model);
        let mode = (!teammate.runs_in.is_empty()).then(|| format!(" · {}", locust_core::mode_facts::fact(&teammate.runs_in).name)).unwrap_or_default();
        return (display_name(&runtime).to_owned(), format!("{} / {named}{mode}", display_name(&runtime)));
    }

    let fallback = crate::group_settings_dialog::current_composer_route(s);
    let (runtime, model) = fallback.as_ref()
        .map(|route| (route.runtime.as_str(), route.model.as_str()))
        .unwrap_or(("codex", "account-default"));
    let runtime_display = display_name(runtime);
    (
        runtime_display.to_owned(),
        format!("{runtime_display} / {} — the chat box’s, as it has none of its own", route_model_name(runtime, model)),
    )
}

pub(super) fn open_for_teammate(s: &mut State, teammate_id: &str) {
    if !s.teammates.iter().any(|t| t.id == teammate_id) {
        s.composer_note = Some("Open a teammate’s conversation to see its setup.".into());
        return;
    }

    // Capture only the facts already on the window. The host reads the ledger, groups and
    // setup off-frame, after the dialog has its reachable reading state (App.tsx:4931–4935).
    let event_tip = s.ledger.as_ref().map(|pane| pane.snapshot.tip.clone()).filter(|tip| !tip.is_empty());
    let opening = std::sync::Arc::new(());
    s.setup_card = Some(SetupCard {
        opening: opening.clone(), teammate_id: teammate_id.to_owned(),
        setup: None, problem: None,
    });

    let input = (s.data.clone(), project_dir(s), teammate_id.to_owned(), event_tip);
    s.setup_card_job.request(input, move |(store, project, teammate_id, event_tip)| {
        let result = store.ok_or_else(|| "This teammate’s setup could not be read. Nothing was changed.".to_owned())
            .and_then(|store| read_teammate_setup_in_conversation(&store, &home_dir(), &project, &teammate_id, event_tip.as_deref()));
        (opening, result)
    });
}

pub(super) fn open_from_composer(s: &mut State) {
    let Some((teammate, _)) = selected_conversation(s) else {
        s.composer_note = Some("Open a teammate’s conversation to see its setup.".into());
        return;
    };
    if teammate.id == LEDGER_TARGET {
        s.composer_note = Some("Open a teammate’s conversation to see its setup.".into());
        return;
    }
    let id = teammate.id.clone();
    open_for_teammate(s, &id);
}

/// A mounted press can be delivered after the card closes or is replaced. It is not consent to
/// edit another teammate (or to dismiss that teammate's new setup).
fn still_open(s: &State, opening: &std::sync::Arc<()>) -> bool {
    s.setup_card.as_ref().is_some_and(|card| std::sync::Arc::ptr_eq(&card.opening, opening))
}

fn close(s: &mut State, opening: &std::sync::Arc<()>) {
    if still_open(s, opening) {
        s.setup_card = None;
    }
}

fn edit_from_setup(s: &mut State, opening: &std::sync::Arc<()>) {
    if !still_open(s, opening) {
        return;
    }
    if let Some(card) = s.setup_card.take() {
        // Match App.tsx's current teammates lookup. An old press must not open an empty create form.
        if s.teammates.iter().any(|mate| mate.id == card.teammate_id) {
            crate::people_panel::open_edit(s, &card.teammate_id);
        }
    }
}

/// Electron shell.css:25083–25087. Each fact group is a raised, outlined box. The percentage
/// column is resolved against the box at this width, not the window or a fixed text size.
fn facts(l: &crate::look::controls::Look, key: &str, rows: impl IntoIterator<Item = (String, String)>) -> El {
    let style = l.ty.control.lh(l.t.px("text-control") * 1.5);
    let mut box_ = col()
        .key(key.to_owned())
        .w_full()
        .radius(l.t.px("radius-control"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-hairline"))
        .border_layout();
    for (i, (label, value)) in rows.into_iter().enumerate() {
        let mut fact = row()
            .key(format!("{key}-row-{i}"))
            .w_full()
            .gap(l.t.px("space-3"))
            .px(l.t.px("space-3"))
            .py(l.t.px("space-2"))
            .child(text(label).key(format!("{key}-label-{i}"))
                .font(style).color(l.c("text-secondary")).w_frac(0.34).min_w(120.0).wrap())
            .child(text(value).key(format!("{key}-value-{i}")).font(style).color(l.c("text-primary")).grow(1.0).shrink().min_w(0.0).wrap_anywhere());
        if i > 0 {
            fact = fact.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout();
        }
        box_ = box_.child(fact);
    }
    box_
}

/// TeammateSetup.tsx:25–26; shell.css:10661–10671,10705–10717,25078. The dialog
/// stays below the titlebar; its own width rule leaves 24px on either side.
pub(super) fn layer(s: &State, p: &Palette) -> Option<El> {
    let frame = view(s, p)?;
    let l = crate::look::controls::Look::new(p.dark);
    let still = s.reduced_motion.get();
    Some(crate::look::motion::dims_in(col().key("dialog-scrim-setup"), still)
        .pin(Some(0.0), Some(crate::window_glass::titlebar_height(s)), Some(0.0), Some(0.0))
        .px(24.0).py(l.t.px("space-8") / 2.0)
        .fill(l.c("overlay-scrim")).backdrop_blur(l.t.px("scrim-blur"))
        .center()
        .child(crate::look::motion::rises_in(frame, still)))
}

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    let card = s.setup_card.as_ref()?;
    // App.tsx:11614–11621 reads the roster on each render, not the answer's old name.
    let teammate = s.teammates.iter().find(|mate| mate.id == card.teammate_id)?;
    let (runtime_display, model_line) = setup_route(s, teammate);
    let l = crate::window_glass::dialog_look(s, p.dark);
    // .lc-dialog__body padding at 10784–10793; .lc-setup__body supplies its own gap at 25079.
    let mut body = col().key("setup-body").w_full().gap(l.t.px("space-5"))
        .child(facts(&l, "setup-model", [("Model".to_owned(), model_line)]));
    let note_style = l.ty.body.lh(l.t.px("text-description") * 1.5);
    if let Some(problem) = &card.problem {
        body = body.child(text(problem.clone()).key("setup-error").role("alert")
            .font(l.ty.body.lh(l.t.px("text-description") * 1.55)).color(l.c("red-text")).wrap());
    } else if let Some(setup) = &card.setup {
        for (i, section) in setup_sections(setup, &teammate.name, &runtime_display).into_iter().enumerate() {
            // .lc-fieldlabel and .lc-dialog__note with .lc-setup__title/section overrides, shell.css:10815–10819,
            // 11248–11254,25080–25082. Pretty applies to the note, not to the fact value (25087).
            let key = format!("setup-facts-{i}");
            body = body.child(
                col().w_full().gap(l.t.px("space-2")).role("group").label(section.title.clone())
                    .child(text(section.title).font(l.ty.body.mono().lh(l.t.px("text-description") * 1.55)).color(l.c("text-secondary")))
                    .child(text(section.note).key(format!("setup-note-{i}")).font(note_style).color(l.c("text-muted")).pretty_lines())
                    .child(facts(&l, &key, section.rows.into_iter().map(|r| (r.label, r.value)))),
            );
        }
    } else {
        body = body.child(text(format!("Reading what shapes {}’s turns…", teammate.name))
            .key("setup-reading").role("status").font(note_style).color(l.c("text-muted")).pretty_lines());
    }

    let header_opening = card.opening.clone();
    let footer_opening = card.opening.clone();
    let edit_opening = card.opening.clone();
    let modal_opening = card.opening.clone();
    // The shared scrim mounts this dialog above the window. Electron shell.css:10670–10748.
    let title = rune::TextStyle {
        tracking: -crate::look::type_::PEOPLE_DIALOG_TITLE_PX * 0.01,
        line_height: crate::look::type_::PEOPLE_DIALOG_TITLE_PX * 1.55,
        ..crate::people_panel::dialog_title_style(&l)
    };
    let hover_ease = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    let head = row().key("setup-head").w_full().min_h(56.0)
        .pl(20.0).pr(12.0).py(12.0).center_y().gap(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text("Setup").font(title).color(l.c("text-name")))
        .child(text(teammate.name.clone()).font(l.ty.body.lh(l.t.px("text-description") * 1.55))
            .color(l.c("text-muted")).grow(1.0).shrink().min_w(0.0).truncate())
        .child(
            row().key("setup-close").size(28.0, 28.0).center().radius(l.t.px("radius-button"))
                .hover(l.c("hover-surface-strong")).hover_motion(hover_ease, hover_ease).hover_group()
                .press(crate::look::controls::over_to(l.c("hover-surface-strong"), l.c("lime-tint-strong")))
                .label("Close").role("button").focusable(true)
                .focus_ring(2.0, 2.0, l.c("focus-ring"))
                // TeammateSetup.tsx:30 uses the typographic multiplication sign, not an SVG glyph.
                .child(text("×").key("setup-close-glyph")
                    .font(rune::TextStyle { size: l.t.px("text-body"), ..l.ty.body }.lh(l.t.px("text-body") * 1.55))
                    .color(l.c("text-muted")).group_color(l.c("text-primary")))
                .on_press(move |s: &mut State| close(s, &header_opening)),
        );
    let foot = row().key("setup-foot").w_full().pl(20.0).pr(16.0).py(12.0).gap(10.0).center_y().justify_end()
        .fill(l.c("bg-raised")).border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
        .child(crate::look::controls::ghost_button(&l, "Close").key("setup-close-foot")
            .hover(l.c("hover-surface-strong")).hover_border(l.c("hover-border")).hover_motion(hover_ease, hover_ease).press_scale(1.0).border_layout()
            .on_press(move |s: &mut State| close(s, &footer_opening)))
        .child(crate::look::controls::primary_button(&l, "Edit teammate", false)
            .key("setup-edit").hover_motion(hover_ease, hover_ease).border(1.0, rune::Color::TRANSPARENT).border_layout()
            .on_press(move |s: &mut State| edit_from_setup(s, &edit_opening)));
    let radius = crate::look::shape::SETUP_CARD;
    let mut frame = col().key("setup-card").w_full().max_w(620.0).min_h(0.0).shrink()
        .fill(l.c("bg-raised-2")).radius(radius)
        .border(1.0, l.c("dialog-edge")).border_layout()
        .box_shadow(rune::Shadow { y: 1.0, color: l.c("dialog-highlight"), inset: true, ..Default::default() });
    for shadow in l.t.shadows("shadow-palette") {
        frame = frame.box_shadow(shadow);
    }
    Some(crate::window_glass::frosted_surface(s, p.dark, frame).role("dialog").label(format!("{}’s setup", teammate.name))
        .child(col().w_full().shrink().min_h(0.0).clip_rounded(radius)
            .child(head)
            .child(col().key("setup-scroll").w_full().shrink().min_h(0.0).padding(18.0)
                // shell.css:10785–10794,18077–18085: overflow alone reserves the auto scrollbar's lane.
                .scroll(ScrollSpec { stick_bottom: false })
                .auto_scrollbar_lane(crate::look::content_scrollbar(p.dark).strip()).child(body))
            .child(foot))
        .modal(false, move |s: &mut State| close(s, &modal_opening)))
}

#[cfg(test)]
#[path = "setup_card_port_tests.rs"]
mod port_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use locust_core::store::Store;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TICK: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn open_for_teammate_includes_active_group_standing_instructions() {
        let base = std::env::temp_dir().join(format!(
            "locust-setup-group-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        let native_dir = base.join("native");
        let electron_dir = base.join("electron");
        std::fs::create_dir_all(&native_dir).unwrap();
        std::fs::create_dir_all(&electron_dir).unwrap();
        let store = Store::new(native_dir, electron_dir).unwrap();
        store
            .save_json(
                "teammates.json",
                &serde_json::json!({
                    "schemaVersion": 1,
                    "teammates": [{
                        "teammateId": "tm_codec",
                        "name": "Codec",
                        "role": "Engineer",
                        "createdAt": "2026-09-16T08:00:00.000Z"
                    }],
                    "missionOwners": {"m_follow": "tm_codec"},
                    "settings": {}
                }),
            )
            .unwrap();

        let grp = locust_core::groups::create_group(&store, "Trading").unwrap();
        locust_core::groups::set_group_instructions(&store, &grp.group_id, "Check risk limits.")
            .unwrap();
        locust_core::groups::assign_to_group(&store, "m_root", Some(&grp.group_id)).unwrap();
        let ledger = store.ledger_dir().unwrap();
        std::fs::create_dir_all(&ledger).unwrap();
        std::fs::write(
            ledger.join("m_root.jsonl"),
            serde_json::json!({"recordType": "mission.created", "metadata": {"missionId": "m_root"}}).to_string() + "\n",
        )
        .unwrap();
        std::fs::write(
            ledger.join("m_follow.jsonl"),
            serde_json::json!({
                "recordType": "mission.created",
                "metadata": {"missionId": "m_follow", "continuesFrom": {"missionId": "m_root"}}
            })
            .to_string()
                + "\n",
        )
        .unwrap();

        let mut s = State::default();
        s.data = Some(store);
        s.teammates.push(Teammate {
            id: "tm_codec".into(),
            name: "Codec".into(),
            role: "Engineer".into(),
            runtime: Some("codex".into()),
            model: Some("gpt-5".into()),
            account: None,
            busy: false,
            runs_in: "local".into(),
            folder: None,
        });
        s.selected = 0;
        // Electron main/index.ts:5795–5799: the shown turn is owned by Codec and
        // inherits its standing instructions through its previous turn.
        s.ledger = Some(crate::LedgerPane {
            header: s.teammates[0].clone(),
            conversation: Conversation { conversation_id: Some("m_follow".into()), turns: Vec::new() },
            items: Vec::new(), dir: ledger, worker: None,
            snapshot: locust_core::ledger::Snapshot { tip: "m_follow".into(), ..Default::default() },
            cold_tip: None, due: f64::INFINITY, loading: false,
            after_tip: None, after_tip_deadline: None, backoff: 0.0,
        });

        let (wake, landed) = std::sync::mpsc::channel();
        s.setup_card_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        open_for_teammate(&mut s, "tm_codec");
        landed.recv_timeout(std::time::Duration::from_secs(5)).expect("Setup facts did not arrive");
        assert!(poll(&mut s));
        let setup = s
            .setup_card
            .as_ref()
            .and_then(|c| c.setup.as_ref())
            .expect("setup read succeeds");
        assert_eq!(setup.group.as_ref().map(|g| g.name.as_str()), Some("Trading"));
        assert_eq!(
            setup.group.as_ref().map(|g| g.characters),
            Some("Check risk limits.".encode_utf16().count())
        );

        let mut rt = rune::Runtime::new(
            s,
            |s, _| {
                view(s, &Palette::new(true)).unwrap_or_else(|| col())
            },
            (800.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let texts = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            texts.contains("Trading\u{2019}s instructions, 18 characters"),
            "texts: {texts}"
        );
        assert!(texts.find("LOCUST.md") < texts.find("Group"));
        assert!(texts.find("Group") < texts.find("Its instructions"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
