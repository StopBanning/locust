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

/// The mono count after the older versions label (shell.css:14230–14232).
pub const PICKER_FOLD_COUNT: TextStyle = TextStyle::new(10.0, 400.0).mono().lh(10.0 * LEADING);

/// The metal composer textarea uses a 14-point face on a whole 16-point line.
pub const COMPOSER_INPUT: TextStyle = TextStyle::new(14.0, 400.0).lh(16.0);
/// Footer controls use the inherited UI face. The Free badge has its own small style.
pub const COMPOSER_CHIP: TextStyle = TextStyle::new(14.0, 400.0);
pub const COMPOSER_FREE: TextStyle = TextStyle::new(11.5, 400.0).lh(16.0);

/// Elsewhere's h1: shell.css:25113 (20px/600), with body leading (shell.css:29).
pub const ELSEWHERE_COVER_TITLE: TextStyle = TextStyle::new(20.0, 600.0).lh(20.0 * LEADING);

/// The small supporting line: 12 px at weight 400. The toolkit's own is 500, one weight step heavier than the same
/// words in Electron (row 2).
pub const LABEL: TextStyle = TextStyle::new(12.0, 400.0).lh(12.0 * LEADING);

/// A stopped-run status tag is UI text at 12px/500, independent of the Ask text scale (shell.css:26142–26175).
pub const STOPPED_STATUS_TAG: TextStyle = TextStyle::new(12.0, 500.0).lh(12.0 * LEADING);

/// A name or heading inside a card: 13 px at weight 600, as the toolkit has it.
pub const TITLE: TextStyle = TextStyle::new(13.0, 600.0);

/// A fact's label beside its value, as the approval card's receipt sets it: 12 px at weight 600, sentence case
/// (shell.css 0.862's receipt labels; approval_card.rs says where).
pub const FACT_LABEL: TextStyle = TextStyle::new(12.0, 600.0);

/// The optional omitted-output line, shell.css .lc-command__note, inherits the UI face.
pub const COMMAND_NOTE: TextStyle = TextStyle::new(11.5, 400.0).lh(11.5 * LEADING);

/// A first-level heading at 13 px running text: shell.css .lc-heading--1 is 1.15em at weight 600, line height 1.3. A
/// reply's and a document's headings scale with the person's reply size instead (reply_actions.rs `document_reading_view`).
pub const HEADING_1: TextStyle = TextStyle::new(13.0 * 1.15, 600.0).lh(13.0 * 1.15 * 1.3);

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
/// A ready runtime's version in FirstLaunch, .lc-runtimecell__version (shell.css:6404–6408).
pub const HOME_RUNTIME_VERSION: TextStyle = TextStyle::new(11.0, 400.0).lh(11.0 * LEADING).mono();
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

/// A reply's paragraphs sit on a 1.4 line, as Claude's do (Colin, 24 Dec 2026: "it just doesn't really look as clean as
/// Claude"; docs/KNOWN-DIFFERENCES.md). Electron's `.lc-agentline p` is on 1.7.
pub const PROSE_LEADING: f32 = 1.4;

/// The line Home's first words keep: `.lc-empty p` (shell.css), `line-height: 1.7`.
pub const INTRO_LEADING: f32 = 1.7;

/// A reply's words: 16 px, and 18 and 20 for Settings' "Reply text size" (`reply_size`) at large and largest; anything
/// else is the standard size. One over Electron's `--lc-text-prose` (tokens.css: 15, 17, 19): Figtree's small letters
/// are short for their size, and at 16 they stand as tall as Claude's (measured beside it on Colin's screen).
pub fn prose_px(reply_size: &str) -> f32 {
    match reply_size {
        "large" => 18.0,
        "largest" => 20.0,
        _ => 16.0,
    }
}

/// A reply's paragraph at the standard size: 16 px at weight 400 on a 22.4 line. The window draws `prose(reply_size)`.
#[cfg(test)]
pub const PROSE: TextStyle = TextStyle::new(16.0, 400.0).lh(16.0 * PROSE_LEADING).prose();

/// A reply's paragraph at the person's reply size.
pub fn prose(reply_size: &str) -> TextStyle {
    let px = prose_px(reply_size);
    TextStyle::new(px, 400.0).lh(px * PROSE_LEADING).prose()
}

/// Human-readable plan words historically use the machine face here. Keep
/// that exact default paint; an explicit new reading face also takes the
/// words of the plan, not its small markers/counters.
pub fn plan_prose(style: TextStyle) -> TextStyle {
    if super::default_reply_face() { style } else { style.prose() }
}

/// A closed step line between a reply's paragraphs ("Ran 2 commands, read a file"): one under the reply's words, on a line
/// of the same height, as Claude sets the two alike (Colin, 24 Dec 2026). Electron's `.lc-steps__line` is a control label.
pub const STEP_LINE: TextStyle = TextStyle::new(15.0, 400.0).lh(16.0 * PROSE_LEADING);

/// Reply tables inherit body leading, at two points under the chosen reply size.
pub fn reply_table(reply_size: &str) -> TextStyle {
    let px = prose_px(reply_size) - 2.0;
    TextStyle::new(px, 400.0).lh(px * LEADING).prose()
}

/// Words the person says or picks outside a conversation's own bubbles (a card's options, a call's captions, a terminal
/// line): `--lc-text-said` (14.5, 15 or 17 by reply size) on the body's inherited `--lc-leading-prose`. A message's bubble
/// is `prose`, the size of the reply under it.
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

/// A heading inside a reply scales with the chosen paragraph size.
pub fn reply_heading(reply_size: &str, em: f32) -> TextStyle {
    let size = prose_px(reply_size) * em;
    TextStyle::new(size, 600.0).lh(size * 1.3).prose()
}

/// A fenced block in a reply, `.lc-code` (shell.css, the later rule): `--lc-text-mono-caption` (11.5) in the mono face
/// on a 1.6 line.
pub const REPLY_CODE: TextStyle = TextStyle::new(11.5, 400.0).lh(11.5 * 1.6).mono();
/// The upper-right code label: the mono label token and 0.14em letter spacing.
pub const REPLY_CODE_BADGE: TextStyle = TextStyle::new(10.5, 400.0).mono().lh(10.5 * 1.6).tracking(10.5 * 0.14);

/// The words in a reply's drawing, as Rune Kit's own reply style sets them (rune-kit markdown/style.rs:319).
pub const REPLY_DIAGRAM: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);

/// Inline code in a reply, `.lc-code--inline`: `font-size: 0.92em` of the words around it.
pub const REPLY_INLINE_CODE_SCALE: f32 = 0.92;
/// Inline code's words keep the regular weight of the sentence they sit in: `.lc-code--inline` (shell.css:1858, :16422)
/// sets no `font-weight`, and `body` is 400.
pub const INLINE_CODE_WEIGHT: f32 = 400.0;
/// Room between inline code's words and its chip's edge. The chip has no border (Colin, 24 Dec 2026; Electron's
/// `.lc-code--inline` has a 1 px one and 5 inside it), so a comma or bracket sits close to the word it belongs to.
pub const INLINE_CODE_PAD: f32 = 4.0;
/// The same chip's room above and below the mono font box. The paragraph still owns line height.
pub const REPLY_INLINE_CODE_PAD_Y: f32 = 1.0;

/// Inherited body-sized text for cards and controls outside reply Markdown.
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

/// The stopped receipt's default outside disc, in the item's own mono face
/// (CancellationCard.tsx:91–97,124–130; shell.css:54–56,2826–2836,15331–15337).
pub const STOPPED_LIST_BULLET: [f32; 2] = disc_marker(BODY.size * MONO_ASCENT_EM);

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
/// Home’s folded readiness receipt, shell.css:6488–6496.
pub const HOME_ACCOUNTS_NOTE: TextStyle = TextStyle::new(11.0, 400.0).mono().lh(11.0 * 1.55);
/// First Launch’s discovery receipt, shell.css:5767–5781.
pub const HOME_DISCOVERY_CLAIM: TextStyle = TextStyle::new(13.0, 400.0).mono().lh(13.0 * 1.7);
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
/// `.lc-ledgerfail__label` (shell.css:18122 at 3f8b2e0b2): the mono label token (10.5px) and 0.14em letter spacing.
pub const LEDGER_FAILURE_LABEL: TextStyle = TextStyle::new(10.5, 400.0).mono().tracking(10.5 * 0.14);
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

/// Team and its New teammate card share the softer 500 name (shell.css:12181–12185 at 3f8b2e0b2).
pub const ROSTER_NAME: TextStyle = TextStyle { weight: 500.0, ..TEAMMATE_NAME };
/// The CRT log uses monospace at 12.5px with the inherited prose line-height
/// (Electron 3f8b2e0b2, shell.css:19478–19492).
pub const BOOT_TERMINAL: TextStyle = TextStyle::new(12.5, 400.0).mono().lh(12.5 * LEADING);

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

// User-interface text sizes, grouped by the role of each drawn element.
/// Account receipt code. See Electron shell.css:25424 (c39072cb9).
pub const ACCOUNT_RECEIPT_CODE_PX: f32 = 15.0;
/// Activity command preview.
pub const ACTIVITY_COMMAND_PREVIEW_PX: f32 = 11.5;
/// Approval patch caption.
pub const APPROVAL_PATCH_CAPTION_PX: f32 = 11.0;
/// Approval patch language.
pub const APPROVAL_PATCH_LANGUAGE_PX: f32 = 10.5;
/// Board conversation title.
pub const BOARD_CONVERSATION_TITLE_PX: f32 = 13.5;
/// Centered empty Board title (shell.css:11587–11593).
pub const BOARD_EMPTY_TITLE: TextStyle = TextStyle::new(15.0, 600.0).lh(15.0 * LEADING).tracking(-0.01 * 15.0);
/// Board screen meta.
pub const BOARD_SCREEN_META_PX: f32 = 13.0;
/// Board screen title.
pub const BOARD_SCREEN_TITLE_PX: f32 = 20.0;
/// When a conversation was last written, on its row (shell.css:11776 `.lc-missionrow__when`).
pub const MISSIONS_WHEN_PX: f32 = 11.0;
pub const MISSIONS_WHEN: TextStyle = TextStyle::new(MISSIONS_WHEN_PX, 400.0).mono();
/// `.lc-boardwait__command` (shell.css:12121): `--lc-text-mono-caption` / 1.5 in the code face.
pub const BOARD_COMMAND: TextStyle = SIDEBAR_MONO_CAPTION.lh(11.5 * 1.5);
/// A conversation's model on its row, in the interface's face (shell.css:26081 `.lc-missionrow__route`).
pub const MISSIONS_ROUTE_PX: f32 = 12.5;
pub const MISSIONS_ROUTE: TextStyle = TextStyle::new(MISSIONS_ROUTE_PX, 400.0);
/// A Conversations row's words at a token's size, on the page's own leading.
pub fn missions_words(px: f32) -> TextStyle {
    TextStyle::new(px, 400.0).lh(px * LEADING)
}
/// Changes commit meta.
pub const CHANGES_COMMIT_META_PX: f32 = 11.0;
/// Changes folder order.
pub const CHANGES_FOLDER_ORDER_PX: f32 = 11.0;
/// Changes folder path.
pub const CHANGES_FOLDER_PATH_PX: f32 = 11.0;
/// Changes group label.
pub const CHANGES_GROUP_LABEL_PX: f32 = 12.0;
/// Change version label.
pub const CHANGE_VERSION_LABEL_PX: f32 = 11.0;
/// Chat pairing code. See Electron shell.css:24760 (c39072cb9).
pub const CHAT_PAIRING_CODE_PX: f32 = 22.0;
/// Command palette search.
pub const COMMAND_PALETTE_SEARCH_PX: f32 = 14.0;
/// Commit target label.
pub const COMMIT_TARGET_LABEL_PX: f32 = 14.0;
/// Compare chart annotation.
pub const COMPARE_CHART_ANNOTATION_PX: f32 = 11.0;
/// Compare chart label.
pub const COMPARE_CHART_LABEL_PX: f32 = 12.0;
/// Compare chart tick.
pub const COMPARE_CHART_TICK_PX: f32 = 11.0;
/// Compare column name.
pub const COMPARE_COLUMN_NAME_PX: f32 = 13.5;
/// Compare judge badge.
pub const COMPARE_JUDGE_BADGE_PX: f32 = 11.0;
/// Control tag. See Electron shell.css:16142–16150 (c39072cb9).
pub const CONTROL_TAG_PX: f32 = 11.0;
/// The exceptional first-launch runtime status (shell.css:6411–6417).
pub const RUNTIME_INSTALL_TAG: TextStyle = TextStyle::new(10.0, 400.0).mono().lh(10.0 * LEADING).tracking(1.0);
/// Dialog frame title. See Electron shell.css:10738–10744 (c39072cb9).
pub const DIALOG_FRAME_TITLE_PX: f32 = 15.0;
/// Github pairing code.
pub const GITHUB_PAIRING_CODE_PX: f32 = 16.0;
/// Home starter label.
pub const HOME_STARTER_LABEL: TextStyle = TextStyle::new(13.5, 500.0); // shell.css:24–30,6594–6598; tokens.css text-body.
/// Keyboard sheet cap. See Electron shell.css:25270–25285 (c39072cb9).
pub const KEYBOARD_SHEET_CAP_PX: f32 = 11.5;
/// Look picker option.
pub const LOOK_PICKER_OPTION_PX: f32 = 12.0;
/// Look small.
pub const LOOK_SMALL_PX: f32 = 11.5;
/// Look small strong.
pub const LOOK_SMALL_STRONG_PX: f32 = 11.5;
/// People dialog block note.
pub const PEOPLE_DIALOG_BLOCK_NOTE_PX: f32 = 12.5;
/// People dialog block title.
pub const PEOPLE_DIALOG_BLOCK_TITLE_PX: f32 = 13.0;
/// People dialog title.
pub const PEOPLE_DIALOG_TITLE_PX: f32 = 15.0;
/// People memory meta.
pub const PEOPLE_MEMORY_META_PX: f32 = 12.0;
/// Phone settings label.
pub const PHONE_SETTINGS_LABEL_PX: f32 = 13.0;
/// Phone settings note.
pub const PHONE_SETTINGS_NOTE_PX: f32 = 12.0;
/// Plan card title. See Electron shell.css:9888–9898 (c39072cb9).
pub const PLAN_CARD_TITLE_PX: f32 = 11.5;
/// Plan count separator. See Electron shell.css:9888–9898 (c39072cb9).
pub const PLAN_COUNT_SEPARATOR_PX: f32 = 11.5;
/// Plan done count. See Electron shell.css:9888–9898 (c39072cb9).
pub const PLAN_DONE_COUNT_PX: f32 = 11.5;
/// Plan step words. See Electron shell.css:9923–9930 (c39072cb9).
pub const PLAN_STEP_WORDS_PX: f32 = 13.0;
/// Plan unreached count. See Electron shell.css:9888–9898 (c39072cb9).
pub const PLAN_UNREACHED_COUNT_PX: f32 = 11.5;
/// Rail face badge.
pub const RAIL_FACE_BADGE_PX: f32 = 9.5;
/// Rail flyout conversation age.
pub const RAIL_FLYOUT_CONVERSATION_AGE_PX: f32 = 10.5;
/// Rail flyout conversation badge.
pub const RAIL_FLYOUT_CONVERSATION_BADGE_PX: f32 = 10.5;
/// Rail flyout conversation.
pub const RAIL_FLYOUT_CONVERSATION_PX: f32 = 13.0;
/// Rail flyout count.
pub const RAIL_FLYOUT_COUNT_PX: f32 = 10.5;
/// Rail flyout empty.
pub const RAIL_FLYOUT_EMPTY_PX: f32 = 13.0;
/// Rail flyout name.
pub const RAIL_FLYOUT_NAME_PX: f32 = 14.5;
/// Rail flyout notice.
pub const RAIL_FLYOUT_NOTICE_PX: f32 = 13.0;
/// Rail flyout route.
pub const RAIL_FLYOUT_ROUTE_PX: f32 = 10.5;
/// Usage heatmap month labels and legend, `.lc-heat__months` / legend (shell.css:24196, 24271).
pub const USAGE_HEAT_MONTH_PX: f32 = 10.5;
/// Usage heatmap weekday labels, `.lc-heat__weekdays` (shell.css:24217).
pub const USAGE_HEAT_WEEKDAY_PX: f32 = 10.0;
/// Rail flyout status.
pub const RAIL_FLYOUT_STATUS_PX: f32 = 13.0;
/// Rail window menu label.
pub const RAIL_WINDOW_MENU_LABEL_PX: f32 = 13.0;
/// Review file path.
pub const REVIEW_FILE_PATH_PX: f32 = 12.0;
/// Room title.
pub const ROOM_TITLE_PX: f32 = 16.0;
/// The evidence list and status chip line height (shell.css:8235–8242,25109 at 3f8b2e0b2).
pub const SCOUT_CARD_LIST_LEADING: f32 = 1.5;
/// Scout card detail.
pub const SCOUT_CARD_DETAIL_PX: f32 = 12.5;
/// Scout card error.
pub const SCOUT_CARD_ERROR_PX: f32 = 12.0;
/// Scout card kind, text-control in the UI face (shell.css:7089, tokens.css:544).
pub const SCOUT_CARD_KIND: TextStyle = TextStyle::new(14.0, 600.0).lh(14.0 * LEADING);
/// Scout card quote.
pub const SCOUT_CARD_QUOTE_PX: f32 = 12.0;
/// Scout card reading.
pub const SCOUT_CARD_READING_PX: f32 = 12.0;
/// Scout card review.
pub const SCOUT_CARD_REVIEW_PX: f32 = 12.5;
/// Scout card byline in the chosen code face (ScoutCards.tsx:117, shell.css:7090 and tokens.css:565).
pub const SCOUT_CARD_STAMP: TextStyle = TextStyle::new(11.5, 400.0).lh(11.5 * LEADING).mono();
/// Scout draft editor.
pub const SCOUT_DRAFT_EDITOR_PX: f32 = 12.5;
/// Scout draft text.
pub const SCOUT_DRAFT_TEXT_PX: f32 = 12.5;
/// Scout draft title.
pub const SCOUT_DRAFT_TITLE_PX: f32 = 11.5;
/// Scout fix files.
pub const SCOUT_FIX_FILES_PX: f32 = 11.5;
/// Scout fix title.
pub const SCOUT_FIX_TITLE_PX: f32 = 12.5;
/// Scout inbox heading.
pub const SCOUT_INBOX_HEADING_PX: f32 = 12.0;
/// Scout invite error.
pub const SCOUT_INVITE_ERROR_PX: f32 = 12.5;
/// Scout invite lede.
pub const SCOUT_INVITE_LEDE_PX: f32 = 13.0;
/// Scout invite model.
pub const SCOUT_INVITE_MODEL_PX: f32 = 12.5;
/// Scout invite name.
pub const SCOUT_INVITE_NAME_PX: f32 = 14.0;
/// Scout invite role.
pub const SCOUT_INVITE_ROLE_PX: f32 = 12.5;
/// Scout invite route.
pub const SCOUT_INVITE_ROUTE_PX: f32 = 12.0;
/// Scout invite title.
pub const SCOUT_INVITE_TITLE_PX: f32 = 16.0;
/// Scout model note.
pub const SCOUT_MODEL_NOTE_PX: f32 = 12.5;
/// Keep the existing Scout receipt size and default leading (ScoutCards.tsx:190–198).
pub const SCOUT_MODEL_NOTE: TextStyle = TextStyle::new(SCOUT_MODEL_NOTE_PX, 400.0);
/// Scout post error.
pub const SCOUT_POST_ERROR_PX: f32 = 12.0;
/// Scout post receipt.
pub const SCOUT_POST_RECEIPT_PX: f32 = 12.0;
/// Scout post text.
pub const SCOUT_POST_TEXT_PX: f32 = 12.5;
/// Scout settings note label.
pub const SCOUT_SETTINGS_NOTE_LABEL_PX: f32 = 12.0;
/// Scout watch status.
pub const SCOUT_WATCH_STATUS_PX: f32 = 12.5;
/// Settings box heading. See Electron shell.css:25816–25821 (c39072cb9).
pub const SETTINGS_BOX_HEADING_PX: f32 = 13.0;
/// Settings note. See Electron shell.css:25824–25831 (c39072cb9).
pub const SETTINGS_NOTE_PX: f32 = 12.0;
/// Sidebar conversation name. See Electron shell.css:20107–20115 (c39072cb9).
pub const SIDEBAR_CONVERSATION_NAME_PX: f32 = 14.0;
/// Sidebar list more.
pub const SIDEBAR_LIST_MORE_PX: f32 = 11.5;
/// Sidebar needs you.
pub const SIDEBAR_NEEDS_YOU_PX: f32 = 11.5;
/// Sidebar room name.
pub const SIDEBAR_ROOM_NAME_PX: f32 = 14.0;
/// Sidebar search.
pub const SIDEBAR_SEARCH_PX: f32 = 13.0;
/// Working shimmer.
pub const WORKING_SHIMMER_PX: f32 = 14.0;
/// WorkingSpark: shell.css:21799–21800, tokens.css:472 (symbol stack, line-height: 1).
pub const WORKING_SPARK_GLYPH_PX: f32 = 13.0;
pub const WORKING_SPARK: TextStyle = TextStyle::new(WORKING_SPARK_GLYPH_PX, 400.0)
    .lh(WORKING_SPARK_GLYPH_PX)
    .family(rune::Family::Named("Segoe UI Symbol, Apple Symbols, Noto Sans Symbols 2, DejaVu Sans, sans-serif"));

/// Native math renderer sizes, retained for display and inline layout respectively.
pub const DISPLAY_MATH_PX: f32 = 22.0;
pub const INLINE_MATH_PX: f32 = 16.0;
/// Electron shell.css:92–117 (.lc-runstate / .lc-needsyou), tokens.css:551 (--lc-text-mono-caption).
pub const TITLE_RUN_STATE_PX: f32 = 11.5;
pub const TITLE_RUN_STATE: TextStyle = TextStyle::new(TITLE_RUN_STATE_PX, 400.0).mono();
/// Code Buddy, the floating companion (buddy_view.rs). Rust-only: no Electron surface, so these keep its drawn values.
pub const BUDDY_PILL_WORDS: TextStyle = TextStyle::new(14.0, 500.0);
pub const BUDDY_PILL_NAME: TextStyle = TextStyle::new(14.0, 600.0);
pub const BUDDY_PILL_OPEN: TextStyle = TextStyle::new(13.0, 600.0);
pub const BUDDY_ASK_MONO: TextStyle = TextStyle::new(12.5, 450.0).mono();
/// A buddy drawn in characters: 7.2 points a character, thirteen across the pet.
pub const BUDDY_ASCII: TextStyle = TextStyle::new(12.0, 600.0).mono();
pub const BUDDY_ROW_NAME: TextStyle = TextStyle::new(13.0, 600.0);

/// Compare's mono record label: shell.css:14524–14530 and tokens.css:566 at Electron 3f8b2e0b2.
pub const COMPARE_RECORD_LABEL: TextStyle = TextStyle::new(10.5, 400.0).mono().lh(10.5 * LEADING).tracking(10.5 * 0.06);
/// The CLI inventory path inherits Geist Mono at 10.5px (Electron shell.css:3008–3017).
pub const CLI_ARTIFACT_PATH: TextStyle = AWAY_LINE.lh(AWAY_LINE.size * LEADING);
/// Benchmark's state alongside a run: shell.css:14864–14866 and tokens.css:565.
pub const BENCHMARK_RUN_STATE: TextStyle = SIDEBAR_MONO_CAPTION.lh(11.5 * LEADING);

/// Benchmark invitation: description at line-height 1.5 (Electron shell.css:14733–14738).
pub const BENCHMARK_LEAD: TextStyle = BODY.lh(13.0 * 1.5);

/// The reason below a judge's verdict (Electron shell.css:14686–14692).
pub const COMPARE_VERDICT_WHY: TextStyle = LABEL.lh(12.0 * 1.4);

/// The kept status at the comparison's foot (shell.css:15149–15155; tokens.css:565,570).
pub const COMPARE_KEPT_NOTE: TextStyle = SIDEBAR_MONO_CAPTION.lh(11.5 * LEADING);


// shell.css:23692,23705 (.lc-call__line / .lc-call__who).
pub const VOICE_CALL_LINE: TextStyle = TextStyle::new(13.0, 400.0).lh(13.0 * 1.45);
pub const VOICE_CALL_SPEAKER: TextStyle = TextStyle::new(12.0, 600.0);

/// shell.css:10729–10735: dialog title, in the UI face at 15px/600.
pub const WHATS_NEW_TITLE: TextStyle = TextStyle::new(DIALOG_FRAME_TITLE_PX, 600.0).lh(DIALOG_FRAME_TITLE_PX * LEADING);

/// shell.css:25743–25749: the Settings pane overrides the description token.
pub const WHATS_NEW_NOTE: TextStyle = TextStyle::new(SETTINGS_NOTE_PX, 400.0).lh(SETTINGS_NOTE_PX * 1.42);
