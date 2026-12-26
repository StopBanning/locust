use super::*;

use locust_core::peer_thread::Message as PeerMsgView;

pub(super) fn open_mission_by_id(s: &mut State, mission_id: String, tx: &mut Tx) {
    if crate::send_away::open_row(s, &mission_id, tx) { return; }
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

#[cfg(test)]
thread_local! { static PEER_LINK_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PEER_SUMMARY_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

fn received_in_map(s: &State) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for sum in s.ledger_summaries.values() {
        #[cfg(test)]
        PEER_SUMMARY_VISITS.with(|n| n.set(n.get() + 1));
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
    messages_for_snapshot(s,&pane.snapshot,mission_id)
}
pub(super) fn messages_for_snapshot(s:&State,snapshot:&ledger::Snapshot,mission_id:&str)->Vec<PeerMsgView>{
    let mut out=Vec::new();
    let links=&snapshot.peer_links;
    let indices=snapshot.peer_link_index.as_ref().map(|index| index.get(mission_id).map_or(&[][..], Vec::as_slice));
    let indexed = indices.into_iter().flatten().map(|&i| &links[i]);
    // Hand-built snapshots in tooling and tests have not come through the ledger reader.
    let legacy = indices.is_none().then_some(links.iter()).into_iter().flatten();
    for (link_mission, link) in indexed.chain(legacy) {
        #[cfg(test)]
        PEER_LINK_VISITS.with(|n| n.set(n.get() + 1));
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

// PeerThread.tsx:130–134 and teammateWork.ts:95–116: wait a full minute
// before adding the age to a one-message exchange.
fn waited_label(at: &str, now: i64) -> Option<String> {
    let age = now - chrono::DateTime::parse_from_rfc3339(at).ok()?.timestamp();
    for (unit, name) in [(604_800, "week"), (86_400, "day"), (3_600, "hour"), (60, "minute")] {
        if age >= unit {
            let count = age / unit;
            return Some(format!("sent {count} {name}{} ago", if count == 1 { "" } else { "s" }));
        }
    }
    None
}

fn peer_hue<'a>(s: &'a State, id: &str) -> &'a str {
    s.looks.get(id).filter(|_| s.teammates.iter().any(|t| t.id == id))
        .map_or("clay", |look| look.hue.as_str())
}

fn peer_ink(l: &crate::look::controls::Look, hue: &str) -> Color {
    l.c(match hue {
        "lime" => "hue-lime",
        "blue" => "blue-text",
        "violet" => "violet-text",
        _ => "clay-text",
    })
}

fn peer_face(s: &State, id: &str, name: &str, size: f32, l: &crate::look::controls::Look) -> El {
    let fallback = locust_core::native::FaceLook { hue: "clay".into(), ..Default::default() };
    let look = s.looks.get(id).filter(|_| s.teammates.iter().any(|t| t.id == id)).unwrap_or(&fallback);
    crate::look::faces::worn_face(s, &format!("peer-{id}-{size}"), id, name, Some(look), size, l)
}

pub(super) fn cards_for_mission(
    s: &State,
    self_teammate_id: &str,
    mission_id: &str,
    msgs: &[PeerMsgView],
    p: &Palette,
) -> Vec<El> {
    cards_for_mission_at(s, self_teammate_id, mission_id, msgs, p, clock_seconds())
}

fn cards_for_mission_at(s: &State, self_teammate_id: &str, mission_id: &str, msgs: &[PeerMsgView], p: &Palette, now: i64) -> Vec<El> {
    cards_at(s,self_teammate_id,mission_id,msgs,p,now,None)
}
pub(super) fn cards_beside(s:&State,self_teammate_id:&str,mission_id:&str,msgs:&[PeerMsgView],p:&Palette,side:&super::beside::BesideFiles)->Vec<El>{
    cards_at(s,self_teammate_id,mission_id,msgs,p,clock_seconds(),Some(side))
}
fn cards_at(s:&State,self_teammate_id:&str,mission_id:&str,msgs:&[PeerMsgView],p:&Palette,now:i64,side:Option<&super::beside::BesideFiles>)->Vec<El>{
    if msgs.is_empty() {
        return Vec::new();
    }
    let l = crate::look::controls::Look::of(p);
    let received_in = s.ledger_summaries.received_in.get_or_init(|| received_in_map(s));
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
        let toggle_key = if let Some(side)=side{format!("{}/{mission_id}:{peer_id}",side.key_prefix())}else{format!("{mission_id}:{peer_id}")};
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
            format!("{count} {noun} with")
        } else if first_from == self_teammate_id {
            format!("{count} {noun} to")
        } else {
            format!("{count} {noun} from")
        };
        let snippet = if open { None } else {locust_core::peer_thread::snippet(group.first().and_then(|m| m.text.as_deref()), 72)};

        let tk = toggle_key.clone();
        let tk_by_key = tk.clone();
        let side_press=side.cloned();
        let toggle = move |s: &mut State, key: &str| {
            if side_press.as_ref().is_some_and(|side|!side.active(s)){return;}
            let current = s.peer_thread_open.get(key).copied()
                .unwrap_or_else(|| locust_core::peer_thread::exchange_starts_open(count));
            s.peer_thread_open.insert(key.to_owned(), !current);
        };
        let toggle_by_key=toggle.clone();
        let mut toggle_row = row()
            .key(format!("peer-toggle-{toggle_key}"))
            .w_full()
            .center_y()
            .gap(8.0)
            .role("button")
            .focusable(true)
            .expanded(open)
            .px(11.0).py(5.0).radius(crate::look::shape::CARDS_FOR_MISSION_PEER_THREAD)
            .fill(if open{l.c("chip-bg")}else{Color::TRANSPARENT})
            .hover(l.c(if open{"chip-bg-hover"}else{"hover-surface"}))
            .on_key(move |s: &mut State, event, tx| {
                if event.key != Key::Enter || event.mods != rune::Mods::default() { return false; }
                if !tx.key_repeat() { toggle_by_key(s, &tk_by_key); }
                true
            })
            .on_press(move |s: &mut State| toggle(s, &tk))
            .child(
                text(header_label).key("peer-direction")
                    .font(l.ty.label).color(l.c("text-primary")),
            )
            .child(peer_face(s, &peer_id, &peer_name, 20.0, &l).key("peer-header-face")) // botSizes.ts:39
            .child(text(peer_name.clone()).key("peer-header-name").font(l.ty.label)
                .color(peer_ink(&l, peer_hue(s, &peer_id))));
        if let Some(age) = (count == 1).then(|| waited_label(&group[0].posted_at, now)).flatten() {
            toggle_row = toggle_row.child(text(age).key("peer-age").font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-muted")));
        }
        if let Some(snip) = snippet
            && !snip.is_empty()
        {
            toggle_row = toggle_row.child(
                text(snip)
                    .font(l.ty.label)
                    .color(l.c("text-muted"))
                    .shrink()
                    .truncate(),
            );
        }

        let mut header_bar = row().w_full().center_y().gap(8.0).child(toggle_row.grow(1.0));
        let sender_mission = group
            .iter()
            .rev()
            .find(|m| m.direction == "received" && m.from_mission.is_some())
            .and_then(|m| m.from_mission.clone());
        // BesideConversation.tsx:81 explicitly provides a no-op onOpenPeerRun.
        let navigate=side.is_none();
        if let Some(origin_mission) = sender_mission {
            header_bar = header_bar.child(
                crate::look::controls::button(
                    &l,
                    &format!("Open {peer_name}'s conversation ↗"),
                    crate::look::controls::Tone::Neutral,
                    false,
                )
                .key(format!("peer-open-sender-{mission_id}-{peer_id}"))
                .label(format!("Open {peer_name}'s conversation"))
                .on_press_tx(move |s: &mut State, tx| {
                    if navigate{open_mission_by_id(s, origin_mission.clone(), tx);}
                }),
            );
        }

        let mut card = col()
            .key(format!("peer-thread-{mission_id}-{peer_id}"))
            .w_full()
            .gap(6.0)
            .padding(10.0)
            .radius(crate::look::shape::CARDS_FOR_MISSION_PEER_THREAD)
            .border(1.0, p.hairline)
            .fill(l.c("bg-raised"))
            .child(header_bar);

        if open {
            for msg in group {
                let mut msg_col = col().w_full().gap(2.0);
                if !same_sender {
                    msg_col = msg_col.child(
                        text(format!("{} sent", msg.from_name)).key("peer-author")
                            .font(l.ty.label).color(peer_ink(&l, peer_hue(s, &msg.from_id))),
                    );
                }
                let body = msg
                    .text
                    .clone()
                    .unwrap_or_else(|| "This message is no longer in the workroom.".to_owned());
                // PeerThread.tsx:222–234, shell.css:15619–15632. A
                // peer's words sit in their own prose bubble, not in the
                // UI caption face. A missing record is explicitly muted italic.
                let font=type_::prose(&s.settings_panel.settings.reply_size);
                let missing=msg.text.is_none();
                let mut bubble=col().key(format!("peer-bubble-{}",msg.message_id)).w_full()
                    .px(l.t.px("space-6")).py(l.t.px("space-5"))
                    .radius(l.t.px("radius-card")).fill(l.c("bg-bubble-peer"))
                    .child(text(body).key(format!("peer-bubble-words-{}",msg.message_id))
                        .font(if missing{font.italic()}else{font})
                        .color(l.c(if missing{"text-muted"}else{"text-primary"})).w_full().wrap_anywhere().pretty_lines().selectable(true));
                if let Some(target_mission)=received_in.get(&msg.message_id).cloned(){
                    bubble=bubble.role("button").focusable(true)
                        .help("Open the conversation this message reached")
                        .hover(l.c("hover-surface-strong"))
                        .on_press_tx(move |s:&mut State,tx:&mut Tx|{
                            if navigate{open_mission_by_id(s,target_mission.clone(),tx);}
                        });
                }
                msg_col=msg_col.child(bubble);
                card = card.child(row().key(format!("peer-message-{}", msg.message_id)).items_start().gap(10.0)
                    .child(peer_face(s, &msg.from_id, &msg.from_name, 26.0, &l).key("peer-message-face")) // botSizes.ts:37
                    .child(msg_col.grow(1.0).min_w(0.0)));
            }
        }
        out.push(card);
    }
    out
}

pub(super) fn live_relay_rows(s: &State, p: &Palette) -> Vec<El> {
    let l = crate::look::controls::Look::of(p);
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
        if (chain_ids.is_empty() || chain_ids.contains(&notice.mission_id.as_str()))
            && !crate::failed_turn_cards::persistence_says_notice(s, notice) {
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
#[test]
fn mounting_peer_cards_visits_only_the_turns_own_links() {
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let messages = messages_for_mission(s, "mine");
        cards_for_mission(s, "self", "mine", &messages, &Palette::new(true))
            .into_iter().fold(col(), |tree, child| tree.child(child))
    }
    for count in [10, 1000] {
        let mut s = State::default();
        for i in 0..count {
            s.ledger_summaries.insert(format!("history-{i}"), ledger::Summary::default());
        }
        let dir = crate::tests::TempDir::new();
        let record = |mission: &str, parent: Option<&str>, peers: Vec<String>| {
            let created = serde_json::json!({
                "schemaVersion": 24, "recordType": "mission.created", "occurredAt": "2026-11-23T11:00:00Z",
                "metadata": {"missionId": mission, "prompt": "Peer work", "runtime": "codex", "model": "gpt", "createdAt": "2026-11-23T11:00:00Z", "continuesFrom": parent.map(|id| serde_json::json!({"missionId": id}))}
            });
            let documents = std::iter::once(created).chain(peers.into_iter().map(|id| serde_json::json!({
                "schemaVersion": 24, "recordType": "mission.peer", "occurredAt": "2026-11-23T11:00:00Z",
                "link": {"messageId": id, "direction": "posted", "peerTeammateId": "someone"}
            })));
            std::fs::write(dir.0.join(format!("{mission}.jsonl")), documents.map(|doc| format!("{doc}\n")).collect::<String>()).unwrap();
        };
        record("other", None, (0..count).map(|n| format!("other-msg-{n}")).collect());
        record("mine", Some("other"), vec!["my-message".into()]);
        let mut session = ledger::Session::new(dir.0.clone(), "mine".into());
        let snapshot = session.poll().unwrap();
        assert_eq!(snapshot.peer_links.len(), count + 1);
        s.ledger = Some(LedgerPane {
            snapshot,
            header: Teammate { id: "self".into(), name: "Self".into(), role: String::new(),
                model: None, runtime: None, folder: None, runs_in: "ask".into(), account: None, busy: false },
            cold_tip: None, conversation: Conversation { conversation_id: Some("mine".into()), turns: Vec::new() }, items: Vec::new(),
            dir: Default::default(), worker: None, due: 0., loading: false, after_tip: None,
            after_tip_deadline: None, backoff: 0.,
        });
        let mut rt = rune::Runtime::new(s, view, (900., 700.), rune::Env::new(true, 1.));
        rt.frame(0.);
        PEER_LINK_VISITS.with(|n| n.set(0));
        PEER_SUMMARY_VISITS.with(|n| n.set(0));
        rt.update(|_, _| {});
        rt.frame(0.);
        assert_eq!(PEER_LINK_VISITS.with(|n| n.replace(0)), 1, "a frame visits just its own link");
        assert_eq!(PEER_SUMMARY_VISITS.with(|n| n.replace(0)), 0, "redraw rescanned receiving missions");
    }
}
