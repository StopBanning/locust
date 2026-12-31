use super::*;
use std::borrow::Cow;

pub(super) fn conversation_history_key(s: &State) -> String {
    s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.clone())
        .or_else(|| selected_conversation(s).map(|(teammate, conversation)| conversation.conversation_id.clone().unwrap_or_else(|| format!("teammate:{}", teammate.id))))
        .unwrap_or_else(|| "preview".into())
}

/// The key of the open conversation's item `at`, as its column draws it.
pub(super) fn item_key(s: &State, at: usize) -> String {
    format!("{}/ledger-item-{at}", s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.as_deref()).unwrap_or("preview"))
}

/// The first of `items` on the page, and how many earlier turns are not (a long conversation opens on its newest).
pub(super) fn held_back(s: &State, items: &[ledger::Item]) -> (usize, usize) {
    locust_core::thread_view::newest_turn_window(items, turn_budget(s))
}

fn turn_budget(s: &State) -> usize {
    s.earlier_turn_budgets.get(&conversation_history_key(s)).copied().unwrap_or(locust_core::thread_view::EARLIER_ROWS_SHOWN)
}

/// The face of a conversation no teammate owns (ThreadItems.tsx `PLAIN_CHAT_FACE`): the ghost with eyes, in pearl. Its
/// replies wear it, and so does its header (App.tsx `<AgentAvatar size={32} />`).
pub(super) fn plain_chat_look() -> locust_core::native::FaceLook {
    locust_core::native::FaceLook {
        hue: "pearl".into(), parts: None, bot: Some(("ghost".into(), "eyes".into())),
        bot_screen: None, pet: None,
    }
}

/// What a teammate put in the thread, beside its face (`.lc-thread__column .lc-agentline`, shell.css; ThreadItems.tsx).
/// THE FACE HANGS; THE WORDS LINE UP WITH THE BOX (Electron 0.529): the words start 16 inside the column, where a
/// person's typing starts in the box below, and stop 16 inside its right edge; the 24 face hangs in the margin to their
/// left, 8 before them. No name: the face says who. With no face (what continues a run of speech, a group of steps,
/// handed files) the gutter stays, empty, so everything the teammate said lines up.
pub(super) fn agentline(face: Option<El>, body: El) -> El {
    let gutter = col().w(24.0).min_w(24.0).children(face);
    row().w_full().ml(-16.0).gap(8.0).items_start().child(gutter).child(body.grow(1.0).shrink().min_w(0.0))
}

/// A transcript's still owner face; nobody's conversation wears the pearl ghost.
fn thread_face_for(s:&State,key:&str,size:f32,p:&Palette,owner:Option<&Teammate>,beside:bool)->El {
    let plain = plain_chat_look();
    let id = owner.map_or(LEDGER_TARGET, |t| t.id.as_str());
    let look = owner.and_then(|t| s.looks.get(&t.id)).or_else(|| owner.is_none().then_some(&plain));
    let (shape, _, hue) = crate::look::faces::bot_of(id, look);
    // One slot for the whole transcript: however many messages it said, its pet keeps one clock.
    let slot=if beside{format!("beside-said-{id}")}else{format!("thread-said-{id}")};
    let face=crate::look::faces::worn_face(s,&slot,id,"",look,size,&crate::look::controls::Look::of(p));
    if beside{face.key(format!("beside-said-face-{key}"))}else{face.key(format!("thread-face-{key}-{shape}-{hue}"))}
}

/// ThreadItems.tsx:1373–1411: this face keeps its full rig beside the current live register;
/// recorded reply faces still go through the transcript's static path.
fn live_thread_face_for(s:&State,live:&locust_core::thread_view::LiveLine,p:&Palette,owner:Option<&Teammate>,beside:bool)->El {
    use locust_core::bot_rig::{BotMotionLevel, FaceActivity};
    let plain = plain_chat_look();
    let id = owner.map_or(LEDGER_TARGET, |t| t.id.as_str());
    let look = owner.and_then(|t| s.looks.get(&t.id)).or_else(|| owner.is_none().then_some(&plain));
    let (shape, _, hue) = crate::look::faces::bot_of(id, look);
    let activity = if live.waiting {
        FaceActivity::Thinking
    } else if live.register == "writing" {
        FaceActivity::Responding
    } else {
        FaceActivity::Working
    };
    let l = crate::look::controls::Look::of(p);
    let key = format!("thread-face-live-{shape}-{hue}");
    col().size(34.0, 34.0).key(key).child(crate::look::faces::bot_face_with_look(
        s, if beside{"beside-live-face"}else{"thread-live"}, id, look, 34.0,
        crate::look::faces::BotFaceOpts {
            activity,
            motion: BotMotionLevel::Full,
            a11y_label: owner.map(|t| t.name.as_str()),
            ..Default::default()
        },
        &l,
    ))
}

/// Thread.tsx, 0.495: said as what happens. "Started without the earlier messages" read as the history gone.
pub(super) const COLD_START_NOTE: &str =
    "A fresh session: the turn before could not be picked up again, so the teammate was given the conversation so far";

/// The conversation's newest turn, when it is a reply that started cold (the host's say, `followsUp.runtimeThreadId`
/// absent) and a turn before it is in the thread: the note under its opening. An edit says its own note instead.
pub(super) fn cold_start_note(s: &State, items: &[ledger::Item], meta: &ledger::Metadata, at: Option<usize>, p: &Palette) -> Option<El> {
    let pane = s.ledger.as_ref()?;
    let newest = pane.snapshot.turn_metas.len().checked_sub(1)?;
    let cold = pane.cold_tip.as_ref().is_some_and(|(tip, cold)| *cold && *tip == meta.mission_id);
    // Only when a turn before it is still on screen: one that gave way to this one, sent again, loses nothing (0.496).
    if !cold || meta.edited || at != Some(newest) || newest == 0 || pane.snapshot.tip != meta.mission_id || !locust_core::sent_again::a_turn_before_is_shown(items) {
        return None;
    }
    Some(thread_note(COLD_START_NOTE, p).key(format!("cold-start-note-{}", meta.mission_id)))
}

/// Electron's `.lc-thread__note` (shell.css): a note about the turn you are about to read stands in the reading
/// register, left-ruled and left-aligned (border-left 2px `--lc-border-button`, padding 2px 0 2px 10px, at most 640
/// wide, `--lc-text-description` in muted), never centred like a boundary.
pub(crate) fn thread_note(words: &str, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    thread_note_of(text(words.to_owned()).font(l.ty.body).color(l.c("text-muted")).wrap(), p)
}

/// The same note round words of its own, for one that ends in a button.
pub(crate) fn thread_note_of(said: El, p: &Palette) -> El {
    thread_note_rule(said,p,false)
}
fn thread_note_rule(said:El,p:&Palette,dashed:bool)->El{
    let l=crate::look::controls::Look::of(p);
    // Rune's dashed border is a whole ring, not a per-side rule. A
    // pinned child starts inside a layout border, so for the dashed
    // note reserve that same two-point edge in the padding instead.
    // The two-point strip then starts at the actual left edge.
    let rule=dashed.then(||el().key("group-leave-dashed-rule").w(2.0).pin(Some(0.0),Some(0.0),None,Some(0.0))
        .border(2.0,l.c("border-button")).border_dash(6.0,4.0).a11y_hidden());
    let note=row().max_w(640.0).py(2.0);
    let note=if dashed {
        note.pl(12.0)
    } else {
        note.pl(10.0).border_sides([0.0,0.0,0.0,2.0],l.c("border-button")).border_layout()
    };
    note.role("note").children(rule).child(said.shrink())
}

/// First turn's origin, displayed with the shown run's own mode. Electron
/// Thread.tsx:876–881,1362,1718–1724 and App.tsx:10608.
fn other_app_origin(snapshot: &ledger::Snapshot, p: &Palette) -> Option<El> {
    let first = snapshot.turn_metas.first()?;
    if first.started_by_kind.as_deref() != Some("mcp") {
        return None;
    }
    let (from, key) = if first.started_by_voice {
        ("Started from a voice call", "started-from-a-voice-call")
    } else {
        ("Started from another app", "started-from-another-app")
    };
    let words = match snapshot.turn_metas.last().and_then(|turn| turn.mode.as_deref()) {
        None => from.to_owned(),
        Some("ask") => format!("{from} · Ask mode (read only)"),
        Some(mode) => format!("{from} · {}", locust_core::mode_facts::fact(mode).name),
    };
    Some(sentence_case_thread_marker(&words, key, p))
}

/// The origin and start date share Electron's centered marker. The shell.css
/// :25928,25961–25966 cascade wins over :940–947 and :54–56's lc-mono.
fn sentence_case_thread_marker(words: &str, key: &str, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    row().w_full().justify_center().key(key.to_owned()).label(words.to_owned())
        .child(text(words.to_owned()).key(format!("{key}-words"))
            .font(type_::FACT_LABEL.lh(12.0 * type_::LEADING)).color(l.c("text-secondary")))
}

type CloudPlaces = std::sync::Arc<std::collections::BTreeMap<String, locust_core::cloud_turns::CloudPlace>>;

/// The sidecar is written before the corresponding turn is opened. Keep one bounded index
/// per UI thread and refresh on opening another conversation/tip, not on every stream frame.
fn cloud_places(s: &State) -> CloudPlaces {
    use std::cell::RefCell;
    use std::path::PathBuf;
    #[derive(PartialEq, Eq)]
    struct Open {
        native: PathBuf,
        electron: PathBuf,
        tip: String,
        first: String,
        count: usize,
        running: bool,
    }
    thread_local! {
        static OPEN: RefCell<Option<(Open, CloudPlaces)>> = const { RefCell::new(None) };
    }
    let Some(store) = s.data.as_ref() else { return CloudPlaces::default() };
    let Some(pane) = s.ledger.as_ref() else { return CloudPlaces::default() };
    let Some(first) = pane.snapshot.turn_metas.first() else { return CloudPlaces::default() };
    OPEN.with(|cached| {
        let mut cached = cached.borrow_mut();
        if let Some((key, found)) = cached.as_ref()
            && key.native == store.root()
            && key.electron == store.electron()
            && key.tip == pane.snapshot.tip
            && key.first == first.mission_id
            && key.count == pane.snapshot.turn_metas.len()
            && key.running == pane.snapshot.running
        {
            return found.clone();
        }
        // Native records take precedence over the imported Electron sidecar.
        let mut found = locust_core::cloud_turns::recorded_places(&store.electron().join("cloud-turns.json"));
        if store.root() != store.electron() {
            found.extend(locust_core::cloud_turns::recorded_places(&store.root().join("cloud-turns.json")));
        }
        let found = CloudPlaces::new(found);
        *cached = Some((Open {
            native: store.root().to_owned(),
            electron: store.electron().to_owned(),
            tip: pane.snapshot.tip.clone(),
            first: first.mission_id.clone(),
            count: pane.snapshot.turn_metas.len(),
            running: pane.snapshot.running,
        }, found.clone()));
        found
    })
}

#[path = "cloud_turn.rs"]
mod cloud_turn;

/// A cloud change card's answer came back and waits to be drawn (cloud_turn.rs `answers_waiting`).
pub(super) fn cloud_answers_waiting() -> bool {
    cloud_turn::answers_waiting()
}

pub(super) fn cloud_files_here(s: &State, mission: &str) -> Option<bool> {
    cloud_turn::files_here(s, mission)
}

pub(super) fn cloud_files_elsewhere(s:&State,mission:&str,recorded:bool)->Option<&'static str>{
    if !recorded && !s.cloud_computer.switch {return None;}
    cloud_turn::files_elsewhere(s,mission).unwrap_or_else(||recorded.then_some("On your cloud computer, not in this folder yet"))
}

fn cloud_marker(place: &locust_core::cloud_turns::CloudPlace, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let which = place.branch.as_ref().map_or_else(
        || format!("{} · 2 CPUs, 8 GB", place.repository),
        |branch| format!("{} · {branch} · 2 CPUs, 8 GB", place.repository),
    );
    row().w_full().gap(8.0).justify_center().center_y().role("note")
        .child(text("On your cloud computer").font(l.ty.label).color(p.secondary))
        .child(text(which).font(l.ty.mono).color(p.muted).wrap())
}

/// `.lc-sentfile .lc-thumb` (shell.css:13916–13919); the 3px corner is inherited from `.lc-thumb` (13888–13895).
const SENT_IMAGE_SIZE: f32 = 20.0;
const SENT_IMAGE_RADIUS: f32 = 3.0;

/// Thread.tsx:1554 sends recognized image paths through AttachedImage; its :54–66
/// leaves the thumbnail absent until it can draw, without ever replacing the path.
fn sent_file_picture(s: &State, path: &str, key: String, l: &crate::look::controls::Look) -> Option<El> {
    let crate::step_pictures::LinkPicture::Shown(image) = crate::step_pictures::link_picture(s, path) else {
        return None;
    };
    Some(el().key(key).size(SENT_IMAGE_SIZE, SENT_IMAGE_SIZE).shrink_weight(0.0)
        .radius(SENT_IMAGE_RADIUS).fill(l.c("bg-raised-2"))
        .pixels_fit(image.pixels(), rune::SurfaceFit::Fill)
        .role("img").label(path).help(path))
}

/// `.lc-sentfiles` and `.lc-sentfile` (Thread.tsx:1518–1557, shell.css:1126–1168 at 3f8b2e0b2): right-aligned under the
/// user's bubble, at most 78% wide, wrapping pills with a thumbnail or 12px file icon and mono caption path.
pub(super) fn sent_files_row(s: &State, files: &[String], scope: &str, p: &Palette) -> El {
    sent_files_row_at(s,files,scope,p,None)
}
fn sent_files_row_beside(s:&State,files:&[String],scope:&str,p:&Palette,side:&crate::beside::BesideFiles)->El {
    sent_files_row_at(s,files,scope,p,Some(side))
}
fn sent_files_row_at(s:&State,files:&[String],scope:&str,p:&Palette,side:Option<&crate::beside::BesideFiles>)->El {
    let l = crate::look::controls::Look::of(p);
    let label = crate::look::type_::SIDEBAR_MONO_CAPTION;
    let name_style = label.lh(label.size * type_::LEADING);
    let primary = l.c("text-primary");
    let muted = l.c("text-muted");
    let mut strip = row()
        .key(format!("{scope}-sent-files"))
        .max_w_frac(BUBBLE_MAX)
        .flex_wrap()
        .justify_end()
        .gap(l.t.px("space-2"));
    for (idx, path) in files.iter().enumerate() {
        let item = if side.is_none() && crate::pdf::is_pdf_path(path) {
            crate::pdf_pages_ui::card(s, path, p)
        } else {
            let scope_owned = scope.to_owned();
            let path_owned = path.clone();
            let side = side.cloned();
            let mark = if side.is_none() && locust_core::image_files::is_image_path(path) {
                sent_file_picture(s, path, format!("{scope}-sent-thumb-{idx}"), &l)
            } else {
                Some(rune::icon(&crate::look::icons::FILE, 12.0).key(format!("{scope}-sent-icon-{idx}"))
                    .color(muted).group_color(primary))
            };
            row()
                .key(format!("{scope}-sent-file-{idx}"))
                .center_y()
                .gap(l.t.px("space-2"))
                .py(3.0)
                .px(8.0)
                .radius(crate::look::shape::MESSAGES_SENT_FILES_ROW_PILL)
                .border(1.0, l.c("border-control"))
                .border_layout()
                .hover_border(l.c("border-strong"))
                .hover_group()
                .cursor(rune::Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 2.0, l.c("focus-ring"))
                .role("button")
                .label(path.clone())
                .help(format!("Show {path} in the file manager"))
                .children(mark)
                .child(
                    text(path.clone())
                        .font(name_style)
                        .color(muted)
                        .group_color(primary)
                        .max_w(320.0)
                        .no_wrap()
                        .truncate(),
                )
                .on_press(move |s: &mut State| {
                    if let Some(side)=&side{side.reveal(s,&path_owned)}else{crate::handed_files::reveal_handed_file(s, &scope_owned, &path_owned);}
                })
        };
        strip = strip.child(item);
    }
    row().w_full().justify_end().mt(l.t.px("space-2")).child(strip)
}

/// `.lc-thread__column { gap: var(--lc-space-5) }` (shell.css): items inside one turn sit 12 apart.
pub(super) const COLUMN_GAP: f32 = 12.0;

/// `--lc-thread-turn-gap` (tokens.css): a new turn opens 22 down, before the person's message.
pub(super) const TURN_GAP: f32 = 22.0;

/// `.lc-bubble { max-width: 78% }`: the person's message takes at most this share of the column.
pub(super) const BUBBLE_MAX: f32 = 0.78;

/// The room a bubble keeps above it beyond the column's gap: the turn gap less that gap (`.lc-thread__column >
/// .lc-bubble`), none when it is the column's first child or right under a note.
pub(super) fn turn_gap_above(first_in_column: bool, after_note: bool) -> f32 {
    if first_in_column || after_note { 0.0 } else { TURN_GAP - COLUMN_GAP }
}

/// A plan is the turn's answer when nothing ran (Thread.tsx:408 `touchedNothing`), or when Claude Code proposed it with
/// ExitPlanMode: its plan mode reads files before it proposes, and the proposal is still the answer (round 34, row 50).
fn plan_is_the_answer(items: &[ledger::Item], at: usize) -> bool {
    if matches!(items[at], ledger::Item::Plan { proposed: true, .. }) {
        return true;
    }
    let from = items[..at].iter().rposition(|item| matches!(item, ledger::Item::User(_))).map_or(0, |i| i + 1);
    let to = items[at..].iter().position(|item| matches!(item, ledger::Item::User(_))).map_or(items.len(), |i| at + i);
    locust_core::steps_fold::touched_nothing(&items[from..to])
}

// ThreadItems.tsx:933–949: use the whole plan’s 60% visibility threshold inside the thread viewport.
fn full_plan_visible(s: &State, key: &str) -> bool {
    let [x, y, w, h] = s.prompt_rail.viewport_rect;
    if w <= 0.0 || h <= 0.0 {
        // A mounted plan starts plain until the first viewport report, like Electron before the observer fires.
        // A visible full card then needs no extra frame to switch from a pill.
        return true; // Until the thread has a viewport.
    }
    let Some((_, [px, py, pw, ph])) = s.prompt_rail.live_plan_rect.as_ref().filter(|(id, _)| id == key) else {
        return true; // A newly mounted card has not reported its position yet.
    };
    if *pw <= 0.0 || *ph <= 0.0 || *px >= x + w || *px + *pw <= x {
        return false;
    }
    let visible = ((*py + *ph).min(y + h) - py.max(y)).max(0.0);
    visible >= *ph * 0.6
}

fn live_plan_key(s: &State, live: &locust_core::thread_view::LiveLine) -> String {
    let tip = s.ledger.as_ref().map_or("", |pane| pane.snapshot.tip.as_str());
    let id = s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.as_deref()).unwrap_or("");
    format!("live-plan/{id}/{tip}/{}", live.started_at)
}

pub(super) fn message_column(items: &[ledger::Item], name: &str, p: &Palette, s: &State) -> El {
    message_column_at(items,name,p,s,None,None,None)
}

/// The mounted main column may skip its build only during a certified
/// ordinary draft edit, and only while every kind is known to be static.
/// This does not memo the rail, composer, other panes or window layout.
pub(super) fn message_column_mounted(items:&[ledger::Item],name:&str,p:&Palette,s:&State,width:f32)->El {
    let build=||message_column(items,name,p,s).max_w(width+48.0);
    let Some(pane)=s.ledger.as_ref() else {return build()};
    // A known admitted flight has no unsent words and its exact ledger
    // pane already holds the running turn. A provisional/foreign flight
    // still cannot authorize reuse.
    let known_running=pane.snapshot.running && pane.snapshot.live.is_some()
        && !pane.snapshot.tip.is_empty() && pane.after_tip.is_none()
        && s.opening_teammate.is_none()
        && s.flight.as_ref().is_none_or(|flight|flight.teammate_id==pane.header.id
            && flight.conversation_id==pane.conversation.conversation_id
            && flight.message.is_none() && flight.after_tip.is_none());
    // Never retain a provisional prompt or borrowed fall-back slice.
    if !std::ptr::eq(items,pane.items.as_slice()) || pane.loading
        || (s.flight.is_some()&&!known_running) || s.sending.is_pending()
        || !s.pending_approvals.is_empty() || s.copy_feedback.is_some()
        || !s.shell_output_copied.is_empty() || s.plan_peek_hover.is_some()
        || s.status_change.is_some() || s.selection_ask.is_some() || s.find_open
        || s.model_menu.is_some() || s.mode_menu || s.plus_menu || s.reference_menu
        || crate::context_menu::is_open(s) || s.palette_open || s.handoff_menu.is_some()
        || s.edit.editing.is_some() || s.own_commands.ask.is_some()
        || s.cloud_computer.switch || pane.snapshot.turn_metas.iter().any(|m|m.cloud_computer)
        || s.draft.preedit.is_some()
        // The actual Send/hint/placeholder are siblings built in thread_view,
        // not part of this column. Its ordinary edit may cross empty.
        || s.draft.text.trim_start().starts_with(['!','/'])
        || s.scene_popup!=ComposerScenePopup::None
        || s.draft.text.contains('@')
        || !pane.snapshot.peer_links.is_empty()
        || !cloud_places(s).is_empty()
        || !crate::call_words::pieces(s).is_empty()
    {return build()}
    // The input generation includes unknown handlers (even declined), changed
    // polls, external writes and non-input commits. No evolving ledger pointer
    // is taken as a version by itself. The exact aperture and app theme are
    // separate because a native host can move geometry or change its palette.
    let version=rune::memo::digest(&("main-static-conversation-column",
        rune::non_text_edit_generation(),s.page_visit,pane.conversation.conversation_id.as_deref(),
        (&pane.snapshot.tip,items.as_ptr() as usize,items.len(),name),
        (width.to_bits(),p.dark,p.glass,s.layout_compact.get()),
        (&s.settings_panel.settings.reply_size,&s.settings_panel.settings.reply_font,
            &s.settings_panel.settings.code_font)));
    // A pet beside a face, or a room's messages, are drawn outside the single rows: only the whole column waits for them.
    let whole=s.workroom_messages.is_empty() && !s.looks.values().any(|look|look.pet.is_some());
    // Only an already-known admitted running pane keeps its earlier turns
    // and the finished rows of the running one, each on its own.
    // A changed event/poll uses a new version, just as any unknown
    // handler does; an ordinary certified draft key may keep it, and so
    // may a read that brought only more words of the arriving reply.
    if turn_running(s) {
        if known_running && !s.stopping.is_pending() && !s.stopping_receipt_pending {
            let version=rune::memo::digest(&("main-running-conversation-column",
                rune::settled_generation(),s.page_visit,pane.conversation.conversation_id.as_deref(),
                (&pane.snapshot.tip,items.len(),name),
                (width.to_bits(),p.dark,p.glass,s.layout_compact.get()),
                (&s.settings_panel.settings.reply_size,&s.settings_panel.settings.reply_font,
                    &s.settings_panel.settings.code_font)));
            return message_column_at(items,name,p,s,None,whole.then_some(version),Some(version)).max_w(width+48.0);
        }
        return build();
    }
    // This classification is about the exact ledger and input generation,
    // not the letters in the box. Avoid parsing every recorded patch and
    // Markdown fence again at each certified key.
    // Nearly every long conversation holds one row that has to be drawn afresh; the settled ones are then kept one by one.
    if !whole || !s.view_memo.column_eligible(version, || items.iter().all(static_column_item)) {
        return message_column_at(items,name,p,s,None,None,Some(version)).max_w(width+48.0);
    }
    s.view_memo.static_column(version,build)
}

/// The recorded bodies of code, diagrams and tables are as settled as
/// plain prose. Pictures, live pages and math still have other owners.
fn static_reply_words(words:&str)->bool {
    if !locust_core::reply_pictures::reply_picture_links(words).is_empty() {
        return false;
    }
    // The local image hook scans literal inline image syntax even in code
    // (step_pictures::reply_pictures). Do not retain a reply if that reader
    // could run. Rust's vec![...] alone, however, is not a picture source.
    if locust_core::invariants::regex(r"!\[[^\]]*\]\(\s*<?([^)\s>]+)>?").is_match(words) {
        return false;
    }
    // A code block may contain Rust generics, HTML fragments or shell
    // variables without being a live page or a rendered equation.
    let mut fenced=crate::markdown_prep::Fenced::default();
    if words.lines().any(|line| !fenced.holds(line) && (line.contains("![") || line.contains('$') || line.contains('<'))) {
        return false;
    }
    if words.contains('<') {
        let fenced=crate::markdown_prep::fence_tool_calls(words);
        if !crate::diagram::framed_code(&fenced, |code| locust_core::reply_page::is_whole_page(code,None)).is_empty() {
            return false;
        }
    }
    true
}

/// Only recorded non-live kinds whose on-screen contents are known from
/// their immutable record or the input/poll generation are retained.
pub(crate) fn static_column_item(item:&ledger::Item)->bool { why_not_static(item).is_none() }

/// Why a row must be built again each time, in words the count of real conversations uses
/// (`conversation_memo_tests::what_keeps_real_conversations_from_being_reused`).
pub(crate) fn why_not_static(item:&ledger::Item)->Option<&'static str> {
    let ordinary_words=|words:&str|!words.contains("![") && !words.contains("~~~")
        && !words.contains("```") && !words.contains('$') && !words.contains('<')
        && locust_core::reply_pictures::reply_picture_links(words).is_empty();
    let unless=|fixed:bool,why:&'static str|(!fixed).then_some(why);
    match item {
        ledger::Item::User(words) => unless(ordinary_words(words),"the person's words hold code or marks")
            .or_else(||unless(locust_core::attachments::split_attachments(words).1.is_empty()
                && locust_core::diff_notes::split_diff_notes(words).1.is_empty(),"the person's message carries files")),
        ledger::Item::Assistant{text,r#final,..} => unless(*r#final,"a reply still arriving")
            .or_else(||unless(static_reply_words(text),"a reply with a picture, a page or marks"))
            .or_else(||unless(locust_core::protocol_tags::parse_file_blocks(text).is_empty()
                && locust_core::protocol_tags::refused_file_lines(text).is_empty()
                && locust_core::protocol_tags::parse_next_steps(text).is_empty(),"a reply with files or next steps")),
        ledger::Item::Plan{finished,stopped,proposed,..} => unless(*finished && !*stopped && !*proposed,"a plan still open"),
        ledger::Item::Tool{name,status,summary,detail} => why_not_static_tool(item,name,*status,summary,detail),
        // Thinking is its recorded words, folded or open.
        ledger::Item::Trace(_) | ledger::Item::Thought{..} => None,
        ledger::Item::Note{..} => Some("a note"),
        ledger::Item::Limit{..} => Some("a usage limit"),
        ledger::Item::Handoff{..} => Some("a hand-off"),
        ledger::Item::CheckFix{..} => Some("a check's fix"),
        _ => Some("another kind of row"),
    }
}
/// Activity rows only read the recorded command, outcome and output on
/// these paths. Counted patches have their exact recorded hunks; the
/// unreported/observed path instead may check a file on disk during a draw.
fn why_not_static_tool(item:&ledger::Item,name:&str,status:ledger::Status,summary:&str,detail:&ledger::ToolDetail)->Option<&'static str> {
    use locust_core::{activity_entries as entries,changes, image_files::is_image_path};
    let unless=|fixed:bool,why:&'static str|(!fixed).then_some(why);
    if status==ledger::Status::Running { return Some("a step still running"); }
    if !detail.children.is_empty() || detail.helper { return Some("a helper"); }
    if detail.background { return Some("a command in the background"); }
    if detail.observed_edit || detail.runtime_status.contains("on disk") || detail.runtime_status.contains("from disk")
        || !locust_core::activity_summary::unreported_paths(item).is_empty() { return Some("a change read from the folder"); }
    if is_image_path(summary) || is_image_path(&detail.arguments) { return Some("a picture a step read"); }
    if detail.patch.is_some() {
        let files=entries::files(item);
        return unless(!files.is_empty() && files.iter().all(|entry| {
            !is_image_path(&entry.file.path) && changes::new_document(&entry.file).is_none()
        }),"a new document or a picture");
    }
    // Without a recorded patch an edit may ask the filesystem whether
    // its path has come into reach. Do not retain that unknown row.
    if locust_core::activity_summary::is_edit(item) { return Some("a change with no record of its lines"); }
    unless(matches!(entries::file_tool_word(name),"Read"|"Grep"|"Glob")
        || detail.recorded_step.as_ref().map_or_else(
            || crate::activity_drawers::is_shell_tool(name),
            |r|r.kind==locust_core::steps_line::Kind::Shell),"another tool")
}
pub(super) fn message_column_beside(s:&State,beside:&crate::beside::BesideState,owner:Option<&Teammate>,p:&Palette)->El{
    message_column_at(&beside.items,owner.map_or("Conversation",|mate|mate.name.as_str()),p,s,Some((beside,owner)),None,None)
}
/// `build`'s row, kept between two letters when it is settled and `version` says the window is otherwise the same.
fn kept_row(s:&State,version:Option<(u64,u64)>,part:&'static str,index:usize,settled:impl FnOnce()->bool,build:impl FnOnce()->El)->El {
    match version { Some(version)=>s.view_memo.settled_row(version,(part,index),settled,build), None=>build() }
}
/// Plain state at a logical turn boundary; never an element or callback.
#[derive(Clone,Copy)]
pub(super) struct ColumnBorder {
    column_opened:bool,
    time_marker_painted:bool,
    user_index:usize,
    memory_next:usize,
    memory_current:Option<usize>,
}
pub(super) type PrefixDraw=(El,ColumnBorder,Option<El>,Option<El>);

fn message_column_at(items:&[ledger::Item],name:&str,p:&Palette,s:&State,
    side:Option<(&crate::beside::BesideState,Option<&Teammate>)>,prefix_version:Option<(u64,u64)>,rows_version:Option<(u64,u64)>)->El{
    let middle=side.is_none();
    let snapshot=match side{Some((beside,_))=>beside.snapshot.as_ref(),None=>s.ledger.as_ref().map(|pane|&pane.snapshot)};
    let metas=match side{Some((beside,_))=>beside.metas.as_slice(),None=>snapshot.map_or(&[][..],|snap|snap.turn_metas.as_slice())};
    let person_turns = std::cell::OnceCell::new();
    let person_turn_at = |ui: usize| person_turns.get_or_init(|| {
        if let Some(snap) = snapshot.filter(|snap| middle || snap.person_turn_indices.is_some()) {
            snap.person_turns()
        } else {
            Cow::Owned(ledger::person_turn_indices(metas))
        }
    }).get(ui).copied();
    let stopped_person_turns = std::cell::OnceCell::new();
    let owner=match side{Some((_,owner))=>owner,None=>selected_conversation(s).map(|(t,_)|t)}.filter(|t|t.id!=LEDGER_TARGET);
    let running=side.map_or_else(||turn_running(s),|(beside,_)|beside.running);
    let conversation=side.map(|(beside,_)|format!("beside/{}",beside.mission_id))
        .unwrap_or_else(||s.ledger.as_ref().and_then(|pane|pane.conversation.conversation_id.clone()).unwrap_or_else(||"preview".into()));
    let file_scope=|mission:Option<&str>|side.map(|(beside,_)|crate::beside::BesideFiles::drawn(s,beside,mission));
    let group=|held:&[ledger::Item],scope:&str,position:locust_core::steps_fold::GroupPosition,mission:Option<&str>|{
        if let Some(authority)=file_scope(mission){crate::activity_drawers::activity_group_beside(held,p,s,scope,position,&authority)}
        else{crate::activity_drawers::activity_group_for_thread(held,p,s,scope,position,mission)}
    };
    let thread_item=|item:&ledger::Item,scope:&str,mission:Option<&str>|{
        if let Some(authority)=file_scope(mission){crate::activity_drawers::activity_item_beside(item,p,s,scope,&authority)}
        else{crate::activity_drawers::activity_item_for_thread(item,p,s,scope,mission)}
    };
    let face_for=|key:&str|thread_face_for(s,key,24.0,p,owner,!middle);
    let mut messages=col().w_full().max_w(super::thread_view::THREAD_MAX).gap(COLUMN_GAP);
    messages=if middle{messages.padding(24.0)}else{
        let l=crate::look::controls::Look::of(p);
        // shell.css:21086: the same thread keeps the narrow pane's own margin.
        messages.pt(l.t.px("space-6")).pb(l.t.px("space-6")).pr(l.t.px("space-5")).pl(l.t.px("space-7"))
    };
    // Whether anything is in the column above the first bubble, which then opens its turn the turn gap down.
    let mut column_opened = false;
    let refused_note = refused_by_mode(items, s).map(|(at, _)| at);
    // Thread.tsx:296, 584-589 `lastBusy`: only the newest busy note carries the press.
    // BesideConversation.tsx does not supply the main thread's busy action.
    let busy_note = middle.then_some(s.ledger.as_ref()).flatten().and_then(|pane| pane.snapshot.busy_note.as_deref())
        .and_then(|said| items.iter().rposition(|item| matches!(item, ledger::Item::Note { text, .. } if text == said)));
    // A stitched turn already places its divider at the point the handoff happened.
    let stitched_handoffs: std::collections::HashSet<&str> = items.iter().filter_map(|item| match item {
        ledger::Item::Handoff { to, .. } => Some(to.mission_id.as_str()),
        _ => None,
    }).collect();
    // App.tsx:10720–10724 supplies startedAt only for a restored mission; Thread.tsx:1700–1702
    // puts it above the first message. A live turn can have a known timestamp without this marker.
    if middle && s.ledger_restored && let Some(label) = snapshot.and_then(|snap|snap.started_label.as_ref()) {
        column_opened = true;
        let words = format!("Started {label}");
        messages = messages.child(sentence_case_thread_marker(&words, "mission-started", p));
    }
    if middle && let Some(pane) = &s.ledger {
        let mut ids: Vec<_> = pane.snapshot.turn_metas.iter().map(|meta| meta.mission_id.clone()).collect();
        ids.extend(pane.conversation.conversation_id.iter().cloned());
        ids.push(pane.snapshot.tip.clone());
        if let Some(compare) = sidebar::comparison_of(s, &ids)
            && crate::compare_view::kept_tune_banner(compare).is_none()
        {
            let id = compare.compare_id.clone();
            let l = crate::look::controls::Look::of(p);
            column_opened = true;
            messages = messages.child(super::thread_view::apart(|| crate::look::controls::button(
                &l, "Open the comparison", crate::look::controls::Tone::Neutral, false,
            ).key("open-thread-comparison").on_press(move |s: &mut State| sidebar::open_comparison(s, &id))));
        }
    }
    if let Some(marker) = snapshot.and_then(|snap|other_app_origin(snap,p)) {
        column_opened = true;
        messages = messages.child(marker);
    }
    use locust_core::call_log::Place;
    let calls = if middle{crate::call_words::pieces(s)}else{Default::default()};
    let call_at = |place: Place<'_>| {
        calls.get(&place).map_or_else(Vec::new, |pieces| crate::call_words::draw(s, p, &place, pieces))
    };
    let markers=snapshot.map(|snap|snap.thread_time_markers()).unwrap_or_default();
    let (group_joins, group_leavings, active_group_id) = if middle{thread_group_lines(s)}else{Default::default()};
    let conversation_key = conversation_history_key(s);
    let budget = side.map_or_else(||turn_budget(s),|(beside,_)|beside.earlier_rows.unwrap_or(locust_core::thread_view::EARLIER_ROWS_SHOWN));
    let (first_item,hidden_turns)=locust_core::thread_view::newest_turn_window(items,budget);
    let side_key=side.map(|(beside,_)|beside.mission_id.clone());
    if hidden_turns > 0 {
        let press_key = conversation_key.clone();
        let anchor=if middle{item_key(s,first_item)}else{format!("{conversation}/ledger-item-{first_item}")};
        let press_anchor = anchor.clone();
        column_opened = true;
        messages = messages.child(super::thread_view::apart(|| text(format!("Show {hidden_turns} earlier turn{}", if hidden_turns == 1 { "" } else { "s" }))
            .key(if middle{"show-earlier-turns"}else{"beside-earlier"}).font(type_::LABEL).color(p.secondary)
            .role("button").on_press_tx(move |s: &mut State, tx| {
                if let Some(side_key)=&side_key {
                    if let Some(beside)=s.beside.as_mut().filter(|b|&b.mission_id==side_key){beside.earlier_rows=Some(budget.saturating_add(locust_core::thread_view::EARLIER_ROWS_SHOWN));}
                    else{return;}
                }else{s.earlier_turn_budgets.insert(press_key.clone(), budget.saturating_add(locust_core::thread_view::EARLIER_ROWS_SHOWN));}
                // Thread.tsx:1641–1668 preserves the reader's position through the added height.
                tx.keep_on_screen(press_anchor.clone());
            }).on_layout_tx(move |s: &mut State, r, tx| {
                let viewport = s.prompt_rail.viewport_rect;
                // As in Thread's observer, grow the window when its older edge
                // comes within 600 points of the viewport after scrolling up.
                if middle && s.thread_away && viewport[3] > 0.0
                    && r[1] >= viewport[1] - 600.0 && r[1] <= viewport[1] + 600.0
                    && s.earlier_turn_budgets.get(&conversation_key).copied().unwrap_or(locust_core::thread_view::EARLIER_ROWS_SHOWN) == budget
                {
                    s.earlier_turn_budgets.insert(conversation_key.clone(), budget.saturating_add(locust_core::thread_view::EARLIER_ROWS_SHOWN));
                    tx.keep_on_screen(anchor.clone());
                }
            })));
    }
    let cloud_places = if middle{cloud_places(s)}else{CloudPlaces::default()};
    let cloud_readout = |ui: usize| {
        if !middle{return None;}
        let mission = &metas.get(person_turn_at(ui)?)?.mission_id;
        cloud_places.get(mission)?;
        cloud_turn::in_thread(s, mission, p)
    };
    let self_teammate_id=owner.map(|t|t.id.as_str()).unwrap_or("");
    let peer_turns=metas.iter().map(|meta|if middle{peer_thread::messages_for_mission(s,&meta.mission_id)}
        else if let Some(snapshot)=snapshot{peer_thread::messages_for_snapshot(s,snapshot,&meta.mission_id)}
        else{Vec::new()}).collect::<Vec<_>>();
    let peer_cards = locust_core::peer_thread::thread_peer_cards(&peer_turns);
    let emit_turn_peers = |mut messages: El, turn_idx: usize, before_work: bool| -> El {
        let Some(mission_id) = metas.get(turn_idx).map(|m| m.mission_id.as_str()) else { return messages; };
        // What the turn handed out, under it and above the exchanges after its work (Thread.tsx `HandedOut`).
        if !before_work
            && let Some(card) = peer_turns.get(turn_idx).and_then(|msgs| if middle{crate::handed_out::card(s,mission_id,msgs,p)}else{crate::handed_out::card_beside(s,mission_id,msgs,p)})
        {
            messages = messages.child(card);
        }
        for card in peer_cards.iter().filter(|c| c.turn_index == turn_idx && c.before_work == before_work) {
            let cards=if let Some(authority)=file_scope(Some(mission_id)){peer_thread::cards_beside(s,self_teammate_id,mission_id,&card.messages,p,&authority)}
                else{peer_thread::cards_for_mission(s,self_teammate_id,mission_id,&card.messages,p)};
            for view in cards {
                messages = messages.child(view.key(card.key.clone()));
            }
        }
        messages
    };
    // One face per run of speech, Copy once under the turn's last reply (Thread.tsx continuesSpeech, lastSpeech).
    let said = |i: usize| matches!(&items[i], ledger::Item::Assistant { text, .. } if !locust_core::protocol_tags::shown_text_shared(text).is_empty());
    let last_speech = locust_core::speech_runs::last_speech(items, running, said);
    let ends_turn = |item: &ledger::Item| matches!(item, ledger::Item::User(_) | ledger::Item::CheckFix { .. });
    let last_turn_start = items.iter().rposition(ends_turn).unwrap_or(0);
    // Each older turn's last reply keeps a Copy under the pointer (REVIEW-ui-changes-2026-11-26.md change 8; Thread.tsx
    // :324-345 gives every turn's last reply one): the last said reply before each of the person's later words.
    let turn_ends: std::collections::HashSet<usize> = (0..items.len())
        .filter(|&at| matches!(items[at], ledger::Item::User(_)))
        .filter_map(|at| (0..at).rev().take_while(|&i| !matches!(items[i], ledger::Item::User(_))).find(|&i| said(i)))
        .collect();
    // missionView.ts buildThread supplies prepared pieces, rather than
    // grouping the conversation again in Thread's every render. A worker's
    // index belongs only to the displayed receipt, not a provisional prompt
    // or a fixture that supplies a different slice.
    let source = (items.as_ptr() as usize, items.len());
    let rows = s.ledger_history.as_ref()
        .filter(|(held, _)| middle && *held == source
            && s.ledger.as_ref().is_some_and(|pane| std::ptr::eq(items, pane.items.as_slice())))
        .map_or_else(|| locust_core::steps_fold::HistoryRows::cold(items, running), |(_, history)| history.view(running));
    // Electron pushes the quota note as it lands, then flushes the edit
    // fold still collecting at that point (missionView.ts:3830–3836).
    // Move only that adjacent fold, not steps before a reply or another turn.
    let mut steps_after_quota = std::collections::HashMap::new();
    let mut moved_steps = std::collections::HashSet::new();
    for (left, right) in rows.pieces().zip(rows.pieces().skip(1)) {
        if let (locust_core::steps_fold::Piece::Steps { run, .. }, locust_core::steps_fold::Piece::Item(index)) = (left, right)
            && middle && crate::failed_turn_cards::recorded_limit(s, items, *index)
            && *run >= first_item
            && !moved_steps.contains(run)
            && let Some(lines) = rows.steps_at(*run)
        {
            moved_steps.insert(*run);
            steps_after_quota.insert(*index, lines);
        }
    }
    let steps_at = |index| (!moved_steps.contains(&index)).then(|| rows.steps_at(index)).flatten();
    // A turn stopped before it said anything and then sent again with the same words gives way to the one sent again:
    // one message, not two (Thread.tsx `sentAgainBy`, 0.496).
    let given_way = locust_core::sent_again::given_way(items);
    let running_live=match side{Some((beside,_))=>beside.live.as_ref().filter(|_|running).map(Cow::Borrowed),None=>visible_live_line(s)};
    let full_plan = running_live.as_ref().filter(|_|middle).filter(|live| live.plan.as_ref().is_some_and(|steps| !steps.is_empty()))
        .and_then(|live| items.iter().enumerate().skip(first_item).rev().find_map(|(index, item)| match item {
            ledger::Item::Plan { id, steps, .. } if !steps.is_empty()
                && rows.drawn_alone(index) && steps_at(index).is_none()
                && !given_way.iter().any(|&(start, end)| (start..end).contains(&index))
                && !crate::failed_turn_cards::said_by_the_limit_card(s, items, index)
                && !plan_is_the_answer(items, index) =>
            {
                Some((index, format!("{}/full/{index}/{id}", live_plan_key(s, live))))
            }
            _ => None,
        }));
    // Thread.tsx:1755,1911: memory is a receipt for this turn, not for the
    // next bubble or the conversation's foot. A fix sent by Locust has its
    // own turn even though it does not increment the person's bubble index.
    let starts_turn = |item: &ledger::Item| matches!(item, ledger::Item::User(_) | ledger::Item::CheckFix { .. });
    let memory_receipt = |mission| if middle{crate::memory_card::view(s,mission,p)}else{None};
    // The only facts the next range needs from the one before it. A
    // deferred carry-on/Stop receipt is never allowed across the cut.
    let initial=ColumnBorder{
        column_opened,time_marker_painted:false,user_index:hidden_turns,
        memory_next:items[..first_item].iter().filter(|item|starts_turn(item)).count(),
        memory_current:None,
    };
    // Which turn the column opens on, by turns and not by bubbles: a check fix is a turn with no bubble. A turn whose
    // own first line is on screen puts its cards there itself.
    let first_shown=initial.memory_next;
    let opened_here=!items.get(first_item).is_some_and(starts_turn);
    if opened_here { messages = emit_turn_peers(messages, first_shown, true); }
    // A turn's limit card is drawn above the turn's work (missionView.ts :3803-3836 pushes it before the steps lines at
    // :4071; `steps_fold::thread_pieces` puts it there): at the place of the piece that now follows it, not its own.
    let anchor = |piece: &locust_core::steps_fold::Piece| match piece {
        locust_core::steps_fold::Piece::Item(i) => *i,
        locust_core::steps_fold::Piece::Steps { run, .. } => *run,
    };
    let is_limit = |i: usize| matches!(items[i], ledger::Item::Limit { .. });
    let mut limits_before: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    let mut next = None;
    for piece in rows.pieces().rev() {
        if let locust_core::steps_fold::Piece::Item(limit) = *piece
            && is_limit(limit)
        {
            if let Some(next) = next.filter(|&i| (first_item..limit).contains(&i)) {
                limits_before.entry(next).or_default().push(limit);
            }
        } else {
            next = Some(anchor(piece));
        }
    }
    for limits in limits_before.values_mut() { limits.reverse(); }
    let moved: std::collections::HashSet<usize> = limits_before.values().flatten().copied().collect();
    let order: Vec<usize> = (first_item..items.len()).filter(|i| !moved.contains(i))
        .flat_map(|i| limits_before.get(&i).into_iter().flatten().copied().chain(std::iter::once(i)))
        .collect();
    // A User/CheckFix is a real ledger turn boundary. Keep the old
    // unsplit traversal when reordered quota items cross that boundary
    // or a pending visual receipt could travel across it.
    let cut=order.iter().position(|&index|index>=last_turn_start)
        .filter(|&cut|middle && cut>0 && order[..cut].iter().all(|&i|i<last_turn_start)
            && order[cut..].iter().all(|&i|i>=last_turn_start)
            && !items[first_item..last_turn_start].iter().any(|item|match item {
                ledger::Item::CarryOn{..}=>true,
                ledger::Item::Note{level,text}=>level.is_empty() && text=="Stopped",
                _=>false,
            }))
        .unwrap_or(0);
    #[cfg(test)]
    let cut=if s.view_memo.column_cold.get(){0}else{cut};
    let draw_rows=|mut messages:El, indices:&[usize], border:ColumnBorder, mut stopped_receipt:Option<El>,mut historical_carry:Option<El>,rows_version:Option<(u64,u64)>| {
        let ColumnBorder{mut column_opened,mut time_marker_painted,mut user_index,mut memory_next,mut memory_current}=border;
        let mut memory_mission=memory_current.and_then(|at|metas.get(at)).map(|meta|meta.mission_id.as_str());
        for &index in indices {
        let item = &items[index];
        if starts_turn(item) {
            memory_current=(memory_next<metas.len()).then_some(memory_next);
            let next = memory_current.and_then(|at|metas.get(at)).map(|meta|meta.mission_id.as_str());
            memory_next=memory_next.saturating_add(1);
            messages = messages.children(memory_receipt(std::mem::replace(&mut memory_mission, next)));
        }
        for marker in markers.iter().filter(|m| m.before_item == index) {
            time_marker_painted = true;
            messages = messages.child(time_marker::view(marker, p));
        }
        if let Some(&(at, _)) = given_way.iter().find(|(at, end)| (*at..*end).contains(&index)) {
            if at == index {
                user_index += 1;
            }
            continue;
        }
        // What the usage-limit card already says: the error line repeating it, and the carry-on card now inside it.
        if middle && crate::failed_turn_cards::said_by_the_limit_card(s, items, index) {
            continue;
        }
        let conversation=conversation.as_str();
        let key = format!("{conversation}/ledger-item-{index}");
        if matches!(item,ledger::Item::Plan {steps,..} if steps.is_empty()) {
            continue;
        }
        if let Some(&lines) = steps_after_quota.get(&index) {
            messages = messages.child(crate::failed_turn_cards::limit(s, items, index, &key, p).key(key));
            for line in lines {
                let held: Vec<ledger::Item> = line.items.iter().map(|&i| items[i].clone()).collect();
                messages = messages.child(agentline(None, group(&held,conversation,line.position,memory_mission)));
            }
            column_opened = true;
            continue;
        }
        // The turn in the order it happened: the steps lines of a run drawn where the run began (a message with nothing
        // on screen does not split it), and an item no piece holds -- that message, a row the host added after the run
        // ended (in the foot's files) -- not drawn on its own.
        if let Some(lines) = steps_at(index) {
            for line in lines {
                // Under the words, at their indent: a run's steps are part of the reply (Thread.tsx `item.type === 'steps'`).
                column_opened = true;
                let steps = kept_row(s, rows_version, "steps", line.items.first().copied().unwrap_or(index),
                    || !matches!(line.position,locust_core::steps_fold::GroupPosition::Live)
                        && line.items.iter().all(|&i| static_column_item(&items[i])), || {
                        let held: Vec<ledger::Item> = line.items.iter().map(|&i| items[i].clone()).collect();
                        group(&held,conversation,line.position,memory_mission)
                    });
                messages = messages.child(agentline(None, steps));
            }
            continue;
        }
        if !rows.drawn_alone(index) {
            continue;
        }
        let content = match item {
            ledger::Item::Handoff { from, to } => handoff_divider::view(Some(from), to, p).unwrap_or_else(col),
            ledger::Item::Trace(trace) => {
                // Thread.tsx TurnFoot: a finished turn closes with its files card above the totals, and the line need
                // not say how many files again. A turn still going has no foot.
                let start = items[..index].iter().rposition(starts_turn).map_or(0, |at| at + 1);
                let finished = !(running && !items[index + 1..].iter().any(starts_turn));
                // Thread.tsx `if (!item.finished) return null`: the foot is what the turn came to; a turn still going
                // has not come to it, so nothing of it is drawn and nothing moves in when it ends.
                if !finished {
                    continue;
                }
                // The foot lists the turn's changed files: a change that has to be looked up in the folder keeps it live.
                let settled=||items[start..index].iter().all(|item|!matches!(item,ledger::Item::Tool{..}) || static_column_item(item));
                kept_row(s, rows_version, "foot", index, settled, || super::thread_view::apart(|| {
                // A check fix is a turn of its own with no bubble: counted by bubbles, Undo here acted on another turn.
                let mission=metas.get(memory_next.saturating_sub(1)).map(|m|m.mission_id.as_str());
                let foot_scope=format!("{conversation}/foot/{index}");
                let foot=if let Some(authority)=file_scope(mission){crate::activity_drawers::turn_foot_card_beside(&items[start..index],p,s,&foot_scope,&authority)}
                    else{turn_foot_card(&items[start..index],p,s,&foot_scope,mission)};
                let file_count = locust_core::activity_entries::file_count(
                    &trace.changed_paths, if middle{foot_workspace(s)}else{file_scope(mission).and_then(|side|side.folder().map(|p|p.to_string_lossy().into_owned()))}.as_deref(),
                );
                let segments = trace.segments.iter().filter(|segment| finished_trace_has_segment(segment, foot.is_some()))
                    .map(|segment| {
                        let shown = if segment.key == "files" && file_count > 0 {
                            format!("{file_count} file{}", if file_count == 1 { "" } else { "s" })
                        } else {
                            segment.text.clone()
                        };
                        (segment, shown)
                    }).collect();
                // Thread.tsx:688: Copy is the literal last child when the finished turn replied.
                let copy = items[start..index].iter().rev().find_map(|item| match item {
                    ledger::Item::Assistant { text, .. } => {
                        let words = locust_core::protocol_tags::shown_text_shared(text);
                        (!words.trim().is_empty()).then(|| words.to_string())
                    }
                    _ => None,
                }).map(|reply| reply_actions::thread_copy_button(s, reply, p)
                    .key(format!("{conversation}/trace-copy/{index}")));
                let line = finished_turn_meta(&format!("{conversation}/trace/{index}"), segments, copy, p);
                let show_undo = foot.is_some();
                // shell.css:23099–23103: a reply's hover also reveals its following footer's Copy.
                let mut body = col().w_full().gap(8.0)
                    .hover_group_shared(format!("{conversation}/copy-turn/{index}")).hover_group_focus()
                    .children(foot).child(line);
                if middle && show_undo && let Some(undo) = mission.and_then(|m| crate::turn_undo::view(s, m, &format!("{conversation}/foot/{index}"), p)) {
                    body = body.child(undo);
                }
                // Thread.tsx:692–705: notices follow files, trace and Undo; informational regardless of level.
                body = body.children(finished_runtime_notices(&trace.notices, &format!("{conversation}/notice/{index}"), p));
                body
                }))
            }
            ledger::Item::CarryOn { conversation_id, from, why } => {
                if !middle{continue;}
                if crate::failed_turn_cards::carry_on_held_back(s, conversation_id) {
                    continue;
                }
                super::thread_view::apart(|| {
                let l = crate::look::controls::Look::of(p);
                // The reason beside one press for the agent Locust suggests; every other agent is behind "Choose
                // another agent".
                let body = if why == "plan" {
                    crate::failed_turn_cards::plan_carry_on(s, items, index, conversation_id, from, false, &key, p)
                } else {
                    let sentence = locust_core::carry_on::stopped_sentence(from, why);
                    crate::failed_turn_cards::carry_on_body(s, conversation_id, from, &sentence, true, &key, p)
                };
                crate::rerun_note::ruled(&l, col()).child(body)
                })
            }
            ledger::Item::User(body) => {
                let ui = user_index;
                user_index += 1;
                // `.lc-thread__column > .lc-bubble`: the bubble opens its turn the turn gap down, unless it is the
                // column's first child or sits right under a note (`.lc-thread__note + .lc-bubble`), which governs it.
                let first_in_column = !column_opened;
                let mut after_note = false;
                if ui > 0 {
                    if ui > hidden_turns {
                        messages = messages.children(cloud_readout(ui - 1));
                    }
                }
                let turn = memory_next.saturating_sub(1);
                if turn > first_shown { messages = emit_turn_peers(messages, turn - 1, false); }
                if turn > first_shown || !opened_here { messages = emit_turn_peers(messages, turn, true); }
                // The ui-th bubble's own turn: a fix turn Locust sent draws a line, not a bubble, so it is passed over.
                let at=person_turn_at(ui);
                let this_meta=at.and_then(|i|metas.get(i));
                if ui > hidden_turns {
                    if let Some(previous)=person_turn_at(ui-1).and_then(|at|metas.get(at)) {
                        messages = messages.children(call_at(Place::After(&previous.mission_id)));
                    }
                }
                if let Some(turn) = this_meta {
                    messages = messages.children(call_at(Place::Before(&turn.mission_id)));
                }
                let before_meta = at.and_then(|i| i.checked_sub(1)).and_then(|i|metas.get(i));
                if let Some(to_meta) = this_meta
                    && !stitched_handoffs.contains(to_meta.mission_id.as_str())
                    && let Some(div) = handoff_divider::view(before_meta, to_meta, p)
                {
                    messages = messages.child(div.key(format!("{key}-handoff")));
                }
                // Into the runtime's own terminal before its first turn there; back in Locust before the next of its own.
                if let Some(seam) = locust_core::conversation_turns::terminal_seam_before(
                    before_meta.and_then(locust_core::conversation_turns::in_terminal),
                    this_meta.and_then(locust_core::conversation_turns::in_terminal),
                ) {
                    // Brought in from a background run, it says so (TerminalDivider.tsx `from`).
                    let background = this_meta.is_some_and(|m| crate::terminal_divider::brought_in_from_background(s, &m.mission_id));
                    messages = messages.child(crate::terminal_divider::view_with(&seam, background, p).key(format!("{key}-terminal-seam")));
                }
                // An edit this turn began, or one that touched it, says so above it (0.498).
                if middle
                    && let Some(meta)=this_meta
                    && let Some(note) = crate::edit_message::note_above(s, meta, p)
                {
                    after_note = true;
                    messages = messages.child(note);
                }
                if group_joins.iter().any(|j|j.before_turn==turn)||group_leavings.iter().any(|j|j.before_turn==turn){
                    after_note=true;
                }
                messages = emit_group_lines_at(
                    messages,
                    &group_joins,
                    &group_leavings,
                    active_group_id.as_deref(),
                    |bt| bt == turn,
                    p,
                    s,
                );
                // Where this turn began, said where it begins (Thread.tsx): beside the time marker that opens it, above
                // the work it explains, in the note register -- never at the end, where live and pending things are.
                if middle && let Some(note) = this_meta.and_then(|meta| cold_start_note(s, items, meta, at, p)) {
                    after_note = true;
                    messages = messages.child(note);
                }
                if this_meta.is_some_and(|m| locust_core::conversation_turns::turn_line(m).is_none()) { continue; }
                let hit = middle && s.prompt_rail.hit_key.as_deref() == Some(key.as_str());
                // Notes on a diff came as one block after the person's words: the bubble shows the words, the notes go under it.
                // Attached files came in the prompt preamble (Thread.tsx:1485–1557, shell.css:1126–1168): the bubble shows
                // only the person's words, and each file sits right-aligned underneath as `.lc-sentfile`.
                let kind = this_meta.and_then(|m| m.started_by_kind.as_deref());
                let body = if kind.is_none() { locust_core::conversation_turns::tagged_words(body) } else { body };
                let (body_without_files, sent_files) = if matches!(kind, None | Some("routine" | "room")) {
                    locust_core::attachments::split_attachments(body)
                } else {
                    (body.to_owned(), Vec::new())
                };
                let (own_words, sent_notes) = locust_core::diff_notes::split_diff_notes(&body_without_files);
                // Thread.tsx:1495: no inline Edit button when the message carried attached files.
                let edit = if middle && sent_files.is_empty() {
                    crate::edit_message::edit_control(s, ui, &own_words, !sent_notes.is_empty(), p)
                } else {
                    None
                };
                let turn_edited:Option<&[locust_core::changes::File]>=snapshot.and_then(|snap|{
                    let meta=this_meta?;
                    snap.turn_edits.get(&meta.mission_id)?.as_deref()
                });
                let layout_track = move |s: &mut State, r: [f32; 4], tx: &mut Tx| {
                    if !middle {tx.live_only();return;}
                    // Only the rail reads these places.
                    tx.only_arrived();
                    let rel_top = r[1] - s.prompt_rail.column_rect[1];
                    if !s.prompt_rail.set_top(ui, rel_top) {
                        tx.live_only();
                    }
                };
                let bubble_row = super::thread_view::apart(|| if own_words.trim().is_empty() && (!sent_notes.is_empty() || !sent_files.is_empty()) {
                    None
                } else {
                    // `.lc-bubble` is set in `--lc-text-said`, which grows with the reply size, on the body's leading.
                    let words = pull_request_chip::linked_words_with_states(s, &own_words, type_::prose(&s.settings_panel.settings.reply_size), p);
                    // Thread.tsx:1505–1529: the pencil belongs to this bubble, even though
                    // shell.css:972–995 draws it outside the left edge and out of flow.
                    let mut bubble = if let Some(edit) = edit {
                        let space = crate::look::controls::Look::of(p).t.px("space-3");
                        row().shrink().hover_group_focus()
                            .child(words)
                            .child(row().key("earlier-message-pencil-pocket")
                                .pin(Some(-crate::edit_message::PENCIL_BOX - space), Some(0.0), None, Some(0.0))
                                .w(crate::edit_message::PENCIL_BOX + space).center_y().child(edit))
                    } else {
                        words
                    };
                    bubble = bubble.key(if middle{format!("{key}-person-bubble")}else{format!("beside-asked-{index}")}).py(12.0)
                    .px(16.0)
                    .radius(crate::look::shape::MESSAGES_MESSAGE_COLUMN_CORNER)
                    .fill(p.your_bubble);
                    // `.lc-bubble.is-railhit` and `::highlight(lc-promptrail)` (shell.css:7082-7083): the message jumped to
                    // from the rail has its words marked, and its left edge lit by a shadow that keeps to its corners.
                    let mut edge = None;
                    if hit {
                        let l = crate::look::controls::Look::of(p);
                        let corner = crate::look::shape::MESSAGES_MESSAGE_COLUMN_CORNER;
                        bubble = bubble.fill(Color::TRANSPARENT).mark_text(l.c("find-now"), l.c("find-now-text"));
                        // PromptRail.tsx:36–39 removes the class/highlight, not a fading decoration.
                        edge = Some(el().key(format!("{key}-rail-hit")).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .transition(rune::Transition::none()).instant_changes()
                            .clip_rounded(corner).fill(l.c("find-now"))
                            .child(el().pin(Some(3.0), Some(0.0), Some(-3.0), Some(0.0)).radius(corner).fill(p.your_bubble)));
                    }
                    Some(
                        row()
                            .w_full()
                            .justify_end()
                            .on_layout_tx(layout_track)
                            .child(row().w_frac(BUBBLE_MAX).justify_end().child(row().shrink().children(edge).child(bubble))),
                    )
                });
                let bubble_row = if sent_notes.is_empty() {
                    bubble_row
                } else { super::thread_view::apart(|| {
                    let folder=if middle{selected_conversation(s).and_then(|(t,_)|t.folder.clone())}else{file_scope(this_meta.map(|m|m.mission_id.as_str())).and_then(|side|side.folder().map(|p|p.to_string_lossy().into_owned()))};
                    let notes_row = if !middle{col()}else{row().w_full().justify_end().child(
                        row()
                            .w_frac(0.7)
                            .justify_end()
                            .child(crate::diff_notes_ui::sent_notes(
                                &sent_notes,
                                turn_edited,
                                folder.as_deref(),
                                p,
                            )),
                    )};
                    Some(match bubble_row {
                        Some(b) => col().w_full().gap(6.0).child(b).child(notes_row),
                        None => col().w_full().on_layout_tx(layout_track).child(notes_row),
                    })
                })};
                let bubble_row = if sent_files.is_empty() {
                    bubble_row.expect("empty notes and attachments always have a bubble")
                } else {
                    let files_row = if let Some(authority)=file_scope(this_meta.map(|m|m.mission_id.as_str())){
                        sent_files_row_beside(s,&sent_files,&key,p,&authority)
                    }else{sent_files_row(s,&sent_files,&key,p)};
                    match bubble_row {
                        Some(b) => col().w_full().gap(COLUMN_GAP).child(b).child(files_row),
                        None => col().w_full().on_layout_tx(layout_track).child(files_row),
                    }
                };
                let bubble_row = if let Some(place) = this_meta.and_then(|m| cloud_places.get(&m.mission_id)) {
                    col().w_full().gap(8.0).child(bubble_row).child(cloud_marker(place, p))
                } else {
                    bubble_row
                };
                bubble_row.mt(turn_gap_above(first_in_column, after_note))
            }
            ledger::Item::SaidMidTurn { text: said, from, app } => said_mid_turn(said, from, app.as_deref(), s, p),
            ledger::Item::Assistant {
                item_id,
                text: body,
                r#final,
            } => {
                let finished = *r#final || !running;
                // Only a turn's last finished message becomes the card; an earlier one keeps its question as words.
                let spoke_again = body.contains("<locust-ask")
                    && items[index + 1..]
                        .iter()
                        .take_while(|item| !matches!(item, ledger::Item::User(_) | ledger::Item::CheckFix { .. }))
                        .any(|item| matches!(item, ledger::Item::Assistant { r#final: true, text, .. } if !text.trim().is_empty()));
                let shown: std::rc::Rc<str> = if spoke_again {
                    locust_core::protocol_tags::shown_text_question_kept(body).into()
                } else {
                    locust_core::protocol_tags::shown_text_shared(body)
                };
                let files = if finished {
                    locust_core::protocol_tags::parse_file_blocks(body)
                } else {
                    Vec::new()
                };
                let refused = if finished {
                    locust_core::protocol_tags::refused_file_lines(body)
                } else {
                    Vec::new()
                };
                let steps = if finished {
                    locust_core::protocol_tags::parse_next_steps(body)
                } else {
                    Vec::new()
                };
                if shown.is_empty()
                    && files.is_empty()
                    && refused.is_empty()
                    && steps.is_empty()
                {
                    continue;
                }
                let scope = format!("{conversation}-{index}-{item_id}");
                // One face per run of speech, beside the words and with no name (Thread.tsx `face(index)`).
                let face = (!locust_core::speech_runs::continues_speech(items, index, said)).then(|| face_for(&key));
                let mut msg = col().w_full().gap(8.0);
                let after = &items[index + 1..];
                let active_reply = running && index >= last_turn_start;
                let foot_index = if active_reply { None } else {
                    after.iter().take_while(|item| !ends_turn(item))
                        .position(|item| matches!(item, ledger::Item::Trace(_))).map(|at| index + 1 + at)
                };
                if !shown.is_empty() { msg = kept_row(s, rows_version, "reply", index, || static_column_item(item), || super::thread_view::apart(|| {
                    // Thread.tsx:327–343: the trace owns Copy for the turn, with no second one under its reply.
                    let foot_takes_copy = foot_index.is_some();
                    let newest = last_speech == Some(index);
                    let live = locust_core::thread_view::streaming(*r#final, running);
                    // Read in the colours of the client that wrote this turn, not the one picked for the next.
                    let wrote=&p.for_client(memory_current.and_then(|at|metas.get(at)).map_or("",|meta|meta.runtime.as_str()));
                    let reply=if let Some(authority)=file_scope(memory_mission){reply_actions::reply_beside(s,&shown,live,wrote,&authority)}
                        else{reply_actions::reply_in_thread(s,&shown,live,false,wrote)};
                    let reply = if !active_reply && !foot_takes_copy && (newest || turn_ends.contains(&index)) {
                        reply_actions::with_thread_copy(reply, s, &shown, &scope, newest, p)
                    } else {
                        reply
                    };
                    let ask_scope = scope.clone();
                    let reply_box = col()
                        .w_full()
                        .selection_group(true)
                        .on_selection_change(move |s: &mut State, change, _tx| {
                            if !middle{return;}
                            if change.cleared() || change.dragging() {
                                if s.selection_ask.as_ref().is_some_and(|a| a.scope == ask_scope) {
                                    s.selection_ask = None;
                                }
                            } else if let Some(sel) = change.selection() {
                                if !sel.text().trim().is_empty() {
                                    s.selection_ask_rect = None;
                                    s.selection_ask = Some(crate::side_chat::SelectionAskState {
                                        scope: ask_scope.clone(),
                                        text: sel.text().to_owned(),
                                    });
                                }
                            }
                        })
                        .child(reply);
                    // SelectionAsk.tsx:73 dismisses the offer as soon as its
                    // reply moves with scroll. Watch only the chosen reply while
                    // the offer exists; ordinary thread scrolling still has no
                    // extra layout handlers on all the other replies.
                    let reply_box = if middle && s.selection_ask.as_ref().is_some_and(|a| a.scope == scope) {
                        let scope = scope.clone();
                        reply_box.on_layout_tx(move |s: &mut State, r, tx| {
                            if s.selection_ask.as_ref().is_none_or(|a| a.scope != scope) {
                                tx.live_only();
                                return;
                            }
                            // Compare within the owning transcript, not the window. Another
                            // pane or an ancestor may move the transcript as a whole.
                            let r = [r[0] - s.prompt_rail.viewport_rect[0],
                                r[1] - s.prompt_rail.viewport_rect[1], r[2], r[3]];
                            if let Some(was) = s.selection_ask_rect
                                && (0..4).any(|i| (was[i] - r[i]).abs() > 0.5)
                            {
                                s.selection_ask = None;
                                s.selection_ask_rect = None;
                            } else {
                                s.selection_ask_rect = Some(r);
                                tx.live_only();
                            }
                        })
                    } else {
                        reply_box
                    };
                    msg.child(reply_box)
                })); }
                // Thread.tsx:436–467: the files it handed over and the tasks it suggests are each a row of their own under
                // the reply, at its indent, the column's gap apart; a reply's own row is as tall as its face at least.
                let mut rows = Vec::new();
                if !shown.is_empty() {
                    rows.push(agentline(face, msg));
                }
                if let Some(files_el) = if let Some(authority)=side.map(|(beside,_)|crate::beside::BesideFiles::drawn(s,beside,memory_mission)){
                    handed_files::view_beside(s,&files,&refused,&scope,p,&authority)
                }else{handed_files::view(s,&files,&refused,&scope,p)} {
                    rows.push(agentline(None, files_el));
                }
                let can_here = !running
                    && s.flight.is_none()
                    && !s.sending.is_pending()
                    && s.pending_approvals.is_empty();
                // Thread.tsx:1853 passes no `nextSteps` while a turn is running: the cards come once it is over.
                if middle && !running && let Some(steps_el) = next_steps::view(s, &steps, &scope, can_here, p) {
                    rows.push(agentline(None, steps_el));
                }
                let line = col().w_full().gap(COLUMN_GAP).children(rows);
                match foot_index {
                    Some(foot) => line.hover_group_shared(format!("{conversation}/copy-turn/{foot}")),
                    None => line,
                }
            }
            // A turn that only planned (`touchedNothing`): its plan is the answer, a numbered list; with any step in the
            // turn the plan is a record of work and keeps its outcomes card (a-plan-shows-what-happened-to-it). Either
            // way it is said beside the face, as a reply is (Thread.tsx `item.type === 'plan'`, `face(index)`).
            ledger::Item::Plan { steps, .. } if plan_is_the_answer(items, index) => match plan_answer(steps, &key, p) {
                Some(list) => agentline((!locust_core::speech_runs::continues_speech(items, index, said)).then(|| face_for(&key)), list),
                None => col(),
            },
            ledger::Item::Plan { .. } => {
                let mut card=thread_item(item,conversation,memory_mission);
                if let Some((_, watch)) = full_plan.as_ref().filter(|(at, _)| *at == index) {
                    let watch = watch.clone();
                    card = card.key("live-whole-plan").on_layout_tx(move |s: &mut State, rect, tx| {
                        let was_visible = full_plan_visible(s, &watch);
                        s.prompt_rail.live_plan_rect = Some((watch.clone(), rect));
                        if full_plan_visible(s, &watch) == was_visible { tx.live_only(); }
                    });
                }
                agentline(
                    (!locust_core::speech_runs::continues_speech(items, index, said)).then(|| face_for(&key)),
                    card,
                )
            }
            // Steps sit under the words, at their indent: they are part of the reply (Thread.tsx `item.type === 'steps'`).
            ledger::Item::Tool { .. }
            | ledger::Item::Thought { .. } => agentline(None,kept_row(s, rows_version, "step", index, || static_column_item(item),
                || thread_item(item,conversation,memory_mission))),
            // A stopped run's receipt: what this turn's record says finished, was cut off, or never started.
            ledger::Item::Note { level, text: body } if level.is_empty() && body == "Stopped" => {
                let from_user = items[..index].iter().rposition(|i| matches!(i, ledger::Item::User(_))).map_or(0, |at| at + 1);
                let snapshot=snapshot;
                let timing = snapshot.and_then(|snap| snap.timings.iter().enumerate().rev().find(|(_, time)| time.before_item <= index));
                let from = timing.map_or(from_user, |(_, time)| from_user.max(time.before_item));
                // A route switch can be stitched into one person's message. For separate
                // turns, use the metadata at the record boundary, not the teammate's current default.
                let meta = snapshot.and_then(|snap| {
                    if snap.timings.len() == snap.turn_metas.len() && let Some((at, _)) = timing {
                        return snap.turn_metas.get(at);
                    }
                    items[from_user..index].iter().rev().find_map(|item| {
                        if let ledger::Item::Handoff { to, .. } = item { Some(to.as_ref()) } else { None }
                    }).or_else(|| user_index.checked_sub(1)
                        .and_then(|ui| {
                            if middle || snap.person_turn_indices.is_some() {
                                person_turn_at(ui)
                            } else {
                                stopped_person_turns.get_or_init(|| snap.person_turns()).get(ui).copied()
                            }
                        })
                        .and_then(|at| snap.turn_metas.get(at)))
                });
                let teammate=owner;
                let runtime = meta.map(|m| m.runtime.as_str()).filter(|runtime| !runtime.is_empty())
                    .or_else(|| teammate.and_then(|t| t.runtime.as_deref())).unwrap_or("");
                let folder = meta.and_then(|m| m.cwd.as_deref())
                    .or_else(|| teammate.and_then(|t| t.folder.as_deref()));
                let mut summary = locust_core::cancellation::summary(&items[from..index], runtime, folder);
                summary.in_codex_cloud = meta.is_some_and(|m| m.codex_cloud);
                let last_stop = !items[index + 1..].iter().any(|i| matches!(i, ledger::Item::Note { text, .. } if text == "Stopped"));
                let by_person = middle && last_stop && snapshot.is_some_and(|snap| s.stopped_by_you.contains(&snap.tip));
                // A continued route can hide the intervening User item. Use
                // the record boundary too (Thread.tsx:1738–1771,1963).
                let is_recorded_tip = timing.is_none_or(|(at, _)| snapshot.is_some_and(|snap| at + 1 == snap.timings.len()));
                let newest = is_recorded_tip && !items[index + 1..].iter().any(starts_turn);
                if !newest {
                    // Thread.tsx:1738–1771 draws no receipt for an earlier turn; only the short
                    // note if it stopped before speaking.
                    if !locust_core::sent_again::stopped_before_saying(&items[from..=index]) {
                        continue;
                    }
                    thread_note(locust_core::sent_again::STOPPED_BEFORE_IT_REPLIED,p).key(format!("{key}-stopped-before-it-replied"))
                } else {
                    // The time of the turn's last event, as Electron's stoppedAt reads it from the record.
                    let stopped_at = timing.and_then(|(_, time)| time.last_at.as_deref()).map(locust_core::time_marker::clock_time).filter(|at| at != "--:--");
                    let receipt = super::thread_view::apart(|| {
                    let card = crate::cancellation_card::card(&summary, by_person, stopped_at.as_deref(), p);
                    match (middle && !running && locust_core::cancellation::stopped_before_any_tool(&summary))
                        // The run's own prompt (App.tsx:10742-10750). The words as drawn are shortened, have secrets
                        // blanked, and after a check fix are another turn's.
                        .then(|| meta.filter(|m| m.continues_reason.as_deref() != Some("route-switch"))
                            .map(|m| m.prompt.clone())
                            .filter(|prompt| !prompt.trim().is_empty())
                            .or_else(|| items[..from].iter().rev().find_map(|i| if let ledger::Item::User(words) = i { Some(words.clone()) } else { None })))
                        .flatten()
                    {
                        Some(words) => col().w_full().gap(12.0).child(card).child(send_again_row(s, words, summary.tools_reported_when_done, p)),
                        None => card,
                    }
                    });
                    stopped_receipt = Some(receipt.key(key));
                    continue;
                }
            }
            // A limit the run ended on is Electron's red card; a notice with a level is its line in its colour, never
            // "error: ..." (Thread.tsx `limit`, DiagnosticLine; live hour 1, faults 15-16).
            ledger::Item::Limit { text, .. } if !middle => crate::failed_turn_cards::diagnostic("warning",text,p),
            ledger::Item::Limit { .. } => super::thread_view::apart(|| crate::failed_turn_cards::limit(s, items, index, &key, p)),
            // Thread.tsx:1972: the runtime's words about a refused tool are folded under the offer instead.
            ledger::Item::Note { .. } if refused_note == Some(index) => continue,
            // Thread.tsx:2050-2057: a failure on Locust's own side is a card of its own; the agent's last word is a line.
            ledger::Item::Note { text: body, .. } if crate::failed_turn_cards::ended_the_run(s, items, index) => super::thread_view::apart(||
                crate::failed_turn_cards::could_not_continue(
                    body, if busy_note == Some(index) { crate::free_offer::busy_press(s, p) } else { None }, p)),
            ledger::Item::Note { level, text: body } if !level.is_empty() => super::thread_view::apart(|| crate::failed_turn_cards::diagnostic_with(
                level, crate::failed_turn_cards::without_the_limits_advice(s, items, index, body),
                if busy_note == Some(index) { crate::free_offer::busy_press(s, p) } else { None }, p)),
            ledger::Item::Note { text: body, .. } => super::thread_view::apart(|| text(body.clone())
                .font(type_::LABEL)
                .color(p.muted)
                .w_full()
                .wrap_anywhere()
                .selectable(true)),
            ledger::Item::CheckFix {
                command,
                fix,
                of,
                prompt,
            } => {
                let teammate_name = (!name.trim().is_empty() && name != "Locust").then_some(name);
                let turn = memory_next.saturating_sub(1);
                if turn > first_shown { messages = emit_turn_peers(messages, turn - 1, false); }
                if turn > first_shown || !opened_here { messages = emit_turn_peers(messages, turn, true); }
                messages = emit_group_lines_at(messages, &group_joins, &group_leavings, active_group_id.as_deref(), |bt| bt == turn, p, s);
                edit_check_card::check_fix_line(
                    command,
                    *fix,
                    *of,
                    prompt,
                    teammate_name,
                    p,
                    s,
                    &key,
                )
                // shell.css:10500–10506 gives automatic check-fix turns the
                // inter-turn gap, but not if first in the thread column.
                .mt(turn_gap_above(!column_opened && !time_marker_painted, false))
            }
            ledger::Item::EditCheck {
                mission_id,
                command,
                outcome,
                new_lines,
                unchanged,
                first,
                fix,
            } => {
                let is_tip=middle&&snapshot.is_some_and(|snap|snap.tip==*mission_id);
                let teammate_name = (!name.trim().is_empty() && name != "Locust").then_some(name);
                edit_check_card::card(
                    mission_id,
                    command,
                    *outcome,
                    new_lines,
                    *unchanged,
                    *first,
                    *fix,
                    is_tip,
                    teammate_name,
                    p,
                    s,
                )
            }
        };
        column_opened = true;
        let content = content.key(key);
        if middle && matches!(item, ledger::Item::CarryOn { .. }) && crate::failed_turn_cards::carry_after_foot(s, items, index) {
            // Thread.tsx:2120–2132 puts its (separate) carry-on after the
            // finished turn, not between the limit and that turn's files.
            historical_carry = Some(content);
        } else {
            messages = messages.child(content);
            if matches!(item, ledger::Item::Trace(_)) {
                messages = messages.children(historical_carry.take());
            }
        }
        }
        (messages,ColumnBorder{column_opened,time_marker_painted,user_index,memory_next,memory_current},
            stopped_receipt,historical_carry)
    };
    // Append both ranges to the exact same column, with no wrapper or
    // new key. Earlier ordinary rows carry only Border into the tail.
    let (messages,border,stopped,carry)=if cut==0{(messages,initial,None,None)}else{
        let draw=|rows_version| {
            #[cfg(test)]
            s.view_memo.prefix_rows.set(s.view_memo.prefix_rows.get()+cut);
            super::thread_view::apart(||draw_rows(messages,&order[..cut],initial,None,None,rows_version))
        };
        let held=prefix_version.filter(|_|running
            && matches!(items.get(last_turn_start),Some(ledger::Item::User(_)))
            && matches!(items.get(last_turn_start.saturating_sub(1)),Some(ledger::Item::Trace(_)))
            && full_plan.as_ref().is_none_or(|(at,_)|*at>=last_turn_start));
        if let Some(version)=held {
            let version=rune::memo::digest(&("finished-thread-prefix",version,first_item,last_turn_start,cut));
            if s.view_memo.column_eligible(version,||items[first_item..last_turn_start].iter().all(static_column_item)) {
                s.view_memo.finished_prefix(version,||draw(None))
            }else {draw(rows_version)}
        } else {draw(rows_version)}
    };
    // The split predicate refuses a historical CarryOn/Stopped receipt.
    // If a future builder nonetheless defers an element, pass it along
    // rather than panic or drop it; finished_prefix never retains it.
    #[cfg(test)]
    if cut>0 {s.view_memo.tail_rows.set(s.view_memo.tail_rows.get()+order.len()-cut);}
    let (mut messages,border,stopped_receipt,historical_carry)=super::thread_view::apart(||draw_rows(messages,&order[cut..],border,stopped,carry,rows_version));
    let user_index=border.user_index;
    let memory_mission=border.memory_current.and_then(|at|metas.get(at)).map(|meta|meta.mission_id.as_str());
    messages = messages.children(historical_carry);
    if user_index > hidden_turns && !running {
        messages = messages.children(cloud_readout(user_index - 1));
    }
    messages = emit_turn_peers(messages, border.memory_next.saturating_sub(1), false);
    if !running {
        messages = messages.children(memory_receipt(memory_mission));
    }
    messages = emit_group_lines_at(
        messages,
        &group_joins,
        &group_leavings,
        active_group_id.as_deref(),
        |bt| bt >= border.memory_next,
        p,
        s,
    );
    if let Some(turn)=metas.last() {
        messages = messages.children(call_at(Place::After(&turn.mission_id)));
    }
    messages = messages.children(call_at(Place::End));
    if middle {
    messages = messages.children(peer_thread::live_relay_rows(s, p));
    messages = messages.children(crate::failed_turn_cards::persistence_card(s, p));
    if let Some(pane) = &s.ledger
        && !pane.snapshot.tip.is_empty()
        && let Some(command) = s.running_checks.get(&pane.snapshot.tip)
    {
        messages = messages.child(edit_check_card::running_card(command, p));
    }
    if let Some(card) = recovery_card::card(s, p) {
        messages = messages.child(card);
    }
    if let Some(card) = decision_card::card(s, p) {
        messages = messages.child(card);
    }
    if let Some(card) = crate::instructions_card::card(s, p) {
        messages = messages.child(card);
    }
    if let Some(card) = crate::key_card::card(s, p) {
        messages = messages.child(card);
    }
    }
    let mut shown_plan = None;
    if let Some(live) = running_live {
        let now = s.scene_live_now_ms.unwrap_or_else(wall_now_ms);
        let elapsed = chrono::DateTime::parse_from_rfc3339(&live.started_at).ok()
            .map(|at| (now - at.timestamp_millis()).max(0) as u64);
        let track_live_paint=middle&&s.view_memo.drew_live_register(elapsed.is_some());
        // PRESSING STOP SAYS SO AT ONCE (REVIEW-ui-changes-2026-11-26.md change 7, Colin's yes 26 Nov). Electron only dims
        // the Stop button (Composer.tsx:2315-2333) and its live line goes on saying what it was doing, orb turning, until
        // the agent answers, which can take seconds; here the line says "Stopping…" and stands still until it does.
        let stopping=middle&&(s.stopping.is_pending()||s.stopping_receipt_pending);
        let words = if stopping { "Stopping\u{2026}".to_owned() } else { match (&live.action, live.register.as_str()) {
            // What the step under way is doing, in words: "Running npm test", the plan's "Step 2" (live-step `action`).
            (Some(action), _) => action.clone(),
            (None, "connector") => format!("Using a connector · {}", live.label),
            (None, "tool") => format!("Using a tool · {}", live.label),
            // The live word, with its one ellipsis (sweepText): "Working…".
            (None, _) => locust_core::thread_view::sweep_text(&live.label),
        } };
        let headline = live.detail.as_ref().map_or_else(|| words.clone(), |d| format!("{words} · {d}"));
        // Beside the browser the column is ~418px (the-thread-beside-the-browser-keeps-its-parts-whole, 0.867): the
        // words give way to their ellipsis, and the plan's "step 2 of 3" and the time stay whole after them
        // (lc-livestep__label `min-width: 0; overflow: hidden`, lc-livestep__peek `flex: none`).
        // `.lc-livestep` (shell.css:10052): one row, its parts `--lc-space-4` (8) apart: the face, the orb and word, the
        // clock, the quiet note, the plan's step.
        let tokens = crate::look::controls::Look::of(p).t;
        // In ThreadItems.tsx:1143–1171 the orb and word share the register:
        // its space-3 gap (shell.css:10123–10129) plus the orb's 6px margin
        // (:21743–21748). This Rune row already contributes its outer gap.
        let orb_margin = 2.0 * tokens.px("space-3") - LIVE_GAP;
        // The external-start marker and the first recorded items can insert siblings
        // above the provisional line. Keep its identity as those items arrive.
        let mut line = row().key(if middle{"thread-live-line"}else{"beside-live"}).w_full().center_y().gap(LIVE_GAP)
            // .lc-livestep (shell.css:10043–10047) pads the face, action
            // and caption together, whether the whole plan is in sight or not.
            .py(crate::look::controls::Look::of(p).t.px("space-3"))
            .child(live_thread_face_for(s,&live,p,owner,!middle))
            // The same live projection supplies the register, words and orb.
            .children(crate::look::orb::view(
                if middle{"live-step-orb".into()}else{format!("{conversation}/live-step-orb")}, live.orb, crate::look::orb::Surface::Live, s, p.dark,
            ).map(|orb| orb.mr(orb_margin)))
            // The headline is the label's hover title too, for a row that ellipsizes (lc-livestep__label's `title`).
            // The word sweeps (`.lc-sweep`): a painted word with a highlight passing over it, so it is never stale text.
            .child(watch_live_paint(
                crate::working_shimmer::live_word(&words, s.frame_clock, p.muted, crate::look::controls::Look::of(p).c("text-name"), s.reduced_motion.get() || stopping, &s.peaks)
                    .key("live-step-label").shrink().truncate().help(headline),
                track_live_paint, |s| &mut s.live_word_on_screen,
            ));
        // ThreadItems.tsx:1233; shell.css:10157–10164: the duration is its own text
        // after the generated dot and space, with no flex gap inside the caption.
        if let Some(ms) = elapsed {
            line = line.child(watch_live_paint(
                row().key("live-step-clock").center_y().shrink_weight(0.0)
                    .child(live_rail_dot("live-step-time-dot", p.muted))
                    .child(live_rail_text(live_clock(ms), p.muted).key("live-step-time")),
                track_live_paint, |s| &mut s.live_clock_on_screen,
            ));
        }
        // ThreadItems.tsx:1239–1247; shell.css:10167–10180: the quiet caption
        // puts the font-inheriting link exactly one space-2 after its own text.
        if middle && !stopping && let Some(mins) = quiet_minutes(s, &live, now) {
            let amber = crate::look::controls::Look::of(p).c("amber-text");
            line = line.child(
                row().key("live-step-quiet").center_y().shrink_weight(0.0)
                    .child(live_rail_dot("live-step-quiet-dot", amber))
                    .child(live_rail_text(format!("no word for {mins} min"), amber).key("live-step-quiet-note"))
                    .child(live_rail_text("Stop", amber).key("live-step-quiet-stop").ml(STOP_GAP)
                        .spans(vec![rune::Span::new(0, 4).underline(amber)])
                        .role("button").label("Stop").focusable(true)
                        .on_press(stop)),
            );
        }
        if let Some(step) = &live.detail {
            let look = crate::look::controls::Look::of(p);
            // ThreadItems.tsx:1139: "step N of M" with the turn's plan is the plan's control (`peek`, PlanPeek); any other
            // aside is the line's note (`rest`, `.lc-livestep__note .lc-livestep__meta`).
            if middle && !stopping && let Some(steps) = live.plan.as_deref().filter(|steps| !steps.is_empty()) {
                let state_key = live_plan_key(s, &live);
                let tracked = full_plan.as_ref().map(|(_, key)| key.clone());
                if tracked.as_deref().is_some_and(|key| full_plan_visible(s, key)) {
                    messages = messages.child(line.child(plain_plan_step(step, p)));
                } else {
                    let open = s.activity_open.get(&state_key).copied().unwrap_or(false);
                    let toggle_key = state_key.clone();
                    let hover_key = state_key.clone();
                    let hover_plan = tracked.clone();
                    line = line.child(plan_peek(step, open, &look, p)
                        .on_hover_change(move |s: &mut State, over, tx| plan_peek_hover(s, &hover_key, hover_plan.as_deref(), false, over, tx))
                        .on_press(move |s: &mut State| {
                            if s.stopping.is_pending()
                                || !live_for_thread(s).is_some_and(|live| live_plan_key(s, &live) == toggle_key
                                    && live.plan.as_ref().is_some_and(|steps| !steps.is_empty()))
                                || tracked.as_deref().is_some_and(|key| full_plan_visible(s, key))
                            {
                                return;
                            }
                            if let Some(hover) = &mut s.plan_peek_hover
                                && hover.key == toggle_key
                            { hover.deadline = None; }
                            if s.activity_open.remove(&toggle_key).is_none() {
                                s.activity_open.insert(toggle_key.clone(), true);
                            }
                        }));
                    shown_plan = Some(state_key.clone());
                    // Keep the live line (and its button) in the same keyed
                    // parent across open/closed. A hover-driven remount would
                    // manufacture a leave of the button which opened the card.
                    let mut wrap = col().key(format!("live-plan-wrap/{state_key}")).w_full().gap(4.0).child(line);
                    if open {
                        let card_key = state_key.clone();
                        wrap = wrap
                            .child(crate::window_glass::frosted_surface(s, p.dark, live_plan_card(steps, &look)
                                .on_hover_change(move |s: &mut State, over, tx| plan_peek_hover(s, &card_key, None, true, over, tx))))
                            .modal(true, move |s: &mut State| {
                                s.activity_open.remove(&state_key);
                                s.plan_peek_hover = None;
                            });
                    }
                    messages = messages.child(wrap);
                }
            } else if let Some((beside,_))=side
                && let Some(steps)=live.plan.as_deref().filter(|steps|!steps.is_empty()) {
                let address=crate::beside::BesideFiles::drawn(s,beside,metas.last().map(|meta|meta.mission_id.as_str()));
                let state_key=format!("{conversation}/live-plan/{}",live.started_at);
                let open=s.activity_open.get(&state_key).copied().unwrap_or(false);
                let toggle=state_key.clone();
                let started_at=live.started_at.clone();
                line=line.child(plan_peek(step,open,&look,p).on_press(move|s:&mut State|{
                    if address.active(s) && s.beside.as_ref().is_some_and(|b| b.running && b.live.as_ref().is_some_and(|live|live.started_at==started_at&&live.plan.as_ref().is_some_and(|steps|!steps.is_empty()))){
                        if s.activity_open.remove(&toggle).is_none(){s.activity_open.insert(toggle.clone(),true);}
                    }
                }));
                let mut wrap=col().key(format!("live-plan-wrap/{state_key}")).w_full().gap(4.0).child(line);
                if open{wrap=wrap.child(crate::window_glass::frosted_surface(s,p.dark,live_plan_card(steps,&look)));}
                messages=messages.child(wrap);
            } else {
                // `.lc-livestep__note` takes the row's gap back (`margin-left: calc(-1 * var(--lc-space-4))`) and its
                // `.lc-livestep__meta` gives it again (`margin-left: var(--lc-space-4)`): the note sits one gap after the
                // clock, in the rail's mono caption (`.lc-rail__meta`), led by `::before { content: '· ' }`.
                messages = messages.child(line.child(text(format!("· {step}")).key("live-step-peek").font(RAIL_META).color(p.muted)));
            }
        } else {
            messages = messages.child(line);
        }
    }
    if middle&&(s.activity_open.keys().any(|key| key.starts_with("live-plan/") && Some(key) != shown_plan.as_ref())
        || s.plan_peek_hover.as_ref().is_some_and(|hover| Some(&hover.key) != shown_plan.as_ref())) {
        // Rune's layout observer reports only changed rectangles. Mount a keyed
        // observer only when a previous plan disappeared, so even a fixed viewport
        // clears its stale disclosure without inspecting the map on every layout.
        let life = format!("reap-live-plan/{}", shown_plan.as_deref().unwrap_or("none"));
        messages = messages.child(el().key(life).absolute(0.0, 0.0).size(1.0, 1.0)
            .on_layout_tx(move |s: &mut State, _, _| {
                s.activity_open.retain(|key, _| !key.starts_with("live-plan/") || Some(key) == shown_plan.as_ref());
                if s.plan_peek_hover.as_ref().is_some_and(|hover| Some(&hover.key) != shown_plan.as_ref()) {
                    s.plan_peek_hover = None;
                }
            }));
    }
    if let Some((beside,_))=side {
        let problem=beside.problem.as_deref().filter(|error|!locust_core::thread_view::error_already_shown(items,error));
        return messages.children(stopped_receipt).children(problem.map(|error|text(error.to_owned()).key("beside-problem")
            .font(crate::look::controls::Look::of(p).ty.body).color(crate::look::controls::Look::of(p).c("red-text")).role("alert").wrap_anywhere()));
    }
    let has_stopped_receipt = stopped_receipt.is_some();
    messages = failed_turn_rows(messages, items, s, p, has_stopped_receipt);
    // Thread.tsx:1918–1926 maps only actual approvals. An empty child consumes
    // the column's flex gap (shell.css:741–747) and raises the entire thread
    // above the bottom inset when opening a long saved transcript.
    messages
        .children(crate::approval_card::cards(s, p))
        // Thread.tsx:1926–1975 places the receipt after the current turn's
        // memories, calls, notices and approvals, not at its cancel log row.
        .children(stopped_receipt)
        // Thread.tsx:2193–2207 closes a restored stopped turn with its
        // saved-record note and Details, after the standing stopped receipt.
        .children(has_stopped_receipt.then(|| recorded_turn_details(items, s, p)).into_iter().flatten())
        .on_layout_tx(|s: &mut State, r, tx| {
            let resized = (s.prompt_rail.column_rect[2] - r[2]).abs() > 0.5
                || (s.prompt_rail.column_rect[3] - r[3]).abs() > 0.5
                || (s.prompt_rail.column_rect[0] - r[0]).abs() > 0.5;
            s.prompt_rail.column_rect = r;
            let view_top = (s.prompt_rail.viewport_rect[1] - r[1]).max(0.0);
            let next_current = prompt_rail::current_prompt_mark(&s.prompt_rail.tops, view_top);
            let current_changed = next_current != s.prompt_rail.current;
            s.prompt_rail.current = next_current;
            // The rail beside the conversation reads these, no row in it.
            tx.only_arrived();
            if !resized && !current_changed {
                tx.live_only();
            }
        })
}

/// A compact plan, with each step announced as it is now, not as tool results guessed from the log.
/// `.lc-livestep__peek { margin-left: calc(-1 * var(--lc-space-4) + var(--lc-space-3)) }`: the control sits a
/// `--lc-space-3` after the clock, not the row's `--lc-space-4`.
pub(super) const PEEK_ML: f32 = -8.0 + 6.0;
/// `.lc-livestep__step.is-control { gap: 3px }`, between the words and the chevron.
pub(super) const PEEK_GAP: f32 = 3.0;
/// `.lc-livestep__step.is-control { padding: 1px 6px 1px 8px }` (top, right, bottom, left).
pub(super) const PEEK_PAD: [f32; 4] = [1.0, 6.0, 1.0, 8.0];
/// `.lc-livestep__step.is-control { border: 1px solid var(--lc-border-button) }`. CSS lays the ring outside the padding;
/// rune draws it inside the box, so each side's padding carries its width too.
pub(super) const PEEK_BORDER: f32 = 1.0;
/// `.lc-livestep__step.is-control { line-height: 1.4 }`, over the rail's mono caption it inherits (`font: inherit`).
pub(super) const PEEK_LEADING: f32 = 1.4;
/// PlanPeek's `<Icon name="chevron-down" size={10} />`.
pub(super) const PEEK_CHEVRON: f32 = 10.0;

/// ThreadItems.tsx:912–913, 984–995: enter arms once, leave cancels. The
/// wrapper's card and its button share one receipt but remain separate hit areas.
#[derive(Clone, Copy)]
enum PeekDeadline { Asked, At(f64) }

pub(super) struct PlanPeekHover {
    key: String,
    full_plan: Option<String>,
    button: bool,
    card: bool,
    deadline: Option<PeekDeadline>,
}

#[cfg(test)]
pub(super) fn job240_hold_plan_peek_for_guard(s: &mut State) {
    // A live plan may have arrived before the full record's Plan item.
    // Without a recorded full plan, the actual live peek remains its
    // control. Its observer must not reap this corresponding hover.
    let pane=s.ledger.as_mut().unwrap();
    pane.items.retain(|item|!matches!(item,ledger::Item::Plan{..}));
    pane.snapshot.items=pane.items.clone();
    let live=pane.snapshot.live.as_mut().unwrap();
    live.detail=Some("step 1 of 2".into());
    live.plan=Some(vec![locust_core::thread_view::PlanStepView{text:"Inspect the fixture".into(),state:"running"},
        locust_core::thread_view::PlanStepView{text:"Report the result".into(),state:"pending"}]);
    let key=live_plan_key(s,&live_for_thread(s).expect("actual live plan"));
    s.plan_peek_hover=Some(PlanPeekHover {key,full_plan:None,button:true,card:false,deadline:None});
}

const PLAN_PEEK_DELAY: std::time::Duration = std::time::Duration::from_millis(250);

fn plan_peek_hover(s: &mut State, key: &str, full_plan: Option<&str>, card: bool, over: bool, tx: &mut Tx) {
    if s.plan_peek_hover.as_ref().is_none_or(|hover| hover.key != key) {
        if !over { return; }
        s.plan_peek_hover = Some(PlanPeekHover {
            key: key.to_owned(), full_plan: full_plan.map(str::to_owned), button: false, card: false, deadline: None,
        });
    }
    let hover = s.plan_peek_hover.as_mut().unwrap();
    if card {
        hover.card = over;
    } else {
        hover.button = over;
        hover.deadline = if over && !s.activity_open.contains_key(key) {
            Some(PeekDeadline::Asked)
        } else { None };
    }
    // The card's enter and the button's leave can arrive in either order in
    // one pointer move. Decide whether both were left on the next poll.
    tx.wake_after(std::time::Duration::ZERO);
}

pub(super) fn poll_plan_peek(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let conversation = crate::pages::is(s, crate::pages::Page::Conversation);
    let Some(hover) = &mut s.plan_peek_hover else { return false };
    if !conversation || (!hover.button && !hover.card) {
        let changed = s.activity_open.remove(&hover.key).is_some();
        s.plan_peek_hover = None;
        return changed;
    }
    let due = match hover.deadline {
        None => return false,
        Some(PeekDeadline::Asked) => {
            hover.deadline = Some(PeekDeadline::At(now + PLAN_PEEK_DELAY.as_secs_f64()));
            tx.wake_after(PLAN_PEEK_DELAY);
            return false;
        },
        Some(PeekDeadline::At(due)) => due,
    };
    if now < due { return false; }
    hover.deadline = None;
    let key = hover.key.clone();
    let tracked = hover.full_plan.clone();
    if tracked.as_deref().is_some_and(|key| full_plan_visible(s, key)) || s.stopping.is_pending() || !live_for_thread(s).is_some_and(|live| live_plan_key(s, &live) == key
        && live.plan.as_ref().is_some_and(|steps| !steps.is_empty()))
    { return false; }
    s.activity_open.insert(key, true).is_none()
}

fn plain_plan_step(step: &str, p: &Palette) -> El {
    // ThreadItems.tsx:979, shell.css:9461–9466,10354–10357: bare rail-caption ink, no separator or button.
    // Keep its own width just like CSS flex:none, and let the headline yield first.
    text(step.to_owned()).key("live-step-peek").font(RAIL_META).color(p.muted).h(RAIL_META.line_px())
}

/// PlanPeek's control (ThreadItems.tsx:997-1009, `.lc-livestep__step.is-control`): "step N of M" and a chevron in a
/// pill, `1px solid var(--lc-border-button)` at `border-radius: 999px`, the rail's muted mono caption; under the
/// pointer or open, the words go `--lc-text-primary` and the edge `--lc-border-hover`.
fn plan_peek(step: &str, open: bool, look: &crate::look::controls::Look, p: &Palette) -> El {
    let lit = look.c("text-primary");
    let (ink, edge) = if open { (lit, look.c("border-hover")) } else { (p.muted, look.c("border-button")) };
    let [top, right, bottom, left] = PEEK_PAD;
    row().key("live-step-peek").center_y().gap(PEEK_GAP).ml(PEEK_ML)
        .pt(top + PEEK_BORDER).pr(right + PEEK_BORDER).pb(bottom + PEEK_BORDER).pl(left + PEEK_BORDER)
        .radius(crate::look::shape::MESSAGES_PLAN_PEEK_LIVE_STEP_PEEK_WORDS).border(PEEK_BORDER, edge).hover_border(look.c("border-hover")).hover_group()
        .child(text(step.to_owned()).key("live-step-peek-words").font(RAIL_META.lh(RAIL_META.size * PEEK_LEADING)).color(ink).group_color(lit))
        .child(crate::look::controls::glyph(look, &crate::look::icons::CHEVRON_DOWN, PEEK_CHEVRON, Some(ink)).key("live-step-peek-chevron").group_color(lit))
        .role("button").label(format!("Show the plan, {step}")).focusable(true).expanded(open)
}

fn live_plan_card(
    steps: &[locust_core::thread_view::PlanStepView],
    look: &crate::look::controls::Look,
) -> El {
    let mut list = col().w_full().gap(5.0).role("list").label("Plan steps");
    for (index, step) in steps.iter().enumerate() {
        let (mark, state, ink) = match step.state {
            "done" => ("✓", "Done", "green-text"),
            "running" => ("•", "Current step", "text-primary"),
            _ => ("○", "Next", "text-muted"),
        };
        let row = row().w_full().gap(8.0).key(format!("live-plan-step-{index}"))
            .role("listitem").label(step.text.clone()).description(state)
            .child(text(mark).font(type_::LABEL).color(look.c(ink)).w(14.0))
            .child(text(step.text.clone()).font(look.ty.body).color(look.c(ink)).grow(1.0).shrink().wrap());
        list = list.child(row);
    }
    col().key("live-plan-card").w_full().max_h(220.0).padding(10.0).radius(crate::look::shape::MESSAGES_LIVE_PLAN_CARD)
        .fill(look.c("bg-raised")).border(1.0, look.c("border-hairline"))
        .scroll(ScrollSpec { stick_bottom: false }).child(list)
}

#[cfg(test)]
#[path = "live_plan_peek_ui_tests.rs"]
mod live_plan_peek_ui_tests;

#[cfg(test)]
#[path = "live_step_peek_look_tests.rs"]
mod live_step_peek_look_tests;
#[cfg(test)]
#[path = "live_step_visibility_tests.rs"]
mod live_step_visibility_tests;
#[cfg(test)]
#[path = "live_command_row_tests.rs"]
mod live_command_row_tests;
#[cfg(test)]
#[path = "live_line_first_send_tests.rs"]
mod live_line_first_send_tests;

/// Under a run stopped before any tool ran: Send again, the same words sent again (Thread.tsx `onSendAgain`). On OpenCode
/// the card above already says to check the folder, so the line beside the press says nothing (0.696).
fn send_again_source(s: &State) -> Option<(String, Option<String>, Option<String>)> {
    let (teammate, conversation) = selected_conversation(s)?;
    Some((teammate.id.clone(), conversation.conversation_id.clone(), s.ledger.as_ref().map(|p| p.snapshot.tip.clone())))
}

fn send_again_row(s: &State, words: String, tools_reported_when_done: bool, p: &Palette) -> El {
    let source = send_again_source(s);
    let l = crate::look::controls::Look::of(p);
    let sentence = (!tools_reported_when_done).then(|| locust_core::sent_again::NOTHING_TO_REPEAT.to_owned());
    crate::rerun_note::view(&l, sentence,
        crate::rerun_note::press(&l, Some(&crate::look::icons::PLAY), "Send again", false)
            .key("send-again-button")
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                // A control left over from a replaced or running turn cannot start
                // the old prompt in its place. App.tsx's onSendAgain belongs to its liveRun.
                if source.is_none() || send_again_source(s) != source || turn_running(s)
                    || s.flight.is_some() || s.sending.is_pending()
                {
                    return;
                }
                // The same words again; what is in the box stays.
                send_from_its_row(s, tx, words.clone());
            }),
    ).key("send-again")
}

/// The words of the newest turn's error when its mode stopped it (Thread.tsx `refusedByMode`). They stand folded under
/// the offer, never as an error line of their own.
fn refused_by_mode<'a>(items: &'a [ledger::Item], s: &State) -> Option<(usize, &'a str)> {
    let snap = &s.ledger.as_ref()?.snapshot;
    if !snap.failed || snap.running || turn_running(s) || !offers_edits(s) { return None; }
    let from = items.iter().rposition(|i| matches!(i, ledger::Item::User(_))).unwrap_or(0);
    items.iter().enumerate().skip(from).rev().find_map(|(at, item)| match item {
        ledger::Item::Note { level, text } if level == "error" => Some((at, text.as_str())),
        _ => None,
    }).filter(|(_, said)| locust_core::thread_view::mode_refused_a_tool(Some(said)))
}

/// Whether the newest turn can be run again with edits allowed (App.tsx `onRunWithEdits`): it changed nothing because
/// its mode let it change nothing, and its agent has the mode that does.
fn offers_edits(s: &State) -> bool {
    let Some(pane) = s.ledger.as_ref() else { return false };
    let Some(meta) = pane.snapshot.turn_metas.last() else { return false };
    !(pane.snapshot.running || turn_running(s))
        && meta.sandbox == "read-only"
        && !meta.prompt.trim().is_empty()
        && locust_core::mode_facts::runs_on_platform("accept-edits", &meta.runtime, Some(crate::os_hosts::node_platform()))
}

/// The one next step after a turn that was not allowed to change files: the mode switched to Accept edits on the
/// message box, and the same words sent in it (App.tsx `onRunWithEdits`: `setMode('accept-edits')`,
/// `startMission(prompt, 'accept-edits')`). What is in the box stays. Thread.tsx:2061-2086, shell.css:16494-16553.
fn run_with_edits_row(why: &str, action: &'static str, prompt: String, refused: Option<&str>, s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let button = crate::rerun_note::press(&l, Some(&crate::look::icons::DIFF), action, false).key("run-with-edits-button")
        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
            s.composer_mode = Some("accept-edits".to_owned());
            send_from_its_row(s, tx, prompt.clone());
        });
    let mut note = crate::rerun_note::ruled(&l, col().key("run-with-edits"))
        .child(row().w_full().gap(l.t.px("space-5")).center_y().child(crate::rerun_note::said(&l, why)).child(button));
    if let Some(said) = refused {
        const KEY: &str = "run-with-edits-said";
        let fold_key = format!("{}/{KEY}", conversation_history_key(s));
        let open = s.activity_open.get(&fold_key).copied().unwrap_or(false);
        let mut fold = col().w_full().child(row().key(KEY).role("button").label(RUNTIME_SAID).expanded(open).focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring")).center_y().gap(l.t.px("space-3")).hover_group()
            .child(crate::settings_panel::components::more_marker(&l, KEY, open))
            .child(text(RUNTIME_SAID).font(RAIL_META.family(rune::Family::Sans)).color(p.muted).group_color(l.c("text-secondary")))
            .on_press(move |s: &mut State| {
                if s.activity_open.remove(&fold_key).is_none() { s.activity_open.insert(fold_key.clone(), true); }
            }));
        if open {
            fold = fold.child(text(said.to_owned()).key("run-with-edits-words").font(RAIL_META).color(p.muted)
                .mt(l.t.px("space-2")).w_full().wrap_anywhere().selectable(true));
        }
        note = note.child(fold);
    }
    // The note is a column (including the optional runtime's words), so
    // account for its indent *inside* the width of the enclosing reply.
    // The ordinary row form's auto margin does not reserve width here.
    row().w_full().min_w(0.0).pl(crate::look::shape::THREAD_FAILURE_NOTE_INDENT)
        .child(note.ml(0.0).grow(1.0).shrink().min_w(0.0))
}

const RUNTIME_SAID: &str = "What the runtime said";

fn finished_runtime_notices(notices: &[locust_core::activity_trace::Notice], scope: &str, p: &Palette) -> Vec<El> {
    let l = crate::look::controls::Look::of(p);
    notices.iter().enumerate().map(|(n, notice)| {
        let runtime = locust_core::engine::runtime_name(&notice.source);
        let level = if notice.level == "info" { "note" } else { notice.level.as_str() };
        // shell.css:25934–25953 replaces the original mono uppercase with the shared 12/600 label.
        row().w_full().key(format!("{scope}/{n}")).gap(l.t.px("space-3")).center_y()
            .pl(l.t.px("space-3")).border_sides([0.0, 0.0, 0.0, 2.0], l.c("border-card")).border_layout()
            .help(format!("{runtime} called this a {level}"))
            .child(text(runtime.to_owned()).font(type_::FACT_LABEL).color(l.c("text-secondary")).no_wrap())
            .child(text(notice.message.clone()).font(type_::BODY).color(l.c("text-muted")).shrink().wrap())
    }).collect()
}

#[cfg(test)]
#[path = "thread_end_memory_tests.rs"]
mod thread_end_memory_tests;

#[cfg(test)]
#[path = "thread_end_card_tests.rs"]
mod thread_end_card_tests;

// An empty edit vector is also the missing/unreadable checkpoint fallback.
// No affirmative zero until the finished snapshot carries a verified read.
fn finished_trace_has_segment(segment: &locust_core::activity_trace::Segment, files_card: bool) -> bool {
    if segment.key != "files" {
        return true;
    }
    if files_card {
        return false;
    }
    segment.text != "no files changed"
}

/// TurnFoot's trailing dot has 6px on each side (shell.css:15089–15096, `--lc-space-3`).
const TRACE_GAP: f32 = 6.0;
const TRACE_LEADING: f32 = 1.6;
// shell.css:12370–12373 clips the inline-block without rounding its corners.
const TRACE_RECTANGULAR_CLIP: f32 = 0.0;

/// Thread.tsx:682–688 keeps the activity trace in order. The finished footer
/// overrides the fold's prefix dots and ellipsis (shell.css:15072–15097):
/// move a normal part whole, wrap a part longer than the line, end the previous
/// part with the dot so a line never starts with punctuation.
fn finished_turn_meta(
    key: &str,
    segments: Vec<(&locust_core::activity_trace::Segment, String)>,
    copy: Option<El>,
    p: &Palette,
) -> El {
    let l = crate::look::controls::Look::of(p);
    // Unitless line-height inherits separately for the UI words and the mono
    // time (shell.css:12359–12364,15072–15075).
    let body = type_::BODY.lh(type_::BODY.size * TRACE_LEADING);
    let duration = RAIL_META.lh(RAIL_META.size * TRACE_LEADING);
    let body_descent = rune::text::line_descent(body);
    let duration_descent = rune::text::line_descent(duration);
    let line_descent = body_descent.max(duration_descent);
    let mut line = row().w_full().flex_wrap().gaps(0.0, TRACE_GAP).items_end().key(key.to_owned());
    // Electron lifts the last part by this much and its line is that much taller (shell.css:12370–12373). The part
    // is on the line here; the line keeps Electron's height, so nothing above it moves.
    if segments.len() > 1 && copy.is_none() {
        line = line.pt(line_descent);
    }
    let mut segments = segments.into_iter().enumerate().peekable();
    while let Some((i, (segment, shown))) = segments.next() {
        let key = format!("{key}/{}", segment.key);
        let (font, descent, ordinary_ink) =
            if i == 0 { (duration, duration_descent, "text-secondary") } else { (body, body_descent, "text-muted") };
        let has_separator = segments.peek().is_some();
        // CSS inline-block normally aligns its last text baseline. The literal
        // last child clips instead and aligns by the bottom of its box.
        // The first segment remains inline and a real Copy button is a child.
        // shell.css:12370–12373,15077–15097; Thread.tsx:682–688.
        let clipped = i != 0 && !has_separator && copy.is_none();
        let part_descent =
            if has_separator { descent.max(body_descent) } else { descent };
        let ink = if segment.tone.as_deref() == Some("amber") { "amber-text" } else { ordinary_ink };
        let words = text(shown).key(format!("{}/words", key.replace("/trace/", "/trace-words/"))).font(font).color(l.c(ink));
        let words = if i == 0 { words.no_wrap() } else { words.shrink().min_w(0.0).wrap() };
        let mut part = row().shrink().min_w(0.0).items_end().gap(TRACE_GAP).key(key.clone())
            .child(words.mb(part_descent - descent));
        if has_separator {
            part = part.child(text("·").key(format!("{}/dot", key.replace("/trace/", "/trace-dots/")))
                .font(body).color(l.c("text-muted")).mb(part_descent - body_descent));
        }
        if clipped {
            part = part.clip_rounded(TRACE_RECTANGULAR_CLIP);
        }
        // Bottom-align flex children after making room for the same descent
        // in each. This aligns the final line even when a part wraps.
        line = line.child(part.mb(line_descent - part_descent));
    }
    line.children(copy.map(El::self_center))
}

#[cfg(test)]
#[path = "finished_turn_meta_tests.rs"]
mod finished_turn_meta_tests;

/// `.lc-livestep { gap: var(--lc-space-4) }` (shell.css:10052, tokens.css 8px).
const LIVE_GAP: f32 = 8.0;
/// `.lc-livestep__stop { margin-left: var(--lc-space-2) }` (shell.css:10186, tokens.css 4px).
const STOP_GAP: f32 = 4.0;
/// `.lc-rail__meta` (shell.css:9470): the mono face at `--lc-text-mono-caption` (11.5), on the inherited prose leading.
const RAIL_META: rune::TextStyle = type_::REPLY_CODE.lh(type_::REPLY_CODE.size * type_::LEADING);

/// A browser's inline text takes the glyphs' fractional advance. Rune normally
/// rounds a text cell up to the device pixel; fixed advances avoid accumulating
/// that rounding between the dot, the note and the link (shell.css:10157–10179).
/// Give the main window's poll one chance to catch up on entering the clip.
fn watch_live_paint(element: El, track: bool, shown: fn(&mut State) -> &mut bool) -> El {
    if !track { return element; }
    element.on_intersection(move |s: &mut State, on, tx| {
        *shown(s) = on;
        if on { tx.paint_after(std::time::Duration::ZERO); }
        tx.live_only();
    })
}

fn live_rail_text(words: impl Into<String>, ink: rune::Color) -> El {
    let words = words.into();
    let advance = rune::text::advance(&words, RAIL_META);
    text(words).font(RAIL_META).color(ink).w(advance)
}

/// `content: '· '` (:10162–10164, :10173–10175), with the CSS inline space.
/// Shape it between two glyphs when measuring so a trailing space cannot trim.
fn live_rail_dot(key: &'static str, ink: rune::Color) -> El {
    let advance = rune::text::advance("· ·", RAIL_META) - rune::text::advance("·", RAIL_META);
    // CSS generates its glyph in paint; it is not another piece of the
    // caption's text. Keep its exact font/advance without a spoken text node.
    live_rail_text("·", ink).key(key).w(advance).role("presentation").a11y_hidden()
}


#[cfg(test)]
thread_local! {
    /// A test that measures the window on its own clock pins the live line's wall time here: the seconds clock
    /// (ThreadItems.tsx:1020) changes the drawn text once per real second, so a slow machine got more frames.
    pub(crate) static TEST_NOW_MS: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}

/// Now, for the live line's clock and its gone-quiet note.
pub(crate) fn wall_now_ms() -> i64 {
    #[cfg(test)]
    if let Some(now) = TEST_NOW_MS.with(std::cell::Cell::get) {
        return now;
    }
    chrono::Utc::now().timestamp_millis()
}

/// The live line's clock (ThreadItems.tsx `elapsedLabel`): seconds to the nearest, "42s" under a minute, else
/// "71m 3s": whole minutes and unpadded seconds, never hours (a tool's own duration is `ledger::duration_text`).
pub(super) fn live_clock(ms: u64) -> String {
    let seconds = (ms + 500) / 1000;
    if seconds < 60 {
        return format!("{seconds}s");
    }
    format!("{}m {}s", seconds / 60, seconds % 60)
}

/// Whole minutes the running turn has said nothing, once there are five (quiet.ts `quietMinutes`), counted from its
/// newest event of any kind (missionView.ts `lastHeardAt = events.at(-1)?.occurredAt`; the ledger's
/// `TurnTiming.last_at`), never from the turn's start. None on a line naming an open call (`tool`, `connector`) and
/// before the runtime has spoken (`starting`): missionView.ts gives those branches no `lastHeardAt`.
pub(super) fn quiet_minutes(s: &State, live: &locust_core::thread_view::LiveLine, now_ms: i64) -> Option<i64> {
    if matches!(live.register.as_str(), "tool" | "connector" | "starting") {
        return None;
    }
    let heard = s.ledger.as_ref()?.snapshot.timings.last()?.last_at.as_deref();
    locust_core::route_rows::quiet_minutes(heard, now_ms)
}

/// The live line for the thread: the ledger snapshot's live projection when a ledger pane is open,
/// else (just after Send, while `flight` is active before the record exists) Electron's initial
/// "Starting…" line beside the breathing orb. The paint clock reads the recorded
/// projection without copying the words or plan on each poll.
fn live_for_thread(s: &State) -> Option<Cow<'_, locust_core::thread_view::LiveLine>> {
    let provisional = || {
        let label = send_away::phase_id(s).and_then(|id| send_away::shown_start_label(s, id));
        let at = send_away::started_at(s).map(Cow::Borrowed)
            .unwrap_or_else(|| {
                // A provisional scene has no recorded start yet. Use the
                // same explicitly pinned fixture clock as its caption.
                #[cfg(test)]
                if let Some(ms)=TEST_NOW_MS.get() {
                    return Cow::Owned(chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms)
                        .expect("fixture wall time").to_rfc3339());
                }
                Cow::Owned(chrono::Utc::now().to_rfc3339())
            });
        locust_core::thread_view::live_line_starting(
            &[], true, &at, false, label.as_deref(),
        ).map(Cow::Owned)
    };
    // App.tsx:5827–5843 (3f8b2e0b2): a follow-up gets a provisional line
    // while nothing from the new run is known. An already-live ledger is
    // better evidence than the pending send acknowledgement; keep its
    // lastHeardAt and Stop (Thread.tsx:527–544, ThreadItems.tsx:1239–1246).
    if stop_press_ui::starting(s)
        && !s.ledger.as_ref().is_some_and(|p| p.snapshot.running && p.snapshot.live.is_some())
    {
        return provisional();
    }
    match &s.ledger {
        // A first send accepted but not read back yet keeps Electron's `starting` line: its run has no events
        // (App.tsx:5871 `phase: 'starting', events: []`), and a pane opened for it has no snapshot yet.
        // A follow-up sent and not read back yet is `starting` too (App.tsx:5871, the same run for any send).
        Some(pane) if crate::thread_view::follow_up_on_screen(s, &pane.header.id).is_some() => provisional(),
        Some(pane) if !(pane.loading && pane.items.is_empty() && s.flight.is_some()) => {
            let live = pane.snapshot.live.as_ref()?;
            if live.register == "starting"
                && let Some(label) = send_away::shown_start_label(s, &pane.snapshot.tip)
                && label != live.label
            {
                let mut shown = live.clone();
                shown.label = label;
                return Some(Cow::Owned(shown));
            }
            Some(Cow::Borrowed(live))
        }
        _ => s.flight.as_ref().and_then(|_| provisional()),
    }
}

/// The whole second the running turn's live line shows on its clock (`live_clock`), and how long until it shows the
/// next; `None` with no live line drawn.
pub(super) fn live_clock_second(s: &State) -> Option<(u64, std::time::Duration)> {
    let live = visible_live_line(s)?;
    let now = s.scene_live_now_ms.unwrap_or_else(wall_now_ms);
    let at = chrono::DateTime::parse_from_rfc3339(&live.started_at).ok()?.timestamp_millis();
    let ms = (now - at).max(0) as u64;
    let shown = (ms + 500) / 1000;
    Some((shown, std::time::Duration::from_millis((shown * 1000 + 500).saturating_sub(ms).max(1))))
}

/// Whether the thread has a live line, regardless of the scroll clip. Its paint callers
/// intersect their own visible pieces, not the turn status.
pub(super) fn live_sweeping(s: &State) -> bool {
    visible_live_line(s).is_some()
}

fn visible_live_line(s: &State) -> Option<Cow<'_, locust_core::thread_view::LiveLine>> {
    locust_core::thread_view::live_visible(turn_running(s), s.pending_approvals.first().is_some())
        .then(|| live_for_thread(s)).flatten()
}

/// Thread.tsx under the current turn: a never-started run of the person's own words offers Run it again
/// (`runAgainOffer(liveRun, running, ...)`), a host-started one says why it does not, and a damaged record says so
/// where it is read.
fn failed_turn_rows(mut messages: El, items: &[ledger::Item], s: &State, p: &Palette, defer_record_details: bool) -> El {
    use locust_core::thread_view::{self as tv, RunAgainOffer};
    let Some(pane) = s.ledger.as_ref() else { return messages };
    let snap = &pane.snapshot;
    if let Some(meta) = snap.turn_metas.last() {
        let from = items.iter().rposition(|i| matches!(i, ledger::Item::User(_))).unwrap_or(0);
        let turn = tv::RunAgainTurn {
            prompt: &meta.prompt,
            started_by_kind: meta.started_by_kind.as_deref(),
            handoff: items[from..].iter().any(|i| matches!(i, ledger::Item::Handoff { .. })),
            continues_reason: meta.continues_reason.as_deref(),
        };
        let phase = if snap.failed { "failed" } else if snap.running { "running" } else { "completed" };
        // A run its mode refused did what the mode allows: Run it again would refuse again for ever, so the offer is the
        // mode that works (Thread.tsx `refusedByMode`, Sol's beta finding 3). A finished plan, and an answer whose code
        // had to stay in the reply, get the same one step.
        let said = refused_by_mode(items, s).map(|(_, said)| said);
        let refused = said.is_some();
        if offers_edits(s) {
            let answered_with_code = || items[from..].iter().any(|i| matches!(i, ledger::Item::Assistant { text, .. }
                if locust_core::thread_view::has_code_block(&crate::markdown_prep::fence_tool_calls(text))));
            let offer = if meta.mode.as_deref() == Some("plan") {
                Some((tv::PLAN_NOT_WORK_SENTENCE, "Build this plan"))
            } else if refused {
                Some((tv::MODE_REFUSED_SENTENCE, "Run again with edits allowed"))
            } else if answered_with_code() {
                Some((tv::ANSWERED_WITH_CODE_SENTENCE, "Run again with edits allowed"))
            } else { None };
            if let Some((why, action)) = offer {
                messages = messages.child(run_with_edits_row(why, action, meta.prompt.clone(), said, s, p));
            }
        }
        match tv::run_again_offer(&turn, phase, snap.never_started, snap.running || turn_running(s)).filter(|o| !(refused && matches!(o, RunAgainOffer::RunAgain))) {
            Some(RunAgainOffer::Note(note)) => {
                messages = messages.child(thread_note(note, p).key("run-again-note"));
            }
            Some(RunAgainOffer::RunAgain) => {
                let l = crate::look::controls::Look::of(p);
                let prompt = meta.prompt.clone();
                let press = crate::rerun_note::press(&l, Some(&crate::look::icons::PLAY), "Run it again", false)
                    .key("run-again-button")
                    .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                        // The same words again, as Electron's startMission(liveRun.prompt); what is in the box stays.
                        send_from_its_row(s, tx, prompt.clone());
                    });
                messages = messages.child(crate::rerun_note::view(&l, Some(tv::RUN_AGAIN_NOTHING_STARTED.to_owned()), press).key("run-again"));
            }
            None => {}
        }
    }
    if defer_record_details { messages } else { messages.children(recorded_turn_details(items, s, p)) }
}

fn recorded_turn_details(items: &[ledger::Item], s: &State, p: &Palette) -> Vec<El> {
    let Some(pane) = s.ledger.as_ref() else { return Vec::new() };
    let snap = &pane.snapshot;
    let mut details = Vec::new();
    // The durable receipt reader can recover a prefix even when the live Session
    // refused a bad line before publishing a new snapshot. Use only this turn's receipt.
    let tip = if snap.tip.is_empty() { pane.conversation.conversation_id.as_deref() } else { Some(snap.tip.as_str()) };
    let saved_damage = tip.and_then(|id| s.ledger_summaries.get(id)).is_some_and(|summary| summary.integrity_issues);
    if snap.damaged || saved_damage {
        details.push(thread_note(locust_core::thread_view::DAMAGED_RECORD_NOTE, p).key("damaged-record-note"));
    }
    // The durable receipt closes the thread, under the notes and the offers (Thread.tsx `ReceiptCard`, fault 17).
    // Only on a conversation opened from its record, as Electron's `restoredMission`: a turn that has just finished in
    // front of the person closes with nothing more until the conversation is opened again (Big Brother's review).
    if !turn_running(s) && s.ledger_restored && let Some(card) = crate::failed_turn_cards::receipt(s, items, p) {
        details.push(card);
    }
    details
}

fn thread_group_lines(
    s: &State,
) -> (
    Vec<locust_core::groups::GroupBoundary>,
    Vec<locust_core::groups::GroupLeaving>,
    Option<String>,
) {
    let mut conv_keys = Vec::new();
    let mut push_key = |k: &str| {
        if !k.is_empty() && !conv_keys.iter().any(|x| x == k) {
            conv_keys.push(k.to_owned());
        }
    };
    if let Some(pane) = &s.ledger {
        if let Some(id) = pane.conversation.conversation_id.as_deref() {
            push_key(id);
        }
        push_key(&pane.snapshot.tip);
        for meta in &pane.snapshot.turn_metas {
            push_key(&meta.mission_id);
        }
    } else if let Some((_, conv)) = selected_conversation(s)
        && let Some(id) = conv.conversation_id.as_deref()
    {
        push_key(id);
    }
    let matched = recent_missions(s).iter().find(|m| {
        conversation_list::conversation_keys(m)
            .iter()
            .any(|k| conv_keys.contains(k))
    }).cloned();
    if let Some(row) = matched {
        for k in conversation_list::conversation_keys(&row) {
            if !k.is_empty() && !conv_keys.iter().any(|x| x == &k) {
                conv_keys.push(k);
            }
        }
    }
    if conv_keys.is_empty() {
        return (Vec::new(), Vec::new(), None);
    }

    let turn_count = s
        .ledger
        .as_ref()
        .map(|pane| {
            pane.snapshot
                .turn_metas
                .len()
                .max(pane.snapshot.timings.len())
        })
        .unwrap_or(0);
    let starts: Vec<Option<&str>> = (0..turn_count)
        .map(|i| {
            let pane = s.ledger.as_ref()?;
            pane.snapshot
                .turn_metas
                .get(i)
                .map(|m| m.created_at.as_str())
                .filter(|c| !c.is_empty())
                .or_else(|| {
                    pane.snapshot
                        .timings
                        .get(i)
                        .and_then(|t| t.first_at.as_deref())
                })
        })
        .collect();

    let membership = conv_keys.iter().find_map(|k| s.org.members.get(k));
    let group = membership.and_then(|m| s.org.groups.iter().find(|g| g.group_id == m.group_id));
    let current_boundary = group.and_then(|g| {
        locust_core::groups::group_boundary(
            &starts,
            membership.and_then(|m| m.at.as_deref()),
            &g.name,
            &g.instructions,
        )
    });
    let left: &[org::LeftMembership] = conv_keys
        .iter()
        .find_map(|k| s.org.left.get(k))
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut joins = locust_core::groups::group_joins(&starts, left);
    // The group the conversation is in now: its join is the last of `joins`, and none is drawn before its first turn.
    let active_group_id = current_boundary.as_ref().and(group).map(|g| g.group_id.clone());
    if let Some(b) = current_boundary {
        joins.push(b);
    }
    let leavings = locust_core::groups::group_leavings(&starts, left);
    (joins, leavings, active_group_id)
}

fn emit_group_lines_at(
    mut messages: El,
    joins: &[locust_core::groups::GroupBoundary],
    leavings: &[locust_core::groups::GroupLeaving],
    active_group_id: Option<&str>,
    pred: impl Fn(usize) -> bool,
    p: &Palette,
    s: &State,
) -> El {
    for (idx, leaving) in leavings.iter().enumerate().filter(|(_, l)| pred(l.before_turn)) {
        messages = messages.child(
            thread_note_rule(text(format!("{}'s instructions no longer apply from here",leaving.group_name))
                .font(type_::BODY).color(p.muted).wrap(),p,true).mt(12.0).key(format!("group-leaving-{idx}")),
        );
    }
    let l=crate::look::controls::Look::of(p);
    for (idx, join) in joins.iter().enumerate().filter(|(_, j)| pred(j.before_turn)) {
        // Per conversation, as Electron keeps a thread's folds: the same group is joined in many.
        let toggle_key = format!("group-join:{}:{idx}:{}", conversation_history_key(s), join.group_name);
        let open = s.activity_open.get(&toggle_key).copied().unwrap_or(false);
        let toggle_id = toggle_key.clone();
        let mut block = col().gap(4.0).child(
            row()
                .w_full()
                .center_y()
                .gap(4.0)
                .child(
                    text(format!(
                        "{}'s instructions brief every turn from here",
                        join.group_name
                    ))
                    .key(format!("group-join-line-{idx}"))
                    .font(type_::BODY)
                    .color(p.muted).shrink().wrap(),
                )
                .child(text("·").font(type_::BODY).color(p.muted))
                .child(
                    text(if open { "hide" } else { "view" })
                        .key(format!("group-join-toggle-{idx}"))
                        .font(type_::BODY)
                        .color(p.secondary)
                        .role("button")
                        .on_press(move |s: &mut State| {
                            let cur = s.activity_open.get(&toggle_id).copied().unwrap_or(false);
                            s.activity_open.insert(toggle_id.clone(), !cur);
                        }),
                ),
        );
        if open {
            let mut quote = col()
                .w_full()
                .px(6.0).py(4.0)
                .gap(4.0)
                .border_sides([0.0, 0.0, 0.0, 2.0], l.c("border-button")).border_layout()
                .child(
                    text(join.instructions.clone())
                        .font(type_::BODY)
                        .color(p.text)
                        .wrap(),
                );
            // Only the group it is in now: a past one's words here are what it was given, not that group's settings.
            if let Some(gid) = active_group_id && idx + 1 == joins.len() {
                let edit_gid = gid.to_owned();
                quote = quote.child(
                    text("edit in Project settings")
                        .key(format!("group-join-edit-{idx}"))
                        .font(type_::COMMAND_NOTE.mono())
                        .color(p.muted)
                        .role("button")
                        .on_press(move |s: &mut State| {
                            crate::group_settings_dialog::open(s, &edit_gid);
                        }),
                );
            }
            block = block.child(quote);
        }
        messages = messages.child(thread_note_of(block,p).key(format!("group-join-note-{idx}")).mt(12.0));
    }
    messages
}

#[cfg(test)]
#[path = "speech_run_tests.rs"]
mod speech_run_tests;
#[cfg(test)]
#[path = "run_again_tests.rs"]
mod run_again_tests;
#[cfg(test)]
#[path = "thread_order_tests.rs"]
mod thread_order_tests;
#[cfg(test)]
#[path = "sent_again_tests.rs"]
mod sent_again_tests;
#[cfg(test)]
#[path = "mode_refusal_tests.rs"]
mod mode_refusal_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn thread_elements(items: &[ledger::Item], s: &mut State) -> Vec<rune::ElementInfo> {
        let taken = std::mem::take(s);
        let mut rt = rune::Runtime::new(
            (taken, items.to_vec()),
            |(s, items), _| message_column(items, "Codec", &Palette::new(true), s),
            (800.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let out = rt.elements();
        *s = rt.state.0;
        out
    }

    fn thread_text(items: &[ledger::Item], s: &mut State) -> String {
        thread_elements(items, s).into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
    }

    /// a-turn-sent-back-to-fix-is-said-as-locusts.test.tsx, the whole thread in one frame: the person's turn, an
    /// earlier fix turn and the one on screen. Each fix is a line, never a bubble, and what was sent waits behind a click.
    #[test]
    fn says_what_failed_and_which_fix_it_is_for_an_earlier_turn_and_the_one_on_screen_with_what_was_sent_a_click_away() {
        let sent = |line: &str, fix: u32| locust_core::edit_check::check_fix_prompt("npm test", &[line.to_owned()], false, fix, 2);
        let said = |id: &str, body: &str| ledger::Item::Assistant { item_id: id.into(), text: body.into(), r#final: true };
        let fix = |n: u32, line: &str| ledger::Item::CheckFix { command: "npm test".into(), fix: n, of: 2, prompt: sent(line, n) };
        let items = vec![
            ledger::Item::User("Add a sum function.".into()),
            said("m_person_m", "Added sum."),
            fix(1, "FAIL adds two numbers"),
            said("m_fix1_m", "Fixed the off-by-one."),
            fix(2, "FAIL adds three numbers"),
            said("m_fix2_m", "Fixed the three-number case."),
        ];
        // Electron's fixture has no teammate: "Locust" is how a thread with none is drawn (`check_fix_line` names nobody).
        let draw = |s: State| {
            let mut rt = rune::Runtime::new((s, items.clone()), |(s, items), _| message_column(items, "Locust", &Palette::new(true), s), (800.0, 1600.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            rt.elements()
        };
        let all = draw(composition_state(None, false));
        let shown = all.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n");
        assert!(shown.contains("Add a sum function."), "{shown}");
        assert!(shown.contains("npm test failed, so Locust sent it back"), "{shown}");
        assert!(shown.contains("· fix 1 of 2"), "{shown}");
        assert!(shown.contains("npm test still failed, so Locust sent it back again"), "{shown}");
        assert!(shown.contains("· fix 2 of 2"), "{shown}");
        assert_eq!(shown.matches("What Locust sent").count(), 2, "{shown}");
        // One bubble in the whole thread, the person's: what was sent is the fold-out's, never a bubble.
        let bubble = Palette::new(true).your_bubble;
        let bubbles: Vec<_> = all.iter().filter(|e| e.fill == bubble && e.text.is_some()).filter_map(|e| e.text.clone()).collect();
        assert_eq!(bubbles, vec!["Add a sum function.".to_owned()]);
        assert!(!shown.contains("FAIL adds three numbers"), "what was sent waits behind the click: {shown}");
        // A click away: the second fix's fold-out holds the failing line it sent.
        let mut s = composition_state(None, false);
        s.open_check_fix_prompts.insert("m_1/ledger-item-4".into());
        let opened = draw(s).iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n");
        assert!(opened.contains("FAIL adds three numbers"), "{opened}");
    }

    #[test]
    fn draws_the_tagged_message_as_the_bubble_without_the_context_after_it() {
        let prompt = "Can you double-check the tax rate?\n\n(You were tagged in Wren's conversation. Wren's latest answer there, for context:)\n\nI changed TAX_RATE.";
        let shown = thread_text(&[ledger::Item::User(prompt.into())], &mut composition_state(None, false));
        assert!(shown.contains("Can you double-check the tax rate?"), "{shown}");
        assert!(!shown.contains("You were tagged") && !shown.contains("TAX_RATE"), "{shown}");
        let shown = thread_text(&[ledger::Item::User("Can you double-check the tax rate?".into())], &mut composition_state(Some("tag"), false));
        assert!(shown.contains("Can you double-check the tax rate?"), "{shown}");
    }

    fn runtime_reply(body: &str) -> (String, usize) {
        let mut rt = rune::Runtime::new(
            body.to_owned(),
            |body, _| reply_actions::reply(&State::default(), body, false, &Palette::new(true)),
            (800.0, 800.0), rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let elements = rt.elements();
        let notes = elements.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("runtime-gap-") && !k.starts_with("runtime-gap-rule-"))).count();
        (elements.into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n"), notes)
    }

    // a-runtime-gap-is-not-the-teammate.test.tsx: exact Electron inputs.
    #[test]
    fn draws_the_marker_as_a_note() {
        let (shown, notes) = runtime_reply("before the gap\n\n<truncated 259 bytes>\n\nafter the gap");
        assert_eq!(notes, 1);
        assert!(shown.contains("259 bytes the runtime did not keep"), "{shown}");
        assert!(!shown.contains("<truncated 259 bytes>"), "{shown}");
    }

    #[test]
    fn keeps_every_other_word_of_the_reply() {
        let (shown, _) = runtime_reply("before the gap\n\n<truncated 259 bytes>\n\nafter the gap");
        assert!(shown.contains("before the gap") && shown.contains("after the gap"), "{shown}");
    }

    #[test]
    fn leaves_a_sentence_that_merely_mentions_truncation_alone() {
        let (shown, notes) = runtime_reply("The log said <truncated 259 bytes> which is why the tail is missing.");
        assert_eq!(notes, 0);
        assert!(shown.contains("which is why the tail is missing"), "{shown}");
    }

    #[test]
    fn runtime_gaps_preserve_fenced_code_and_split_single_newline_prose() {
        let (shown, notes) = runtime_reply("```text\n<truncated 259 bytes>\n```\nbefore\n<truncated 12 bytes>\nafter");
        assert_eq!(notes, 1);
        assert!(shown.contains("<truncated 259 bytes>"), "{shown}");
        assert!(shown.contains("12 bytes the runtime did not keep"), "{shown}");
        assert!(shown.contains("before") && shown.contains("after"), "{shown}");
    }

    // a-teammate-can-hand-you-a-file.test.ts: one native test per Electron case.
    const HANDED_REPLY: &str = "Here is the rollup.\n\n<locust-file>\ndocs/report.md :: the rollup you asked for\n</locust-file>";
    fn handed_reply(text: &str, final_: bool, running: bool) -> (String, usize) {
        let event = serde_json::json!({"id":"e-msg1", "runId":"r", "missionId":"m", "sequence":1,
            "occurredAt":"2026-09-19T10:00:00.000Z", "sourceAdapter":"opencode", "type":"message.delta",
            "payload":{"itemId":"msg1", "operation":"replace", "text":text, "final":final_}});
        let mut transcript = ledger::Transcript::default();
        transcript.apply(vec![serde_json::json!({"recordType":"mission.event", "event":event})]);
        let mut rt = rune::Runtime::new(
            (composition_state(None, running), transcript.items),
            |(s, items), _| message_column(items, "Codec", &Palette::new(true), s),
            (800.0, 800.0), rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let elements = rt.elements();
        let files = elements.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("handed-file-") && !k.starts_with("handed-file-copy-") && !k.starts_with("handed-file-save-"))).count();
        let text = elements.into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
        (text, files)
    }
    #[test]
    fn draws_the_file_as_its_own_item_with_the_path_and_the_note() {
        let (shown, files) = handed_reply(HANDED_REPLY, true, false);
        assert_eq!(files, 1);
        assert!(shown.contains("docs/report.md"), "{shown}");
        assert!(shown.contains("the rollup you asked for"), "{shown}");
    }
    #[test]
    fn shows_the_person_the_answer_and_not_the_protocol() {
        let (shown, files) = handed_reply(HANDED_REPLY, true, false);
        assert_eq!(files, 1);
        assert!(shown.contains("Here is the rollup."), "{shown}");
        assert!(!shown.contains("locust-file"), "{shown}");
    }
    #[test]
    fn still_draws_the_file_when_the_block_was_the_whole_reply() {
        let (shown, files) = handed_reply("<locust-file>\ndocs/report.md\n</locust-file>", true, false);
        assert_eq!(files, 1);
        assert!(shown.contains("docs/report.md"), "{shown}");
        assert!(!shown.contains("locust-file"), "{shown}");
        assert!(!shown.contains("Here is the rollup."));
    }
    #[test]
    fn waits_for_the_message_to_finish_before_drawing_a_button() {
        let (shown, files) = handed_reply(HANDED_REPLY, false, true);
        assert_eq!(files, 0);
        assert!(!shown.contains("docs/report.md"), "{shown}");
        assert!(!shown.contains("the rollup you asked for"), "{shown}");
    }
    #[test]
    fn leaves_an_ordinary_reply_with_no_file_item() {
        let (shown, files) = handed_reply("I wrote docs/report.md for you.", true, false);
        assert_eq!(files, 0);
        assert!(shown.contains("I wrote docs/report.md for you."), "{shown}");
        assert!(!shown.contains("Save a copy"), "{shown}");
    }

    // a-trimmed-live-turn-says-so-on-screen.test.tsx: one test per case, drawn in the window.
    fn shown_after_steps(count: u64) -> String {
        let mut t = ledger::Transcript::default();
        for from in (1..=count).step_by(500) {
            let batch = (from..=count.min(from + 499)).map(|sequence| serde_json::json!({"recordType":"mission.event","event":{
                "id": format!("e{sequence}"), "runId":"run", "missionId":"mission", "sequence": sequence,
                "occurredAt":"2026-10-05T12:00:00.000Z", "sourceAdapter":"claude", "type":"step.completed",
                "payload":{"stepKind":"turn","evidence":{"redacted":true}}}})).collect();
            t.apply(batch);
        }
        thread_text(&t.items, &mut composition_state(None, true))
    }
    #[test]
    fn shows_the_omission_notice_once_when_a_running_turn_exceeds_3000_events() {
        assert_eq!(shown_after_steps(3001).matches(ledger::TRIMMED_TURN_LINE).count(), 1);
    }
    #[test]
    fn shows_no_omission_notice_below_or_exactly_at_3000_events() {
        assert!(!shown_after_steps(739).contains(ledger::TRIMMED_TURN_LINE));
        assert!(!shown_after_steps(3000).contains(ledger::TRIMMED_TURN_LINE));
    }

    #[test]
    fn the_trace_and_its_folded_notices_reach_the_headless_thread() {
        let events = vec![serde_json::json!({"sequence":1,"type":"run.started","occurredAt":"2026-11-01T00:00:00Z","payload":{}}),
            serde_json::json!({"sequence":2,"sourceAdapter":"claude","type":"adapter.diagnostic","occurredAt":"2026-11-01T00:00:01Z","payload":{"code":"codex.setup","level":"info","message":"Skill descriptions were shortened."}}),
            serde_json::json!({"sequence":3,"type":"tool.completed","occurredAt":"2026-11-01T00:00:02Z","payload":{"itemId":"a","name":"shell","command":"ls","exitCode":0}}),
            serde_json::json!({"sequence":4,"type":"run.completed","occurredAt":"2026-11-01T00:00:04Z","payload":{}})];
        let mut t = ledger::Transcript::default();
        t.apply(events.into_iter().map(|event| serde_json::json!({"recordType":"mission.event","event":event})).collect());
        let index = t.items.iter().position(|i| matches!(i, ledger::Item::Trace(_))).expect("ledger trace");
        let mut s = State::default();
        let _ = index;
        let shown = thread_text(&t.items, &mut s);
        assert!(shown.contains("4s") && shown.contains("ran ls"), "{shown}");
        // Thread.tsx:696-704 draws each notice under the finished turn, its source named, with no fold to open
        // (this test once held them in a fold; Electron never did).
        assert!(shown.contains("Skill descriptions were shortened."), "{shown}");
        assert!(shown.contains("Claude Code"), "the notice names its runtime: {shown}");
    }

    // case: wraps a turn's closing line by whole parts instead of cutting it at the Copy button
    #[test]
    fn wraps_a_turns_closing_line_by_whole_parts_instead_of_cutting_it_at_the_copy_button() {
        // the-thread-beside-the-browser-keeps-its-parts-whole.test.ts (0.867): "3 exited non-zero · 4 o" at ~418px.
        let seg = |key: &str, text: &str| locust_core::activity_trace::Segment { key: key.into(), text: text.into(), tone: None };
        let trace = locust_core::activity_trace::Trace {
            segments: vec![seg("took", "12m 40s"), seg("ran", "ran 23 commands"), seg("failed", "3 exited non-zero"), seg("other", "4 other tool calls"), seg("read", "read 18 files"), seg("search", "searched 6 times")],
            notices: vec![],
            changed_paths: vec![],
        };
        fn drawn(items: &[ledger::Item], width: f32) -> Vec<(String, [f32; 4])> {
            let draw: fn(&(State, Vec<ledger::Item>), &mut rune::Cx<(State, Vec<ledger::Item>)>) -> El = if width < 500.0 {
                |(s, items), _| row().child(col().w(418.0).child(message_column(items, "Codec", &Palette::new(true), s)))
            } else {
                |(s, items), _| row().child(col().w(1400.0).child(message_column(items, "Codec", &Palette::new(true), s)))
            };
            let mut rt = rune::Runtime::new((State::default(), items.to_vec()), draw, (1600.0, 900.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            rt.elements().into_iter().filter_map(|e| Some((e.key?, e.rect))).filter(|(k, _)| k.contains("/trace/")).collect()
        }
        let items = [ledger::Item::User("go".into()), ledger::Item::Trace(trace)];
        let (narrow, wide) = (drawn(&items, 418.0), drawn(&items, 1400.0));
        let parts: Vec<_> = narrow.iter().filter(|(k, _)| k.matches('/').count() >= 3).collect();
        assert_eq!(parts.len(), 6, "{narrow:?}");
        for (key, [x, _, w, _]) in &parts {
            assert!(x + w <= 418.5, "{key} ends at {} in a 418px column", x + w);
            // Whole: as wide as with room to spare.
            let whole = wide.iter().find(|(k, _)| k == key).unwrap().1[2];
            assert!((w - whole).abs() < 0.5, "{key} is {w}px, {whole}px whole");
        }
        let lines: std::collections::BTreeSet<i32> = parts.iter().map(|(_, r)| r[1].round() as i32).collect();
        assert!(lines.len() > 1, "the line wrapped: {parts:?}");
    }

    // case: starts a new line each time the model thinks, led by what it thought about (drawn in the window)
    #[test]
    fn the_thread_draws_one_steps_line_per_thought_that_says_something() {
        let thought = |id: &str, words: &str| ledger::Item::Thought { id: id.into(), text: words.into(), duration_ms: Some(1_000) };
        let call = |id: &str, command: &str| ledger::Item::Tool {
            name: "shell".into(), status: ledger::Status::Done, summary: command.into(),
            detail: Box::new(ledger::ToolDetail { id: id.into(), arguments: command.into(), finished: true, ..Default::default() }),
        };
        let items = vec![
            thought("r1", "**Inspecting the config**\n\nWhere the port is set."), call("c1", "cat config.json"),
            thought("r2", "**Running the tests**\n\nThen the suite."), call("c2", "npm test"),
        ];
        let shown = thread_text(&items, &mut State::default());
        assert!(shown.contains("Inspecting the config") && shown.contains("Running the tests"), "{shown}");
    }

    // case: a wordless thought folds into its line, which reads as its moves (drawn in the window)
    #[test]
    fn the_thread_draws_a_wordless_stretch_as_one_line_of_its_moves() {
        let thought = |id: &str| ledger::Item::Thought { id: id.into(), text: String::new(), duration_ms: Some(3_800) };
        let call = |id: &str, command: &str| ledger::Item::Tool {
            name: "run_command".into(), status: ledger::Status::Done, summary: command.into(),
            detail: Box::new(ledger::ToolDetail { id: id.into(), arguments: command.into(), finished: true, ..Default::default() }),
        };
        let items = vec![thought("t1"), call("c1", "Get-ChildItem"), thought("t2"), call("c2", "Get-Content a.md"), thought("t3"), call("c3", "git status")];
        let shown = thread_text(&items, &mut State::default());
        assert_eq!(shown.matches("Listed a folder, read a file, ran a command").count(), 1, "{shown}");
    }

    fn plan_of(count: usize, state: &str) -> ledger::Item {
        let steps = (0..count).map(|i| ledger::PlanStep { text: format!("step {}", i + 1), state: state.into() }).collect();
        ledger::Item::Plan { id: "plan".into(), steps, finished: true, stopped: false, proposed: false }
    }
    /// The thread's texts and keys for these items.
    fn thread_drawn(items: &[ledger::Item]) -> (Vec<String>, Vec<String>) {
        let mut rt = rune::Runtime::new(
            (State::default(), items.to_vec()),
            |(s, items), _| message_column(items, "Codec", &Palette::new(true), s),
            (800.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let elements = rt.elements();
        (elements.iter().filter_map(|e| e.text.clone()).collect(), elements.iter().filter_map(|e| e.key.clone()).collect())
    }

    // case: is an ordered list, not a card
    // case: numbers the steps instead of giving them states
    // case: has no header at all — not the label, not the counter
    // case: is marked as having touched nothing, so it draws as an answer (drawn)
    #[test]
    fn a_turn_that_only_planned_draws_its_plan_as_a_numbered_answer_with_no_header() {
        let (texts, keys) = thread_drawn(&[ledger::Item::User("plan it".into()), plan_of(5, "pending")]);
        assert!(keys.iter().any(|k| k.ends_with("/plan-answer")), "{keys:?}");
        let ordinals: Vec<&String> = keys.iter().filter(|k| k.contains("/plan-ordinal/")).collect();
        assert_eq!(ordinals.len(), 5);
        for n in 1..=5 {
            assert!(texts.contains(&n.to_string()) && texts.contains(&format!("step {n}")), "{texts:?}");
        }
        assert!(!texts.iter().any(|t| t == "PLAN" || t.contains("of 5 done")), "{texts:?}");
    }

    // case: widens the gutter past nine steps so the text column stays flush
    #[test]
    fn a_planned_answer_widens_its_gutter_past_nine_steps() {
        let (_, nine) = thread_drawn(&[ledger::Item::User("plan it".into()), plan_of(9, "pending")]);
        let (_, ten) = thread_drawn(&[ledger::Item::User("plan it".into()), plan_of(10, "pending")]);
        assert!(!nine.iter().any(|k| k.ends_with("/is-wide")));
        assert!(ten.iter().any(|k| k.ends_with("/plan-answer/is-wide")), "{ten:?}");
    }

    // case: renders nothing at all when the turn produced no steps
    // case: also renders nothing when there are no steps
    #[test]
    fn a_plan_with_no_steps_draws_nothing_answer_or_card() {
        let call = ledger::Item::Tool { name: "shell".into(), status: ledger::Status::Done, summary: "ls".into(), detail: Box::new(ledger::ToolDetail { id: "c".into(), arguments: "ls".into(), finished: true, ..Default::default() }) };
        for items in [vec![ledger::Item::User("plan it".into()), plan_of(0, "pending")], vec![ledger::Item::User("do it".into()), plan_of(0, "pending"), call]] {
            let (texts, keys) = thread_drawn(&items);
            assert!(!keys.iter().any(|k| k.contains("plan-answer")) && !texts.iter().any(|t| t == "PLAN"), "{texts:?}");
        }
    }

    // case: keeps its markers, its counter and its label
    // case: is NOT marked as having touched nothing, so its outcomes are drawn (drawn)
    #[test]
    fn a_plan_in_a_turn_that_did_work_keeps_its_label_counter_and_markers() {
        let call = ledger::Item::Tool { name: "read".into(), status: ledger::Status::Done, summary: "read".into(), detail: Box::new(ledger::ToolDetail { id: "t1".into(), arguments: "read".into(), finished: true, ..Default::default() }) };
        let mut plan = plan_of(5, "pending");
        if let ledger::Item::Plan { steps, .. } = &mut plan { steps[0].state = "done".into(); }
        let (texts, keys) = thread_drawn(&[ledger::Item::User("do it".into()), plan, call]);
        assert!(texts.iter().any(|t| t == "PLAN") && texts.iter().any(|t| t == "1 of 5 done"), "{texts:?}");
        assert!(!keys.iter().any(|k| k.contains("plan-answer") || k.contains("plan-ordinal")));
    }

    fn composition_state(kind: Option<&str>, running: bool) -> State {
        let mut s = State::default();
        s.ledger = Some(LedgerPane {
            cold_tip: None,
            header: Teammate { id: "tm_codec".into(), name: "Codec".into(), role: "Engineer".into(), runtime: None, model: None, account: None, busy: false, runs_in: "local".into(), folder: None },
            conversation: Conversation { conversation_id: Some("m_1".into()), turns: Vec::new() },
            items: Vec::new(), dir: std::path::PathBuf::new(), worker: None,
            snapshot: ledger::Snapshot {
                running,
                live: locust_core::thread_view::live_line(&[], running, "2026-09-04T21:47:00.000Z", false),
                turn_metas: vec![ledger::Metadata { mission_id: "m_1".into(), started_by_kind: kind.map(str::to_owned), ..Default::default() }],
                ..Default::default()
            },
            due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
        });
        s
    }
    fn face_keys(owned: bool, running: bool) -> Vec<String> {
        let mut s = composition_state(None, running);
        if let Some(live) = s.ledger.as_mut().unwrap().snapshot.live.as_mut() {
            live.label = "Thinking".into();
            live.register = "thinking".into();
            live.started_at = "1970-01-01T00:00:00.000Z".into();
        }
        s.ledger.as_mut().unwrap().header.id = if owned { "tm_atlas" } else { LEDGER_TARGET }.into();
        s.looks.insert("tm_atlas".into(), locust_core::native::FaceLook {
            hue: "blue".into(), parts: Some(crate::look::faces::seed_parts("tm_atlas")),
            bot: Some(("droid".into(), "eyes".into())), bot_screen: None, pet: None,
        });
        let items = vec![ledger::Item::Assistant { item_id: "reply".into(), text: "Hello.".into(), r#final: true }];
        let mut rt = rune::Runtime::new((s, items), |(s, items), _| message_column(items, "Atlas", &Palette::new(true), s),
            (800.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.contains("thread-face-")).collect()
    }
    #[test]
    fn beside_a_reply_the_ghost_when_the_conversation_is_nobodys_the_teammates_own_bot_when_it_has_one() {
        let nobody = face_keys(false, false);
        assert!(nobody.iter().any(|k| k.ends_with("ghost-pearl")), "{nobody:?}");
        assert!(!nobody.iter().any(|k| k.contains("swarm")));
        let owned = face_keys(true, false);
        assert!(owned.iter().any(|k| k.ends_with("droid-blue")), "{owned:?}");
        assert!(!owned.iter().any(|k| k.contains("ghost")));
    }
    // apps/desktop/src/renderer/src/a-plain-conversation-wears-the-ghost.test.tsx:33
    // case: wears the ghost's own white, as the cover's ghost does (0.624), on the reply and the live row alike
    #[test]
    fn wears_the_ghosts_own_white_as_the_covers_ghost_does_on_the_reply_and_the_live_row_alike() {
        let keys = face_keys(false, true);
        assert_eq!(keys.len(), 2, "{keys:?}");
        assert!(keys.iter().all(|k| k.ends_with("ghost-pearl")), "{keys:?}");
    }
    #[test]
    fn on_the_live_row_the_same_ghost_while_nobodys_conversation_thinks() {
        let keys = face_keys(false, true);
        assert!(keys.iter().any(|k| k.ends_with("live-ghost-pearl")), "{keys:?}");
        assert!(!keys.iter().any(|k| k.contains("swarm")));
    }

    #[test]
    fn an_ended_threads_start_date_refreshes_without_reopening_its_ledger() {
        let mut s = composition_state(None, false);
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.started_at = "2000-01-01T09:15:00Z".into();
        pane.snapshot.started_label = Some("9:15 AM".into());
        pane.snapshot.started_label_minute = 0;
        pane.due = f64::INFINITY;
        let mut tx = Tx::default();
        assert!(ledger_tick(&mut s, 0.0, &mut tx));
        let pane = s.ledger.as_ref().unwrap();
        assert!(pane.snapshot.started_label.as_ref().unwrap().contains("2000"));
        assert!(pane.due.is_infinite());
        assert!(!s.ledger_job.is_pending(), "refreshing the date never rereads the ledger");
    }

    #[test]
    fn the_cached_mission_start_label_reaches_the_headless_thread() {
        let items = [ledger::Item::User("read status.ts".into())];
        let mut s = composition_state(None, false);
        s.ledger.as_mut().unwrap().snapshot.started_label = Some("Sep 2, 11:25 PM".into());
        // At the referee, shell.css:25913–25953 overrides the marker's old capitals with sentence case.
        assert!(thread_text(&items, &mut s).contains("Started Sep 2, 11:25 PM"));
        s.ledger.as_mut().unwrap().snapshot.started_label = None;
        assert!(!thread_text(&items, &mut s).contains("Started "));
    }

    // ThreadItems.tsx:1198,1233 reads the mounted register's words and elapsed
    // time without walking the plan when the paint clock advances.
    #[test]
    fn live_paint_reads_the_held_register_without_copying_it() {
        use std::borrow::Borrow;
        use locust_core::thread_view::LiveLine;

        let mut s = composition_state(None, true);
        let events = [
            serde_json::json!({"type":"tool.started","toolCallId":"c","toolName":"shell","command":"cargo test"}),
        ];
        let live = locust_core::thread_view::live_line(&events, true, "2026-09-04T21:47:00.000Z", false).unwrap();
        s.ledger.as_mut().unwrap().snapshot.live = Some(live);
        let held = s.ledger.as_ref().unwrap().snapshot.live.as_ref().unwrap();
        let shown = live_for_thread(&s).unwrap();
        assert!(std::ptr::eq::<LiveLine>(shown.borrow(), held), "read the held register, not a deep clone");

        s.ledger = None;
        s.flight = Some(Flight {
            teammate_id: "tm_codec".into(), conversation_id: None, header: None, after_tip: None, message: None,
        });
        let provisional = live_for_thread(&s).unwrap();
        let provisional: &LiveLine = provisional.borrow();
        assert_eq!(provisional.label, "Starting");
        assert!(!provisional.started_at.is_empty());
    }

    /// the-live-line-says-which-plan-step.test.ts, drawn: the open call in words and the plan's step, on the line a
    /// person reads; and with nothing to say but the word, the word with its ellipsis.
    #[test]
    fn the_live_line_draws_what_the_call_is_doing_and_which_plan_step() {
        let items = [ledger::Item::User("run the tests".into())];
        let mut s = composition_state(None, true);
        assert!(thread_text(&items, &mut s).contains("Starting\u{2026}"));
        let events = [
            serde_json::json!({"type": "run.started", "occurredAt": "2026-09-04T21:47:00.000Z", "payload": {}}),
            serde_json::json!({"type": "plan.updated", "payload": {"plan": {"plan": [{"step": "Step 1", "status": "completed"}, {"step": "Step 2", "status": "in_progress"}, {"step": "Step 3", "status": "pending"}]}}}),
            serde_json::json!({"type": "tool.started", "payload": {"itemId": "t", "toolKind": "command_execution", "name": "shell", "command": "npm test"}}),
        ];
        s.ledger.as_mut().unwrap().snapshot.live = locust_core::thread_view::live_line(&events, true, "2026-09-04T21:47:00.000Z", false);
        let els = thread_elements(&items, &mut s);
        let drawn = els.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n");
        // ThreadItems.tsx:1198,1233,1251–1258: action, elapsed clock, then plan step.
        let action_at = drawn.find("Running npm test").expect("live action");
        let step_at = drawn.find("step 2 of 3").expect("plan step");
        assert!(action_at < step_at, "{drawn}");
        let between = &drawn[action_at + "Running npm test".len()..step_at];
        assert!(between.lines().any(|line| line.ends_with('s')) && !between.lines().any(|line| line == "·"),
            "elapsed text, not a standalone separator, sits between action and step: {drawn}");
        // shell.css:10162–10164 generates a dot in paint before the elapsed words.
        let keyed = |key| els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
        let dot = keyed("live-step-time-dot");
        let time = keyed("live-step-time");
        assert_eq!((dot.role, dot.text.as_deref()), ("presentation", None));
        assert!(dot.rect[2] > 0.0 && dot.rect[0] + dot.rect[2] <= time.rect[0] + 0.02,
            "the generated dot has its own nonempty box ahead of the clock");
    }

    #[inline(never)]
    fn live_clock_plan_window() -> Box<rune::Runtime<(State, Vec<ledger::Item>)>> {
        let items = [ledger::Item::User("run the tests".into())];
        let mut s = composition_state(None, true);
        let events = [
            serde_json::json!({"type": "run.started", "occurredAt": "2026-09-04T21:47:00.000Z", "payload": {}}),
            serde_json::json!({"type": "plan.updated", "payload": {"plan": {"plan": [{"step": "Step 1", "status": "completed"}, {"step": "Step 2", "status": "in_progress"}]}}}),
            serde_json::json!({"type": "tool.started", "payload": {"itemId": "t", "toolKind": "command_execution", "name": "shell", "command": "npm test"}}),
        ];
        s.ledger.as_mut().unwrap().snapshot.live = locust_core::thread_view::live_line(&events, true, "2026-09-04T21:47:00.000Z", false);
        Box::new(rune::Runtime::new(
            (s, items.to_vec()),
            |(s, items), _| message_column(items, "Codec", &Palette::new(true), s),
            (800.0, 800.0),
            rune::Env::new(true, 1.0),
        ))
    }

    #[inline(never)]
    fn live_before_ledger_window() -> Box<rune::Runtime<State>> {
        let mut after_send = State::default();
        live_after_send_scene(&mut after_send);
        assert!(live_sweeping(&after_send));
        Box::new(rune::Runtime::new(after_send, |s, cx| crate::view(s, cx), (1215.0, 800.0), rune::Env::new(true, 1.0)))
    }

    #[test]
    fn live_line_places_the_clock_before_the_plan_step_and_shows_just_after_send() {
        // Clock before "step N of M" by x-coordinate on screen.
        let mut rt = live_clock_plan_window();
        rt.frame(0.0);
        let els = rt.elements();
        let time = els.iter().find(|e| e.key.as_deref() == Some("live-step-time")).expect("live-step-time");
        let peek = els.iter().find(|e| e.key.as_deref() == Some("live-step-peek")).expect("live-step-peek");
        assert!(time.rect[0] < peek.rect[0], "clock x={} should precede step x={}", time.rect[0], peek.rect[0]);

        // Just after Send (flight active, no ledger pane yet): draws the breathing orb and "Starting…".
        drop(rt);
        let mut rt2 = live_before_ledger_window();
        rt2.frame(0.0);
        rt2.frame(0.016);
        let els2 = rt2.elements();
        let orb = els2
            .iter()
            .find(|e| e.trace_name == Some("thinking-orb") && e.key.as_deref() == Some("live-step-orb") && !e.exiting)
            .expect("live-step-orb after send");
        assert_eq!(orb.trace_namespace.map(|(_, st)| st), Some("breathing"));
        let label = els2.iter().find(|e| e.key.as_deref() == Some("live-step-label")).expect("live-step-label after send");
        assert_eq!(label.text.as_deref().or(label.label.as_deref()), Some("Starting\u{2026}"));
    }

    #[test]
    fn the_external_send_keeps_one_live_line_when_its_origin_and_first_event_arrive() {
        let mut s = State::default();
        live_after_send_scene(&mut s);
        s.flight.as_mut().unwrap().message = Some("Read the folder".into());
        let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0));
        let line = |rt: &rune::Runtime<State>| {
            let lines: Vec<_> = rt.elements().into_iter()
                .filter(|e| e.key.as_deref() == Some("live-step-label")).collect();
            assert_eq!(lines.len(), 1, "include exiting copies: {lines:?}");
            assert!(!lines[0].exiting);
            lines[0].path.clone()
        };
        rt.frame(0.0);
        let original = line(&rt);
        rt.update(|s, _| {
            let mut pane = composition_state(Some("mcp"), true).ledger.unwrap();
            pane.header = s.teammates[0].clone();
            pane.conversation.conversation_id = Some("after-send".into());
            pane.snapshot.tip = "after-send".into();
            pane.snapshot.turn_metas[0].mission_id = "after-send".into();
            pane.items = vec![ledger::Item::User("Read the folder".into())];
            pane.snapshot.items = pane.items.clone();
            pane.snapshot.live = locust_core::thread_view::live_line_starting(
                &[], true, "2026-09-04T21:47:00.000Z", false, Some("Reading the folder"));
            s.ledger = Some(pane);
            s.flight = None;
        });
        for _ in 0..8 {
            rt.frame(0.016);
            assert_eq!(line(&rt), original);
        }
        assert!(rt.find("started-from-another-app").is_some());
        rt.update(|s, _| {
            let events = [serde_json::json!({"type":"run.started","occurredAt":"2026-09-04T21:47:00.000Z","payload":{}})];
            s.ledger.as_mut().unwrap().snapshot.live =
                locust_core::thread_view::live_line(&events, true, "2026-09-04T21:47:00.000Z", false);
        });
        for _ in 0..8 {
            rt.frame(0.016);
            assert_eq!(line(&rt), original);
        }
    }

    // case: keeps the plan pill of the running line whole, so the thread never scrolls sideways under it
    #[test]
    fn keeps_the_plan_pill_of_the_running_line_whole_so_the_thread_never_scrolls_sideways_under_it() {
        // the-thread-beside-the-browser-keeps-its-parts-whole.test.ts (0.867): a long turn beside the browser, the
        // conversation ~418px wide; "step 2 of" was cut at the edge.
        fn drawn(narrow: bool) -> Vec<(String, [f32; 4])> {
            let items = vec![ledger::Item::User("run the tests".into())];
            let mut s = composition_state(None, true);
            let events = [
                serde_json::json!({"type": "run.started", "occurredAt": "2026-09-04T21:47:00.000Z", "payload": {}}),
                serde_json::json!({"type": "plan.updated", "payload": {"plan": {"plan": [{"step": "Step 1", "status": "completed"}, {"step": "Step 2", "status": "in_progress"}, {"step": "Step 3", "status": "pending"}]}}}),
                serde_json::json!({"type": "tool.started", "payload": {"itemId": "t", "toolKind": "command_execution", "name": "shell", "command": "pnpm --filter @locust/desktop exec vitest run src/renderer/src/a-very-long-test-file-name.test.tsx --reporter verbose"}}),
            ];
            s.ledger.as_mut().unwrap().snapshot.live = locust_core::thread_view::live_line(&events, true, "2026-09-04T21:47:00.000Z", false);
            // One clock for both drawings: read from the wall, the two could land either side of a second and say
            // "4m 7s" and "4m 8s", which are not as wide as each other.
            s.scene_live_now_ms = Some(chrono::DateTime::parse_from_rfc3339("2026-09-04T21:51:07.000Z").unwrap().timestamp_millis());
            let draw: fn(&(State, Vec<ledger::Item>), &mut rune::Cx<(State, Vec<ledger::Item>)>) -> El = if narrow {
                |(s, items), _| row().child(col().w(418.0).child(message_column(items, "Codec", &Palette::new(true), s)))
            } else {
                |(s, items), _| row().child(col().w(1400.0).child(message_column(items, "Codec", &Palette::new(true), s)))
            };
            let mut rt = rune::Runtime::new((s, items), draw, (1600.0, 800.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            rt.elements().into_iter().filter_map(|e| Some((e.key?, e.rect))).filter(|(k, _)| k.starts_with("live-step")).collect()
        }
        let at = |all: &[(String, [f32; 4])], key: &str| all.iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("no {key}: {all:?}")).1;
        let (narrow, wide) = (drawn(true), drawn(false));
        for (key, [x, _, w, _]) in &narrow {
            assert!(x + w <= 418.5, "{key} ends at {} in a 418px column: {narrow:?}", x + w);
        }
        // The pill and the time are as wide as when there is room; the words gave way.
        for key in ["live-step-peek", "live-step-time"] {
            assert!((at(&narrow, key)[2] - at(&wide, key)[2]).abs() < 0.5, "{key}: {narrow:?} / {wide:?}");
        }
        assert!(at(&narrow, "live-step-label")[2] < at(&wide, "live-step-label")[2], "the words gave way");
    }

    // case: leads with the phase, swept, in the place of the word "starting"
    #[test]
    fn the_live_line_leads_with_the_starts_phase_and_holds_it_as_its_hover_title() {
        let items = [ledger::Item::User("Reply with one word".into())];
        let mut s = composition_state(None, true);
        s.ledger.as_mut().unwrap().snapshot.live =
            locust_core::thread_view::live_line_starting(&[], true, "2026-10-04T20:00:00.000Z", false, Some("Reading the folder"));
        let taken = std::mem::take(&mut s);
        let mut rt = rune::Runtime::new(
            (taken, items.to_vec()),
            |(s, items), _| message_column(items, "Codec", &Palette::new(true), s),
            (800.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let elements = rt.elements();
        let line = elements.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Reading the folder\u{2026}"))).expect("the phase leads the line");
        assert_eq!(line.help.as_deref(), Some("Reading the folder\u{2026}"));
        assert!(!elements.iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("Starting\u{2026}"))));
    }

    #[test]
    fn the_cached_live_line_reaches_the_headless_thread() {
        let items = [ledger::Item::User("read status.ts".into())];
        let mut s = composition_state(None, true);
        assert!(thread_text(&items, &mut s).contains("Starting"));
        s.ledger.as_mut().unwrap().snapshot.running = false;
        assert!(!thread_text(&items, &mut s).contains("Starting"));
    }
    #[test]
    fn the_headless_thread_never_draws_the_hosts_relay_briefing_as_a_user_bubble() {
        let items = [ledger::Item::User("end with one <locust-share to=\"Wren\"> block holding your reply.".into())];
        let mut s = composition_state(Some("relay"), false);
        assert!(!thread_text(&items, &mut s).contains("locust-share"));
        s.ledger.as_mut().unwrap().snapshot.turn_metas[0].started_by_kind = None;
        assert!(thread_text(&items, &mut s).contains("locust-share"));
    }

    #[test]
    fn job231_group_join_and_leave_share_note_geometry_with_a_two_point_dashed_rule(){
        let mut rt=Box::new(rune::Runtime::new(State::default(),|s,_|{
            let joins=[locust_core::groups::GroupBoundary{group_name:"Made up".into(),instructions:"Do one thing.".into(),before_turn:0}];
            let leaves=[locust_core::groups::GroupLeaving{group_name:"Old".into(),before_turn:0}];
            emit_group_lines_at(col().w_full().gap(12.0),&joins,&leaves,None,|_|true,&Palette::new(true),s)
        },(900.0,400.0),rune::Env::new(true,1.0)));
        rt.frame(0.016);rt.settle_all();rt.frame(0.016);
        let nodes=rt.elements();
        let select=|key:&str|nodes.iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
        let join=select("group-join-note-0");let leave=select("group-leaving-0");
        let rule=select("group-leave-dashed-rule");
        let said=select("group-join-line-0");
        assert_eq!(join.role,"note");assert_eq!(leave.role,"note");
        assert!(join.rect[2]<=640.5&&leave.rect[2]<=640.5);
        assert!((said.rect[0]-join.rect[0]-12.0).abs()<0.6&& (said.rect[1]-join.rect[1]-2.0).abs()<0.6);
        assert_eq!(said.text_style.unwrap().size,type_::BODY.size);
        assert!((rule.rect[0]-leave.rect[0]).abs()<0.6&& (rule.rect[2]-2.0).abs()<0.6, "left strip {:?}, note {:?}", rule.rect, leave.rect);
        assert!(rt.instances.iter().any(|i|i.params[1]==rune::render::KIND_DASHED&&i.rect.iter().zip(rule.rect).all(|(a,b)|(a-b).abs()<0.6)));
        let (x,y)=rt.find("group-join-toggle-0").unwrap();
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);rt.settle_all();rt.frame(0.016);
        assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Do one thing.")));
    }

    #[test]
    fn job253_a_current_project_without_a_brief_cannot_own_the_old_note() {
        let mut rt=job253_group_history_window();
        rt.state.org.groups.iter_mut().find(|g|g.group_id=="grp_new").unwrap().instructions.clear();
        rt.frame(0.0);
        let (x,y)=rt.find("group-join-toggle-0").expect("the old brief is still drawn");
        rt.pointer_down(x,y);rt.pointer_up(x,y);
        rt.frame(0.05);rt.settle_all();rt.frame(0.05);
        assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Old instructions fixture.")));
        if let Some((x,y))=rt.find("group-join-edit-0") {
            rt.pointer_down(x,y);rt.pointer_up(x,y);
            rt.frame(0.05);
        }
        assert!(!rt.state.group_settings.open || rt.state.group_settings.group_id=="grp_old",
            "a current project with no briefing still does not own the old note");
    }

    #[test]
    fn thread_renders_group_join_expandable_instructions_and_leaving_line() {
        let mut s = State::default();
        let gid = "grp_trading".to_owned();
        s.org.groups.push(org::Group::new(
            gid.clone(),
            "Trading".into(),
            "2026-09-16T08:00:00.000Z".into(),
            "Ask before executing.".into(),
            None,
        ));
        s.org.left.insert(
            "m_1".into(),
            vec![org::LeftMembership {
                group_id: gid.clone(),
                name: "Trading".into(),
                instructions: "Ask before executing.".into(),
                at: Some("2026-09-16T11:00:00.000Z".into()),
                until: "2026-09-16T13:00:00.000Z".into(),
            }],
        );
        let items = vec![
            ledger::Item::User("First turn".into()),
            ledger::Item::User("Second turn".into()),
            ledger::Item::User("Third turn".into()),
        ];
        let header = Teammate {
            id: "tm_codec".into(),
            name: "Codec".into(),
            role: "Engineer".into(),
            runtime: None,
            model: None,
            account: None,
            busy: false,
            runs_in: "local".into(),
            folder: None,
        };
        let pane = LedgerPane {
            cold_tip: None,
            header: header.clone(),
            conversation: Conversation {
                conversation_id: Some("m_1".into()),
                turns: Vec::new(),
            },
            items: items.clone(),
            dir: std::path::PathBuf::new(),
            worker: None,
            snapshot: ledger::Snapshot {
                items: items.clone(),
                turn_metas: vec![
                    ledger::Metadata {
                        mission_id: "m_1".into(),
                        created_at: "2026-09-16T10:00:00.000Z".into(),
                        ..Default::default()
                    },
                    ledger::Metadata {
                        mission_id: "m_2".into(),
                        created_at: "2026-09-16T12:00:00.000Z".into(),
                        ..Default::default()
                    },
                    ledger::Metadata {
                        mission_id: "m_3".into(),
                        created_at: "2026-09-16T14:00:00.000Z".into(),
                        ..Default::default()
                    },
                ],
                tip: "m_3".into(),
                ..Default::default()
            },
            due: 0.0,
            loading: false,
            after_tip: None,
            after_tip_deadline: None,
            backoff: 0.0,
        };
        s.ledger = Some(pane);

        let collapsed = thread_text(&items, &mut s);
        let first_at = collapsed.find("First turn").unwrap();
        let join_at = collapsed
            .find("Trading's instructions brief every turn from here")
            .unwrap();
        let second_at = collapsed.find("Second turn").unwrap();
        let leaving_at = collapsed
            .find("Trading's instructions no longer apply from here")
            .unwrap();
        let third_at = collapsed.find("Third turn").unwrap();
        assert!(first_at < join_at && join_at < second_at);
        assert!(second_at < leaving_at && leaving_at < third_at);
        assert!(collapsed.contains("view"));
        assert!(!collapsed.contains("Ask before executing."));

        // Opening the join note reveals the instructions that applied.
        s.activity_open
            .insert("group-join:m_1:0:Trading".into(), true);
        let expanded = thread_text(&items, &mut s);
        assert!(expanded.contains("hide"));
        assert!(expanded.contains("Ask before executing."));

        // Opened here, not in another conversation that joined the same group.
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("m_other".into());
        assert!(!thread_text(&items, &mut s).contains("Ask before executing."));
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("m_1".into());

        // If still a member, edit in Project settings is also shown.
        s.org.members.insert(
            "m_1".into(),
            org::GroupMembership {
                group_id: gid,
                at: Some("2026-09-16T15:00:00.000Z".into()),
            },
        );
        if let Some(pane) = s.ledger.as_mut() {
            pane.snapshot.turn_metas.push(ledger::Metadata {
                mission_id: "m_4".into(),
                created_at: "2026-09-16T16:00:00.000Z".into(),
                ..Default::default()
            });
        }
        s.activity_open
            .insert("group-join:m_1:1:Trading".into(), true);
        let mut four = items.clone();
        four.push(ledger::Item::User("Fourth turn".into()));
        let active = thread_text(&four, &mut s);
        assert_eq!(active.matches("Ask before executing.").count(), 2, "both joins are open");
        assert_eq!(active.matches("edit in Project settings").count(), 1, "only the membership of now is edited there");
    }

    #[inline(never)]
    fn job253_group_history_window() -> Box<rune::Runtime<State>> {
        let mut s=composition_state(None,false);
        let pane=s.ledger.as_mut().unwrap();
        pane.snapshot.turn_metas[0].created_at="2026-09-16T10:00:00.000Z".into();
        pane.snapshot.turn_metas.push(ledger::Metadata {mission_id:"m_next".into(),
            created_at:"2026-09-16T12:00:00.000Z".into(),..Default::default()});
        pane.snapshot.tip="m_next".into();
        for (id,name,words) in [("grp_old","Old project","Old instructions fixture."),("grp_new","New project","New instructions fixture.")] {
            s.org.groups.push(org::Group::new(id.into(),name.into(),
                "2026-09-16T08:00:00.000Z".into(),words.into(),None));
        }
        s.org.left.insert("m_1".into(),vec![org::LeftMembership {
            group_id:"grp_old".into(),name:"Old project".into(),instructions:"Old instructions fixture.".into(),
            at:Some("2026-09-16T09:00:00.000Z".into()),until:"2026-09-16T11:00:00.000Z".into(),
        }]);
        s.org.members.insert("m_1".into(),org::GroupMembership {
            group_id:"grp_new".into(),at:Some("2026-09-16T11:00:00.000Z".into()),
        });
        Box::new(rune::Runtime::new(s,|s,_|message_column(&[ledger::Item::User("First turn".into()),ledger::Item::User("Next turn".into())],"Codec",&Palette::new(true),s),
            (800.0,1400.0),rune::Env::new(true,1.0)))
    }

    #[test]
    fn job253_a_historical_project_note_does_not_open_the_new_projects_settings() {
        let mut rt=job253_group_history_window();
        rt.frame(0.0);
        let click=|rt:&mut rune::Runtime<State>,key:&str| {
            let (x,y)=rt.find(key).expect(key);
            rt.pointer_down(x,y);rt.pointer_up(x,y);
            rt.frame(0.05);rt.settle_all();rt.frame(0.05);
        };
        click(&mut rt,"group-join-toggle-0");
        assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Old instructions fixture.")),
            "the expanded note is the one about the old project");
        // Electron's historical note has only a static instruction here.
        // An actual shortcut is also fine if it opens THAT old project's
        // settings, not whichever unrelated project currently owns us.
        if rt.find("group-join-edit-0").is_some() {
            click(&mut rt,"group-join-edit-0");
        }
        assert!(!rt.state.group_settings.open || rt.state.group_settings.group_id=="grp_old",
            "the old project's note opened settings for {}",rt.state.group_settings.group_id);
    }
}


#[cfg(test)]
mod renderer_newest_tests {
    use super::*;
    fn items(turns: usize, rows: usize) -> Vec<ledger::Item> {
        let mut items = Vec::new();
        for n in 0..turns {
            items.push(ledger::Item::User(format!("Question number {n}.")));
            for at in 0..rows {
                items.push(ledger::Item::Assistant { item_id: format!("m_{n}_{at}"), text: format!("Answer {n}.{at}"), r#final: true });
            }
        }
        items.push(ledger::Item::User("The question now.".into()));
        items.push(ledger::Item::Assistant { item_id: "now".into(), text: "The answer now.".into(), r#final: true });
        items
    }
    fn draw(items: Vec<ledger::Item>) -> String {
        let mut rt = rune::Runtime::new((State::default(), items), |(s, items), _| message_column(items, "", &Palette::new(true), s), (1200.0, 1800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
    }
    #[test]
    fn a_long_one_opens_on_its_newest_turns_with_the_older_ones_a_press_or_a_scroll_away() {
        let shown = draw(items(20, 60));
        assert!(shown.contains("Show 14 earlier turns"));
        assert!(!shown.contains("Question number 13."));
        assert!(!shown.contains("Answer 0.0"));
        assert!(shown.contains("Question number 14."));
        assert!(shown.contains("Question number 19."));
        assert!(shown.contains("The answer now."));
    }
    #[test]
    fn a_short_one_is_whole_with_nothing_to_press() {
        let shown = draw(items(3, 5));
        assert!(!shown.contains("earlier turn"));
        assert!(shown.contains("Question number 0."));
    }
}

#[cfg(test)]
mod renderer_newest_interaction_tests {
    use super::*;
    #[test]
    fn show_earlier_reveals_another_budget_without_switching_conversations() {
        let mut rt = rune::Runtime::new(State::default(), |s, _| {
            let items = (0..21).flat_map(|n| std::iter::once(ledger::Item::User(format!("Question number {n}.")))
                .chain((0..60).map(move |at| ledger::Item::Assistant { item_id: format!("m_{n}_{at}"), text: format!("Answer {n}.{at}"), r#final: true }))).collect::<Vec<_>>();
            message_column(&items, "", &Palette::new(true), s)
        }, (1200.0, 1800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let (x, y) = rt.find("show-earlier-turns").expect("earlier turns button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
        assert_eq!(rt.state.earlier_turn_budgets.get("preview"), Some(&800));
        let shown = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
        assert!(shown.contains("Show 7 earlier turns"));
        assert!(shown.contains("Question number 7."));
        assert!(!shown.contains("Question number 6."));
        assert!(!rt.state.earlier_turn_budgets.contains_key("another-conversation"));
    }
}

#[cfg(test)]
mod renderer_newest_scroll_tests {
    use super::*;
    // Thread.tsx:1641–1668 keeps the old line in its screen position on
    // both manual and automatic loading, rather than jumping to the new rows.
    #[test]
    fn job207_loading_earlier_turns_holds_the_readers_old_line() {
        fn items() -> Vec<ledger::Item> {
            (0..21).flat_map(|n| std::iter::once(ledger::Item::User(format!("Question number {n}.")))
                .chain((0..60).map(move |at| ledger::Item::Assistant { item_id: format!("m_{n}_{at}"), text: format!("Answer {n}.{at}"), r#final: true }))).collect()
        }
        fn view(s: &State, automatic: bool) -> El {
            let port = col().key("messages").w_full().h_full().scroll(ScrollSpec { stick_bottom: true })
                .on_layout_tx(|s: &mut State, r, _| s.prompt_rail.viewport_rect = r);
            let port = if automatic { port.on_at_bottom(|s: &mut State, at| s.thread_away = !at) } else { port };
            port.child(message_column(&items(), "", &Palette::new(true), s))
        }
        for automatic in [false, true] {
            let s = State::default();
            let (first, _) = held_back(&s, &items());
            assert!(first > 0);
            let key = format!("{}-person-bubble", item_key(&s, first));
            let view: fn(&State, &mut rune::Cx<State>) -> El = if automatic {
                |s, _| view(s, true)
            } else {
                |s, _| view(s, false)
            };
            let mut rt = Box::new(rune::Runtime::new(s, view, (1000.0, 600.0), rune::Env::new(true, 1.0)));
            let rect = |rt: &rune::Runtime<State>, key: &str| {
                rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key).rect
            };
            for _ in 0..8 { rt.frame(0.016); }
            let view = rect(&rt, "messages");
            assert!(rect(&rt, &key)[1] < view[1] - 600.0, "history must exceed the viewport");
            rt.wheel(view[0] + view[2] / 2.0, view[1] + view[3] / 2.0, 100000.0);
            rt.frame(0.016);
            let before = rect(&rt, &key)[1];
            assert!(before > view[1] + 2.0 && before < view[1] + view[3] - 2.0, "the reader sees the old bubble: {before} {view:?}");
            if !automatic {
                let (x, y) = rt.find("show-earlier-turns").expect("pressable earlier turns");
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
            }
            for _ in 0..90 { rt.frame(0.016); }
            let after = rect(&rt, &key)[1];
            assert_eq!(rt.state.earlier_turn_budgets.get("preview"), Some(&800), "one earlier page revealed");
            assert!((after - before).abs() < 1.5, "{automatic}: the old line must stay at {before}, not {after}");
        }
    }

    #[test]
    fn scrolling_to_the_older_edge_reveals_the_next_budget() {
        let mut rt = rune::Runtime::new(State::default(), |s, _| {
            let items = (0..21).flat_map(|n| std::iter::once(ledger::Item::User(format!("Question number {n}.")))
                .chain((0..60).map(move |at| ledger::Item::Assistant { item_id: format!("m_{n}_{at}"), text: format!("Answer {n}.{at}"), r#final: true }))).collect::<Vec<_>>();
            col().key("messages").w_full().h_full().scroll(ScrollSpec { stick_bottom: true })
                .on_layout_tx(|s: &mut State, r, _| s.prompt_rail.viewport_rect = r)
                .child(message_column(&items, "", &Palette::new(true), s))
        }, (1200.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(!rt.state.earlier_turn_budgets.contains_key("preview"));
        rt.update(|s, tx| { s.thread_away = true; tx.scroll_key_to("show-earlier-turns", 0.0); });
        for _ in 0..4 { rt.frame(0.05); }
        assert_eq!(rt.state.earlier_turn_budgets.get("preview"), Some(&800));
    }
}

#[cfg(test)]
#[path = "turn_foot_tests.rs"]
mod turn_foot_tests;

#[cfg(test)]
#[path = "turn_foot_notice_tests.rs"]
mod turn_foot_notice_tests;

#[cfg(test)]
#[path = "long_fold_tests.rs"]
mod long_fold_tests;
#[cfg(test)]
#[path = "a_page_runs_tests.rs"]
pub(crate) mod a_page_runs_tests;

#[cfg(test)]
#[path = "proposed_plan_answer_tests.rs"]
mod proposed_plan_answer_tests;

#[cfg(test)]
#[path = "terminal_thread_tests.rs"]
mod terminal_thread_tests;

#[cfg(test)]
#[path = "cold_start_note_tests.rs"]
mod cold_start_note_tests;

/// A running turn's thread with its live line, for the sweep's tests (working_shimmer_tests.rs).
#[cfg(test)]
pub(crate) fn tests_live_state() -> State {
    let mut s = State::default();
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_codec".into(), name: "Codec".into(), role: "Engineer".into(), runtime: None, model: None, account: None, busy: false, runs_in: "local".into(), folder: None },
        conversation: Conversation { conversation_id: Some("m_1".into()), turns: Vec::new() },
        items: Vec::new(), dir: std::path::PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot {
            running: true,
            live: locust_core::thread_view::live_line(&[], true, "2026-09-04T21:47:00.000Z", false),
            turn_metas: vec![ledger::Metadata { mission_id: "m_1".into(), ..Default::default() }],
            ..Default::default()
        },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    s
}

/// The live line drawn, and the element whose key starts with `prefix`.
#[cfg(test)]
fn tests_live_element(s: &mut State, prefix: &str) -> rune::ElementInfo {
    let taken = std::mem::take(s);
    let items = vec![ledger::Item::User("run the tests".into())];
    let mut rt = rune::Runtime::new((taken, items), |(s, items), _| message_column(items, "Codec", &Palette::new(true), s), (800.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let found = rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with(prefix)))
        .unwrap_or_else(|| panic!("no {prefix}: {:?}", rt.elements().into_iter().filter_map(|e| e.key).collect::<Vec<_>>()));
    *s = std::mem::take(&mut rt.state.0);
    found
}

#[cfg(test)]
pub(crate) fn tests_live_label(s: &mut State) -> rune::ElementInfo {
    tests_live_element(s, "live-step-label")
}

#[cfg(test)]
pub(crate) fn tests_live_face(s: &mut State) -> rune::ElementInfo {
    tests_live_element(s, "thread-face-live-")
}

#[cfg(test)]
mod user_link_tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static TEST_BODY: RefCell<String> = const { RefCell::new(String::new()) };
    }

    fn test_view(s: &State, _: &mut Cx<State>) -> El {
        let body = TEST_BODY.with(|b| b.borrow().clone());
        let items = [ledger::Item::User(body)];
        message_column(&items, "Wren", &Palette::new(true), s)
    }

    // case: makes a bare pull request in the person's message a link, and a bare issue one too
    #[test]
    fn makes_a_bare_pull_request_in_the_persons_message_a_link_and_a_bare_issue_one_too() {
        let render_msg = |body: &str| {
            TEST_BODY.with(|b| *b.borrow_mut() = body.to_owned());
            let mut rt = rune::Runtime::new(State::default(), test_view, (800.0, 300.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            rt
        };
        let says = |rt: &rune::Runtime<State>, words: &str| rt.elements().iter().any(|e| e.text.as_deref() == Some(words));
        const ISSUE: &str = "https://github.com/acme/app/issues/3";
        const PULL: &str = "https://github.com/acme/app/pull/42";

        let plain = render_msg("The first thing");
        assert!(plain.find(ISSUE).is_none());
        assert!(says(&plain, "The first thing"));

        let mut bare_issue = render_msg("See https://github.com/acme/app/issues/3");
        assert!(says(&bare_issue, "See https://github.com/acme/app/issues/3"));
        let (x, y) = bare_issue.find(ISSUE).expect("bare issue link");
        bare_issue.pointer_down(x, y);
        bare_issue.pointer_up(x, y);
        bare_issue.frame(0.0);
        assert_eq!(bare_issue.state.opened_links, [ISSUE]);

        let bare_pr = render_msg("Opened https://github.com/acme/app/pull/42 today");
        assert!(bare_pr.find(PULL).is_some(), "bare pr link");
        assert!(says(&bare_pr, "Opened https://github.com/acme/app/pull/42 today"));

        let md_issue = render_msg("See [the issue](https://github.com/acme/app/issues/3).");
        assert!(md_issue.find(ISSUE).is_some(), "markdown issue link");
        assert!(says(&md_issue, "See the issue (github.com)."));
        assert!(md_issue.find("pr-link-chip").is_none());

        // ThreadItems.tsx:67-79: any web link the person wrote opens, not only GitHub's.
        const RUN: &str = "https://ci.example.com/runs/4";
        let mut elsewhere = render_msg("Look at [the run](https://ci.example.com/runs/4) first");
        let (x, y) = elsewhere.find(RUN).expect("a link to another site");
        elsewhere.pointer_down(x, y);
        elsewhere.pointer_up(x, y);
        elsewhere.frame(0.0);
        assert_eq!(elsewhere.state.opened_links, [RUN]);
    }
}

#[cfg(test)]
#[path = "messages_orb_tests.rs"]
mod messages_orb_tests;

#[cfg(test)]
#[path = "cloud_attribution_tests.rs"]
mod cloud_attribution_tests;

#[cfg(test)]
#[path = "messages_damaged_receipt_tests.rs"]
mod messages_damaged_receipt_tests;

#[cfg(test)]
#[path = "messages_mission_view_cases.rs"]
mod messages_mission_view_cases;

#[cfg(test)]
#[path = "messages_cancellation_route_tests.rs"]
mod messages_cancellation_route_tests;

#[cfg(test)]
#[path = "other_app_origin_thread_sweep_tests.rs"]
mod other_app_origin_thread_sweep_tests;

#[cfg(test)]
#[path = "live_plan_peek_parity_tests.rs"]
mod live_plan_peek_parity_tests;

#[cfg(test)]
#[path = "nobodys_conversation_looks_like_electrons_tests.rs"]
mod nobodys_conversation_looks_like_electrons_tests;

#[cfg(test)]
#[path = "the_start_time_is_said_tests.rs"]
mod the_start_time_is_said_tests;

#[cfg(test)]
#[path = "live_line_quiet_tests.rs"]
mod live_line_quiet_tests;

#[cfg(test)]
#[path = "thread_left_edges_tests.rs"]
mod thread_left_edges_tests;

#[cfg(test)]
#[path = "cancellation_placement_tests.rs"]
mod cancellation_placement_tests;

#[cfg(test)]
#[path = "messages_sent_files_tests.rs"]
mod messages_sent_files_tests;

/// The words a person or an app gave the running turn, as their own bubble where they were given (Thread.tsx@3dd0bca:
/// 567-576): `.lc-midturn` stacks the bubble over its mark at the column's end, `--lc-space-2` apart (shell.css@3dd0bca:
/// 26289-26298), and the mark is `--lc-text-description`, muted.
pub(crate) fn said_mid_turn(said: &str, from: &str, app: Option<&str>, s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let bubble = pull_request_chip::linked_words_with_states(s, said, type_::prose(&s.settings_panel.settings.reply_size), p)
        .py(12.0)
        .px(16.0)
        .radius(crate::look::shape::MESSAGES_SAID_MID_TURN_CORNER)
        .fill(p.your_bubble);
    col()
        .w_full()
        .items_end()
        .gap(l.t.px("space-2"))
        .child(row().w_frac(BUBBLE_MAX).justify_end().child(bubble))
        .child(text(said_mid_turn_mark(from, app)).font(type_::BODY).color(p.muted))
}

/// `.lc-midturn__mark` (Thread.tsx@3dd0bca:573): an app's words say whose they are first.
pub(crate) fn said_mid_turn_mark(from: &str, app: Option<&str>) -> String {
    let whose = if from == "app" { format!("From {} · ", app.unwrap_or("an app")) } else { String::new() };
    format!("{whose}Sent while it was working · it read this at its next step")
}

#[cfg(test)]
#[path = "shown_text_rebuild_tests.rs"]
mod shown_text_rebuild_tests;

#[cfg(test)]
#[path = "thread_time_marker_tests.rs"]
mod thread_time_marker_tests;

#[cfg(test)]
#[path = "job240_prefix_memo_tests.rs"]
mod job240_prefix_memo_tests;
