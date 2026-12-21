//! Command palette — port of `renderer/src/components/CommandPalette.tsx`.

use super::*;
use crate::conversation_list::SidebarMission;

#[derive(Clone, Debug)]
pub struct PaletteAction {
    pub id: String,
    pub group: String,
    pub label: String,
    pub keywords: Option<String>,
    /// Listed only once something is typed.
    pub when_typed: bool,
    /// The muted words at the row's right (CommandPalette.tsx `hint`): a conversation's teammate and age.
    pub hint: Option<String>,
}

/// Filter and group the way Electron does: group order is first appearance; within group, stable.
pub fn palette_matches(actions: &[PaletteAction], query: &str) -> Vec<PaletteAction> {
    let needle = query.trim().to_lowercase();
    let matches: Vec<&PaletteAction> = if needle.is_empty() {
        actions.iter().filter(|a| !a.when_typed).collect()
    } else {
        actions
            .iter()
            .filter(|a| {
                format!(
                    "{} {} {}",
                    a.group,
                    a.label,
                    a.keywords.as_deref().unwrap_or("")
                )
                .to_lowercase()
                .contains(&needle)
            })
            .collect()
    };
    let mut order = std::collections::HashMap::new();
    let mut next = 0usize;
    for action in &matches {
        if let std::collections::hash_map::Entry::Vacant(slot) = order.entry(action.group.clone()) {
            slot.insert(next);
            next += 1;
        }
    }
    let mut grouped: Vec<PaletteAction> = matches.into_iter().cloned().collect();
    grouped.sort_by(|left, right| {
        order
            .get(&left.group)
            .unwrap_or(&0)
            .cmp(order.get(&right.group).unwrap_or(&0))
    });
    grouped
}

/// The computer this window runs on, as `window.desktop.platform` names it: a Mac is "darwin".
pub(super) fn host_platform() -> &'static str {
    if cfg!(target_os = "macos") { "darwin" } else { std::env::consts::OS }
}

pub fn default_palette_actions(
    conversations: &[SidebarMission],
    has_flight: bool,
    has_record_conversation: bool,
) -> Vec<PaletteAction> {
    default_palette_actions_on(conversations, has_flight, has_record_conversation, host_platform())
}

/// The palette's actions on `platform`'s keys: App.tsx writes each shortcut hint through `windowKeys`, so a Mac's say
/// Cmd where a PC's say Ctrl (keyboardShortcuts.ts `keysOn`).
pub(super) fn default_palette_actions_on(
    conversations: &[SidebarMission],
    has_flight: bool,
    has_record_conversation: bool,
    platform: &str,
) -> Vec<PaletteAction> {
    // App.tsx:11432-11545, in its order and groups. Electron supplies only commands the current build can execute.
    let action = |id: &str, group: &str, label: &str, keywords: Option<&str>, hint: Option<String>| PaletteAction {
        id: id.into(),
        group: group.into(),
        label: label.into(),
        keywords: keywords.map(str::to_owned),
        when_typed: false,
        hint,
    };
    let words = |hint: &str| Some(hint.to_owned());
    // keyboardShortcuts.ts `windowKeys`: the keys as this computer says them.
    let window_keys = |keys: &str| Some(crate::keyboard_shortcuts::keys_on(keys, platform, false));
    let mut actions = vec![
        action("back", "This conversation", "Back to the conversation", None, None),
        action("keyboard", "This conversation", "Keyboard shortcuts", None, window_keys("Ctrl+/")),
        action("go-missions", "Go to", "Conversations", None, window_keys("Ctrl 1")),
        action("go-teammates", "Go to", "Team", None, window_keys("Ctrl 2")),
        action("settings", "Go to", "Settings", None, window_keys("Ctrl 3")),
        action("go-rooms", "Go to", "Rooms", None, window_keys("Ctrl 4")),
        action("go-memory", "Go to", "Memory", None, window_keys("Ctrl 5")),
        action("usage", "Go to", "Usage", None, words("every agent and model")),
        action("new-teammate", "Teammates", "New teammate", None, None),
        action("inspector", "Conversation", "Open the Activity panel", None, window_keys("Ctrl I")),
    ];
    if has_flight {
        actions.push(action("stop", "Conversation", "Stop the running reply", None, None));
    }
    if has_record_conversation {
        actions.push(action("save-record", "Conversation", "Save the record…", None, words("this conversation, as one file")));
    }
    let now_ms = chrono::Utc::now().timestamp_millis();
    // App.tsx:11522-11524: newest first, whatever order the sidebar keeps (pins, groups); the five newest show before
    // anything is typed. A conversation with no time sorts after every dated one.
    let mut newest_first: Vec<&SidebarMission> = conversations.iter().collect();
    newest_first.sort_by_key(|row| std::cmp::Reverse(row.last_at.as_deref().and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())));
    for (i, row) in newest_first.into_iter().enumerate() {
        actions.push(PaletteAction {
            id: format!("conv:{}", row.mission_id),
            group: "Conversations".into(),
            label: row.title.clone(),
            // `keywords: ${mission.said ?? ''} ${owner ?? ''}` (App.tsx:11534): the words said and the teammate, not the id.
            keywords: Some(row.said.clone()),
            when_typed: i >= 5,
            hint: crate::rail::short_ago(row.last_at.as_deref(), now_ms),
        });
    }
    actions
}

/// App.tsx: a conversation in the palette is found by every turn's words and by its teammate's name too
/// (`keywords: ${mission.said} ${owner}`), as the sidebar's search finds it, and its hint is `owner · age`. The
/// Activity panel's line says what pressing it does now (`inspectorOpen ? 'Close…' : 'Open…'`).
pub(super) fn with_owner_names(s: &mut State) {
    let owners: std::collections::HashMap<String, String> = s.recent.iter().map(|r| (r.id.clone(), r.teammate.clone())).collect();
    let inspector_open = s.inspector_open;
    for action in &mut s.palette_actions {
        if action.id == "inspector" {
            action.label = if inspector_open { "Close the Activity panel" } else { "Open the Activity panel" }.into();
        }
        if let Some(id) = action.id.strip_prefix("conv:")
            && let Some(owner) = owners.get(id).filter(|o| !o.trim().is_empty())
        {
            let words = action.keywords.get_or_insert_with(String::new);
            words.push(' ');
            words.push_str(owner);
            action.hint = Some(match action.hint.take() {
                Some(age) => format!("{owner} · {age}"),
                None => owner.clone(),
            });
        }
    }
}

/// The palette head's bottom edge: lit (`border-hover`) while the query holds focus, hairline otherwise.
pub(super) fn palette_head_edge(focused: bool, l: &crate::look::controls::Look) -> Color {
    if focused { l.c("border-hover") } else { l.c("border-hairline") }
}

/// `.lc-palette` (shell.css:13276-13285): 620 wide, as high as its list, the second raised ground, the dialog edge,
/// radius 14, the top highlight and the palette's shadow. The head is one row (13299-13306): the search mark, the
/// bare box, the close ×; the list (13328-13362) padded space-3, its rows 9/10, radius-button, the chosen one and the
/// one under the pointer on the strong hover surface; a group's name mono caption 600 muted, padded space-5 10 space-2.
pub(super) fn command_palette(s: &State, p: &Palette) -> El {
    command_palette_on(s, p, host_platform())
}

/// The palette drawn on `platform`: a shortcut hint is keycaps, in a Mac's marks on a Mac (CommandPalette.tsx:167-169).
pub(super) fn command_palette_on(s: &State, p: &Palette, platform: &str) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    // shell.css:24–36 (3f8b2e0b2): the body defines 1.55, and inputs/buttons inherit it.
    // Neither .lc-palette nor its head, group, label and hint rules change the leading.
    let face = |size: f32, weight: f32| rune::TextStyle {
        size,
        weight,
        line_height: size * crate::look::type_::LEADING,
        ..l.ty.body
    };
    let head_edge = palette_head_edge(s.palette_query.focused, &l);
    let actions = palette_matches(&s.palette_actions, &s.palette_query.text);
    // The rows land at once as the words change; only the box around them moves (`palette_height_follows`).
    let mut list = col()
        .key("palette-list")
        .w_full()
        .padding(l.t.px("space-3"))
        .instant_changes();
    if actions.is_empty() {
        // `.lc-inspector__empty` with `padding: 10px` (CommandPalette.tsx:147, shell.css:9404-9409).
        list = list.child(
            text("Nothing matches that.")
                .key("palette-empty")
                .font(face(l.t.px("text-description"), 400.0))
                .color(l.c("text-muted"))
                .w_full()
                .padding(10.0),
        );
    } else {
        let mut last_group = String::new();
        for (i, action) in actions.iter().enumerate() {
            if action.group != last_group {
                last_group = action.group.clone();
                list = list.child(
                    text(action.group.clone())
                        .key(format!("palette-group-{}", action.group))
                        // shell.css:13330–13335 sets the mono-caption size, not the font family.
                        .font(face(l.t.px("text-mono-caption"), 600.0))
                        .color(l.c("text-muted"))
                        .w_full()
                        .pt(l.t.px("space-5"))
                        .px(10.0)
                        .pb(l.t.px("space-2")),
                );
            }
            let selected = i == s.palette_index;
            let label = action.label.clone();
            let id = action.id.clone();
            let mut item = row()
                .key(format!("palette-{id}"))
                .w_full()
                .center_y()
                .gap(10.0)
                .px(10.0)
                .py(9.0)
                .radius(l.t.px("radius-button"))
                .role("button")
                .label(label.clone())
                .focusable(true)
                .focus_ring(2.0, 2.0, l.c("focus-ring")) // tokens.css:1007–1015
                .child(text(label).key(format!("palette-label-{id}")).font(face(l.t.px("text-body"), 400.0)).color(l.c("text-primary")).grow(1.0).truncate());
            if let Some(hint) = &action.hint {
                // CommandPalette.tsx:167-169: a chord is keycaps (a Mac's marks only on a Mac), anything else the muted
                // words of `.lc-palette__hint`.
                item = item.child(if crate::keyboard_sheet::is_chord(hint) {
                    crate::keyboard_sheet::caps(hint, platform == "darwin", format!("palette-hint-{id}"), p)
                } else {
                    text(hint.clone()).key(format!("palette-hint-{id}")).font(face(l.t.px("text-description"), 400.0)).color(l.c("text-muted"))
                });
            }
            // `:hover, .is-active` share the strong hover surface, and the row under the pointer becomes the chosen one
            // (`onMouseEnter={() => setIndex(position)}`), so Enter runs the row that is lit.
            item = if selected { item.fill(l.c("hover-surface-strong")) } else { item.hover(l.c("hover-surface-strong")) };
            list = list.child(
                item.on_hover(move |s: &mut State| s.palette_index = i)
                .on_press_tx(move |s: &mut State, tx| {
                    run_palette_action(s, &id, tx);
                }),
            );
        }
    }
    // CommandPalette.tsx:141–143 uses the shared close control:
    // shell.css:10753–10783 supplies its hover/ink fade and pressed wash.
    let close = crate::look::controls::dialog_close_motion(&l, row()
        .key("palette-close")
        .w(28.0)
        .h(28.0)
        .center()
        .radius(l.t.px("radius-button"))
        .role("button")
        .label("Close palette")
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring")) // tokens.css:1007–1015
        .child(crate::look::controls::glyph(&l, &crate::look::icons::CLOSE, 14.0, Some(l.c("text-muted"))).group_color(l.c("text-primary")))
        .on_press(|s: &mut State| s.palette_open = false));
    let mut palette = col()
        .key("command-palette")
        .role("dialog")
        .transition(palette_entry(
            rune::Transition::scale(crate::look::motion::COMMAND_PALETTE_ENTRY_SCALE)
                .combined(rune::Transition::offset(0.0, crate::look::motion::COMMAND_PALETTE_ENTRY_Y)),
            crate::look::motion::COMMAND_PALETTE_ENTRY,
            s.reduced_motion.get(),
        ))
        .label("Command palette")
        .w(620.0)
        .max_w_frac(1.0) // .lc-palette max-width, shell.css:13276–13278; scrim supplies the 32px clearance.
        .radius(crate::look::shape::COMMAND_PALETTE_ON_COMMAND_PALETTE)
        .clip_rounded(crate::look::shape::COMMAND_PALETTE_ON_COMMAND_PALETTE)
        .fill(l.c("bg-raised-2"))
        .border(1.0, l.c("dialog-edge"))
        .border_layout()
        .box_shadow(rune::Shadow { y: 1.0, inset: true, color: l.c("dialog-highlight"), ..rune::Shadow::default() });
    for shadow in l.t.shadows("shadow-palette") {
        palette = palette.box_shadow(shadow);
    }
    crate::window_glass::frosted_surface(s, p.dark, palette)
        .child(
            col()
                .key("palette-head")
                // shell.css:13284 animates the palette as a whole; its children don't fade again.
                .transition(rune::Transition::none()).instant_changes()
                .w_full()
                .child(
                    row()
                        .key("palette-head-row")
                        .w_full()
                        .center_y()
                        .gap(10.0)
                        .pt(10.0)
                        .pr(10.0)
                        .pb(10.0)
                        .pl(l.t.px("space-6"))
                        .child(crate::look::controls::glyph(&l, &crate::look::icons::SEARCH, 14.0, Some(l.c("text-muted"))).key("palette-search-mark"))
                        .child(
                            text_input(&s.palette_query, face(crate::look::type_::COMMAND_PALETTE_SEARCH_PX, 400.0))
                                .key("palette-query")
                                .no_focus_ring()
                                .on_input_key(on_key)
                                .grow(1.0)
                                .min_w(0.0)
                                .color(l.c("text-primary"))
                                .placeholder("Search conversations, or type a command…", l.c("text-muted"))
                                .label("Command palette search")
                                // `on_edit` is how the field reaches its text, asked on any event, so the first row is
                                // chosen again only when the words change (CommandPalette.tsx:78-80, `[query]`).
                                .on_edit(|s: &mut State| &mut s.palette_query)
                                .animate_edit_layout()
                                .on_input_change(|s: &mut State, tx| {
                                    s.palette_index = 0;
                                    palette_height_follows(tx);
                                }),
                        )
                        .child(close),
                )
                .child(el().key("palette-head-edge").w_full().h(1.0).fill(head_edge)),
        )
        .child(
            col()
                .w_full()
                .max_h(380.0)
                .transition(rune::Transition::none()).instant_changes()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        )
}

/// Big Brother M4: as typing shrinks or grows the list, the palette's height follows it on
/// `COMMAND_PALETTE_HEIGHT_SECONDS` and its `--lc-ease-out`, and nothing else moves: the scrim holds the top edge
/// (`palette_scrim`), the rows land at once (`instant_changes` on the list) and so does the newly chosen row's
/// highlight, as it did when typing was an instant commit. The text typed is never held back.
fn palette_height_follows(tx: &mut Tx) {
    use crate::look::motion::{COMMAND_PALETTE_HEIGHT_EASE, COMMAND_PALETTE_HEIGHT_SECONDS};
    tx.motion_curve(rune::Curve::tween(COMMAND_PALETTE_HEIGHT_SECONDS, COMMAND_PALETTE_HEIGHT_EASE));
    tx.color_motion(rune::Spring::NONE);
}

/// `.lc-scrim.lc-scrim--top` (shell.css:10670-10680, 13277-13283): the dim starts under the title bar
/// (`inset: var(--lc-titlebar-height) 0 0 0`), is `--lc-overlay-scrim` with its blur, and holds the palette at the top,
/// `calc(120px - var(--lc-titlebar-height))` down, so the box sits 120 from the window's top; across, it is centred.
#[cfg(test)]
pub(super) fn palette_scrim(p: &Palette) -> El {
    palette_scrim_for(p, false)
}

pub(super) fn palette_scrim_for(p: &Palette, reduce: bool) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    let bar = l.t.px("titlebar-height");
    col()
        .key("dialog-scrim-palette")
        .transition(palette_entry(rune::Transition::opacity(), crate::look::motion::COMMAND_PALETTE_SCRIM_ENTRY, reduce))
        .pin(Some(0.0), Some(bar), Some(0.0), Some(0.0))
        .fill(l.c("overlay-scrim"))
        .backdrop_blur(l.t.px("scrim-blur"))
        .items_center()
        .justify_start()
        .px(l.t.px("space-8") / 2.0) // shell.css:13278; tokens.css:580
        .pt(120.0 - bar)
}

/// The scrim under the window's title bar as it is drawn now: Liquid glass's is taller (shell.css:25396), and the box
/// still sits 120 from the window's top (shell.css:10663,13272).
pub(super) fn palette_scrim_below(s: &State, scrim: El) -> El {
    if !crate::window_glass::liquid(s) {
        return scrim;
    }
    let bar = crate::window_glass::titlebar_height(s);
    scrim.pin(Some(0.0), Some(bar), Some(0.0), Some(0.0)).pt(120.0 - bar)
}

// CommandPalette.tsx:91–103,127–129: dismissal unmounts immediately; CSS only animates entry.
fn palette_entry(effect: rune::Transition, curve: rune::Curve, reduce: bool) -> rune::Transition {
    if reduce {
        return rune::Transition::none();
    }
    rune::Transition::asymmetric(effect, rune::Transition::none())
        .springs(rune::SpringPair::NONE)
        .entry_curve(curve)
}

pub(super) fn run_palette_action(s: &mut State, id: &str, tx: &mut Tx) {
    s.palette_open = false;
    match id {
        // App.tsx:11445 `setScreen('workroom')`: whatever screen is open closes and the conversation is in front.
        "back" => crate::pages::show(s, crate::pages::Page::Conversation),
        "save-record" => {
            if let Some(mission_id) = crate::active_record_mission_id(s) {
                crate::save_record::open(s, mission_id);
            }
        }
        "stop" => stop(s),
        "go-missions" => crate::missions_screen::open(s),
        // App.tsx:11455-11475: Team, Rooms and Memory open as Ctrl 2, Ctrl 4 and Ctrl 5 do; the Activity panel as Ctrl I.
        "go-teammates" => chord(s, '2', tx),
        "go-rooms" => chord(s, '4', tx),
        "go-memory" => chord(s, '5', tx),
        "inspector" => chord(s, 'i', tx),
        "new-teammate" => crate::people_panel::open_new(s),
        "settings" => crate::settings_panel::open(s),
        "usage" => crate::usage_panel::open(s),
        "keyboard" => crate::keyboard_sheet::open(s),
        id if id.starts_with("conv:") => {
            let mission_id = &id[5..];
            if crate::send_away::open_row(s, mission_id, tx) { return; }
            if let Some(item) = s.recent.iter().find(|r| r.id == mission_id).cloned() {
                // Use the same opener as a sidebar row.
                open_recent(s, item, tx);
            }
        }
        _ => {}
    }
}

fn chord(s: &mut State, key: char, tx: &mut Tx) {
    crate::on_key(s, &KeyEvent { key: Key::Command(key), mods: rune::Mods { cmd: true, ..Default::default() } }, tx);
}

#[cfg(test)]
#[path = "command_palette_ported_tests.rs"]
mod command_palette_ported_tests;

#[cfg(test)]
#[path = "palette_hints_tests.rs"]
mod palette_hints_tests;

#[cfg(test)]
#[path = "palette_keeps_its_top_tests.rs"]
mod palette_keeps_its_top_tests;

#[cfg(test)]
#[path = "search_every_turn_tests.rs"]
mod search_every_turn_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_filters_and_groups_like_electron() {
        let actions = vec![
            PaletteAction {
                id: "a".into(),
                group: "Go to".into(),
                label: "Team".into(),
                keywords: None,
                when_typed: false,
                hint: None,
            },
            PaletteAction {
                id: "b".into(),
                group: "Conversations".into(),
                label: "Hidden until typed".into(),
                keywords: Some("invoice".into()),
                when_typed: true,
                hint: None,
            },
            PaletteAction {
                id: "c".into(),
                group: "Go to".into(),
                label: "Settings".into(),
                keywords: None,
                when_typed: false,
                hint: None,
            },
        ];
        let empty = palette_matches(&actions, "");
        assert_eq!(empty.len(), 2);
        assert!(empty.iter().all(|a| a.id != "b"));
        let found = palette_matches(&actions, "invoice");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "b");
        let go = palette_matches(&actions, "go to");
        assert_eq!(
            go.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "c"]
        );
        assert_eq!(
            empty.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(),
            vec!["Team", "Settings"]
        );
    }

    #[test]
    fn palette_empty_words() {
        assert!(palette_matches(&[], "x").is_empty());
    }

    #[test]
    fn palette_includes_save_record_only_when_conversation_is_open() {
        let without = default_palette_actions(&[], false, false);
        assert!(without.iter().all(|a| a.id != "save-record"));

        let with = default_palette_actions(&[], false, true);
        let entry = with
            .iter()
            .find(|a| a.id == "save-record")
            .expect("save-record palette action");
        // App.tsx:11510-11511: save-record lives in group 'Conversation'.
        assert_eq!(entry.group, "Conversation");
        assert_eq!(entry.label, "Save the record…");
    }

    // case: turns the global focus ring off at a specificity that beats it
    #[test]
    fn turns_the_global_focus_ring_off_at_a_specificity_that_beats_it() {
        let mut s = State::default();
        s.palette_open = true;
        s.palette_query.focused = true;
        let mut rt = rune::Runtime::new(
            s,
            |s, _| command_palette(s, &Palette::new(true)),
            (600.0, 500.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.find("palette-query").is_some());
        let src = include_str!("command_palette.rs");
        let at = src.find(r#".key("palette-query")"#).expect("palette-query");
        let block = &src[at..at + 180];
        assert!(block.contains(".no_focus_ring()"), "palette-query must suppress the global focus ring: {block}");
        assert!(!block.contains(".focus_ring("), "palette-query must not wear an inner focus ring: {block}");
    }

    // case: keeps the head’s lit edge as the focus it shows
    #[test]
    fn keeps_the_heads_lit_edge_as_the_focus_it_shows() {
        let l = crate::look::controls::Look::new(true);
        let draw = |focused: bool| {
            let mut s = State::default();
            s.palette_open = true;
            s.palette_query.focused = focused;
            let mut rt = rune::Runtime::new(
                s,
                |s, _| command_palette(s, &Palette::new(true)),
                (600.0, 500.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("palette-head-edge"))
                .expect("palette-head-edge")
                .fill
        };
        let lit = draw(true);
        let dim = draw(false);
        assert_eq!(lit, l.c("border-hover"));
        assert_eq!(dim, l.c("border-hairline"));
        assert_ne!(lit, dim);
    }
}

#[cfg(test)]
#[path = "job171_palette_entry_tests.rs"]
mod job171_palette_entry_tests;
