//! The families behind the sans and mono slots, and changing them while text is cached.

use std::cell::RefCell;

use super::{TextSystem, measure, names_system_mono};

/// A bundled face, optionally registered under an isolated family name. An
/// alias allows a selectable variable face to coexist with an unchanged UI
/// fallback from the same font family.
#[derive(Clone, Copy, Debug)]
pub struct FontSource {
    pub bytes: &'static [u8],
    pub alias: Option<&'static str>,
}

impl PartialEq for FontSource {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.bytes, other.bytes) && self.alias == other.alias
    }
}
impl Eq for FontSource {}

pub(super) fn same_bytes(a: &[&'static [u8]], b: &[&'static [u8]]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| std::ptr::eq(*a, *b))
}

struct Palette {
    base: Vec<&'static [u8]>,
    extra: Vec<FontSource>,
    prose: String,
}

thread_local! {
    static PALETTE: RefCell<Option<Palette>> = const { RefCell::new(None) };
}

/// The actual faces for this app's current view. Call once at the beginning
/// of its root view (before any measuring or memo building). Fonts not in
/// the list are not parsed. Opening a font picker can temporarily include
/// its previews; leaving it drops those faces and their shaped caches.
/// Other windows on this thread follow the same choice.
pub fn set_font_palette(base: &[&'static [u8]], extra: &[FontSource], sans: &str, mono: &str, prose: &str) {
    let before = CHOSEN.with_borrow(|(n, _)| *n);
    choose_families(sans, mono);
    let changed = PALETTE.with_borrow_mut(|p| {
        if p.as_ref().is_some_and(|p| same_bytes(&p.base, base) && p.extra == extra && p.prose == prose) {
            return false;
        }
        *p = Some(Palette { base: base.to_vec(), extra: extra.to_vec(), prose: prose.to_owned() });
        true
    });
    if changed { CHOSEN.with_borrow_mut(|(n, _)| *n += 1); }
    if CHOSEN.with_borrow(|(n, _)| *n != before) {
        // The view may measure while constructing its elements, before the
        // runtime's text system follows. Switch both caches at this boundary.
        measure::discard_measurer();
        crate::memo::clear_active_font_memos();
    }
    measure::note_palette(base, extra, (sans, mono), Some(prose));
}


thread_local! {
    /// The families last chosen for every window (`Tx::set_font_families`), numbered by change.
    /// Windows and overlays share the main thread; each text system follows on its next frame.
    static CHOSEN: RefCell<(u64, Option<(String, String)>)> = const { RefCell::new((0, None)) };
}

/// Chooses `sans` and `mono` for every window on this thread. Choosing the families already
/// chosen changes nothing.
pub(crate) fn choose_families(sans: &str, mono: &str) {
    CHOSEN.with_borrow_mut(|(n, chosen)| {
        if chosen.as_ref().is_none_or(|(s, m)| s != sans || m != mono) {
            *n += 1;
            *chosen = Some((sans.to_owned(), mono.to_owned()));
        }
    });
}

/// The slot strings for `sans` and `mono`. Web has no system fonts to fall back on, so its
/// slots end in the bundled faces.
pub(super) fn slots(sans: &str, mono: &str) -> (String, String) {
    if cfg!(target_arch = "wasm32") {
        (format!("{sans}, Inter"), format!("{mono}, IBM Plex Mono"))
    } else {
        (sans.to_owned(), mono.to_owned())
    }
}

impl TextSystem {
    /// A window's or overlay's text system: in the families chosen for every window when the
    /// app has chosen, else in `families`. Opening one after a switch then never sends
    /// [`measure`](super::measure) back to the launch families.
    pub(crate) fn for_window(fonts: &[&'static [u8]], families: (&str, &str)) -> Self {
        CHOSEN.with_borrow(|(n, chosen)| {
            let families = chosen.as_ref().map_or(families, |(sans, mono)| (sans.as_str(), mono.as_str()));
            let mut text = PALETTE.with_borrow(|p| match p {
                Some(p) => TextSystem::new_with_palette(&p.base, &p.extra, families, Some(&p.prose)),
                None => TextSystem::new(fonts, families),
            });
            text.chosen = *n;
            text
        })
    }

    /// The sans and mono slots' families (CSS lists), as [`TextSystem::new`] or
    /// [`Self::set_families`] named them.
    pub fn families(&self) -> (&str, &str) {
        (&self.families.0, &self.families.1)
    }

    /// Puts `sans` and `mono` (CSS lists, as `AppSpec::families` takes them) behind the slots.
    /// Styles name slots, not families, so every `Family::Sans` and `Family::Mono` text follows.
    /// Every layout shaped in the old families goes, and [`measure`](super::measure) follows
    /// too. Glyphs stay in the atlas under their own font's key until they age out. A family
    /// that isn't registered or installed falls back as it would at launch. Returns false,
    /// dropping nothing, when the slots already hold these families.
    pub fn set_families(&mut self, sans: &str, mono: &str) -> bool {
        if self.families.0 == sans && self.families.1 == mono {
            return false;
        }
        measure::note_families(sans, mono);
        self.load_installed(sans);
        self.load_installed(mono);
        self.families = (sans.to_owned(), mono.to_owned());
        (self.sans, self.mono) = slots(sans, mono);
        self.slot_system_mono = names_system_mono(sans) || names_system_mono(mono);
        self.drop_shaped();
        true
    }

    /// The reading slot, separately from UI and code.
    pub fn prose_family(&self) -> &str {
        self.prose.as_deref().unwrap_or(&self.sans)
    }
    /// Number and byte count of actual embedded source registrations, not
    /// the binary's unused file-backed font data or the system fallback fonts.
    pub fn embedded_font_sources(&self) -> (usize, usize) {
        (self.base_fonts.len() + self.extra_fonts.len(),
         self.base_fonts.iter().map(|b| b.len()).sum::<usize>() + self.extra_fonts.iter().map(|f| f.bytes.len()).sum::<usize>())
    }

    pub(super) fn set_prose(&mut self, prose: Option<&str>) -> bool {
        if self.prose.as_deref() == prose { return false; }
        self.prose = prose.map(str::to_owned);
        if let Some(prose) = prose { self.load_installed(prose); }
        measure::note_palette(&self.base_fonts, &self.extra_fonts, (&self.families.0, &self.families.1), prose);
        self.drop_shaped();
        true
    }

    fn set_palette(&mut self, palette: &Palette, sans: &str, mono: &str) -> bool {
        if same_bytes(&self.base_fonts, &palette.base) && self.extra_fonts == palette.extra {
            let families = self.set_families(sans, mono);
            return self.set_prose(Some(&palette.prose)) || families;
        }
        // Drop the font collection and every layout that owns its sources.
        // Keep the existing bounded glyph atlas: quad coordinates belong to
        // its live GPU pages, and old masks age normally, not font objects.
        let mut next = TextSystem::new_with_palette(&palette.base, &palette.extra, (sans, mono), Some(&palette.prose));
        next.atlas = std::mem::replace(&mut self.atlas, super::atlas::Atlas::new());
        next.atlas.resident_caches.clear();
        next.set_font_smoothing(self.smoothing);
        next.set_language(self.language);
        next.language_epoch = self.language_epoch;
        next.chosen = self.chosen;
        next.shaped = self.shaped;
        next.rebroken = self.rebroken;
        *self = next;
        true
    }

    /// Drops every layout, run and measurement shaped so far, for new families or a new
    /// language. Glyphs stay in the atlas under their own font's key until they age out.
    pub(super) fn drop_shaped(&mut self) {
        self.layouts.clear();
        self.shapes.clear();
        self.superseded.clear();
        self.elisions.clear();
        self.runs.clear();
        self.primary_traks.clear();
        self.primary_axes.clear();
        self.glyph_cache.clear();
    }

    /// Whether families were chosen since this text system last followed them.
    pub(crate) fn families_behind(&self) -> bool {
        CHOSEN.with_borrow(|(n, _)| *n != self.chosen)
    }

    /// Takes up the families chosen since it last looked; true when that changed its slots.
    pub(crate) fn follow_chosen(&mut self) -> bool {
        CHOSEN.with_borrow(|(n, chosen)| {
            if *n == self.chosen {
                return false;
            }
            self.chosen = *n;
            chosen.as_ref().is_some_and(|(sans, mono)| PALETTE.with_borrow(|p| match p {
                Some(p) => self.set_palette(p, sans, mono),
                None => self.set_families(sans, mono),
            }))
        })
    }
}
