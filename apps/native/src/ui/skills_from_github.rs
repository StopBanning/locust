//! Settings › Teammates › "Skills from GitHub" (Electron `SkillsFromGitHub.tsx`, 0.710 to 0.849): the popular shelf
//! and the new-this-week row, a Look that lists every skill in a pack with the files that run before anything is
//! kept, Keep as its own decision, and the kept packs with Look for changes and Remove. Every word about a pack and
//! every request is `locust_core::skill_library`; this file draws it and runs the requests off the window's thread.
//!
//! GitHub is asked through `chat_http::PlainHttp`, which hands every redirect back, so the library's rule (only
//! GitHub's own two hosts) decides each hop on the real network as it does against the tests' fake.

use super::*;
use locust_core::chat_http::HttpClient;
use locust_core::skill_library::{
    InstallRequest, KeptSource, POPULAR_SKILLS, POPULAR_SKILLS_AS_OF, Pack, Preview, PreviewSkill, SkillLibrary, TRENDING_SKILLS, TRENDING_SKILLS_AS_OF, files_that_run, preview_picks, runs_text,
    since_text, stars_text,
};
use rune::TextStyle;
use std::sync::Arc;

pub(super) const HEADING: &str = "Skills from GitHub";
pub(super) const LOOKING: &str = "Looking…";
// Electron shared/skill-runtimes.ts uses the plural sentence here, not the singular "or" reading.
const SKILL_RUNTIME_NAMES: &str = "Claude Code, Codex, OpenCode, Copilot, Antigravity and Cursor";

pub(super) struct Shelf {
    pub kept: Vec<KeptSource>,
    pub preview: Option<Preview>,
    pub picked: Vec<String>,
    /// "Looking…" or "keeping" while a request is out.
    pub busy: Option<&'static str>,
    pub said: Option<(String, bool)>,
    /// The kept pack whose Remove was pressed once and now asks to be sure.
    arming: Option<(KeptSource, std::time::Instant)>,
    over_link: Option<String>,
    #[cfg(test)]
    remove_clock: Option<std::time::Instant>,
    /// Pages a tile opened, kept instead of opened in tests.
    #[cfg(test)]
    pub opened: Vec<String>,
    /// The box under the shelf: a repository of the person's own (`owner/repo` or its github.com link).
    pub link: TextEdit,
    #[cfg(test)]
    client: Option<Arc<dyn HttpClient>>,
    #[cfg(test)]
    browser_refuses: bool,
}

fn repo_edit(text: &str) -> TextEdit {
    TextEdit::new(text).max_utf16(500)
}

impl Default for Shelf {
    fn default() -> Self {
        Self {
            kept: Vec::new(), preview: None, picked: Vec::new(), busy: None, said: None, arming: None, over_link: None,
            link: repo_edit(""),
            #[cfg(test)]
            opened: Vec::new(),
            #[cfg(test)]
            remove_clock: None,
            #[cfg(test)]
            client: None,
            #[cfg(test)]
            browser_refuses: false,
        }
    }
}

pub(super) enum Answer {
    Looked(Result<Preview, String>, bool),
    Kept(Result<Vec<KeptSource>, String>, usize, String),
}

/// The client the shelf asks GitHub with, on every platform: one that never follows a redirect itself.
pub(super) fn real_client() -> Arc<dyn HttpClient> {
    Arc::new(locust_core::chat_http::PlainHttp::new())
}

struct Shared(Arc<dyn HttpClient>);
impl HttpClient for Shared {
    fn send(&self, req: locust_core::chat_http::HttpRequest) -> Result<locust_core::chat_http::HttpResponse, String> {
        self.0.send(req)
    }
}

fn library(s: &State) -> Option<SkillLibrary> {
    let data = s.data.as_ref()?;
    #[cfg(test)]
    let client = s.skills_from_github.client.clone()?;
    #[cfg(not(test))]
    let client = real_client();
    Some(SkillLibrary::for_store(data, Box::new(Shared(client))))
}

/// What is kept, read from the profile when Settings opens: no request.
pub(super) fn reload(s: &mut State) {
    s.skills_from_github.arming = None;
    s.skills_from_github.over_link = None;
    if let Some(data) = s.data.as_ref() {
        s.skills_from_github.kept = SkillLibrary::for_store(data, Box::new(Shared(Arc::new(Offline)))).list();
    }
}

struct Offline;
impl HttpClient for Offline {
    fn send(&self, _: locust_core::chat_http::HttpRequest) -> Result<locust_core::chat_http::HttpResponse, String> {
        Err("offline".into())
    }
}

/// Look at a pack: only a look, never a keep. A shelf pack's offered skills are all picked, ready for Keep.
pub(super) fn look(s: &mut State, target: &str, all: bool) {
    if s.skills_from_github.busy.is_some() || target.trim().is_empty() {
        return;
    }
    let Some(lib) = library(s) else {
        s.skills_from_github.said = Some(("Locust could not look at that repository.".into(), false));
        return;
    };
    let shelf = &mut s.skills_from_github;
    shelf.busy = Some(LOOKING);
    shelf.said = None;
    shelf.preview = None;
    let target = target.trim().to_owned();
    s.skills_job.request((), move |()| Answer::Looked(lib.preview(&target), all));
}

fn keep(s: &mut State, seen: &InstallRequest) {
    let Some(preview) = s.skills_from_github.preview.as_ref() else { return };
    let chosen = chosen(&s.skills_from_github);
    let request = preview.keep(&chosen.iter().map(String::as_str).collect::<Vec<_>>());
    if chosen.is_empty() || s.skills_from_github.busy.is_some() || &request != seen {
        return;
    }
    let Some(lib) = library(s) else { return };
    let (count, source) = (chosen.len(), preview.source.clone());
    s.skills_from_github.busy = Some("keeping");
    s.skills_from_github.said = None;
    s.skills_job.request((), move |()| Answer::Kept(lib.install(&request), count, source));
}

// Electron ArmedButton.tsx counts the second press only after it is a distinct decision.
const REMOVE_SETTLE: std::time::Duration = std::time::Duration::from_millis(400);

fn press_remove(s: &mut State, kept: &KeptSource, tx: &Tx) {
    if s.skills_from_github.busy.is_some() || !s.skills_from_github.kept.contains(kept) {
        return;
    }
    let source = kept.source.as_str();
    #[cfg(test)]
    let override_clock = s.skills_from_github.remove_clock;
    #[cfg(not(test))]
    let override_clock = None;
    // Use the arrival time, not how late a frame happened to run its input handlers.
    let now = override_clock.or_else(|| tx.input_time()).unwrap_or_else(std::time::Instant::now);
    match &s.skills_from_github.arming {
        Some((armed, since)) if armed == kept => {
            if now.saturating_duration_since(*since) >= REMOVE_SETTLE {
                remove(s, source);
            }
        }
        _ => s.skills_from_github.arming = Some((kept.clone(), now)),
    }
}

fn disarm_remove(s: &mut State, source: &str) -> bool {
    if s.skills_from_github.arming.as_ref().is_some_and(|(armed, _)| armed.source == source) {
        s.skills_from_github.arming = None;
        true
    } else {
        false
    }
}

fn remove(s: &mut State, source: &str) {
    let Some(data) = s.data.as_ref() else { return };
    let lib = SkillLibrary::for_store(data, Box::new(Shared(Arc::new(Offline))));
    let shelf = &mut s.skills_from_github;
    shelf.arming = None;
    match lib.remove(source) {
        Ok(kept) => {
            shelf.kept = kept;
            if shelf.preview.as_ref().is_some_and(|p| p.source == source) {
                shelf.preview = None;
            }
            shelf.said = Some((format!("Removed the skills kept from {source}. Runs that start now do not get them."), true));
        }
        Err(why) => shelf.said = Some((why, false)),
    }
}

pub(super) fn poll(s: &mut State) -> bool {
    let Some(answer) = s.skills_job.take() else { return false };
    let shelf = &mut s.skills_from_github;
    shelf.busy = None;
    match answer {
        Answer::Looked(Ok(preview), all) => {
            shelf.picked = preview_picks(&preview, all);
            shelf.preview = Some(preview);
        }
        Answer::Looked(Err(why), _) | Answer::Kept(Err(why), _, _) => shelf.said = Some((why, false)),
        Answer::Kept(Ok(kept), count, source) => {
            shelf.kept = kept;
            shelf.preview = None;
            shelf.link = repo_edit("");
            let them = if count == 1 { "it" } else { "them" };
            shelf.said = Some((format!("Kept {} from {source}. {} teammates get {them} from their next run.", plural(count, "skill"), SKILL_RUNTIME_NAMES), true));
        }
    }
    true
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}
fn short(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}
fn size_text(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", (bytes as f64 / 1024.0).round() as u64)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
fn chosen(shelf: &Shelf) -> Vec<String> {
    let Some(preview) = &shelf.preview else { return Vec::new() };
    preview.skills.iter().filter(|k| k.held.is_none() && shelf.picked.contains(&k.name)).map(|k| k.name.clone()).collect()
}

/// A tile's meta line on the popular row: "307,555 stars · MIT".
pub(super) fn popular_meta(pack: &Pack) -> String {
    format!("{} stars · {}", stars_text(pack.stars), pack.license)
}
/// On the new-this-week row: "2,549 stars since Oct 24 · MIT".
pub(super) fn trending_meta(pack: &Pack) -> String {
    format!("{} stars since {} · {}", stars_text(pack.stars), since_text(pack.since.unwrap_or_default()), pack.license)
}
/// A kept pack's row: where it is kept, when, how many skills, and how many of its files run when any do.
pub(super) fn kept_meta(kept: &KeptSource) -> String {
    let runs: usize = kept.skills.iter().map(|k| k.runs.len()).sum();
    let at = if kept.reference == kept.sha { short(&kept.sha).to_owned() } else { format!("{} @ {}", kept.reference, short(&kept.sha)) };
    let day = chrono::DateTime::parse_from_rfc3339(&kept.kept_at).map(|d| d.with_timezone(&chrono::Local).format("%b %-d").to_string()).unwrap_or_default();
    format!("{at} · kept {day} · {}{}", plural(kept.skills.len(), "skill"), if runs > 0 { format!(" · {}", files_that_run(runs)) } else { String::new() })
}

fn open(s: &mut State, url: String) {
    if !url.starts_with("https://github.com/") {
        return;
    }
    #[cfg(test)]
    let opened = {
        s.skills_from_github.opened.push(url.clone());
        !s.skills_from_github.browser_refuses
    };
    #[cfg(not(test))]
    let opened = {
        #[cfg(target_os = "windows")]
        let mut command = {
            let mut command = std::process::Command::new("rundll32.exe");
            command.arg("url.dll,FileProtocolHandler");
            command
        };
        #[cfg(not(target_os = "windows"))]
        let mut command = std::process::Command::new(if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" });
        command.arg(url).spawn().is_ok()
    };
    s.skills_from_github.said = (!opened).then(|| ("Your browser could not be opened.".into(), false));
}

fn card_rule(p: &Palette) -> Color {
    crate::look::controls::Look::of(p).c("border-card")
}
fn amber_text(p: &Palette) -> Color {
    crate::look::tokens(p.dark).color("amber-text")
}

// Where Electron inherits the body's 1.55 line-height, keep the shared face, size and weight.
const fn reading(style: TextStyle) -> TextStyle {
    style.lh(style.size * type_::LEADING)
}

fn button(label: &str, key: String, primary: bool, disabled: bool, p: &Palette) -> El {
    let tokens = crate::look::controls::Look::of(p).t;
    let (h, px, radius, font, ink, fill, edge, hover, opacity) = if primary {
        (32.0, tokens.px("space-6"), tokens.px("radius-button"), reading(type_::REPLY_HEADING_2),
            tokens.color("primary-fg"), tokens.color("primary-bg"), Color::TRANSPARENT,
            tokens.color("primary-bg-hover"), 0.38)
    } else {
        (30.0, tokens.px("space-5"), tokens.px("radius-control"), type_::BODY,
            p.secondary, tokens.color("bg-control"), tokens.color("border-control"), tokens.color("hover-surface"), 0.5)
    };
    let b = text(label.to_owned()).font(font).h(h).px(px).radius(radius).key(key)
        .role("button").color(ink).fill(fill).border(1.0, edge);
    if disabled {
        b.disabled(true).opacity(opacity)
    } else if primary {
        b.hover(hover)
    } else {
        b.hover(hover).hover_border(tokens.color("hover-border"))
    }
}

fn link_words(label: String, key: String, over: Option<&str>, p: &Palette) -> El {
    let hot = over == Some(&key);
    let mark = hot.then(|| rune::Span::new(0, label.len()).underline(p.text));
    text(label).font(type_::LABEL).color(if hot { p.text } else { p.secondary })
        .spans(mark.into_iter().collect::<Vec<_>>()).key(key.clone()).role("button")
        .on_hover_change(move |s: &mut State, inside, _| {
            let over = &mut s.skills_from_github.over_link;
            if inside {
                *over = Some(key.clone());
            } else if over.as_deref() == Some(&key) {
                *over = None;
            }
        })
}

fn rule(p: &Palette) -> El {
    el().w_full().h(1.0).fill(p.text.alpha(0.08))
}

/// One row for both shelves: a pack opens the same Look, and Keep stays a separate decision.
fn tile(pack: &'static Pack, meta: String, busy: bool, over: Option<&str>, p: &Palette) -> El {
    let mut look = col()
        .gap(1.0)
        .grow(1.0)
        .shrink()
        .key(format!("skills-pack-{}", pack.source))
        .role("button")
        .label(format!("{} {} {}", pack.name, pack.description, meta))
        .child(text(pack.name.to_owned()).font(type_::BODY).color(p.text))
        .child(text(pack.description.to_owned()).font(type_::LABEL).color(p.secondary).wrap())
        .child(text(meta).font(type_::LABEL).color(p.muted));
    if busy {
        look = look.disabled(true).layer_opacity(0.6);
    } else {
        look = look.on_press(move |s: &mut State| look_at(s, pack.source));
    }
    row().w_full().py(10.0).center_y().gap(20.0).child(look).child(
        link_words(format!("Repository: {}", pack.source), format!("skills-repo-{}", pack.source), over, p)
            .on_press(move |s: &mut State| open(s, format!("https://github.com/{}", pack.source))),
    )
}

/// A tile: the box takes the pack's name, and the pack is looked at with all its skills picked.
fn look_at(s: &mut State, source: &str) {
    if s.skills_from_github.busy.is_some() {
        return;
    }
    s.skills_from_github.link = repo_edit(source);
    look(s, source, true)
}

/// The box's Look (and Return in it): only a look at what was pasted, nothing picked yet.
fn look_at_link(s: &mut State) {
    let link = s.skills_from_github.link.text.clone();
    look(s, &link, false);
}

/// SkillsFromGitHub.tsx `lc-skilllib__look`: the box, then Look (Looking… while a look is out).
fn look_box(shelf: &Shelf, p: &Palette) -> El {
    let ready = !shelf.link.text.trim().is_empty() && shelf.busy.is_none();
    let mut go = button(if shelf.busy == Some(LOOKING) { LOOKING } else { "Look" }, "skills-look".into(), false, !ready, p);
    if ready {
        go = go.on_press(look_at_link);
    }
    row()
        .w_full()
        .gap(6.0)
        .center_y()
        .key("skills-look-box")
        .child(
            text_input(&shelf.link, type_::COMPOSER_CHIP.mono())
                .key("skills-link")
                .single_line()
                .label("A GitHub repository with skills")
                .placeholder("owner/repo, or its github.com link", p.muted)
                .grow(1.0)
                .h(34.0)
                .px(11.0)
                .radius(crate::look::shape::SKILLS_FROM_GITHUB_LOOK_BOX_SURFACE)
                .border(1.0, card_rule(p))
                .fill(p.raised)
                .color(p.text)
                .on_edit(|s: &mut State| &mut s.skills_from_github.link)
                .on_submit(|s: &mut State, _: &mut Tx| look_at_link(s)),
        )
        .child(go)
}

fn skill_row(skill: &PreviewSkill, sha: &str, picked: bool, p: &Palette) -> El {
    let held = skill.held.is_some();
    let mut check = row().w(13.0).h(13.0).radius(crate::look::shape::SKILLS_FROM_GITHUB_SKILL_ROW_CHECK).border(1.0, p.muted).center();
    if picked && !held {
        check = check.fill(p.text).child(rune::icon(&crate::look::icons::CHECK, 11.0).color(crate::look::controls::Look::of(p).tick_ink()).a11y_hidden());
    }
    let mut name = row().gap(4.0).center_y().child(
        text(skill.name.clone()).font(reading(type_::REPLY_HEADING_2)).color(if held { p.muted } else { p.text }).wrap(),
    );
    if let Some(at) = &skill.kept_at {
        name = name.child(text(if at == sha { "kept".to_owned() } else { format!("kept at {}", short(at)) })
            .font(reading(type_::REPLY_CODE_BADGE))
            .px(6.0).py(1.0).radius(crate::look::shape::SKILLS_FROM_GITHUB_SKILL_ROW_SURFACE).border(1.0, card_rule(p)).color(p.muted));
    }
    let mut c = col().gap(2.0).grow(1.0).shrink().child(name);
    if let Some(d) = &skill.description {
        c = c.child(text(d.clone()).font(type_::BODY).color(p.secondary).max_lines(2));
    }
    let folder = if skill.folder.is_empty() { "(top of the repository)".to_owned() } else { skill.folder.clone() };
    let caption = reading(type_::SIDEBAR_MONO_CAPTION);
    c = c.child(text(format!("{folder} · {} · {}", plural(skill.files.len(), "file"), size_text(skill.bytes))).font(caption).color(p.muted).wrap());
    let running: Vec<&str> = skill.files.iter().filter(|f| f.runs).map(|f| f.path.as_str()).collect();
    if let Some(runs) = runs_text(&running) {
        c = c.child(text(runs).font(caption).color(amber_text(p)).wrap());
    }
    if let Some(why) = &skill.held {
        c = c.child(text(why.clone()).font(type_::BODY).color(p.secondary).wrap());
    }
    let mut r = row().gap(6.0).w_full().py(6.0).key(format!("skills-skill-{}", skill.name))
        .role("checkbox").disabled(held).checked(!held && picked).label(skill.name.clone())
        .child(check.mt(3.0).opacity(if held { 0.5 } else { 1.0 })).child(c);
    if !held {
        let name = skill.name.clone();
        r = r.on_press(move |s: &mut State| {
            let picked = &mut s.skills_from_github.picked;
            if let Some(at) = picked.iter().position(|n| *n == name) {
                picked.remove(at);
            } else {
                picked.push(name.clone());
            }
        });
    }
    r
}

fn pick_all(s: &mut State) {
    let shelf = &mut s.skills_from_github;
    let Some(preview) = &shelf.preview else { return };
    let available = preview_picks(preview, true);
    shelf.picked = if chosen(shelf).len() == available.len() { Vec::new() } else { available };
}

fn ref_link(source: &str, reference: &str, sha: &str) -> String {
    if reference == sha {
        return source.to_owned();
    }
    // encodeURIComponent leaves these bytes alone (SkillsFromGitHub.tsx:152).
    let mut clean = String::new();
    for b in reference.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            clean.push(char::from(b));
        } else {
            use std::fmt::Write as _;
            let _ = write!(clean, "%{b:02X}");
        }
    }
    format!("https://github.com/{source}/tree/{clean}")
}

fn shelves(shelf: &Shelf, p: &Palette) -> El {
    let busy = shelf.busy.is_some();
    let mut tiles = col().mt(2.0).mb(6.0);
    for (i, pack) in POPULAR_SKILLS.iter().enumerate() {
        if i != 0 { tiles = tiles.child(rule(p)); }
        tiles = tiles.child(tile(pack, popular_meta(pack), busy, shelf.over_link.as_deref(), p));
    }
    let mut trending = col().mt(2.0).mb(6.0);
    for (i, pack) in TRENDING_SKILLS.iter().enumerate() {
        if i != 0 { trending = trending.child(rule(p)); }
        trending = trending.child(tile(pack, trending_meta(pack), busy, shelf.over_link.as_deref(), p));
    }
    let shelf_title = |label: &str| text(label.to_owned()).role("heading").level(3)
        .font(reading(type_::FACT_LABEL)).color(p.secondary).mt(6.0);
    let read = |label: String| text(label).font(type_::LABEL).color(p.muted).wrap().mt(-6.0);
    col().gap(6.0).key("skills-shelves")
        .child(shelf_title("Popular skills"))
        .child(read(format!("Look at a pack to see its skills and files that run, then keep them all. Stars as of {POPULAR_SKILLS_AS_OF}.")))
        .child(tiles)
        .child(shelf_title("New this week"))
        .child(read(format!("Packs made in the last two weeks that climbed fastest. Stars as of {TRENDING_SKILLS_AS_OF}.")))
        .child(trending)
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let shelf = &s.skills_from_github;
    let busy = shelf.busy.is_some();
    let popular = shelves(shelf, p);
    // .lc-settings__lede is 58ch. Shipped Figtree 400 has a 641/1000-em zero advance.
    let intro = col().w_full().gap(4.0)
        .child(text(HEADING.to_owned()).role("heading").level(2).font(type_::TITLE).color(p.text))
        .child(text(format!("Keep skills from a public repository. {} teammates get them on every run, in every mode.",
            SKILL_RUNTIME_NAMES)).font(type_::LABEL.lh(17.04))
            .color(p.secondary).max_w(58.0 * 12.0 * 641.0 / 1000.0).wrap().key("skills-lede"));
    let mut body = col()
        .w_full()
        .gap(8.0)
        .padding(10.0)
        .key("skills-from-github")
        .child(intro)
        .child(popular.mt(2.0));
    let mut sources = col().mt(4.0);
    for (i, kept) in shelf.kept.iter().enumerate() {
        let source = &kept.source;
        let again = ref_link(source, &kept.reference, &kept.sha);
        let arming = shelf.arming.as_ref().is_some_and(|(armed, _)| armed == kept);
        let mut refresh = button("Look for changes", format!("skills-again-{source}"), false, busy, p);
        if !busy {
            let named = source.clone();
            refresh = refresh.on_press(move |s: &mut State| {
                if s.skills_from_github.busy.is_none() {
                    s.skills_from_github.link = repo_edit(&named);
                    look(s, &again, false);
                }
            });
        }
        let confirm = format!("Remove {}?", plural(kept.skills.len(), "skill"));
        let blur = source.clone();
        let escape = source.clone();
        let expected = kept.clone();
        let mut remove_button = button(if arming { &confirm } else { "Remove" }, format!("skills-remove-{source}"), false, busy, p)
            .label(if arming { confirm } else { format!("Remove the skills kept from {source}") });
        if !busy {
            remove_button = remove_button.focusable(true)
                .on_physical_input(move |s: &mut State, event, _| {
                    matches!(event, rune::PhysicalInput::FocusLost) && disarm_remove(s, &blur)
                })
                .on_key(move |s: &mut State, event, _| event.key == Key::Escape && disarm_remove(s, &escape))
                .on_press_tx(move |s: &mut State, tx| press_remove(s, &expected, tx));
        }
        if i != 0 { sources = sources.child(rule(p)); }
        sources = sources.child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .py(11.0)
                .key(format!("skills-kept-{}", kept.source))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(2.0)
                        .child(text(kept.source.clone()).font(reading(type_::REPLY_HEADING_2)).color(p.text).wrap())
                        .child(text(kept_meta(kept)).font(reading(type_::SIDEBAR_MONO_CAPTION)).color(p.muted).wrap())
                        .child(text(kept.skills.iter().map(|k| k.name.as_str()).collect::<Vec<_>>().join(", ")).font(type_::BODY).color(p.secondary).wrap()),
                )
                .child(refresh)
                .child(remove_button),
        );
    }
    if !shelf.kept.is_empty() {
        body = body.child(sources);
    }
    body = body.child(look_box(shelf, p));
    if let Some((said, good)) = &shelf.said {
        body = body.child(text(said.clone()).font(type_::BODY).color(if *good { p.secondary } else { amber_text(p) }).wrap().role("status").key("skills-said"));
    }
    if let Some(preview) = &shelf.preview {
        let keepable: Vec<&PreviewSkill> = preview.skills.iter().filter(|k| k.held.is_none()).collect();
        let kept_here: Vec<&PreviewSkill> = preview.skills.iter().filter(|k| k.kept_at.is_some()).collect();
        let behind = kept_here.iter().any(|k| k.kept_at.as_deref() != Some(preview.sha.as_str()));
        let picked = chosen(shelf);
        let runs = keepable.iter().filter(|k| picked.contains(&k.name) && k.files.iter().any(|f| f.runs)).count();
        let at = if preview.reference == preview.sha { short(&preview.sha).to_owned() } else { format!("{} @ {}", preview.reference, short(&preview.sha)) };
        let mut header = row().gap(6.0).center_y().wrap()
            .child(text(preview.source.clone()).font(reading(type_::REPLY_HEADING_2)).color(p.text))
            .child(text(format!("{at} · {}", plural(preview.skills.len(), "skill"))).font(reading(type_::SIDEBAR_MONO_CAPTION)).color(p.muted));
        if keepable.len() > 1 {
            header = header.child(el().grow(1.0)).child(link_words(
                if picked.len() == keepable.len() { "Pick none".into() } else { "Pick all".into() },
                "skills-pick-all".into(), shelf.over_link.as_deref(), p,
            ).on_press(pick_all));
        }
        let mut list = col()
            .w_full()
            .gap(6.0)
            .px(12.0).py(8.0)
            .radius(crate::look::shape::SKILLS_FROM_GITHUB_SECTION_LIST)
            .fill(p.raised)
            .border(1.0, card_rule(p))
            .key("skills-preview")
            .label(format!("Skills in {}", preview.source))
            .child(header);
        if !kept_here.is_empty() {
            let it = if kept_here.len() == 1 { "it" } else { "them" };
            list = list.child(
                text(if behind { format!("Changed since you kept {it}. Keep again to move to {}.", short(&preview.sha)) } else { format!("Up to date: nothing has changed since you kept {it}.") })
                    .font(type_::BODY)
                    .color(p.secondary)
                    .wrap(),
            );
        }
        if preview.partial {
            list = list.child(text("GitHub listed only part of this repository. Link a folder inside it to see the rest.").font(type_::BODY).color(amber_text(p)).wrap());
        }
        let mut skill_rows = col().max_h(420.0).w_full().key("skills-preview-rows").scroll(ScrollSpec { stick_bottom: false });
        for (i, skill) in preview.skills.iter().enumerate() {
            if i != 0 { skill_rows = skill_rows.child(el().w_full().h(1.0).fill(card_rule(p))); }
            skill_rows = skill_rows.child(skill_row(skill, &preview.sha, picked.contains(&skill.name), p));
        }
        list = list.child(skill_rows);
        let mut actions = row().gap(6.0).center_y().justify_end().wrap();
        if runs > 0 {
            let who = if runs == 1 { "One of these carries".to_owned() } else { format!("{runs} of these carry") };
            actions = actions.child(text(format!("{who} files that run. In Auto, a teammate can run them without asking.")).font(type_::BODY).color(amber_text(p)).wrap().shrink());
        }
        actions = actions.child(button("Cancel", "skills-cancel".into(), false, false, p).on_press(|s: &mut State| s.skills_from_github.preview = None));
        let keep_label = if shelf.busy == Some("keeping") {
            "Keeping…".to_owned()
        } else if behind {
            format!("Keep {} at {}", plural(picked.len(), "skill"), short(&preview.sha))
        } else {
            format!("Keep {}", plural(picked.len(), "skill"))
        };
        let mut keep_button = button(&keep_label, "skills-keep".into(), true, busy || picked.is_empty(), p);
        if !busy && !picked.is_empty() {
            let seen = preview.keep(&picked.iter().map(String::as_str).collect::<Vec<_>>());
            keep_button = keep_button.on_press(move |s: &mut State| keep(s, &seen));
        }
        list = list.child(actions.child(keep_button));
        body = body.child(list);
    }
    body
}

#[cfg(test)]
#[path = "skills_from_github_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "skill_remove_tests.rs"]
mod skill_remove_tests;

#[cfg(test)]
#[path = "skills_shelf_port_tests.rs"]
mod skills_shelf_port_tests;
