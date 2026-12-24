//! Local ThreadImage thumbnails under individual activity rows and in Markdown replies.
//! Files that are missing, denied, unsupported or undecodable leave their row untouched.

use super::*;
use std::path::{Path, PathBuf};

/// Electron's `.lc-threadimage__picture`: never taller than 320 points, never cropped.
pub(super) const PICTURE_MAX_HEIGHT: f32 = 320.0;
/// The picture viewer's width inside its 340-point pane, until the pane has been laid out and measured.
pub(super) const VIEWER_WIDTH: f32 = 308.0;
/// The picture viewer's pane height, until the pane has been laid out and measured.
pub(super) const VIEWER_HEIGHT: f32 = 420.0;
/// Maximum zoom factor (ZoomableImage.tsx `MAX_SCALE`).
pub(super) const MAX_ZOOM_SCALE: f64 = 8.0;

/// Where the picture sits in the viewer pane and how big (ZoomableImage.tsx `ImageView`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ImageView {
    pub(super) scale: f64,
    pub(super) x: f64,
    pub(super) y: f64,
}

/// The scale a picture opens at: the pane's width, never larger than its own pixels (ZoomableImage.tsx `fitScale`).
pub(super) fn fit_scale(image: (f64, f64), pane: (f64, f64)) -> f64 {
    (pane.0 / image.0).min(1.0)
}

/// The smallest it zooms out to: the whole picture in the pane (ZoomableImage.tsx `wholeScale`).
pub(super) fn whole_scale(image: (f64, f64), pane: (f64, f64)) -> f64 {
    (pane.0 / image.0).min(pane.1 / image.1).min(1.0)
}

/// Keep the picture in the pane: centred where smaller than the pane, edges clamped to the pane where larger
/// (ZoomableImage.tsx `keepInPane`).
pub(super) fn keep_in_pane(view: ImageView, image: (f64, f64), pane: (f64, f64)) -> ImageView {
    let clamp_axis = |at: f64, size: f64, room: f64| -> f64 {
        if size <= room {
            (room - size) / 2.0
        } else {
            at.max(room - size).min(0.0)
        }
    };
    ImageView {
        scale: view.scale,
        x: clamp_axis(view.x, image.0 * view.scale, pane.0),
        y: clamp_axis(view.y, image.1 * view.scale, pane.1),
    }
}

/// Zoom by `factor` keeping the point under the pointer `(px, py)` where it is, between `min_scale` and
/// `MAX_ZOOM_SCALE` (ZoomableImage.tsx `zoomAround`).
pub(super) fn zoom_around(view: ImageView, factor: f64, px: f64, py: f64, min_scale: f64) -> ImageView {
    let scale = (view.scale * factor).max(min_scale).min(MAX_ZOOM_SCALE);
    let ratio = scale / view.scale;
    ImageView {
        scale,
        x: px - (px - view.x) * ratio,
        y: py - (py - view.y) * ratio,
    }
}
type PictureKey = (std::path::PathBuf, String);
type Stamp = crate::workspace_image::PictureStamp;
type StampMap = HashMap<PictureKey, (PathBuf, Option<Stamp>)>;
type Stamps = std::sync::Arc<std::sync::Mutex<StampMap>>;
type InvalidPictures = Vec<(PictureKey, PathBuf, Option<Stamp>)>;
#[cfg(test)]
type ReadStamp = Box<dyn FnMut(&Path) -> std::io::Result<Option<Stamp>> + Send>;

/// Keep pictures from the active thread; the cache never evicts half of a drawn reply.
#[derive(Default)]
pub(super) struct PictureChecks {
    scope: std::cell::RefCell<Option<(String, Option<String>, std::path::PathBuf)>>,
    stamps: Stamps,
    scan: Latest<InvalidPictures>,
    due: f64,
    #[cfg(test)]
    held_read: Option<ReadStamp>,
    epoch: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

fn scope(s: &State, folder: &std::path::Path) {
    let selected = selected_conversation(s);
    let next = (
        selected.map(|(teammate, _)| teammate.id.clone()).unwrap_or_default(),
        s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.clone())
            .or_else(|| selected.and_then(|(_, thread)| thread.conversation_id.clone())),
        folder.to_owned(),
    );
    let mut previous = s.picture_checks.scope.borrow_mut();
    if previous.as_ref() != Some(&next) {
        if previous.is_some() {
            // The old request can finish on its worker, but cannot withdraw
            // a picture from the new thread, even for the same path/stamp.
            s.picture_checks.scan.cancel();
            s.thread_pictures.borrow_mut().clear();
            let mut linked = s.link_pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.picture_checks.epoch.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            linked.clear();
            s.picture_checks.stamps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
        }
        *previous = Some(next);
    }
}

fn image_with_stamp(cache: &rune::ImageCache, stamps: &Stamps, key: &PictureKey, path: PathBuf, stamp: Option<Stamp>) -> rune::Image {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    stamp.hash(&mut hash);
    let image = cache.file_revision(&path, PICTURE_MAX_HEIGHT, 2.0, hash.finish());
    stamps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(key.clone()).or_insert((path, stamp));
    image
}

fn stamped_image(cache: &rune::ImageCache, stamps: &Stamps, key: &PictureKey, path: PathBuf) -> rune::Image {
    let stamp = crate::workspace_image::picture_stamp(&path);
    image_with_stamp(cache, stamps, key, path, stamp)
}

pub(super) fn set_waker(s: &State, waker: Waker) {
    s.picture_checks.scan.set_waker(waker);
}

/// AttachedImage.tsx:7–13, 50–54 reads and takes an answer asynchronously.
/// Native's extra revision check keeps its existing one-second data-poll
/// cadence. Never stat a picture on the window's poll thread, and do not
/// restart a held check or add an idle timer.
pub(super) fn poll_changed(s: &mut State, now: f64) -> bool {
    // Checking pending first means an answer cannot be lost by replacing
    // its slot just as it finishes. An unchanged/unknown answer does not wake.
    if s.picture_checks.scan.is_pending() { return false; }
    let changed = s.picture_checks.scan.take().is_some_and(|invalid| invalidate_changed(s, invalid));
    if now < s.picture_checks.due { return changed; }
    s.picture_checks.due = now + 1.0;
    let previous = s.picture_checks.stamps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    if previous.is_empty() { return changed; }
    #[cfg(test)]
    let mut held = s.picture_checks.held_read.take();
    s.picture_checks.scan.request_opt(previous, move |previous| {
        let invalid: InvalidPictures = previous.into_iter().filter_map(|(key, (path, was))| {
            #[cfg(test)]
            let stamp = if let Some(read) = held.as_mut() { read(&path) } else { crate::workspace_image::checked_picture_stamp(&path) };
            #[cfg(not(test))]
            let stamp = crate::workspace_image::checked_picture_stamp(&path);
            // A transient refusal is not evidence the previously read
            // picture vanished. Only a measured, different stamp is.
            matches!(stamp, Ok(stamp) if stamp != was).then_some((key, path, was))
        }).collect();
        (!invalid.is_empty()).then_some(invalid)
    });
    changed
}

fn invalidate_changed(s: &mut State, invalid: InvalidPictures) -> bool {
    let mut kept = s.link_pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut stamps = s.picture_checks.stamps.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut changed = false;
    for (key, path, was) in invalid {
        if stamps.get(&key) != Some(&(path, was)) { continue; }
        stamps.remove(&key);
        s.thread_pictures.borrow_mut().remove(&key);
        kept.remove(&key);
        changed = true;
    }
    changed
}

/// Fit a picture of `size` pixels inside `max_w` by `max_h` points, keeping its shape, never enlarging it.
pub(super) fn fitted(size: [u32; 2], max_w: f32, max_h: f32) -> (f32, f32) {
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let scale = (max_w / w).min(max_h / h).min(1.0);
    ((w * scale).round().max(1.0), (h * scale).round().max(1.0))
}

/// The picture for `path` in this conversation, when it may be drawn and has decoded.
pub(super) fn thread_picture(s: &State, path: &str) -> Option<rune::Image> {
    let folder = std::path::PathBuf::from(crate::activity_drawers::foot_workspace(s)?);
    picture_from(s, path, &folder, &folder, || {
        crate::workspace_image::workspace_image(path, &folder, std::slice::from_ref(&folder)).ok()
    })
}

/// FileViewer.tsx:350–352: each page PNG belongs to the opened PDF's folder.
/// Keep the active thread's cache scope even when the viewer reads a different known root.
pub(super) fn viewer_pdf_picture(s: &State, path: &str, folder: &Path) -> Option<rune::Image> {
    let active = crate::activity_drawers::foot_workspace(s);
    picture_from(s, path, folder, active.as_deref().map(Path::new).unwrap_or(folder), || {
        crate::workspace_image::workspace_image(path, folder, &[folder.to_path_buf()]).ok()
    })
}

pub(super) fn column_picture(s: &State, column: &super::compare_view::ColumnFiles, path: &str) -> Option<rune::Image> {
    let folder = column.folder()?;
    let scope = column.picture_scope(s)?;
    picture_from(s, path, folder, &scope, || {
        let checked = column.file(s, path)?;
        let image = crate::workspace_image::workspace_image(path, folder, &[folder.to_path_buf()]).ok()?;
        (image == checked).then_some(image)
    })
}

fn picture_from(
    s: &State, path: &str, folder: &Path, cache_folder: &Path, resolve: impl FnOnce() -> Option<PathBuf>,
) -> Option<rune::Image> {
    let cache = s.image_cache.as_ref()?;
    scope(s, cache_folder);
    let key = (folder.to_path_buf(), path.to_owned());
    let mut kept = s.thread_pictures.borrow_mut();
    if !kept.contains_key(&key) {
        let picture = resolve().map(|real| stamped_image(cache, &s.picture_checks.stamps, &key, real));
        kept.insert(key.clone(), picture);
    }
    let image = kept.get(&key)?.clone()?;
    // A snapshot, a video or a test draws one frame: it needs the decode done before paint.
    if HEADLESS.load(std::sync::atomic::Ordering::Relaxed) || cfg!(test) {
        let _ = image.wait();
    }
    (image.is_ready() && image.error().is_none()).then_some(image)
}

fn card(image: &rune::Image, path: &str, caption: Option<&str>, open: bool, focus: Color) -> Option<El> {
    let [source_w, source_h] = image.size()?;
    let (source_w, source_h) = (source_w.max(1) as f32, source_h.max(1) as f32);
    let scale = (PICTURE_MAX_HEIGHT / source_h).min(1.0);
    let (w, h) = (source_w * scale, source_h * scale);
    let image_box = el().key(format!("picture:{path}")).max_w(w).max_h(h).aspect_fit(w / h)
        .child(el().key(format!("picture-image:{path}")).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .pixels(image.pixels()).role("image").label(caption.unwrap_or(path))
            .radius(crate::look::shape::STEP_PICTURES_CARD_PICTURE)
            .clip_rounded(crate::look::shape::STEP_PICTURES_CARD_PICTURE));
    if !open {
        return Some(image_box);
    }
    // ThreadItems.tsx:294 passes the decoded local path to ThreadImage, not the Markdown URL.
    let open_path = locust_core::reply_pictures::local_image_path(path).unwrap_or_else(|| path.to_owned());
    let target = crate::reply_actions::FileTarget { path: open_path.clone(), start: 0, end: 0 };
    // ThreadImage.tsx:11–13 and shell.css:23403: a plain button, not a filled or bordered card.
    // tokens.css:1006–1023 gives buttons a shared keyboard-only focus ring.
    Some(image_box.role("button").label(format!("Open {open_path}")).focusable(true).help(open_path)
        .cursor(rune::Cursor::Pointer)
        .focus_ring(2.0, 2.0, focus)
        .on_press(move |s: &mut State| crate::reply_actions::open_file(s, target.clone())))
}

/// The shared surface around the zoom controls. Liquid floats over the picture (shell.css:25376-25409,
/// 25479-25487 at 3f8b2e0b2), so frost the content already painted behind it, not the desktop.
fn zoom_tools_surface(s: &State, tools: El, l: &crate::look::controls::Look) -> El {
    crate::window_glass::frosted_surface(s, l.dark, tools.fill(l.c("bg-raised")).border(1.0, l.c("border-hairline")))
}

/// The picture in the file viewer, zoomed and panned in its own pane (ZoomableImage.tsx at 3f8b2e0b2). The pane fills
/// the viewer's height, at least 240 (`.lc-zoomimage`, shell.css:21612-21616), and is measured as it lays out; the
/// picture sits where `keep_in_pane` puts it; the tools float over its lower right.
pub(super) fn viewer_picture(s: &State, image: &rune::Image, path: &str, p: &Palette) -> Option<El> {
    let size = image.size()?;
    let natural = (size[0].max(1) as f64, size[1].max(1) as f64);
    let pane = s
        .viewer_pane
        .filter(|(w, h)| *w > 0.0 && *h > 0.0)
        .map(|(w, h)| (f64::from(w), f64::from(h)))
        .unwrap_or((f64::from(VIEWER_WIDTH), f64::from(VIEWER_HEIGHT)));
    let fitted = keep_in_pane(ImageView { scale: fit_scale(natural, pane), x: 0.0, y: 0.0 }, natural, pane);
    let shown = s.viewer_image_view.map(|v| keep_in_pane(v, natural, pane)).unwrap_or(fitted);
    let min_scale = whole_scale(natural, pane);
    // Panning at the opening scale is still "Fit": the label and double-click follow the scale, not the position.
    let at_fit = (shown.scale - fitted.scale).abs() < 1e-6;
    let percent = (shown.scale * 100.0).round() as i64;
    let can_zoom_out = shown.scale > min_scale + 1e-6;
    let can_zoom_in = shown.scale < MAX_ZOOM_SCALE - 1e-6;
    let larger = natural.0 * shown.scale > pane.0 + 0.5 || natural.1 * shown.scale > pane.1 + 0.5;
    // The file's own name, as Electron gives the picture's `alt` (FileViewer.tsx:349).
    let name = path.replace('\\', "/").rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("image").to_owned();

    let current = move |s: &State| s.viewer_image_view.map(|v| keep_in_pane(v, natural, pane)).unwrap_or(fitted);
    let settle = move |s: &mut State, v: ImageView| s.viewer_image_view = Some(keep_in_pane(v, natural, pane));
    let zoom_at = move |s: &mut State, factor: f64, px: f64, py: f64| {
        let cur = current(s);
        settle(s, zoom_around(cur, factor, px, py, min_scale));
    };
    let zoom_to = move |s: &mut State, factor: f64| zoom_at(s, factor, pane.0 / 2.0, pane.1 / 2.0);
    let actual = move |s: &mut State| {
        let cur = current(s);
        settle(s, zoom_around(cur, 1.0 / cur.scale, pane.0 / 2.0, pane.1 / 2.0, min_scale));
    };
    let fit = |s: &mut State| s.viewer_image_view = None;

    let l = crate::look::controls::Look::of(p);
    let liquid = crate::window_glass::liquid(s);
    // Liquid overrides `--lc-bg-control` in shell.css:25399,25417.
    let control_hover = if liquid { Color::WHITE.alpha(if p.dark { 0.065 } else { 0.45 }) } else { l.c("bg-control") };
    // `.lc-viewer__action` (shell.css:21173-21190): 3 of padding, the control radius, bare in muted ink; under the
    // pointer primary on the control fill. At a limit it is disabled (ZoomableImage.tsx:145,147).
    // The glyph buttons inherit the body's 1.55 line box (shell.css:24-37 and tokens.css:570).
    let action_type = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    let action = |key: &str, words: &str, label: &str, tip: &str, disabled: bool| {
        row()
            .key(key.to_owned())
            .padding(3.0)
            .center()
            .radius(l.t.px("radius-control"))
            .hover(control_hover)
            .hover_group()
            .child(text(words.to_owned()).font(action_type).color(l.c("text-muted")).group_color(l.c("text-primary")))
            .role("button")
            .label(label.to_owned())
            .help(tip.to_owned())
            .focusable(!disabled)
            .disabled(disabled)
    };
    // `.lc-zoomimage__percent, .lc-zoomimage__actual` (shell.css:21654-21673): at least 44 wide, 4 by 8 of padding, the
    // control radius, bare, secondary at 13 in figures of one width; under the pointer or keyboard focus, primary on
    // the control fill.
    let figure = |key: &str, words: &str, label: &str, tip: &str| {
        row()
            .key(key.to_owned())
            .min_w(44.0)
            .py(4.0)
            .px(8.0)
            .center()
            .radius(l.t.px("radius-control"))
            .hover(control_hover)
            .hover_group_focus()
            .child(text(words.to_owned()).font(type_::ZOOM_FIGURES).color(l.c("text-secondary")).group_color(l.c("text-primary")))
            .role("button")
            .label(label.to_owned())
            .help(tip.to_owned())
            .cursor(rune::Cursor::Pointer)
            .focusable(true)
    };

    let mut zoom_out = action("viewer-zoom-out", "−", "Zoom out", "Zoom out (-)", !can_zoom_out);
    if can_zoom_out {
        zoom_out = zoom_out.cursor(rune::Cursor::Pointer).on_press(move |s: &mut State| zoom_to(s, 0.8));
    }
    let fit_words = if at_fit { "Fit".to_owned() } else { format!("{percent}%") };
    let fit_btn = figure("viewer-zoom-fit", &fit_words, "Fit to the pane", "Fit to the pane (0, or double-click)").on_press(fit);
    let mut zoom_in = action("viewer-zoom-in", "+", "Zoom in", "Zoom in (+)", !can_zoom_in);
    if can_zoom_in {
        zoom_in = zoom_in.cursor(rune::Cursor::Pointer).on_press(move |s: &mut State| zoom_to(s, 1.25));
    }
    let actual_btn = figure("viewer-zoom-actual", "100%", "Actual size", "Its own pixels (1)").on_press(actual);

    // `.lc-zoomimage__tools` (shell.css:21641-21652): over the pane's lower right, 6 in (`--lc-space-3`), the four 2
    // apart in 2 of padding, the hairline, the control radius, the raised ground and the dropdown's shadow.
    let mut tools = row()
        .key("viewer-zoom-tools")
        .pin(None, None, Some(l.t.px("space-3")), Some(l.t.px("space-3")))
        .raise()
        .role("toolbar")
        .label("Zoom")
        .gap(2.0)
        // `border-box` (shell.css:11-14): the 2 of padding inside the 1-point hairline.
        .padding(1.0 + 2.0)
        .center_y()
        .radius(l.t.px("radius-control"))
        .child(zoom_out)
        .child(fit_btn)
        .child(zoom_in)
        .child(actual_btn);
    tools = zoom_tools_surface(s, tools, &l);
    for shadow in l.t.shadows("shadow-dropdown") {
        tools = tools.box_shadow(shadow);
    }

    // `.lc-zoomimage__picture` (shell.css:21631-21639): at the view's corner, its own pixels times the scale; its 10
    // corner and 1-point hairline are drawn before the scale, so they scale with it.
    let scale = shown.scale as f32;
    let picture_el = el()
        .key(format!("viewer-picture:{path}"))
        .pin(Some(shown.x as f32), Some(shown.y as f32), None, None)
        .size((natural.0 * shown.scale) as f32, (natural.1 * shown.scale) as f32)
        .pixels(image.pixels())
        .radius(l.t.px("radius-card") * scale)
        .border(scale, l.c("border-hairline"))
        .role("image")
        .label(name.clone());

    // `.lc-zoomimage__pane` (shell.css:21617-21629): the whole of `.lc-zoomimage`, clipped at the card radius, a 2-point
    // focus ring 2 out; grabbed to pan once the picture is larger than it.
    let mut pane_el = el()
        .key(format!("viewer-picture-pane:{path}"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(l.t.px("radius-card"))
        .clip_rounded(l.t.px("radius-card"))
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        // Electron moves the picture by setting its transform, with no transition: every change lands at once.
        .instant_changes()
        .role("group")
        .label(format!("{name}, {percent}%"))
        .focusable(true)
        .on_layout(|s: &mut State, r: [f32; 4]| {
            if s.viewer_pane != Some((r[2], r[3])) {
                s.viewer_pane = Some((r[2], r[3]));
            }
        })
        .on_key(move |s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
            match &event.key {
                Key::Text(t) if t == "+" || t == "=" => { zoom_to(s, 1.25); true }
                Key::Text(t) if t == "-" || t == "_" => { zoom_to(s, 0.8); true }
                Key::Text(t) if t == "0" => { fit(s); true }
                Key::Text(t) if t == "1" => { actual(s); true }
                _ => false,
            }
        })
        // A pinch, or Ctrl or Command with the wheel, zooms around the pointer (`Math.exp(-deltaY * 0.01)`; Rune's dy is
        // the browser's -deltaY); a plain wheel pans a picture larger than the pane and otherwise passes by
        // (ZoomableImage.tsx:80-102).
        .on_wheel(move |s: &mut State, e: rune::WheelEvent, _: &mut Tx| {
            if e.mods.ctrl || e.mods.cmd || e.mods.logo {
                zoom_at(s, f64::from(e.dy * 0.01).exp(), f64::from(e.x), f64::from(e.y));
                return true;
            }
            if !larger {
                return false;
            }
            let cur = current(s);
            settle(s, ImageView { scale: cur.scale, x: cur.x + f64::from(e.dx), y: cur.y + f64::from(e.dy) });
            true
        })
        .on_magnify(move |s: &mut State, e: rune::MagnifyEvent, _: &mut Tx| {
            zoom_at(s, f64::from(1.0 + e.delta), f64::from(e.x), f64::from(e.y));
            true
        })
        // Double-click fits a zoomed picture and shows a fitted one at its own pixels (ZoomableImage.tsx:110).
        .on_double_press(move |s: &mut State| if at_fit { actual(s) } else { fit(s) })
        .child(picture_el);
    if larger {
        // Dragging pans (ZoomableImage.tsx:122-133), with the grab hand and, held, the grabbing one.
        pane_el = pane_el
            .cursor(if s.viewer_grab.is_some() { rune::Cursor::Grabbing } else { rune::Cursor::Grab })
            .on_drag(move |s: &mut State, d: &mut rune::Drag, _: &mut Tx| match d.phase {
                rune::Phase::Down => {
                    let cur = current(s);
                    s.viewer_grab = Some((cur.x, cur.y));
                }
                rune::Phase::Move => {
                    if let Some((x, y)) = s.viewer_grab {
                        let cur = current(s);
                        settle(s, ImageView { scale: cur.scale, x: x + f64::from(d.dx), y: y + f64::from(d.dy) });
                    }
                }
                _ => s.viewer_grab = None,
            });
    }

    Some(el().key("viewer-zoom").w_full().grow(1.0).min_h(240.0).child(pane_el).child(tools))
}

/// ThreadImage directly after its file row. These insets include the row icon and its two gaps
/// (shell.css:23423–23425); the image itself then fits the remaining column without cropping.
pub(super) fn activity_picture(s: &State, path: &str, p: &Palette) -> Option<El> {
    activity_file_picture(s, path, false, p)
}

pub(super) fn activity_file_picture(s: &State, path: &str, after_preview: bool, p: &Palette) -> Option<El> {
    // AttachedImage.tsx:9 checks the image type before asking the workspace reader.
    if !locust_core::image_files::is_image_path(path) { return None; }
    let image = thread_picture(s, path)?;
    let l = crate::look::controls::Look::of(p);
    let card = card(&image, path, None, true, l.c("focus-ring"))?;
    Some(activity_picture_frame(path, after_preview, &l, card))
}

pub(super) fn column_activity_picture(s: &State, column: &super::compare_view::ColumnFiles, path: &str, after_preview: bool, p: &Palette) -> Option<El> {
    if !locust_core::image_files::is_image_path(path) { return None; }
    let image = column_picture(s, column, path)?;
    let l = crate::look::controls::Look::of(p);
    let mut card = card(&image, path, None, false, l.c("focus-ring"))?;
    let (name, file) = (format!("Open {path}"), path.to_owned());
    let column = column.clone();
    card = card.role("button").focusable(true).label(name).cursor(rune::Cursor::Pointer)
        .focus_ring(2.0, 2.0, l.c("focus-ring")).on_press(move |s: &mut State| column.open(s, &file));
    Some(activity_picture_frame(path, after_preview, &l, card))
}

fn activity_picture_frame(path: &str, after_preview: bool, l: &crate::look::controls::Look, card: El) -> El {
    let gap = l.t.px("space-5");
    let frame = row().key(format!("activity-picture:{path}")).w_full();
    // If a diff/preview sits between the row and the thumbnail (ActivityCard.tsx:651–660,1016),
    // the adjacent-sibling inset no longer applies. It has ThreadImage's ordinary 8px block margins.
    let frame = if after_preview {
        frame.py(l.t.px("space-4"))
    } else {
        frame.pt(l.t.px("space-1")).pr(gap).pb(l.t.px("space-4")).pl(gap * 2.0 + 14.0)
    };
    frame.child(card)
}

/// The pictures a reply's `![alt](path)` images name inside the conversation's folder, decoded, for Markdown's image
/// hook (which cannot reach the state while it draws).
pub(super) fn reply_pictures(s: &State, body: &str) -> HashMap<String, rune::Image> {
    let mut out = HashMap::new();
    if !body.contains("![") {
        return out;
    }
    for found in locust_core::invariants::regex(r"!\[[^\]]*\]\(\s*<?([^)\s>]+)>?").captures_iter(body) {
        let src = found[1].to_owned();
        // A `file://` picture names a path like any other (1 Dec 2026): `workspace_image` never takes a URL.
        if !out.contains_key(&src)
            && let Some(image) = thread_picture(s, &locust_core::reply_pictures::local_image_path(&src).unwrap_or_else(|| src.clone()))
        {
            out.insert(src, image);
        }
    }
    out
}

/// A local Markdown picture with the caption (even an explicitly empty one) beneath it.
pub(super) fn reply_picture_card(image: &rune::Image, src: &str, alt: &str, open: bool, p: &Palette) -> Option<El> {
    let l = crate::look::controls::Look::of(p);
    let picture = card(image, src, Some(alt), open, l.c("focus-ring"))?;
    Some(col().w_full().gap(l.t.px("space-2")).py(l.t.px("space-4"))
        .child(row().w_full().child(picture))
        .child(text(alt).font(type_::LABEL).color(l.c("text-muted")).key("picture-caption")))
}

/// How tall each picture in a reply's link strip is framed (Electron's `.lc-replypicture__frame`: one height, so a row
/// of renders lines up).
pub(super) const LINK_PICTURE_HEIGHT: f32 = 140.0;
/// The widest each picture in a reply's link strip draws (`.lc-replypicture__img`).
pub(super) const LINK_PICTURE_MAX_WIDTH: f32 = 220.0;

/// What the window may say about a picture a reply links to: drawn, still decoding, or refused and why.
#[derive(Clone)]
pub(super) enum LinkPicture {
    Shown(rune::Image),
    Decoding,
    Refused(&'static str),
}

/// A picture a finished reply links to (1 Dec 2026, `locust_core::reply_pictures`): inside the conversation's folder, or
/// outside it and named by a teammate's own record (`workspace_image::reply_picture`), asked of the disk once.
///
/// The folder check is a few file-system calls and runs here. The named lookup reads every ledger the app keeps -- some
/// hundreds of megabytes on a well-used machine -- so it runs on a thread of its own, and the frame says "decoding"
/// until it answers; the decode it starts there wakes the window when the picture is ready.
pub(super) fn link_picture(s: &State, path: &str) -> LinkPicture {
    let Some(folder) = crate::activity_drawers::foot_workspace(s) else {
        return LinkPicture::Refused("No workspace.");
    };
    let Some(cache) = s.image_cache.clone() else { return LinkPicture::Decoding };
    let folder = std::path::PathBuf::from(folder);
    scope(s, &folder);
    let key = (folder.clone(), path.to_owned());
    let known = s.link_pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key).cloned();
    let answer = match known {
        Some(answer) => answer,
        None => {
            let quick = crate::workspace_image::workspace_image(path, &folder, std::slice::from_ref(&folder));
            let mut kept = s.link_pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if quick != Err("Outside the workspace.") {
                let answer = Some(quick.map(|real| stamped_image(&cache, &s.picture_checks.stamps, &key, real)));
                kept.insert(key, answer.clone());
                answer
            } else {
                kept.insert(key.clone(), None);
                drop(kept);
                // The folders a relative name in a record counts against: every teammate's, and this conversation's.
                let mut folders: Vec<String> = s.teammates.iter().filter_map(|t| t.folder.clone()).filter(|f| !f.is_empty()).collect();
                folders.push(folder.to_string_lossy().into_owned());
                let shared = s.link_pictures.clone();
                let stamps = s.picture_checks.stamps.clone();
                let epoch = s.picture_checks.epoch.clone();
                let requested_epoch = epoch.load(std::sync::atomic::Ordering::Relaxed);
                let asked = path.to_owned();
                let ask = move || {
                    let named = |file: &std::path::Path| locust_core::named_files::named_by_a_teammate(&locust_core::named_files::ledger_dirs(), &file.to_string_lossy(), &folders);
                    let answer = crate::workspace_image::reply_picture(&asked, &folder, named)
                        .map(|real| {
                            // The stamp can wait on the filesystem. Neither the
                            // poll nor paint may wait with us on this cache lock.
                            let stamp = crate::workspace_image::picture_stamp(&real);
                            (real, stamp)
                        });
                    let mut linked = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if epoch.load(std::sync::atomic::Ordering::Relaxed) == requested_epoch {
                        let answer = answer.map(|(real, stamp)| image_with_stamp(&cache, &stamps, &key, real, stamp));
                        linked.insert(key, Some(answer));
                    }
                };
                // A snapshot, a video or a test draws one frame: it asks before paint, then reads its own answer.
                if HEADLESS.load(std::sync::atomic::Ordering::Relaxed) || cfg!(test) {
                    ask();
                    return link_picture(s, path);
                }
                std::thread::spawn(ask);
                None
            }
        }
    };
    let image = match answer {
        Some(Ok(image)) => image,
        Some(Err(why)) => return LinkPicture::Refused(why),
        None => return LinkPicture::Decoding,
    };
    if HEADLESS.load(std::sync::atomic::Ordering::Relaxed) || cfg!(test) {
        let _ = image.wait();
    }
    if image.error().is_some() {
        LinkPicture::Refused("Could not be read.")
    } else if image.is_ready() {
        LinkPicture::Shown(image)
    } else {
        LinkPicture::Decoding
    }
}

/// The host's answer for each picture a finished reply links to, by the link as written (for the strip and the hover).
pub(super) fn link_pictures(s: &State, body: &str) -> Vec<(locust_core::reply_pictures::ReplyPictureLink, LinkPicture)> {
    locust_core::reply_pictures::reply_picture_links(body).into_iter().map(|link| {
        let said = link_picture(s, &link.path);
        (link, said)
    }).collect()
}

/// A picture link's hover: where it points, and why its picture is not under the reply when the host said no.
pub(super) fn picture_link_help(href: &str, said: &LinkPicture) -> Option<String> {
    match said {
        LinkPicture::Refused(why) => Some(format!("{href}\n\nPicture not shown: {why}")),
        _ => None,
    }
}

/// The strip under a finished reply (Electron's `ReplyPictureStrip`): each picture it links to that may be drawn, on one
/// height, with the link's words beneath; pressing one opens it in the viewer beside the conversation. A refused picture
/// is not here: its link says why.
pub(super) fn reply_link_strip(scope: &str, pictures: &[(locust_core::reply_pictures::ReplyPictureLink, LinkPicture)], p: &Palette) -> Option<El> {
    let mut strip = row().key(format!("{scope}/link-pictures")).w_full().flex_wrap().items_start().gap(12.0).pt(6.0).pb(4.0);
    let mut any = false;
    for (link, said) in pictures {
        let LinkPicture::Shown(image) = said else { continue };
        let Some(size) = image.size() else { continue };
        let (w, h) = fitted(size, LINK_PICTURE_MAX_WIDTH, LINK_PICTURE_HEIGHT);
        let target = crate::reply_actions::FileTarget { path: link.path.clone(), start: 0, end: 0 };
        let picture = el().size(w, h).pixels(image.pixels());
        let frame = row()
            .key(format!("{scope}/link-picture:{}", link.path))
            .size(w + 2.0, LINK_PICTURE_HEIGHT + 2.0)
            .center()
            .fill(p.raised)
            .radius(crate::look::shape::STEP_PICTURES_REPLY_LINK_STRIP_FRAME)
            .clip_rounded(crate::look::shape::STEP_PICTURES_REPLY_LINK_STRIP_FRAME)
            .border(1.0, p.hairline)
            .child(picture)
            .role("button")
            .label(format!("Open {}", link.caption))
            .help(format!("Open {}", link.path))
            .cursor(rune::Cursor::Pointer)
            .focusable(true)
            .on_press(move |s: &mut State| crate::reply_actions::open_file(s, target.clone()));
        strip = strip.child(
            col().gap(4.0).max_w(w + 2.0).child(frame).child(text(link.caption.clone()).font(type_::LABEL).color(p.muted).truncate()),
        );
        any = true;
    }
    any.then_some(strip)
}

#[cfg(test)]
#[path = "picture_viewer_tests.rs"]
mod viewer_tests;

#[cfg(test)]
#[path = "step_pictures_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "zoomable_image_port_tests.rs"]
mod zoomable_image_port_tests;

#[cfg(test)]
#[path = "zoomable_image_liquid_tests.rs"]
mod zoomable_image_liquid_tests;

#[cfg(test)]
#[path = "step_pictures_electron_cases.rs"]
mod electron_cases;

#[cfg(test)]
#[path = "files_card_picture_gate_tests.rs"]
mod files_card_picture_gate_tests;
