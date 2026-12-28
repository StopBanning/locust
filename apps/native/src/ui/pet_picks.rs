//! The Pets row of the look picker: Electron's `PetPicks.tsx` (`PetPickTiles`, `PetCredit`, 0.564). The 21 pets Locust
//! offers as tiles under the bots, each its small picture; a pick not on this computer downloads from openpets.dev on its
//! click and goes on the teammate. A pet the teammate wears that is not offered (a bundled or Codex one) keeps a tile of
//! its own, shown as chosen. The library and the downloads are `locust_core::pet_gallery`'s, run off the window thread.
//!
//! Pets added here are kept in the Rust app's own data folder (`<native>/pets`), never Electron's: the Rust app reads
//! Electron's data and writes none of it until the switch.

use super::*;
use locust_core::bot_spec::{AvatarSpec, PetRef, PetSource};
use locust_core::look_picker as rules;
use locust_core::pet_gallery::{PetGallery, UreqFetch};
use locust_core::pet_library::{PetLibrary, PublicPet, PET_PICKS};
use std::collections::HashMap;
use std::sync::Arc;

/// Where the pets come from (`OPENPETS_LINK`) and where to report one (`OPENPETS_REPORT_LINK`).
pub(crate) const OPENPETS_LINK: &str = "https://openpets.dev";
pub(crate) const OPENPETS_REPORT_LINK: &str = "mailto:admin@openpets.dev?subject=A%20pet%20on%20openpets.dev"; // public-guard: allow (openpets.dev's own published report address, as Electron's outbound-links.ts)

/// A tile's small picture: asked for, drawn, or not to be had (the tile keeps its placeholder).
pub(crate) enum Picture {
    Asked,
    Drawn(rune::Image),
    None,
}

type Thumbs = Vec<(String, Option<(u32, u32, Vec<u8>)>)>;

#[derive(Default)]
pub(crate) struct PetPicks {
    pub(crate) pictures: HashMap<String, Picture>,
    /// The pets on this computer, once read: which picks need a download.
    pub(crate) installed: Option<Vec<PublicPet>>,
    /// The pick being added (one at a time, as Electron's `adding`).
    pub(crate) adding: Option<String>,
    /// What went wrong, in words.
    pub(crate) notice: Option<String>,
    /// The picks taken out of the picker (0.569, `pets-removed.json`).
    pub(crate) removed: Vec<String>,
    /// The ticked picks while choosing which to remove; None when not choosing (`usePetRemoval`).
    pub(crate) ticked: Option<Vec<String>>,
    pub(crate) removing: bool,
    pub(crate) show_removed: bool,
    /// What the last removal did: the words, and whether some could not be removed (amber).
    pub(crate) report: Option<(String, bool)>,
    link_notice: Option<String>,
    link_job: rune::Latest<Result<(), String>>,
    gallery: Option<Arc<PetGallery>>,
    pub(crate) thumbs_job: rune::Latest<Thumbs>,
    pub(crate) list_job: rune::Latest<(Vec<PublicPet>, Vec<String>)>,
    editor_epoch: u64,
    pub(crate) add_job: rune::Latest<(Option<(u64,u64)>, String, Result<PublicPet, String>)>,
    pub(crate) remove_job: rune::Latest<Removal>,
}

/// What a removal did, pick by pick: removed, removed with its files kept for its wearers, or not removed.
#[derive(Default)]
pub(crate) struct Removal {
    pub(crate) removed: Vec<String>,
    pub(crate) kept: Vec<(String, Vec<String>)>,
    pub(crate) failed: Vec<String>,
}

/// `listed`: "a", "a and b", "a, b and c".
pub(crate) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The words a removal leaves (`confirm` in usePetRemoval), and whether they are amber: some could not be removed.
pub(crate) fn removal_report(done: &Removal) -> (String, bool) {
    let name = |id: &String| pick_name(id).to_owned();
    let mut said: Vec<String> = Vec::new();
    let removed = done.removed.len();
    if removed > 0 {
        said.push(format!("Removed {removed} {} from the picker; Show removed brings any back.", if removed == 1 { "pet" } else { "pets" }));
    }
    for (id, wearers) in &done.kept {
        said.push(format!("{} stays on {} until {} another look.", name(id), listed(wearers), if wearers.len() == 1 { "they get" } else { "each gets" }));
    }
    if !done.failed.is_empty() {
        let failed: Vec<String> = done.failed.iter().map(name).collect();
        said.push(format!("{} could not be removed and {} still in the picker.", listed(&failed), if failed.len() == 1 { "is" } else { "are" }));
    }
    (said.join(" "), !done.failed.is_empty())
}

/// The library and gallery for this data folder: added pets and the gallery cache in the Rust app's own folder, Codex's
/// pets read where they are.
pub(crate) fn library_for(store: &locust_core::store::Store) -> PetLibrary {
    let root = store.root();
    let codex = std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".codex").join("pets"));
    PetLibrary::new(root.join("pets"), root.join("pets-bundled"), codex, None)
}

fn gallery_for(store: &locust_core::store::Store) -> PetGallery {
    let root = store.root();
    let library = library_for(store);
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    PetGallery::new(library, root.join("pets-cache"), Box::new(UreqFetch), Box::new(now))
}

/// A WebP picture as RGBA, for `ImageCache::rgba`. None when it does not decode.
pub(crate) fn decode_webp(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).ok()?;
    let rgba = picture.to_rgba8();
    Some((rgba.width(), rgba.height(), rgba.into_raw()))
}

/// Starts reading the list and the pictures the first time the row is drawn with a data folder. Nothing is downloaded
/// but the small pictures of the picks (Electron reads them as the row comes into view).
pub(crate) fn wake(s: &mut State) {
    if s.pet_picks.gallery.is_some() {
        return;
    }
    let Some(store) = s.data.as_ref() else { return };
    let gallery = Arc::new(gallery_for(store));
    s.pet_picks.gallery = Some(gallery.clone());
    for (id, _, _) in PET_PICKS {
        s.pet_picks.pictures.insert(id.to_owned(), Picture::Asked);
    }
    let list = gallery.clone();
    // The pets added in Electron come too: copied in from its folder, which is only read.
    let electron_pets = store.electron().join("pets");
    s.pet_picks.list_job.request((), move |()| {
        list.library.import_from(&electron_pets);
        (list.library.list(), list.library.removed_picks())
    });
    s.pet_picks.thumbs_job.request((), move |()| {
        PET_PICKS
            .iter()
            .map(|(id, _, _)| (id.to_string(), gallery.thumbnail_bytes(id).ok().and_then(|bytes| decode_webp(&bytes))))
            .collect()
    });
}

/// Each mount of New/Edit owns its own draft, even reopening the same teammate.
pub(crate) fn editor_opened(s: &mut State) {
    s.pet_picks.editor_epoch = s.pet_picks.editor_epoch.wrapping_add(1);
}
fn editor_visit(s: &State) -> Option<(u64,u64)> {
    crate::people_panel::teammate_dialog_open(s)
        .then_some((s.pet_picks.editor_epoch,s.page_visit))
}

/// Takes what landed. True when the row should be drawn again.
pub(crate) fn poll(s: &mut State) -> bool {
    if s.people_panel.form_open {
        wake(s);
    }
    let mut changed = false;
    if let Some(answer) = s.pet_picks.link_job.take() {
        s.pet_picks.link_notice = answer.err();
        changed = true;
    }
    if let Some((list, removed)) = s.pet_picks.list_job.take() {
        s.pet_picks.installed = Some(list);
        s.pet_picks.removed = removed;
        changed = true;
    }
    if let Some(done) = s.pet_picks.remove_job.take() {
        s.pet_picks.removing = false;
        s.pet_picks.ticked = None;
        s.pet_picks.report = Some(removal_report(&done));
        if let Some(gallery) = s.pet_picks.gallery.clone() {
            s.pet_picks.list_job.request((), move |()| (gallery.library.list(), gallery.library.removed_picks()));
        }
        changed = true;
    }
    if let Some(thumbs) = s.pet_picks.thumbs_job.take() {
        for (id, picture) in thumbs {
            let drawn = match (picture, s.image_cache.as_ref()) {
                (Some((w, h, rgba)), Some(cache)) => Picture::Drawn(cache.rgba(w, h, rgba)),
                _ => Picture::None,
            };
            s.pet_picks.pictures.insert(id, drawn);
        }
        changed = true;
    }
    if let Some((visit, id, answer)) = s.pet_picks.add_job.take() {
        s.pet_picks.adding = None;
        // PetPicks.tsx:211–236: onWear/onNotice belong to the dialog that
        // requested the download. Its library addition survives unmount,
        // but a new or reopened form must never acquire the old draft look.
        let same_editor = visit.is_some() && visit == editor_visit(s);
        match answer {
            Ok(pet) => {
                if same_editor { wear(s, &pet.id, pet.source); }
                if let Some(gallery) = s.pet_picks.gallery.clone() {
                    s.pet_picks.list_job.request((), move |()| (gallery.library.list(), gallery.library.removed_picks()));
                }
            }
            Err(message) if same_editor => {
                let name = pick_name(&id);
                s.pet_picks.notice = Some(if message.is_empty() {
                    format!("{name} could not be added. Nothing of it was kept on this computer.")
                } else {
                    message
                });
            }
            Err(_) => {}
        }
        changed = true;
    }
    changed
}

/// PetCredit clears the prior receipt as soon as either link is pressed; a result belongs to the latest press.
fn open_link(s: &mut State, url: &'static str) {
    open_link_with(s, url, launch_credit_link);
}

fn open_link_with(s: &mut State, url: &'static str, launch: fn(&str) -> Result<(), String>) {
    s.pet_picks.link_notice = None;
    s.pet_picks.link_job = s.pet_picks.list_job.sibling();
    s.pet_picks.link_job.request(url, move |url| launch(url));
}

fn launch_credit_link(url: &str) -> Result<(), String> {
    // Electron main/index.ts:6399–6407. This surface may only open its two approved constants.
    if url != OPENPETS_LINK && url != OPENPETS_REPORT_LINK {
        return Err("Locust does not open that address.".into());
    }
    #[cfg(test)]
    return Ok(());
    #[cfg(not(test))]
    {
        #[cfg(target_os = "macos")]
        let mut command = std::process::Command::new("open");
        #[cfg(target_os = "windows")]
        let mut command = std::process::Command::new("rundll32.exe");
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let mut command = std::process::Command::new("xdg-open");
        #[cfg(target_os = "windows")]
        command.arg("url.dll,FileProtocolHandler");
        command.arg(url).status().ok().filter(|status| status.success()).map(|_| ())
            .ok_or_else(|| "Your browser could not be opened.".into())
    }
}

// case: PetPicks.tsx:310–315, shared/outbound-links.ts:42–43, main/index.ts:6400–6402 — the two PetCredit links pass; other addresses are refused.
#[test]
fn pet_credit_launch_accepts_both_approved_links_and_refuses_any_other_address() {
    // launch_credit_link's test path returns before any OS browser command.
    assert_eq!(launch_credit_link(OPENPETS_LINK), Ok(()), "the gallery link is approved");
    assert_eq!(launch_credit_link(OPENPETS_REPORT_LINK), Ok(()), "the report link is approved");
    assert_eq!(
        launch_credit_link("locust-test:unapproved-pet-address"),
        Err("Locust does not open that address.".into()),
        "a nonempty address outside the two PetCredit links is refused",
    );
}

fn pick_name(id: &str) -> &str {
    PET_PICKS.iter().find(|(pick, _, _)| *pick == id).map_or(id, |(_, name, _)| name)
}

/// Puts the pet on the teammate being edited, beside the bot it falls back to (`onWear`).
fn wear(s: &mut State, id: &str, source: PetSource) {
    let current = crate::look_picker::avatar_of(&s.people_panel.entry);
    let next = AvatarSpec { pet: Some(PetRef { source, id: id.to_owned(), screen: None }), ..current };
    s.people_panel.entry["avatar"] = rules::avatar_json(&next);
}

/// A pick, picked: worn at once when it is on this computer, else added first (`wear` in PetPickTiles).
fn pick(s: &mut State, id: &'static str) {
    // A press from the just-replaced picker cannot wear a pet while a download or removal owns it.
    if s.pet_picks.adding.is_some() || s.pet_picks.ticked.is_some() || s.pet_picks.removing {
        return;
    }
    s.pet_picks.report = None;
    let gone = s.pet_picks.removed.iter().any(|r| r == id);
    let here = !gone && s
        .pet_picks
        .installed
        .as_ref()
        .is_some_and(|pets| pets.iter().any(|p| p.source == PetSource::Gallery && p.id == id));
    if here {
        s.pet_picks.notice = None;
        wear(s, id, PetSource::Gallery);
        return;
    }
    let Some(gallery) = s.pet_picks.gallery.clone() else { return };
    s.pet_picks.adding = Some(id.to_owned());
    s.pet_picks.notice = None;
    let visit = editor_visit(s);
    s.pet_picks.add_job.request((), move |()| (visit, id.to_owned(), gallery.add(id)));
}

/// Remove some...: the tiles turn into ticks.
pub(crate) fn start_removing(s: &mut State) {
    if s.pet_picks.ticked.is_some() || s.pet_picks.removing {
        return;
    }
    s.pet_picks.notice = None;
    s.pet_picks.report = None;
    s.pet_picks.show_removed = false;
    s.pet_picks.ticked = Some(Vec::new());
}

fn cancel_removing(s: &mut State) {
    if !s.pet_picks.removing {
        s.pet_picks.ticked = None;
    }
}

pub(crate) fn toggle_tick(s: &mut State, id: &str) {
    if s.pet_picks.removing || s.pet_picks.removed.iter().any(|gone| gone == id) {
        return;
    }
    if let Some(ticked) = s.pet_picks.ticked.as_mut() {
        if let Some(at) = ticked.iter().position(|t| t == id) {
            ticked.remove(at);
        } else {
            ticked.push(id.to_owned());
        }
    }
}

/// The teammates wearing this pick, by name: its files stay so their face does.
pub(crate) fn wearers(s: &State, id: &str) -> Vec<String> {
    s.people_panel.team["teammates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["avatar"]["pet"]["source"] == "gallery" && t["avatar"]["pet"]["id"] == id)
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect()
}

/// Remove N: each ticked pick out of the picker, one at a time, and off this computer unless a teammate wears it.
pub(crate) fn confirm_removing(s: &mut State) {
    let Some(ticked) = s.pet_picks.ticked.clone() else { return };
    if ticked.is_empty() || s.pet_picks.removing {
        return;
    }
    let Some(gallery) = s.pet_picks.gallery.clone() else { return };
    let plan: Vec<(String, Vec<String>)> = ticked.iter().map(|id| (id.clone(), wearers(s, id))).collect();
    s.pet_picks.removing = true;
    s.pet_picks.remove_job.request((), move |()| {
        let mut done = Removal::default();
        for (id, wearing) in plan {
            match gallery.library.remove(&id, !wearing.is_empty()) {
                Ok(()) if wearing.is_empty() => done.removed.push(id),
                Ok(()) => {
                    done.removed.push(id.clone());
                    done.kept.push((id, wearing));
                }
                Err(_) => done.failed.push(id),
            }
        }
        done
    });
}

/// Where a pet comes from (`petOrigin`).
pub(crate) fn pet_origin(source: PetSource) -> &'static str {
    match source {
        PetSource::Bundled => "comes with Locust",
        PetSource::Gallery => "from openpets.dev",
        PetSource::Codex => "from Codex",
    }
}

/// The pets shown after the picks (`otherPets`): Codex's, the worn one when it is on the list and not offered, and a worn
/// one not offered whose list is not read yet, by its id until it is.
pub(crate) fn other_pets(installed: Option<&[PublicPet]>, worn: Option<&PetRef>) -> Vec<PublicPet> {
    let offered = |source: PetSource, id: &str| source == PetSource::Gallery && PET_PICKS.iter().any(|(pick, _, _)| *pick == id);
    let same = |pet: &PublicPet| worn.is_some_and(|w| w.source == pet.source && w.id == pet.id);
    let mut out: Vec<PublicPet> = installed
        .unwrap_or_default()
        .iter()
        .filter(|pet| pet.source == PetSource::Codex || (same(pet) && !offered(pet.source, &pet.id)))
        .cloned()
        .collect();
    if let Some(w) = worn
        && !offered(w.source, &w.id)
        && w.source != PetSource::Codex
        && !installed.unwrap_or_default().iter().any(|pet| same(pet))
    {
        out.push(PublicPet { source: w.source, id: w.id.clone(), display_name: w.id.clone(), description: String::new(), rows: 9 });
    }
    out
}

/// The words a tile says when hovered (`title` in PetPickTiles).
pub(crate) fn tile_help(name: &str, here: bool) -> String {
    if here { name.to_owned() } else { format!("{name}: downloads from openpets.dev when picked") }
}

// shell.css:11092–11131. Step down six times in 1.2s, then step back up; no motion means 55%.
const FETCHING: rune::Cycle = rune::Cycle {
    period: crate::look::motion::FETCHING_PET_CYCLE_SECONDS, phase: 0.0, still: 0.55, fps: crate::look::motion::FETCHING_PET_CYCLE_FPS,
    stops: &[
        (0.0, 1.0), (1.0 / 12.0, 1.0), (1.0 / 12.0, 0.891667),
        (2.0 / 12.0, 0.891667), (2.0 / 12.0, 0.783333),
        (3.0 / 12.0, 0.783333), (3.0 / 12.0, 0.675),
        (4.0 / 12.0, 0.675), (4.0 / 12.0, 0.566667),
        (5.0 / 12.0, 0.566667), (5.0 / 12.0, 0.458333),
        (6.0 / 12.0, 0.458333), (6.0 / 12.0, 0.35),
        (7.0 / 12.0, 0.35), (7.0 / 12.0, 0.458333),
        (8.0 / 12.0, 0.458333), (8.0 / 12.0, 0.566667),
        (9.0 / 12.0, 0.566667), (9.0 / 12.0, 0.675),
        (10.0 / 12.0, 0.675), (10.0 / 12.0, 0.783333),
        (11.0 / 12.0, 0.783333), (11.0 / 12.0, 0.891667), (1.0, 0.891667),
    ],
};

fn picture(s: &State, id: &str, l: &crate::look::controls::Look, busy: bool) -> El {
    let content = match s.pet_picks.pictures.get(id) {
        Some(Picture::Drawn(image)) => el().size(32.0, 34.0).pixels_fit(image.pixels(), rune::SurfaceFit::Fit),
        _ => el().key(format!("team-pet-placeholder-{id}")).size(22.0, 22.0).radius(crate::look::shape::PET_PICKS_PICTURE_TEAM_PET_PLACEHOLDER).fill(l.c("hover-surface")),
    };
    let pic = row().key(format!("team-pet-picture-{id}")).size(32.0, 34.0).center().child(content).a11y_hidden();
    if busy { pic.cycle(FETCHING) } else { pic }
}

fn tile(l: &crate::look::controls::Look, inner: El, key: String, label: &str, chosen: bool) -> El {
    let tile = row()
        .w(44.0)
        .h(44.0)
        .center()
        .radius(l.t.px("radius-control"))
        .border(1.0, if chosen { l.c("lime-border") } else { l.c("border-card") })
        .child(inner)
        .key(key)
        .opacity_motion(rune::Spring::NONE)
        .role("radio")
        .label(label.to_owned())
        .checked(chosen)
        .focusable(true)
        .focus_ring(2.0, 0.0, l.c("focus-ring"));
    if chosen { tile.fill(l.c("lime-tint")) } else { tile.hover(l.c("hover-surface")) }
}

/// Bare actions in the Pets header and in the removed-count line (shell.css:11012–11035).
fn pet_action(l: &crate::look::controls::Look, words: &str, key: &'static str, disabled: bool, destructive: bool) -> El {
    let resting = l.c(if destructive && !disabled { "red-text" } else { "text-secondary" });
    let hover = if destructive { resting } else { l.c("text-primary") };
    // The action has no button surface or icon. Apply the disabled CSS opacity to its only paint.
    let label = text(words).key(format!("{key}-label")).font(type_::BODY)
        .color(if disabled { resting.alpha(0.6) } else { resting }).group_color(hover);
    let action = row().key(key).child(label).role("button").label(words.to_owned())
        .transition(rune::Transition::none())
        .focusable(!disabled).focus_ring(2.0, 0.0, l.c("focus-ring")).disabled(disabled);
    if disabled {
        action
    } else {
        action.hover_group().border_sides([0.0, 0.0, 1.0, 0.0], rune::Color::TRANSPARENT).hover_border(hover)
    }
}

/// "Remove some..." or, while choosing, "Cancel" and "Remove N" (PetPicks.tsx:159–184).
fn removal_controls(s: &State, l: &crate::look::controls::Look) -> El {
    let Some(ticked) = &s.pet_picks.ticked else {
        return pet_action(l, "Remove some…", "team-pets-remove-some", false, false).on_press(start_removing);
    };
    let count = ticked.len();
    let label = if s.pet_picks.removing {
        "Removing…".to_owned()
    } else if count == 0 {
        "Tick the pets to remove".to_owned()
    } else {
        format!("Remove {count}")
    };
    let cancel = pet_action(l, "Cancel", "team-pets-remove-cancel", s.pet_picks.removing, false)
        .on_press(cancel_removing);
    let reviewed = ticked.clone();
    let remove = pet_action(l, &label, "team-pets-remove-confirm", count == 0 || s.pet_picks.removing, true)
        .on_press(move |s: &mut State| {
            // Only a set that was shown under this press may be removed.
            if s.pet_picks.ticked.as_ref() == Some(&reviewed) {
                confirm_removing(s);
            }
        });
    row().gap(6.0).child(cancel).child(remove)
}

/// The two glyph ranges are buttons in the same paragraph (PetPicks.tsx:308–317).
fn credit(l: &crate::look::controls::Look, open: fn(&mut State, &'static str)) -> El {
    const COPY: &str = "Pets from openpets.dev, made by its community; each downloads the first time it is picked. Rights stay with each pet’s maker. Report a pet";
    let gallery = 10..22;
    let report = COPY.len() - "Report a pet".len()..COPY.len();
    let ink = l.c("text-secondary");
    rune::rich(COPY, vec![
        rune::Span::new(gallery.start, gallery.end).color(ink).underline(ink),
        rune::Span::new(report.start, report.end).color(ink).underline(ink),
    ])
    .key("team-pets-credit").font(type_::BODY).color(l.c("text-muted")).wrap()
    .link(rune::Link::new(gallery, OPENPETS_LINK).role("button"))
    .link(rune::Link::new(report, OPENPETS_REPORT_LINK).role("button"))
    .on_link(move |s: &mut State, url, _| match url {
        OPENPETS_LINK => open(s, OPENPETS_LINK),
        OPENPETS_REPORT_LINK => open(s, OPENPETS_REPORT_LINK),
        _ => {}
    })
}

/// The Pets heading, the tiles and the credit line, under the bots.
pub(crate) fn row_of_pets(s: &State, avatar: &AvatarSpec, l: &crate::look::controls::Look) -> El {
    let worn = avatar.pet.as_ref();
    let picks = &s.pet_picks;
    let mut grid = row().key("team-pets").role("radiogroup").label("Pets").w_full().gap(6.0).flex_wrap();
    for (id, name, _) in PET_PICKS {
        let gone = picks.removed.iter().any(|r| r == id);
        // Removed picks are left out, unless the person asked to see them (and is not choosing more to remove).
        if gone && !(picks.show_removed && picks.ticked.is_none()) {
            continue;
        }
        if let Some(ticked) = &picks.ticked {
            let on = ticked.iter().any(|t| t == id);
            let mut t = row()
                .w(44.0)
                .h(44.0)
                .center()
                .radius(l.t.px("radius-control"))
                .border(1.0, if on { l.c("red-text") } else { l.c("border-card") })
                .child(picture(s, id, l, false))
                .key(format!("team-pet-{id}"))
                .opacity_motion(rune::Spring::NONE)
                .role("button")
                .label(format!("Remove {name}"))
                .checked(on)
                .focusable(true)
                .focus_ring(2.0, 0.0, l.c("focus-ring"))
                .help(if on { format!("{name} will be removed") } else { format!("Tick {name} to remove it") });
            if on {
                t = t.child(row().key(format!("team-pet-tick-{id}"))
                    .pin(None, Some(-4.0), Some(-4.0), None).size(16.0, 16.0).radius(crate::look::shape::PET_PICKS_ROW_OF_PETS_TEAM_PET_TICK)
                    .center().fill(l.c("red-text")).a11y_hidden()
                    .child(text("×").font(type_::GROUP_LABEL).color(l.tick_ink())));
            }
            if picks.removing {
                t = t.disabled(true).focusable(false).opacity(0.55);
            } else {
                t = t.on_press(move |s: &mut State| toggle_tick(s, id));
            }
            grid = grid.child(t);
            continue;
        }
        let chosen = worn.is_some_and(|p| p.source == PetSource::Gallery && p.id == id);
        let here = picks.installed.as_ref().is_some_and(|pets| pets.iter().any(|p| p.source == PetSource::Gallery && p.id == id));
        let busy = picks.adding.as_deref() == Some(id);
        let said = if gone { format!("{name}: removed; pick it to bring it back") } else { tile_help(name, here) };
        let mut t = tile(l, picture(s, id, l, busy), format!("team-pet-{id}"), name, chosen).help(said.clone());
        if said != name {
            t = t.description(said);
        }
        if gone {
            t = t.border_dash(3.0, 2.0);
        }
        if picks.adding.is_some() && !busy {
            t = t.disabled(true).focusable(false).opacity(0.55);
        } else {
            t = t.on_press(move |s: &mut State| pick(s, id));
        }
        // Rune applies group styles to descendants, so the faded tile sits inside its hover owner.
        grid = if gone && (picks.adding.is_none() || busy) {
            grid.child(row().hover_group().child(t.group_opacity(0.45, 0.85)))
        } else {
            grid.child(t)
        };
    }
    // Codex's pets, and a worn pet that is not offered, after the picks (`otherPets`); none while choosing to remove.
    if picks.ticked.is_none() {
        for pet in other_pets(picks.installed.as_deref(), worn) {
            let chosen = worn.is_some_and(|w| w.source == pet.source && w.id == pet.id);
            let worn_ref = PetRef { source: pet.source, id: pet.id.clone(), screen: None };
            let slot = format!("look-pet-{}", pet.id);
            let inner = crate::pet_faces::pet_face(s, &slot, &worn_ref, locust_core::bot_rig::FaceActivity::Idle, 34.0, None, !l.k.dark)
                .unwrap_or_else(|| row().w(34.0).h(34.0).radius(crate::look::shape::PET_PICKS_ROW_OF_PETS_CORNER).fill(l.c("bg-raised")));
            let said = format!("{}, {}", pet.display_name, pet_origin(pet.source));
            let (source, id) = (pet.source, pet.id.clone());
            grid = grid.child(
                tile(l, inner, format!("team-pet-{}", pet.id), &pet.display_name, chosen)
                    .help(said.clone())
                    .description(said)
                    .on_press(move |s: &mut State| {
                        if s.pet_picks.ticked.is_none() && !s.pet_picks.removing {
                            s.pet_picks.notice = None;
                            s.pet_picks.report = None;
                            wear(s, &id, source);
                        }
                    }),
            );
        }
    }
    let muted = |words: String| text(words).font(type_::BODY).color(l.c("text-muted")).wrap();
    let head = row()
        .key("team-pets-head")
        .w_full()
        .gap(6.0)
        .center_y()
        .child(crate::people_panel::field_label(l, "Pets").grow(1.0))
        .child(removal_controls(s, l));
    let mut out = col().key("team-pets-section").w_full().gap(8.0).mt(4.0).child(head).child(grid);
    // NewTeammateDialog.tsx:475–482,754: say where a known worn pet comes from.
    if let Some(pet) = worn.and_then(|r| picks.installed.as_ref()?.iter().find(|p| p.source == r.source && p.id == r.id)) {
        out = out.child(muted(format!("{}, {}", pet.display_name, pet_origin(pet.source))).key("team-pets-caption"));
    }
    if let Some(notice) = &picks.notice {
        out = out.child(text(notice.clone()).key("team-pets-notice").font(type_::BODY).color(l.c("amber-text")).wrap());
    }
    if let Some((words, warn)) = &picks.report {
        out = out.child(text(words.clone()).key("team-pets-report-line").font(type_::BODY).color(if *warn { l.c("amber-text") } else { l.c("text-muted") }).wrap());
    }
    if picks.ticked.is_none() && !picks.removed.is_empty() {
        out = out.child(
            row()
                .key("team-pets-removed")
                .center_y()
                .child(muted(format!("{} removed. ", picks.removed.len())))
                .child(
                    pet_action(l, if picks.show_removed { "Hide removed" } else { "Show removed" }, "team-pets-show-removed", false, false)
                        .on_press(|s: &mut State| s.pet_picks.show_removed = !s.pet_picks.show_removed),
                ),
        );
    }
    credit_and_receipt(out, s, l, open_link)
}

fn credit_and_receipt(out: El, s: &State, l: &crate::look::controls::Look, open: fn(&mut State, &'static str)) -> El {
    let out = out.child(credit(l, open));
    if let Some(notice) = &s.pet_picks.link_notice {
        return out.child(text(notice.clone()).key("team-pets-credit-refusal")
            .font(type_::BODY).color(l.c("amber-text")).wrap());
    }
    out
}

#[cfg(test)]
#[path = "pet_picks_tests.rs"]
pub(crate) mod tests;
