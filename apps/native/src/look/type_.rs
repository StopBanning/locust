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

/// Headings inside a reply, and inside a Word or PowerPoint file read as one (DocumentView.tsx: "the reply's own heading
/// sizes"): shell.css .lc-heading--1/2/3 are 1.15em, 1.05em and 1em of the running text at weight 600, line height 1.3.
/// A slide's title (.lc-docview__slide) is 1.05em, as HEADING_2.
pub const HEADING_1: TextStyle = TextStyle::new(13.0 * 1.15, 600.0).lh(13.0 * 1.15 * 1.3);
pub const HEADING_2: TextStyle = TextStyle::new(13.0 * 1.05, 600.0).lh(13.0 * 1.05 * 1.3);
pub const HEADING_3: TextStyle = TextStyle::new(13.0, 600.0).lh(13.0 * 1.3);

/// Chromium’s default h1 at twice the 13.5px body size, in the idle greeting.
pub const IDLE_GREETING: TextStyle = TextStyle::new(27.0, 700.0).lh(27.0 * LEADING);
/// The idle hint inherits the 13px paragraph size but keeps the footnote’s mono face.
pub const IDLE_HINT: TextStyle = BODY.family(rune::Family::Named("Geist Mono")).tracking(0.02 * 13.0);

/// Sidebar tabs and footer use the small UI face.
pub const SIDEBAR_SMALL: TextStyle = TextStyle::new(12.0, 400.0);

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

/// A list item's words in a reply: an `li`'s text is not a `p`, so `.lc-agentline p` never reaches it and it keeps the
/// body's `--lc-text-body` (13.5) on `--lc-leading-prose`, at every reply size.
pub const REPLY_LIST: TextStyle = TextStyle::new(REPLY_BASE_PX, 400.0).lh(REPLY_BASE_PX * LEADING);
/// An outside list marker uses the mono caption token on the item's own line.
pub const REPLY_LIST_MARKER: TextStyle = TextStyle::new(11.5, 400.0).mono().lh(REPLY_LIST.line_height);

// ---- Dialogs and the Usage dialog (round 23) -------------------------------------------------------------------

/// `.lc-dialog__title` (shell.css:10729-10735): 15 px, weight 600, tracked -0.01em.
pub const DIALOG_TITLE: TextStyle = TextStyle::new(15.0, 600.0).tracking(-0.01 * 15.0);
/// 13 px at weight 500: `.lc-segmented > .lc-button` (shell.css:3624-3634, the `.lc-button` size at 686-699) and
/// `.lc-usage__percent` (24131-24139).
pub const MEDIUM: TextStyle = TextStyle::new(13.0, 500.0);
/// `.lc-usage__heading` (shell.css:24045-24050): `--lc-text-body` (13.5 px), weight 600.
pub const SECTION_HEADING: TextStyle = TextStyle::new(13.5, 600.0);
/// `.lc-usage__stats dd` (shell.css:24291-24302): 17 px, weight 600, -0.01em, line height 1.2, tabular figures.
pub const STAT_FIGURE: TextStyle = TextStyle::new(17.0, 600.0).tracking(-0.01 * 17.0).lh(17.0 * 1.2).features("'tnum' 1");
/// `--lc-text-mono-caption` (11.5 px) in the reading face: `.lc-usage__resets`, `.lc-usage__read`, `.lc-usage__runtime`
/// (shell.css:24141-24157, 24363-24367).
pub const CAPTION: TextStyle = TextStyle::new(11.5, 400.0);
/// `.lc-usage__models th` (shell.css:24311-24319): 11.5 px at weight 500.
pub const CAPTION_MEDIUM: TextStyle = TextStyle::new(11.5, 500.0);
/// `.lc-heat__months` and `.lc-heat__legend` (shell.css:24175-24186, 24252-24259): 10.5 px on a 12 px line.
pub const HEAT_LABEL: TextStyle = TextStyle::new(10.5, 400.0).lh(12.0);
/// `.lc-heat__weekdays` (shell.css:24198-24207): 10 px on a 13 px line.
pub const HEAT_WEEKDAY: TextStyle = TextStyle::new(10.0, 400.0).lh(13.0);

/// `.lc-teamcard__brand` (shell.css:22300-22305): the title tokens, 17 px at 700 tracked 0.14em (tokens.css:449-451).
pub const TEAM_CARD_BRAND: TextStyle = TextStyle::new(17.0, 700.0).tracking(0.14 * 17.0);

/// The control size at 600: `.lc-teamcard__name` (shell.css:22333-22337) and `.lc-primarybutton` (11317-11328).
pub const CONTROL_STRONG: TextStyle = TextStyle::new(14.0, 600.0);

/// `.lc-release__date` (shell.css:6071-6076): `--lc-text-prose` (15 px, tokens.css:520) at 600, on the body's 1.55 line.
pub const RELEASE_DATE: TextStyle = TextStyle::new(15.0, 600.0).lh(15.0 * LEADING);

/// `.lc-homestart__name` (shell.css:6589-6596): 13.5 at 500, on the body's 1.55 line.
pub const STARTER_NAME: TextStyle = TextStyle::new(13.5, 500.0).lh(13.5 * LEADING);

/// `.lc-hometeam__name` (shell.css:7455-7461): `--lc-text-teammate-name` (14.5 px, tokens.css:499) at 600, on 1.55.
pub const TEMPLATE_NAME: TextStyle = TextStyle::new(14.5, 600.0).lh(14.5 * LEADING);
/// `.lc-teamtemplate__line` (shell.css:7423-7427): the description size (13 px) on 1.45.
pub const TEMPLATE_LINE: TextStyle = TextStyle::new(13.0, 400.0).lh(13.0 * 1.45);

#[cfg(test)]
#[path = "type_tests.rs"]
mod type_tests;
