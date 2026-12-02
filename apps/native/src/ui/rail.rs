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

/// COMPACT_MAX_WIDTH: at or below this width `auto` chooses the rail.
pub(super) const COMPACT_MAX_WIDTH: f32 = 1199.0;
/// RAIL_ROWS_SHOWN: the card lists this many conversations.
pub(super) const RAIL_ROWS_SHOWN: usize = 6;
/// `--lc-sidebar-rail-width`.
pub(super) const RAIL_WIDTH: f32 = 64.0;
/// `--lc-titlebar-height`.
pub(super) const TITLEBAR_HEIGHT: f32 = 38.0;
/// How long the card waits after the pointer leaves before it closes (Sidebar.tsx railLeave).
const CLOSE_AFTER_MS: u128 = 160;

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
    sidebar::recent_as_missions(s)
        .into_iter()
        .filter(|m| sidebar::comparison_row_visible(s, m))
        .filter(|m| {
            std::iter::once(&m.mission_id)
                .chain(m.member_ids.iter())
                .any(|id| s.recent.iter().any(|r| &r.id == id && r.teammate == teammate.name))
        })
        .collect()
}

/// Settings › Appearance › Sidebar: Electron's `layout` setting, kept in the Rust app's own copy of the workspace
/// settings (seeded once from Electron's, then separate: changing it in one app does not change the other).
pub(super) fn choose_layout(s: &mut State, preference: &str) {
    s.layout_pref = preference.to_owned();
    s.settings_panel.settings.layout = preference.to_owned();
    if let Some(store) = s.data.clone() {
        match workspace_settings::load(&store) {
            Ok(mut settings) => {
                settings.layout = preference.to_owned();
                if let Err(e) = workspace_settings::save(&store, &settings) {
                    s.settings_panel.error = e;
                }
            }
            Err(e) => s.settings_panel.error = e,
        }
    }
}

/// The Sidebar line's words (Screens.tsx), saying which layout `auto` picked for this window.
pub(super) fn layout_lede(preference: &str, compact_now: bool) -> String {
    match preference {
        "wide" => "Full. The names beside the faces, whatever the window.".into(),
        "compact" => "Rail. Faces only, whatever the window.".into(),
        _ => format!("Auto. Following this window, currently {}.", if compact_now { "the rail" } else { "full" }),
    }
}

fn close(s: &mut State) {
    // The card going takes the field in it with it, and a field that loses focus commits (RailFlyout.tsx `onBlur`).
    if s.layout_compact.get() {
        commit_rename(s);
    }
    s.rail_open = None;
    s.rail_pinned = false;
    s.rail_left_at = None;
}

/// Closes a card the pointer left, once it has been gone long enough to not be on its way into the card.
pub(super) fn poll(s: &mut State) -> bool {
    if s.rail_pinned || s.rail_open.is_none() || s.rail_over_face.is_some() || s.rail_over_card {
        return false;
    }
    if s.rail_left_at.is_some_and(|t| t.elapsed().as_millis() >= CLOSE_AFTER_MS) {
        close(s);
        return true;
    }
    false
}

fn place(l: &crate::look::controls::Look, icon: &'static rune::Icon, words: &str, press: fn(&mut State)) -> El {
    row()
        .w_full()
        .py(8.0)
        .center()
        .radius(7.0)
        .hover(l.c("hover-surface"))
        .child(crate::look::controls::glyph(l, icon, 14.0, Some(l.c("text-secondary"))))
        .role("button")
        .key(format!("rail-place-{}", words.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-")))
        .label(words.to_owned())
        .help(words.to_owned())
        .on_press(move |s: &mut State| {
            close(s);
            crate::pages::close_all(s);
            press(s);
        })
}

pub(super) fn new_conversation(s: &mut State) {
    crate::room_screen::close(s);
    s.home.home_open = false;
    s.home.board_open = false;
    s.settings_panel.open = false;
    s.people_panel.open = false;
    s.routines.open = false;
    fresh_conversation(s);
}

pub(super) fn go_home(s: &mut State) {
    s.settings_panel.open = false;
    s.people_panel.open = false;
    s.routines.open = false;
    home_panel::open_home(s);
}

/// `.lc-shell.is-compact .lc-sidebar`: the 64-point rail.
pub(super) fn rail(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::new(p.dark);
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
                .radius(7.0)
                .hover(l.c("hover-surface"))
                .child(
                    rune::icon(&crate::look::icons::LOCUST_MARK, mark_w)
                        .color(l.c("text-primary").alpha(0.95))
                        .a11y_hidden(),
                )
                .role("button")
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
        .child(place(&l, &crate::look::icons::USERS, "Teammates & Memory", crate::people_panel::open))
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
                    .w(RAIL_WIDTH - 16.0)
                    .h(48.0)
                    .center()
                    .radius(9.0)
                    .fill(if open { l.c("bg-selected") } else { crate::window_glass::sidebar_row_ground(s, p) })
                    .hover(l.c("hover-surface"))
                    .child(crate::sidebar::roster_face(s, "rail", teammate, views.get(&teammate.id), glances.get(&teammate.id).copied(), 32.0, &l)),
            );
        // The selected teammate: a 2-point lime bar on the rail's left edge.
        if selected {
            slot = slot.child(el().absolute(0.0, 12.0).size(2.0, 36.0).radius(1.0).fill(l.c("lime")));
        }
        if let Some(badge) = count_badge(owned) {
            slot = slot.child(
                row()
                    .absolute(10.0, 8.0)
                    .min_w(14.0)
                    .h(14.0)
                    .px(3.0)
                    .center()
                    .radius(7.0)
                    .fill(l.c("bg-raised-2"))
                    .border(1.0, l.c("border-strong"))
                    .child(text(badge).font(rune::TextStyle::new(9.5, 400.0).mono().lh(12.0)).color(l.c("text-muted")))
                    .a11y_hidden(),
            );
        }
        // The rail hides the row's words, the state among them, so it is said here (Sidebar.tsx 1466-1468): the label
        // is the hover's, the description the state in words.
        let state_words = views.get(&teammate.id).map(locust_core::face_status::state_in_words).unwrap_or_else(|| "idle".into());
        faces = faces.child(
            slot.role("button")
                .help(locust_core::teammate_tooltip::teammate_tooltip(teammate))
                .label(locust_core::teammate_tooltip::teammate_tooltip(teammate))
                .description(state_words)
                .on_hover_change(move |s: &mut State, over, _| {
                    // Which face the pointer is on: leaving one after entering the next, in either order, keeps a card.
                    if over {
                        s.rail_over_face = Some(hover_id.clone());
                        if !s.rail_pinned {
                            s.rail_open = Some(hover_id.clone());
                        }
                    } else if s.rail_over_face.as_deref() == Some(hover_id.as_str()) {
                        s.rail_over_face = None;
                        s.rail_left_at = Some(std::time::Instant::now());
                    }
                })
                .on_press_tx(move |s: &mut State, tx| {
                    let pinned_here = s.rail_pinned && s.rail_open.as_deref() == Some(id.as_str());
                    select_teammate(s, &id, tx);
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
        .w(RAIL_WIDTH)
        .h_full()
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

/// RailFlyout.tsx: the open face's conversations, beside the rail at the face's height.
pub(super) fn flyout(s: &State, p: &Palette, top: f32) -> Option<El> {
    let id = s.rail_open.as_deref()?;
    let teammate = s.teammates.iter().find(|t| t.id == id)?;
    let l = crate::look::controls::Look::new(p.dark);
    // The flyout uses the same live, per-teammate status as the faces. It does not answer anything.
    let states = crate::teammate_faces::views(s);
    let (status, status_tone) = states.get(&teammate.id)
        .map(|view| (view.label.clone(), crate::teammate_faces::tone_color(&l, view.tone)))
        .unwrap_or_else(|| (teammate.role.clone(), l.c("text-secondary")));
    let route = agent_line(s, teammate);
    let mut route_row = row().w_full().gap(4.0).center_y();
    if let Some(mark) = crate::look::controls::agent_mark(&l, teammate.runtime.as_deref().unwrap_or("codex"), 11.0, l.c("text-muted")) {
        route_row = route_row.child(mark);
    }
    route_row = route_row.child(text(route).font(rune::TextStyle::new(10.5, 400.0).mono()).color(l.c("text-muted")).shrink().truncate());
    let head = row()
        .w_full()
        .gap(10.0)
        .pt(12.0)
        .px(12.0)
        .pb(10.0)
        .child(crate::look::faces::face(s.image_cache.as_deref(), &teammate.id, &teammate.name, s.looks.get(&teammate.id), 30.0, s.settings_panel.settings.terminal_faces, &l))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(teammate.name.clone()).font(rune::TextStyle::new(14.5, 500.0)).color(l.c("text-name")))
                .child(text(status).font(rune::TextStyle::new(13.0, 400.0)).color(status_tone).w_full().truncate())
                .child(route_row),
        );
    let rule = || el().w_full().h(1.0).fill(l.c("border-hairline"));
    let owned = owned_by(s, teammate);
    let mut card = col()
        .key("rail-flyout")
        .w(268.0)
        .fill(l.c("bg-raised-2"))
        .border(1.0, l.c("border-strong"))
        // `* { box-sizing: border-box }` (shell.css:10-13): the 268 holds the 1px border, and everything in the card
        // sits inside it; rune's border takes no layout room, so the card keeps it as padding.
        .padding(1.0)
        .radius(12.0)
        .shadow(if p.dark { 24.0 } else { 18.0 }, if p.dark { 60.0 } else { 48.0 }, Color::BLACK.alpha(if p.dark { 0.6 } else { 0.16 }))
        .child(head)
        .child(rule());
    if owned.is_empty() {
        // `.lc-railflyout__empty` (shell.css:18671 at 3f8b2e0b2): `padding: 2px 12px 12px`.
        card = card.child(
            col().key("rail-empty").w_full().pt(FLYOUT_EMPTY_PAD[0]).px(FLYOUT_EMPTY_PAD[1]).pb(FLYOUT_EMPTY_PAD[2])
                .child(text(empty_line(&teammate.name)).key("rail-empty-words").font(rune::TextStyle::new(13.0, 400.0)).color(l.c("text-muted")).w_full().wrap()),
        );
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
                // `<span className="lc-fieldlabel">Conversations</span>` (RailFlyout.tsx:144): `.lc-fieldlabel`
                // (shell.css:10815) is the description size, weight 600, text-secondary, in its own case.
                .child(text("Conversations").key("rail-conversations").font(field_label(&l)).color(l.c("text-secondary")))
                // `.lc-railflyout__count { margin-left: auto }` (shell.css:18595): the count at the row's right end.
                .child(row().grow(1.0).justify_end().child(text(count).key("rail-count").font(mono_label(&l)).color(l.c("text-muted")))),
        );
        let now = chrono::Utc::now().timestamp_millis();
        let open_id = s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.clone());
        let mut list = col().w_full().px(6.0).pb(6.0).gap(1.0);
        for mission in shown {
            let live = mission.phase == "running";
            let active = open_id.as_ref().is_some_and(|o| &mission.mission_id == o || mission.member_ids.contains(o));
            // The row becomes the field while it is the one being renamed (RailFlyout.tsx:157-180, M35).
            let renaming = s.rename_id.as_deref().filter(|id| !id.starts_with('@'))
                .is_some_and(|id| mission.mission_id == id || mission.member_ids.iter().any(|m| m == id));
            if renaming {
                list = list.child(rename_field(s, &l, &mission));
                continue;
            }
            // `<span className={`lc-dot lc-tone-${view.tone}${live ? ' is-pulsing' : ''}`} />` (RailFlyout.tsx:187), the
            // tone `missionPhaseView` gives (status.ts:490-507), with no list quieting: a finished one is blue.
            let view = crate::missions_screen::mission_phase_view(&mission.phase, mission.integrity_issue_count > 0);
            let mut dot = el().key(format!("rail-dot-{}", mission.mission_id)).size(6.0, 6.0).radius(3.0).fill(tone_ink(&l, view.tone));
            if live {
                dot = dot.cycle(PULSE);
            }
            let mut line = row()
                .key(format!("rail-row-{}", mission.mission_id))
                .w_full()
                .h(30.0)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(7.0)
                .fill(if live || active { l.c("bg-selected") } else { l.c("bg-raised-2") })
                .child(dot);
            // `.lc-railflyout__row.is-live` comes after `:hover` at the same weight, so a live or open row keeps its fill.
            if !(live || active) {
                line = line.hover(l.c("hover-surface"));
            }
            if mission.app_started {
                line = line.child(sidebar::app_origin_mark(s, &l, format!("rail-app-{}", mission.mission_id)));
            }
            line = line.child(
                text(mission.title.clone()).key(format!("rail-title-{}", mission.mission_id))
                    .font(rune::TextStyle::new(13.0, 400.0))
                    .color(if live || active { l.c("text-name") } else { l.c("text-secondary") })
                    .grow(1.0)
                    .shrink()
                    .truncate(),
            );
            if mission.member_ids.len() > 1 {
                line = line.child(
                    text(mission.member_ids.len().to_string())
                        .font(mono_label(&l))
                        .color(l.c("text-muted"))
                        .px(4.0)
                        .radius(4.0)
                        .fill(l.c("hover-surface")),
                );
            }
            if let Some(age) = short_ago(mission.last_at.as_deref(), now) {
                line = line.child(text(age).font(mono_label(&l)).color(l.c("text-muted")));
            }
            let (menu_id, menu_title) = (mission.mission_id.clone(), mission.title.clone());
            list = list.child(line.role("button").label(mission.title.clone())
                .on_press_tx(move |s: &mut State, tx| {
                    close(s);
                    sidebar::open_sidebar_mission(s, &mission, tx);
                })
                // The same conversation menu the sidebar's rows open, at the pointer (RailFlyout.tsx:181-185), so Save
                // the record and Rename are reachable from the rail.
                .on_secondary_press(move |s: &mut State, at: rune::PointerPress, _| {
                    if sidebar::still_listed(s, &menu_id) {
                        s.row_menu = Some(crate::context_menu::conversation_menu(s, &menu_id, &menu_title, (at.x, at.y)));
                    }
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
            .radius(7.0)
            .hover(l.c("hover-surface"))
            .child(crate::look::controls::glyph(&l, icon, 14.0, Some(l.c("text-faint"))))
            .child(text(words.clone()).font(rune::TextStyle::new(13.0, 400.0)).color(l.c("text-secondary")).grow(1.0).shrink().truncate())
            .role("button")
            .label(words)
    };
    let new_id = teammate.id.clone();
    card = card.child(rule()).child(
        col()
            .w_full()
            .padding(6.0)
            .gap(1.0)
            .child(action(&crate::look::icons::INBOX, format!("All of {}'s conversations", teammate.name)).key("rail-all-theirs")
                // `<span className="lc-mono lc-railflyout__key">Ctrl 1</span>` (RailFlyout.tsx:211), `.lc-railflyout__key`
                // (shell.css:18716): the mono label size, muted.
                .child(text(ALL_THEIRS_KEY).key("rail-all-theirs-key").font(mono_label(&l)).color(l.c("text-muted")))
                .on_press({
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
    let card = card.on_hover_change(|s: &mut State, over, _| {
        s.rail_over_card = over;
        if !over {
            s.rail_left_at = Some(std::time::Instant::now());
        }
    });
    // Beside the rail, or beside the wide sidebar's faces row.
    let left = if s.layout_compact.get() { RAIL_WIDTH } else { crate::window_glass::sidebar_width(s) };
    let placed = el().absolute(left + 8.0, (top - 6.0).max(8.0)).child(card);
    if !s.rail_pinned {
        return Some(placed);
    }
    // PINNED, A PRESS OUTSIDE CLOSES IT, BUT NOT ONE ON THE RAIL (RailFlyout.tsx:93-111): Esc or a mousedown anywhere
    // outside the card unpins, except on a `.lc-railslot`, whose own press moves the card to that face or closes it.
    // The card is not modal: the rail beside it stays live, so another face opens its card in one press.
    Some(
        el().key("rail-flyout-layer")
            .role("none")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .child(
                el().key("rail-flyout-outside")
                    .role("none")
                    .absolute(left, 0.0)
                    .w_full()
                    .h_full()
                    .on_press(close)
                    .on_secondary_press(|s: &mut State, _, _| close(s)),
            )
            // A press inside the card is not outside: the card takes it, so it never reaches the layer under it.
            .child(placed.role("none").on_press(|_: &mut State| {}).on_secondary_press(|_: &mut State, _, _| {})),
    )
}

/// `lcPulse 1.6s` (shell.css:478 `.lc-dot.is-pulsing`) on shell.css's own keyframes (:7641, the later of the two, so
/// they win over tokens.css's): 1, 0.28 half way, 1.
const PULSE: Cycle = Cycle { period: 1.6, phase: 0.0, stops: &[(0.0, 1.0), (0.5, 0.28), (1.0, 1.0)], still: 1.0, fps: 30.0 };

/// What "All of X's conversations" says at its right (RailFlyout.tsx:211), as Electron writes it on every platform.
const ALL_THEIRS_KEY: &str = "Ctrl 1";

/// `.lc-railflyout__empty { padding: 2px 12px 12px }` (shell.css:18671 at 3f8b2e0b2): top, sides, bottom.
const FLYOUT_EMPTY_PAD: [f32; 3] = [2.0, 12.0, 12.0];

/// `.lc-fieldlabel` (shell.css:10815): `--lc-text-description`, weight 600.
fn field_label(l: &crate::look::controls::Look) -> rune::TextStyle {
    rune::TextStyle { weight: 600.0, line_height: 0.0, ..l.ty.body }
}

/// `--lc-text-mono-label` in the mono face at 400 (`.lc-railflyout__count`, `__age`, `__turns`, `__key`).
fn mono_label(l: &crate::look::controls::Look) -> rune::TextStyle {
    rune::TextStyle { size: l.t.px("text-mono-label"), ..l.ty.mono }
}

/// `.lc-tone-<tone>.lc-tone-<tone>` (shell.css:19011-19033): the colour a `.lc-dot` takes as `currentColor`.
fn tone_ink(l: &crate::look::controls::Look, tone: &str) -> Color {
    l.c(match tone {
        "live" => "text-primary",
        "blue" => "blue-text",
        "amber" => "amber-text",
        "red" => "red-text",
        _ => "text-muted",
    })
}

/// The row as a rename field (`.lc-railflyout__list > .lc-railflyout__rename`, shell.css:18612): the row's own 30 and
/// its 0 8 inset, the description size, `.lc-input`'s edge and ground (shell.css:10821). Enter commits, Escape
/// abandons, losing focus commits; a name the same as the title it had renames nothing (RailFlyout.tsx:161-176).
fn rename_field(s: &State, l: &crate::look::controls::Look, mission: &SidebarMission) -> El {
    text_input(&s.rename_draft, rune::TextStyle { line_height: 0.0, ..l.ty.body })
        .key(format!("rail-rename-{}", mission.mission_id))
        .label("Name this conversation")
        .w_full()
        .h(30.0)
        .px(8.0 + 1.0)
        .center_y()
        .radius(l.t.px("radius-button"))
        .border(1.0, l.c("border-card"))
        .fill(l.c("bg-raised"))
        .color(l.c("text-primary"))
        .on_edit(|s: &mut State| &mut s.rename_draft)
        .on_submit(|s: &mut State, _| commit_rename(s))
        .on_input_key(|s: &mut State, key, _| {
            if key.key != Key::Escape {
                return false;
            }
            s.rename_id = None;
            s.rename_draft.clear();
            true
        })
        .on_physical_input(|s: &mut State, event, _| {
            if matches!(event, rune::PhysicalInput::FocusLost) {
                commit_rename(s);
            }
            false
        })
}

/// The flyout's rename, ended (RailFlyout.tsx `commit`): the field goes, and the name is written only if it is not the
/// title the row had. A commit that lands after the field already went (a second Enter, a close after Escape) writes
/// nothing.
fn commit_rename(s: &mut State) {
    let Some(id) = s.rename_id.clone().filter(|id| !id.starts_with('@')) else { return };
    let title = sidebar::recent_as_missions(s).into_iter()
        .find(|m| m.mission_id == id || m.member_ids.iter().any(|k| k == &id))
        .map(|m| m.title);
    let next = s.rename_draft.text.clone();
    s.rename_id = None;
    s.rename_draft.clear();
    if title.is_some_and(|title| next.trim() != title) {
        sidebar::rename_listed(s, &id, &next);
    }
}

/// Whose card a conversation's row sits in: the teammate whose face holds it (`owned_by`).
pub(super) fn owner_of_row(s: &State, id: &str) -> Option<String> {
    s.teammates.iter()
        .find(|t| owned_by(s, t).iter().any(|m| m.mission_id == id || m.member_ids.iter().any(|k| k == id)))
        .map(|t| t.id.clone())
}

/// Everything waiting on the person in this window (`needsYou.ts::needsYou`), gathered from live approvals,
/// ended turns' open decisions, urgent Scout cards, waiting routines, and proposed memory suggestions.
pub(super) fn needs_you_items(s: &State) -> Vec<locust_core::needs_you::NeedsYouItem> {
    use locust_core::needs_you::{ApprovalInput, ConversationInput, RoutineInput, ScoutCardInput, needs_you};
    let approvals: Vec<ApprovalInput<'_>> = s
        .pending_approval
        .iter()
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
        sidebar::recent_as_missions(s)
    } else {
        Vec::new()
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

thread_local! {
    /// Where the title bar's needs-you chip was last laid out: the box its list hangs from (Electron measures the chip
    /// on the press, `anchor.getBoundingClientRect()`; Rune hands a press no rect, so the layout keeps it).
    static NEEDS_YOU_AT: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([0.0, 0.0, 0.0, TITLEBAR_HEIGHT]) };
}

/// How far under the chip its list opens (App.tsx:8781 `y: box.bottom + 4`).
pub(super) const NEEDS_YOU_MENU_DROP: f32 = 4.0;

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
    // Hung from the chip: its left edge, 4 under it (App.tsx:8777-8781, `x: box.left, y: box.bottom + 4`).
    let chip = NEEDS_YOU_AT.with(|at| at.get());
    s.row_menu = Some(crate::context_menu::MenuState {
        x: chip[0],
        y: chip[1] + chip[3] + NEEDS_YOU_MENU_DROP,
        title: "Waiting for you".to_owned(),
        target: String::new(),
        anchor: None,
        items,
        armed: None,
        open_sub: None,
    });
}

/// Open the place where a "Waiting for you" item is answered (`App.tsx::answerNeedsYou`).
pub(super) fn run_needs_you_action(s: &mut State, action: &str, tx: &mut Tx) -> bool {
    if action == "needs-you:memory" {
        crate::people_panel::open(s);
        return true;
    }
    if let Some(card_id) = action.strip_prefix("needs-you:home:") {
        s.scout.focus_card_id = Some(card_id.to_owned());
        go_home(s);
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
pub(super) const TITLE_STATE_SIZE: f32 = 11.5;
pub(super) const TITLE_DOT: f32 = 6.0;
/// `.lc-needsyou`: `padding: 3px var(--lc-space-2)`, `border-radius: var(--lc-radius-control)`.
pub(super) const NEEDS_YOU_PAD_X: f32 = 4.0;
pub(super) const NEEDS_YOU_PAD_Y: f32 = 3.0;
pub(super) const NEEDS_YOU_RADIUS: f32 = 7.0;
/// `border: 1px solid transparent`: Rune draws the edge inside the box, so its room is added to the padding.
pub(super) const NEEDS_YOU_EDGE: f32 = 1.0;

/// TitleBar.tsx: the folder's name (or `Locust` and the build with none), the toggles while no conversation is open,
/// what needs you (before what is running), and how many turns are running.
pub(super) fn title_bar(s: &State, p: &Palette, toggles: bool, running: usize) -> El {
    title_bar_with_needs_you(s, p, toggles, running, needs_you_items(s).len(), true)
}

pub(super) fn title_bar_with_needs_you(
    s: &State,
    p: &Palette,
    toggles: bool,
    running: usize,
    needs_you: usize,
    has_list: bool,
) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    let name = s
        .home
        .folder_path
        .as_deref()
        .and_then(|path| std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| {
            if s.home.current_version.is_empty() { "Locust".into() } else { format!("Locust {}", s.home.current_version) }
        });
    let mut right = row().gap(12.0).center_y();
    if toggles {
        right = right.child(browser_panel::toggle(s, p)).child(terminal_panel::toggle(s, p));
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
                .child(el().key("titlebar-needs-you-dot").size(TITLE_DOT, TITLE_DOT).radius(TITLE_DOT / 2.0).fill(l.c("amber-text")))
                .child(text(chip.clone()).font(rune::TextStyle::new(TITLE_STATE_SIZE, 400.0).mono()).color(l.c("amber-text"))
                    .key("titlebar-needs-you-words"))
                .role("button")
                .label(chip)
                .on_layout(|_: &mut State, r| NEEDS_YOU_AT.with(|at| at.set(r)))
                .on_press(|s: &mut State| open_needs_you_menu(s)),
        );
    }
    if running > 0 {
        // `.lc-runstate` (shell.css:92 at 3f8b2e0b2): gap 6, mono caption, muted; its dot `.lc-dot is-pulsing
        // lc-tone-live` is text-primary (:19011) and pulses `lcPulse 1.6s` (:478), shell.css's own keyframes (:7641, the
        // later of the two, so they win over tokens.css's): 1, 0.28 at half way, 1.
        right = right.child(
            row()
                .key("titlebar-running")
                .gap(TITLE_STATE_GAP)
                .center_y()
                .child(
                    el().key("titlebar-working-dot").size(TITLE_DOT, TITLE_DOT).radius(TITLE_DOT / 2.0).fill(l.c("text-primary")).cycle(Cycle {
                        period: 1.6,
                        phase: 0.0,
                        stops: &[(0.0, 1.0), (0.5, 0.28), (1.0, 1.0)],
                        still: 1.0,
                        fps: 30.0,
                    }),
                )
                .child(text(format!("{running} running")).font(rune::TextStyle::new(TITLE_STATE_SIZE, 400.0).mono()).color(l.c("text-muted"))
                    .key("titlebar-running-words")),
        );
    }
    row()
        .key("titlebar")
        .w_full()
        .h(TITLEBAR_HEIGHT)
        .px(12.0)
        .center_y()
        .fill(crate::window_glass::title_bar_ground(s, p, &l))
        .border_sides([0.0, 0.0, 1.0, 0.0], crate::window_glass::edge(s, l.c("border-hairline")))
        .window_drag()
        .child(el().w(0.0).grow(1.0))
        .child(text(name).font(rune::TextStyle::new(13.0, 600.0)).color(l.c("text-muted")).truncate())
        .child(row().w(0.0).grow(1.0).justify_end().child(right.no_window_drag()))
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

/// The rail with Scout's card pinned open beside it, over Home.
pub(super) fn flyout_scene(s: &mut State) {
    home_panel::home_scene(s);
    s.rail_open = s.teammates.last().map(|t| t.id.clone());
    s.rail_pinned = true;
}

pub(super) fn flyout_light_scene(s: &mut State) {
    flyout_scene(s);
    s.appearance = Some(false);
}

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
#[path = "rail_flyout_port_tests.rs"]
mod rail_flyout_port_tests;

#[cfg(test)]
#[path = "title_bar_press_tests.rs"]
mod title_bar_press_tests;
