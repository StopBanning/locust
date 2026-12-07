//! Locust's own type: how glyphs are drawn, and the three styles the screens set text in (`BODY`, `LABEL`, `TITLE`),
//! under the names rune's sample scale (`rune::tok::type_`) uses, so a screen's `type_::LABEL` is Locust's, not the
//! toolkit's demo. Electron's are `shell.css` and `tokens.css`; see notes/TYPE-NOTES.md for each row.
use rune::TextStyle;

/// How the windows draw glyphs. Electron's `body` sets `-webkit-font-smoothing: antialiased` (shell.css:30), which
/// Rune names `FontSmoothing::Off`: macOS browsers draw antialiased text without CoreText's dilation, so strokes are
/// thinner than Rune's Mac default, `On`. The main window (main.rs) and Quick Ask (quick.rs) both take it from here.
pub const SMOOTHING: rune::FontSmoothing = rune::FontSmoothing::Off;

/// The line height of text that sets none of its own: Electron's `body { line-height: var(--lc-leading-prose) }`
/// (shell.css:29, tokens.css `--lc-leading-prose: 1.55`) is inherited by the ~270 rules at the body's own sizes that
/// write no `line-height`; the 25 that do write 1.35 to 1.6 (1.5 the commonest). The toolkit's default is 1.25.
pub const LEADING: f32 = 1.55;

/// Running text: 13 px at weight 400 (`--lc-text-description`; Electron's default weight is 400, shell.css sets
/// `font-weight` only on the rules that mean it).
pub const BODY: TextStyle = TextStyle::new(13.0, 400.0).lh(13.0 * LEADING);

/// The metal composer textarea uses a 14-point face on a whole 16-point line.
pub const COMPOSER_INPUT: TextStyle = TextStyle::new(14.0, 400.0).lh(16.0);
/// Footer controls use the inherited UI face. The Free badge has its own small style.
pub const COMPOSER_CHIP: TextStyle = TextStyle::new(14.0, 400.0);
pub const COMPOSER_FREE: TextStyle = TextStyle::new(11.5, 400.0).lh(16.0);

/// The small supporting line: 12 px at weight 400. The toolkit's own is 500, one weight step heavier than the same
/// words in Electron (row 2).
pub const LABEL: TextStyle = TextStyle::new(12.0, 400.0).lh(12.0 * LEADING);

/// A name or heading inside a card: 13 px at weight 600, as the toolkit has it.
pub const TITLE: TextStyle = TextStyle::new(13.0, 600.0);

/// A fact's label beside its value, as the approval card's receipt sets it: 12 px at weight 600, sentence case
/// (shell.css 0.862's receipt labels; approval_card.rs says where).
pub const FACT_LABEL: TextStyle = TextStyle::new(12.0, 600.0);

/// The optional omitted-output line, shell.css .lc-command__note, inherits the UI face.
pub const COMMAND_NOTE: TextStyle = TextStyle::new(11.5, 400.0).lh(11.5 * LEADING);

/// Headings inside a reply, and inside a Word or PowerPoint file read as one (DocumentView.tsx: "the reply's own heading
/// sizes"): shell.css .lc-heading--1/2/3 are 1.15em, 1.05em and 1em of the running text at weight 600, line height 1.3.
/// A slide's title (.lc-docview__slide) is 1.05em, as HEADING_2.
pub const HEADING_1: TextStyle = TextStyle::new(13.0 * 1.15, 600.0).lh(13.0 * 1.15 * 1.3);
pub const HEADING_2: TextStyle = TextStyle::new(13.0 * 1.05, 600.0).lh(13.0 * 1.05 * 1.3);
pub const HEADING_3: TextStyle = TextStyle::new(13.0, 600.0).lh(13.0 * 1.3);

/// Chromium’s default h1 at twice the 13.5px body size, in the idle greeting.
pub const IDLE_GREETING: TextStyle = TextStyle::new(27.0, 700.0).lh(27.0 * LEADING);
/// Text that sets no size of its own: Electron's `body { font-size: var(--lc-text-body) }` (shell.css:24-30 at
/// 3f8b2e0b2; tokens.css:500 `--lc-text-body: 13.5px`), as a viewer's name, a terminal tab and a seam's title inherit it.
pub const BODY_INHERITED: TextStyle = TextStyle::new(13.5, 400.0);
/// A terminal's cells: xterm's `fontSize: 13` in the code font, `--lc-font-mono` (TerminalPanel.tsx:115 at 3f8b2e0b2;
/// tokens.css:466), at xterm's own line height of one.
pub const TERMINAL_SCREEN: TextStyle = TextStyle::new(13.0, 400.0).mono();
/// A teammate's branch in Settings: `.lc-worktreerow__branch { font-size: 11px }` in `.lc-mono`, the code font
/// (shell.css:4004-4010 and :54-56 at 3f8b2e0b2).
pub const WORKTREE_BRANCH: TextStyle = TextStyle::new(11.0, 400.0).mono();
/// The zoom tools' figures: `--lc-text-description` (13, tokens.css:545) with `font-variant-numeric: tabular-nums`
/// (`.lc-zoomimage__percent`, shell.css:21654-21665 at 3f8b2e0b2), so "Fit", "125%" and "100%" keep one width per digit.
pub const ZOOM_FIGURES: TextStyle = BODY.features("'tnum' 1");
/// The idle hint inherits the 13px paragraph size but keeps the footnote’s mono face.
pub const IDLE_HINT: TextStyle = BODY.family(rune::Family::Named("Geist Mono")).tracking(0.02 * 13.0);

/// Sidebar tabs and footer use the small UI face.
pub const SIDEBAR_SMALL: TextStyle = TextStyle::new(12.0, 400.0);
/// The sidebar's list headings and group names, `.lc-project__head` (shell.css:20415 at 3f8b2e0b2):
/// `font-size: var(--lc-text-control)` (tokens.css: 14px).
pub const SIDEBAR_HEAD: TextStyle = TextStyle::new(14.0, 400.0);
/// The sidebar's caption words in the UI face, `.lc-faces__team` (shell.css:20145 at 3f8b2e0b2) and `.lc-faces__clear`
/// (:20190): `font-size: var(--lc-text-mono-caption)` (tokens.css: 11.5px).
pub const SIDEBAR_CAPTION: TextStyle = TextStyle::new(11.5, 400.0);
/// The sidebar's mono captions ("on a call", the faces' +N), `--lc-text-mono-caption` (tokens.css: 11.5px).
pub const SIDEBAR_MONO_CAPTION: TextStyle = TextStyle::new(11.5, 400.0).mono();
/// A comparison's boxed "vs", `.lc-conv__vs` (shell.css:15157 at 3f8b2e0b2): 10px mono.
pub const SIDEBAR_VS: TextStyle = TextStyle::new(10.0, 400.0).mono();
/// The sidebar footer's words, `.lc-sidebar__footer button` (shell.css:16994 at 3f8b2e0b2):
/// `font-size: var(--lc-text-description)` (tokens.css: 13px).
pub const SIDEBAR_FOOTER: TextStyle = TextStyle::new(13.0, 400.0);

// ---- The thread's own type (rows 26 and 39 of the 28 Nov look) ---------------------------------------------------
// Electron sets a reply and the person's message apart from the app's chrome; these are those rules. The face is the
// one Rust ships: Electron's `--lc-font-prose` is Anthropic Sans, which is not bundled here (look/mod.rs).

/// A reply's paragraphs, `.lc-agentline p` (shell.css): `line-height: 1.7`.
pub const PROSE_LEADING: f32 = 1.7;

/// `--lc-text-prose` (tokens.css): 15 px, and 17 and 19 under `data-replysize='large'` and `'largest'`, which are
/// Settings' "Reply text size" (`reply_size`); anything else is the standard size.
pub fn prose_px(reply_size: &str) -> f32 {
    match reply_size {
        "large" => 17.0,
        "largest" => 19.0,
        _ => 15.0,
    }
}

/// A reply's paragraph at the standard size: 15 px at weight 400 on a 25.5 line.
pub const PROSE: TextStyle = TextStyle::new(15.0, 400.0).lh(15.0 * PROSE_LEADING);

/// A reply's paragraph at the person's reply size.
pub fn prose(reply_size: &str) -> TextStyle {
    let px = prose_px(reply_size);
    TextStyle::new(px, 400.0).lh(px * PROSE_LEADING)
}

/// Reply tables inherit body leading, at two points under the chosen reply size.
pub fn reply_table(reply_size: &str) -> TextStyle {
    let px = prose_px(reply_size) - 2.0;
    TextStyle::new(px, 400.0).lh(px * LEADING)
}

/// The person's own message, `.lc-bubble` (shell.css): `--lc-text-said` (14.5, 15 or 17 by reply size), on the body's
/// inherited `--lc-leading-prose`, as the bubble writes no line height of its own.
pub fn said(px: f32) -> TextStyle {
    TextStyle::new(px, 400.0).lh(px * LEADING)
}

/// What a reply's headings are a step above: `--lc-text-body`, the size `.lc-agentline__body` inherits from `body`.
pub const REPLY_BASE_PX: f32 = 13.5;

/// A reply's headings, `.lc-heading--1/2/3` (shell.css): 1.15em, 1.05em and 1em of the reply's inherited 13.5 at
/// weight 600, line height 1.3.
pub const REPLY_HEADING_1: TextStyle = TextStyle::new(REPLY_BASE_PX * 1.15, 600.0).lh(REPLY_BASE_PX * 1.15 * 1.3);
pub const REPLY_HEADING_2: TextStyle = TextStyle::new(REPLY_BASE_PX * 1.05, 600.0).lh(REPLY_BASE_PX * 1.05 * 1.3);
pub const REPLY_HEADING_3: TextStyle = TextStyle::new(REPLY_BASE_PX, 600.0).lh(REPLY_BASE_PX * 1.3);

/// A fenced block in a reply, `.lc-code` (shell.css, the later rule): `--lc-text-mono-caption` (11.5) in the mono face
/// on a 1.6 line.
pub const REPLY_CODE: TextStyle = TextStyle::new(11.5, 400.0).lh(11.5 * 1.6).mono();
/// The upper-right code label: the mono label token and 0.14em letter spacing.
pub const REPLY_CODE_BADGE: TextStyle = TextStyle::new(10.5, 400.0).mono().lh(10.5 * 1.6).tracking(10.5 * 0.14);

/// Inline code in a reply, `.lc-code--inline`: `font-size: 0.92em` of the words around it.
pub const REPLY_INLINE_CODE_SCALE: f32 = 0.92;
/// Inline code's words keep the regular weight of the sentence they sit in: `.lc-code--inline` (shell.css:1858, :16422)
/// sets no `font-weight`, and `body` is 400.
pub const INLINE_CODE_WEIGHT: f32 = 400.0;
/// Inline code's chip border: `border: 1px solid var(--lc-border-hairline)` (shell.css:1862; the later rule at :16422
/// sets no border, so this one stands).
pub const INLINE_CODE_BORDER: f32 = 1.0;
/// Room between inline code's words and its chip's outer edge: `padding: 1px 5px` (shell.css:16423) plus the border, as
/// Rune measures a chip's padding from its outer edge and CSS inside the border.
pub const INLINE_CODE_PAD: f32 = 5.0 + INLINE_CODE_BORDER;

/// A list item's words in a reply: an `li`'s text is not a `p`, so `.lc-agentline p` never reaches it and it keeps the
/// body's `--lc-text-body` (13.5) on `--lc-leading-prose`, at every reply size.
pub const REPLY_LIST: TextStyle = TextStyle::new(REPLY_BASE_PX, 400.0).lh(REPLY_BASE_PX * LEADING);
/// An outside list marker uses the mono caption token on the item's own line.
pub const REPLY_LIST_MARKER: TextStyle = TextStyle::new(11.5, 400.0).mono().lh(REPLY_LIST.line_height);

/// Geist Mono's ascent: 1005 of its 1000 units (hhea and OS/2 typo, `assets/fonts/GeistMono-Variable.ttf`).
pub const MONO_ASCENT_EM: f32 = 1.005;

/// A reply list's bullet, `[diameter, lift]`: `.lc-list li::marker` (shell.css:16448) on the default `list-style: disc`.
/// Chromium paints a disc marker as a round dot, not the font's • glyph (`ListMarker::RelativeSymbolMarkerRect`): in
/// whole pixels, `(ascent * 2 / 3 + 1) / 2` across, its top `3 * (ascent - ascent * 2 / 3) / 2` below the marker font's
/// ascent line. The marker font is `REPLY_LIST_MARKER`, Geist Mono at `--lc-text-mono-caption` (11.5px, an ascent of
/// 12): a dot 4 across whose bottom is 2 above the baseline.
pub const REPLY_LIST_BULLET: [f32; 2] = disc_marker(REPLY_LIST_MARKER.size * MONO_ASCENT_EM);

/// Chromium's disc marker for a marker font whose ascent is `ascent` pixels: `[diameter, lift above the baseline]`.
const fn disc_marker(ascent: f32) -> [f32; 2] {
    let a = (ascent + 0.5) as i32;
    let d = (a * 2 / 3 + 1) / 2;
    let top = 3 * (a - a * 2 / 3) / 2;
    [d as f32, (a - top - d) as f32]
}

/// Home's section names, `.lc-agenthead__label, .lc-hometeam__head` (shell.css:26060 at 3f8b2e0b2: 13px) over the 0.862
/// group rule (shell.css:25913: the interface face at 600, sentence case, no tracking).
pub const HOME_SECTION_HEAD: TextStyle = TextStyle::new(13.0, 600.0);
/// `.lc-chipbutton` (shell.css:21846 at 3f8b2e0b2): `font-size: 12px; line-height: 14px`.
pub const CHIP_BUTTON: TextStyle = TextStyle::new(12.0, 400.0).lh(14.0);
/// `.lc-hometeam__name` (shell.css:7455 at 3f8b2e0b2): `font-size: var(--lc-text-teammate-name)` (tokens.css: 14.5px),
/// `font-weight: 600`, on the body's inherited line.
pub const TEAMMATE_NAME: TextStyle = TextStyle::new(14.5, 600.0).lh(14.5 * LEADING);
/// `.lc-hometeam__state` (shell.css:7467 at 3f8b2e0b2): `font-size: 11px; font-weight: 500; line-height: 16px`.
pub const STATE_PILL: TextStyle = TextStyle::new(11.0, 500.0).lh(16.0);
/// `.lc-hometeam__route` (shell.css:25961 at 3f8b2e0b2, over 7532's `--lc-text-description`): 12px.
pub const HOME_ROUTE: TextStyle = LABEL;

/// A group's name in the 0.862 rule (shell.css:25913 at 3f8b2e0b2, `.lc-away__heading` among them): the interface face
/// at 12px, 600, sentence case, no tracking.
pub const GROUP_LABEL: TextStyle = TextStyle::new(12.0, 600.0);
/// `.lc-away__line.lc-mono` (shell.css:7151 at 3f8b2e0b2): the mono face at `--lc-text-mono-label` (tokens.css: 10.5px).
pub const AWAY_LINE: TextStyle = TextStyle::new(10.5, 400.0).mono();
/// `.lc-away__waiting` (shell.css:7165 at 3f8b2e0b2): `--lc-text-body` (tokens.css: 13.5px) on the body's line.
pub const AWAY_WAITING: TextStyle = TextStyle::new(13.5, 400.0).lh(13.5 * LEADING);

/// One of the cover sleeper's z's, `.lc-cover__zzz` (shell.css:5183 at 3f8b2e0b2): `font-family: var(--lc-font-mono);
/// font-weight: 700; line-height: 1`, at `px` (`.lc-cover__zzz i`'s 12, 15 or 18 times `--lc-cover-k`).
pub fn cover_zzz(px: f32) -> TextStyle {
    TextStyle::new(px, 700.0).mono().lh(px)
}

#[cfg(test)]
#[path = "type_tests.rs"]
mod type_tests;

/// A Team card's route line, `.lc-rostercard__route` (shell.css:25994-25998 on main): the interface's face at 12.5px,
/// on the body's inherited line-height (shell.css:29, tokens.css:556 `--lc-leading-prose: 1.55`).
pub const ROSTER_ROUTE: TextStyle = TextStyle::new(12.5, 400.0).lh(12.5 * LEADING);
/// A board section's count, `.lc-boardsection__count.lc-mono` (Screens.tsx:942): the title's 12px weight 600
/// (shell.css:25944-25976 on main) in the mono face (`.lc-mono`, shell.css:54-56).
pub const ROSTER_COUNT: TextStyle = TextStyle::new(12.0, 600.0).mono();
/// A card's Recent heading, `.lc-rostercard__recentlabel` (shell.css:26033-26048 on main): the interface's face at 12px
/// weight 600, on the body's inherited line-height (shell.css:29, tokens.css:556: 1.55).
pub const ROSTER_RECENT_LABEL: TextStyle = TextStyle::new(12.0, 600.0).lh(12.0 * LEADING);
/// How long ago a Recent row changed, `.lc-rostercard__missionage` (shell.css:16822-16827 on main): mono at
/// `--lc-text-mono-label` (tokens.css: 10.5px), no letter-spacing.
pub const ROSTER_AGE: TextStyle = TextStyle::new(10.5, 400.0).mono();
/// A card's stat value, `.lc-rostercard__stat dd` (shell.css:16697-16703 and 26015-26018 on main): 14px, weight 500,
/// with no line-height of its own: the body's 1.55 (shell.css:29, tokens.css:556).
pub const ROSTER_STAT: TextStyle = TextStyle::new(14.0, 500.0).lh(14.0 * LEADING);
/// What a teammate waits on, `.lc-rostercard__question` in `.lc-rostercard__waiting` (shell.css:16707-16728 on main):
/// `--lc-text-control` (tokens.css: 14px) at line-height 1.5.
pub const ROSTER_QUESTION: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0);
/// Its Answer, `.lc-rostercard__answer` (shell.css:16730-16735): the button's 14px.
pub const ROSTER_ANSWER: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
/// A screen's quiet claim, `.lc-claim` (shell.css:5767-5774 on main): mono at 11px on a 1.7 line.
pub const TEAM_NOTICE: TextStyle = TextStyle::new(11.0, 400.0).mono().lh(11.0 * 1.7);


// Settings titles follow the late Electron cascade (main 3dd0bca2).
/// The heading over the boxes in the pane: shell.css:25709–25716.
pub const SETTINGS_PAGE_HEADING: TextStyle =
    TextStyle::new(22.0, 650.0).lh(22.0 * LEADING).tracking(-0.015 * 22.0);
/// The ScreenHeader title: shell.css:26144–26149.
pub const SCREEN_HEADING: TextStyle =
    TextStyle::new(20.0, 650.0).lh(20.0 * LEADING).tracking(-0.015 * 20.0);
/// The ScreenHeader metadata is rendered in UI type, not mono: shell.css:25979–25986.
pub const SCREEN_META: TextStyle = BODY;

/// Settings policy tags: shell.css:26156–26189 gives 12px/500 at the inherited UI leading.
pub const SETTINGS_POLICY_TAG: TextStyle = TextStyle::new(12.0, 500.0).lh(12.0 * LEADING);
