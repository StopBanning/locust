//! Measuring text from a view, for views that place things themselves (table columns, diagram
//! nodes). A view has no handle on the runtime's text system, so each thread keeps one of its own
//! built from the fonts the most recent [`TextSystem`] was given: the app's `AppSpec::fonts` in
//! an app, the built-in Inter in a test runtime. Same shaper, same fonts, same numbers.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{FontSource, RichLayoutOptions, Span, TextSystem};

mod ink;
pub use ink::{TextInk, ink};
use crate::tok::TextStyle;

struct Fonts {
    /// Bumped by any change, of fonts or families.
    generation: u64,
    /// The `generation` that last changed the fonts.
    fonts_generation: u64,
    fonts: Vec<&'static [u8]>,
    extra: Vec<FontSource>,
    prose: Option<String>,
    families: (String, String),
    /// Zero for the process-wide state; a [`with_families`] scope's own number otherwise.
    scope: u64,
}

static FONTS: Mutex<Option<Fonts>> = Mutex::new(None);
static SCOPES: AtomicU64 = AtomicU64::new(1);

/// Layouts kept between evictions (each eviction keeps those used since the one before).
const EVICT_EVERY: u32 = 512;

struct Measurer {
    generation: u64,
    fonts_generation: u64,
    text: TextSystem,
    calls: u32,
}

thread_local! {
    static MEASURER: RefCell<Option<Measurer>> = const { RefCell::new(None) };
    /// This thread's [`with_families`] state: a private copy of `FONTS` that notes land in.
    static OVERRIDE: RefCell<Option<Fonts>> = const { RefCell::new(None) };
}

/// Runs `f` on the state this thread measures with: its override when a [`with_families`]
/// guard is alive, else the process-wide one.
fn with_state<R>(f: impl FnOnce(&mut Option<Fonts>) -> R) -> R {
    let scoped = OVERRIDE.with_borrow_mut(Option::take);
    match scoped {
        Some(fonts) => {
            let mut slot = Some(fonts);
            let r = f(&mut slot);
            OVERRIDE.with_borrow_mut(|o| *o = slot);
            r
        }
        None => match FONTS.lock() {
            Ok(mut slot) => f(&mut slot),
            Err(_) => f(&mut None),
        },
    }
}

fn apply_fonts(slot: &mut Option<Fonts>, fonts: &[&'static [u8]], extra: &[FontSource], families: (&str, &str), prose: Option<&str>) {
    let same_fonts = slot.as_ref().is_some_and(|f| super::families::same_bytes(&f.fonts, fonts) && f.extra == extra);
    if same_fonts && slot.as_ref().is_some_and(|f| f.families.0 == families.0 && f.families.1 == families.1 && f.prose.as_deref() == prose) {
        return;
    }
    let generation = slot.as_ref().map_or(1, |f| f.generation + 1);
    let fonts_generation = match slot.as_ref() { Some(f) if same_fonts => f.fonts_generation, _ => generation };
    let scope = slot.as_ref().map_or(0, |f| f.scope);
    let families = (families.0.to_owned(), families.1.to_owned());
    *slot = Some(Fonts { generation, fonts_generation, fonts: fonts.to_vec(), extra: extra.to_vec(), prose: prose.map(str::to_owned), families, scope });
}

/// Called by every [`TextSystem::new`]; the next measurement uses these fonts.
pub(super) fn note_palette(fonts: &[&'static [u8]], extra: &[FontSource], families: (&str, &str), prose: Option<&str>) {
    // `thread-fonts` (Locust's test builds): a thread that makes its own window measures with that window's fonts and
    // families from then on, as if under a `with_families` guard that lasts as long as the thread. A test process runs
    // many windows on many threads at once; without this one test's window switched what another test measured with
    // (7 Dec: the Mac CI job's model chip and picker tests drew 37pt and measured 38pt+). Outside test builds every
    // window shares the main thread, and one switch still moves every thread.
    #[cfg(feature = "thread-fonts")]
    if OVERRIDE.with_borrow(Option::is_none) {
        let mut own = None;
        apply_fonts(&mut own, fonts, extra, families, prose);
        if let Some(f) = own.as_mut() {
            f.scope = SCOPES.fetch_add(1, Ordering::Relaxed);
        }
        OVERRIDE.with_borrow_mut(|o| *o = own);
        // A thread with no window of its own (a helper a test spawns) still measures with the last window's fonts.
        if let Ok(mut slot) = FONTS.lock() {
            apply_fonts(&mut slot, fonts, extra, families, prose);
        }
        return;
    }
    with_state(|slot| apply_fonts(slot, fonts, extra, families, prose));
}

/// An app's font catalogue changed. No old optional face stays owned by the
/// view's measurement cache after leaving its preview or switching selection.
pub(super) fn discard_measurer() {
    MEASURER.with_borrow_mut(|slot| *slot = None);
}

/// Called by [`TextSystem::set_families`]; the next measurement uses these families.
pub(super) fn note_families(sans: &str, mono: &str) {
    with_state(|slot| {
        let Some(f) = slot.as_mut() else { return };
        if f.families.0 != sans || f.families.1 != mono {
            f.generation += 1;
            f.families = (sans.to_owned(), mono.to_owned());
        }
    });
}

/// Changes whenever the fonts or families [`measure`] uses change, as when an app calls
/// `Tx::set_font_families`. A cache of measured sizes mixes it into its key.
///
/// Under a [`with_families`] guard it is a different number from the one outside, so a cache
/// keyed on it never mixes the scoped families with the others.
pub fn font_epoch() -> u64 {
    with_state(|f| f.as_ref().map(epoch_of)).unwrap_or(0)
}

fn epoch_of(f: &Fonts) -> u64 {
    if f.scope == 0 { f.generation } else { 1 << 63 | f.scope << 32 | (f.generation & 0xFFFF_FFFF) }
}

/// Holds a thread-scoped family override; see [`with_families`].
#[must_use = "the override ends when the guard is dropped"]
pub struct FamiliesGuard {
    previous: Option<Fonts>,
    /// The override lives on one thread, so the guard must drop there.
    _not_send: PhantomData<*const ()>,
}

impl Drop for FamiliesGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        OVERRIDE.with_borrow_mut(|o| *o = previous);
    }
}

/// Makes [`measure`], [`advance`], [`ink`] and [`font_epoch`] on this thread use `sans` and
/// `mono` (CSS family lists, as `Tx::set_font_families` takes them) for as long as the returned
/// guard lives, whatever the rest of the process has chosen. It is for tests: ones that switch
/// families run in parallel threads without seeing each other's.
///
/// ```ignore
/// let _families = rune::text::with_families("Inter", "IBM Plex Mono");
/// let (w, _) = rune::text::measure("let x = 1;", &[], style.mono(), None);
/// ```
///
/// - The fonts are the process's current ones; only the families are replaced.
/// - Dropping the guard restores what was in force before it, so guards nest. Drop them in the
///   reverse order they were made.
/// - While it lives, anything on this thread that would change what `measure` uses lands in the
///   override and nowhere else: a headless window's `Tx::set_font_families` (or a
///   `TextSystem::new` or `set_families`) moves this thread's `measure` and `font_epoch`, and
///   no other thread's. The window itself follows the families chosen for windows as it
///   always does. Outside a guard, one switch still moves every thread.
/// - `font_epoch` differs from the unscoped epoch, and from that of every other guard, so
///   caches keyed on it stay apart.
///
/// Prefer a guard over a closure so a test can hold it for its whole body, and it restores on
/// a panic.
pub fn with_families(sans: &str, mono: &str) -> FamiliesGuard {
    // Make sure there is state to copy: a thread that never measured has none yet.
    if with_state(|f| f.is_none()) {
        with_text(|_| {});
    }
    let scope = SCOPES.fetch_add(1, Ordering::Relaxed);
    let seeded = with_state(|f| {
        f.as_ref().map(|f| Fonts {
            generation: f.generation + 1,
            fonts_generation: f.fonts_generation,
            fonts: f.fonts.clone(),
            extra: f.extra.clone(),
            prose: f.prose.clone(),
            families: (sans.to_owned(), mono.to_owned()),
            scope,
        })
    });
    let previous = OVERRIDE.with_borrow_mut(|o| std::mem::replace(o, seeded));
    FamiliesGuard { previous, _not_send: PhantomData }
}

/// The size in points of `text` (with `spans`, as [`crate::rich`] takes them) set in `style`,
/// wrapped at `max_width` points when given, as the runtime will lay it out. Widths round up
/// to whole points; heights are the lines' own, as a text lays out unless it asks for
/// [`El::rounded_lines`](crate::El::rounded_lines). `max_width: Some(0.0)` gives the widest unbreakable run (CSS min-content).
///
/// The first call on a thread loads the fonts (a few milliseconds); later calls cost a hash
/// lookup when the same text was measured recently, or one shaping pass when not.
pub fn measure(text: &str, spans: &[Span], style: TextStyle, max_width: Option<f32>) -> (f32, f32) {
    measure_with(text, spans, style, max_width, RichLayoutOptions::default())
}

/// [`measure`] laid out with [`RichLayoutOptions`], so text that an [`El`](crate::El) draws with
/// [`wrap_anywhere`](crate::El::wrap_anywhere) measures to the lines it will actually take:
/// `measure_with(text, &[], style, Some(w), RichLayoutOptions::new().wrap_anywhere())`.
pub fn measure_with(
    text: &str,
    spans: &[Span],
    style: TextStyle,
    max_width: Option<f32>,
    options: RichLayoutOptions,
) -> (f32, f32) {
    with_text(|t| {
        let l = t.layout_rich_with(text, spans, style, 1.0, max_width, options);
        // Spaces hanging past a wrapped line's end take no room, as the runtime measures them.
        let w = if max_width.is_some() { l.width() } else { l.full_width() };
        (w.ceil(), super::line_metrics::spec_height(&l, style, 1.0, true))
    })
}

/// CSS's min-content and max-content widths of `text` (with `spans`) in `style`, in points and
/// unrounded, as a browser's automatic table layout reads a cell: its widest unbreakable run,
/// and its width on one line, neither counting the spaces that end a line.
pub fn content_widths(text: &str, spans: &[Span], style: TextStyle) -> (f32, f32) {
    with_text(|t| {
        let min = t.layout_rich_with(text, spans, style, 1.0, Some(0.0), RichLayoutOptions::default()).width();
        let max = t.layout_rich_with(text, spans, style, 1.0, None, RichLayoutOptions::default()).width();
        (min, max)
    })
}

/// The actual min/max content widths of an authored text element with
/// inline status plates, through the same shaped inline boxes as painting.
/// Returns None for a non-text element.
pub fn inline_content_widths(el: &crate::El) -> Option<(f32,f32)> {
    let spec=el.text.as_ref()?;
    Some(with_text(|t| {
        let min=t.layout_for_spec(spec,1.0,Some(0.0),parley::Alignment::Start).width();
        let max=t.layout_for_spec(spec,1.0,None,parley::Alignment::Start).width();
        (min,max)
    }))
}

/// The room below the baseline of a line in this style, in points. A view
/// aligning the last baselines of wrapped, same-style runs can reserve this
/// room at the bottom of each run without knowing how many lines it holds.
pub fn line_descent(style: TextStyle) -> f32 {
    with_text(|text| {
        let layout = text.layout_rich("H", &[], style, 1.0, None);
        layout.lines().next().map_or(0.0, |line| (style.line_px() - line.metrics().baseline).max(0.0))
    })
}

/// The advance in points of `text` set on one line in `style`, unrounded: how much wider a row
/// of [`El::advance_in`](crate::El::advance_in) cells gets for it, to within a device pixel.
pub fn advance(text: &str, style: TextStyle) -> f32 {
    with_text(|t| t.layout_rich(text, &[], style, 1.0, None).full_width())
}

/// Runs `f` on this thread's text system, built from the fonts the app was given.
pub(super) fn with_text<R>(f: impl FnOnce(&mut TextSystem) -> R) -> R {
    MEASURER.with_borrow_mut(|m| {
        let current = font_epoch();
        if m.as_ref().is_none_or(|m| m.generation != current) {
            let wanted = with_state(|f| f.as_ref().map(|f| (f.fonts_generation, f.fonts.clone(), f.extra.clone(), f.families.clone(), f.prose.clone())));
            match (m.as_mut(), &wanted) {
                // Only the families changed: the loaded fonts stay.
                (Some(m), Some((fonts_generation, _, _, (sans, mono), prose))) if m.fonts_generation == *fonts_generation => {
                    m.text.set_families(sans, mono);
                    m.text.set_prose(prose.as_deref());
                    m.generation = font_epoch();
                }
                _ => {
                    let text = match &wanted {
                        Some((_, fonts, extra, (sans, mono), prose)) => TextSystem::new_with_palette(fonts, extra, (sans, mono), prose.as_deref()),
                        None => TextSystem::default(),
                    };
                    // Building a text system notes its fonts, so read the generation it settled on.
                    let fonts_generation = with_state(|f| f.as_ref().map(|f| f.fonts_generation)).unwrap_or(0);
                    *m = Some(Measurer { generation: font_epoch(), fonts_generation, text, calls: 0 });
                }
            }
        }
        let m = m.as_mut().expect("set above");
        m.calls += 1;
        if m.calls % EVICT_EVERY == 0 {
            m.text.end_commit();
        }
        f(&mut m.text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_text_and_wraps() {
        let style = TextStyle::new(14.0, 400.0);
        let (w, h) = measure("Hello world", &[], style, None);
        assert!(w > 50.0 && h >= 17.0, "{w} {h}");
        let (min, tall) = measure("Hello world", &[], style, Some(0.0));
        assert!(min < w && tall > h, "min-content breaks at every opportunity: {min} {tall}");
        let mut bold = Span::new(0, 5);
        bold.weight = Some(700.0);
        assert!(measure("Hello world", &[bold], style, None).0 > w);
    }

    #[test]
    fn wrap_anywhere_measures_a_long_token_onto_more_lines() {
        let style = TextStyle::new(14.0, 400.0);
        let link = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let (plain_w, plain_h) = measure(link, &[], style, Some(120.0));
        let (w, h) = measure_with(link, &[], style, Some(120.0), RichLayoutOptions::new().wrap_anywhere());
        assert!(plain_w > 120.0, "without wrap_anywhere the token runs past the width: {plain_w}");
        assert!(w <= 120.0 && h > plain_h * 2.0, "{w} {h} vs {plain_w} {plain_h}");
        assert_eq!(measure(link, &[], style, Some(120.0)), measure_with(link, &[], style, Some(120.0), RichLayoutOptions::new()));
    }
}

/// One visual run from the same line breaker and measured text box a view
/// draws. The receiving SVG renderer may choose a local font fallback, while
/// these positions, baseline and advances remain those of Rune's layout.
#[derive(Clone,Debug)]
pub struct MeasuredTextRun {
    pub text:String,
    pub x:f32,pub baseline:f32,pub advance:f32,
    pub font_size:f32,pub weight:f32,pub italic:bool,pub family:String,
    pub color:Option<crate::Color>,pub rtl:bool,pub mono:bool,
}

/// Return real text runs (not glyph paths), preserving authored text and
/// style. Use the same non-wrapped block alignment and wrapped per-line
/// alignment as runtime/commit/text_layout.rs:49–79.
pub fn measured_text_runs(text:&str,spans:&[Span],style:TextStyle,width:f32,wrap:bool,align:crate::Align)->Option<Vec<MeasuredTextRun>>{
    use super::{Family,Alignment};
    if !width.is_finite()||width<0.0{return None;}
    with_text(|t|{
        let alignment=match (wrap,align){
            (true,crate::Align::Center)=>Alignment::Center,
            (true,crate::Align::End)=>Alignment::End,
            _=>Alignment::Start,
        };
        let layout=t.layout_aligned(text,spans,style,1.0,wrap.then_some(width),alignment);
        let dx=if alignment==Alignment::Start{
            match align{
                crate::Align::Start=>0.0,
                crate::Align::Center=>(width-layout.full_width())*0.5,
                crate::Align::End=>width-layout.full_width(),
            }
        }else{0.0};
        let mut result=Vec::new();
        for line in layout.lines(){
            let mut x=dx+line.metrics().offset;
            let baseline=line.metrics().baseline;
            for run in line.runs(){
                let rtl=run.is_rtl();
                // Keep contiguous, equally styled logical clusters together:
                // real text retains ligatures and RTL direction on the receiver.
                let mut group:Option<(std::ops::Range<usize>,f32,f32,TextStyle,Option<crate::Color>)>=None;
                let push=|group: (std::ops::Range<usize>,f32,f32,TextStyle,Option<crate::Color>),result:&mut Vec<MeasuredTextRun>|->Option<()>{
                    let (range,x,advance,font,color)=group;
                    let words=text.get(range)?.replace(['\n','\r'],"").replace('\t'," ");
                    if words.is_empty(){return Some(());}
                    let family=match font.family{
                        Family::Sans=>t.sans.clone(),
                        Family::Prose=>t.prose.as_ref().unwrap_or(&t.sans).clone(),
                        Family::Mono|Family::SystemMono=>t.mono.clone(),
                        Family::Named(name)=>name.to_owned(),
                    };
                    result.push(MeasuredTextRun{text:words,x,baseline,advance,font_size:run.font_size(),weight:font.weight,italic:font.italic,family,color,rtl,mono:matches!(font.family,Family::Mono|Family::SystemMono)});
                    Some(())
                };
                for cluster in run.visual_clusters(){
                    let range=cluster.text_range();
                    let advance=cluster.advance();
                    let mut font=style;let mut color=None;
                    for span in spans.iter().filter(|s|s.start as usize<=range.start && range.start<(s.end as usize)){
                        if span.mono{font.family=Family::Mono;}
                        if let Some(weight)=span.weight{font.weight=weight;}
                        if span.italic{font.italic=true;}
                        if let Some(c)=span.color{color=Some(c);}
                    }
                    let joins=group.as_ref().is_some_and(|(earlier,_,_,f,c)|*f==font&&*c==color
                        && if rtl{range.end==earlier.start}else{earlier.end==range.start});
                    if joins {
                        if let Some((earlier,_,total,_,_))=group.as_mut(){earlier.start=earlier.start.min(range.start);earlier.end=earlier.end.max(range.end);*total+=advance;}
                    }else{
                        if let Some(old)=group.take(){push(old,&mut result)?;}
                        group=Some((range,x,advance,font,color));
                    }
                    x+=advance;
                }
                if let Some(old)=group.take(){push(old,&mut result)?;}
            }
        }
        Some(result)
    })
}
