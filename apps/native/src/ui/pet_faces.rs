//! A teammate wearing a pet: the pet drawn where the bot was (Electron's `TeammateBot` with a pet, `PetSprite.tsx`), its
//! row played for what the teammate is doing (`locust_core::pet_motion`), with a bot's marks kept: the waiting ring and
//! the presence dot. A pet that cannot be drawn shows its bot, never an empty box (`a-teammate-can-be-a-pet.test.tsx`).
//! Codex Buddy can wear a screen driven by its rig (`buddy_moves`), but a different sheet is drawn unmodified.
//!
//! Each worn pet's sheet is read and cut into its cells once, off the window thread; the cells become images.

use super::*;
use locust_core::bot_rig::FaceActivity;
use locust_core::bot_spec::{PetRef, PetSource};
use locust_core::pet_motion::{pet_cell_on, pet_fade_ms_on, pet_next_change_on, pet_state_for};
use locust_core::pet_puppets::{measured_puppet, wears_puppet, PetPuppet};
use locust_core::pets::PetState;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::path::{Path, PathBuf};

/// A sheet cut into cells: (row, column) to its pixels, how many rows it has, its in-betweens (`sheet_tweens`), and, for one of the pets Colin kept on
/// the sheet measured, its puppet and its resting drawing's pixels (`locust_core::pet_puppets::measured_puppet`).
type Cells = (Vec<((u32, u32), u32, u32, Vec<u8>)>, u8, u8, Option<PuppetCut>, bool);
type PuppetCut = (&'static PetPuppet, u32, u32, Vec<u8>);
type SheetAnswer = (u64, String, Option<Cells>);

// These are allowance for *unworn* faces, not a limit on the people drawn in a window.
// Charge two copies of the RGBA bytes (Rune retains a mip chain, at most 4/3 of that size).
// A larger atlas can be worn, but is not saved for another visit when its last owner goes.
const IDLE_SHEETS: usize = 8;
const IDLE_BYTES: usize = 64 * 1024 * 1024;
const IDLE_SLOTS: usize = 128;
const SHEET_READS: usize = 2;

#[derive(Clone, Copy)]
struct Limits { sheets: usize, bytes: usize, slots: usize }
impl Default for Limits {
    fn default() -> Self { Self { sheets: IDLE_SHEETS, bytes: IDLE_BYTES, slots: IDLE_SLOTS } }
}

#[derive(Default)]
struct Use {
    seen: u64,
    // Belongs to the last *completed* build. A failed build cannot release its leases.
    owned: bool,
    bytes: Option<usize>,
}

#[derive(Default)]
struct Owners {
    serial: u64,
    building: Option<u64>,
    sheets: HashMap<String, Use>,
    slots: HashMap<String, Use>,
}

impl Owners {
    fn mark(&mut self, key: &str, slot: bool) {
        let entries = if slot { &mut self.slots } else { &mut self.sheets };
        // The slot and sheet maps borrow their keys on ordinary animation frames.
        if !entries.contains_key(key) { entries.insert(key.to_owned(), Use::default()); }
        let used = entries.get_mut(key).unwrap();
        used.seen = self.serial;
        if self.building.is_none() { used.owned = true; }
    }
}

/// The view owns each sheet it draws until the next completed view drops that face. Every
/// cell is held, not just the Pixels of the current frame: the following frame must be able
/// to advance without reading it again. Retiring an idle sheet drops its Rune image handles.
pub(crate) struct PetFrame<'a>(&'a PetFaces);
impl Drop for PetFrame<'_> {
    fn drop(&mut self) {
        let mut owners = self.0.owners.borrow_mut();
        let frame = owners.building.take().expect("a pet build was open");
        if std::thread::panicking() { return; }
        let Owners { sheets, slots, .. } = &mut *owners;
        for used in sheets.values_mut().chain(slots.values_mut()) {
            used.owned = used.seen == frame;
        }
        drop(owners);
        self.0.trim();
    }
}


#[derive(Clone)]
pub(crate) enum Sheet {
    Asked,
    Ready {
        cells: HashMap<(u32, u32), rune::Image>,
        rows: u8,
        /// Drawings for each one of the 8-wide format (`PET_TWEENS_MAX`): 1, or 2-4 on a wider sheet.
        tweens: u8,
        puppet: Option<(&'static PetPuppet, rune::Image)> },
    Missing,
}

/// The last painted cell and the one fading off it (Electron PetSprite.tsx:141–145).
#[derive(Default)]
struct PetPaint {
    sheet: String,
    cell: Option<(u32, u32)>,
    fading: Option<((u32, u32), f64)>,
}

pub(crate) struct PetFaces {
    pub(crate) sheets: RefCell<HashMap<String, Sheet>>,
    /// Pets a face wanted while no sheet was asked for: read on the next poll.
    wanted: RefCell<Vec<PetRef>>,
    /// Ready Buddy sheets that are not the sheet measured for the rig.
    other_buddies: RefCell<HashSet<String>>,
    /// When each face's current state began, so a row that plays then settles starts from its first cell.
    clocks: RefCell<HashMap<String, (PetState, f64)>>,
    paint: RefCell<HashMap<String, PetPaint>>,
    /// The next absolute paint deadline on the pet clock: poll wakes and invalidates there.
    next_change: Cell<Option<f64>>,
    owners: RefCell<Owners>,
    limits: Limits,
    profile: RefCell<Option<Option<PathBuf>>>,
    generation: Cell<u64>,
    reads: RefCell<HashSet<(u64, String)>>,
    tx: Sender<SheetAnswer>,
    rx: Receiver<SheetAnswer>,
    #[cfg(test)]
    loader: Option<std::sync::Arc<dyn Fn(&locust_core::store::Store, &PetRef) -> Option<Cells> + Send + Sync>>,
    pub(crate) waker: RefCell<Option<rune::Waker>>,
}

/// Ready sprite assets shared with the team-card export worker.
#[derive(Clone, Default)]
pub(crate) struct PetSheets {
    ready: HashMap<String, Sheet>,
    other_buddies: HashSet<String>,
}

impl PetFaces {
    fn sync_profile(&self, root: Option<&Path>) {
        let mut profile = self.profile.borrow_mut();
        if profile.as_ref().map(|root| root.as_deref()) == Some(root) { return; }
        if profile.replace(root.map(Path::to_path_buf)).is_none() { return; }
        // A different profile may have a different sheet with the same pet id. An old
        // worker may still answer, but cannot land its bytes under the new profile.
        self.generation.set(self.generation.get().wrapping_add(1));
        self.sheets.borrow_mut().clear();
        self.wanted.borrow_mut().clear();
        self.other_buddies.borrow_mut().clear();
        self.clocks.borrow_mut().clear();
        self.paint.borrow_mut().clear();
        *self.owners.borrow_mut() = Owners::default();
        self.next_change.set(None);
        // Do not release the read slots until their workers actually answer.
    }

    pub(crate) fn begin_frame(&self, root: Option<&Path>) -> PetFrame<'_> {
        self.sync_profile(root);
        let mut owners = self.owners.borrow_mut();
        owners.serial = owners.serial.wrapping_add(1);
        owners.building = Some(owners.serial);
        PetFrame(self)
    }

    fn own_sheet(&self, key: &str) { self.owners.borrow_mut().mark(key, false); }
    fn own_slot(&self, key: &str) { self.owners.borrow_mut().mark(key, true); }

    fn trim(&self) {
        let mut owners = self.owners.borrow_mut();
        let mut sheets = self.sheets.borrow_mut();
        let idle = |key: &str, sheet: &Sheet| {
            !matches!(sheet, Sheet::Asked) && !owners.sheets.get(key).is_some_and(|used| used.owned)
        };
        let charge = |key: &str, sheet: &Sheet| {
            // Production receipts always record the charge before a Ready lands. Test and
            // export snapshots with an unknown charge are not a free idle atlas.
            owners.sheets.get(key).and_then(|used| used.bytes).unwrap_or_else(|| match sheet {
                Sheet::Ready { .. } => usize::MAX, _ => 0,
            })
        };
        let (count, bytes) = sheets.iter().filter(|(key, sheet)| idle(key, sheet))
            .fold((0usize, 0usize), |(count, total), (key, sheet)| (count + 1, total.saturating_add(charge(key, sheet))));
        if count > self.limits.sheets || bytes > self.limits.bytes {
            let mut candidates: Vec<_> = sheets.iter().filter(|(key, sheet)| idle(key, sheet))
                .map(|(key, sheet)| (owners.sheets.get(key).map_or(0, |used| used.seen), key.clone(), charge(key, sheet)))
                .collect();
            candidates.sort_unstable_by(|a, b| (b.0, &b.1).cmp(&(a.0, &a.1)));
            let (mut count, mut bytes) = (0, 0usize);
            let mut buddies = self.other_buddies.borrow_mut();
            for (_, key, cost) in candidates {
                if count < self.limits.sheets && cost <= self.limits.bytes.saturating_sub(bytes) {
                    count += 1;
                    bytes += cost;
                } else {
                    sheets.remove(&key);
                    buddies.remove(&key);
                }
            }
        }
        // Only requests from the completed view count. Already-running reads never get
        // another permit; an unmounted one is free when it finishes, not before.
        self.wanted.borrow_mut().retain(|pet| owners.sheets.get(&key_of(pet)).is_some_and(|used| used.owned));
        owners.sheets.retain(|key, used| used.owned || sheets.contains_key(key));
        let idle_count = owners.slots.values().filter(|used| !used.owned).count();
        if idle_count > self.limits.slots {
            let mut old: Vec<_> = owners.slots.iter().filter(|(_, used)| !used.owned)
                .map(|(slot, used)| (used.seen, slot.clone())).collect();
            old.sort_unstable();
            let mut clocks = self.clocks.borrow_mut();
            let mut paint = self.paint.borrow_mut();
            for (_, key) in old.into_iter().take(idle_count - self.limits.slots) {
                owners.slots.remove(&key);
                clocks.remove(&key);
                paint.remove(&key);
            }
        }
    }

    pub(crate) fn snapshot<'a>(&self, pets: impl Iterator<Item = &'a PetRef>) -> PetSheets {
        let sheets = self.sheets.borrow();
        let other_buddies = self.other_buddies.borrow();
        let mut snapshot = PetSheets::default();
        for pet in pets {
            let key = key_of(pet);
            if let Some(sheet @ Sheet::Ready { .. }) = sheets.get(&key) {
                if other_buddies.contains(&key) {
                    snapshot.other_buddies.insert(key.clone());
                }
                snapshot.ready.insert(key, sheet.clone());
            }
        }
        snapshot
    }

    pub(crate) fn restore_snapshot(&mut self, snapshot: PetSheets) {
        *self.sheets.get_mut() = snapshot.ready;
        *self.other_buddies.get_mut() = snapshot.other_buddies;
    }

    /// The state the pet face in `slot_key` was last drawn in, for the window's own tests.
    #[cfg(test)]
    pub(crate) fn drawn_state(&self, slot_key: &str) -> Option<PetState> {
        self.clocks.borrow().get(slot_key).map(|(state, _)| *state)
    }
}

impl Default for PetFaces {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            sheets: RefCell::default(),
            wanted: RefCell::default(),
            other_buddies: RefCell::default(),
            clocks: RefCell::default(),
            paint: RefCell::default(),
            next_change: Cell::new(None),
            owners: RefCell::default(),
            limits: Limits::default(),
            profile: RefCell::default(),
            generation: Cell::new(0),
            reads: RefCell::default(),
            tx,
            rx,
            #[cfg(test)]
            loader: None,
            waker: RefCell::new(None),
        }
    }
}

fn key_of(pet: &PetRef) -> String {
    let source = match pet.source {
        PetSource::Gallery => "gallery",
        PetSource::Codex => "codex",
        PetSource::Bundled => "bundled",
    };
    format!("{source}/{}", pet.id)
}

#[cfg(test)]
thread_local! {
    static TEST_NOW: Cell<Option<f64>> = const { Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    static OWNED_SLOT_KEYS: Cell<usize> = const { Cell::new(0) };
}

fn owned_slot_key(key: &str) -> String {
    #[cfg(test)]
    OWNED_SLOT_KEYS.set(OWNED_SLOT_KEYS.get() + 1);
    key.to_owned()
}

/// Allocate a slot key only when its clock or paint record first appears.
fn slot_record<'a, V>(slots: &'a mut HashMap<String, V>, key: &str, initial: impl FnOnce() -> V) -> &'a mut V {
    if !slots.contains_key(key) {
        slots.insert(owned_slot_key(key), initial());
    }
    slots.get_mut(key).expect("slot was present or just inserted")
}

fn now() -> f64 {
    #[cfg(test)]
    if let Some(at) = TEST_NOW.get() {
        return at;
    }
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}

/// How many drawings a sheet of `rows` rows has for each one of the 8-wide format (`PET_TWEENS_MAX`).
pub(crate) fn sheet_tweens(width: u32, height: u32, rows: u8) -> u8 {
    if rows == 11 { locust_core::pets::pet_tweens(width, height) } else { 1 }
}

/// A sheet's pixels cut into cells, eight across (times its in-betweens, `sheet_tweens`) and `rows` down. Rows nothing
/// plays through (a version 2 sheet's head turns and its walks) keep only the format's own 8 drawings.
pub(crate) fn cut_sheet(width: u32, height: u32, rgba: &[u8], rows: u8) -> Vec<((u32, u32), u32, u32, Vec<u8>)> {
    let tweens = u32::from(sheet_tweens(width, height, rows));
    let (cell_w, cell_h) = (width / (8 * tweens), height / u32::from(rows));
    let mut out = Vec::new();
    for row in 0..u32::from(rows) {
        let played = !(tweens > 1 && matches!(row, 1 | 2 | 9 | 10));
        for col in (0..8 * tweens).filter(|col| played || col % tweens == 0) {
            let mut cell = Vec::with_capacity((cell_w * cell_h * 4) as usize);
            for y in 0..cell_h {
                let start = (((row * cell_h + y) * width + col * cell_w) * 4) as usize;
                cell.extend_from_slice(&rgba[start..start + (cell_w * 4) as usize]);
            }
            out.push(((row, col), cell_w, cell_h, cell));
        }
    }
    out
}

fn ask_for(faces: &PetFaces, pet: &PetRef, key: &str, has_store: bool) {
    let mut wanted = faces.wanted.borrow_mut();
    if !wanted.iter().any(|w| key_of(w) == key) {
        wanted.push(pet.clone());
        drop(wanted);
        // A view at rest may have no next poll. A newly mounted owner asks exactly once;
        // the bounded read lane wakes again when it has room. No timer for an idle face.
        if has_store && let Some(wake) = faces.waker.borrow().as_ref() { wake(); }
    }
}

/// TeammateBot.tsx:408–415: a ready Buddy gets the rig only if the atlas has its measured screen.
pub(crate) fn buddy_uses_own_sheet(s: &State, pet: &PetRef) -> bool {
    let faces = &s.pet_faces;
    let key = key_of(pet);
    faces.own_sheet(&key);
    if !faces.sheets.borrow().contains_key(&key) {
        ask_for(faces, pet, &key, s.data.is_some());
    }
    faces.other_buddies.borrow().contains(&key)
}

fn atlas_cells(pet_id: &str, w: u32, h: u32, rgba: &[u8], rows: u8) -> Cells {
    use locust_core::buddy_moves::{screen_face_for, screen_fits};
    // pets.ts:145: classify the decoded pixels, not the name or path of the sheet.
    let other_buddy = screen_face_for(pet_id).is_some_and(|face| !screen_fits(face, rgba, w as usize, h as usize));
    let puppet = measured_puppet(pet_id, rgba, w as usize, h as usize).map(|p| {
        let (cw, ch, px) = crate::look::puppets::cut_rest(p, w, rgba);
        (p, cw, ch, px)
    });
    (cut_sheet(w, h, rgba, rows), rows, sheet_tweens(w, h, rows), puppet, other_buddy)
}

/// The pet's face at `size`, or None while its sheet is not ready (or cannot be drawn): the caller draws the bot.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pet_face(
    s: &State,
    slot_key: &str,
    pet: &PetRef,
    activity: FaceActivity,
    size: f32,
    presence: Option<crate::look::bot_stage::PresenceDot>,
    light_theme: bool,
) -> Option<El> {
    let faces = &s.pet_faces;
    let key = key_of(pet);
    faces.own_sheet(&key);
    faces.own_slot(slot_key);
    let sheets = faces.sheets.borrow();
    let Some(sheet) = sheets.get(&key) else {
        drop(sheets);
        ask_for(faces, pet, &key, s.data.is_some());
        return None;
    };
    let Sheet::Ready { cells, rows, tweens, .. } = sheet else { return None };
    let state = pet_state_for(activity);
    let still = s.reduced_motion.get();
    let at = now();
    let started = {
        let mut clocks = faces.clocks.borrow_mut();
        let entry = slot_record(&mut clocks, slot_key, || (state, at));
        if entry.0 != state {
            *entry = (state, at);
        }
        entry.1
    };
    let elapsed = (at - started) * 1000.0;
    let cell = pet_cell_on(state, elapsed, *rows, *tweens, still);
    let wake = |seconds: f64| {
        let deadline = at + seconds.max(crate::look::motion::PET_FACE_MIN_FRAME_SPACING_SECONDS);
        if faces.next_change.get().is_none_or(|queued| deadline < queued) {
            faces.next_change.set(Some(deadline));
            if let Some(wake) = faces.waker.borrow().as_ref() {
                wake(); // hand the new deadline from the view to poll
            }
        }
    };
    if let Some(ms) = pet_next_change_on(state, elapsed, *tweens, still) {
        wake(ms / 1000.0);
    }
    let coord = (cell.row, cell.column);
    let image = cells.get(&coord).or_else(|| cells.get(&(0, 0)))?;
    // PetSprite.tsx:155–181,193–204: paint the new cell, then the previous cell fading off it
    // for half a frame (petFadeMs, capped). Both use the same canvas box; no CSS transition.
    let fading = {
        let mut paint = faces.paint.borrow_mut();
        let entry = slot_record(&mut paint, slot_key, PetPaint::default);
        if entry.sheet != key {
            *entry = PetPaint { sheet: key, ..PetPaint::default() };
        }
        let fade = f64::from(pet_fade_ms_on(state, *tweens, still)) / 1000.0;
        if entry.cell != Some(coord) {
            entry.fading = entry.cell.map(|last| (last, at));
            entry.cell = Some(coord);
        }
        if fade <= 0.0 {
            entry.fading = None;
        }
        entry.fading.and_then(|(last, since)| {
            let remaining = fade - (at - since).max(0.0);
            if remaining <= 0.0 {
                entry.fading = None;
                return None;
            }
            let image = cells.get(&last).or_else(|| cells.get(&(0, 0)))?;
            wake(remaining.min(crate::look::motion::PET_FACE_MIN_FRAME_SPACING_SECONDS));
            Some(el().key("pet-fading-cell").size(size, size).absolute(0.0, 0.0)
                // PetSprite.tsx:155–181 samples alpha directly; no second enter or exit fade.
                .transition(rune::Transition::none()).opacity_motion(rune::Spring::NONE)
                .pixels_fit(image.pixels(), rune::SurfaceFit::Fit).opacity((remaining / fade) as f32))
        })
    };
    let marks = crate::look::bots::pet_marks_shape(size, activity == FaceActivity::Waiting, presence, light_theme);
    Some(
        el()
            .key(format!("pet-{slot_key}"))
            .size(size, size)
            .child(el().size(size, size).pixels_fit(image.pixels(), rune::SurfaceFit::Fit))
            .children(fading)
            .child(rune::canvas(marks).size(size, size).absolute(0.0, 0.0))
            .a11y_hidden(),
    )
}

/// The puppet a teammate wearing `pet` is drawn as, and its resting drawing: its sheet read and the one measured,
/// Terminal faces on, and its look not "as drawn" (`wears_puppet`). None while the sheet is not read, or for any
/// other pet: it is drawn as its maker drew it (`pet_face`), which also asks for the sheet.
pub(crate) fn worn_puppet(s: &State, pet: &PetRef, terminal_faces: bool) -> Option<(&'static PetPuppet, rune::Image)> {
    let faces = &s.pet_faces;
    let key = key_of(pet);
    let sheets = faces.sheets.borrow();
    let Some(Sheet::Ready { puppet: Some((puppet, image)), .. }) = sheets.get(&key) else { return None };
    wears_puppet(pet, true, terminal_faces).then(|| {
        faces.own_sheet(&key);
        (*puppet, image.clone())
    })
}

/// Whether `pet`'s sheet has been read and is the one measured for a puppet: its look offers As drawn / Screen.
pub(crate) fn is_measured_puppet(s: &State, pet: &PetRef) -> bool {
    matches!(s.pet_faces.sheets.borrow().get(&key_of(pet)), Some(Sheet::Ready { puppet: Some(_), .. }))
}

fn load_sheet(store: &locust_core::store::Store, pet: &PetRef) -> Option<Cells> {
    let library = crate::pet_picks::library_for(store);
    let (bytes, rows) = library.sheet(pet.source, &pet.id).ok()?;
    let (w, h, rgba) = crate::pet_picks::decode_webp(&bytes)?;
    Some(atlas_cells(&pet.id, w, h, &rgba, rows))
}

fn sheet_bytes(cells: &Cells) -> usize {
    let raw = cells.0.iter().map(|(_, _, _, px)| px.len())
        .chain(cells.3.as_ref().map(|(_, _, _, px)| px.len()))
        .fold(0usize, usize::saturating_add);
    raw.saturating_mul(2)
}

/// Reads the sheets faces asked for, takes the cut ones in, and wakes the window when a drawn pet changes cell.
pub(crate) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let faces = &s.pet_faces;
    faces.sync_profile(s.data.as_ref().map(|store| store.root()));
    let generation = faces.generation.get();
    let mut changed = false;
    let mut finished = false;
    while let Ok((owner, key, cut)) = faces.rx.try_recv() {
        finished = true;
        faces.reads.borrow_mut().remove(&(owner, key.clone()));
        if owner != generation { continue; }
        // If the face went away during its disk read do not enqueue an atlas of Rune mip
        // jobs for it. If it comes back after this receipt it asks again as a new owner.
        if !faces.owners.borrow().sheets.get(&key).is_some_and(|used| used.owned) {
            faces.sheets.borrow_mut().remove(&key);
            faces.other_buddies.borrow_mut().remove(&key);
            continue;
        }
        let bytes = cut.as_ref().map_or(0, sheet_bytes);
        let sheet = match (cut, s.image_cache.as_ref()) {
            (Some((cells, rows, tweens, puppet, other_buddy)), Some(cache)) => {
                let mut other_buddies = faces.other_buddies.borrow_mut();
                if other_buddy {
                    other_buddies.insert(key.clone());
                } else {
                    other_buddies.remove(&key);
                }
                Sheet::Ready {
                    cells: cells.into_iter().map(|(at, w, h, rgba)| (at, cache.rgba(w, h, rgba))).collect(),
                    rows,
                    tweens,
                    puppet: puppet.map(|(p, w, h, rgba)| (p, cache.rgba(w, h, rgba))),
                }
            }
            _ => {
                faces.other_buddies.borrow_mut().remove(&key);
                Sheet::Missing
            }
        };
        faces.owners.borrow_mut().sheets.get_mut(&key).expect("the drawn owner was checked").bytes = Some(bytes);
        faces.sheets.borrow_mut().insert(key, sheet);
        changed = true;
    }
    if let Some(store) = s.data.as_ref() {
        while faces.reads.borrow().len() < SHEET_READS {
            let pet = {
                let mut wanted = faces.wanted.borrow_mut();
                if wanted.is_empty() { break; }
                wanted.remove(0)
            };
            let key = key_of(&pet);
            faces.sheets.borrow_mut().insert(key.clone(), Sheet::Asked);
            faces.reads.borrow_mut().insert((generation, key.clone()));
            let send = faces.tx.clone();
            let waker = faces.waker.borrow().clone();
            let store = store.clone();
            let worker_key = key.clone();
            #[cfg(test)]
            let loader = faces.loader.clone();
            let worker = std::thread::Builder::new().name("pet-sheet".into()).spawn(move || {
                let cut = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    #[cfg(test)]
                    if let Some(loader) = loader { return loader(&store, &pet); }
                    load_sheet(&store, &pet)
                })).ok().flatten();
                let _ = send.send((generation, worker_key, cut));
                if let Some(wake) = waker { wake(); }
            });
            if worker.is_err() {
                faces.reads.borrow_mut().remove(&(generation, key.clone()));
                faces.sheets.borrow_mut().insert(key, Sheet::Missing);
                changed = true;
            }
        }
    } else {
        faces.wanted.borrow_mut().clear();
    }
    // A poll can land the last receipt and go idle without another view.
    if changed || finished { faces.trim(); }
    if let Some(deadline) = s.pet_faces.next_change.get() {
        let remaining = deadline - now();
        if remaining <= 0.0 {
            s.pet_faces.next_change.set(None);
            changed = true;
        } else {
            tx.wake_after(Duration::from_secs_f64(remaining));
        }
    }
    changed
}

#[cfg(test)]
#[path = "pet_faces_tests.rs"]
pub(crate) mod tests;
