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

/// The phases a run is still going in (BesideConversation.tsx:41 `GOING`, App's LiveRunPhase): the face works while
/// the conversation's row is in one of them.
const GOING: [&str; 3] = ["starting", "running", "cancelling"];

pub(super) fn beside_panel(s: &State, p: &Palette) -> Option<El> {
    if !beside_shown(s) {
        return None;
    }
    let beside = s.beside.as_ref()?;
    let l = crate::look::controls::Look::of(p);
    // App.tsx:11350 passes a looked-up teammate, not the run’s stored label.
    let owner = beside.owner_name.as_ref().and_then(|n| s.teammates.iter().find(|t| &t.name == n));
    let name = owner.map_or_else(|| BESIDE_FALLBACK_NAME.into(), |t| t.name.clone());
    let title = beside.title.clone();
    let aria = beside_aria_label(&title);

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
                    // As the middle's thread: opened at its newest words, and it follows them while it is left there.
                    .key(format!("beside-scroll/{}", beside.mission_id))
                    .scroll(ScrollSpec {
                        stick_bottom: true,
                    })
                    .child(beside_thread(s, beside, owner, p)),
            ),
    )
}

/// BesideConversation.tsx:77–103 mounts the same Thread, without a composer
/// or approval-answering callbacks. Give that renderer the other record,
/// not the currently selected conversation's State.
fn beside_thread(s: &State, beside: &BesideState, owner: Option<&Teammate>, p: &Palette) -> El {
    crate::messages::message_column_beside(s, beside, owner, p).key("beside-thread")
}

/// A file action belongs to a particular open side transcript and admitted
/// working directory, never to the middle's selected folder or draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BesideFiles {
    anchor: String,
    visit: Option<SideVisit>,
    room:Option<RoomFileVisit>,
    mission: Option<String>,
    folder: Option<std::path::PathBuf>,
    profile: Option<std::path::PathBuf>,
    pub(super) running: bool,
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct RoomFileVisit { room:String, post:String, member:String, page_visit:u64 }

impl BesideFiles {
    pub(super) fn drawn(s: &State, beside: &BesideState, mission: Option<&str>) -> Self {
        let meta = match mission {Some(id)=>beside.metas.iter().find(|m|m.mission_id==id),None=>beside.metas.last()};
        let folder = meta.filter(|m| {
            let here=crate::messages::cloud_files_here(s,&m.mission_id);
            if m.cloud_computer {here==Some(true)} else {here!=Some(false)}
        }).and_then(|m|m.cwd.as_deref()).map(std::path::PathBuf::from)
            .filter(|path| path.is_absolute());
        Self { anchor: beside.mission_id.clone(), visit:Some(beside.visit.clone()), room:None, mission: meta.map(|m|m.mission_id.clone()), folder,
            profile:s.data.as_ref().map(|store|store.root().to_owned()), running:beside.running }
    }
    pub(super) fn drawn_room(s:&State,room:&str,post:&str,member:&str,mission:&str,r:&crate::room_screen::RoomAnswerRecord)->Self {
        let folder=r.meta.as_ref().filter(|m|m.mission_id==mission).filter(|m|{
            let here=crate::messages::cloud_files_here(s,&m.mission_id);
            if m.cloud_computer {here==Some(true)}else{here!=Some(false)}
        }).and_then(|m|m.cwd.as_deref()).map(std::path::PathBuf::from).filter(|p|p.is_absolute());
        Self{anchor:mission.to_owned(),visit:None,room:Some(RoomFileVisit{
            room:room.into(),post:post.into(),member:member.into(),page_visit:s.page_visit,
        }),mission:Some(mission.into()),folder,profile:s.data.as_ref().map(|store|store.root().to_owned()),running:r.running}
    }
    pub(super) fn key_prefix(&self)->String{
        if let Some(room)=&self.room {format!("room/{}/{}/{}/{}",room.room,room.post,room.member,self.anchor)}
        else{format!("beside/{}/{}",self.anchor,self.mission.as_deref().unwrap_or(""))}
    }
    pub(super) fn metadata<'a>(&self,s:&'a State)->Option<&'a ledger::Metadata>{
        if self.room.is_some(){return s.rooms.records.get(&self.anchor)?.meta.as_ref();}
        s.beside.as_ref()?.metas.iter().find(|m|Some(m.mission_id.as_str())==self.mission())
    }
    pub(super) fn items<'a>(&self,s:&'a State)->Option<&'a [ledger::Item]>{
        if self.room.is_some(){return s.rooms.records.get(&self.anchor).map(|r|r.items.as_ref());}
        s.beside.as_ref().map(|p|p.items.as_slice())
    }

    pub(super) fn folder(&self)->Option<&std::path::Path>{self.folder.as_deref()}
    pub(super) fn mission(&self)->Option<&str>{self.mission.as_deref()}
    pub(super) fn active(&self,s:&State)->bool{
        if let Some(room)=&self.room {
            return s.data.as_ref().map(|store|store.root())==self.profile.as_deref()
                && crate::pages::is(s,crate::pages::Page::Rooms)
                && s.page_visit==room.page_visit
                && matches!(&s.rooms.active,crate::room_screen::RoomView::Room(id) if id==&room.room)
                && s.rooms.rooms.iter().find(|r|r.room_id==room.room)
                    .and_then(|r|r.posts.iter().find(|p|p.post_id==room.post))
                    .and_then(|p|p.missions.get(&room.member))==Some(&self.anchor)
                && s.rooms.records.get(&self.anchor).is_some_and(|record|{
                    let current=Self::drawn_room(s,&room.room,&room.post,&room.member,&self.anchor,record);
                    current.folder==self.folder
                });
        }
        s.data.as_ref().map(|store|store.root())==self.profile.as_deref()
            && s.beside.as_ref().is_some_and(|beside|beside.mission_id==self.anchor && Some(&beside.visit)==self.visit.as_ref()
                && {let current=Self::drawn(s,beside,self.mission.as_deref());current.mission==self.mission&&current.folder==self.folder})
    }
    pub(super) fn open(&self,s:&mut State,target:crate::reply_actions::FileTarget){
        if self.active(s) {
            if self.room.is_some() && self.folder.is_none(){
                s.rooms.notice=Some("This conversation has no folder.".into());
                return;
            }
            crate::reply_actions::open_file_for_beside(s,target,self.clone());
        }
    }
    pub(super) fn reveal(&self,s:&mut State,path:&str){
        crate::handed_files::reveal_beside_file(s,self,path);
    }

}

/// How often a conversation still going is read again: the middle's own pace (main.rs, `pane.due`).
const READ_AGAIN: f64 = 0.25;
const COULD_NOT_READ: &str = "Local conversation could not be read.";

/// One read of the conversation beside, off the window's thread; its reader comes back with it.
pub(super) type BesideAnswer = Result<Box<(ledger::Session, ledger::Snapshot)>, Box<ledger::Session>>;

/// Follow the conversation beside, as the middle follows its own: read at once when it opens, four times a second while
/// it goes, and a second after its record changes on disk once it has stopped. Nothing is read while it is not drawn,
/// and a finished one asks for no wake of its own.
pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(answer) = s.beside_job.take()
        && let Some(beside) = s.beside.as_mut()
    {
        let (session, snapshot) = match answer {
            Ok(read) => { let (session, snapshot) = *read; (session, Some(snapshot)) }
            Err(session) => (*session, None),
        };
        // The answer of a panel closed since, or opened on another conversation, is dropped with its reader.
        if session.anchor() == beside.mission_id {
            changed = true;
            beside.reader = Some(session);
            match snapshot {
                Some(mut snapshot) => {
                    beside.problem = match &snapshot.run_end {
                        Some(ledger::RunEnd::Failed { message, .. }) if !message.is_empty() => Some(locust_core::secrets::redact_secrets(message)),
                        _ => None,
                    };
                    beside.items = std::mem::take(&mut snapshot.items);
                    beside.metas = snapshot.turn_metas.clone();
                    beside.live = snapshot.live.clone();
                    beside.running = snapshot.running;
                    beside.snapshot = Some(snapshot);
                    (beside.read, beside.wait) = (true, READ_AGAIN);
                }
                None => {
                    beside.problem = Some(COULD_NOT_READ.into());
                    // Read again after 2 s, 4 s, 8 s, up to 30 s.
                    (beside.read, beside.wait) = (false, (beside.wait * 2.0).clamp(2.0, 30.0));
                }
            }
            beside.due = now + beside.wait;
            beside.disk_check_at = now + 1.0;
        }
    }
    if !beside_shown(s) {
        return changed;
    }
    let State { beside: Some(beside), beside_job, recent, .. } = s else { return changed };
    let Some(reader) = beside.reader.as_ref() else { return changed };
    let going = beside.running || recent.iter().any(|r| r.id == beside.mission_id && GOING.contains(&r.state.as_str()));
    if beside.read && !going {
        if now < beside.disk_check_at {
            return changed;
        }
        beside.disk_check_at = now + 1.0;
        if !reader.changed_on_disk() {
            return changed;
        }
        beside.due = now;
    }
    if now < beside.due {
        tx.wake_after(std::time::Duration::from_secs_f64(beside.due - now));
        return changed;
    }
    if let Some(mut reader) = beside.reader.take() {
        beside_job.request((), move |()| match reader.poll() {
            Ok(snapshot) => Ok(Box::new((reader, snapshot))),
            Err(_) => Err(Box::new(reader)),
        });
    }
    changed
}

pub(super) fn open_beside_here(s: &mut State, tx: &mut Tx) {
    let Some(beside) = s.beside.take() else {
        return;
    };
    if let Some(item) = s.recent.iter().find(|r| r.id == beside.mission_id).cloned() {
        open_recent(s, item, tx);
    }
}

/// An address reopened later is a new surface even when its mission hasn't changed.
#[derive(Clone,Debug,Default)]
pub(super) struct SideVisit(std::sync::Arc<()>);
impl PartialEq for SideVisit {
    fn eq(&self,other:&Self)->bool { std::sync::Arc::ptr_eq(&self.0,&other.0) }
}
impl Eq for SideVisit {}

#[derive(Default)]
pub struct BesideState {
    pub(super) visit: SideVisit,
    pub mission_id: String,
    pub title: String,
    pub owner_name: Option<String>,
    /// The conversation as it was last read.
    pub items: Vec<ledger::Item>,
    pub metas: Vec<ledger::Metadata>,
    /// The reader's own timings, terminal receipt and other thread facts.
    /// Items are moved to the displayed slice rather than copied.
    pub snapshot: Option<ledger::Snapshot>,
    pub live: Option<locust_core::thread_view::LiveLine>,
    pub running: bool,
    /// Why its last turn failed, or why it could not be read.
    pub problem: Option<String>,
    /// How many rows of earlier turns were asked for, past the newest ones.
    pub earlier_rows: Option<usize>,
    /// Its reader, away while a read of it is under way.
    pub reader: Option<ledger::Session>,
    pub(super) read: bool,
    pub(super) due: f64,
    pub(super) wait: f64,
    pub(super) disk_check_at: f64,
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

#[cfg(test)]
#[path = "beside_live_tests.rs"]
mod beside_live_tests;
