//! Locust's look: the design tokens of `renderer/src/tokens.css`, read from that file at build time, mapped onto
//! rune-kit's semantic `Kit`, plus Locust's own controls (`controls`) and a gallery of them (`gallery`).
//!
//! The CSS stays the one source of truth while Electron ships: a colour changed there changes here on the next build,
//! and `tokens_match_the_css` fails if a token this module names is missing. Components read `kit(dark)` (rune-kit's
//! builders) or `tokens(dark)` (a named Locust token); a screen never writes a colour, size or radius of its own.
//!
//! Fonts: Figtree and Geist Mono, as TrueType copies of the faces Electron ships as `.woff2` (which Rune's text stack
//! cannot read); see `assets/fonts/README.md`. A reply is in Figtree too, by choice (Colin, 11 Dec 2026).

pub mod bot_stage;
pub mod bots;
pub(crate) mod code_ink;
pub mod controls;
pub mod faces;
pub mod gallery;
pub mod icons;
pub(crate) mod orb;
pub mod puppets;
pub mod lockup;
pub mod select_keys;
pub mod send_metal;
pub mod stop_beam;
pub mod type_;
#[cfg(test)]
pub mod reading_size;
pub(crate) mod shape;
pub(crate) mod motion;
pub(crate) mod press;
pub(crate) mod tooltip;

use rune::{Color, Shadow, TextStyle};
use rune_kit::{Kit, PaletteSeed, StateColors, Type, css};
use std::collections::HashMap;
use std::sync::OnceLock;

/// The transparent track and inset thumb shared by Settings and the thread.
pub(crate) fn content_scrollbar(dark: bool) -> rune_kit::ScrollBarStyle {
    let look = controls::Look::new(dark);
    // shell.css:18191–18210: the 10px track's clear 3px border leaves a 4px painted thumb.
    rune_kit::ScrollBarStyle::scroll_overlay(look.c("scroll-thumb"), look.c("scroll-thumb-hover"), 10.0, 3.0)
}

/// Electron's token file, compiled in.
pub const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

/// `AppSpec::fonts`: Figtree for the app's own words, Geist Mono for the machine's, Paper Mono when it is picked, and
/// Geist for what Figtree does not draw, in Electron's two weights (tokens.css:157-171; `assets/fonts/README.md`).
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../../assets/fonts/Figtree-Variable.ttf"),
    include_bytes!("../../assets/fonts/Figtree-Italic-Variable.ttf"),
    include_bytes!("../../assets/fonts/GeistMono-Variable.ttf"),
    include_bytes!("../../assets/fonts/PaperMono-Variable.ttf"),
    include_bytes!("../../assets/fonts/Geist-Regular.ttf"),
    include_bytes!("../../assets/fonts/Geist-Medium.ttf"),
];

/// `AppSpec::families`: (sans, mono), as `--lc-font-ui` (tokens.css:453) and `--lc-font-mono` name them. Geist is behind
/// Figtree, as there: a character Figtree lacks (Cyrillic, Vietnamese, `\u{21e7}`) is Geist's before it is the system's.
pub const FAMILIES: (&str, &str) = ("Figtree, Geist", "Geist Mono");

/// The families for the person's chosen code font (`codeFont` in the workspace settings): Geist Mono by default,
/// Paper Mono when picked, with Geist Mono behind it. The same slots are used at launch and on a live switch.
pub fn families_for(code_font: &str) -> (&'static str, &'static str) {
    let mono = match code_font {
        "paper" => "Paper Mono, Geist Mono",
        "jetbrains" => "JetBrains Mono, Geist Mono",
        "atkinson" => "Atkinson Hyperlegible Mono, Geist Mono",
        _ => FAMILIES.1,
    };
    (FAMILIES.0, mono)
}

/// The five registrations always needed by chrome/default code. FONTS
/// remains the old byte catalogue for fixtures; Paper is no longer a
/// default font registration in any production AppSpec.
pub const BASE_FONTS: &[&[u8]] = &[FONTS[0], FONTS[1], FONTS[2], FONTS[4], FONTS[5]];

use rune::text::FontSource;
const PAPER: FontSource = FontSource { bytes: FONTS[3], alias: None };
const GEIST_REPLY_FAMILY: &str = "Locust Reading Geist";
const GEIST_REPLY: [FontSource; 2] = [
    FontSource { bytes: include_bytes!("../../assets/fonts/Geist-Variable.ttf"), alias: Some(GEIST_REPLY_FAMILY) },
    FontSource { bytes: include_bytes!("../../assets/fonts/Geist-Italic-Variable.ttf"), alias: Some(GEIST_REPLY_FAMILY) },
];
const INTER_REPLY: [FontSource; 2] = [
    FontSource { bytes: include_bytes!("../../assets/fonts/Inter-Variable.ttf"), alias: None },
    FontSource { bytes: include_bytes!("../../assets/fonts/Inter-Italic-Variable.ttf"), alias: None },
];
const ATKINSON_REPLY: [FontSource; 2] = [
    FontSource { bytes: include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Variable.ttf"), alias: None },
    FontSource { bytes: include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Italic-Variable.ttf"), alias: None },
];
const JETBRAINS: FontSource = FontSource { bytes: include_bytes!("../../assets/fonts/JetBrainsMono-Variable.ttf"), alias: None };
const ATKINSON_MONO: FontSource = FontSource { bytes: include_bytes!("../../assets/fonts/AtkinsonHyperlegibleMono-Variable.ttf"), alias: None };

pub(crate) fn reply_face(font: &str) -> &'static str {
    match font {
        "geist" => "Locust Reading Geist, Figtree, Geist",
        "inter" => "Inter, Figtree, Geist",
        "atkinson" => "Atkinson Hyperlegible Next, Figtree, Geist",
        "system" => {
            static SYSTEM: OnceLock<String> = OnceLock::new();
            SYSTEM.get_or_init(|| format!("{}, Figtree, Geist", rune::text::system_ui_family()))
        }
        _ => FAMILIES.0,
    }
}
pub(crate) fn preview_reply_face(font: &str) -> rune::Family {
    rune::Family::Named(match font {
        "geist" => GEIST_REPLY_FAMILY,
        "inter" => "Inter",
        "atkinson" => "Atkinson Hyperlegible Next",
        "system" => rune::text::system_ui_family(),
        _ => "Figtree",
    })
}

/// Only these chosen families are parsed, or all nine extra sources while
/// the font previews are actually on screen. The cache holds descriptors
/// to static file-backed bytes, not parsed face objects.
pub(crate) fn extra_faces(reply: &str, code: &str, previews: bool) -> &'static [FontSource] {
    let reply = locust_core::workspace_settings::REPLY_FONTS.iter().position(|&f| f == reply).unwrap_or(0);
    let code = locust_core::workspace_settings::CODE_FONTS.iter().position(|&f| f == code).unwrap_or(0);
    static EXTRAS: [OnceLock<Vec<FontSource>>; 21] = [const { OnceLock::new() }; 21];
    EXTRAS[if previews { 20 } else { reply * 4 + code }].get_or_init(|| {
        let mut files = Vec::new();
        if previews || code == 1 { files.push(PAPER); }
        if previews || reply == 1 { files.extend(GEIST_REPLY); }
        if previews || reply == 2 { files.extend(INTER_REPLY); }
        if previews || reply == 3 { files.extend(ATKINSON_REPLY); }
        if previews || code == 2 { files.push(JETBRAINS); }
        if previews || code == 3 { files.push(ATKINSON_MONO); }
        files
    })
}

thread_local! {
    static DEFAULT_READING: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}
pub(crate) fn default_reply_face() -> bool { DEFAULT_READING.get() }

/// One palette for every reading run in this view; UI remains Figtree.
/// Declaring it at the root is early enough for the view's own table and
/// picture measurements, and the runtime follows before laying out text.
pub(crate) fn configure_fonts(settings: &locust_core::workspace_settings::WorkspaceSettings, previews: bool) {
    let (sans, mono) = families_for(&settings.code_font);
    let prose = reply_face(&settings.reply_font);
    DEFAULT_READING.set(prose == FAMILIES.0);
    rune::text::set_font_palette(BASE_FONTS, extra_faces(&settings.reply_font, &settings.code_font, previews), sans, mono, prose);
}

/// Every `--lc-*` token for one appearance, as the CSS writes it (without `--lc-`).
pub struct Tokens {
    values: HashMap<String, String>,
    /// The values that are a colour, and the ones that are a length, read once: a window asks for hundreds as it is drawn.
    colours: HashMap<String, Color>,
    lengths: HashMap<String, f32>,
}

fn length(value: &str) -> Option<f32> {
    value.strip_suffix("px").and_then(|n| n.trim().parse().ok())
}

fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start + 2..].find("*/").map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    out.push_str(rest);
    out
}

/// The declarations of the block that opens with `selector {` at the start of a line.
fn block(css: &str, selector: &str) -> Vec<(String, String)> {
    let opener = format!("\n{selector} {{");
    let Some(start) = css.find(&opener) else { return Vec::new() };
    let body = &css[start + opener.len()..];
    let body = &body[..body.find("\n}").unwrap_or(body.len())];
    body.split(';')
        .filter_map(|d| {
            let (name, value) = d.trim().split_once(':')?;
            Some((name.trim().strip_prefix("--lc-")?.to_owned(), value.trim().to_owned()))
        })
        .collect()
}

/// The tokens for one appearance: `:root` for dark, with `:root[data-theme='light']` laid over it for light.
pub fn tokens(dark: bool) -> &'static Tokens {
    static DARK: OnceLock<Tokens> = OnceLock::new();
    static LIGHT: OnceLock<Tokens> = OnceLock::new();
    let load = || {
        let css = without_comments(TOKENS_CSS);
        let mut values: HashMap<String, String> = block(&css, ":root").into_iter().collect();
        if !dark {
            values.extend(block(&css, ":root[data-theme='light']"));
        }
        Tokens::new(values)
    };
    if dark { DARK.get_or_init(load) } else { LIGHT.get_or_init(load) }
}

/// Where a token of Liquid glass's own (shell.css:25390-25439) is read, besides the washes `window_glass` paints.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Glass {
    /// Anywhere in the window. "The surfaces inside it (cards, fields, controls, bubbles) are washes of white instead of
    /// solid greys, so they sit on the glass rather than cover it" (shell.css:25384-25385): the sheet says so once, on
    /// `:root`, and no later rule says otherwise, so a dialog and the sidebar read the same ones.
    Page,
    /// In the sidebar, the rail and the card beside it, over what `Page` says: "Over a bright desktop the quiet words
    /// would fade into it: on the panel they are a step stronger" (shell.css:25480-25482).
    Sidebar,
}

/// What dark Liquid glass leaves as it is in Standard, and Electron does not.
#[cfg(test)]
pub(crate) const DARK_KEEPS: [&str; 3] = ["bg-bubble-user", "bg-bubble-peer", "chat-bg"];

/// What Liquid glass says differently at `place`: each token's name and value, as shell.css writes them (dark
/// 25404-25415, light 25424-25433; light keeps dark's clear window and sidebar, which its block does not say again).
///
/// A KNOWN DIFFERENCE: in dark the message bubbles and the message box keep their own grounds (`DARK_KEEPS`), where
/// Electron makes them washes too (25410-25411,25414).
pub(crate) fn glass_overrides(dark: bool, place: Glass) -> &'static [(&'static str, &'static str)] {
    match (place, dark) {
        (Glass::Page, true) => &[
            ("bg-window", "transparent"),
            ("bg-chrome", "rgba(255, 255, 255, 0.025)"),
            ("bg-sidebar", "transparent"),
            ("bg-raised", "rgba(255, 255, 255, 0.045)"),
            ("bg-raised-2", "rgba(255, 255, 255, 0.06)"),
            ("bg-selected", "rgba(255, 255, 255, 0.09)"),
            ("bg-field", "rgba(255, 255, 255, 0.05)"),
            ("bg-control", "rgba(255, 255, 255, 0.065)"),
            ("border-card", "rgba(255, 255, 255, 0.09)"),
        ],
        (Glass::Page, false) => &[
            ("bg-window", "transparent"),
            ("bg-chrome", "rgba(255, 255, 255, 0.22)"),
            ("bg-sidebar", "transparent"),
            ("bg-raised", "rgba(255, 255, 255, 0.5)"),
            ("bg-raised-2", "rgba(255, 255, 255, 0.6)"),
            ("bg-selected", "rgba(28, 30, 29, 0.07)"),
            ("bg-bubble-user", "rgba(255, 255, 255, 0.62)"),
            ("bg-bubble-peer", "rgba(255, 255, 255, 0.45)"),
            ("bg-field", "rgba(255, 255, 255, 0.55)"),
            ("bg-control", "rgba(255, 255, 255, 0.45)"),
            ("chat-bg", "rgba(255, 255, 255, 0.55)"),
            ("border-card", "rgba(28, 30, 29, 0.08)"),
        ],
        (Glass::Sidebar, _) => &[("text-muted", "var(--lc-text-secondary)"), ("text-faint", "var(--lc-text-control-fg)")],
    }
}

/// `dark`'s tokens with what Liquid glass says at each of `places` laid over them, in order.
fn laid_over(dark: bool, places: &[Glass]) -> Tokens {
    let mut values = tokens(dark).values.clone();
    for place in places {
        values.extend(glass_overrides(dark, *place).iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())));
    }
    Tokens::new(values)
}

/// The tokens of one appearance with Liquid glass's own laid over them, for what is drawn at `place`.
pub(crate) fn glass_tokens(dark: bool, place: Glass) -> &'static Tokens {
    static PLACES: [[OnceLock<Tokens>; 2]; 2] = [const { [const { OnceLock::new() }; 2] }; 2];
    PLACES[(place == Glass::Sidebar) as usize][dark as usize].get_or_init(|| match place {
        Glass::Page => laid_over(dark, &[Glass::Page]),
        Glass::Sidebar => laid_over(dark, &[Glass::Page, Glass::Sidebar]),
    })
}

impl Tokens {
    fn new(values: HashMap<String, String>) -> Self {
        let mut tokens = Tokens { values, colours: HashMap::new(), lengths: HashMap::new() };
        for name in tokens.values.keys().cloned().collect::<Vec<_>>() {
            // A value naming a token the CSS does not have is left for whoever asks for it: that is where it panics.
            let Some(value) = tokens.resolved(&name) else { continue };
            if let Some(length) = length(&value) {
                tokens.lengths.insert(name, length);
            } else if let Some(colour) = parse_color(&value) {
                tokens.colours.insert(name, colour);
            }
        }
        tokens
    }

    fn resolved(&self, name: &str) -> Option<String> {
        let mut value = self.values.get(name)?.clone();
        for _ in 0..8 {
            let Some(start) = value.find("var(--lc-") else { break };
            let end = start + value[start..].find(')')?;
            let replacement = self.resolved(&value[start + "var(--lc-".len()..end])?;
            value.replace_range(start..=end, &replacement);
        }
        Some(value)
    }

    /// The token's value with any `var(--lc-…)` resolved. Panics on a name the CSS does not define: a typo here is a
    /// bug, and `tokens_match_the_css` runs every name this module uses.
    #[track_caller]
    pub fn raw(&self, name: &str) -> String {
        let mut value = self.values.get(name).unwrap_or_else(|| panic!("tokens.css has no --lc-{name}")).clone();
        for _ in 0..8 {
            let Some(start) = value.find("var(--lc-") else { break };
            let end = start + value[start..].find(')').expect("closed var()");
            let inner = &value[start + "var(--lc-".len()..end];
            let replacement = self.raw(inner);
            value.replace_range(start..=end, &replacement);
        }
        value
    }

    #[track_caller]
    pub fn color(&self, name: &str) -> Color {
        self.colours.get(name).copied().or_else(|| parse_color(&self.raw(name))).unwrap_or_else(|| panic!("--lc-{name} is not a colour"))
    }

    /// A length in points (`17px`, `0.14em` at `em` points).
    #[track_caller]
    pub fn px(&self, name: &str) -> f32 {
        self.lengths.get(name).copied().or_else(|| length(&self.raw(name))).unwrap_or_else(|| panic!("--lc-{name} is not px"))
    }

    /// A CSS box-shadow list as Rune shadows.
    #[track_caller]
    pub fn shadows(&self, name: &str) -> Vec<Shadow> {
        css::box_shadows(&hex_colours(&self.raw(name)), |c| c)
    }
}

/// `rgb()` and `rgba()` written as `#rrggbbaa`, which rune-kit's box-shadow parser reads (it takes hex only).
pub fn hex_colours(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("rgb") {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find(')') else { break };
        let call = &rest[start..=start + end];
        match rgba_hex(call) {
            Some(hex) => out.push_str(&hex),
            None => out.push_str(call),
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    out
}

fn rgba_hex(v: &str) -> Option<String> {
    let inner = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<f32> = inner.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    let (r, g, b, a) = match parts[..] {
        [r, g, b] => (r, g, b, 1.0),
        [r, g, b, a] => (r, g, b, a),
        _ => return None,
    };
    let byte = |x: f32| x.round().clamp(0.0, 255.0) as u8;
    Some(format!("#{:02x}{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b), byte(a * 255.0)))
}

/// `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` and `transparent`, as a browser reads them.
pub fn parse_color(v: &str) -> Option<Color> {
    let v = v.trim();
    if v == "transparent" {
        return Some(Color::TRANSPARENT);
    }
    if v.starts_with('#') {
        return rune::color::hex(v);
    }
    rune::color::hex(&rgba_hex(v)?)
}

/// Locust's own type roles beside the kit's: the wordmark-style title, the mono label, the reply's prose.
pub struct LocustType {
    /// Screen and section titles, set as the wordmark: bold capitals spaced wide (`--lc-title-*`).
    pub title: TextStyle,
    /// Small capital labels in mono, tracked (`--lc-text-mono-label`, `--lc-tracking-label`).
    pub label: TextStyle,
    /// Paths, ids, commands (`--lc-text-mono-caption`).
    pub mono: TextStyle,
    /// A teammate's reply (`--lc-text-prose`, `--lc-leading-prose`).
    pub prose: TextStyle,
    /// Controls and body (`--lc-text-description`).
    pub body: TextStyle,
    /// A field's text and card heads (`--lc-text-control`).
    pub control: TextStyle,
}

pub fn locust_type() -> LocustType {
    let t = tokens(true);
    let em = |name: &str, size: f32| t.raw(name).strip_suffix("em").and_then(|n| n.parse::<f32>().ok()).unwrap_or(0.0) * size;
    let title = t.px("title-size");
    let label = t.px("text-mono-label");
    let prose = t.px("text-prose");
    LocustType {
        title: TextStyle::new(title, t.raw("title-weight").parse().unwrap_or(700.0)).tracking(em("title-tracking", title)),
        label: TextStyle::new(label, 500.0).mono().tracking(em("tracking-label", label)),
        mono: TextStyle::new(t.px("text-mono-caption"), 400.0).mono(),
        prose: TextStyle::new(prose, 400.0).lh(prose * 1.55),
        body: TextStyle::new(t.px("text-description"), 400.0).lh(18.0),
        control: TextStyle::new(t.px("text-control"), 400.0).lh(20.0),
    }
}

/// The kit for one appearance, resolved for the blend mode of the window building the view, as rune-kit's own themes
/// are (`rune::theme::blends_srgb`).
pub fn kit(dark: bool) -> &'static Kit {
    static KITS: [[OnceLock<Kit>; 2]; 2] = [const { [const { OnceLock::new() }; 2] }; 2];
    let srgb = rune::theme::blends_srgb();
    KITS[dark as usize][srgb as usize].get_or_init(|| rune::theme::with_blend(srgb, || build(tokens(dark))))
}

/// The kit in Liquid glass's sidebar: its icons and quiet words take the sidebar's stronger ones (shell.css:25481-25482).
/// Its grounds stay Standard's, as the page's own kit's do: the kit draws only what Electron leaves to the system, a
/// tooltip (`title`) and a checkbox, and lists `window_glass::frosted_surface` paints over.
pub(crate) fn glass_sidebar_kit(dark: bool) -> &'static Kit {
    static KITS: [[OnceLock<Kit>; 2]; 2] = [const { [const { OnceLock::new() }; 2] }; 2];
    let srgb = rune::theme::blends_srgb();
    KITS[dark as usize][srgb as usize]
        .get_or_init(|| rune::theme::with_blend(srgb, || build(&laid_over(dark, &[Glass::Sidebar]))))
}

fn build(t: &Tokens) -> Kit {
    let c = |n: &str| t.color(n);
    let mut k = Kit::from_palette(PaletteSeed { bg: c("bg-window"), fg: c("text-primary"), accent: c("lime") });
    let state = |hue: &str, icon: Color| StateColors {
        bg: c(&format!("{hue}-tint")),
        fg: c(&format!("{hue}-text")),
        border: c(&format!("{hue}-border")),
        icon,
    };
    let p = &mut k.c;
    p.page = c("bg-window");
    p.bg_base = c("bg-window");
    p.bg_deep = c("bg-app");
    p.layer_01 = c("bg-raised");
    p.layer_02 = c("bg-raised-2");
    p.layer_03 = c("bg-selected");
    p.layer_04 = c("bg-control");
    // Locust's one filled control: ivory on dark, ink on light (`.lc-primarybutton`).
    p.bg_inverse = c("primary-bg");
    p.bg_contrast = c("primary-bg");
    p.bg_icon_button_contrast = c("primary-bg");
    p.bg_button_neutral = c("bg-control");
    p.bg_accent = c("lime");
    p.submit_fg = c("primary-fg");
    p.submit_icon = c("primary-fg");
    p.submit_highlight = Color::TRANSPARENT;
    p.text_base = c("text-primary");
    p.text_muted = c("text-muted");
    p.text_faint = c("text-faint");
    p.text_inverse = c("primary-fg");
    p.text_contrast = c("primary-fg");
    p.text_accent = c("lime-text");
    p.icon_base = c("text-control-fg");
    p.icon_muted = c("text-muted");
    p.icon_faint = c("text-faint");
    p.icon_inverse = c("primary-fg");
    p.icon_contrast = c("primary-fg");
    p.icon_accent = c("lime");
    p.border_muted = c("border-hairline");
    p.border_base = c("border-control");
    p.border_strong = c("border-strong");
    p.border_focus = c("focus-ring");
    p.hover = c("hover-surface");
    p.pressed = c("hover-surface-strong");
    p.scrim = c("overlay-scrim");
    p.knob = c("switch-knob");
    p.knob_on = c("switch-knob-on");
    p.success = state("green", c("green"));
    p.warning = state("amber", c("amber"));
    p.danger = state("red", c("red"));
    p.info = state("blue", c("blue"));
    p.surface_base = c("bg-raised");
    p.surface_weak = c("bg-control");
    p.surface_raised = c("bg-raised-2");
    p.surface_raised_base = c("bg-raised");
    p.surface_float = c("bg-raised-2");
    p.border_weak = c("border-hairline");
    p.border_hover = c("border-hover");
    p.text_strong = c("text-name");
    p.text_weak = c("text-muted");
    p.std_border = c("border-control");
    p.std_text = c("text-primary");

    k.elevation.overlay = t.shadows("shadow-popover");
    k.elevation.floating = t.shadows("shadow-dropdown");
    k.elevation.md = t.shadows("shadow-dropdown");
    k.elevation.knob = t.shadows("switch-knob-shadow");
    k.elevation.button_neutral = css::box_shadows(&format!("inset 0 0 0 1px {}", t.raw("border-control")), |c| c);
    k.elevation.button_contrast = Vec::new();
    k.elevation.raised = Vec::new();

    k.radius.xs = 4.0;
    k.radius.sm = t.px("radius-control");
    k.radius.md = t.px("radius-button");
    k.radius.lg = t.px("radius-card");
    k.radius.xl = t.px("radius-popover");

    let lt = locust_type();
    let body = lt.body;
    k.ty = Type {
        ui: body,
        ui_medium: TextStyle { weight: 500.0, ..body },
        ui_compact: body.lh(16.0),
        small: TextStyle::new(crate::look::type_::LOOK_SMALL_PX, 400.0).lh(14.0),
        small_medium: TextStyle::new(crate::look::type_::LOOK_SMALL_STRONG_PX, 500.0).lh(14.0),
        body: lt.control,
        body_medium: TextStyle { weight: 500.0, ..lt.control },
        text_small: body,
        text_small_medium: TextStyle { weight: 500.0, ..body },
        text_xsmall: TextStyle::new(t.px("text-ask"), 400.0).lh(16.0),
        text_xsmall_medium: TextStyle::new(t.px("text-ask"), 500.0).lh(16.0),
        mono: lt.mono,
    };
    k
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every token this module and `controls` name, in both themes, read as the kind it is used as.
    #[test]
    fn tokens_match_the_css() {
        let colours = [
            "bg-window", "bg-app", "bg-raised", "bg-raised-2", "bg-selected", "bg-control", "bg-field", "primary-bg",
            "primary-bg-hover", "primary-fg", "lime", "lime-text", "lime-tint", "lime-border", "text-primary",
            "text-name", "text-secondary", "text-muted", "text-faint", "text-control-fg", "border-hairline",
            "border-control", "border-card", "border-strong", "border-hover", "hover-surface", "hover-surface-strong",
            "hover-border", "focus-ring", "focus-edge", "focus-glow", "overlay-scrim", "switch-off", "switch-off-hover",
            "switch-on", "switch-knob", "switch-knob-on", "green", "green-text", "green-tint", "green-border",
            "amber", "amber-text", "amber-tint", "amber-border", "red", "red-text", "red-tint", "red-border", "blue",
            "blue-text", "blue-tint", "blue-border", "dialog-edge", "dialog-highlight", "segment-track",
            "segment-thumb", "chip-bg", "chip-bg-hover", "chip-text", "circle-bg", "circle-border", "circle-fg",
            "stop-glow",
        ];
        for dark in [true, false] {
            let t = tokens(dark);
            for name in colours {
                let _ = t.color(name);
            }
            for name in ["radius-control", "radius-button", "radius-card", "radius-popover", "title-size"] {
                assert!(t.px(name) > 0.0, "{name}");
            }
            for name in ["shadow-popover", "shadow-dropdown", "switch-knob-shadow", "shadow-palette"] {
                assert!(!t.shadows(name).is_empty(), "{name}");
            }
        }
    }

    #[test]
    fn the_two_themes_differ_where_the_css_says() {
        let (d, l) = (tokens(true), tokens(false));
        assert_eq!(d.raw("bg-window"), "#121415");
        assert_eq!(l.raw("bg-window"), "#faf9f6");
        // Not overridden for light: the same value in both.
        assert_eq!(d.raw("radius-card"), l.raw("radius-card"));
        // var() resolves through the theme: the focus ring is lime, ivory on dark and ink on light.
        assert_eq!(d.raw("focus-ring"), d.raw("lime"));
        assert_eq!(l.raw("focus-ring"), "#1c1e1d");
    }

    #[test]
    fn colours_read_as_a_browser_reads_them() {
        let white = parse_color("#ffffff").unwrap();
        assert_eq!(parse_color("rgba(255, 255, 255, 0.06)").unwrap(), white.alpha(15.0 / 255.0));
        assert_eq!(parse_color("rgb(255, 255, 255)").unwrap(), white);
        assert_eq!(parse_color("transparent").unwrap(), Color::TRANSPARENT);
        assert!(parse_color("12px").is_none());
        assert_eq!(hex_colours("0 1px 2px rgba(0, 0, 0, 0.45), 0 0 0 1px rgb(28, 30, 29)"), "0 1px 2px #00000073, 0 0 0 1px #1c1e1dff");
    }

    #[test]
    fn the_old_hand_copied_palette_agrees_with_the_css() {
        // ui/app_state.rs Palette::new copied twelve colours by hand; until every screen reads the kit, hold it to them.
        for (dark, values) in [
            (true, ["#121415", "#17191a", "#191c1d", "#1e2223", "#23282a", "#1a1d1e", "#f2efe9", "#c7c3bc", "#8b9190", "#7fc97f", "#e9b949", "#e4685d"]),
            (false, ["#faf9f6", "#f1f0ec", "#ffffff", "#e7e6e1", "#ebeae5", "#ffffff", "#1c1e1d", "#3a3e3d", "#5f6563", "#2e8540", "#b8790a", "#c9443a"]),
        ] {
            let names = ["bg-window", "bg-sidebar", "bg-raised", "bg-selected", "bg-bubble-user", "bg-field", "text-primary", "text-secondary", "text-muted", "green", "amber", "red"];
            for (name, value) in names.iter().zip(values) {
                assert_eq!(tokens(dark).raw(name), value, "{name} dark={dark}");
            }
        }
    }

    /// Each compiled-in face is TrueType and names the family `FAMILIES` asks for (UTF-16 in its name table), so a
    /// wrong or renamed file fails here instead of falling back to Inter unseen.
    #[test]
    fn the_fonts_are_the_faces_the_app_names() {
        assert_eq!(FONTS.len(), 6);
        let utf16 = |s: &str| s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect::<Vec<u8>>();
        let names = |face: &[u8], family: &str| face.windows(utf16(family).len()).any(|w| w == utf16(family).as_slice());
        for face in FONTS {
            assert_eq!(&face[..4], &[0, 1, 0, 0], "not TrueType");
        }
        // tokens.css:453 names two faces for the app's words: 'Figtree', then 'Geist'.
        let (first, behind) = FAMILIES.0.split_once(", ").unwrap();
        assert!(names(FONTS[0], first) && names(FONTS[1], first));
        assert!(names(FONTS[4], behind) && names(FONTS[5], behind));
        assert!(names(FONTS[2], FAMILIES.1));
        assert!(names(FONTS[3], "Paper Mono"));
    }

    /// The code font is Geist Mono unless the person picked Paper Mono; anything else is Geist Mono.
    #[test]
    fn the_code_font_is_geist_unless_paper_was_picked() {
        assert_eq!(families_for("geist"), ("Figtree, Geist", "Geist Mono"));
        assert_eq!(families_for("paper"), ("Figtree, Geist", "Paper Mono, Geist Mono"));
        assert_eq!(families_for(""), FAMILIES);
        assert_eq!(families_for("comic"), FAMILIES);
    }

    /// Every icon, agent mark and Locust drawing covers some pixels at 16 points, so an SVG feature Rune's icon drawer
    /// skips fails here instead of drawing a blank. Gemini's gradient is drawn as full SVG, so its mask may be empty.
    #[test]
    fn every_drawing_draws() {
        let mut drawings: Vec<&rune::Icon> = icons::ALL.to_vec();
        drawings.extend(icons::RUNTIMES.iter().filter(|r| **r != "gemini").filter_map(|r| icons::mark(r)));
        drawings.extend([&icons::LOCUST_MARK, &icons::LOCUST_WORDMARK]);
        for d in drawings {
            let covered = rune::text::icon_coverage(d, 32).iter().filter(|&&a| a > 0).count();
            assert!(covered > 8, "{} draws almost nothing ({covered} pixels)", d.name);
        }
    }

    #[test]
    fn the_kit_carries_locust_values() {
        let k = kit(true);
        assert_eq!(k.radius.sm, 7.0);
        assert_eq!(k.radius.xl, 12.0);
        assert_eq!(k.c.bg_contrast, tokens(true).color("primary-bg"));
        assert_eq!(kit(false).c.text_base, tokens(false).color("text-primary"));
    }
}

#[cfg(test)]
#[path = "runtime_marks_tests.rs"]
mod runtime_marks_tests;
#[cfg(test)]
#[path = "apple_intelligence_runs_in_ask_only_tests.rs"]
mod apple_intelligence_runs_in_ask_only_tests;

#[cfg(test)]
#[path = "face_motion_sites_tests.rs"]
mod face_motion_sites_tests;


#[cfg(test)]
#[path = "light_colours_tests.rs"]
mod light_colours_tests;

#[cfg(test)]
#[path = "message_box_tests.rs"]
mod message_box_tests;

#[cfg(test)]
#[path = "ui_face_tests.rs"]
mod ui_face_tests;

#[cfg(test)]
#[path = "prose_face_tests.rs"]
mod prose_face_tests;

#[cfg(test)]
#[path = "stop_button_tests.rs"]
mod controls_stop_button_tests;

#[cfg(test)]
mod design_values_tests;

pub(crate) mod cover_bots;
