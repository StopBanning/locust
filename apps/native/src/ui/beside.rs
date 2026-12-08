//! Beside conversation panel — port of `BesideConversation.tsx`.

use super::*;

/// Words copied from Electron `BesideConversation.tsx`.
pub const BESIDE_OPEN_HERE: &str = "Open it here";
/// Electron `title` on the open-here control (its tooltip, BesideConversation.tsx:70).
pub const BESIDE_OPEN_HERE_TITLE: &str = "Open it here, to answer it";
pub const BESIDE_CLOSE: &str = "Close";
pub const BESIDE_FALLBACK_NAME: &str = "Conversation";

pub fn beside_aria_label(title: &str) -> String {
    format!("Beside: {title}")
}

/// Whether the conversation beside is drawn (App.tsx `besideRun`): the file panel holds one thing, and an open file wins
/// it; and the conversation already in the middle is never drawn a second time, whichever of its turns is open there.
pub(super) fn beside_shown(s: &State) -> bool {
    let Some(beside) = s.beside.as_ref() else { return false };
    if s.file_view.is_some() {
        return false;
    }
    let middle = selected_conversation(s)
        .and_then(|(_, c)| c.conversation_id.clone())
        .or_else(|| s.ledger.as_ref().map(|p| p.snapshot.tip.clone()));
    let Some(middle) = middle else { return true };
    let members: Vec<String> = sidebar::recent_as_missions(s)
        .into_iter()
        .find(|m| m.mission_id == beside.mission_id || m.member_ids.contains(&beside.mission_id))
        .map(|m| m.member_ids)
        .unwrap_or_default();
    middle != beside.mission_id && !members.contains(&middle)
}

/// What the conversation beside draws of a turn's items: what was asked and what has come back so far.
pub(super) fn beside_lines(items: &[ledger::Item]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            ledger::Item::User(text) | ledger::Item::Assistant { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The phases a run is still going in (BesideConversation.tsx:41 `GOING`, App's LiveRunPhase): the face works while
/// the conversation's row is in one of them.
const GOING: [&str; 3] = ["starting", "running", "cancelling"];

pub(super) fn beside_panel(s: &State, p: &Palette) -> Option<El> {
    if !beside_shown(s) {
        return None;
    }
    let beside = s.beside.as_ref()?;
    let l = crate::look::controls::Look::new(p.dark);
    // App.tsx:11350 passes a looked-up teammate, not the run’s stored label.
    let owner = beside.owner_name.as_ref().and_then(|n| s.teammates.iter().find(|t| &t.name == n));
    let name = owner.map_or_else(|| BESIDE_FALLBACK_NAME.into(), |t| t.name.clone());
    let title = beside.title.clone();
    let aria = beside_aria_label(&title);

    let mut thread = col().w_full().gap(8.0).padding(12.0);
    if !beside.prompt.is_empty() {
        thread = thread.child(
            col()
                .w_full()
                .padding(12.0)
                .radius(crate::look::shape::BESIDE_BESIDE_PANEL_CORNER)
                .fill(p.your_bubble)
                .child(
                    text(beside.prompt.clone())
                        .font(type_::BODY)
                        .color(p.text)
                        .w_full()
                        .wrap(),
                ),
        );
    }
    for line in &beside.reply_lines {
        thread = thread.child(
            text(line.clone())
                .font(type_::BODY)
                .color(p.text)
                .w_full()
                .wrap(),
        );
    }

    // `.lc-viewer__head` (shell.css:21152 at 3f8b2e0b2; BesideConversation.tsx:63-76): the owner's face at
    // `BOT_SIZE.besideHead` (botSizes.ts:53), working while the run goes; who over what (`.lc-beside__who`, 20917: a
    // column 1 apart), the name as `.lc-viewer__name` and the title as `.lc-beside__title` (20924: 11.5 in the window's
    // face, muted, one line cut short); a spacer; then the maximize and × icon buttons.
    let mut head = crate::browser_panel::viewer_head(&l, "beside-head");
    if let Some(owner) = owner {
        let running = s.recent.iter().any(|r| r.id == beside.mission_id && GOING.contains(&r.state.as_str()));
        let activity = if running { locust_core::bot_rig::FaceActivity::Working } else { locust_core::bot_rig::FaceActivity::Idle };
        head = head.child(
            el().key("beside-face").child(crate::look::faces::bot_face(
                s,
                &format!("beside-{}", owner.id),
                &owner.id,
                &owner.name,
                locust_core::bot_spec::bot_size::BESIDE_HEAD,
                crate::look::faces::BotFaceOpts { activity, ..Default::default() },
                &l,
            )),
        );
    }
    let caption = l.t.px("text-mono-caption");
    head = head
        .child(
            col()
                .key("beside-who")
                .min_w(0.0)
                .shrink()
                .gap(1.0)
                .child(crate::browser_panel::viewer_name(&l, name).key("beside-name"))
                .child(
                    text(title.clone())
                        .key("beside-title")
                        .font(rune::TextStyle { size: caption, ..type_::BODY }.lh(caption * type_::LEADING))
                        .color(l.c("text-muted"))
                        .truncate(),
                ),
        )
        .child(rune::spacer())
        .child(
            crate::browser_panel::viewer_action(&l, &crate::look::icons::MAXIMIZE, "beside-open-here", BESIDE_OPEN_HERE, BESIDE_OPEN_HERE_TITLE, false)
                .on_press_tx(|s: &mut State, tx| open_beside_here(s, tx)),
        )
        .child(
            crate::browser_panel::viewer_action(&l, &crate::look::icons::CLOSE, "beside-close", BESIDE_CLOSE, BESIDE_CLOSE, false)
                .on_press(|s: &mut State| s.beside = None),
        );

    // `.lc-viewer.lc-beside` (shell.css:20883-20903, 20913): the viewer's width, a hairline on its left, on
    // `--lc-bg-chrome`. The accessible name is the `aria-label` alone, never a drawn line (BesideConversation.tsx:62).
    Some(
        crate::browser_panel::viewer_pane(&l, s.layout_compact.get())
            .key("beside-panel")
            .role("complementary")
            .label(aria)
            .child(head)
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(thread),
            ),
    )
}

pub(super) fn open_beside_here(s: &mut State, tx: &mut Tx) {
    let Some(beside) = s.beside.take() else {
        return;
    };
    if let Some(item) = s.recent.iter().find(|r| r.id == beside.mission_id).cloned() {
        open_recent(s, item, tx);
    }
}

#[derive(Clone, Debug)]
pub struct BesideState {
    pub mission_id: String,
    pub title: String,
    pub owner_name: Option<String>,
    pub prompt: String,
    pub reply_lines: Vec<String>,
}

/// Never draw the conversation already in the middle a second time (Electron App.tsx).
pub fn beside_allowed(middle_mission_id: Option<&str>, beside_mission_id: &str) -> bool {
    middle_mission_id != Some(beside_mission_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    // a-conversation-opens-beside-another.test.tsx (words + guards)
    #[test]
    fn a_conversation_opens_beside_another_words() {
        assert_eq!(
            beside_aria_label("Count from 1 to 150."),
            "Beside: Count from 1 to 150."
        );
        assert_eq!(BESIDE_OPEN_HERE, "Open it here");
        assert_eq!(BESIDE_OPEN_HERE_TITLE, "Open it here, to answer it");
        assert_eq!(BESIDE_CLOSE, "Close");
        assert_eq!(BESIDE_FALLBACK_NAME, "Conversation");
        assert!(!beside_allowed(Some("mission_sable"), "mission_sable"));
        assert!(beside_allowed(Some("other"), "mission_sable"));
        assert!(beside_allowed(None, "mission_sable"));
    }
}

#[cfg(test)]
#[path = "beside_drawn_tests.rs"]
mod beside_drawn_tests;

#[cfg(test)]
#[path = "beside_port_tests.rs"]
mod beside_port_tests;
