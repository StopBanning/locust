use super::*;
use crate::look::faces::face;

use locust_core::peer_thread::Message as PeerMsgView;

pub(super) fn open_mission_by_id(s: &mut State, mission_id: String, tx: &mut Tx) {
    if let Some(item) = s.recent.iter().find(|r| r.id == mission_id).cloned() {
        open_recent(s, item, tx);
        return;
    }
    let row = s
        .ledger_summaries
        .get(&mission_id)
        .map(|m| ConversationRow {
            id: m.mission_id.clone(),
            teammate: s
                .mission_owners
                .get(&m.mission_id)
                .and_then(|tid| s.teammates.iter().find(|t| t.id == *tid))
                .map(|t| t.name.clone())
                .unwrap_or_else(|| engine::runtime_name(&m.runtime).into()),
            title: m.title.clone(),
            started_by: "native".into(),
            state: if m.running {
                "running"
            } else if m.failed {
                "failed"
            } else {
                "completed"
            }
            .into(),
            updated: m.updated.clone(),
        })
        .unwrap_or_else(|| ConversationRow {
            id: mission_id,
            teammate: "Teammate".into(),
            title: "Conversation".into(),
            started_by: "native".into(),
            state: "completed".into(),
            updated: String::new(),
        });
    open_recent(s, row, tx);
}

fn received_in_map(s: &State) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for sum in s.ledger_summaries.values() {
        for link in &sum.peer_links {
            if locust_core::thread_view::received_message(&link.message_id, std::slice::from_ref(link)).is_some() {
                map.entry(link.message_id.clone())
                    .or_insert_with(|| sum.mission_id.clone());
            }
        }
    }
    map
}

pub(super) fn messages_for_mission(s: &State, mission_id: &str) -> Vec<PeerMsgView> {
    let Some(pane) = &s.ledger else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (link_mission, link) in &pane.snapshot.peer_links {
        if link_mission != mission_id {
            continue;
        }
        let wm = s.workroom_messages.get(&link.message_id);
        let peer_name = s
            .teammates
            .iter()
            .find(|t| t.id == link.peer_teammate_id)
            .map(|t| t.name.clone())
            .or_else(|| {
                wm.map(|m| {
                    if link.direction == "received" {
                        m.from.name.clone()
                    } else {
                        m.to.name.clone()
                    }
                })
            })
            .unwrap_or_else(|| "Teammate".to_owned());
        let (from_id, from_name, to_id, to_name) = if link.direction == "received" {
            let self_id = s
                .mission_owners
                .get(mission_id)
                .cloned()
                .unwrap_or_default();
            (
                link.peer_teammate_id.clone(),
                peer_name,
                self_id,
                "You".to_owned(),
            )
        } else {
            let self_id = s
                .mission_owners
                .get(mission_id)
                .cloned()
                .unwrap_or_default();
            (
                self_id.clone(),
                s.teammates
                    .iter()
                    .find(|t| t.id == self_id)
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| "Teammate".to_owned()),
                link.peer_teammate_id.clone(),
                peer_name,
            )
        };
        out.push(PeerMsgView {
            message_id: link.message_id.clone(),
            direction: link.direction.clone(),
            from_id,
            from_name,
            from_mission: wm.map(|m| m.from_mission.clone()),
            to_id,
            to_name,
            text: wm.map(|m| m.text.clone()),
            posted_at: wm
                .map(|m| m.posted_at.clone())
                .unwrap_or_else(|| link.occurred_at.clone()),
        });
    }
    out
}

/// `BOT_SIZE.peerToggle` (botSizes.ts:39): the peer's face on the exchange's toggle.
const PEER_TOGGLE_FACE: f32 = 20.0;
/// `BOT_SIZE.peerOrigin` (botSizes.ts:37): the author's face beside a message.
const PEER_ORIGIN_FACE: f32 = 26.0;

#[cfg(test)]
thread_local! {
    /// A test pins "now" here, so "sent 3 hours ago" never reads the wall clock.
    pub(crate) static TEST_NOW: std::cell::Cell<Option<chrono::DateTime<chrono::Utc>>> = const { std::cell::Cell::new(None) };
}

fn now() -> chrono::DateTime<chrono::Utc> {
    #[cfg(test)]
    if let Some(now) = TEST_NOW.with(std::cell::Cell::get) {
        return now;
    }
    chrono::Utc::now()
}

/// A teammate's hue (PeerThread.tsx:91, :147-152): their own when they are on the roster, `clay` when they have left.
fn hue_of(s: &State, teammate_id: &str) -> String {
    if s.teammates.iter().any(|t| t.id == teammate_id) {
        crate::look::faces::bot_of(teammate_id, s.looks.get(teammate_id)).2
    } else {
        "clay".to_owned()
    }
}

/// `.lc-peer__name.is-<hue>` / `.lc-peer__author.is-<hue>` (shell.css:15550-15573): the four hues with a rule.
fn hue_ink(l: &crate::look::controls::Look, hue: &str) -> Option<rune::Color> {
    match hue {
        "lime" => Some(l.c("hue-lime")),
        "blue" => Some(l.c("blue-text")),
        "violet" => Some(l.c("violet-text")),
        "clay" => Some(l.c("clay-text")),
        _ => None,
    }
}

pub(super) fn cards_for_mission(
    s: &State,
    self_teammate_id: &str,
    mission_id: &str,
    msgs: &[PeerMsgView],
    p: &Palette,
) -> Vec<El> {
    if msgs.is_empty() {
        return Vec::new();
    }
    let l = crate::look::controls::Look::new(p.dark);
    let received_in = received_in_map(s);
    let mut groups: Vec<(String, String, Vec<&PeerMsgView>)> = Vec::new();
    for msg in msgs {
        let (peer_id, peer_name) = if msg.direction == "received" {
            (&msg.from_id, &msg.from_name)
        } else {
            (&msg.to_id, &msg.to_name)
        };
        if let Some((_, _, list)) = groups.iter_mut().find(|(id, _, _)| id == peer_id) {
            list.push(msg);
        } else {
            groups.push((peer_id.clone(), peer_name.clone(), vec![msg]));
        }
    }

    let mut out = Vec::new();
    for (peer_id, peer_name, group) in groups {
        let toggle_key = format!("{mission_id}:{peer_id}");
        let open = s
            .peer_thread_open
            .get(&toggle_key)
            .copied()
            .unwrap_or_else(|| locust_core::peer_thread::exchange_starts_open(group.len()));
        let first_from = group.first().map(|m| m.from_id.as_str()).unwrap_or("");
        let same_sender = group.iter().all(|m| m.from_id == first_from);
        let count = group.len();
        let noun = if count == 1 { "message" } else { "messages" };
        let header_label = if !same_sender {
            format!("{count} {noun} with {peer_name}")
        } else if first_from == self_teammate_id {
            format!("{count} {noun} to {peer_name}")
        } else {
            format!("{count} {noun} from {peer_name}")
        };
        let snippet = if open { None } else {locust_core::peer_thread::snippet(group.first().and_then(|m| m.text.as_deref()), 72)};
        // PeerThread.tsx:130-134: "sent <when>" once a single message is older than a few seconds.
        let waited = (count == 1)
            .then(|| group.first().and_then(|m| locust_core::home_team_state::ago_label(&m.posted_at, now())))
            .flatten()
            .filter(|ago| !ago.contains("just now") && !ago.contains("second"));
        // PeerThread.tsx:91 `peerProfile?.hue ?? 'clay'`: a teammate who has left keeps a neutral hue.
        let peer_hue = hue_of(s, &peer_id);

        let tk = toggle_key.clone();
        let hover_key = format!("peer-toggle-{toggle_key}");
        let hovered = s.hover.is_open(&hover_key);
        // `.lc-peer__toggle` (shell.css:15498-15526): centred, 5 by 11, corners of 8, no fill until open (chip-bg),
        // the description size in muted ink, text-secondary on the hover surface under the pointer.
        let ink = l.c(if hovered { "text-secondary" } else { "text-muted" });
        let label_words = header_label.strip_suffix(peer_name.as_str()).unwrap_or(&header_label).trim_end().to_owned();
        let words = format!("{label_words} {peer_name}");
        let name_at = label_words.len() + 1;
        // The name in the teammate's own colour (`.lc-peer__name.is-<hue>`, :15550-15573); a hue with no rule there
        // keeps the toggle's ink.
        let spans = hue_ink(&l, &peer_hue).map(|c| vec![rune::Span::new(name_at, words.len()).color(c)]).unwrap_or_default();
        let toggle_font = l.ty.body;
        let mut toggle_row = row()
            .key(hover_key.clone())
            .self_center()
            .center_y()
            .gap(7.0)
            .py(5.0)
            .px(11.0)
            .radius(8.0)
            .fill(if open { l.c("chip-bg") } else { rune::Color::TRANSPARENT })
            .hover(if open { l.c("chip-bg-hover") } else { l.c("hover-surface") })
            .role("button")
            .label(words.clone())
            .expanded(open)
            .focusable(true)
            .on_hover_change(move |s: &mut State, over, _| s.hover.set(&hover_key, over))
            .on_press(move |s: &mut State| {
                let current = s
                    .peer_thread_open
                    .get(&tk)
                    .copied()
                    .unwrap_or_else(|| locust_core::peer_thread::exchange_starts_open(count));
                s.peer_thread_open.insert(tk.clone(), !current);
            })
            .child(rune::rich(words, spans).key(format!("peer-pill-words-{toggle_key}")).font(toggle_font).color(ink))
            .child(
                // `BOT_SIZE.peerToggle` (botSizes.ts:39): the peer's face, 20.
                face(s.image_cache.as_deref(), &peer_id, &peer_name, s.looks.get(&peer_id), PEER_TOGGLE_FACE, s.settings_panel.settings.terminal_faces, &l)
                    .key(format!("peer-pill-face-{toggle_key}")),
            );
        if let Some(ago) = waited {
            // `.lc-peer__when` (shell.css:19256-19259): mono caption, muted.
            toggle_row = toggle_row.child(
                text(format!("sent {ago}")).key(format!("peer-when-{toggle_key}")).font(l.ty.mono).color(l.c("text-muted")),
            );
        }
        if let Some(snip) = snippet
            && !snip.is_empty()
        {
            // `.lc-peer__snippet` (shell.css:15532-15539): one line of at most 42ch, muted at 85%.
            toggle_row = toggle_row.child(
                text(snip)
                    .key(format!("peer-snippet-{toggle_key}"))
                    .font(toggle_font)
                    .color(l.c("text-muted"))
                    .opacity(0.85)
                    .max_w(42.0 * rune::text::advance("0", toggle_font))
                    .shrink()
                    .truncate(),
            );
        }

        // `.lc-peer` (shell.css:15492-15496): no card, the toggle and what is under it 10 apart.
        let mut card = col()
            .key(format!("peer-thread-{mission_id}-{peer_id}"))
            .w_full()
            .gap(10.0)
            .child(toggle_row);
        let sender_mission = group
            .iter()
            .rev()
            .find(|m| m.direction == "received")
            .and_then(|m| m.from_mission.clone());
        if let Some(origin_mission) = sender_mission {
            // `.lc-peer__origin` (shell.css:19240-19254): a bare link at the left, 6 in and 4 above what follows, mono
            // label size in muted ink, text-secondary under the pointer.
            let origin_key = format!("peer-open-sender-{mission_id}-{peer_id}");
            let hovered = s.hover.is_open(&origin_key);
            let words = format!("Open {peer_name}'s conversation ↗");
            let hk = origin_key.clone();
            card = card.child(
                text(words.clone())
                    .key(origin_key)
                    .font(rune::TextStyle { size: l.t.px("text-mono-label"), ..l.ty.mono })
                    .color(l.c(if hovered { "text-secondary" } else { "text-muted" }))
                    .self_start()
                    .ml(l.t.px("space-3"))
                    .mb(l.t.px("space-2"))
                    .role("button")
                    .label(words)
                    .focusable(true)
                    .on_hover_change(move |s: &mut State, over, _| s.hover.set(&hk, over))
                    .on_press_tx(move |s: &mut State, tx| {
                        open_mission_by_id(s, origin_mission.clone(), tx);
                    }),
            );
        }

        if open {
            for msg in group {
                let author_hue = if msg.from_id == peer_id { peer_hue.clone() } else { hue_of(s, &msg.from_id) };
                // `.lc-peer__body` (shell.css:15581-15584).
                let mut body_col = col().grow(1.0).min_w(0.0);
                if !same_sender {
                    // `.lc-peer__author` (shell.css:15586-15589): 11.5 in the author's hue, 4 above the bubble.
                    let mut author = text(format!("{} sent", msg.from_name))
                        .key(format!("peer-author-{}", msg.message_id))
                        .font(rune::TextStyle { size: 11.5, ..l.ty.body })
                        .self_start()
                        .mb(4.0);
                    if let Some(c) = hue_ink(&l, &author_hue) {
                        author = author.color(c);
                    }
                    body_col = body_col.child(author);
                }
                let missing = msg.text.is_none();
                let body = msg
                    .text
                    .clone()
                    .unwrap_or_else(|| "This message is no longer in the workroom.".to_owned());
                // `.lc-peer__bubble` (shell.css:15619-15632): 12 by 16, the card's corners on the peer bubble ground, at
                // the size around it (the body's 13.5); a missing message muted and italic. Its `--lc-font-prose` is
                // Anthropic Sans, which is not bundled (type_.rs:79), so it is the window's sans, as `.is-link`'s
                // `font: inherit` (:17958-17966) would make it anyway.
                let target = received_in.get(&msg.message_id).cloned();
                let words = text(body)
                    .font(rune::TextStyle { italic: missing, ..type_::BODY_INHERITED })
                    .color(l.c(if missing { "text-muted" } else { "text-primary" }))
                    .self_start()
                    .wrap();
                let mut bubble = col()
                    .key(format!("peer-bubble-{}", msg.message_id))
                    .w_full()
                    .py(l.t.px("space-5"))
                    .px(l.t.px("space-6"))
                    .radius(l.t.px("radius-card"))
                    .fill(l.c("bg-bubble-peer"));
                if let Some(target_mission) = target {
                    // `.lc-peer__bubble.is-link` (shell.css:17958-17972): the way to the conversation it reached.
                    bubble = bubble
                        .child(words)
                        .role("button")
                        .focusable(true)
                        .help("Open the conversation this message reached")
                        .hover(l.c("hover-surface-strong"))
                        .hover_border(l.c("hover-border"))
                        .on_press_tx(move |s: &mut State, tx| {
                            open_mission_by_id(s, target_mission.clone(), tx);
                        });
                } else {
                    bubble = bubble.child(words.selectable(true));
                }
                body_col = body_col.child(bubble);
                // `.lc-peer__message` (shell.css:15575-15579): the author's face (`BOT_SIZE.peerOrigin`, 26) beside it, 10
                // apart, at the top.
                card = card.child(
                    row()
                        .key(format!("peer-message-{}", msg.message_id))
                        .w_full()
                        .gap(10.0)
                        .child(
                            face(s.image_cache.as_deref(), &msg.from_id, &msg.from_name, s.looks.get(&msg.from_id), PEER_ORIGIN_FACE, s.settings_panel.settings.terminal_faces, &l)
                                .key(format!("peer-face-{}", msg.message_id)),
                        )
                        .child(body_col),
                );
            }
        }
        out.push(card);
    }
    out
}

pub(super) fn live_relay_rows(s: &State, p: &Palette) -> Vec<El> {
    let l = crate::look::controls::Look::new(p.dark);
    let mut rows = Vec::new();
    let chain_ids: Vec<&str> = s
        .ledger
        .as_ref()
        .map(|pane| {
            pane.snapshot
                .turn_metas
                .iter()
                .map(|m| m.mission_id.as_str())
                .collect()
        })
        .unwrap_or_default();
    if let Some(starting) = &s.relay_live.starting
        && chain_ids.contains(&starting.answering.as_str())
    {
        rows.push(
            text(format!("Starting {}…", starting.name))
                .font(l.ty.label)
                .color(l.c("text-muted")),
        );
    }
    for notice in &s.relay_live.notices {
        if chain_ids.is_empty() || chain_ids.contains(&notice.mission_id.as_str()) {
            let ink = if notice.level == "warning" {
                p.amber
            } else {
                l.c("text-muted")
            };
            rows.push(text(notice.message.clone()).font(l.ty.body).color(ink).wrap());
        }
    }
    rows
}

#[cfg(test)]
#[path = "peer_thread_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "peer_history_tests.rs"]
mod peer_history_tests;

#[cfg(test)]
#[path = "peer_thread_ported_tests.rs"]
mod peer_thread_ported_tests;
