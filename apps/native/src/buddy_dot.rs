//! The buddy's item in the menu bar: the ghost as a monochrome template, tinted by macOS like the icons beside it
//! (Colin, 1 Dec: a coloured dot stood out in a monochrome menu bar), a tooltip saying what most needs the person, and a
//! menu with every session and the switches. The colour, the words and the menu are pure functions; the
//! status item itself (`mac_dot`) is only ever made by the running helper, never by a test.
use crate::buddy::{PetChoice, State};
use locust_core::buddy::hook_setup::Status;
use locust_core::buddy::settings::{self, Corner, Look, Volume, QUIET_DEFAULT};
use locust_core::buddy::{folder_name, name_of, row_state, Board, BuddySettings, BuddyState, Key, Session};
use std::collections::HashMap;
use locust_core::store::Store;

/// What the dot shows and how its menu is made. The real one is the Mac's status item; tests pass one that records.
pub trait DotHost {
    fn show(&mut self, colour: [u8; 3], tooltip: &str);
    fn set_menu(&mut self, items: &[DotItem]);
}

/// One line of the dot's menu. `id` is what a pick sends back: `row:<session id>` for a session, else a switch's name. The
/// `avatar:` lines sit in a menu of their own, under the `avatar` line before them.
#[derive(Debug, Clone, PartialEq)]
pub struct DotItem {
    pub id: String,
    pub label: String,
    pub checked: bool,
}

/// Each state's colour, in the order the board ranks them.
pub fn dot_colour(state: BuddyState) -> [u8; 3] {
    match state {
        BuddyState::NeedsYou => [246, 166, 35],
        BuddyState::Blocked => [197, 48, 48],
        BuddyState::Ready => [31, 157, 85],
        BuddyState::Working => [59, 130, 246],
        BuddyState::Idle => [140, 148, 163],
    }
}

/// What the tooltip says for the board's top state.
pub fn dot_tooltip(board: &Board) -> String {
    let top = board.rows().into_iter().next();
    match (board.top(), top) {
        (BuddyState::NeedsYou, _) => match board.rows().iter().filter(|s| s.state == BuddyState::NeedsYou).count() {
            1 => "1 needs you".to_owned(),
            n => format!("{n} need you"),
        },
        (BuddyState::Blocked, Some(session)) => format!("{} is stuck", name_of(session)),
        (BuddyState::Ready, Some(session)) => format!("{} finished", name_of(session)),
        _ => "Nothing needs you".to_owned(),
    }
}

fn volume_label(volume: Volume) -> &'static str {
    match volume {
        Volume::Quiet => "Quiet",
        Volume::Medium => "Medium",
        Volume::Full => "Full",
    }
}

fn item(id: &str, label: &str, checked: bool) -> DotItem {
    DotItem { id: id.to_owned(), label: label.to_owned(), checked }
}

/// How a session's row is named in the menu, before the session's own id: the board can change while the menu is open,
/// so a row's place in it says nothing by the time it is picked.
pub(crate) const ROW: &str = "row:";

/// The session a picked row is for, if it is still on the board.
pub(crate) fn session_of(s: &State, picked: &str) -> Option<Key> {
    let id = picked.strip_prefix(ROW)?;
    s.board.rows().iter().find(|session| session.key.id == id).map(|session| session.key.clone())
}

/// The menu: each session, then the switches. `login` is whether the helper starts at login, or `None` when it cannot
/// (not run from its app), and the item is left out. Sessions go by folder name; the app passes chat titles in.
#[cfg(test)]
pub fn dot_menu(board: &Board, settings: &BuddySettings, login: Option<bool>, hooks: &Status) -> Vec<DotItem> {
    dot_menu_named(board, settings, login, hooks, &HashMap::new(), &[])
}

/// [`dot_menu`] with the Claude app's chat titles by session id: a row says the chat's title, else its folder, then
/// what it is doing, as the list does.
pub fn dot_menu_named(board: &Board, settings: &BuddySettings, login: Option<bool>, hooks: &Status, titles: &HashMap<String, String>, pets: &[PetChoice]) -> Vec<DotItem> {
    let name = |session: &Session| titles.get(&session.key.id).cloned().unwrap_or_else(|| folder_name(session));
    let mut menu: Vec<DotItem> =
        board.rows().into_iter().map(|session| DotItem { id: format!("{ROW}{}", session.key.id), label: format!("{} · {}", name(session), row_state(session)), checked: false }).collect();
    let setup = match hooks {
        Status::Present { .. } => "Remove from Claude Code…",
        Status::Outdated { .. } => "Reconnect to Claude Code…",
        _ => "Set up Claude Code…",
    };
    menu.push(item("pet", "Show the pet", settings.look == Look::Pet));
    menu.extend(avatar_items(settings, pets));
    // An installed pet is a picture only.
    if settings.pet.as_ref().is_none_or(|(source, _)| source == crate::buddy_pixel::SOURCE) {
        menu.push(item("ascii", "ASCII style", settings.ascii));
    }
    menu.extend([
        item("desk", "Computer and helpers", settings.desk),
        item("corner", "Move to the next corner", false),
        item("speak", "Speak alerts", settings.speak),
        item("volume", &format!("Voice volume: {}", volume_label(settings.volume)), false),
        item("quiet", "Quiet from 10 PM to 8 AM", settings.quiet.is_some()),
    ]);
    menu.extend(login.map(|checked| item("login", "Start at login", checked)));
    menu.extend([item("setup", setup, false), item("quit", "Quit Locust Buddy", false)]);
    menu
}

/// The furry ghost's name in the menu, and what picking it sends back.
const FURRY: &str = "Furry ghost";
const FURRY_ID: &str = "avatar:furry";

/// What picking this pet sends back.
fn avatar_id(source: &str, id: &str) -> String {
    format!("avatar:{source}:{id}")
}

/// The buddy item and, under it, everyone to pick from: Locust's furry ghost first, then each pet. Its own line names
/// the one chosen (by its id when it is no longer installed).
fn avatar_items(settings: &BuddySettings, pets: &[PetChoice]) -> Vec<DotItem> {
    let chosen = |pet: &PetChoice| settings.pet.as_ref().is_some_and(|(source, id)| (source, id) == (&pet.source, &pet.id));
    let name = match &settings.pet {
        None => FURRY.to_owned(),
        Some((_, id)) => pets.iter().find(|pet| chosen(pet)).map_or_else(|| id.clone(), |pet| pet.name.clone()),
    };
    let mut items = vec![item("avatar", &format!("Buddy: {name}"), false), item(FURRY_ID, FURRY, settings.pet.is_none())];
    items.extend(pets.iter().map(|pet| item(&avatar_id(&pet.source, &pet.id), &pet.name, chosen(pet))));
    items
}

/// What the helper must do beyond changing its state after a pick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DotEffect {
    Nothing,
    /// The pet moved: the overlay goes to this corner.
    Moved(Corner),
    Quit,
}

/// The corner after `corner`: bottom right, bottom left, top left, top right, round again.
fn next_corner(corner: Corner) -> Corner {
    match corner {
        Corner::BottomRight => Corner::BottomLeft,
        Corner::BottomLeft => Corner::TopLeft,
        Corner::TopLeft => Corner::TopRight,
        Corner::TopRight => Corner::BottomRight,
    }
}

/// Applies a pick from the menu. A changed setting is saved when there is a store to save to.
pub fn dot_picked(s: &mut State, id: &str, store: Option<&Store>) -> DotEffect {
    let mut effect = DotEffect::Nothing;
    match id {
        "pet" => s.settings.look = if s.settings.look == Look::Pet { Look::DotOnly } else { Look::Pet },
        "speak" => s.settings.speak = !s.settings.speak,
        "ascii" => {
            s.settings.ascii = !s.settings.ascii;
            // Turned on while hidden, it comes out.
            s.settings.look = Look::Pet;
            crate::buddy::pet_changed(s, store.map(crate::pet_picks::library_for));
        }
        "desk" => s.settings.desk = !s.settings.desk,
        "volume" => s.settings.volume = s.settings.volume.next(),
        _ if id.starts_with("avatar:") => {
            let pick = if id == FURRY_ID { None } else { s.pets.iter().find(|pet| avatar_id(&pet.source, &pet.id) == id).map(|pet| (pet.source.clone(), pet.id.clone())) };
            // A pet the menu no longer offers changes nothing.
            if pick.is_none() && id != FURRY_ID {
                return DotEffect::Nothing;
            }
            // Read again, so a pet installed since the helper started is offered from now on.
            let library = store.map(crate::pet_picks::library_for);
            if library.is_some() {
                s.pets = crate::buddy::pet_choices(library.as_ref());
            }
            s.settings.pet = pick;
            // Picked while hidden, it comes out.
            s.settings.look = Look::Pet;
            crate::buddy::pet_changed(s, library);
        }
        "quiet" => s.settings.quiet = if s.settings.quiet.is_some() { None } else { Some(QUIET_DEFAULT) },
        "corner" => {
            // From a dragged spot, the pet goes back to the main screen, at the corner after the one its bubble opened from.
            s.settings.spot = None;
            s.settings.corner = next_corner(s.settings.corner);
            effect = DotEffect::Moved(s.settings.corner);
        }
        "setup" => {
            crate::buddy::setup_pressed(s);
            return DotEffect::Nothing;
        }
        "quit" => return if crate::buddy::quit_ready(s) { DotEffect::Quit } else { DotEffect::Nothing },
        // The person's own pick is the only thing that ever sets it. Not run from the app, there is nothing to flip.
        "login" => {
            if let Some(login) = s.login.as_mut() {
                login.toggle();
            }
            return DotEffect::Nothing;
        }
        row => {
            if let Some(key) = session_of(s, row) {
                crate::buddy::open_pressed(s, &key);
            }
            return DotEffect::Nothing;
        }
    }
    if let Some(store) = store
        && let Err(error) = settings::save(store, &s.settings)
    {
        eprintln!("Locust Buddy could not save its settings: {error}");
    }
    effect
}

/// The Mac's status item for the dot. Made on the main thread by the running helper only.
#[cfg(target_os = "macos")]
pub fn mac_dot(on_pick: impl Fn(&str) + Send + Sync + 'static) -> Result<Box<dyn DotHost>, String> {
    mac::Dot::new(on_pick).map(|dot| Box::new(dot) as Box<dyn DotHost>)
}

#[cfg(not(target_os = "macos"))]
pub fn mac_dot(_on_pick: impl Fn(&str) + Send + Sync + 'static) -> Result<Box<dyn DotHost>, String> {
    Err("the menu bar dot is for the Mac".to_owned())
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{DotHost, DotItem, ROW};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
    use objc2_app_kit::NSImage;
    use objc2_foundation::{NSObject, NSObjectProtocol, NSSize, NSString};
    use std::sync::Arc;

    /// What a pick needs: where to send the id. Each menu item carries its own id (its `representedObject`), so a menu
    /// that is replaced while it is open can never send a newer menu's id for an older item.
    pub struct Picks {
        send: Arc<dyn Fn(&str) + Send + Sync>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "LocustBuddyDotTarget"]
        #[ivars = Picks]
        struct DotTarget;
        unsafe impl NSObjectProtocol for DotTarget {}
        impl DotTarget {
            #[unsafe(method(dotPick:))]
            fn dot_pick(&self, sender: &AnyObject) {
                // SAFETY: `sender` is the NSMenuItem the menu sent this action for; its `representedObject` is the NSString
                // `set_menu` put there, or nil.
                let id: Option<Retained<NSString>> = unsafe { msg_send![sender, representedObject] };
                if let Some(id) = id {
                    (self.ivars().send)(&id.to_string());
                }
            }
        }
    );

    impl DotTarget {
        fn new(mtm: MainThreadMarker, picks: Picks) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(picks);
            // SAFETY: NSObject's `init` on a freshly allocated, ivar-initialised instance.
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct Dot {
        item: Retained<AnyObject>,
        target: Retained<DotTarget>,
        /// Whether the ghost has been put on the button.
        drawn: bool,
    }

    /// The ghost, 18 points (36 pixels), as a template image: macOS draws it in the menu bar's own ink, light or dark.
    const GHOST_PNG: &[u8] = include_bytes!("../assets/tray/buddyGhostTemplate@2x.png");

    fn ghost() -> Option<Retained<NSImage>> {
        // SAFETY: an NSData over a static byte slice, an NSImage made from it (nil if it cannot decode), and its size
        // and template flag set. Every receiver is a class or an object just made, on the main thread.
        unsafe {
            let data: Retained<AnyObject> =
                msg_send![class!(NSData), dataWithBytes: GHOST_PNG.as_ptr().cast::<std::ffi::c_void>(), length: GHOST_PNG.len()];
            let image: Option<Retained<NSImage>> = msg_send![NSImage::alloc(), initWithData: &*data];
            let image = image?;
            let _: () = msg_send![&*image, setSize: NSSize::new(18.0, 18.0)];
            let _: () = msg_send![&*image, setTemplate: true];
            Some(image)
        }
    }

    impl Dot {
        pub fn new(on_pick: impl Fn(&str) + Send + Sync + 'static) -> Result<Self, String> {
            let mtm = MainThreadMarker::new().ok_or("the menu bar dot is made on the main thread")?;
            let target = DotTarget::new(mtm, Picks { send: Arc::new(on_pick) });
            // SAFETY: the system status bar and a variable-length item (-1.0 is NSVariableStatusItemLength).
            let item = unsafe {
                let bar: Retained<AnyObject> = msg_send![class!(NSStatusBar), systemStatusBar];
                let item: Retained<AnyObject> = msg_send![&*bar, statusItemWithLength: -1.0f64];
                item
            };
            Ok(Dot { item, target, drawn: false })
        }

        fn button(&self) -> Option<Retained<AnyObject>> {
            // SAFETY: `button` returns the item's NSStatusBarButton, or nil.
            unsafe { msg_send![&*self.item, button] }
        }
    }

    impl DotHost for Dot {
        /// The colour is for the recording host in tests; the Mac item is always the monochrome ghost.
        fn show(&mut self, _colour: [u8; 3], tooltip: &str) {
            let Some(button) = self.button() else { return };
            if !self.drawn
                && let Some(image) = ghost()
            {
                // SAFETY: `setImage:` takes an NSImage.
                unsafe {
                    let _: () = msg_send![&*button, setImage: &*image];
                }
                self.drawn = true;
            }
            // SAFETY: `setToolTip:` takes an NSString.
            unsafe {
                let _: () = msg_send![&*button, setToolTip: &*NSString::from_str(tooltip)];
            }
        }

        fn set_menu(&mut self, items: &[DotItem]) {
            // SAFETY: a new NSMenu filled with new NSMenuItems whose target is `self.target`, which lives as long as the
            // status item; their action is the target's `dotPick:`.
            unsafe {
                let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
                let _: () = msg_send![&*menu, setAutoenablesItems: false];
                let mut under: Option<Retained<AnyObject>> = None;
                for (at, item) in items.iter().enumerate() {
                    let entry: Retained<AnyObject> = msg_send![class!(NSMenuItem), new];
                    let _: () = msg_send![&*entry, setTitle: &*NSString::from_str(&item.label)];
                    let _: () = msg_send![&*entry, setRepresentedObject: &*NSString::from_str(&item.id)];
                    // NSControlStateValueOn is 1, Off is 0.
                    let _: () = msg_send![&*entry, setState: isize::from(item.checked)];
                    let _: () = msg_send![&*entry, setTarget: &*self.target];
                    let _: () = msg_send![&*entry, setAction: sel!(dotPick:)];
                    if item.id == "avatar" {
                        let more: Retained<AnyObject> = msg_send![class!(NSMenu), new];
                        let _: () = msg_send![&*more, setAutoenablesItems: false];
                        let _: () = msg_send![&*entry, setSubmenu: &*more];
                        under = Some(more);
                    }
                    let into = under.as_ref().filter(|_| item.id.starts_with("avatar:")).unwrap_or(&menu);
                    let _: () = msg_send![&**into, addItem: &*entry];
                    // Rows and switches are told apart by a rule above the first switch.
                    if item.id.starts_with(ROW) && items.get(at + 1).is_some_and(|next| !next.id.starts_with(ROW)) {
                        let rule: Retained<AnyObject> = msg_send![class!(NSMenuItem), separatorItem];
                        let _: () = msg_send![&*menu, addItem: &*rule];
                    }
                }
                let _: () = msg_send![&*self.item, setMenu: &*menu];
            }
        }
    }

    impl Drop for Dot {
        fn drop(&mut self) {
            // SAFETY: the item came from this status bar; removing it takes the dot out of the menu bar.
            unsafe {
                let bar: Retained<AnyObject> = msg_send![class!(NSStatusBar), systemStatusBar];
                let _: () = msg_send![&*bar, removeStatusItem: &*self.item];
            }
        }
    }
}

#[cfg(test)]
#[path = "the_menu_bar_ghost_is_monochrome_tests.rs"]
mod the_menu_bar_ghost_is_monochrome_tests;

#[cfg(test)]
#[path = "the_avatar_item_swaps_the_pet_tests.rs"]
mod the_avatar_item_swaps_the_pet_tests;
