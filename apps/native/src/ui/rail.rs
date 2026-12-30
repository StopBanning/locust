//! THE NARROW WINDOW'S RAIL AND THE TITLE BAR (renderer/layout.ts, Sidebar.tsx `compact`, RailFlyout.tsx,
//! railFlyout.ts, TitleBar.tsx; shell.css `.lc-shell.is-compact`, `.lc-railflyout`, `.lc-titlebar`).
//!
//! At 1199 points wide or less, unless the person chose otherwise in Settings › Appearance › Sidebar, the sidebar folds
//! to a 64-point rail: the mark (the way home), the `+`, the places as icons, a face for each teammate with how many
//! conversations sit behind it, and Settings at the foot. The rail draws no conversation rows, so hovering a face opens
//! that teammate's conversations in a card beside it, and pressing the face pins the card.
//!
//! Above everything, in both layouts, the 38-point title bar: the folder's name centred, as a Mac titles a window, and
//! at the right the browser and terminal toggles while no conversation is open, and how many turns are running.

use super::*;
use crate::conversation_list::{SidebarMission, by_live_then_recent};

fn conversations_hint() -> String {
    crate::keyboard_shortcuts::keycaps(&crate::sidebar::window_keys("Ctrl 1"), cfg!(target_os = "macos"))[0].join(" ")
}

/// COMPACT_MAX_WIDTH: at or below this width `auto` chooses the rail.
pub(super) const COMPACT_MAX_WIDTH: f32 = 1199.0;
/// RAIL_ROWS_SHOWN: the card lists this many conversations.
pub(super) const RAIL_ROWS_SHOWN: usize = 6;
/// `--lc-sidebar-rail-width`.
pub(super) const RAIL_WIDTH: f32 = 64.0;
/// `--lc-titlebar-height`.
pub(super) const TITLEBAR_HEIGHT: f32 = 38.0;
/// Sidebar.tsx:424,434: wait for intent to hover, then allow the pointer to cross to the card.
const OPEN_AFTER: f64 = 0.120;
const CLOSE_AFTER: f64 = crate::look::motion::RAIL_FLYOUT_CLOSE_MS as f64 / 1000.0;

#[derive(Clone, Copy)]
pub(super) enum HoverDelay {
    Open(f64),
    Close(f64),
}

/// resolveLayout: a chosen preference wins at every width; `auto` asks the width.
pub(super) fn compact_for(preference: &str, width: f32) -> bool {
    match preference {
        "compact" => true,
        "wide" => false,
        _ => width <= COMPACT_MAX_WIDTH,
    }
}

/// railCountBadge: drawn only past one.
pub(super) fn count_badge(count: usize) -> Option<String> {
    (count > 1).then(|| count.to_string())
}

/// shortAgo: `now`, `5m`, `2h`, `3d`, `2w`.
pub(super) fn short_ago(iso: Option<&str>, now_ms: i64) -> Option<String> {
    let at = chrono::DateTime::parse_from_rfc3339(iso?).ok()?.timestamp_millis();
    let seconds = ((now_ms - at) / 1000).max(0);
    Some(match seconds {
        s if s < 60 => "now".into(),
        s if s < 3_600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3_600),
        s if s < 604_800 => format!("{}d", s / 86_400),
        s => format!("{}w", s / 604_800),
    })
}

/// railRows: the live conversation first, then newest first; `6 of 9` when more than fits.
pub(super) fn rail_rows(missions: &[SidebarMission]) -> (Vec<SidebarMission>, String) {
    let mut ordered = missions.to_vec();
    ordered.sort_by(by_live_then_recent);
    let label = if ordered.len() > RAIL_ROWS_SHOWN {
        format!("{RAIL_ROWS_SHOWN} of {}", ordered.len())
    } else {
        ordered.len().to_string()
    };
    ordered.truncate(RAIL_ROWS_SHOWN);
    (ordered, label)
}

/// railEmptyLine.
pub(super) fn empty_line(name: &str) -> String {
    format!("Nothing yet — pick {name} and write below.")
}

/// The conversations behind one teammate's face: the rows whose turns that teammate took.
fn owned_by(s: &State, teammate: &Teammate) -> Vec<SidebarMission> {
    let theirs: std::collections::HashSet<&str> =
        s.recent.iter().filter(|r| r.teammate == teammate.name).map(|r| r.id.as_str()).collect();
    sidebar::recent_missions(s)
        .iter()
        .filter(|m| sidebar::comparison_row_visible(s, m))
        .filter(|m| {
            std::iter::once(&m.mission_id)
                .chain(m.member_ids.iter())
                .any(|id| theirs.contains(id.as_str()))
        })
        .cloned()
        .collect()
}

/// Settings › Appearance › Sidebar: Electron's `layout` setting, kept in the Rust app's own copy of the workspace
/// settings (seeded once from Electron's, then separate: changing it in one app does not change the other).
pub(super) fn choose_layout(s: &mut State, preference: &str) {
    // App.tsx:1892–1898: a rejected changeWorkspaceSettings leaves the previous choice.
    // The local write answers synchronously, so commit only its accepted, normalized layout.
    let accepted = if let Some(store) = s.data.clone() {
        match workspace_settings::write_settings(&store, &serde_json::json!({"layout": preference})) {
            Ok(settings) => settings.layout,
            Err(e) => {
                s.settings_panel.error = e;
                return;
            }
        }
    } else {
        preference.to_owned()
    };
    crate::settings_panel::local_focus_choice(s,"layout");
    s.layout_pref = accepted.clone();
    s.settings_panel.settings.layout = accepted;
}

/// The Sidebar line's words (Screens.tsx), saying which layout `auto` picked for this window.
pub(super) fn layout_lede(preference: &str, compact_now: bool) -> String {
    match preference {
        "wide" => "Full. The names beside the faces, whatever the window.".into(),
        "compact" => "Rail. Faces only, whatever the window.".into(),
        _ => format!("Auto. Following this window, currently {}.", if compact_now { "the rail" } else { "full" }),
    }
}

pub(super) fn close(s: &mut State) {
    s.rail_open = None;
    s.rail_pinned = false;
    s.rail_delay = None;
    s.rail_over_card = false;
}

fn ask_delay(s: &mut State, opening: bool, tx: &mut Tx) {
    let delay = if opening { OPEN_AFTER } else { CLOSE_AFTER };
    // Rune polls before routing the frame's queued pointer events. The
    // exact clock sampled by that poll (not the rounded motion clock)
    // is the current event frame, even after a long idle. Ask one wake
    // from that frame; no extra frame to start a second clock.
    let due = s.rail_clock + delay;
    s.rail_delay = Some(if opening { HoverDelay::Open(due) } else { HoverDelay::Close(due) });
    tx.wake_after(std::time::Duration::from_secs_f64(delay));
}

/// Sidebar.tsx:407–435: both rail and wide-strip faces use the same two deadlines.
pub(super) fn hover_face(s: &mut State, id: &str, over: bool, tx: &mut Tx) {
    if over {
        s.rail_over_face = Some(id.to_owned());
        if !s.rail_pinned {
            ask_delay(s, true, tx);
        }
    } else if s.rail_over_face.as_deref() == Some(id) {
        s.rail_over_face = None;
        s.rail_delay = None;
        if !s.rail_pinned && s.rail_open.is_some() && !s.rail_over_card {
            ask_delay(s, false, tx);
        }
    }
}

fn hover_card(s: &mut State, over: bool, tx: &mut Tx) {
    s.rail_over_card = over;
    if over {
        if matches!(s.rail_delay, Some(HoverDelay::Close(_))) {
            s.rail_delay = None;
        }
    } else if !s.rail_pinned && s.rail_open.is_some() && s.rail_over_face.is_none() {
        ask_delay(s, false, tx);
    }
}

/// Read the clock only while a deadline exists. A superseded deadline may
/// wake once, but cannot open or close a card and never schedules another wake.
pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    s.rail_clock = now;
    if s.rail_pinned {
        s.rail_delay = None;
        return false;
    }
    if !tx.shown() {
        let changed = s.rail_open.is_some();
        close(s);
        s.rail_over_face = None;
        return changed;
    }
    match s.rail_delay {
        Some(HoverDelay::Open(due)) if now >= due - 1e-6 => {
            s.rail_delay = None;
            if !crate::context_menu::is_open(s) && s.rename_id.is_none()
                && let Some(id) = &s.rail_over_face
                && s.teammates.iter().any(|mate| &mate.id == id)
            {
                let changed = s.rail_open.as_ref() != Some(id);
                s.rail_open = Some(id.clone());
                return changed;
            }
        }
        Some(HoverDelay::Close(due)) if now >= due - 1e-6 => {
            // Keep the existing hold while a menu or rename field is open;
            // its next user event resumes the close, not a repeating timer.
            if !crate::context_menu::is_open(s) && s.rename_id.is_none() {
                s.rail_delay = None;
                if s.rail_open.is_some() && s.rail_over_face.is_none() && !s.rail_over_card {
                    close(s);
                    return true;
                }
            }
        }
        _ => {}
    }
    false
}

fn place(l: &crate::look::controls::Look, icon: &'static rune::Icon, words: &str, press: fn(&mut State)) -> El {
    row()
        .w_full()
        .py(8.0)
        .center()
        .radius(crate::look::shape::RAIL_PLACE_CORNER)
        .hover(l.c("hover-surface"))
        .child(crate::look::controls::glyph(l, icon, 14.0, Some(l.c("text-secondary"))))
        .role("button").focusable(true)
        .key(format!("rail-place-{}", words.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-")))
        .label(words.to_owned())
        .help(words.to_owned())
        .on_press(move |s: &mut State| {
            close(s);
            press(s);
        })
}

pub(super) fn new_conversation(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Conversation);
    fresh_conversation(s);
}

pub(super) fn go_home(s: &mut State) {
    home_panel::open_home(s);
}

/// `.lc-shell.is-compact .lc-sidebar`: the 64-point rail.
pub(super) fn rail(s: &State, p: &Palette) -> El {
    let l = crate::window_glass::sidebar_look(s, p.dark);
    // The mark, the way home, and the `+` under it (`.lc-sidebar__brand`, stacked).
    let mark_w = 26.0_f32;
    let brand = col()
        .w_full()
        .items_center()
        .gap(8.0)
        .pt(12.0)
        .pb(10.0)
        .child(
            row()
                .key("rail-home-button")
                .w(40.0)
                .h(24.0)
                .center()
                .radius(crate::look::shape::RAIL_HOME_BUTTON)
                .hover(l.c("hover-surface"))
                .child(
                    rune::icon(&crate::look::icons::LOCUST_MARK, mark_w)
                        .color(l.c("text-primary").alpha(0.95))
                        .a11y_hidden(),
                )
                .role("button").focusable(true)
                .label("Home")
                .help("Home")
                .on_press(|s: &mut State| {
                    close(s);
                    go_home(s);
                }),
        )
        .child(
            el().key("rail-add-button")
                .on_layout(|s: &mut State, r| {
                    if s.add_menu_at != r {
                        s.add_menu_at = r;
                    }
                })
                .child(
                    crate::look::controls::head_icon(&crate::look::icons::PLUS, "Add", "Add")
                        .on_press(|s: &mut State| {
                            close(s);
                            crate::context_menu::toggle_add_menu(s, "rail-add-button", s.add_menu_at);
                        })
                        .build(l.k)
                        .expanded(crate::context_menu::is_anchored_to(s, "rail-add-button")),
                ),
        );
    // The places, one to a row (`.lc-shell.is-compact .lc-sidebar__places`). The wide sidebar's list of conversations
    // is the Board here: the rail has no list of its own.
    let places = col()
        .w_full()
        .px(8.0)
        .py(4.0)
        .child(place(&l, &crate::look::icons::INBOX, "All conversations", home_panel::open_board))
        .child(place(&l, &crate::look::icons::MESSAGE, "Rooms", crate::room_screen::open_list).key("rail-rooms"))
        .child(place(&l, &crate::look::icons::USERS, "Team", crate::people_panel::open_team).key("rail-place-teammates-memory"))
        .child(place(&l, &crate::look::icons::CLOCK, "Routines", crate::routines_panel::open));

    let selected_id = s
        .ledger
        .as_ref()
        .map(|pane| pane.header.id.clone())
        .or_else(|| s.teammates.get(s.selected).map(|t| t.id.clone()));
    let mut faces = col().w_full().pt(6.0);
    // The rail is the roster made compact (Sidebar.tsx 1511-1519): a column, with the roster's glances.
    let glances = crate::handoff_glances::roster_glances(s);
    let views = crate::teammate_faces::views(s);
    for teammate in &s.teammates {
        let owned = owned_by(s, teammate).len();
        let selected = selected_id.as_deref() == Some(teammate.id.as_str());
        let open = s.rail_open.as_deref() == Some(teammate.id.as_str());
        let id = teammate.id.clone();
        let hover_id = teammate.id.clone();
        let mut slot = el()
            .key(format!("rail-{}", teammate.id))
            .w_full()
            .h(60.0)
            .child(
                row()
                    .absolute(8.0, 6.0)
                    .w(crate::window_glass::rail_width(s) - crate::window_glass::sidebar_inset(s) - 16.0)
                    .h(48.0)
                    .center()
                    .radius(crate::look::shape::RAIL_CORNER)
                    .fill(if open { crate::window_glass::sidebar_open_row(s, p, &l) } else { crate::window_glass::sidebar_row_ground(s, p) })
                    .hover(l.c("hover-surface"))
                    .child(crate::sidebar::roster_face(s, "rail", teammate, views.get(&teammate.id), glances.get(&teammate.id).copied(), 32.0, &l)),
            );
        // The selected teammate: a 2-point lime bar on the rail's left edge.
        if selected {
            slot = slot.child(el().absolute(0.0, 12.0).size(2.0, 36.0).radius(crate::look::shape::RAIL_MARK).fill(l.c("lime")));
        }
        if let Some(badge) = count_badge(owned) {
            slot = slot.child(
                row()
                    .absolute(10.0, 8.0)
                    .min_w(14.0)
                    .h(14.0)
                    .px(3.0)
                    .center()
                    .radius(crate::look::shape::RAIL_CORNER_BG_RAISED_2)
                    .fill(l.c("bg-raised-2"))
                    .border(1.0, l.c("border-strong"))
                    .child(text(badge).font(rune::TextStyle::new(crate::look::type_::RAIL_FACE_BADGE_PX, 400.0).mono().lh(12.0)).color(l.c("text-muted")))
                    .a11y_hidden(),
            );
        }
        // The rail hides the row's words, the state among them, so it is said here (Sidebar.tsx 1466-1468): the label
        // is the hover's, the description the state in words.
        let state_words = views.get(&teammate.id).map(locust_core::face_status::state_in_words).unwrap_or_else(|| "idle".into());
        let menu_id = teammate.id.clone();
        faces = faces.child(
            slot.role("button").focusable(true).expanded(open)
                .on_secondary_press(move |s: &mut State, at, _| {
                    context_menu::open_teammate_menu(s, &menu_id, (at.x, at.y));
                })
                // Sidebar.tsx:1496–1503: no hover title in the compact rail.
                // Its flyout already says these facts; keep the AX name and state.
                .label(locust_core::teammate_tooltip::teammate_tooltip(teammate))
                .description(state_words)
                .on_hover_change(move |s: &mut State, over, tx| hover_face(s, &hover_id, over, tx))
                .on_press_tx(move |s: &mut State, tx| {
                    let pinned_here = s.rail_pinned && s.rail_open.as_deref() == Some(id.as_str());
                    select_teammate(s, &id, tx);
                    s.rail_delay = None;
                    if pinned_here {
                        close(s);
                    } else {
                        s.rail_open = Some(id.clone());
                        s.rail_pinned = true;
                    }
                }),
        );
    }

    let foot = col()
        .w_full()
        .px(8.0)
        .pt(8.0)
        .pb(12.0)
        .child(place(&l, &crate::look::icons::SETTINGS, "Settings", settings_panel::open))
        .child(place(&l, &crate::look::icons::COLUMNS, "Board", home_panel::open_board));

    col()
        .key("rail")
        .w(crate::window_glass::rail_width(s))
        .h_full()
        // Inside the panel, not against its edge (shell.css:25484-25486): nothing in any other look.
        .pl(crate::window_glass::sidebar_inset(s))
        .pb(crate::window_glass::sidebar_inset(s))
        .fill(crate::window_glass::sidebar_ground(s, p))
        .border_sides([0.0, 1.0, 0.0, 0.0], crate::window_glass::edge(s, p.hairline))
        .child(brand)
        .child(places)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(faces),
        )
        .child(foot)
}

/// The rail row’s working dot retains its shared wall-clock rhythm.
fn running_dot() -> Cycle {
    Cycle {
        period: crate::look::motion::TITLEBAR_WORKING_DOT_CYCLE_SECONDS,
        phase: 0.0,
        stops: &[(0.0, 1.0), (0.5, 0.28), (1.0, 1.0)],
        still: 1.0,
        fps: crate::look::motion::TITLEBAR_WORKING_DOT_CYCLE_FPS,
    }
}

/// RailFlyout.tsx:154–172. The shared conversation menu starts the rename; this row owns its
/// draft only while it still names this conversation. Ignore delayed submit/blur after it goes away.
fn rename_row(s: &State, mission: &SidebarMission, rename_id: &str, l: &crate::look::controls::Look) -> El {
    let draft = if s.rename_draft.focused {
        s.rename_draft.clone()
    } else {
        rune::TextEdit::new(&mission.title).html_input_max_length(org::MAX_MISSION_TITLE_LENGTH)
    };
    let id = rename_id.to_owned();
    let owner = s.rail_open.clone();
    let key = format!("rail-rename-{}", mission.mission_id);
    let title = mission.title.clone();
    let start_id = id.clone();
    let cancel_id = id.clone();
    let commit = move |s: &mut State| {
        if s.rename_id.as_deref() != Some(id.as_str()) { return; }
        let row = s.rail_open.as_ref().filter(|open| Some(*open) == owner.as_ref())
            .and_then(|open| s.teammates.iter().find(|mate| &mate.id == open))
            .and_then(|mate| owned_by(s, mate).into_iter().find(|row| conversation_list::conversation_keys(row).contains(&id)));
        let next = std::mem::take(&mut s.rename_draft);
        s.rename_id = None;
        let Some(row) = row.filter(|row| next.text.trim() != row.title) else { return };
        if let Some(store) = &s.data {
            let keys = conversation_list::conversation_keys(&row);
            let root = row.root_id.as_deref().unwrap_or(&row.mission_id);
            if let Err(words) = org::rename_conversation(store, &mut s.org, root, &keys, &next.text) {
                s.status = words;
                s.status_tone = StatusTone::Amber;
            }
        }
    };
    let commit_on_blur = commit.clone();
    text_input(&draft, l.ty.body)
        .key(key)
        .label("Name this conversation")
        .single_line()
        .w_full()
        .color(l.c("text-primary"))
        .on_edit(|s: &mut State| &mut s.rename_draft)
        .on_layout(move |s: &mut State, _| {
            if s.rename_id.as_deref() == Some(start_id.as_str()) && !s.rename_draft.focused {
                s.rename_draft = rune::TextEdit::new(&title).html_input_max_length(org::MAX_MISSION_TITLE_LENGTH);
                s.rename_draft.focused = true;
            }
        })
        .on_submit(move |s: &mut State, _| commit(s))
        .on_focus_change_before_next_input(move |s: &mut State, within, _| {
            if !within { commit_on_blur(s); }
        })
        .on_input_key(move |s: &mut State, event, tx| {
            if event.key != Key::Escape || s.rename_id.as_deref() != Some(cancel_id.as_str()) { return false; }
            s.rename_id = None;
            s.rename_draft.clear();
            tx.blur();
            true
        })
}

/// RailFlyout.tsx: the open face's conversations, beside the rail at the face's height.
pub(super) fn flyout(s: &State, p: &Palette, top: f32) -> Option<El> {
    let id = s.rail_open.as_deref()?;
    let teammate = s.teammates.iter().find(|t| t.id == id)?;
    // Drawn inside the sidebar's own element (Sidebar.tsx:1869), so its quiet words are the sidebar's.
    let l = crate::window_glass::sidebar_look(s, p.dark);
    // The flyout uses the same live, per-teammate status as the faces. It does not answer anything.
    let states = crate::teammate_faces::views(s);
    let (status, status_tone) = states.get(&teammate.id)
        .map(|view| (view.label.clone(), crate::teammate_faces::tone_color(&l, view.tone)))
        .unwrap_or_else(|| (teammate.role.clone(), l.c("text-secondary")));
    // Sidebar.tsx:1839 and RailFlyout.tsx:129–133: absent route, absent line; an own model stands by its own name.
    let route_row = teammate.runtime.as_deref().map(|runtime| {
        let model = teammate.model.as_deref().unwrap_or("");
        let route = if s.engine == Some(Kind::Native) && !native::supported(teammate) {
            agent_line(s, teammate)
        } else {
            locust_core::teammate_tooltip::route_label(runtime, model)
        };
        let mut line = row().key("rail-flyout-route").w_full().gap(4.0).center_y();
        if !locust_core::teammate_tooltip::is_own_route(model)
            && let Some(mark) = crate::look::controls::agent_mark(&l, runtime, 11.0, l.c("text-muted"))
        {
            line = line.child(mark.key("rail-flyout-runtime-mark"));
        }
        line.child(text(route).key("rail-flyout-route-label")
            .font(rune::TextStyle::new(crate::look::type_::RAIL_FLYOUT_ROUTE_PX, 400.0).mono()).color(l.c("text-muted")).shrink().truncate())
    });
    let head = row()
        .w_full()
        .gap(10.0)
        .pt(12.0)
        .px(12.0)
        .pb(10.0)
        .child(crate::look::faces::worn_face(s, "rail-flyout", &teammate.id, &teammate.name, s.looks.get(&teammate.id), 30.0, &l))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(teammate.name.clone()).font(rune::TextStyle::new(crate::look::type_::RAIL_FLYOUT_NAME_PX, 500.0)).color(l.c("text-name")))
                .child(text(status).font(rune::TextStyle::new(crate::look::type_::RAIL_FLYOUT_STATUS_PX, 400.0)).color(status_tone).w_full().truncate())
                .children(route_row),
        );
    let rule = || el().w_full().h(1.0).fill(l.c("border-hairline"));
    let owned = owned_by(s, teammate);
    let mut card = col()
        .key("rail-flyout")
        .role("dialog")
        .label(format!("{}'s conversations", teammate.name))
        .w(268.0)
        .fill(l.c("bg-raised-2"))
        .border(1.0, l.c("border-strong"))
        .radius(crate::look::shape::RAIL_FLYOUT_RAIL_FLYOUT)
        .child(head)
        .child(rule());
    // shell.css:18539, tokens.css:589,912 include Light's outer hairline.
    for shadow in l.t.shadows("shadow-menu") {
        card = card.box_shadow(shadow);
    }
    if owned.is_empty() {
        card = card.child(text(empty_line(&teammate.name)).font(rune::TextStyle::new(crate::look::type_::RAIL_FLYOUT_EMPTY_PX, 400.0)).color(l.c("text-muted")).w_full().px(12.0).py(10.0).wrap());
    } else {
        let (shown, count) = rail_rows(&owned);
        card = card.child(
            row()
                .w_full()
                .gap(8.0)
                .pt(9.0)
                .px(12.0)
                .pb(5.0)
                .center_y()
                .child(crate::look::controls::label(&l, "Conversations").grow(1.0))
                .child(text(count).font(rune::TextStyle::new(crate::look::type_::RAIL_FLYOUT_COUNT_PX, 400.0).mono()).color(l.c("text-muted"))),
        );
        let now = chrono::Utc::now().timestamp_millis();
        let open_id = s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.clone());
        let mut list = col().w_full().px(6.0).pb(6.0).gap(1.0);
        // An unpicked row paints nothing (shell.css:18631 `background: transparent`), so the frosted card shows through.
        let row_ground = if crate::window_glass::liquid(s) { Color::TRANSPARENT } else { l.c("bg-raised-2") };
        for mission in shown {
            let live = mission.phase == "running";
            let active = open_id.as_ref().is_some_and(|o| &mission.mission_id == o || mission.member_ids.contains(o));
            if let Some(rename_id) = s.rename_id.as_deref().filter(|id| conversation_list::conversation_keys(&mission).iter().any(|key| key == id)) {
                list = list.child(rename_row(s, &mission, rename_id, &l));
                continue;
            }
            // RailFlyout.tsx:150,189 uses missionPhaseView, not the full sidebar's quiet outcome dot.
            let incomplete = mission.integrity_issue_count > 0 || conversation_list::conversation_keys(&mission).iter()
                .any(|id| s.ledger_summaries.get(id).is_some_and(|summary| summary.integrity_issues));
            let dot = match mission.phase.as_str() {
                "running" => "text-primary",
                "failed" | "interrupted" => "red-text",
                "cancelled" => "text-muted",
                _ if incomplete => "amber-text",
                _ => "blue-text",
            };
            let mark = el().key(format!("rail-flyout-dot-{}", mission.mission_id))
                .size(6.0, 6.0).radius(crate::look::shape::RAIL_FLYOUT_MARK).fill(l.c(dot));
            let mark = if live { mark.cycle(running_dot()) } else { mark };
            let mut line = row()
                .key(format!("rail-row-{}", mission.mission_id))
                .w_full()
                .h(30.0)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(crate::look::shape::RAIL_FLYOUT_CONVERSATION_ROW)
                .fill(if live || active { l.c("bg-selected") } else { row_ground })
                .hover(l.c("hover-surface"))
                .child(mark);
            if mission.app_started {
                line = line.child(sidebar::app_origin_mark(s, &l, format!("rail-app-{}", mission.mission_id)));
            }
            line = line.child(
                text(sidebar::conversation_row_title(&mission.title).as_ref()).key(format!("rail-title-{}", mission.mission_id))
                    .font(rune::TextStyle::new(crate::look::type_::RAIL_FLYOUT_CONVERSATION_PX, 400.0))
                    .color(if live || active { l.c("text-name") } else { l.c("text-secondary") })
                    .grow(1.0)
                    .shrink()
                    .truncate(),
            );
            if mission.member_ids.len() > 1 {
                line = line.child(
                    text(mission.member_ids.len().to_string())
                        .font(rune::TextStyle::new(crate::look::type_::RAIL_FLYOUT_CONVERSATION_BADGE_PX, 400.0).mono())
                        .color(l.c("text-muted"))
                        .px(4.0)
                        .radius(crate::look::shape::RAIL_FLYOUT_CORNER)
                        .fill(l.c("hover-surface")),
                );
            }
            if let Some(age) = short_ago(mission.last_at.as_deref(), now) {
                line = line.child(text(age).font(rune::TextStyle::new(crate::look::type_::RAIL_FLYOUT_CONVERSATION_AGE_PX, 400.0).mono()).color(l.c("text-muted")));
            }
            let menu_id = mission.mission_id.clone();
            let menu_title = mission.title.clone();
            list = list.child(line.role("button").label(mission.title.clone()).focusable(true)
                .on_secondary_press(move |s: &mut State, at, _| {
                    s.row_menu = Some(crate::context_menu::conversation_menu(s, &menu_id, &menu_title, (at.x, at.y)));
                })
                .on_press_tx(move |s: &mut State, tx| {
                    close(s);
                    sidebar::open_sidebar_mission(s, &mission, tx);
                }));
        }
        card = card.child(list);
    }
    let action = |icon: &'static rune::Icon, words: String| {
        row()
            .w_full()
            .h(30.0)
            .px(8.0)
            .gap(9.0)
            .center_y()
            .radius(crate::look::shape::RAIL_FLYOUT_DESTINATION_ROW)
            .hover(l.c("hover-surface"))
            .child(crate::look::controls::glyph(&l, icon, 14.0, Some(l.c("text-faint"))))
            .child(text(words.clone()).font(rune::TextStyle::new(crate::look::type_::RAIL_FLYOUT_NOTICE_PX, 400.0)).color(l.c("text-secondary")).grow(1.0).shrink().truncate())
            .role("button")
            .label(words)
    };
    let new_id = teammate.id.clone();
    card = card.child(rule()).child(
        col()
            .w_full()
            .padding(6.0)
            .gap(1.0)
            .child(action(&crate::look::icons::INBOX, format!("All of {}'s conversations", teammate.name))
                .key("rail-all-theirs")
                .child(text(conversations_hint()).font(l.ty.mono).color(l.c("text-muted")))
                .focusable(true).on_press({
                    let name = teammate.name.clone();
                    move |s: &mut State| {
                        close(s);
                        home_panel::open_board_for(s, &name);
                    }
                }))
            .child(action(&crate::look::icons::PLUS, format!("New conversation with {}", teammate.name)).on_press_tx(move |s: &mut State, tx| {
                close(s);
                select_teammate(s, &new_id, tx);
                new_conversation(s);
            }))
            // The list filter, only where there is a list: the rail draws no conversation rows (Sidebar.tsx `onFilter`).
            .children((!s.layout_compact.get()).then(|| {
                let filtered = s.sidebar_face_filter.as_deref() == Some(teammate.id.as_str());
                let words = if filtered { "Show everyone’s conversations".to_owned() } else { format!("Only {}’s in the list", teammate.name) };
                let filter_id = teammate.id.clone();
                action(&crate::look::icons::SEARCH, words).key("rail-filter").on_press(move |s: &mut State| {
                    s.sidebar_face_filter = if s.sidebar_face_filter.as_deref() == Some(filter_id.as_str()) { None } else { Some(filter_id.clone()) };
                    close(s);
                })
            })),
    );
    let card = card.on_hover_change(hover_card);
    // RailFlyout.tsx:95–107: the pinned card is not modal. An outside
    // press closes it without swallowing the control being pressed, and
    // another rail slot changes the pin itself.
    let card = if s.rail_pinned {
        card.on_press_outside(|s: &mut State, target, _| {
            let rail_seat = target.is_some_and(|path| s.teammates.iter().any(|mate| {
                let rail = format!("rail-{}", mate.id);
                let face = format!("teammate-{}", mate.id);
                path.split('/').any(|part| part == rail || part == face)
            }));
            if !rail_seat { close(s); }
        })
    } else { card };
    // Beside the rail, or beside the wide sidebar's faces row.
    let left = if s.layout_compact.get() { crate::window_glass::rail_width(s) } else { crate::window_glass::sidebar_width(s) };
    Some(el().absolute(left + 8.0, (top - 6.0).max(8.0)).child(crate::window_glass::frosted_surface(s, p.dark, card)))
}

/// Everything waiting on the person in this window (`needsYou.ts::needsYou`), gathered from live approvals,
/// ended turns' open decisions, urgent Scout cards, waiting routines, and proposed memory suggestions.
pub(super) fn needs_you_items(s: &State) -> Vec<locust_core::needs_you::NeedsYouItem> {
    use locust_core::needs_you::{ApprovalInput, ConversationInput, RoutineInput, ScoutCardInput, needs_you};
    // App.tsx:8536–8543 feeds the title bar every approval, not only
    // the card in the selected thread. Use the held presentation answer
    // from the data pass (including during an unknown generation); never
    // read the engine again merely to draw or open this menu.
    let waiting = if s.engine == Some(Kind::Native) {
        s.engine_presentation.as_ref().map(|held| held.waiting.as_slice())
            .unwrap_or(&s.pending_approvals)
    } else {
        &s.pending_approvals
    };
    let approvals: Vec<ApprovalInput<'_>> = waiting
        .iter()
        .filter(|req| !s.approval_delivered.contains(&req.approval_id))
        .map(|req| ApprovalInput {
            approval_id: &req.approval_id,
            run_id: &req.mission_id,
            mission_id: &req.mission_id,
            kind: req.kind.as_str(),
            summary: &req.summary,
            detail: &req.detail,
        })
        .collect();
    let active_q = crate::decision_card::active_decision(s);
    let active_mission = s
        .ledger
        .as_ref()
        .map(|p| p.snapshot.tip.as_str())
        .filter(|id| !id.is_empty());
    // Use the collapsed rows only while there could be a recorded decision, not on each animation frame.
    let missions = if active_q.is_some() || s.ledger_summaries.values().any(|turn| turn.waiting_question.is_some()) {
        sidebar::recent_missions(s)
    } else {
        Default::default()
    };
    let mut conversations: Vec<ConversationInput<'_>> = missions.iter().filter_map(|mission| {
        let question = sidebar::recorded_waiting_question(s, mission)?;
        Some(ConversationInput { mission_id: &mission.mission_id, phase: "completed", waiting_question: Some(question) })
    }).collect();
    if let (Some(mission_id), Some((_, _, req))) = (active_mission, active_q.as_ref())
        && !conversations.iter().any(|row| row.mission_id == mission_id)
        && !missions.iter().any(|row| row.mission_id != mission_id && row.member_ids.iter().any(|id| id == mission_id))
    {
        conversations.push(ConversationInput {
            mission_id,
            phase: "completed",
            waiting_question: Some(&req.question),
        });
    }
    let scout_cards: Vec<ScoutCardInput<'_>> = s
        .scout
        .state
        .as_ref()
        .map(|st| {
            st.cards
                .iter()
                .map(|c| ScoutCardInput {
                    card_id: &c.card_id,
                    urgency: c.fact.urgency.as_str(),
                    said: &c.fact.said,
                })
                .collect()
        })
        .unwrap_or_default();
    // Each saved routine, with how many files its copy holds while it waits for Keep or Discard (App.tsx
    // `routines.map(... staged ...)`): the file's own `routineId` and `staged`, as the Routines screen reads them.
    let routines: Vec<RoutineInput<'_>> = s
        .org
        .routines
        .iter()
        .map(|r| RoutineInput { routine_id: &r.id, name: if r.name.is_empty() { "Routine" } else { &r.name }, files: r.staged_files })
        .collect();
    let memory_waiting = s
        .people_panel
        .memories
        .get("memories")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter(|m| m.get("status").and_then(|v| v.as_str()) == Some("proposed")).count())
        .unwrap_or(0);
    let active_owner = s.ledger.as_ref().map(|p| p.header.id.as_str());
    let owner_of = |mission_id: &str| -> Option<&str> {
        if active_mission == Some(mission_id) {
            return active_owner;
        }
        // The teammate's id, as a needs-you item carries it (`teammateId`): the owner the window keeps, else the one
        // the listing names (the listing names a teammate by name, so it is looked up).
        s.mission_owners.get(mission_id).map(String::as_str).or_else(|| {
            let named = s.recent.iter().find(|r| r.id == mission_id).map(|r| r.teammate.as_str()).filter(|n| !n.is_empty())?;
            s.teammates.iter().find(|t| t.id == named || t.name == named).map(|t| t.id.as_str())
        })
    };
    let name_of = |teammate_id: &str| -> Option<&str> {
        s.teammates
            .iter()
            .find(|t| t.id == teammate_id)
            .map(|t| t.name.as_str())
            .or_else(|| {
                s.ledger
                    .as_ref()
                    .filter(|p| p.header.id == teammate_id)
                    .map(|p| p.header.name.as_str())
            })
    };
    needs_you(
        &approvals,
        owner_of,
        &conversations,
        owner_of,
        |_| None,
        name_of,
        memory_waiting,
        &scout_cards,
        None,
        &routines,
    )
}

fn needs_you_action(item: &locust_core::needs_you::NeedsYouItem) -> String {
    use locust_core::needs_you::{NeedsYouPlace, needs_you_place};
    match needs_you_place(item) {
        NeedsYouPlace::Memory => "needs-you:memory".to_owned(),
        NeedsYouPlace::Home { card_id } => format!("needs-you:home:{card_id}"),
        NeedsYouPlace::Routines { routine_id } => format!("needs-you:routines:{routine_id}"),
        NeedsYouPlace::Conversation { mission_id } => format!("needs-you:conversation:{mission_id}"),
    }
}

/// Open (or toggle closed) the title bar's "Waiting for you" list (`App.tsx::openNeedsYou`).
pub(super) fn open_needs_you_menu(s: &mut State) {
    if s.row_menu.as_ref().is_some_and(|m| m.title == "Waiting for you") {
        s.row_menu = None;
        return;
    }
    let items: Vec<crate::context_menu::Item> = needs_you_items(s)
        .iter()
        .map(|item| crate::context_menu::Item::new(&locust_core::needs_you::needs_you_label(item), &needs_you_action(item)))
        .collect();
    if items.is_empty() {
        s.row_menu = None;
        return;
    }
    s.row_menu = Some(crate::context_menu::MenuState {
        x: 680.0,
        y: crate::window_glass::titlebar_height(s) + 4.0,
        title: "Waiting for you".to_owned(),
        target: String::new(),
        anchor: None,
        items,
        armed: None,
        open_sub: None,
        ..Default::default()
    });
}

/// Open the place where a "Waiting for you" item is answered (`App.tsx::answerNeedsYou`).
pub(super) fn run_needs_you_action(s: &mut State, action: &str, tx: &mut Tx) -> bool {
    if action == "needs-you:memory" {
        crate::people_panel::open(s);
        return true;
    }
    if let Some(card_id) = action.strip_prefix("needs-you:home:") {
        crate::scout_cards::reveal_card(s, card_id, tx);
        return true;
    }
    if let Some(routine_id) = action.strip_prefix("needs-you:routines:") {
        crate::routines_panel::show_routine(s, routine_id, tx);
        return true;
    }
    if let Some(mission_id) = action.strip_prefix("needs-you:conversation:") {
        peer_thread::open_mission_by_id(s, mission_id.to_owned(), tx);
        return true;
    }
    false
}

/// `.lc-runstate` and `.lc-needsyou`: `gap: var(--lc-space-3)` (6), `--lc-text-mono-caption` (11.5); `.lc-dot` 6.
pub(super) const TITLE_STATE_GAP: f32 = 6.0;
pub(super) const TITLE_STATE_SIZE: f32 = crate::look::type_::TITLE_RUN_STATE_PX;
pub(super) const TITLE_DOT: f32 = 6.0;
/// `.lc-needsyou`: `padding: 3px var(--lc-space-2)`, `border-radius: var(--lc-radius-control)`.
pub(super) const NEEDS_YOU_PAD_X: f32 = 4.0;
pub(super) const NEEDS_YOU_PAD_Y: f32 = 3.0;
pub(super) const NEEDS_YOU_RADIUS: f32 = crate::look::shape::RAIL_NEEDS_YOU_ROW;
/// `border: 1px solid transparent`: Rune draws the edge inside the box, so its room is added to the padding.
pub(super) const NEEDS_YOU_EDGE: f32 = 1.0;

/// App.tsx:3030,9372–9381 (3f8b2e0b2) puts both tools in the title only
/// when the window has no run for its shown key, separately from the active
/// count. Home clears that key (:9480–9486); a still-owned background follow-up
/// can survive the navigation without becoming the run Home is showing.
pub(super) fn title_bar(s: &State, p: &Palette, running: usize) -> El {
    let tools = pages::is(s, pages::Page::Home) || !terminal_panel::has_shown_run(s);
    build_title_bar(s, p, (tools, tools), running, needs_you_items(s).len(), true)
}

#[cfg(test)]
pub(super) fn title_bar_with_needs_you(
    s: &State,
    p: &Palette,
    toggles: bool,
    running: usize,
    needs_you: usize,
    has_list: bool,
) -> El {
    build_title_bar(s, p, (toggles, !terminal_panel::has_shown_run(s)), running, needs_you, has_list)
}

fn build_title_bar(
    s: &State, p: &Palette, (browser, terminal): (bool, bool), running: usize, needs_you: usize, has_list: bool,
) -> El {
    let l = crate::look::controls::Look::of(p);
    // Electron's title reads the window workspace (App.tsx:3602–3603,7471–7473,9372–9381;
    // main/index.ts:9488 at 3f8b2e0b2). A page covering the workroom does not make its hidden
    // conversation the workspace. While the conversation is visible, preserve Native's
    // own-folder title so it agrees with where the turn actually runs.
    let conversation_folder = if pages::is(s, pages::Page::Conversation) {
        super::thread_view::chip_folder(&super::thread_view::conversation_run_folder(s, None)).0
    } else {
        None
    };
    let folder = if pages::is(s, pages::Page::Conversation) {
        conversation_folder.as_deref()
    } else {
        s.home.folder_path.as_deref()
    };
    let name = folder.filter(|path| !path.is_empty()).map(|path| {
        std::path::Path::new(path).file_name().map(|leaf| leaf.to_string_lossy().into_owned()).unwrap_or_else(|| path.into())
    }).unwrap_or_else(|| {
        if s.home.current_version.is_empty() { "Locust".into() } else { format!("Locust {}", s.home.current_version) }
    });
    let mut right = row().gap(12.0).center_y();
    if browser {
        // `.lc-headicon` (shell.css:15856–15869): 30 square, as the workroom header boxes it.
        right = right.child(browser_panel::toggle(s, p).w(30.0).h(30.0));
    }
    if terminal {
        // App.tsx:9380: Terminal shares Browser’s mount condition.
        right = right.child(terminal_panel::toggle(s, p));
    }
    if needs_you > 0 && has_list {
        // `.lc-needsyou` (shell.css:107 at 3f8b2e0b2): the running line's mono caption in `--lc-amber-text`, gap 6,
        // padding 3 4 drawn 4 out each side (`margin: 0 calc(-1 * var(--lc-space-2))`), a 1 edge that is transparent
        // at rest and `--lc-border-strong` under the pointer (:123), radius 7. Its dot is `.lc-dot lc-tone-amber`.
        let chip = locust_core::needs_you::needs_you_chip(needs_you);
        right = right.child(
            row()
                .key("titlebar-needs-you")
                .gap(TITLE_STATE_GAP)
                .mx(-NEEDS_YOU_PAD_X)
                .px(NEEDS_YOU_PAD_X + NEEDS_YOU_EDGE)
                .py(NEEDS_YOU_PAD_Y + NEEDS_YOU_EDGE)
                .radius(NEEDS_YOU_RADIUS)
                .border(NEEDS_YOU_EDGE, Color::TRANSPARENT)
                .hover_border(l.c("border-strong"))
                .center_y()
                .child(el().key("titlebar-needs-you-dot").size(TITLE_DOT, TITLE_DOT).radius(crate::look::shape::disc_radius(TITLE_DOT)).fill(l.c("amber-text")))
                .child(text(chip.clone()).font(rune::TextStyle::new(TITLE_STATE_SIZE, 400.0).mono()).color(l.c("amber-text"))
                    .key("titlebar-needs-you-words"))
                .role("button").focusable(true)
                .label(chip)
                .on_press(|s: &mut State| open_needs_you_menu(s)),
        );
    }
    if crate::startup_running_unknown(s) {
        right = right.child(text("Running not known yet")
            .key("titlebar-running-unknown").role("status")
            .font(crate::look::type_::TITLE_RUN_STATE).color(l.c("text-muted")));
    } else if running > 0 {
        // TitleBar.tsx:44–48 mounts the dot only with a run. shell.css:478–492,7632–7635
        // pulse its primary ink from that mount with CSS's default ease, opacity only.
        let pulse = rune::LoopSpec::shifted_cycle(running_dot(), &[(0.0, 0.0), (1.0, 0.0)], rune::Easing::EASE);
        right = right.child(
            row()
                .key("titlebar-running")
                // The conditional span has no entrance/exit fade on top of the dot’s pulse.
                .transition(rune::Transition::none())
                .instant_changes()
                .gap(TITLE_STATE_GAP)
                .center_y()
                .child(
                    el().key("titlebar-working-dot").size(TITLE_DOT, TITLE_DOT).radius(crate::look::shape::disc_radius(TITLE_DOT)).fill(l.c("text-primary")).looping(pulse),
                )
                .child(text(format!("{running} running")).font(rune::TextStyle::new(TITLE_STATE_SIZE, 400.0).mono()).color(l.c("text-muted"))
                    .key("titlebar-running-words")),
        );
    }
    let mut left=el().w(0.0).grow(1.0);
    let title=text(name).key("titlebar-workspace-name").font(rune::TextStyle::new(crate::look::type_::RAIL_WINDOW_MENU_LABEL_PX, 600.0)).color(l.c("text-muted")).truncate();
    let leading_seat=crate::window_glass::zoomed_leading_seat(s);
    let mut controls=row().grow(1.0).justify_end();
    // Electron's 1fr auto 1fr title grid (shell.css:60–90) gives the
    // right track its intrinsic minimum. At enlarged non-Mac zoom, do not
    // force that track to zero width: it can push the title left rather
    // than paint its first button over the title. Keep the old normal-size
    // geometry and the native-chrome scroll lane exactly as before.
    if s.settings_panel.view_zoom.level()==0.0 || leading_seat.is_some() {
        controls=controls.w(0.0);
    }
    if let Some(seat)=leading_seat {
        // The twelve-point padding is already outside the seat. At extreme
        // zoom the title and right controls must give way, not paint or hit
        // under the OS buttons. Controls remain in a real scroll lane.
        left=left.min_w((seat-12.0).max(0.0));
        controls=controls.min_w(0.0).scroll_x();
    }
    row()
        .key("titlebar")
        .w_full()
        .h(crate::window_glass::titlebar_height(s))
        .px(12.0)
        .center_y()
        .fill(crate::window_glass::title_bar_ground(s, p, &l))
        .border_sides([0.0, 0.0, 1.0, 0.0], crate::window_glass::edge(s, l.c("border-hairline")))
        .window_drag()
        .child(left)
        .child(title)
        .child(controls.child(right.no_window_drag()))
}

#[cfg(test)]
#[path = "rail_flyout_tests.rs"]
mod rail_flyout_tests;

#[cfg(test)]
#[path = "title_bar_needs_you_tests.rs"]
mod title_bar_needs_you_tests;

#[cfg(test)]
#[path = "title_bar_port_tests.rs"]
mod title_bar_port_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn mission(id: &str, phase: &str, at: &str) -> SidebarMission {
        SidebarMission {
            mission_id: id.into(),
            title: id.into(),
            phase: phase.into(),
            last_at: Some(at.into()),
            root_id: None,
            member_ids: vec![id.into()],
            owner_id: None,
            said: String::new(),
            nested_under: None,
            integrity_issue_count: 0,
            needs_you: false,
            app_started: false,
        }
    }

    #[test]
    fn the_rail_follows_the_width_unless_someone_chose() {
        assert!(compact_for("auto", 1100.0) && compact_for("auto", 1199.0) && !compact_for("auto", 1200.0));
        assert!(compact_for("compact", 1600.0) && !compact_for("wide", 900.0));
        assert_eq!(layout_lede("auto", true), "Auto. Following this window, currently the rail.");
        assert_eq!(layout_lede("wide", true), "Full. The names beside the faces, whatever the window.");
    }

    // ---- layout.test.ts ----
    // case: follows the width when nobody has chosen
    // case: covers the smallest window the app will open
    // case: lets a choice win at every width, in both directions
    // case: recognises only the three preferences it can honour
    #[test]
    fn the_layout_follows_the_width_covers_the_smallest_window_and_a_choice_wins() {
        assert!(compact_for("auto", 1120.0) && compact_for("auto", COMPACT_MAX_WIDTH));
        assert!(!compact_for("auto", COMPACT_MAX_WIDTH + 1.0) && !compact_for("auto", 1920.0));
        assert!(compact_for("auto", locust_core::window_bounds::MIN_WINDOW_WIDTH as f32), "the smallest window gets the rail");
        assert!(!compact_for("wide", 1120.0) && !compact_for("wide", 800.0));
        assert!(compact_for("compact", 1920.0) && compact_for("compact", 3840.0));
        for good in ["auto", "compact", "wide"] {
            let read = locust_core::workspace_settings::parse_settings(&serde_json::json!({"layout": good}));
            assert_eq!(read.layout, good);
        }
        for bad in [serde_json::json!("rail"), serde_json::json!(""), serde_json::Value::Null, serde_json::json!(1), serde_json::json!({})] {
            let read = locust_core::workspace_settings::parse_settings(&serde_json::json!({"layout": bad}));
            assert_eq!(read.layout, "auto", "{bad}");
        }
    }

    // App.tsx:1892–1898: chooseLayout restores the previous choice when the settings write refuses.
    // Press the actual Appearance radios against a private malformed file and a refusal to acquire its write lock.
    #[test]
    fn job208_layout_write_refusal_keeps_the_drawn_previous_sidebar_choice() {
        use rune::{Env, Runtime};
        let dir = crate::tests::TempDir::new();
        let store = crate::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
        workspace_settings::write_settings(&store, &serde_json::json!({"layout":"wide"})).unwrap();
        let mut s = State::default();
        s.data = Some(store.clone());
        s.layout_pref = "wide".into();
        s.settings_panel.settings.layout = "wide".into();
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Appearance);
        fn draw(s: &State, _: &mut Cx<State>) -> El {
            crate::settings_panel::view(s, &Palette::new(true))
        }
        let mut rt = Runtime::new(s, draw, (1200.0, 4000.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let press = |rt: &mut Runtime<State>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.pointer_move(0.0, 0.0);
            for _ in 0..30 { rt.frame(0.016); }
        };
        let assert_drawn_choice = |rt: &Runtime<State>, picked: &str, lede: &str| {
            let elements = rt.elements();
            let raised = crate::look::tokens(true).color("segment-thumb");
            for choice in ["auto", "wide", "compact"] {
                let key = format!("settings-sidebar-{choice}");
                let radio = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).unwrap();
                assert_eq!(radio.role, "radio");
                assert!(radio.visible[2] > 0.0 && radio.visible[3] > 0.0, "the radio is drawn");
                assert_eq!(radio.fill == raised, choice == picked, "selected radio: {choice}");
            }
            assert!(elements.iter().any(|e| !e.exiting && e.text.as_deref() == Some(lede)), "missing drawn choice: {lede}");
        };

        // A working press proves this mounted control actually saves and changes what is drawn.
        press(&mut rt, "settings-sidebar-compact");
        assert_drawn_choice(&rt, "compact", "Rail. Faces only, whatever the window.");
        assert_eq!(workspace_settings::load(&store).unwrap().layout, "compact");

        let file = store.root().join("teammates.json");
        let valid = std::fs::read(&file).unwrap();
        std::fs::write(&file, b"not JSON").unwrap();
        press(&mut rt, "settings-sidebar-wide");
        assert_drawn_choice(&rt, "compact", "Rail. Faces only, whatever the window.");
        assert_eq!((rt.state.layout_pref.as_str(), rt.state.settings_panel.settings.layout.as_str()), ("compact", "compact"));
        assert_eq!(std::fs::read(&file).unwrap(), b"not JSON");

        // The record is readable again, but the writer cannot open its lock. No permission-dependent fixture or wait.
        std::fs::write(&file, &valid).unwrap();
        let lock = store.root().join("teammates.json.lock");
        std::fs::remove_file(&lock).unwrap();
        std::fs::create_dir(&lock).unwrap();
        assert_eq!(workspace_settings::load(&store).unwrap().layout, "compact");
        press(&mut rt, "settings-sidebar-wide");
        assert_drawn_choice(&rt, "compact", "Rail. Faces only, whatever the window.");
        assert_eq!((rt.state.layout_pref.as_str(), rt.state.settings_panel.settings.layout.as_str()), ("compact", "compact"));
        assert_eq!(std::fs::read(&file).unwrap(), valid);
    }

    #[test]
    fn the_card_says_what_electron_says() {
        assert_eq!(count_badge(1), None);
        assert_eq!(count_badge(2).as_deref(), Some("2"));
        let now = chrono::DateTime::parse_from_rfc3339("2026-11-11T12:00:00Z").unwrap().timestamp_millis();
        let ago = |iso: &str| short_ago(Some(iso), now).unwrap();
        assert_eq!(ago("2026-11-11T11:59:30Z"), "now");
        assert_eq!(ago("2026-11-11T11:55:00Z"), "5m");
        assert_eq!(ago("2026-11-11T09:00:00Z"), "3h");
        assert_eq!(ago("2026-11-08T12:00:00Z"), "3d");
        assert_eq!(ago("2026-10-21T12:00:00Z"), "3w");
        assert_eq!(short_ago(Some("not a time"), now), None);
        let many: Vec<_> = (0..9).map(|i| mission(&format!("m{i}"), if i == 4 { "running" } else { "completed" }, &format!("2026-11-0{}T10:00:00Z", i + 1))).collect();
        let (shown, label) = rail_rows(&many);
        assert_eq!(label, "6 of 9");
        assert_eq!(shown.len(), 6);
        assert_eq!(shown[0].mission_id, "m4", "the live one first");
        assert_eq!(shown[1].mission_id, "m8", "then newest first");
        assert_eq!(empty_line("Wren"), "Nothing yet — pick Wren and write below.");
    }
}

#[cfg(any(test, feature = "tooling"))]
/// The rail with Scout's card pinned open beside it, over Home.
pub(super) fn flyout_scene(s: &mut State) {
    home_panel::home_scene(s);
    s.rail_open = s.teammates.last().map(|t| t.id.clone());
    s.rail_pinned = true;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn flyout_light_scene(s: &mut State) {
    flyout_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// Settings › Appearance with the Sidebar line, the rail chosen.
pub(super) fn sidebar_setting_scene(s: &mut State) {
    settings_panel::scene(s);
    s.layout_pref = "compact".into();
}

#[cfg(test)]
#[path = "rail_can_be_used_tests.rs"]
mod rail_can_be_used_tests;

#[cfg(all(test, unix))]
#[path = "attention_rail_tests.rs"]
mod attention_rail_tests;

#[cfg(test)]
#[path = "rail_flyout_tone_tests.rs"]
mod rail_flyout_tone_tests;

#[cfg(test)]
#[path = "rail_audit_103_tests.rs"]
mod rail_audit_103_tests;
