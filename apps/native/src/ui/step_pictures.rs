//! A step's pictures, and a reply's local Markdown pictures, drawn as rounded cards (Electron's `ThreadImage`, laid
//! out the way Claude's own app shows a turn's screenshots). Which paths a step brings is
//! `locust_core::step_pictures`; whether one may be drawn is `workspace_image` (inside the conversation's folder, 8 MB,
//! never SVG). A picture that may not be drawn, or does not decode, leaves its row exactly as it was.

use super::*;

/// Electron's `.lc-threadimage__picture`: never taller than 320 points, never cropped.
pub(super) const PICTURE_MAX_HEIGHT: f32 = 320.0;
/// Two pictures side by side are each held lower, so a pair reads as one strip.
pub(super) const PAIR_MAX_HEIGHT: f32 = 220.0;
/// The widest a lone picture draws.
pub(super) const PICTURE_MAX_WIDTH: f32 = 560.0;
/// The widest each of a pair draws.
pub(super) const PAIR_MAX_WIDTH: f32 = 300.0;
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
/// How many pictures a step shows; the rest stay as their rows.
pub(super) const STEP_PICTURES_SHOWN: usize = 6;
/// Pictures remembered across frames before the oldest are let go.
const PICTURES_KEPT: usize = 64;

/// Fit a picture of `size` pixels inside `max_w` by `max_h` points, keeping its shape, never enlarging it.
pub(super) fn fitted(size: [u32; 2], max_w: f32, max_h: f32) -> (f32, f32) {
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let scale = (max_w / w).min(max_h / h).min(1.0);
    ((w * scale).round().max(1.0), (h * scale).round().max(1.0))
}

/// The picture for `path` in this conversation, when it may be drawn and has decoded.
pub(super) fn thread_picture(s: &State, path: &str) -> Option<rune::Image> {
    let folder = std::path::PathBuf::from(selected_conversation(s)?.0.folder.as_deref()?);
    let cache = s.image_cache.as_ref()?;
    let key = (folder.clone(), path.to_owned());
    let mut kept = s.thread_pictures.borrow_mut();
    if !kept.contains_key(&key) {
        if kept.len() >= PICTURES_KEPT {
            kept.clear();
        }
        let picture = crate::workspace_image::workspace_image(path, &folder, std::slice::from_ref(&folder))
            .ok()
            .map(|real| cache.file(real, PICTURE_MAX_HEIGHT, 2.0));
        kept.insert(key.clone(), picture);
    }
    let image = kept.get(&key)?.clone()?;
    // A snapshot, a video or a test draws one frame: it needs the decode done before paint.
    if HEADLESS.load(std::sync::atomic::Ordering::Relaxed) || cfg!(test) {
        let _ = image.wait();
    }
    (image.is_ready() && image.error().is_none()).then_some(image)
}

fn card(image: &rune::Image, path: &str, max_w: f32, max_h: f32, p: &Palette) -> Option<El> {
    let (w, h) = fitted(image.size()?, max_w, max_h);
    let target = crate::reply_actions::FileTarget { path: path.to_owned(), start: 0, end: 0 };
    Some(
        el().key(format!("picture:{path}"))
            .size(w, h)
            .pixels(image.pixels())
            .radius(10.0)
            .border(1.0, p.hairline)
            .role("image")
            .label(format!("Picture {path}"))
            .help(path.to_owned())
            // ThreadImage's button: press for the larger view beside the conversation.
            .on_press(move |s: &mut State| crate::reply_actions::open_file(s, target.clone())),
    )
}

/// The shared surface around the zoom controls. Liquid floats over the picture (shell.css:25376-25409,
/// 25479-25487 at 3f8b2e0b2), so frost the content already painted behind it, not the desktop.
fn zoom_tools_surface(tools: El, l: &crate::look::controls::Look, liquid: bool, dark: bool) -> El {
    if liquid {
        let tint = if dark { color("#1e2122").alpha(0.68) } else { color("#fcfbf9").alpha(0.74) };
        let rim = Color::WHITE.alpha(if dark { 0.13 } else { 0.55 });
        tools.fill(tint).border(1.0, rim).backdrop_blur(26.0)
    } else {
        tools.fill(l.c("bg-raised")).border(1.0, l.c("border-hairline"))
    }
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

    let l = crate::look::controls::Look::new(p.dark);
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
    tools = zoom_tools_surface(tools, &l, liquid, p.dark);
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

/// The strip under a step's line: its pictures in pairs, each a rounded card, or nothing when it has none to draw.
pub(super) fn step_picture_strip(s: &State, items: &[ledger::Item], scope: &str, p: &Palette) -> Option<El> {
    let workspace = selected_conversation(s).and_then(|(t, _)| t.folder.as_deref());
    let shown: Vec<(String, rune::Image)> = locust_core::step_pictures::step_picture_paths(items, workspace)
        .into_iter()
        .filter_map(|path| thread_picture(s, &path).map(|image| (path, image)))
        .take(STEP_PICTURES_SHOWN)
        .collect();
    if shown.is_empty() {
        return None;
    }
    let (max_w, max_h) = if shown.len() == 1 { (PICTURE_MAX_WIDTH, PICTURE_MAX_HEIGHT) } else { (PAIR_MAX_WIDTH, PAIR_MAX_HEIGHT) };
    let mut strip = col().key(format!("{scope}/pictures")).w_full().gap(8.0).pt(4.0).pb(4.0);
    for pair in shown.chunks(2) {
        let mut line = row().gap(8.0);
        for (path, image) in pair {
            if let Some(card) = card(image, path, max_w, max_h, p) {
                line = line.child(card);
            }
        }
        strip = strip.child(line);
    }
    Some(strip)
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
        if !out.contains_key(&src)
            && let Some(image) = thread_picture(s, &src)
        {
            out.insert(src, image);
        }
    }
    out
}

/// A reply's picture as a card, with its alt text as the caption below it (`.lc-threadimage__caption`).
pub(super) fn reply_picture_card(image: &rune::Image, src: &str, alt: &str, p: &Palette) -> Option<El> {
    let picture = card(image, src, PICTURE_MAX_WIDTH, PICTURE_MAX_HEIGHT, p)?.label(if alt.is_empty() { format!("Picture {src}") } else { alt.to_owned() });
    let mut out = col().gap(6.0).py(8.0).child(picture);
    if !alt.is_empty() {
        out = out.child(text(alt).font(type_::LABEL).color(p.muted));
    }
    Some(out)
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
