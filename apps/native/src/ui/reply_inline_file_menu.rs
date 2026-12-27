//! The shared right-click file menu on inline reply code (ThreadItems.tsx:282–290; App.tsx:2823–2864).
use super::*;
use crate::file_menu::{self, FileMenuId};

const INLINE_ID: &str = "locust-inline-file:";

pub(super) fn span_id(words: &str) -> Option<String> {
    file_menu::looks_like_file_path(words).then(|| format!("{INLINE_ID}{}", words.trim()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Owner {
    draft: String,
    folder: Option<String>,
    changes: bool,
    viewer: Option<String>,
    activity: Option<Activity>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Activity {
    Thread { mission: Option<String>, tip: Option<String> },
    Column((String, String, String)),
}

pub(super) fn owner(s: &State) -> Option<Owner> {
    let draft = crate::composer_wiring::conversation_draft_key(s)?;
    let target = crate::composer_target(s)?;
    let folder = match crate::thread_view::conversation_run_folder(s, Some(target.teammate)) {
        locust_core::native::RunFolder::Here(path) if path.is_absolute() => path.to_str().map(str::to_owned),
        _ => None,
    };
    Some(Owner { draft, folder, changes: false, viewer: None, activity: None })
}

fn changes_owner(s: &State) -> Option<Owner> {
    if !crate::changes_panel::in_slot(s) {
        return None;
    }
    let draft = crate::composer_wiring::conversation_draft_key(s)?;
    let folder = s.changes.folder.to_str().filter(|path| Path::new(path).is_absolute())?;
    (crate::thread_view::conversation_folder(s).as_deref() == Some(Path::new(folder))).then(|| Owner {
        draft, folder: Some(folder.to_owned()), changes: true, viewer: None, activity: None,
    })
}

// FileViewer.tsx:153: the basename has the common secondary-click file menu.
pub(super) fn viewer_owner(s: &State) -> Option<Owner> {
    let (target, _) = s.file_view.as_ref()?;
    let draft = crate::composer_wiring::conversation_draft_key(s)?;
    if s.file_view_draft.as_ref().is_some_and(|held| &draft != held) { return None; }
    let folder = super::viewer_folder(s).and_then(|path| path.to_str().map(str::to_owned));
    Some(Owner { draft, folder, changes: false, viewer: Some(target.path.clone()), activity: None })
}

struct Request {
    owner: Owner,
    path: String,
    platform: String,
}

impl Request {
    fn pack(&self) -> Result<String, serde_json::Error> {
        // The app uses serde_json without its own serde derive dependency.
        // Exactly one of the two activity arms may be present in the transient menu target.
        let activity = self.owner.activity.as_ref().map(|activity| match activity {
            Activity::Thread { mission, tip } => (Some((mission, tip)), None),
            Activity::Column(key) => (None, Some(key)),
        });
        serde_json::to_string(&(&self.owner.draft, &self.owner.folder, &self.path, self.owner.changes, &self.owner.viewer, activity, &self.platform))
    }
    fn unpack(packed: &str) -> Option<Self> {
        type ActivityWire = (Option<(Option<String>, Option<String>)>, Option<(String, String, String)>);
        let (draft, folder, path, changes, viewer, activity, platform):
            (String, Option<String>, String, bool, Option<String>, Option<ActivityWire>, String) =
            serde_json::from_str(packed).ok()?;
        let activity = match activity {
            None => None,
            Some((Some((mission, tip)), None)) => Some(Activity::Thread { mission, tip }),
            Some((None, Some(key))) => Some(Activity::Column(key)),
            Some(_) => return None,
        };
        if activity.is_some() && (changes || viewer.is_some()) { return None; }
        Some(Self { owner: Owner { draft, folder, changes, viewer, activity }, path, platform })
    }
}

fn action_for(id: FileMenuId) -> &'static str {
    match id {
        FileMenuId::Attach => "inline-file:attach",
        FileMenuId::Vscode => "inline-file:vscode",
        FileMenuId::Cursor => "inline-file:cursor",
        FileMenuId::Default => "inline-file:default",
        FileMenuId::Reveal => "inline-file:reveal",
        FileMenuId::CopyPath => "inline-file:copy-path",
        FileMenuId::CopyRelative => "inline-file:copy-relative",
        FileMenuId::CopyName => "inline-file:copy-name",
    }
}

pub(super) fn open(s: &mut State, expected: Option<&Owner>, id: &str, at: rune::PointerPress) {
    let Some(path) = id.strip_prefix(INLINE_ID).filter(|path| file_menu::looks_like_file_path(path)) else { return };
    let Some(current) = owner(s).filter(|now| Some(now) == expected) else { return };
    open_for(s, current, path, at);
}

/// ChangesPanel.tsx:247,365 passes the known path from git to the same menu as replies.
pub(super) fn open_changes(s: &mut State, folder: &Path, path: &str, at: rune::PointerPress) {
    let Some(current) = changes_owner(s).filter(|_| s.changes.folder == folder) else { return };
    open_for(s, current, path, at);
}

// ActivityCard.tsx:570,917,966,1108,1138 uses the same menu as the reply and viewer.
fn activity_owner(s: &State, mission: Option<&str>, column: Option<&crate::compare_view::ColumnFiles>) -> Option<Owner> {
    if let Some(column) = column {
        let folder = column.folder()?.to_str()?.to_owned();
        Some(Owner {
            draft: crate::composer_wiring::conversation_draft_key(s).unwrap_or_default(),
            folder: Some(folder), changes: false, viewer: None,
            activity: Some(Activity::Column(column.menu_key())),
        })
    } else {
        if !crate::pages::is(s, crate::pages::Page::Conversation) { return None; }
        let mut current = owner(s)?;
        let elsewhere = if let Some(mission) = mission {
            crate::messages::cloud_files_here(s, mission) == Some(false)
        } else {
            // The ungrouped fallback may not have a mission marker. No row in a
            // mixed cloud thread gains local disk authority by losing its marker.
            s.ledger.as_ref().is_some_and(|pane| {
                crate::messages::cloud_files_here(s, &pane.snapshot.tip) == Some(false)
                    || pane.snapshot.turn_metas.iter().any(|turn|
                        crate::messages::cloud_files_here(s, &turn.mission_id) == Some(false))
            })
        };
        if elsewhere {
            // A cloud path may be copied as words but never rooted in a local folder.
            current.folder = None;
        }
        current.activity = Some(Activity::Thread {
            mission: mission.map(str::to_owned),
            tip: s.ledger.as_ref().map(|pane| pane.snapshot.tip.clone()),
        });
        Some(current)
    }
}

fn activity_current(s: &State, activity: &Activity) -> Option<Owner> {
    match activity {
        Activity::Thread { mission, .. } => activity_owner(s, mission.as_deref(), None),
        Activity::Column(key) => {
            let column = crate::compare_view::ColumnFiles::menu_column(s, key)?;
            activity_owner(s, None, Some(&column))
        }
    }
}

/// Draw no filesystem probes. Recheck the originating conversation or exact column at the press.
pub(crate) fn activity_row(item: El, s: &State, path: &str, mission: Option<&str>,
    column: Option<&crate::compare_view::ColumnFiles>) -> El
{
    let Some(expected) = activity_owner(s, mission, column) else { return item };
    let path = path.to_owned();
    item.on_secondary_press(move |s: &mut State, at, _| {
        let Some(current) = expected.activity.as_ref().and_then(|a| activity_current(s, a)) else { return };
        if current == expected { open_for(s, current, &path, at); }
    })
}

pub(super) fn open_viewer(s: &mut State, expected: Option<&Owner>, platform: &str, editors: Option<&[String]>, at: rune::PointerPress) {
    let Some(current) = viewer_owner(s).filter(|now| Some(now) == expected) else { return };
    let path = current.viewer.clone().expect("the viewer's current file");
    if let Some(editors) = editors {
        let ids = editors.iter().map(String::as_str).collect::<Vec<_>>();
        place_menu(s, current, &path, at, platform, &ids);
    } else {
        open_for(s, current, &path, at);
    }
}

fn open_for(s: &mut State, current: Owner, path: &str, at: rune::PointerPress) {
    let platform = locust_core::installed_editors::this_platform();
    let editors = locust_core::installed_editors::installed_editors();
    let editor_ids: Vec<_> = editors.iter().map(|e| e.id.as_str()).collect();
    place_menu(s, current, path, at, platform, &editor_ids);
}

fn place_menu(s: &mut State, current: Owner, path: &str, at: rune::PointerPress, platform: &str, editor_ids: &[&str]) {
    let path = file_menu::rooted_path(path, current.folder.as_deref());
    let menu = file_menu::file_menu_choices(&path, current.folder.as_deref(), platform, editor_ids, false);
    let title = file_menu::file_base_name(&path);
    let target_draft_empty = current.draft.is_empty();
    let Ok(target) = (Request { owner: current, path, platform: platform.into() }).pack() else { return };
    s.row_menu = Some(crate::context_menu::MenuState {
        x: at.x, y: at.y, title, target,
        items: menu.into_iter().filter(|choice| choice.id != FileMenuId::Attach || !target_draft_empty)
            .map(|choice| crate::context_menu::Item::new(choice.label, action_for(choice.id))).collect(),
        ..Default::default()
    });
}

/// Menu rows are offers only. Recheck the draft and current root, absolute-path
/// authority and the resolved regular file before letting any host action through.
fn local_file(request: &Request) -> Option<PathBuf> {
    let roots = [PathBuf::from(request.owner.folder.as_deref()?)];
    if request.path.starts_with("//") || request.path.starts_with(r"\\") { return None; }
    let file_menu::RevealDecision::Ok { path, .. } = file_menu::decide_reveal(&request.path, &roots) else { return None };
    let real = path.canonicalize().ok()?;
    (real.is_file() && file_menu::inside_on_disk(&real, &roots)).then_some(real)
}

#[cfg(test)]
type TestInlineOpen = std::sync::Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;
#[cfg(test)]
thread_local! {
    pub(super) static TEST_INLINE_OPEN: std::cell::RefCell<Option<TestInlineOpen>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn run(s: &mut State, packed: &str, action: &str, tx: &mut Tx) -> bool {
    let Some(action) = action.strip_prefix("inline-file:") else { return false };
    let Some(request) = Request::unpack(packed) else { return true };
    let current = if let Some(activity) = &request.owner.activity { activity_current(s, activity) }
        else if request.owner.changes { changes_owner(s) } else if request.owner.viewer.is_some() { viewer_owner(s) } else { owner(s) };
    if current.as_ref() != Some(&request.owner) { return true; }
    let platform = request.platform.as_str();
    let copied = match action {
        "copy-path" => Some(file_menu::system_path(&request.path, platform)),
        "copy-relative" => Some(file_menu::system_path(&file_menu::relative_to_folder(
            &request.path, request.owner.folder.as_deref(), platform), platform)),
        "copy-name" => Some(file_menu::file_base_name(&request.path)),
        _ => None,
    };
    if let Some(words) = copied {
        request_copy(tx, words);
        return true;
    }
    let Some(real) = local_file(&request) else {
        s.composer_note = Some("That file is outside the folders your teammates work in, so Locust will not open it.".into());
        return true;
    };
    let result = match action {
        "attach" => {
            if request.owner.draft.is_empty() { return true; }
            crate::composer_wiring::attach_files(s, &[real.to_string_lossy().into_owned()]);
            // App.tsx:2833–2835 and Composer.tsx:1378–1382: attachIn
            // returns the keyboard to the message field of this same draft.
            tx.focus_key("composer");
            return true;
        }
        "reveal" | "default" => {
            let show = action == "reveal";
            let expected = request.owner.clone();
            #[cfg(test)]
            let fake = TEST_INLINE_OPEN.with(|slot| slot.borrow().clone());
            crate::desktop_open_ui::request(s, move || {
                // The menu was drawn and first checked earlier. Resolve under
                // the exact same captured root again on the opener worker.
                let current = local_file(&request).filter(|current| current == &real)
                    .ok_or_else(|| "That file is outside the folders your teammates work in, so Locust will not open it.".to_owned())?;
                #[cfg(test)]
                if let Some(fake) = fake { return fake(&current); }
                if show { file_menu::reveal_checked(&current) } else { open_document(&request.path, &current) }
            }, move |s, result| {
                let current = if let Some(activity) = &expected.activity { activity_current(s, activity) }
                    else if expected.changes { changes_owner(s) } else if expected.viewer.is_some() { viewer_owner(s) } else { owner(s) };
                if current.as_ref() == Some(&expected) {
                    if let Err(why) = result { s.composer_note = Some(why); }
                }
            });
            return true;
        },
        "vscode" | "cursor" => {
            locust_core::installed_editors::installed_editors().iter().find(|e| e.id.as_str() == action)
                .ok_or_else(|| "That editor is not on PATH.".to_owned())
                .and_then(|editor| locust_core::installed_editors::launch_editor(&editor.command, &real.to_string_lossy()).map_err(|error| error.to_string()))
        }
        _ => return true,
    };
    if let Err(why) = result { s.composer_note = Some(why); }
    true
}

/// index.ts:6662–6663. Check the actual target's kind too, so a visible
/// document-named symlink never launches a runnable file.
fn open_document(displayed: &str, path: &Path) -> Result<(), String> {
    if !file_menu::default_app_may_open(displayed) || !file_menu::default_app_may_open(&path.to_string_lossy()) {
        return Err("Locust opens only documents, pictures, sound and video in the default app, never a file it could run. Open this one in an editor.".into());
    }
    locust_core::desktop_open::document_checked(path, locust_core::desktop_open::Completion::Started)
        .map_err(|e| e.to_string())
}

pub(super) fn spans(inl: &rune_kit::markdown::Inline) -> Vec<(usize, usize, String)> {
    inl.spans.iter().filter_map(|(start, end, style)| {
        if !matches!(style, rune_kit::markdown::Style::Code) { return None; }
        Some((*start, *end, span_id(inl.text.get(*start..*end)?)?))
    }).collect()
}

pub(super) fn wire(mut item: El, spans: &[(usize, usize, String)], range: std::ops::Range<usize>, expected: Option<&Owner>) -> El {
    let mut added = false;
    for (a, b, id) in spans {
        let (start, end) = ((*a).max(range.start), (*b).min(range.end));
        if start < end {
            item = item.secondary_text_span((start - range.start)..(end - range.start), id.clone());
            added = true;
        }
    }
    if !added { return item; }
    let owner = expected.cloned();
    item.on_link_secondary(move |s: &mut State, id, at, _| open(s, owner.as_ref(), id, at))
}
