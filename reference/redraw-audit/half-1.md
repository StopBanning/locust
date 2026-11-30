# Redraw audit, half 1: Electron (main 3f8b2e0b2) vs Rust (apps/native, opus 064ffa4e7)

SUMMARY (29 Nov 2026, written after all 89 components on half-1.txt)

**Counts: 5 MATCHES, 78 DIFFERS, 6 MISSING** (593 difference rows; 32 of them marked "needs a picture").
- MATCHES: main.tsx, ChatGlyphs, CommandText, DiffNotes, ArmedButton.
- MISSING in Rust: BootScreen (only a text stand-in, reached from a picture scene), AttachedImage, ChatCommands, CloudComputers, CloudSetupDialog, MetalSend (the plain send button stands in).
- Icon has every glyph identical (55 of 55, checked mechanically); its one row is about the default colour.

**The 15 worst differences** (what a person meets most, or loses a feature or a safeguard):
1. **App: Memory is not its own screen.** Rust folds it into a "Teammates & Memory" page with a title, Close and a tab row (Teammates / Memory / Saved approvals) that Electron does not have. Ctrl 5 opens Team on the Memory tab.
2. **App: Changes is a page in Rust and takes the conversation's place.** In Electron it is a viewer that opens beside the conversation (clamp 520-900 px).
3. **NewTeammateDialog: a card on the Team page, not a dialog.** No scrim, close × or "lives on this machine". The **Role cards are a free text box**. **Connectors, Own browser sign-ins, Voice and Pets are missing**, the opening note is missing, and Rust adds an Account row of its own.
4. **CompareView: each answer is one plain string, newest turn only.** Electron draws every turn with ThreadItems: markdown, steps, tool cards, approvals and the page it made running in the cell, each question in a bubble.
5. **CompareView: missing features.** No Copy or Focus tools on a column, no YOUR RECORD table, and the **judge's model cannot be chosen** (Rust never writes `judge_picks`). Keep is lime, not the primary button, and the feet sit inside the column boxes instead of in a fixed row below the scroll.
6. **Composer: the chat mode menu has no Cloud computer and no Background**, and its wording differs. The **folder menu is cut to one row** (no recent folders, no "Choose a folder…").
7. **Home (FirstLaunch): the expanded accounts list is Settings › AI agents drawn on Home.** It has the heading "AI agents & accounts", one column of rows with pill tags, and the Settings extras. Electron shows a "Connected accounts" panel in two columns, each cell with a dot, a runtime mark, the name, the need and one quiet action. The folder strip is a column and never amber. The folded line has no usage chip or line.
8. **HomeTeam: the cards are redrawn.** Fixed 246 px cards in a wrapping row instead of a 3-column grid. Rust splits the team into Board sections. There is no hover and no chevron, live and waiting cards are not marked, and the state is a bare word instead of a pill.
9. **App header: a different band.** It is 88 high with 28 on top instead of 60. The runtime moves down to the second line, the face is 36 instead of 40, the name is 15/600 instead of 14.5/500, and the issue chip is missing.
10. **HomeCover and BootScreen: the machine is flat.** No glass gradient or bezel shadow; the bots don't hop, glance or answer the pointer; the z's are one string. The boot screen's CRT is not drawn at all, and Rust adds controls to it.
11. **AutomationsScreen: Remove does not ask.** Electron's Remove is an ArmedButton that asks "Remove for good?" first. A routine also reads as a stack of boxes instead of one card of one-line rows, its schedule chip is missing, and its icon buttons became words.
12. **MemoryScreen: sections are missing.** "Remember something" and "Other folders" are missing, a memory is edited in the one box at the top instead of in its row, the screen header band is missing, and the section order differs.
13. **BrowserPanel: missing pieces.** The live activity strip and the "Click a part of the page to ask about it" pointing hint are missing, and the address bar has words instead of icon buttons. Rust adds "Forget sign-ins" and a temporary-sign-ins line, and the order of the bands differs.
14. **CommandPalette: different actions and no hints.** No keycaps or hint words on the right, a "Command palette" title Electron lacks, and no hover.
15. **Cards drawn as boxes, systemic.** Electron draws CancellationCard, EditCheckCard, InstructionsCard, KeyCard, KeychainNote, CheckFixLine, ExchangeStrip, the KeptInstructions strip, the GitHub card, and the CompareView judge, ask and record blocks as unboxed notes: a 2 px left rule, or a hairline band. Rust draws each as a filled, bordered, rounded box. The same goes the other way for MemoryCard and DocumentChange, which Electron draws as cards and Rust as bars. **Buttons** follow the same pattern: in many places Rust uses lime `Tone::Active` or a home-made `button()` where Electron uses the ivory `.lc-primarybutton` or `.lc-ghostbutton` (GitHubAccount, KeptInstructions, CompareView, CompareBenchmark, NewTeammateDialog).

Close behind: BesideConversation is not a Thread; CloudTurn has no change card; ChangesPanel puts its files on top instead of in a 190 px side column; CommitChanges is a band instead of a popover; DiffView does not use the diff colour tokens or the mono 11.5 type; MetalSend's four settings are kept but draw nothing.

**What could not be checked:**
- TitleBar, Sidebar, Thread, ThreadItems, RailFlyout and the Settings screens are not on this list (they are half 2's).
- ActivityCard was only partly compared. HomeTeam's tight-spacing rules were not traced.
- ColouredCode's paints and the rune_kit IconButton size live outside this tree.
- 32 rows need a picture: glass and gradient looks, the Bot painter, the metal, real heights, colours that depend on the window glass. **No scene was rendered for this audit.** Every row comes from reading the code on both sides.
- From AddConnector on, Rust was read from an extract of 064ffa4e7 (`r064/`), because the opus worktree has moved on to ad2f4476f. Line numbers are 064ffa4e7's.

Method: read both sides' code. Electron paths are `apps/desktop/src/renderer/src/...` at 3f8b2e0b2 (copies in `el/`); Rust paths are
`apps/native/src/...` in ~/work/locust-wt/opus. Words were checked with `tools/w <Component>` (every visible string in
the TSX, searched for anywhere in apps/native/src and apps/native/core, test files left out); layout, size, colour and state were compared by hand.
Token colours: Rust compiles in the worktree's own `tokens.css`, and every `--lc-*` value in it matches main's. The only
difference is that main adds a Paper Mono `@font-face` and a `data-codefont` rule. So colour rows are about which token is used, not about what a token's value is.

Restart (29 Nov, evening): the worktree had moved on to ad2f4476f, so components from AddConnector on were read from an extract of 064ffa4e7 at `r064/apps/native/...` (same commit, same line numbers as the brief).

Row format: | component | what differs | Electron | Rust | kind | how sure |

## App.tsx: DIFFERS (17 rows)

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| App | **Memory is not its own screen.** Electron has a Memory screen (`screen === 'memory'`, Ctrl 5). Rust draws Memory as the second tab of one "Teammates & Memory" page, so Ctrl 5 opens Team with the Memory tab chosen | App.tsx:9609 `<MemoryScreen>`; App.tsx:4208 | ui/people_panel.rs:665-707, 873; main.rs:2212-2216 | layout | sure |
| App | **Rust adds a page title, a Close button and a tab row** ("Teammates & Memory", Close, then buttons Teammates / Memory / Saved approvals) above Team and Memory. Electron has no tab row: the sidebar picks the screen. Saved approvals is a third tab in Rust | App.tsx:9573-9640 (each screen bare inside `.lc-workroom`) | ui/people_panel.rs:671-707 | extra | sure |
| App | **Changes is a page in Rust.** It takes the conversation's place (Page::Changes comes first in `page_shown`). In Electron, Changes is a viewer that opens beside the conversation: `.lc-shell.has-viewer.has-changes`, `--lc-viewer-width: clamp(520px, 42vw, 900px)` | App.tsx:9371; shell.css:7885 | main.rs:3124; ui/pages.rs:12 | layout | sure |
| App | Conversation header height: Electron's `.lc-workroom__header` is `height:60px` under the 38px title bar. Rust's is `h(88)` with `pt(28)`, so the header row sits 28px lower and the band is 28px taller | shell.css:569 | ui/thread_view.rs:1072-1075 | size | sure (needs a picture to see how it reads) |
| App | Header side padding: `padding:0 20px` in Electron, `px(24)` in Rust | shell.css:569 | ui/thread_view.rs:1074 | size | sure |
| App | Header ground: Electron fills it with `--lc-bg-chrome` (#16191a dark / #efeeea light). The Rust row sets no fill, so it shows the pane ground | shell.css:569 | ui/thread_view.rs:1071-1080 | colour | likely (needs a picture: glass ground may differ) |
| App | Header face: Electron draws `BOT_SIZE.workroomHeader` = 40, Rust 36 (an owned conversation's 32 ghost matches) | App.tsx:10169; botSizes.ts:23 | ui/thread_view.rs:1088 | size | sure |
| App | Header name: Electron `--lc-text-teammate-name` 14.5px, weight **500**; Rust 15px, weight **600** | shell.css:627 | ui/thread_view.rs:1099 | size | sure |
| App | Role text: Electron `--lc-text-description` 13px; Rust 12.5px | shell.css:644 | ui/thread_view.rs:1102 | size | sure |
| App | **Where the runtime sits.** Electron line 1 reads `Name  Role · [mark] Runtime`, and line 2 is the model · phase · cost. Rust line 1 is `Name  Role`, and line 2 is `[mark] Runtime · model · phase · cost`, so the runtime has moved down a line | App.tsx:10183-10194 | ui/thread_view.rs:1104-1143 | layout | sure |
| App | Line under the name: Electron 13px (`--lc-text-description`), Rust 12px, with an 11px runtime mark where Electron's is 12 | shell.css:658; App.tsx:10190 | ui/thread_view.rs:1107, 1139 | size | sure |
| App | Phase words: Electron says `New conversation` before the first receipt, `Not started · <phase>` for a failed start, and the real phase (`cancelled`, `interrupted`…). Rust only says running, step, failed or completed, and has no "New conversation" or "Not started" | App.tsx:10198-10206, 10240-10246 | ui/thread_view.rs:1121-1127 | words / state | sure |
| App | "Your model" in place of the runtime for a model of your own is missing in Rust; it always says the runtime name | App.tsx:10186 | ui/thread_view.rs:1130 | words | likely |
| App | The issue chip (`#123`, `.lc-issuechip`, opens the GitHub issue) at the head of the header actions is missing in Rust | App.tsx:10335 | ui/thread_view.rs:214-225 (no issue chip) | missing | sure |
| App | Gap between header actions: `--lc-space-3` = 6px in Electron, 4px in Rust. The `.lc-headicon` is 30x30 with a 7px radius; Rust uses rune_kit `IconButton` Ghost, whose size is not in this tree | shell.css:15847, 15856 | ui/thread_view.rs:215; look/controls.rs:289 | size | gap sure; icon size needs a picture |
| App | **The comparison strip is cut down.** Electron's `.lc-compared` bar under the header says "This answer is one column of a comparison you have not kept an answer from yet." / "You tried N setups on X and kept Y." / "Compared with A and B." plus whether its changes came in, then the Open button. Rust has only a bare "Open the comparison" button inside the message list | App.tsx:10482-10510 | ui/messages.rs:186-193 | missing / words | sure |
| App | Error and notice sentences: about 100 of App.tsx's visible sentences (counting apps/native/core as well) are in no Rust file (for example "Stopped before it was sent. Your message is back in the box.", "Not sent: this conversation is still answering…", "Routine imported. It has no schedule and has not run.", "No AI agent can start yet…", "Open/Close the Activity panel", "Back to Benchmarks" (Rust: "Back to benchmark")). Some will be paths Rust doesn't have (IPC "Locust is not ready" errors); the full list is in `tools/words.py el/App.tsx` output | App.tsx (lines listed by the tool) | (none found) | words | sure the words are missing; which ones matter needs judging |

Not compared here (not on this list): TitleBar, Sidebar, Thread and the screens App routes to (MissionsScreen, TeammatesScreen, RoomScreen, SettingsScreen). Rust also adds Page::Boot and Page::Compare as pages; Electron draws Compare in place of the thread inside the workroom, so the two agree that Compare takes the column.

## components/Composer.tsx: DIFFERS (15 rows)

The box agrees: Electron's final `.lc-composer__box` (shell.css:25261) is a three-column grid, `+` | textarea | voice and send, with 8px padding, a 12px gap, radius 20 and `--lc-chat-bg`, the hairline on hover and the focus edge plus 3px glow. Rust `composer_box` (look/controls.rs:447) is the same, with a 40px send circle and 14/16 text. The differences are in the row under the box and in the menus.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| Composer | **The chat mode menu is missing three choices.** Electron offers Direct / Compare / Blind / Cloud / **Cloud computer** / **Background**, the last two when the route allows them. Rust has Direct, Compare, Blind and Cloud only; there is no Cloud computer and no Background mode anywhere | Composer.tsx:504-516, 2430 | ui/compare_view.rs:2330-2420 | missing | sure |
| Composer | Chat mode menu wording: Electron "Chat with one model at a time" / "Two or three models of your choice, side by side" / "Compare with the names hidden until you keep one". Rust "One model answers." / "Two or three models answer side by side." / "Names stay hidden until you keep one." The menu's name is "Direct or compare" in Electron and "Comparison mode" in Rust | Composer.tsx:505-507, 2428 | ui/compare_view.rs:2336-2348 | words | sure |
| Composer | Chat mode menu rows: Electron puts a 15px icon at the left of each row (message, columns, eye-off, cloud, server, clock) and a check at the right. Rust has the check but no row icons | Composer.tsx:2480 | ui/compare_view.rs:2354-2361 | missing | sure |
| Composer | Menu box (every composer menu): Electron `.lc-menu` is **306px** wide with no inner padding, and its items are `padding:10px 12px`, square, `gap:8px`, hover `--lc-hover-surface-strong`. Rust's are 280 (mode) or 260 (folder) wide with `padding(4)`, and items are `py 7 px 10`, radius 7, hover `--lc-bg-selected` | shell.css:13389, 13402, 13416 | ui/compare_view.rs:2343-2368; ui/reference_chips.rs:100-121 | size / colour | sure |
| Composer | **The folder menu is cut down to one row.** Electron's folder chip menu ("Work in folder") lists "Add a reference..." (with the line "Read another folder or GitHub repository"), then up to 8 recent folders (name plus mono path, a check on the current one), then "Choose a folder...". Rust has only "Add a reference…" with the line "Read another folder", and no folder list and no Choose a folder | Composer.tsx:2650-2689 | ui/reference_chips.rs:94-121 | missing / words | sure |
| Composer | Chips under the box: Electron `.lc-composer__under .lc-control` is `min-height:26px; padding:2px 6px; radius 6px; colour --lc-text-muted`, hover `--lc-chip-bg-hover` and `--lc-text-secondary`, at 14px (`--lc-text-control`). The Rust `composer_chip` is `py 4 px 6`, radius 7, words in `--lc-text-secondary` at **13px**, hover `--lc-hover-surface`, so the chips read one step brighter and 1px smaller (the model chip is 14) | shell.css:25141-25160, 9095 | look/controls.rs:328-341 | colour / size | sure |
| Composer | Spacing of the row under the box: Electron is two groups, `justify-content:space-between`, an 8px gap between them and **2px inside each group**, `padding:4px 8px 0`. Rust is one row with a **10px** gap between every chip, `px 6` | shell.css:25125-25140 | ui/thread_view.rs:982-995 | size | sure |
| Composer | Column padding: Electron `.lc-composer` is `12px 16px 16px`. Rust's `composer-column` is `px 24, pb 24`, with an 8px gap between the rows stacked above the box | shell.css:8624 | ui/thread_view.rs:447 | size | sure |
| Composer | The mode-chip glyph tint: Electron's chip and icon take the muted colour of `.lc-composer__under`. Rust tints the chat mode glyph `--lc-text-secondary` | shell.css:25141 | ui/compare_view.rs:2304 | colour | likely |
| Composer | The send press: Electron `.lc-send:active { transform: scale(0.94) }`, Rust `press_scale(0.96)` | shell.css:8858 | look/controls.rs:~440 | state | sure (small) |
| Composer | The queued strip: Electron's button says **"Send here"** when the queued message was typed at another conversation. Rust always says "Send now". Electron's Discard is named "Discard the queued message" for a screen reader | Composer.tsx:1950, 1974 | composer/mod.rs:47-51 | words | sure |
| Composer | Placeholders Rust lacks: "Say what Claude should keep working on…" (Background), "Describe a task for your cloud computer…" (Cloud computer), "Ask a follow-up…" / "Ask both…" / "Ask all N…" while asking a comparison's columns (Rust has "Ask a follow-up to all columns…" in the compare view only), and command mode's "A command in this folder…" (Rust: "Type a command") | Composer.tsx:1153, 2238 | ui/composer_wiring.rs:192; ui/thread_view.rs:229-233 | words | sure |
| Composer | The model picker's per-slot controls in a comparison: Electron names each "Model A: …" / "Effort for model A: …" and has "How hard <model> thinks". Rust's labels differ or are absent | Composer.tsx:2813-2848 | ui/compare_view.rs (composer_picks_row) | words | likely (needs a picture) |
| Composer | The tagged-teammate chips: Electron's "Tag <name>: they are sent this message too" and "Untag <name>" titles are not in Rust (Rust uses `teammate_detail` "<role>: sent this message too") | Composer.tsx:2053, 2154 | composer/mod.rs:43; ui/thread_view.rs:~930 | words | likely |
| Composer | Attachments: the tile's "N files attached" label, the diff-notes tile's "— they go with your next message. Click to remove them all." and "Remove …" are missing in Rust | Composer.tsx:2175-2182 | ui/diff_notes_ui.rs | words | likely |


## components/HomeCover.tsx: DIFFERS (7 rows)

The geometry is a faithful port: core/src/home_cover.rs has the same canvas (960x254), machine box (200,86,560,162), cast (wren ghost floating, atlas prompt blue, sable critter clay asleep, same x/y), FACE 96, grow/floor/home-scale 0.9, claim at max(10.5, 13k) mono 0.16em capitals in `--lc-boot-ink-muted`, the claim stepping aside when it does not fit, the wake-within 1.6 widths and the 4 s doze. Every word matches. The differences are in the drawing of the parts and in what the bots do.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| HomeCover | **The glass is flat.** Electron fills it with a radial gradient (`--lc-boot-screen-hot` 0%, `-mid` 58%, `-cold` 100%, centred at 50% 40%) and adds an inner 1px `--lc-boot-glow-soft` ring and an inner 14px cold shadow. Rust fills it with `boot-screen-mid` alone, with no inner ring or shadow | shell.css:5112 `.lc-cover__glass` | ui/home_panel.rs:896-901 | colour | sure (needs a picture to judge how much it shows) |
| HomeCover | **The bezel is flat and has no shadow.** Electron's `.lc-cover__machine` is `linear-gradient(170deg, --lc-boot-bezel-hi 8%, --lc-boot-bezel-lo 100%)` with `box-shadow: var(--lc-shadow-window)`. Rust fills `boot-bezel-hi` and sets no shadow | shell.css:5102 | ui/home_panel.rs:922-930 | colour | sure |
| HomeCover | **The sleeper's z's are one string.** Electron draws three separate `z`s at 12, 15 and 18px x k, each rising on its own 3.6 s path, 1.2 s apart (`lcCoverZzz`), placed `right:-4%; top:6%`, with a 6k glow (`text-shadow … hsla(192,100%,58%,.75)`). Rust draws the one text "z z z" at 0.18 of the bot's size, still in place, fading in and out on a 2.4 s loop, with no glow | shell.css:5183-5234 | ui/home_panel.rs:1011-1019 | state / size | sure |
| HomeCover | **The bots don't hop.** Electron passes `hop` on beats that have one (`beat.hop`). Rust sets `hop: false` (its comment says the rig's lift held for the whole beat) | HomeCover.tsx (Bot `hop={ready && awake && beat.hop === true}`) | ui/home_panel.rs:975-977 | behaviour | sure |
| HomeCover | **The bots don't glance at each other.** Electron turns a beat's `glance` (left / right, a touch down) into the Bot's `glance`. Rust ignores `beat.glance` (`lag_x/lag_y: 0`) | HomeCover.tsx `glanceOf` | ui/home_panel.rs:972-973 | behaviour | sure |
| HomeCover | **The bots ignore the pointer and clicks.** Electron's Bots are `interactive` (they follow a pointer that comes near and hop when clicked), and a click on the awake sleeper plays the PLEASED beat. Rust's bots are canvases with no pointer reading or press, and there is no pleased beat. Only the sleeper's wake-on-approach is ported | HomeCover.tsx (Bot `interactive`, `onClick … setPleasedAt`) | ui/home_panel.rs:996-1010 | missing / behaviour | sure |
| HomeCover | A resting cover (activity paused): Electron adds `.is-paused` to the card and `.is-resting` to each bot and the z's, which hold their motion. In Rust the z's and the float loop keep running whether or not the cover is resting | shell.css:5234; HomeCover.tsx `is-resting` | ui/home_panel.rs:992-1019 | state | likely |

## components/HomeTeam.tsx: DIFFERS (14 rows)

Rust: ui/home_panel.rs:1520-1660 (the cards), ui/scout_cards.rs:1434 (the Meet Scout tile). Every word is there. The card is redrawn rather than ported: sizes, the state pill, the grid, the hover and the chevron all differ.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| HomeTeam | **The heading is styled differently.** Electron (after the 0.862 rule, which made group labels sentence case in the interface font): "Your team" at 13px weight **600** in `--lc-text-secondary`, with the count 10px after it in `--lc-text-muted`. Rust: 14px weight **500** in `--lc-text-primary`, with the count in mono 8px after it, and `pt 10`. So the Rust heading is a size larger, a weight lighter and a shade brighter | shell.css:25913-25946 (`.lc-hometeam__head` in the group rule), 26060, 7305 | ui/home_panel.rs:1142-1152 | size / colour | sure |
| HomeTeam | New teammate button: Electron `lc-control lc-control--boxed lc-chipbutton` with a 13px plus icon. Rust `ghost_button("+  New teammate")`, a typed plus and a ghost (unboxed) button | HomeTeam.tsx:64-69 | ui/home_panel.rs:1520 | layout / colour | likely (needs a picture) |
| HomeTeam | **The grid.** Electron: a 3-column grid that fills the column (`repeat(3, minmax(0,1fr))`), one column under 600px, with a 6px gap (`--lc-space-3`). Rust: a wrapping row of fixed **246px** cards with a 10px gap, so the cards don't stretch to the column and the count per row changes with the width | shell.css:7333, 7293 | ui/home_panel.rs:1537, 1655-1657 | layout | sure |
| HomeTeam | **Rust splits the team into sections** ("Needs you", "Working", "Just finished", "Ready", each with its own heading and count) whenever anyone is not Ready. Electron's Home team is one grid. Those sections belong to Electron's Board, not to Home | HomeTeam.tsx:71 (one grid) | ui/home_panel.rs:1532-1536; team_board.rs:43 | extra / layout | sure |
| HomeTeam | Card box: Electron `min-height:76px; padding:12px 10px 12px 14px`, a grid with an auto column for the chevron. Rust `padding 12` on every side, with no minimum height | shell.css:7339 | ui/home_panel.rs:1610-1616 | size | sure |
| HomeTeam | **No hover, no chevron.** Electron's card on hover takes `--lc-hover-border` and a `--lc-hover-surface` wash, and a 13px chevron-right slides in at the right (`.lc-hometeam__go`, opacity 0 to 1, translateX -3 to 0), plus a 2px lime focus ring. The Rust card has no hover fill, no hover border and no chevron | shell.css:7394, 7579-7595, 7399 | ui/home_panel.rs:1610-1634 | missing / state | sure |
| HomeTeam | **Live and waiting cards are not marked.** Electron: `.is-live` gets the `--lc-border-strong` edge, and `.is-waiting` gets an amber edge (45% amber) and a 5% amber ground. Rust draws every card with `border-card` on `bg-raised` | shell.css:7519-7522 | ui/home_panel.rs:1614-1615 | state / colour | sure |
| HomeTeam | Name: Electron 14.5px (`--lc-text-teammate-name`) weight **600**. Rust 14px weight **500** | shell.css:7455 | ui/home_panel.rs:1604 | size | sure |
| HomeTeam | **The state word is a pill in Electron**: `padding:1px 8px; radius 999; 11px/16px weight 500`, on a tinted ground (live: `--lc-hover-surface-strong` with text-primary and a 6px green dot before it; amber/red: 14% tint). Rust draws the bare word at 11.5px in green, amber or red, with no pill, ground or dot | shell.css:7467-7498 | ui/home_panel.rs:1605-1608 | layout / colour | sure |
| HomeTeam | Role line: Electron 13px `--lc-text-secondary`, and what they wait on (`is-doing`) in `--lc-text-primary`. Rust 12.5px `--lc-text-muted`, and the doing line in `text-secondary`, one step dimmer each | shell.css:7528-7540 | ui/home_panel.rs:1625 | size / colour | sure |
| HomeTeam | **Rust adds a presence dot** (`teammate_presence`) before the role line. Electron's card has no dot: the face and the state pill say it | HomeTeam.tsx:96-100 | ui/home_panel.rs:1624 | extra | sure |
| HomeTeam | Route line: Electron 12px muted, with a free model's tag as plain muted "· Free" at 13px (the overrides at 25586/25593). Rust: the model at 11.5px, and "Free" as a pill (10.5px weight 500, `text-secondary` on `hover-surface`, radius 4) | shell.css:25961, 25586-25593 | ui/home_panel.rs:1569-1588 | size / layout | sure |
| HomeTeam | Look-now eye: Electron puts it inside the card's top-right corner (`position:absolute; top:6px; right:6px`, 22x22, radius 6, 13px eye, disabled at 50%). Rust puts it outside the card, to its right, with padding 6 and a 14px eye, so the card is narrower. The Meet Scout tile's Not now ✕ is beside the card in the same way (Electron: inside, 12px close) | shell.css:7357-7389 | ui/home_panel.rs:1636-1655; ui/scout_cards.rs:1477-1495 | layout | sure |
| HomeTeam | Meet Scout tile: Electron has a **dashed** border, a transparent ground and the eye in a 46px tile. Rust has a solid border on `bg-raised`, a bare 18px eye with no tile, the name at 14/500 and the lines at 12.5 and 11.5 | shell.css:7113-7118 | ui/scout_cards.rs:1435-1475 | layout / colour | sure |

Not checked: the tight-spacing rules (`.lc-empty.is-tight .lc-hometeam__card` min-height 66, and the max-height 860 media rule with padding 6/10/6/12). Rust's home fit is ported in core/src/home_cover.rs, but whether the cards shrink with it was not traced.

## ElsewhereApp.tsx: DIFFERS (4 rows)

Rust: ui/elsewhere_cover.rs. The words all match ("Locust is open in a browser", the sentence with and without the device, "Use Locust here").

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ElsewhereApp | **Rust boxes the words as a card.** Electron's `.lc-elsewhere__box` has no ground or border, just centred text on `--lc-bg-app`. Rust draws a 460px `raised` card with padding 24 and radius 12 | shell.css:25112 | ui/elsewhere_cover.rs:93-99 | layout / colour | sure |
| ElsewhereApp | **Not centred.** Electron centres the box in the window (`display:grid; place-items:center`) and centres its text (`text-align:center`, button `align-self:center`). The Rust column sets no centring, so the card sits at the top left inside the 32px padding, with left-aligned text and button | shell.css:25111-25115 | ui/elsewhere_cover.rs:84-92 | layout | likely (needs a picture) |
| ElsewhereApp | Title 20px weight 600 in Electron; Rust `type_::TITLE` is 13px/600. Body: Electron `--lc-text-body` 13.5px with 1.55 leading; Rust `type_::BODY` 13px. Gap 14 in Electron, 12 in Rust | shell.css:25113-25114 | ui/elsewhere_cover.rs:101-111; look/type_.rs:18,31 | size | sure |
| ElsewhereApp | Electron's whole cover drags the window (`-webkit-app-region: drag`, the box `no-drag`). There is no drag region on the Rust cover | shell.css:25111 | ui/elsewhere_cover.rs:84 | behaviour | likely |

## SplashApp.tsx: DIFFERS (1 row)

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| SplashApp | **No loading screen at launch in Rust.** Electron opens a loading window first (`?splash=1`, `.lc-splash` wrapping `<BootScreen tube="full">`), which tells main `splashDone()` once discovery has finished and the screen has dissolved. Rust has a `Page::Boot`, but the only thing that opens it is `open_boot`, and the only caller of that is the picture scene `boot_scene` (ui/home_panel.rs:2466-2469). A real launch never shows it. See BootScreen.tsx for the drawing | SplashApp.tsx:1-81; main.tsx:102 | main.rs:3073, 3123; ui/home_panel.rs:153, 2469 | missing / behaviour | sure |

## main.tsx: MATCHES

It has no screen of its own. It picks Splash / Elsewhere / App and marks Liquid Glass on the root (`data-look="liquid"`, `data-glass="windows"`). Rust makes the same three choices in main.rs and ui/window_glass.rs. The one string the word tool flagged is code, not a word on screen. (WindowFallback, the error screen it wraps App in, is not on this list.)

## organizationPolicy.tsx: DIFFERS (5 rows)

Rust: ui/settings_panel.rs:905-960 (the section), plus the "Set by your organization" notes in settings_panel.rs:553/677/694, people_panel.rs:1067 and phone_section.rs:1423.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| organizationPolicy | **The setting names are shorter in Rust:** "Maximum monthly limit" (Electron "…per teammate (USD)"), "Access from other AI apps" ("…, the locust command and editors"), "Terminal" ("Terminal panel"), "Browser" ("Browser panel"), "Accounts" ("Added agent accounts") | organizationPolicy.tsx:16-20 | ui/settings_panel.rs:931-943 | words | sure |
| organizationPolicy | Rust adds a "Chat apps" row that Electron's names table doesn't have. Electron shows any key it has no name for under its raw key. Rust shows only the 11 keys it knows and drops the rest | organizationPolicy.tsx:25-28 | ui/settings_panel.rs:938, 952-957 | extra / behaviour | sure |
| organizationPolicy | **Two sentences are missing:** "This policy sets no restrictions." (an empty policy) and "Your choices can be more restrictive. Policy changes take effect when Locust restarts." | organizationPolicy.tsx:31-32 | (none found) | missing / words | sure |
| organizationPolicy | A policy that can't be read: Electron keeps the normal heading and path, then the error as an amber note (`lc-settings__note lc-tone-amber`, role alert). Rust draws a box with a red border on `raised`, a **red** heading and the error in body text, without the path | organizationPolicy.tsx:25-27 | ui/settings_panel.rs:916-929 | colour / layout | sure |
| organizationPolicy | The list: Electron is a `<ul>` with each name in **bold** before its value. Rust draws plain lines "Name: value" in `secondary`, and the heading uses `type_::LABEL` (12px) where Electron uses `.lc-settings__heading` | organizationPolicy.tsx:29; | ui/settings_panel.rs:947-957 | layout / size | likely (the heading size needs the settings CSS) |

## Shared settings controls (apply to every settings component below)

These come up again and again, so they are written once here and not repeated in every component's rows. `.lc-input` is 34px high, `padding:0 11px`, radius 8 (`--lc-radius-button`), a 1px `--lc-border-card` edge on `--lc-bg-raised`, 14px (`--lc-text-control`), with the focus edge and a 3px glow. Rust's settings text fields (own_agents_section.rs:155-163, agent_accounts_card.rs:150-163, and others) are 32px high, `padding 6`, radius 6, on `bg-control` with **no border**, at 13px. `.lc-fieldlabel` is 13px weight **600** `--lc-text-secondary`; Rust's labels are `type_::LABEL` 12px 400 `text-muted`. `.lc-settingrows` puts rows in one bordered card (`--lc-border-card`, radius 10, `--lc-bg-raised`) with hairlines between rows, `min-height:44px`, `padding:8px 12px` and a hover wash; Rust lays settings rows out bare. `button()` (look/controls.rs:46) does match `.lc-button`: 30 high, px 12, radius 7, 13px, the hover and the 0.98 press.

## components/AcpAgentsSettings.tsx: DIFFERS (6 rows)

Rust: ui/own_agents_section.rs. The words match, except for the two network-failure sentences.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| AcpAgentsSettings | **Saved agents are not in a card.** Electron lists them in `.lc-settingrows` (a bordered raised card, 44px rows, hairlines, hover). Rust draws bare rows 10px apart | AcpAgentsSettings.tsx:42; shell.css:12576-12596 | ui/own_agents_section.rs:178-205 | layout | sure |
| AcpAgentsSettings | Agent name: Electron 14px weight **600**; Rust `ty.control` 14px **400**. Meta line: Electron mono 11.5px `--lc-text-muted`, one line with an ellipsis; Rust mono 12px `text-secondary` that wraps anywhere | shell.css:12645-12651 | ui/own_agents_section.rs:193-194 | size / colour | sure |
| AcpAgentsSettings | **The form is not in a card.** Electron's `.lc-ownmodel__form` is its own bordered raised card (radius 10, `padding:8px 12px`), a two-column grid with a 6/8 gap. Rust puts the two fields in a bare row (gap 10) inside the section's padding | shell.css:12665 | ui/own_agents_section.rs:208-213 | layout | sure |
| AcpAgentsSettings | Test and Add agent: Electron right-aligns them (`justify-content:flex-end`, 6px gap). Rust puts them at the left, 8px apart | shell.css:12703 | ui/own_agents_section.rs:214-218 | layout | sure |
| AcpAgentsSettings | Field labels and inputs follow the shared differences above (12px muted labels, borderless 32px inputs at 13px) | shell.css:10815, 10821 | ui/own_agents_section.rs:147-166 | size / colour | sure |
| AcpAgentsSettings | Missing failure words: "That agent could not be added. Your list is as it was." and "That agent could not be tested. Nothing was added." (when the call itself fails). Rust's store errors say something else or nothing | AcpAgentsSettings.tsx:91, 121 | ui/own_agents_section.rs:70-130 | words | likely |

## components/AgentAccountsSettings.tsx: DIFFERS (9 rows)

Rust: ui/agent_accounts_card.rs.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| AgentAccountsSettings | **Where it sits.** Electron draws the accounts inside each installed agent's own card (Screens.tsx:2445, `runtime` prop), below a hairline (`border-top`, `margin-top:8px`). Rust draws one separate block after the whole agents section, holding "Claude Code accounts" and then "Codex accounts", whether or not each agent is installed | Screens.tsx:2445; shell.css:24703 | ui/settings_panel.rs:1588-1591; ui/agent_accounts_card.rs:328-337 | layout | sure |
| AgentAccountsSettings | **Rust adds visible headings** "Claude Code accounts" / "Codex accounts" (14px). In Electron, "<runtime> accounts" is only the aria-label | AgentAccountsSettings.tsx:57 | ui/agent_accounts_card.rs:223-224 | extra / words | sure |
| AgentAccountsSettings | **This computer's line never changes in Rust.** Electron says "New conversations use this, and a teammate with no account picked." while no added account takes new conversations, else "Used when a conversation picks it.". Rust always says "Used when a teammate has no account picked." (a third wording) | AgentAccountsSettings.tsx:61 | ui/agent_accounts_card.rs:227 | words / state | sure |
| AgentAccountsSettings | Line colour: Electron `.lc-agentaccounts__state` is `--lc-text-muted`; Rust draws it `text-secondary` | shell.css:24740 | ui/agent_accounts_card.rs:148 | colour | sure |
| AgentAccountsSettings | No hairlines between accounts: Electron's `.lc-agentaccounts__account` has `border-bottom: 1px hairline` and `padding-block:8px`. Rust rows have only a 6px gap | shell.css:24718 | ui/agent_accounts_card.rs:223, 290 | layout | sure |
| AgentAccountsSettings | Buttons in the accounts are 28px high with `padding:0 8px` and a 4px gap between them in Electron. Rust uses the standard 30px button (px 12), 8px apart | shell.css:24753, 24746 | ui/agent_accounts_card.rs:140-142, 250 | size | sure |
| AgentAccountsSettings | **Delete this account is not a danger button.** Electron uses `lc-button lc-button--danger`; Rust uses a neutral button | AgentAccountsSettings.tsx:93 | ui/agent_accounts_card.rs:220 | colour | sure |
| AgentAccountsSettings | Add another account: Electron's button has a 13px plus icon. Rust's has the words only | AgentAccountsSettings.tsx:105-108 | ui/agent_accounts_card.rs:311 | missing | sure |
| AgentAccountsSettings | **No usage meters per account.** Electron draws `UsageMeters` under an account with usage (`.lc-agentaccounts__usage`). Rust has no usage in this card. Also missing: polling every second while an account is waiting on a sign-in, the browser's "stays on the computer" note and the policy note (`ManagedPolicyNote`), and the failure sentence "The account could not be changed. Your other accounts are unchanged." | AgentAccountsSettings.tsx:44-49, 96, 116-118 | ui/agent_accounts_card.rs (none) | missing | likely |

## Shared settings lines (`.lc-settingline` in the settings pane)

The pane's final rules (shell.css:25722-25767, which win over 13044 and 25534) set a line's heading to **13px**/500 and its lede to **12px**/1.42 `--lc-text-secondary`, at most 58ch, with 1px between them and a 24px gap to the switch. Rust's `setting_line`/`line_words` (ui/settings_panel.rs:375, 468) draw the heading at `ty.control` **14px** and the lede at `ty.body` **13px**, 4px apart, with no width limit: one step larger throughout. A sub-setting (`.lc-settingline--sub`) in the pane has no indent: `margin-top:14px; padding-top:14px` under a full-width `--lc-settings-rule`. Rust **indents** a sub line by 34px (`line(…, if sub {34} else {10})`, settings_panel.rs:476) and draws a hairline above it. The switch matches (32x18, a 14px knob, the hairline ring).

## components/LocustMcpSettings.tsx: DIFFERS (6 rows)

Rust: ui/settings_panel.rs:619-790 (`door_section_at`, `by_hand_fold`), ui/claude_app_card.rs.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| LocustMcpSettings | **Each switch says less and hides the rest.** Electron's lede is the whole state sentence ("On. Other apps on this computer can ask teammates… Locust must be running; …" / "Off. No local server is listening."), and it changes with the switch. Rust shows one fixed line ("Lets other apps on this computer ask your teammates, run your routines and read replies.", and three more like it) with the old sentence, minus its "On."/"Off.", under a "More" fold. This was done on purpose in Rust (its comment says "review change 6"), but it is a different screen | LocustMcpSettings.tsx:56-91 | ui/settings_panel.rs:619-657, 700-750 | words / layout | sure |
| LocustMcpSettings | "Let apps see your conversations", On: Rust drops "in this folder, with a teammate or without one, answer a question one asks you with choices," and says "cards answered only here" where Electron says "approvals answered only here" | LocustMcpSettings.tsx:90 | ui/settings_panel.rs:629 | words | sure |
| LocustMcpSettings | Sub-settings (own mode, editors, conversations) are indented 34px in Rust. In Electron's pane they sit flush under a full-width rule (see shared lines above) | shell.css:25767 | ui/settings_panel.rs:476 | layout | sure |
| LocustMcpSettings | The Claude app's buttons: Electron Add / Update / Restart are `lc-control--boxed` and Remove is a plain `lc-control` (unboxed). Rust's `button(…, boxed)` keeps that split (true/false), but the message after a press (`claudeSaid`) is a muted `lc-settings__note` in Electron and **amber** in Rust | LocustMcpSettings.tsx:108, 112-115 | ui/claude_app_card.rs:164-179 | colour | likely |
| LocustMcpSettings | The "by hand" fold: Electron is a `<details>` whose note holds the three blocks, each `pre.lc-mcp-setup` with a CopyButton (an icon). Rust draws each line on a `bg-control` box with the word **"Copy"** as a text button | LocustMcpSettings.tsx:124-140 | ui/settings_panel.rs:481-507 | layout | likely (needs a picture) |
| LocustMcpSettings | Failure words missing: "The server setting could not be read. Its previous choice is unchanged.", "… could not be changed. …", "The Claude app was not changed." (Rust has "The local server could not be turned on, so the Claude app was not changed." for one case). Electron's server message is a plain note; Rust's (`door.message`) is amber | LocustMcpSettings.tsx:20, 28, 47, 148 | ui/settings_panel.rs:783; ui/claude_app_card.rs:128 | words / colour | sure |

## components/LookSetting.tsx: DIFFERS (4 rows)

Rust: ui/settings_panel.rs:1316-1400. The words match: the ledes are in core/src/workspace_settings.rs:553-580. "How the window is drawn" and "What the glass shows through it" are aria-labels only.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| LookSetting | **Words and choice are stacked, not side by side.** Electron's `.lc-settingline` puts Look and its lede at the left and the segmented choice at the right, on one line. Rust stacks them: the heading, then the lede, then a row of buttons under it | LookSetting.tsx:49-71; shell.css:13018 | ui/settings_panel.rs:1328-1360 | layout | sure |
| LookSetting | **No segmented control.** Electron's `.lc-segmented` is one track (`--lc-segment-track`, radius 9, padding 2, an inner hairline) holding 24px buttons, the chosen one raised on `--lc-segment-thumb` with its shadow, and the others muted and weight 500. Rust's `active_button` draws two separate tiles (padding 7, radius 6, 12px), the chosen one on `selected`, the other on `field`, 6px apart | shell.css:3608-3640 | ui/settings_panel.rs:101-108, 1339-1358 | layout / colour | sure |
| LookSetting | Heading and lede sizes: Rust's heading "Look" is `type_::TITLE` 13/600 (Electron line heading 13/500) and its lede is 12px `secondary`, which matches. "Behind the glass" is 12px 400 in Rust, against Electron's 13/500 sub heading | shell.css:25722-25730 | ui/settings_panel.rs:1332, 1364-1366 | size | sure |
| LookSetting | Behind the glass: Electron draws it as a `--sub` line, flush under a full-width rule with its own segmented control at the right. Rust adds it to the same stacked column, with no rule | shell.css:25767 | ui/settings_panel.rs:1361-1398 | layout | sure |

## components/ChatAppRow.tsx: DIFFERS (5 rows)

Rust: ui/chat_apps_section.rs:73-180 (head and row), 308-450 (pairing), 450-545 (paired, alerts). The status words match (`chat_status`).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ChatAppRow | App name: Electron 14px (`--lc-text-control`) primary. Rust `type_::BODY` 13px. State line: Electron 13px `--lc-text-muted`; Rust 12px `secondary` | shell.css:24646-24647 | ui/chat_apps_section.rs:143-144 | size / colour | sure |
| ChatAppRow | Row spacing: Electron `padding-block:6px` with a 4px gap and no side padding, under a list that opens with a hairline (`.lc-chatapps` `border-top`). Rust `padding 10` on every side with an 8px gap, and no hairline above the first app | shell.css:24641-24644 | ui/chat_apps_section.rs:160-165 | size / layout | sure |
| ChatAppRow | **The pairing code is not drawn large.** Electron's `.lc-chatapp__digits` is mono 22px at 0.12em tracking, tabular, in a hairline box (`padding:4px 10px; radius 8`). Rust draws the code as `type_::TITLE` (13px/600 prose) with no box | shell.css:24658 | ui/chat_apps_section.rs:340-341, 382-383 | size / layout | sure |
| ChatAppRow | The paired account row (`.lc-phone__devices`, a hairline list with the name, "(@username)" and Pair another account / Remove) is drawn in Rust as a plain row of 13/12px text with no hairlines | ChatAppsSettings.tsx:22-34; shell.css:24629-24630 | ui/chat_apps_section.rs:450-500 | layout | likely |
| ChatAppRow | Failure words missing: "This setting could not be read. It is unchanged." and "This setting could not be changed. It is unchanged." | ChatAppRow.tsx:17, 25 | (none found) | words | sure |

## components/ChatAppsSettings.tsx: DIFFERS (3 rows)

Rust: ui/chat_apps_section.rs:95-126 plus the per-app steps. Every step sentence matches (the word tool's PART hits are curly quotes it can't match).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ChatAppsSettings | Managed by policy: Electron keeps the heading and shows the shared note "Set by your organization". Rust shows "Managed by your organization." instead | ChatAppsSettings.tsx:180; organizationPolicy.tsx:8 | ui/chat_apps_section.rs:103-109 | words | sure |
| ChatAppsSettings | Heading and lede: Electron uses the settings line heading (13/500) and lede (12px secondary). Rust uses `type_::TITLE` 13/**600** and LABEL 12 `secondary`, in a column padded 10 with an 8px gap | shell.css:25722-25730 | ui/chat_apps_section.rs:97-120 | size | sure (small) |
| ChatAppsSettings | In a browser: Electron swaps the whole section for "OnTheComputerOnly" (with "…while Locust is open on your computer."). Rust has no browser version of this section | Screens.tsx:3523-3524 | (none) | missing | likely |

**Correction to the shared rule:** shell.css:25913-25946 (0.862) restyles every group label (`.lc-receipt dt`, `.lc-question__header`, `.lc-hometeam__head`, `.lc-sectionlabel`, `.lc-away__heading`, `.lc-boardsection__title`, `.lc-handoff__label`, `.lc-exchange__label` and about 30 more) as **12px, weight 600, sentence case, in `--lc-text-secondary`**, replacing the mono capitals that each one's own rule sets. Rows below take that rule as the Electron side. Rust's `type_::FACT_LABEL` (12/600) matches it.

## components/ApprovalCard.tsx: DIFFERS (7 rows)

Rust: ui/approval_card.rs:148-490. The box agrees: `.lc-card.is-pending.is-amber` is ported (`bg-pending`, amber edge, 3px amber-tint ring, the pending shadow, radius 10), the head is 8/12 padding with a 13px amber shield, the runtime mark is 12px with mono muted, the receipt labels are 12/600 secondary, and the buttons Allow once, Always allow this session, Allow this command from now on and Deny… are the same buttons.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ApprovalCard | **The title names the teammate.** Electron: "Approval required — exact action" (or "The runtime is asking you something"). Rust: "<teammate> wants to run a command" / "…wants to change files" / "…wants to use a connector" / "…is asking you something". This was decided on purpose (Rust cites REVIEW-ui-changes-2026-11-26 change 5, "Colin's yes 26 Nov") | ApprovalCard.tsx:364-366 | ui/approval_card.rs:155-166 | words | sure (decided on purpose) |
| ApprovalCard | **A command's facts come in a different order.** Electron always reads Asked by, Action, Exact, In short, Reaches, Where, Effects, Data sent, Reversible. For a command Rust drops the **Action** row and puts Exact first, then Asked by. This is the same change 5 | ApprovalCard.tsx:387-434 | ui/approval_card.rs:211-235 | layout | sure (decided on purpose) |
| ApprovalCard | **"Effects" is hidden** unless the command is a careful one. Electron always shows "Effects: <unknown…>" on a command | ApprovalCard.tsx:417-420 | ui/approval_card.rs:245-251 | missing | sure (decided on purpose) |
| ApprovalCard | **"Never allow this (saves a rule)" is a checkbox in Electron** (`label.lc-approval__never` with an `input type=checkbox`, 12px muted) beside Deny, which saves the rule when you deny. Rust draws it as a third red `deny_button` | ApprovalCard.tsx:517-520; shell.css:15309 | ui/approval_card.rs:~454 (`deny_button("Never allow this (saves a rule)")`) | layout / behaviour | sure |
| ApprovalCard | Deny reason field: `.lc-input` (34px, border-card on raised, 14px) taking `flex:1 1 260px` beside the buttons. Rust's field is 36px at `type_::BODY` 13px, in its own row | shell.css:15243, 10821 | ui/approval_card.rs:~409-418 | size / layout | likely |
| ApprovalCard | The patch block: Electron's `.lc-approval__patch` is a hairline-topped strip inside the card (border-top, `padding-top:6px`, and a mono 11px muted head with the +/- counts at the right), and each file is an `.lc-filerow` (mono, 8/12 padding). Rust draws a separate inset box (`padding 8`, radius 6, the window ground `p.bg`, a hairline border) with LABEL 12px text | shell.css:3945-3954, 2127 | ui/approval_card.rs:288-330 | layout / colour | sure |
| ApprovalCard | The note under the buttons (`.lc-approval__note`) is 13px muted in Electron, with `padding:0 12px 12px`. Rust draws it as `type_::LABEL` 12px | shell.css:15317 | ui/approval_card.rs:~476-486 | size | sure |

## components/DecisionCard.tsx: DIFFERS (7 rows)

Rust: ui/decision_card.rs:139-240. The words match, and so do the ground and shadow (`bg-pending`, `shadow-pending`, border-card, radius 10), the 13px diff icon and the number keys 1-9.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| DecisionCard | **The title is in mono capitals-style label type.** Electron's `.lc-decision__title` is the card's own prose face at **weight 600**, `--lc-text-primary`. Rust uses `ty.label`, which is **mono 10.5px, weight 500, with 0.14em tracking** | shell.css:1705 | ui/decision_card.rs:156; look/mod.rs:195 | size | sure |
| DecisionCard | The question: Electron `--lc-text-secondary` at `--lc-text-ask` (12px). Rust `text-primary` | shell.css:1713 | ui/decision_card.rs:225-227 | colour | sure |
| DecisionCard | **Option labels are not bold.** Electron `.lc-decision__label` is `--lc-text-said` (14.5px) weight **600**. Rust sizes the body face to the said size and keeps weight **400**. Notes: Electron `--lc-text-muted`, Rust `text-secondary` | shell.css:1771-1777 | ui/decision_card.rs:179-185 | size / colour | sure |
| DecisionCard | **Options are filled tiles in Rust.** Electron's option is transparent with a `--lc-border-card` edge, radius 7, `padding:8px 12px`, and hovers to `--lc-hover-border` on `--lc-chip-bg`. Rust fills them `bg-control` with a `border-control` edge, radius 6, padding 10, hover `hover-surface` | shell.css:1740-1757 | ui/decision_card.rs:187-197 | colour / size | sure |
| DecisionCard | Number key: Electron 18px high (min-width 18, `padding:0 4px`), radius 5, with a **2px bottom edge** like a keycap. Rust is a 20x20 square, radius 4, with a 1px edge all round | shell.css:1801 | ui/decision_card.rs:163-174 | size | sure |
| DecisionCard | Card spacing: Electron `padding:12px; gap:8px`, options 6px apart, and the head aligned on the baseline and wrapping. Rust `padding 14; gap 10`, head centred | shell.css:1681, 1697, 1729 | ui/decision_card.rs:146-160, 213-214 | size | sure |
| DecisionCard | The foot "Or reply below…": Electron mono at `--lc-text-ask-foot` with 0.04em tracking. Rust is mono 11 sized to ask-foot with no tracking. Typing a letter while the card has focus moves it to the composer in Electron; this was not found in Rust | shell.css:1819; DecisionCard.tsx:48-50 | ui/decision_card.rs:233-235 | size / behaviour | likely |

## components/MemoryCard.tsx: DIFFERS (4 rows)

Rust: ui/memory_card.rs:35-52, drawn with the shared `disclosure` (ui/activity_drawers.rs:4). The summary sentence and line prefixes match (`memory_card_summary`).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| MemoryCard | **The summary is a card in Electron.** It is a `.lc-activity` button: full width, `padding:8px 12px`, a `--lc-border-card` edge, radius 10, on `--lc-bg-raised`, 13px `text-secondary`, hovering to `--lc-hover-surface`, with a **14px spark icon** first and the chevron at the far right. Rust draws a bare muted line at 14px (`ty.control`), only as wide as its words, the chevron right after the words, with no icon, edge or ground | shell.css:1958-1974; MemoryCard.tsx:53-59 | ui/memory_card.rs:44-45; ui/activity_drawers.rs:12-20 | layout / colour / missing | sure |
| MemoryCard | The 2px `--lc-border-card` rule down the left with 8px padding (`.lc-memorycard`) is missing in Rust | shell.css:3920 | ui/memory_card.rs:44 | missing | sure |
| MemoryCard | Open lines: Electron indents them 38px (`padding:2px 8px 6px 38px`), 2px apart, kept lines in `--lc-text-primary` and proposed ones muted. Rust draws every line muted at 12px, 6px apart, with no indent | shell.css:3925-3935 | ui/memory_card.rs:47-51 | colour / layout | sure |
| MemoryCard | "· waiting for you on the Memory screen" is a `.lc-rail__meta` span in Electron (mono 11.5 muted). Rust puts it inside the line's own 12px prose | MemoryCard.tsx:91; shell.css:9461 | ui/memory_card.rs:50 | size | sure |

**Correction to the shared rule, status tags:** shell.css:26142-26175 (0.862, round 3) redraws every `.lc-tag` (and `.lc-connectorhealth__state`) as **12px weight 500 in the interface font, sentence case (first letter capital), no border, with a 3px dot in the tag's colour painted before the word** (`padding-left:12px`). Rows below compare against that.

## components/CancellationCard.tsx: DIFFERS (5 rows)

Rust: ui/cancellation_card.rs. The words match (core/src/cancellation.rs holds them).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CancellationCard | **Not a boxed card in Electron.** `.lc-card.is-standing` has no border, no ground and no radius, only a **2px `--lc-border-card` rule down the left** with 8px padding (the same note register as the memory card). Rust draws a full 1px `border-card` box, radius 8, padding 12 | shell.css:18229-18238 | ui/cancellation_card.rs:18-23 | layout | sure |
| CancellationCard | Title: Electron `.lc-approval__title` in **amber** at 14px. Rust in `text-primary` | shell.css:15191, 1898 | ui/cancellation_card.rs:30 | colour | likely (is-standing sets the head secondary, but the title sets its own amber) |
| CancellationCard | The "Stopped" tag: Electron's `.lc-tag.is-amber` is 12px/500 with an amber dot before it. Rust draws 12px/400 amber words with no dot | shell.css:26142-26175, 2886 | ui/cancellation_card.rs:31 | layout | sure |
| CancellationCard | Fact labels (Plan / Finished / Cut off / Never started): Electron `.lc-receipt dt` is 12/600 `--lc-text-secondary` in a max-content column 16px from the values. Rust uses LABEL 12/**400** `text-muted` in a fixed 84px column, 10px from the values | shell.css:25913-25946, 2826 | ui/cancellation_card.rs:33 | size / colour | sure |
| CancellationCard | Notes: "Started and never reported back — whether it took effect is unknown." is `.lc-cancel__note` (13px **muted**) in Electron, and **amber** in Rust. The record note at the foot is `.lc-approval__note` 13px in Electron and LABEL 12px in Rust | shell.css:15339, 15317 | ui/cancellation_card.rs:52, 65-67 | colour / size | sure |

## components/EditCheckCard.tsx: DIFFERS (4 rows)

Rust: ui/edit_check_card.rs. The sentences match. "Check after this turn" is the group's aria-label.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| EditCheckCard | **A note, not a box.** Electron draws every state as `.lc-diagnostic`: no ground and no border, just a 2px `--lc-border-card` rule on the left with 8px padding and an 8px gap, at 13px. Rust draws every state as a `raised` box (radius 9, padding 10), and the amber states get a 35% amber border | shell.css:10609-10617 | ui/edit_check_card.rs:11-14, 51-54, 67-71, 90-94, 109-113 | layout / colour | sure |
| EditCheckCard | **The sentence is in mono label type.** Electron writes it in 13px prose (`--lc-text-description`), with only the command in `lc-mono`. Rust sets the whole sentence in `ty.label`: mono 10.5px, weight 500, 0.14em tracking | EditCheckCard.tsx:32-65; shell.css:10613 | ui/edit_check_card.rs:20, 59, 78, 101 (`l.ty.label`) | size | sure |
| EditCheckCard | The new lines of a failing check: Electron's `pre.lc-editcheck__lines` is mono 13px `text-secondary`, at most 220px tall and scrolling. Whether Rust caps the height was not found | shell.css:10579 | ui/edit_check_card.rs:~140-160 | size | likely |
| EditCheckCard | Tone: Electron colours the passing and running notes `--lc-text-muted`, and the failing ones amber (the whole note). Rust adds a 12px shield icon on the failed states, which Electron's markup also has; the icon's colour and size were not compared | shell.css:19019-19033 | ui/edit_check_card.rs:115 | colour | needs a picture |

## components/InstructionsCard.tsx: DIFFERS (4 rows)

Rust: ui/instructions_card.rs:110-210. The sentences match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| InstructionsCard | **A note, not a box.** Electron uses `.lc-diagnostic lc-tone-muted` (a 2px left rule, no ground, 13px muted) with a 12px pencil (or check, once saved). Rust draws a `bg-raised` box with a hairline border (radius 8, padding 12 for saved; radius 10, padding 14 for the form), and no icon was found | shell.css:10609; InstructionsCard.tsx:24-30 | ui/instructions_card.rs:123-127, 148-152 | layout / missing | sure |
| InstructionsCard | Words at 12px (`type_::LABEL`) where Electron's are 13px (`--lc-text-description`), the "take the place of" note too | shell.css:10598, 10613 | ui/instructions_card.rs:132, 157, 180 | size | sure |
| InstructionsCard | The text box: Electron's `.lc-input` textarea (border-card on raised, radius 8, `padding:7px 11px`, at most 640px wide, at least 120px tall, resizable, 13px/1.5). Rust's field has `padding 8` on `p.field` with no border | shell.css:10597, 10821-10838 | ui/instructions_card.rs:162-170 | size / colour | likely |
| InstructionsCard | **The Save button is not a button style.** Electron `lc-button` (30px, border-control, bg-control, 13px). Rust draws text at 12px with `padding 8`, radius 6, on `p.selected` | InstructionsCard.tsx:41 | ui/instructions_card.rs:197-204 | layout / colour | sure |

## components/ActivityCard.tsx: DIFFERS (5 rows; only partly compared)

Rust: ui/activity_drawers.rs (`disclosure`, `activity_group`, `activity_item_with_files`, `shell_heading`, `file_rows`). The folded steps line matches `.lc-steps__line`: 14px muted, brighter under the pointer, `padding:2px 0`, 6px gap, the 12px chevron after the words, only as wide as its words. **Not compared**, because this file is 1,328 lines: the shell output and its foot, the helper calls (HelperCalls), the doc and page previews, the reach, sandbox and background badges, and the "card" and "files" variants.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ActivityCard | **The +/- counts on a steps line are plain words in Rust.** Electron draws them as `.lc-steps__counts`: mono 11.5px, `LineCounts`, with + and − in their own colours, set apart from the sentence. Rust adds " +12 −3" to the end of the sentence string, so it is 14px prose in the line's muted colour | shell.css:2073; ActivityCard.tsx:483-487 | ui/activity_drawers.rs:956-960 | colour / size | sure |
| ActivityCard | **The outcome segments drop to a second line.** Electron keeps each extra segment on the same line, after a muted "·", unwrapping, amber when it is a warning (`.lc-steps__extra`). Rust joins them into a separate line under the step, at 12px | shell.css:2057-2067; ActivityCard.tsx:478-482 | ui/activity_drawers.rs:962-980 | layout / size | sure |
| ActivityCard | **The open list has no guide rule.** Electron's `.lc-steps__list` is indented 5px with `padding-left:8px` and a 1px `--lc-border-hairline` rule down its left, so the open steps hang from their line. Rust appends the open rows straight under the line with a 4px gap, and no rule or indent | shell.css:2086 | ui/activity_drawers.rs:983-1034 | layout | sure |
| ActivityCard | File rows: Electron `.lc-filerow` is mono 11.5 muted with `padding:8px 12px`, the name at 13.5/500 primary in the interface font, the folder at 13px muted (at most 30% of the row), the status after them, and a hover wash. Rust's file rows and the "changed · seen on disk" lines use `type_::LABEL` 12px | shell.css:2127-2344 | ui/activity_drawers.rs:521-575, 615-645 | size | likely (needs a picture) |
| ActivityCard | Missing words: "That file could not be shown. It is still where it was written." (reveal failed), "Open …" / "Show … in the file manager" (the per-file aria-labels and titles), and the notice "<runtime> called this <level>…" | ActivityCard.tsx:405, 613, 640, 1054 | (none found) | words | likely |

## components/BootScreen.tsx: MISSING in Rust (only a text stand-in, reached only from a picture scene)

Rust: ui/home_panel.rs:2054-2170 `boot_view_ui`. The *data* is ported (src/boot_view.rs is bootView.ts, with its 18 tests: rows, phases, words). The *drawing* is not, and the page is opened only by the `boot_scene` picture scene.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| BootScreen | **The CRT is not drawn.** Electron: a bezel (`.lc-boot__bezel`) round a 724x500 glass (`.lc-boot__screen`, radius 12, a radial hot/mid/cold gradient, a flicker animation when the tube is full) with scanlines, a sweep, a vignette and glare; inside, the image lockup (mark plus wordmark), a divider, a terminal of preamble lines (`key value [tag]`), one row per runtime (dot, prompt, bin, product, arg, a dotted leader, a wait spinner and elapsed time, result), a caret with a blinking block, the summary, and a power LED. Rust: a padded column of plain text lines at 12-13px, with none of these parts | BootScreen.tsx:61-103; shell.css:19296-19460 | ui/home_panel.rs:2076-2160 | missing | sure |
| BootScreen | **Rust adds controls Electron's boot screen doesn't have:** "Use a free model", "Connected accounts", "Show all" (which only set a status line), "Continue" and "Skip" buttons, and the first-launch sentences (INTRO / INTRO_WITH_FREE / deferred others), which belong to FirstLaunch in Electron. Electron's only control is the skip in SplashApp (`onSkip`) | BootScreen.tsx (no buttons); SplashApp.tsx:70-77 | ui/home_panel.rs:2100-2118, 2163-2175 | extra | sure |
| BootScreen | Runtime rows: Electron tones each row's dot and result (ready / needs-signin / missing / error) and lines up columns with a leader. Rust prints "product  result  elapsed" as a single 12px string, coloured green, amber or red as a whole | BootScreen.tsx:8-33 | ui/home_panel.rs:2144-2156 | layout | sure |
| BootScreen | The phases (settling, settled, dissolving with a fade to 0 over `--lc-motion-panel`, instant under reduced motion) are computed in Rust's boot_view, but the drawing ignores them (`let _ = matches!(phase, …)`) | shell.css:19307; BootScreen.tsx:61 | ui/home_panel.rs:2062-2070 | state | sure |

## components/AwayList.tsx: DIFFERS (6 rows)

Rust: ui/home_panel.rs:1361-1445. The words match (core/src/away.rs). `.lc-away__heading` is in the 0.862 group rule (12/600 secondary, sentence case).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| AwayList | Box: Electron `padding:6px 8px`, a 4px gap, a `--lc-border-hairline` edge, radius 10, `--lc-bg-raised`. Rust `padding 10`, gap 6, radius 8, raised, **no border** | shell.css:7122 | ui/home_panel.rs:1368-1373 | size / colour | sure |
| AwayList | Heading: Electron puts a 13px clock icon before "Since you were away" at 12/600 secondary. Rust has no icon and uses `type_::TITLE` 13/600 in `text-primary`. The counts line: Electron mono 10.5 muted, one line with an ellipsis; Rust 12px prose muted | shell.css:7139-7151, 25913; AwayList.tsx:76-79 | ui/home_panel.rs:1374-1386 | missing / size / colour | sure |
| AwayList | "Got it" (the seen button): Electron `lc-ghostbutton` (32px, border-strong, transparent). Rust uses the home `button()` helper | AwayList.tsx:80 | ui/home_panel.rs:1386 | colour | likely |
| AwayList | **Rows lost their dot and their columns.** Electron's `.lc-away__row` is a 3-column grid: an **8px coloured dot** (by kind: failed, finished, missed), the title (13.5px primary) with what it said under it (13px secondary), and a right-hand mono 10.5 muted meta (who · "finished 2h ago"), padded 6/4, radius 7, hovering to `--lc-bg-selected`. Rust writes each row as one 12px `secondary` sentence, "title · who · finished when", with what it said under it in 12px muted, no dot, no hover | shell.css:7180-7266; AwayList.tsx:41-62 | ui/home_panel.rs:1394-1435 | layout / missing / state | sure |
| AwayList | The waiting line ("One conversation is waiting on you -- the sidebar marks it."): Electron 13.5px `--lc-text-primary`. Rust 12px **amber** | shell.css:7165 | ui/home_panel.rs:1391 | colour / size | sure |
| AwayList | Order of rows: Electron's order comes from its `rows` (built above line 70). Rust lists failed, then missed, then finished, up to AWAY_SHOWN of each. Whether the two orders agree was not checked | AwayList.tsx:63-70 | ui/home_panel.rs:1421-1432 | layout | needs a check |

## components/BoardScreen.tsx: DIFFERS (3 rows)

Rust: ui/home_panel.rs:1826-1990 (`board_view`, `board_card`) and src/conversation_board.rs (header, card, column; several of its functions still carry stale `#[allow(dead_code)]` "to be built" notes, although board_view uses them). This is one of the closer ports: the header (60px, `bg-chrome`, hairline, "Board" at 20/650, the meta at 13 muted), the card (padding 12/16, a 24px column gap, a hairline edge on raised, radius 10, a 20px face or an empty ring), the 256/232 columns, the quiet board and the empty state all match, and so do the words.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| BoardScreen | **Column titles are in mono capitals.** The 0.862 group rule makes `.lc-boardsection__title` 12px/600 `--lc-text-secondary` in sentence case ("Needs you 3"). Rust uppercases the title and sets it in `ty.label` (mono 10.5, tracked), the old style | shell.css:25913-25946, 11917 | src/conversation_board.rs:369-375 | words / size | sure |
| BoardScreen | Card hover: Electron lifts only the edge to `--lc-border-strong`, with no fill. Rust fills `hover-surface` | shell.css:11992 | src/conversation_board.rs:335 | state | sure |
| BoardScreen | The meta line under a card's title: Electron 12px interface font muted, with "·" between its parts (`.lc-convcard__meta > span + span::before`), each part ellipsing on its own. Rust builds the line as one string (`card_meta_line`) that ellipses as a whole | shell.css:12011-12025, 26110 | src/conversation_board.rs:277, 345-350 | layout | likely |

## components/MemoryScreen.tsx: DIFFERS (14 rows)

Rust: ui/people_panel.rs:1466-1990 `memory_screen` (the Memory tab of the Teammates & Memory page; the page and tab differences are App rows above). Most words match; the layout and the controls do not. `button()` in this file (people_panel.rs:572) is bare 13px secondary text with 6px padding: no edge, no fill, no hover.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| MemoryScreen | **No screen header band.** Electron: `.lc-screen__header` 60px, `--lc-bg-chrome`, a hairline under it, padding 0 24, "Memory" at 20/650 −0.015em, then the meta at 13px interface font muted; the sections scroll under it (`padding:14px 24px 22px`). Rust: "Memory" at 20/**600** in a row inside the scrolling column (pt 6, no band, no rule), the meta at `type_::LABEL` 12px | shell.css:11529, 26130, 25967, 11666 | ui/people_panel.rs:1494-1519 | layout / size | sure |
| MemoryScreen | **Section order.** Electron: notice, error, Waiting for you, About you, How memory is kept, This folder, Everywhere, Other folders, Recently forgotten, Remember something, Forget. Rust: notice, **About you first**, then Waiting for you, How memory is kept, This folder, Everywhere (with the writing box), Recently forgotten, Forget | MemoryScreen.tsx:381-575 | ui/people_panel.rs:1540-1985 | layout | sure |
| MemoryScreen | Section card: Electron `padding:14px 16px`, radius **12**, a 3.5% text-primary wash, a 0.5px 7% inset ring, 20px below each; heading **13px/600**; lede and notes 12.5px/1.45 `--lc-text-secondary`. Rust: padding 16, radius **10**, `bg-raised` with a 1px `border-hairline`, 14px gaps; heading **14.5/500** in `text-name`; lede 13px secondary, notes 13px **muted** | shell.css:26086-26118 | ui/people_panel.rs:1469-1472 | size / colour | sure |
| MemoryScreen | **A memory row is a card in Electron, a ruled line in Rust.** `.lc-memory`: flex, gap 6, padding 6, a 1px `--lc-border-card` edge, radius 10, `--lc-bg-raised`, 4px between rows (`.lc-memorylist`); a suggestion has a **dashed** edge. Rust: rows separated by a hairline on top, `py 8`, gap 10, no box, no dashed edge for a suggestion | shell.css:3688, 3694, 3709 | ui/people_panel.rs:1775-1781 | layout / state | sure |
| MemoryScreen | A switched-off memory: Electron muted **and struck through**. Rust muted only | shell.css:3704 | ui/people_panel.rs:1618 | state | sure |
| MemoryScreen | Text sizes in a row: Electron's memory text inherits the screen's base (13.5 body); "Wants to … :" is muted; "Now:", "Why:", "Was:", unused and stale lines are 13px muted; the meta is mono 11.5 muted. Rust: the text at `ty.control` **14px**, "Wants to … :" in **secondary**, "Now/Why/Was" at 12px, unused and stale at 13px, meta at `type_::LABEL` 12px **interface font** (not mono) | shell.css:3734-3751 | ui/people_panel.rs:1647-1734 | size / colour | likely (base size needs a picture) |
| MemoryScreen | Row buttons: Electron's Keep/Merge them/Forget it/Keep the change and Save are `lc-button is-active` (filled), the other answer and Edit/Remove/Cancel are `lc-ghostbutton` (32 high, border-strong, 14px), set at the row's right (`.lc-memory__actions`, gap 2). Rust puts the buttons **under** the text (pt 2, gap 6) as bare text buttons | MemoryScreen.tsx:295-325; shell.css:3770, 11272 | ui/people_panel.rs:1736-1773, 572 | layout / colour | sure |
| MemoryScreen | **Editing a memory happens in its row in Electron** (a 2-row textarea in place, with Save and Cancel). Rust's Edit copies the text into the one box at the foot of the Everywhere card, and the change is sent as "Suggest rewrite" (a proposal) rather than saved | MemoryScreen.tsx:193-212, 306-314 | ui/people_panel.rs:1758-1769, 1888-1921 | behaviour / layout | sure |
| MemoryScreen | **"Remember something" is missing as a section.** Electron: its own section, a 2-row textarea "One sentence, specific enough to act on", the 240+ character count (`LengthLeft`, "N of 300" / "300 of 300: a memory is one or two sentences"), a This folder / Everywhere segmented choice, and a primary **Remember** button. Rust: a box in the Everywhere card with placeholder "Something every teammate should remember" and buttons "Remember everywhere" and "Suggest rewrite"; no way to remember for this folder only, no count | MemoryScreen.tsx:507-538, 653-661 | ui/people_panel.rs:1888-1922 | missing / words | sure |
| MemoryScreen | **"Other folders" is missing**: Electron lists memories for other folders with "Remembered for folders Locust has been opened in. Teammates here do not read these." Rust has no such section, and its "N remembered" count leaves them out | MemoryScreen.tsx:468-474, 360 | ui/people_panel.rs:1479-1490 | missing | sure |
| MemoryScreen | About-you suggestions: Electron lists them in **Waiting for you** as rows "Suggested for About you: …" with who · when, a filled "Add to About you" and a ghost "Dismiss". Rust puts them inside the About you card as hover-surface boxes with the text alone (no "Suggested for About you:", no who or when) | MemoryScreen.tsx:333-358, 400-403 | ui/people_panel.rs:1564-1592 | layout / words | sure |
| MemoryScreen | About you: Electron's textarea is 4 rows with a status line on the left ("Saved. Every teammate reads this from their next run." / "Removed. …" / "N characters left" under 200 / a refusal in amber) and a **primary** Save that is disabled until changed and reads **Remove** when emptied. Rust: a min-72px box and a bare "Save" on the right, always pressable, none of those sentences | MemoryScreen.tsx:604-645 | ui/people_panel.rs:1544-1562 | words / state | sure |
| MemoryScreen | Memory mode choice: Electron `.lc-segmented` (a track, 24px segments, the chosen one on a thumb). Rust: three separate mono 11px pill chips, the chosen one lime-tinted | shell.css:3608-3647 | ui/people_panel.rs:1844-1848; look/controls.rs:101 | layout / colour | sure |
| MemoryScreen | Meta line: Electron draws the author's 16px-ish face (`BOT_SIZE.memoryAuthor`) before a teammate's name and ends with an "Open the conversation" link when the memory came from one; Rust has neither. Electron's Tidy up… shows only when the mode is not off and there are ≥2 here; Rust's rule (`tidy_available`) also needs the native engine and not a demo. Recently forgotten text is muted in both, its meta mono in both | MemoryScreen.tsx:273-292, 447 | ui/people_panel.rs:1707-1734, 1403-1407 | missing / state | sure |

## components/JumpToBottom.tsx: DIFFERS (3 rows)

Rust: ui/jump_to_bottom.rs (called at ui/thread_view.rs:202). The words, the 30px circle, `bg-raised-2`, the `border-button` edge turning `border-hover`, the 14px chevron, and the dots that give way to the chevron under the pointer all match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| JumpToBottom | Electron rings the circle with a 4px `--lc-bg-window` halo plus `--lc-shadow-window`, so it reads as lifted off the messages. Rust has no shadow and no halo | shell.css:19160 | ui/jump_to_bottom.rs:51-56 | colour | sure |
| JumpToBottom | Height above the composer: Electron sticks it `bottom: 8px` (`--lc-space-4`) in the thread. Rust pins it 16px up | shell.css:19142 | ui/jump_to_bottom.rs:51 | size | sure |
| JumpToBottom | The working dots: Electron's `lcDots` runs 1.2s, opacity 0.35→1, and **bobs 2px up**. Rust runs 1.4s, opacity 0.3→1, and does not move | shell.css:10445-10464 | ui/jump_to_bottom.rs:12-23 | state | sure |

## components/CopyButton.tsx: DIFFERS (3 rows)

Rust: ui/reply_actions.rs:196-219 `copy_button` (settle times and words in reply_actions.rs:71). Glyph 12px copy, check once copied: matches.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CopyButton | "Copied" / "Not copied": Electron 13px (`--lc-text-description`) interface font, 2px after the icon, in the button's own colour. Rust: **mono 11.5**, 5px gap, and "Not copied" in **amber** | shell.css:23117; CopyButton.tsx:41-42 | ui/reply_actions.rs:199-214 | size / colour | sure |
| CopyButton | The hover tip: Electron's `title` says "Copy", "Copied", or the refusal sentence ("The clipboard did not take it, so nothing was copied." / "It could not be read, so nothing was copied."). Rust sets no tip, so the reason for "Not copied" is never shown | CopyButton.tsx:22-27, 36 | ui/reply_actions.rs:215-217 | words / state | sure |
| CopyButton | The accessible name: Electron is "Copy <label>" for whatever it copies. Rust's reply copy is always "Copy reply" / "Copied reply"; other copies (settings, handed files) are separate code | CopyButton.tsx:35 | ui/reply_actions.rs:216; settings_panel.rs:480; handed_files.rs:63 | words | sure |

## components/ContextRing.tsx: DIFFERS (7 rows)

Rust: ui/context_ring.rs (ring and breakdown) and ui/runtime_commands_ui.rs:139-180 (the menu). The ring matches: 14px, a 6.25 track at 1.5 in `contextring-track`, a 4.5 pie in `contextring-fill`, amber from 80%, and the sentence as its name and hover.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ContextRing | The pressable ring: Electron pads it 3px and rounds it fully (a circle), with no hover fill. Rust: `min_h 26`, padding 2/6, radius 6 (a rounded rectangle) and a `chip-bg-hover` wash | shell.css:9183-9190 | ui/context_ring.rs (control, last line) | size / state | sure |
| ContextRing | Menu box: Electron `.lc-menu`: `--lc-bg-raised-2`, a 1px **`--lc-border-strong`** edge, radius **11**, `--lc-shadow-menu`, no padding (rows carry their own). Rust: `bg-raised`, `border-card`, radius 10, padding 8, **no shadow** | shell.css:13389, 9198 | ui/runtime_commands_ui.rs:161-168 | colour / size | sure |
| ContextRing | Menu head: Electron's sentence is 14px (`--lc-text-control`) **primary**, tabular figures, padded 8/12, with a hairline under the head; the cost note 13px muted. Rust: the sentence 12px **secondary**, the cost 12px muted, no rule under them | shell.css:9202-9214 | ui/runtime_commands_ui.rs:171-175 | size / colour / layout | sure |
| ContextRing | Breakdown rows: Electron's names are mono-label 10.5 primary and the counts **mono** 10.5 muted; the bar's track is `--lc-hover-surface` and its fill `--lc-contextring-fill`; "Free space" is muted at 0.4 opacity; the block is padded 6/12 with a `border-control` rule under it. Rust: names and counts 12px interface font (counts secondary), the track `border-hairline`, the fill **text-secondary**, free space plain muted, padded 8 sideways, no rule | shell.css:25024-25032 | ui/context_ring.rs (breakdown) | size / colour | sure |
| ContextRing | "Estimated by Claude Code" and the advice: Electron 13px muted (headnote) and mono-label 10.5 muted, line-height 1.5. Rust both 12px, the advice **secondary** | shell.css:9214, 25032 | ui/context_ring.rs (breakdown) | size / colour | sure |
| ContextRing | The Compact item: Electron `.lc-menu__item` has a 14px **collapse icon** before the words, padding 10/12, the name 14 primary, the detail 13 muted (lh 1.4), and the `hover-surface-strong` wash. Rust: no icon, padding 8 with radius 6, the detail 12px **secondary**, the weaker `hover-surface` | shell.css:13402-13449; ContextRing.tsx:92 | ui/runtime_commands_ui.rs:147-159 | missing / size / colour | sure |
| ContextRing | Menu width: both 300. Electron's `.lc-menu--right` anchors it to the ring's right edge, above it (`bottom: calc(100% + 8px)`); where Rust places it was not traced | shell.css:13389, 15325, 18270 | ui/runtime_commands_ui.rs:163 | layout | needs a picture |

## components/HandoffDivider.tsx: DIFFERS (5 rows)

Rust: ui/handoff_divider.rs `view`. Every sentence matches (carried-on for plan / provider / process, in flight, left out to fit, you left out), and so does the spoken label.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| HandoffDivider | **A divider in Electron, a card in Rust.** Electron: a 3-column grid, a hairline rule, the centred body (max 46ch, text centred), a hairline rule, 6px above and below; no box. Rust: a full-width box, padding 8/12, radius 8, a hairline edge on `bg-raised`, its text left-aligned, no rules either side | shell.css:15389-15421 | ui/handoff_divider.rs (body: `.py(8).px(12).radius(8).border(..).fill(bg-raised)`) | layout | sure |
| HandoffDivider | The two sides: Electron 13.5px (`--lc-text-body`) interface font weight 500, the *from* in **secondary**, the *to* in **primary** (Claude's own `--lc-mark-claude` colour when it is Claude), with a **13px** runtime mark. Rust: both sides in `ty.label` (**mono** 10.5, tracked) primary, with 11px marks | shell.css:15439-15458; HandoffDivider.tsx:82 | ui/handoff_divider.rs (header) | size / colour | sure |
| HandoffDivider | "Handed off": Electron's final rule (the 0.862 group, shell.css:25913) sets `.lc-handoff__label` to 12px/600 interface font `--lc-text-secondary`, sentence case. Rust: `ty.label` mono, muted | shell.css:25913 | ui/handoff_divider.rs (header) | size / colour | likely (the group rule is the last one that matches) |
| HandoffDivider | The arrow and the time: Electron muted in the title's 13.5 size; Rust mono label size | shell.css:15462, 15472 | ui/handoff_divider.rs (header) | size | sure |
| HandoffDivider | "Left out of the summary to fit" is `--lc-amber-text` in Electron (`lc-tone-amber`); Rust uses `p.amber` (the brighter amber, not the text amber). The model's name title (the runtime, on hover, when the name is a model) is missing in Rust | shell.css:19019; HandoffDivider.tsx:81 | ui/handoff_divider.rs (omitted note) | colour / missing | sure |

## components/EffortSlider.tsx: DIFFERS (6 rows)

Rust: ui/effort_slider.rs `effort_panel` (numbers from core effort_levels: 216 track, 16x20 thumb). One of the closest ports: the words, the 20px track and fill, the 2px notches, the thumb's shadows and the keyboard steps all match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| EffortSlider | The level's name ("High"): Electron weight **500** primary; Rust 400 | shell.css:18324 | ui/effort_slider.rs (head, `effort-now`) | size | sure |
| EffortSlider | Faster / Smarter sit **4px closer** to the track in Electron (`margin-bottom: -4px` against the panel's 8px gap); Rust keeps the full 8px gap | shell.css:18344 | ui/effort_slider.rs (panel `.gap(8)`) | layout | sure |
| EffortSlider | **Fast variant on is not shown in Rust.** Electron's switch row turns lime when on: `--lc-lime-border` edge, `--lc-lime-tint` fill, `--lc-lime-text` words (and its edge goes `border-hover` under the pointer). Rust's row keeps the plain `border-control` edge and secondary words on or off; only the small switch changes | shell.css:18486-18517 | ui/effort_slider.rs (`effort-fast`) | state / colour | sure |
| EffortSlider | The footer: Electron `.lc-menu__foot` keeps its hairline rule on top (padding 8 0 0). Rust: plain 13px muted text, no rule | shell.css:18148, 18521 | ui/effort_slider.rs (`effort-footer`) | layout | sure |
| EffortSlider | The "?" mark: Electron 10px; Rust mono 11.5 | shell.css:18330 | ui/effort_slider.rs (`effort-what`) | size | sure |
| EffortSlider | The thumb: Electron draws it through a "liquid" goo filter (blur 3, contrast 20) so it squashes and stretches as it moves, and glides 320ms between stops. Rust draws a plain rounded rectangle at the position; whether it animates was not traced | EffortSlider.tsx:83-93, 139-146; shell.css:18446 | ui/effort_slider.rs (`effort-thumb`) | state | needs a picture |

## components/ContextMenu.tsx: DIFFERS (6 rows)

Rust: ui/context_menu.rs (`view`, `surface`, `sub_panel`, `item_row`). Rows, separators (1px, 4/6 margins), the 28px row height, the 16px gap, the uppercase mono key, danger red with the red-tint hover, the "why" line under a refused row, the arm-then-confirm danger press, and the edge-of-window placement (`EDGE` 8) all match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ContextMenu | **The main menu's surface is not Electron's.** Electron `.lc-context`: `--lc-bg-raised-2`, radius **8**, `--lc-shadow-popover`. Rust `surface`: `bg-raised`, radius **10**, `shadow-dropdown`. (Rust's submenu does use raised-2, 8 and the popover shadow, so the two panels differ from each other) | shell.css:15898 | ui/context_menu.rs:310-316 vs 320-326 | colour / size | sure |
| ContextMenu | Width: Electron is `min-width:208px; max-width:320px`, growing to its longest label. Rust is a fixed **220**, so a longer label is cut with an ellipsis that Electron would show whole (up to 320) | shell.css:15898 | ui/context_menu.rs:14, 362 | size | sure |
| ContextMenu | Row: Electron padding 4/**8**, radius **5**. Rust px **10**, radius **6** | shell.css:15911 | ui/context_menu.rs:337-350 | size | sure |
| ContextMenu | The submenu's tick: Electron **lime** (`--lc-lime`) at the row's size. Rust **muted**, in mono `ty.label` | shell.css:20821 | ui/context_menu.rs:303 | colour / size | sure |
| ContextMenu | The submenu arrow "›": Electron muted at the row's 14px. Rust mono 10.5 (`ty.label`) | shell.css:20793 | ui/context_menu.rs:379 | size | sure |
| ContextMenu | Submenu width: Electron `min-width:180px`, growing, max-height 320 with its own scroll. Rust a fixed 188 | shell.css:20800 | ui/context_menu.rs:15, 291 | size | likely |

## components/CommandPalette.tsx: DIFFERS (9 rows)

Rust: ui/command_palette.rs `command_palette` (opened at main.rs:3333 in `dialog_scrim`); its actions are `default_palette_actions` (command_palette.rs:54-147), Electron's are built in App.tsx:11432-11545. The placeholder, "Nothing matches that.", the grouping, the 5-conversations-until-typed rule and the lit head edge match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CommandPalette | **Rust adds a title "Command palette" above the search** (12px secondary) and puts the search in a filled, rounded field (`p.field`, radius 6, padding 10) inside a 12px-padded head. Electron's head is one row: a 14px **search icon**, the bare 14px input (no field), and a 28px **close ×** (`lc-dialog__close`), padded 10/10/10/16. Rust has no icon and no close button | CommandPalette.tsx:129-145; shell.css:13293-13320, 10753 | ui/command_palette.rs:228-256 | extra / missing / layout | sure |
| CommandPalette | Box: Electron 620 wide, height to fit its list (list max 380), `--lc-bg-raised-2`, a `--lc-dialog-edge` edge, radius **14**, an inset top highlight and `--lc-shadow-palette`, a 200ms rise in. Rust: **520 wide, a fixed 420 high**, `raised`, a hairline edge, radius 10, no shadow | shell.css:13276 | ui/command_palette.rs:219-225 | size / colour | sure |
| CommandPalette | Where it sits: Electron's `lc-scrim--top` puts it near the top (120px from the window's top) on the blurred `--lc-overlay-scrim`. Rust centres it in the window on a flat 55% black, no blur | shell.css:10661, 13268 | main.rs:3333, 3342-3344 | layout / colour | sure |
| CommandPalette | **No hints.** Electron puts each action's hint on its right: keycaps for a shortcut (Ctrl 1 … Ctrl 5, Ctrl+/, Ctrl I), words otherwise ("every agent and model", "this conversation, as one file", a conversation's "owner · age"). Rust's rows have the label only (its actions have no hint field) | CommandPalette.tsx:165-170; App.tsx:11450-11540 | ui/command_palette.rs:194-214 | missing | sure |
| CommandPalette | **The actions differ.** Electron: This conversation (Back to the conversation, Keyboard shortcuts), Go to (Conversations, Team, Settings, Rooms, Memory, Usage), Teammates (New teammate), Conversation (Open/Close the Activity panel, Stop the running reply, Save the record…), then Conversations. Rust: This conversation (Back, Save the record…, Stop), Go to (Import a conversation…, Home, Conversations, Board, Settings, Usage, Keyboard shortcuts), Conversations. Rust lacks Team, Rooms, Memory, New teammate and the Activity panel; it adds Import, Home and Board, and puts Save and Stop in "This conversation" rather than "Conversation" | App.tsx:11432-11545 | ui/command_palette.rs:54-147 | words / missing / extra | sure |
| CommandPalette | Group headings: Electron mono 11.5 weight **600** muted, padded 12/10/4. Rust 12px interface 400 muted, px 12 py 6 | shell.css:13330 | ui/command_palette.rs:184-191 | size | sure |
| CommandPalette | Rows: Electron padding 9/10, radius 8, label 13.5 primary, the chosen and hovered row `--lc-hover-surface-strong`, 0 gap between rows, list padded 6. Rust padding 10/12, radius 6, label 13, chosen row `p.selected`, **no hover**, 2px gap, list padded 8 | shell.css:13324-13362 | ui/command_palette.rs:170, 196-214 | size / state | sure |
| CommandPalette | "Nothing matches that.": Electron 13px muted, padded 10; Rust 13 muted padded 12 | CommandPalette.tsx:147; shell.css:9404 | ui/command_palette.rs:172-178 | size | sure |
| CommandPalette | Escape from anywhere: Electron also listens on the document so Escape closes it with focus elsewhere; Rust closes through `.modal(…)`, which likely covers it | CommandPalette.tsx (document keydown) | main.rs:3333 | behaviour | needs a check |

## components/IdleTeammate.tsx: DIFFERS (3 rows)

Rust: ui/idle_teammate.rs `view`. A close port: every word (the role descriptions, all the starters, the fresh-folder starters), the 56px face, the 2em bold name with its .67em margins, the 12px column gap, the starter cards (padding 12, radius 10, border-card on raised, 13px secondary, 8px apart, 0.5 when disabled) and the centring spacers all match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| IdleTeammate | Starter hover: Electron changes three things, `--lc-bg-control` fill, the edge to `--lc-hover-border`, and the words to **primary**. Rust changes the fill only | shell.css:15370 | ui/idle_teammate.rs (starter `.hover(bg-control)`) | state | sure |
| IdleTeammate | The footnote ("Pick one, or say what you need below."): Electron `.lc-footnote` is mono **10.5** (`--lc-text-mono-label`), 0.02em. Rust `type_::IDLE_HINT` is mono **13** with the same tracking | shell.css:8613; type_.rs:47 | ui/idle_teammate.rs (`idle-hint`) | size | sure |
| IdleTeammate | When the starters are blocked: Electron shows App's `blocked` sentence in `--lc-red-text`, and "Connect a runtime to start a mission." when nothing can start. Rust works out its own two phrases from the boot probe ("AI agent not installed", "Sign-in needed") in `p.red`, and has no "can't start" case of its own | IdleTeammate.tsx:139-145 | ui/idle_teammate.rs (`blocked`) | words / colour | likely (what App passes as `blocked` was not traced) |

## components/ChangesPanel.tsx: DIFFERS (10 rows)

Rust: ui/changes_panel.rs (`head` 383, `more_menu` 459, `view` 719, `render_file_tree` 660). That Changes takes the conversation's place in Rust, where Electron opens it as a viewer beside the conversation, is an App row above. The words match (Reading the folder's changes…, the two empty sentences, the walkthrough lines, the four More items), and the More menu's surface does too (raised-2, border-strong, radius 11, shadow-menu).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ChangesPanel | **The files and commits are a side column in Electron, a list on top in Rust.** Electron's Show files opens `.lc-changes__side`, a 190px column with a hairline on its right, holding the tree and then a "Commits N" list, beside the scrolling diffs. Rust puts the tree rows at the top of the one scrolling body, above the files, and draws the commits as plain buttons ("All changes", then one per subject) **always**, not only with Show files | ChangesPanel.tsx:164-193; shell.css:7959, 7969 | ui/changes_panel.rs:790-799, 840-846 | layout | sure |
| ChangesPanel | Commits list: Electron has a "Commits" header with its count in mono, rows padded 5/10 with the subject over a mono meta line, the chosen one on `--lc-bg-control` in primary. Rust: bare text buttons with the subject only, no header, no chosen state | ChangesPanel.tsx:169-190; shell.css:8022-8046 | ui/changes_panel.rs:790-799 | missing / state | sure |
| ChangesPanel | **File head.** Electron: a sticky full-width bar (`top:0`), padding 6/10, `--lc-bg-chrome`, a hairline under it, 13px: the 12px chevron, the **file name** in 600, its **folder** in mono 11 muted, then the counts mono 11 pushed right. Rust: a rounded (7) `hover-surface` pill, not sticky, padding 6/8: the chevron, the **whole path** in mono 12/500, then the **status word** ("modified", 13 muted, which Electron does not show) and the counts left-aligned after it; plus a copy button at the right that Electron's head doesn't have | ChangesPanel.tsx:245-262; shell.css:8171-8201 | ui/changes_panel.rs:859-880, 921-930 | layout / words / extra | sure |
| ChangesPanel | Files are separated by a hairline in Electron (`.lc-changes__file + .lc-changes__file`) and run edge to edge; Rust's panel is padded 16 with a 12px gap, so the diffs sit inset in a padded column | shell.css:8168; | ui/changes_panel.rs:1085-1094 | layout | sure |
| ChangesPanel | Head row: Electron `.lc-viewer__head` padding 8/12 with a hairline under it, gap 4, icons 13px in `lc-viewer__action` (padding 3, radius 7, muted, hover `bg-control`). Rust: gap 10, pb 6 with the hairline, rune_kit head icons; Show files on is `bg-selected` where Electron's `.is-on` is `--lc-bg-control` and primary | shell.css:21152-21186, 7900, 7915 | ui/changes_panel.rs:396-409 | size / colour | sure |
| ChangesPanel | Branch "base → branch": Electron 13px (`--lc-text-description`) in the mono class, secondary; Rust mono **12**. The line count: Electron 13 mono; Rust uses `line_count_marks` (size not checked) | shell.css:7903, 7911 | ui/changes_panel.rs:408 | size | likely |
| ChangesPanel | "Walk me through it": Electron a **bordered** button (`--lc-border-control`, radius 7, padding 3/9, 13px secondary), hover `bg-control` and primary; shown only when a teammate can walk it **and** a file has been read. Rust: no border, padding 4/8, **14px** (`ty.control`), hover `bg-selected` | shell.css:8065-8085; ChangesPanel.tsx:112 | ui/changes_panel.rs:420-436 | colour / size | sure |
| ChangesPanel | The walkthrough's note on a file: Electron `.lc-changes__why` is a full-width band under the file head (padding 10/12, `bg-raised`, a hairline under it) with an 18px round order number on `bg-control`. Rust: an inset row (px 8) with an 11px mono number | shell.css:8128-8135 | ui/changes_panel.rs:~898-922 | layout / size | likely |
| ChangesPanel | The walkthrough block: Electron `.lc-changes__walkthrough` (not checked in detail). Rust: a `hover-surface` box radius 8 padding 10 with a 14px "X's walkthrough" | ChangesPanel.tsx:197-213 | ui/changes_panel.rs:~811-837 | layout | needs a picture |
| ChangesPanel | **Rust adds turn undo to the panel**: "Undo these changes", "Put back the N files this turn changed…", "Undo" / "Keep them", "Undone: N files put back…", "Turn <id>", and per-version "What <turn> changed" / "The file as it was after <turn>". In Electron those sentences live elsewhere (App.tsx, FileViewer.tsx), not in ChangesPanel | (not in ChangesPanel.tsx) | ui/changes_panel.rs:~726-776, 950-1000 | extra | sure |

## components/CommitChanges.tsx: DIFFERS (7 rows)

Rust: ui/commit_panel.rs (`control` 124, `view` 189; placed at ui/thread_view.rs:1161). The words, the 6 files before "and N more", the three actions in Electron's order with their working words, "Back"/"Done", and when the control shows all match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CommitChanges | **A popover in Electron, a band in Rust.** Electron's `.lc-commit` opens under the Commit button at its right edge (`top: 100% + 6px; right:0`), 380 wide, `--lc-bg-raised-2`, with an edge and a shadow, closing on a click away or Escape. Rust draws it as a full-width card in the conversation header's column (px 24, pb 8), on `p.field`, radius 8, padding 12, no edge, no shadow | shell.css:23480; CommitChanges.tsx:80-97 | ui/thread_view.rs:1161; ui/commit_panel.rs:193 | layout / colour | sure |
| CommitChanges | The button: Electron `lc-button` (30 high, bordered, 13px) with the 13px commit icon and the word "Commit", `is-active` while open. Rust uses `header_button` (look/controls.rs); whether it shows the word and the open state was not checked | CommitChanges.tsx:93-113 | ui/commit_panel.rs:142 | colour | needs a picture |
| CommitChanges | File list: Electron mono 11.5 secondary, the status letter in **amber text** 1ch wide, the path ellipsing, list max 220 high with its own scroll. Rust: the letter 12px secondary, the path **13px interface primary**, no scroll limit | shell.css:23521-23556 | ui/commit_panel.rs:250-258 | size / colour | sure |
| CommitChanges | Head: Electron "Commit N files" 14/500 primary and "on branch" 13 muted. Rust 13/600 and 12 secondary | shell.css:23504-23510 | ui/commit_panel.rs:244-247 | size / colour | sure |
| CommitChanges | "Message" label: Electron mono 11.5 muted; Rust 12 interface secondary. "Write it from the changes" and "and N more": Electron underlined **lime-text links**; Rust secondary text buttons padded 7 | shell.css:23563, 23634 | ui/commit_panel.rs:112-114, 262-268 | colour / size | sure |
| CommitChanges | The message box: Electron 4 lines minimum growing to 18 (field-sizing), padding 8/10, a `--lc-border-card` edge, the focus edge and 3px glow. Rust padding 8 on `p.bg`, no edge | shell.css:23586-23609 | ui/commit_panel.rs:275-288 | colour / state | likely |
| CommitChanges | Commit: Electron a **primary** button, push and pull request `lc-button`. Rust's three are drawn by a local `action` (look not checked); a refusal is `lc-commit__said--refused` in Electron (colour not checked either side) | CommitChanges.tsx:167-180 | ui/commit_panel.rs:291-298 | colour | needs a picture |

## components/DiffView.tsx: DIFFERS (8 rows)

Rust: ui/diff_view.rs `diff_view` with the line drawn by ui/changes_panel.rs:267-382 `code_row`, notes by ui/diff_notes_ui.rs. The logic matches (two hunks until expanded, folded runs of unchanged lines, paired-word marks, the completeness sentence, "the runtime counted … in all"); the drawing does not use the diff tokens at all.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| DiffView | **Row colours are not the diff tokens.** Electron: added rows `--lc-diff-add-bg` (#14251a dark), removed `--lc-diff-del-bg` (#2a1719), on a `--lc-diff-surface` (#16191a) block; their code in `--lc-diff-code`; signs in `--lc-diff-add-mark` / `-del-mark`; changed words `--lc-diff-add-word` / `-del-word`. Rust: rows are `p.green` / `p.red` at 12% (9% light) alpha, context rows `p.bg`, signs `p.green` / `p.red`, words hard-coded hex (#1f4029, #4a2429 / #c5e5cb, #f2c9c4) | shell.css:2480, 2584-2646; tokens.css:335-344 | ui/changes_panel.rs:288-299, 308-323, 359-366 | colour | sure |
| DiffView | **Type.** Electron's whole diff is mono 11.5 at line-height **1.85**. Rust's `code_row` sets no font on its texts, so the code, numbers and signs take the default text style (not mono 11.5), padded 2 top and bottom | shell.css:2480 | ui/changes_panel.rs:359-381 | size | likely (needs a picture: depends on rune's default text style) |
| DiffView | Gutter: Electron a grid of **44px old number, 44px new number, 18px sign**, then the code, numbers right-aligned with 9px after them in `--lc-diff-gutter`. Rust: one string `"{:>4} {:>4}"` in muted, then the sign, with 8px gaps and px 6, so the columns depend on the font's digit width | shell.css:2500, 2594, 2603 | ui/changes_panel.rs:367-379 | layout / colour | sure |
| DiffView | Hunk header: Electron a band, padding 2/12, `--lc-diff-hunk-bg`, hairlines above and below, the range and the heading as two muted spans 12px apart. Rust: one plain muted line "range heading", no band, no rules | shell.css:2489; DiffView.tsx:154-157 | ui/diff_view.rs:91 | layout / colour | sure |
| DiffView | Folded lines: Electron `.lc-diff__fold` is a full-width row (padding 2/12, muted, hover `hover-surface` and secondary) with a fold mark before "N unchanged lines". Rust: 12px secondary text with 7px padding, no mark, no hover | shell.css:2658-2673; DiffView.tsx:158-163 | ui/diff_view.rs:57-59, 121-123 | layout / state | sure |
| DiffView | Foot: Electron centres the statement (or the full-width "show the rest" button with a hairline over it) and pins the copy button at the right, mono 11.5 muted, a hairline on top. Rust: a left-aligned row, copy first, then the statement in 12px; no rule | shell.css:2686-2728 | ui/diff_view.rs:124-140 | layout | sure |
| DiffView | The block's own frame: Electron hairlines above and below the diff on the diff surface; Rust has a 2px gap between rows and no frame | shell.css:2480 | ui/diff_view.rs:84 | layout | sure |
| DiffView | Line notes: Electron shows a 17px **lime "+" button** at a row's left on hover ("Add a note for <who> on this line"), and a noted row gets a 2px lime inset on its left; the note sits indented 106px behind a 2px lime rule. Rust's note drawing is in diff_notes_ui.rs (DiffNotes, half 1 below); whether the hover "+" is drawn was not checked here | shell.css:2513-2557; DiffView.tsx:198-222 | ui/diff_view.rs:114; ui/diff_notes_ui.rs | state | needs a check |

## components/Keycaps.tsx: DIFFERS (3 rows)

Rust: ui/keyboard_sheet.rs:31-46 `caps` (key words from crate::keyboard_shortcuts `keycaps`: the Mac marks, arrows and "or" match). Electron also uses Keycaps in the command palette's hints, which Rust does not draw (CommandPalette above).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| Keycaps | **The cap.** Electron `kbd`: min 22 wide, **21 high**, padding 0 6, a `--lc-border-control` edge, radius **6**, `--lc-chip-bg`, an inset 1px bottom shadow (the key's lip), the system font at **11.5/500**. Rust: px 5 py 1, radius **4**, `p.field`, a hairline edge, no lip, 12/400 | shell.css:25176 | ui/keyboard_sheet.rs:40 | size / colour | sure |
| Keycaps | Spacing: Electron 3px between caps in a chord, 8px between chords, "or" with 5px after it at mono 11.5 muted; the group is right-aligned and at most 60% of the row. Rust: 4px between everything, "or" 12px interface, a fixed 220-wide row | shell.css:25173-25175 | ui/keyboard_sheet.rs:33-37 | layout / size | sure |
| Keycaps | Order of a chord's caps and the split on "+" or space match; Electron keeps a single-character key ("+" itself) whole, which Rust's `keycaps` was not checked for | Keycaps.tsx:20 | keyboard_shortcuts::keycaps | behaviour | needs a check |

## components/LineCounts.tsx: DIFFERS (1 row)

Rust: ui/changes_panel.rs:250-266 `line_count_marks` (and activity_drawers.rs, see ActivityCard). The words match: "+N", "−N", a space between, nothing for zero.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| LineCounts | Colours: Electron `--lc-diff-add-mark` (#7fc97f dark) and `--lc-diff-del-mark`. Rust `p.green` and `p.red` (the general green and red, not the diff marks) | shell.css:2650-2654 | ui/changes_panel.rs:252-262 | colour | likely (needs the palette's values side by side) |

## components/KeychainNote.tsx: DIFFERS (3 rows)

Rust: src/keychain_note.rs (the words, exact) drawn at main.rs:3222-3238.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| KeychainNote | **Shape.** Electron `.lc-diagnostic`: no fill, a 2px `--lc-border-card` rule on its left with 8px before the words, sitting with the other notices in the thread column (App.tsx:10758). Rust: a full-window-width band across the **top of the whole app**, padding 10, filled with amber at 20% | shell.css:10609; App.tsx:10758 | main.rs:3222-3240 | layout / colour | sure |
| KeychainNote | Electron puts a 12px **shield icon** before the sentence; Rust has none | KeychainNote.tsx:13 | main.rs:3232-3238 | missing | sure |
| KeychainNote | Words: Electron 13px in `--lc-amber-text`; Rust 12px in `p.amber` | shell.css:10609, 19019 | main.rs:3234-3235 | size / colour | sure |

## components/ListWindow.tsx: DIFFERS (3 rows)

Rust: ui/sidebar.rs:1066-1079 (`list_window_count`, `list_more_label`, LIST_PAGE 80) and 1550-1567 (the button). `WhenNear` (drawing a face only once its row is near) has no Rust counterpart, which is invisible.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ListWindow | **More rows load by themselves in Electron** once the "N more conversations" button comes within 600px of view (IntersectionObserver). Rust adds a page only when it is pressed | ListWindow.tsx (ListMore effect) | ui/sidebar.rs:1564-1566 | behaviour | sure |
| ListWindow | The button: Electron 28px high, text indented **28px** (under the row titles), radius 7, muted, hover `hover-surface` with the words going `--lc-text-name`. Rust: py 8, px **10**, radius 8, hover fill only | shell.css:20505-20518 | ui/sidebar.rs:1554-1562 | size / state | sure |
| ListWindow | Size: both 11.5px (`.lc-row__meta`); Rust sets lh 15. Matches | shell.css:383 | ui/sidebar.rs:1561 | — | — |

## components/MathTex.tsx: DIFFERS (2 rows)

Rust: src/math_tex.rs: RaTeX (a Rust KaTeX layout port) drawn to a PNG, with the written TeX kept when it cannot be read, as Electron does.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| MathTex | Ink: Electron's math takes the text colour (`--lc-text-primary` for display, the surrounding colour inline, `inherit` in a quote) at 1.08em. Rust bakes a fixed near-white / near-black into the PNG, so math in a quote or a muted line does not take that line's colour | shell.css:22392-22422 | src/math_tex.rs:34-41 | colour | sure |
| MathTex | Display math: Electron margins 6/0/10 and scrolls sideways when wide. Rust is a picture; its margins and what happens when wider than the column were not traced | shell.css:22392 | src/math_tex.rs (prepare_math_markdown) | layout | needs a picture |

## components/ChatGlyphs.tsx: MATCHES

PlusGlyph, ArrowUpGlyph and ChevronGlyph are 16px stroke icons; Rust draws the composer's plus, send arrow and chip chevrons from look/icons.rs (the composer box was compared in Composer above). No difference found from code.

## components/CommandText.tsx: MATCHES

Rust: ui/approval_card.rs:103 and ui/home_panel.rs:2019 hold a command together at its flags the same way (a flag never broken from its dashes).

## components/ColouredCode.tsx: DIFFERS (2 rows)

Rust: highlighting is `rune_kit::syntax::highlight` (rune_kit is not in this tree). Reply code blocks use its own paints (ui/reply_actions.rs:29-39); the diff maps its kinds to colours in ui/changes_panel.rs:338-352. Electron's colours are the shiki token variables (shell.css:1544).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ColouredCode | In a diff, Electron: keywords `--lc-violet-text`, **functions `--lc-blue-text`**, constants `--lc-amber-text`, strings `--lc-green-text`, comments and **punctuation muted**, everything else **`--lc-text-secondary`** (and the changed rows' code `--lc-diff-code`). Rust: keywords, types **and functions** a hard-coded violet (#b6a1e8 / #6c42a8), strings `p.green`, numbers `p.amber`, comments muted, everything else **`p.text`** (primary); no punctuation colour | shell.css:1544-1563, 2631 | ui/changes_panel.rs:338-356 | colour | sure |
| ColouredCode | In replies the paints come from rune_kit, which is outside this tree, so whether they use the token colours could not be checked | shell.css:1544 | ui/reply_actions.rs:29-39 | colour | could not check |

## components/DiffNotes.tsx: MATCHES

This file is only the React context (notes, add, remove, who); it draws nothing. Rust keeps the same state in ui/diff_notes_ui.rs `Notes`. How a note is drawn is a DiffView row: Rust's "Add a note" is a muted 12px "+" text (px 6, hover `raised`) where Electron's is a 17px **lime** square button shown on hover (shell.css:2513, ui/diff_notes_ui.rs:81-90).

## components/FileTypeIcon.tsx: DIFFERS (2 rows)

Rust: ui/changes_panel.rs:1096-1148 `kind` (the same extension table, used in the Changes file tree).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| FileTypeIcon | **No badge is drawn.** Electron: a 16x14 coloured tile, radius 3, the letters in mono **700 8px** (JS on `--lc-filetype-js`, TS on `-ts` with light ink, PY, RS, GO, …; data and shell files an outlined tile), a 14px page glyph (filled `--lc-filetype-doc`, two lines) for documents, a 14px picture glyph for images, the file icon otherwise. Rust puts the letters (or "▤", "▧", "▫") **as text before the name** in the tree row's button: same size and colour as the name, no tile, no colours | shell.css:2264-2326; FileTypeIcon.tsx:43-66 | ui/changes_panel.rs:702-713, 1096-1148 | missing / colour | sure |
| FileTypeIcon | Where it is used: Electron draws FileTypeIcon in the Changes tree, the activity file rows and the handed-files cards; Rust's `kind` is used only in the Changes tree | FileTypeIcon.tsx (imports) | ui/changes_panel.rs:702 | missing | likely |

## components/Beam.tsx: DIFFERS (1 row; needs a picture)

Rust: ui/home_panel.rs:1048-1075 `cover_beam` (HomeCover's machine beam, a canvas light turning once every 4s, clipped to a 1.5px rim, off under reduced motion) and the composer's stop beam (tests in ui/stop_beam_ui_tests.rs; drawn in ui/thread_view.rs). Electron's `Beam` wraps the `border-beam` library (`size` sm / md, `strength`) for the stop button and uses its own CSS conic light (`.lc-coverbeam__light`, 0→0.75 white over 54-78% of the turn) for the cover.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| Beam | The cover light's gradient and the stop beam's library look (glow width, colours, strength 1 / 0.85) cannot be compared from code: Rust draws its own `beam_light` canvas, Electron uses CSS and the border-beam package | shell.css:5074-5100; Beam.tsx | ui/home_panel.rs:1051-1075 | colour | needs a picture |

## components/AgentMark.tsx: DIFFERS (6 rows)

Rust: ui/agent_card_ui.rs `chip_card` / `draw` / `usage_meters` (Composer's AgentCard, shown over the model chip, ui/thread_view.rs:418). The 232 width, the 10/12/11 padding, the 9px gap, radius 10, `border-card` on `bg-raised`, the 16px mark, the 4px bar with secondary / amber / red fills, and the words ("reset since", "resets …", "% left") match. Electron's `AgentMark` itself (a 15px mark in a 3px-padded hover chip, its card shown on hover) is used on FirstLaunch; see that component.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| AgentMark | Card shadow: Electron `--lc-shadow-pending`; Rust none | shell.css:6810 | ui/agent_card_ui.rs:44 | colour | sure |
| AgentMark | The name: Electron 13px **600** `--lc-text-name`; Rust 14px 400 primary | shell.css:6870 | ui/agent_card_ui.rs:41 | size | sure |
| AgentMark | The state ("ready"): Electron **mono 11.5 in `--lc-green-text`**; Rust 13px muted | shell.css:6876 | ui/agent_card_ui.rs:42 | colour / size | sure |
| AgentMark | Percent: Electron mono 11.5 tabular secondary; Rust 13px interface font in the bar's colour | shell.css:6894 | ui/agent_card_ui.rs:107-112 | size / colour | sure |
| AgentMark | "resets …" and the reading under the meters: Electron mono 11.5 muted (the read line 30ch at most, line-height 1.4; "reset since" in secondary). Rust 13px muted, no width limit | shell.css:6924-6938 | ui/agent_card_ui.rs:102, 122, 140 | size | sure |
| AgentMark | Bar track: Electron `--lc-border-card`; Rust `border-hairline` | shell.css:6901 | ui/agent_card_ui.rs:114 | colour | sure |

## components/ArmedButton.tsx: MATCHES

Rust: ui/own_agents_section.rs:17-18, 128-140: the first press arms and says what the second does, a second press within 400ms (SETTLE_MS) is ignored. Its look is whatever class the caller passes, compared with those callers.

## components/AttachedImage.tsx: MISSING in Rust

Electron draws an attached picture's thumbnail (`.lc-thumb`: 22px, radius 3, cover-fit on `bg-raised-2`; 40px radius 4 in an attachment tile) in the composer's attachment tiles, read through `readWorkspaceImage`. Rust's attachment chips (ui/thread_view.rs:899-923) show the file **name only** (12px, padding 4, radius 4, raised with a hairline), or a PDF card; no thumbnail is drawn for an image. (The composer's other tile differences are Composer rows above.)

## components/BrowserToggle.tsx: DIFFERS (1 row)

Rust: ui/browser_panel.rs:42-47 with look/controls.rs:297 `head_toggle`: the 15px globe, pressed while open, disabled with the refusal as its tip.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| BrowserToggle | Words when held: Electron names it "**Browser, on your computer**" when the refusal is the window-only one (in a browser), and "Browser, set by your organization" otherwise. Rust always says "…, set by your organization". (The 30x30 `.lc-headicon` look is the shared head-icon question in App above) | BrowserToggle.tsx:14 | look/controls.rs:298-301 | words | sure |

## components/CheckFixLine.tsx: DIFFERS (4 rows)

Rust: ui/edit_check_card.rs:205-283 `check_fix_line`. The words match ("<command> failed, so Locust sent it back to X" / "still failed … again", "· fix N of M", "What Locust sent").

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CheckFixLine | **No left rule.** Electron: a 2px `--lc-border-button` rule down the left, 10px in, at most 640 wide, set close under the turn above. Rust: a plain full-width column | shell.css:10500-10519 | ui/edit_check_card.rs:228-231 | layout | sure |
| CheckFixLine | Type: Electron's sentence is **13px interface** muted with the **command in mono secondary**; the count mono 11.5 tabular. Rust: the whole sentence in `ty.label` (**mono 10.5**) muted, the command not set apart; the count mono 11.5 | shell.css:10508-10532 | ui/edit_check_card.rs:236-241 | size / colour | sure |
| CheckFixLine | "What Locust sent": Electron a `<details>` summary in mono 11.5 muted (secondary on hover), no arrow glyph. Rust adds "▶"/"▼" before the words, mono 10.5 in **secondary**, no hover | shell.css:10537-10543 | ui/edit_check_card.rs:244-261 | words / colour | sure |
| CheckFixLine | The sent prompt: Electron a bare `<pre>` mono 11.5, at most 320px high with its own scroll. Rust: a filled box (`p.field`, padding 8, radius 6) with no height limit | shell.css:10547 | ui/edit_check_card.rs:263-277 | layout | sure |

## components/CliArtifacts.tsx: DIFFERS (4 rows)

Rust: ui/agents_section.rs:318-353 `artifacts_part` (words from core runtime_artifacts: the fold line, "Locust lists these, it does not run them", path tails with the whole path on hover).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CliArtifacts | Summary, note and kind: the 0.862 group rule makes all three **12px/600 interface `--lc-text-secondary`, sentence case**. Rust: the summary mono 11.5 secondary, the note and kind mono 11.5 **muted** | shell.css:25913-25945 | ui/agents_section.rs:327-347 | size / colour | sure |
| CliArtifacts | The disclosure arrow: Electron draws "›" before the summary, turning 90° when open (120ms), and the summary brightens on hover. Rust has no arrow and no hover | shell.css:2947-2958 | ui/agents_section.rs:327-339 | missing / state | sure |
| CliArtifacts | A row: Electron the kind at least 8ch wide, the name 14px **secondary**, the description 13 muted on **one line with an ellipsis**, the path mono, 8px gaps, 4px padding. Rust: no kind width, the name 13 **primary**, the description 13 **secondary, wrapping** | shell.css:2970-2994 | ui/agents_section.rs:345-351 | layout / colour / size | sure |
| CliArtifacts | Spacing: Electron 8px above the block and 16px clear on the right; Rust a 4px gap column | shell.css:2919 | ui/agents_section.rs:326 | size | sure |

## components/CloudEnvironmentField.tsx: DIFFERS (3 rows)

Rust: ui/claude_cloud_panel.rs:865-905. The words (label, "Optional · ccpool_…", help and invalid sentences) and the 34px field with the amber edge when invalid match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CloudEnvironmentField | The help line: Electron `.lc-cloudtasks__note` 13 **muted**, and it stays muted when invalid (only the field's edge turns amber). Rust secondary, and the invalid sentence turns **amber** | shell.css:22541, 22563 | ui/claude_cloud_panel.rs:897-902 | colour / state | sure |
| CloudEnvironmentField | The field: Electron `.lc-input` (14px interface, `border-card` on raised, radius 8, 0 11 padding, focus glow). Rust: **mono** text, a `hairline` edge, default fill | shell.css:10821 | ui/claude_cloud_panel.rs:882-890 | size / colour | sure |
| CloudEnvironmentField | The block: Electron padding 6/8 with a 4px gap, the label 13px in the inherited colour. Rust no padding, the label 13 primary | shell.css:22553 | ui/claude_cloud_panel.rs:891-895 | size | likely |

## components/DocumentChange.tsx: DIFFERS (4 rows)

Rust: ui/changes_panel.rs:500-594 `document_change_view`. The words match ("No words changed: only spacing or layout did.", Changed / Added / Removed).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| DocumentChange | **Each passage is a card in Electron**: padding 8/12, a `--lc-border-card` edge, radius 10, a fill, 8px apart, the label above the words. Rust: a bare row, the label **beside** the words, 2px padding | shell.css:21554-21563 | ui/changes_panel.rs:577-589 | layout | sure |
| DocumentChange | The label: Electron's group rule makes it 12px/600 interface secondary, sentence case. Rust mono 11/500 muted | shell.css:25913-25945, 21573 | ui/changes_panel.rs:584-586 | size / colour | sure |
| DocumentChange | The words: Electron in the **prose face at the prose size**, line-height 1.6, primary. Rust in the default text style | shell.css:21580 | ui/changes_panel.rs:526-552 | size | likely (needs a picture) |
| DocumentChange | Struck and added words: Electron `--lc-diff-del-word` / `-add-word` grounds with `--lc-diff-del-mark` / `-add-mark` ink, the struck ones **line-through**, radius 3, padding 0 2. Rust hard-coded grounds (#4a2429 / #1f4029, light #f2c9c4 / #c5e5cb), `p.red` / `p.green` ink, **no line-through**, radius 2 | shell.css:21588-21596 | ui/changes_panel.rs:508-572 | colour / state | sure |

## components/DocumentView.tsx: DIFFERS (4 rows)

Rust: ui/reply_actions.rs:~311-352 (the office-document view). The words, the headings (1.15 / 1.05 / 1 with the third in secondary) and the list indent (14 + 18 per level) match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| DocumentView | Face: Electron reads the document in the **prose face** at `--lc-text-prose`, 4px between blocks. Rust in `type_::BODY` (13px interface), 8px between blocks | shell.css:21417 | ui/reply_actions.rs:~313-314 | size | sure |
| DocumentView | List items: Electron hangs a muted "•" 12px before each item. Rust has no bullet | shell.css:21438-21445 | ui/reply_actions.rs:~330 | missing | sure |
| DocumentView | A slide: Electron starts each with a hairline rule above (8px margin, 6px padding), the muted mono "Slide N" beside the 1.05em/600 title. Rust: one heading string "Slide N …" at HEADING_2, no rule | shell.css:21447-21470 | ui/reply_actions.rs:~331-335 | layout | sure |
| DocumentView | Tables: Electron `.lc-table` (prose −2px, tabular, cells padded 4/6 with a hairline under each, no wrap, scrolling sideways). Rust: rows of 100-wide 12px cells that wrap anywhere, 2px apart, no rules | shell.css:19045-19064 | ui/reply_actions.rs:~337-345 | layout / size | sure |

## Shared dialog frame (`.lc-dialog`, applies to every dialog below)

Electron's dialogs share one frame: on `.lc-scrim` (the window below the title bar, `--lc-overlay-scrim` with a backdrop blur, a 160ms fade), a `.lc-dialog` 560 wide (at most the window less 32), `--lc-bg-raised-2`, a `--lc-dialog-edge` edge, radius 14, an inset 1px highlight and `--lc-shadow-palette`; a head at least 56 high, padding 12/12/12/20, a hairline under it, the title 15/600 −0.01em in `--lc-text-name`, and a 28px close × (14px icon, radius 8, hover `hover-surface-strong`, pressed lime); a body padded 18 with 18px gaps (shell.css:10661-10790). Rust has a faithful copy of this frame in `look::controls::dialog` (controls.rs:195-214: 420 wide, radius 14, raised-2, dialog-edge, the highlight and the palette shadow, a 56px head with a hairline), but **its title is 14/600 primary**, it has **no close ×**, and most Rust dialogs do not use it: they draw their own box (radius 10, `raised`, a hairline, no shadow) on `dialog_scrim` (main.rs:3342: flat 55% black over the whole window, no blur, no fade). Rows below say which a dialog uses.

## components/KeyboardSheet.tsx: DIFFERS (6 rows)

Rust: ui/keyboard_sheet.rs `view_on`; the groups and words come from crate::keyboard_shortcuts (the same list).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| KeyboardSheet | **Frame.** Electron the shared dialog, 540 wide, height to fit. Rust its own box: **720 x 780 fixed**, radius 10, `raised`, a hairline, no shadow, no head band | shell.css:10705, 25163 | ui/keyboard_sheet.rs:100-112 | size / colour | sure |
| KeyboardSheet | Head: Electron "Keyboard shortcuts" 15/600 `text-name` with a × close ("Close shortcuts") in a 56px head with a hairline. Rust: the title 13/600 and a **"Close" text button** (12px secondary), in the body's padding, no rule | shell.css:10719-10753; KeyboardSheet.tsx:24-27 | ui/keyboard_sheet.rs:49-60 | words / layout | sure |
| KeyboardSheet | **The row is reversed.** Electron: what it does on the left (inherited 13.5), the keycaps on the **right** (right-aligned, at most 60%), rows 26px high, 4px apart. Rust: the keycaps **first** in a fixed 220 column, then what it does in 12px secondary, padded 6 | shell.css:25166-25167; KeyboardSheet.tsx:34-37 | ui/keyboard_sheet.rs:67-80 | layout / size | sure |
| KeyboardSheet | Group headings: Electron 12/600 secondary, 6px under. Rust 13/600 **primary** | shell.css:25165 | ui/keyboard_sheet.rs:63-67 | size / colour | sure |
| KeyboardSheet | **Rust adds a note under a shortcut the native app lacks** (`lacking_note`, muted 12px). Electron has no such line | (none) | ui/keyboard_sheet.rs:81-92 | extra | sure |
| KeyboardSheet | Groups 16px apart in Electron; Rust 10px between everything | shell.css:25164 | ui/keyboard_sheet.rs:49 | size | sure |

## components/FaceLegend.tsx: DIFFERS (2 rows)

Rust: ui/settings_panel.rs:1184-1232 with core/src/face_legend.rs (the clock, the faces cycled, the label "A teammate's face: …. Show the next one.").

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| FaceLegend | Box: Electron padding **2/6**, a **6px** gap, at least 112 wide, pushed to the row's right (`margin-left:auto`). Rust padding 6, gap 4, no minimum width | shell.css:13096 | ui/settings_panel.rs:~1223-1226 | size / layout | likely (the width and placement need the row's code) |
| FaceLegend | The name: Electron 13px line-height 1.2 secondary, no wrap. Rust 12px secondary | shell.css:13118 | ui/settings_panel.rs:~1229 | size | sure |

## components/ImportDialog.tsx: DIFFERS (7 rows)

Rust: ui/import_dialog.rs `view` (its own box, not the shared dialog frame). The words all match, including the three tips and "folder no longer available" / "probably still open in a terminal".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ImportDialog | Frame: Electron the shared dialog (raised-2, dialog edge, radius 14, highlight and shadow, a 56px head with a hairline, a body padded 18, a **foot band** padded 12/16/12/20 with a hairline on top on `bg-raised`). Rust: one 560 box, padding 20, gap 14, `raised`, a hairline, radius **12**, no shadow, no head or foot bands | shell.css:10705-10790, 11262 | ui/import_dialog.rs:150-158 | layout / colour | sure |
| ImportDialog | Title "Import a conversation" 15/600 `text-name` in Electron; Rust 13/600 primary. "the last 30 days" 13 muted; Rust 12 muted. The close: Electron the 28px × (14px icon); Rust an **18px** icon padded 4 | shell.css:10729, 10738, 10753 | ui/import_dialog.rs:161-181 | size | sure |
| ImportDialog | **The list.** Electron: one bordered list (hairline, radius 8, max `min(420px, 55vh)`), rows padded 8/10 with **hairlines between them**, a 14px **runtime mark** at each row's start, the title **14px** primary, the meta **mono 10.5** muted. Rust: separate **cards** 8px apart (each `p.bg` with a hairline, radius 8), max 340 high, **no runtime mark**, the title 13px, the meta 12px interface | shell.css:22438-22475; ImportDialog.tsx:83-95 | ui/import_dialog.rs:241-311 | layout / missing / size | sure |
| ImportDialog | The Import button: Electron `lc-button` (bordered, 30 high, 13px). Rust a **primary** (filled) button on every row | ImportDialog.tsx:97 | ui/import_dialog.rs:279 | colour | sure |
| ImportDialog | A problem ("It could not be brought in.") is `--lc-amber` 13px in Electron; Rust 12px **red** | shell.css:22483-22491 | ui/import_dialog.rs:200-204 | colour / size | sure |
| ImportDialog | The search: Electron `.lc-input` full width. Rust on `p.bg` with a hairline, radius 8 (see the shared settings controls) | shell.css:22521 | ui/import_dialog.rs:185-195 | colour | sure |
| ImportDialog | The foot note: Electron 13 muted, the Close a `lc-button`. Rust 12 muted, Close a `ghost_button` | shell.css:22483; ImportDialog.tsx:110-111 | ui/import_dialog.rs:330-341 | size | sure |

## components/FeedbackDialog.tsx: DIFFERS (5 rows)

Rust: ui/feedback_dialog.rs `view` (226-340). The words match (placeholder, "Include this conversation", the claims, "Saved to … Send it to …", the refusals).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| FeedbackDialog | Frame: Electron the shared dialog with a head band ("Send feedback" 15/600 `text-name`) and a **foot band** (hairline on top, `bg-raised`). Rust its own 540 box, `raised`, radius 10, the title 13/600 in the body, the buttons in a plain row | shell.css:10705-10790, 11262 | ui/feedback_dialog.rs:236-246, 309-339 | layout / size | sure |
| FeedbackDialog | Buttons: Electron Cancel `lc-button`, **Save as a file and Email ghost buttons** (32 high, border-strong, transparent, 14px), Send primary; the four sit together at the foot's right. Rust: Cancel on the left, a spacer, then Save and Email as `lc-button`-style and Send primary | FeedbackDialog.tsx:139-151 | ui/feedback_dialog.rs:314-337 | layout / colour | sure |
| FeedbackDialog | The text box: Electron `.lc-input` textarea at least 120 high, line-height 1.6, Ctrl/Cmd+Enter sends. Rust `p.field` radius 6; the height and the send chord were not traced | shell.css:20552; FeedbackDialog.tsx:112-122 | ui/feedback_dialog.rs:248-258 | size / behaviour | likely |
| FeedbackDialog | Claims: Electron 13px **muted**, at most 62ch; the refusal `--lc-amber-text`. Rust 12px; the long "Send opens a public GitHub issue…" claim in **secondary** | shell.css:20572 | ui/feedback_dialog.rs:270-305 | size / colour | sure |
| FeedbackDialog | "Include this conversation": Electron a native checkbox with 6px gap, 13px secondary. Rust rune_kit `Checkbox` (look not in this tree) | shell.css:20560 | ui/feedback_dialog.rs:261-262 | colour | needs a picture |

## components/GroupSettingsDialog.tsx: DIFFERS (6 rows)

Rust: ui/group_settings_dialog.rs `view` (139-). Every sentence matches (CLAIM, FOOT, the placeholder, ROUTE_CLAIM, "None — each conversation keeps what it has", Use current / Clear / Save / Clear instructions).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| GroupSettingsDialog | Frame: Electron the shared dialog (head with "Project settings" 15/600 `text-name`, the project's name 13 muted, the 28px ×; a foot band). Rust its own 500 box, `raised`, hairline, radius 12, title 13/600 | shell.css:10705-10790 | ui/group_settings_dialog.rs:193-222 | layout / size | sure |
| GroupSettingsDialog | Section labels ("Standing instructions", "Default route"): Electron 13px in **`--lc-text-name`**. Rust 12px secondary | shell.css:20603 | ui/group_settings_dialog.rs:161-163, 252-254 | size / colour | sure |
| GroupSettingsDialog | The claims: Electron 13px **muted**, at most 62ch. Rust 13px **secondary** | shell.css:20614 | ui/group_settings_dialog.rs:230, 256 | colour | sure |
| GroupSettingsDialog | The foot "Given after the folder's own LOCUST.md." and the count: Electron **mono 10.5** muted. Rust 12px interface muted | shell.css:20608, 20630 | ui/group_settings_dialog.rs:170, 245 | size | sure |
| GroupSettingsDialog | The route line: Electron a 6px **dot** (neutral, **green** once set) before the route words (13 secondary, muted when none, one line). Rust: no dot; the words in a `p.field` box | shell.css:20645-20667 | ui/group_settings_dialog.rs:~258-285 | missing / layout | sure |
| GroupSettingsDialog | The instructions box: Electron `.lc-input`. Rust `p.field` with a hairline, radius 8 (the shared settings controls row) | GroupSettingsDialog.tsx:51 | ui/group_settings_dialog.rs:236-241 | colour | sure |

## components/Inspector.tsx: DIFFERS (8 rows)

Rust: ui/inspector_panel.rs `view` (data from crate::inspector). The tabs (Activity, Details, Artifacts, Receipt), the empty words and the may-do rows' words match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| Inspector | Panel: Electron 344 wide, `--lc-bg-chrome`, a hairline on its **left** only. Rust 340 wide, `p.raised`, a hairline **all round** | shell.css:9320; tokens.css:612 | ui/inspector_panel.rs:419-424 | size / colour | sure |
| Inspector | Head: Electron 60 high, padding 0 14, a hairline under it, "About this reply" 13.5/**500**, a × close icon (13px). Rust: px 12 py 10 with a **boxed** hairline edge, the title 13/400, and a **"Close" text chip** (12px secondary on `p.field`, radius 6) | shell.css:9330-9340; Inspector.tsx:102-106 | ui/inspector_panel.rs:122-148 | layout / words | sure |
| Inspector | Tabs: Electron transparent tabs (padding 5/10, radius 7, 13px **muted**), the chosen one on `--lc-bg-bubble-user` with a `--lc-border-card` edge in primary; the row padded 10/12 with a hairline under it. Rust: every tab **filled** (`p.field`, the chosen `p.selected`), 12px secondary, no edge, no rule | shell.css:9373-9391 | ui/inspector_panel.rs:150-166 | colour / size | sure |
| Inspector | **Rust adds a "Turn N · runtime" switcher** above the tabs' content (one chip per run). Electron's inspector shows the one run it was given | (none) | ui/inspector_panel.rs:~190-205 | extra | sure |
| Inspector | **What happened is a rail in Electron**: a gutter with a 7px dot in the event's tone (pulsing while live) and a line down to the next, then the name 13 primary and the meta mono 11.5 muted, 12px between events. Rust: a stack of **filled boxes** (`p.field`, radius 6, padding 6) with the name in 12px **in the tone's colour** and the meta 12px interface muted; no dot, no line, no pulse | shell.css:9420-9461; Inspector.tsx:79-91 | ui/inspector_panel.rs:222-245 | layout / colour / state | sure |
| Inspector | "What happened" / "What it may do": Electron `.lc-fieldlabel` (13/600 secondary; the first also mono). Rust 12px muted | Inspector.tsx:75, 98 | ui/inspector_panel.rs:214-218 | size | likely |
| Inspector | Receipt and details: Electron `.lc-receipt`, a two-column grid (labels mono 10.5 **uppercase** tracked muted, values 13 secondary, 6/16 gaps). Rust `detail_row`: an 88-wide label at 12px muted in sentence case, the value 12px **primary** | shell.css:2826-2847 | ui/inspector_panel.rs:91-110 | size / colour / words | sure |
| Inspector | Recovery: Rust draws a "Recovery" box (amber label, `p.field`) in the Activity tab; Electron shows a restored mission's facts in the receipt (`restoredMission`); where and how was not compared further | Inspector.tsx:189-205 | ui/inspector_panel.rs:247-262 | layout | needs a check |

## components/FileViewer.tsx: DIFFERS (9 rows)

Rust: ui/reply_actions.rs:1384-1595 `viewer_on` (pane key "file-reader"); the PDF, sheet and page parts come from pdf_pages_ui, sheet_view and reply_page_ui. The version strip for a file changed across turns is drawn only in the Changes panel (ui/changes_panel.rs:596 `version_strip`), not here.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| FileViewer | Pane: Electron `--lc-viewer-width` **clamp(420px, 44vw, 520px)**, `--lc-bg-chrome`, a hairline on its left; a head band, a scrolling body padded 12, and a register foot band. Rust a fixed **340**, `p.sidebar`, one column padded 16 with 12px gaps, no bands | tokens.css:655; shell.css:20883, 21192, 21677 | ui/reply_actions.rs:1490-1497 | size / layout | sure |
| FileViewer | **Head.** Electron one row: a 13px file icon, the name (13.5 primary, one line, the whole path on hover), a spacer, then **icon buttons** (Show in the file manager, Save a copy…, and for a page Point / Reload and a Page/Source segmented control), then the **× close** ("Close the file"). Rust: the name (wrapping), "lines a–b", then **text buttons "Show" and "Save a copy…"**; under the head a **second row of file-menu buttons** (Copy path, Copy relative path, editors…, which Electron keeps in the name's right-click menu), then a **"Close" text** on its own line | FileViewer.tsx:146-200; shell.css:21161 | ui/reply_actions.rs:1396-1508 | layout / words / extra | sure |
| FileViewer | **The version strip is missing here.** Electron shows "CHANGED IN N TURNS" with a 22px chip per turn and "Now" under the head (the chosen one on `--lc-bg-bubble-user` with a card edge), plus "what <turn> changed" / "the file as it was" switches. Rust's viewer has none (they are in the Changes panel only) | FileViewer.tsx:143-225; shell.css:21497-21538 | ui/reply_actions.rs (none); ui/changes_panel.rs:596 | missing | sure |
| FileViewer | Code: Electron a `<pre>` in mono 11.5, line-height 1.6, secondary, **coloured** (ColouredCode), scrolling sideways (no wrap). Rust: each line a 12px **interface-font** string "NNNN  text" in primary, **wrapping anywhere**, **no colouring**, the asked-for lines on `p.selected` | shell.css:21484; FileViewer.tsx:259 | ui/reply_actions.rs:1555-1586 | size / colour / layout | sure |
| FileViewer | Electron shows line numbers nowhere in the viewer (the code is the file as is); Rust prefixes every line with its number and starts 4 lines above the asked range | FileViewer.tsx:259 | ui/reply_actions.rs:1557-1564 | extra | sure |
| FileViewer | The register: Electron's sentence ends "**Reveal shows where it is in the Finder / Windows.**" and reads "This page runs here, in a frame of its own: it cannot reach Locust, your files or your accounts." for a running page; a foot band (padding 8/12, hairline on top, 13 muted). Rust: only the first sentence, at 12px, in the column | FileViewer.tsx:387-396; shell.css:21677 | ui/reply_actions.rs:1595, 1588 | words / layout | sure |
| FileViewer | The copy button: Rust draws a copy button above the code; Electron's viewer head has no copy (Save a copy… instead) | FileViewer.tsx:116-131 | ui/reply_actions.rs:1575 | extra | sure |
| FileViewer | A page: Electron a Page / Source `.lc-segmented` in the head, the point-at hint "Click a part of the page to ask about it. Esc stops." over the page. Rust: a page control and a "Source" tab in a row in the column, and RUNS_APART under them | FileViewer.tsx:86-112, 227-240 | ui/reply_actions.rs:1513-1523 | layout | likely |
| FileViewer | A refusal: Electron a `.lc-diagnostic` amber (left rule) under the head; Rust 12px amber text | FileViewer.tsx:137 | ui/reply_actions.rs:1499-1501 | layout | sure |

## components/AddConnector.tsx: DIFFERS (7 rows)

Rust: ui/add_connector.rs:258-445 (`section`), called from Settings › Connectors. The words match, except the two bridge-failure sentences (Rust shows core's own message instead, which may be fine). The flow (closes when every agent added or had it, Undo replaces the added rows) matches.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| AddConnector | **The form has no box.** Electron's form is a 2-column grid (Name and "It runs as" side by side, the rest full width), padded 8/12, a `--lc-border-card` edge, radius 10, on `--lc-bg-raised`. Rust is one plain column, 12px gaps, no edge, no fill, every field stacked | shell.css:8486-8507 | ui/add_connector.rs:328-389 | layout / colour | sure |
| AddConnector | "It runs as": Electron a `.lc-segmented` track (2px padding, radius 9, `--lc-segment-track`, 32px buttons, the chosen one on `--lc-segment-thumb` in primary). Rust two separate `.lc-button`s 6px apart, the chosen one lime (`Tone::Active`) | shell.css:3608-3640, 8513 | ui/add_connector.rs:282-287, 338-344 | layout / colour | sure |
| AddConnector | Field labels: Electron `.lc-fieldlabel` 13/600 secondary. Rust `type_::LABEL` 12/400 secondary | shell.css:10815 | ui/add_connector.rs:230-232 | size | sure |
| AddConnector | Inputs: Electron 34 high, padding 0/11, `--lc-border-card` edge, a focus ring. Rust padding 8 all round, no border drawn | shell.css:10821-10846 | ui/add_connector.rs:238-248 | size / state | likely |
| AddConnector | Agent toggles ("Give it to"): Electron 28 high, radius **7**, padding 0/8, chosen = **lime** edge and tint with primary words; off = transparent, control edge, mark muted. Rust radius **999 (pill)**, padding 0/10, chosen = control fill, off = hairline edge at **55% opacity** | shell.css:8524-8548 | ui/add_connector.rs:290-319 | colour / size / state | sure |
| AddConnector | Actions: Electron right-aligned (Cancel, then Add). Rust left-aligned row | shell.css:8550 | ui/add_connector.rs:375-388 | layout | sure |
| AddConnector | **Results list.** Electron (settings pane) rows on a grid 112px state / who / detail, padded 10/0, a hairline above the list and under each row, no fill; the state in 12/500 sentence case ("Added") with a 3px tone dot. Rust: a bordered box radius 8, rows padded 10, the state in **UPPERCASE in a hairline pill**, the who at 12 (`LABEL`), the detail 13 secondary under it | shell.css:7790-7831, 13243-13254, 26142-26171 | ui/add_connector.rs:392-416 | layout / words / size | sure |

## components/AutomationsScreen.tsx: DIFFERS (12 rows)

Rust: ui/routines_panel.rs:526-1090 (`view`, `routines_header`, `empty_shelf`, `login_note_on`). The header (60px, bg-chrome, hairline, title + meta, Import routine / New routine ghost buttons at the end) and the empty-shelf words match. The rows are where it was redrawn.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| AutomationsScreen | **The list is one card of rows in Electron, separate boxes in Rust.** Electron `.lc-routinelist.lc-settingcard`: one card (card edge, radius 10, raised), 24 in from each side, rows padded 6/8 with a `--lc-border-card` line between them. Rust: each routine its own `p.raised` box padded 12, **no edge, no radius**, 12px apart | shell.css:12472, 17393, 17474-17480 | ui/routines_panel.rs:785-792, 529 | layout / colour | sure |
| AutomationsScreen | **A row is one line in Electron, a stack in Rust.** Electron's row is a grid: 22px teammate face, the name (14/500 `--lc-text-name`) with its meta under it (13 mono muted, one line with an ellipsis), the schedule chip, Run, then Export / Pause / Edit / Remove at the end. Rust: the name (13 primary), the chain line (12 secondary, wrapping), the schedule line, then **a row of buttons along the bottom right** | AutomationsScreen.tsx:289-409; shell.css:17393, 17441-17466 | ui/routines_panel.rs:785-892 | layout / size | sure |
| AutomationsScreen | The teammate's face (22px) at the start of each row is missing in Rust; so is the 20px face on each savable-conversation row | AutomationsScreen.tsx:242, 297; botSizes.ts:49-51 | ui/routines_panel.rs:785-800, 1073-1079 | missing | sure |
| AutomationsScreen | **The schedule chip is missing.** Electron puts the schedule in a bordered chip (border-strong, radius 7, 13 muted, padding 2/4), "no schedule" when none. Rust writes it as a 12px line, **amber** when paused, missed or waiting, and writes nothing when there is no schedule | AutomationsScreen.tsx:344-346; shell.css:17490 | ui/routines_panel.rs:812-815 | layout / colour / words | sure |
| AutomationsScreen | **Icons became words.** Electron: Run and Export are words; Pause/Resume, Edit and Remove are 28px icon buttons (pause/play, pencil, ×) with titles ("Pause: it stops going on its own; Run still runs it", "Edit routine", "Remove routine"). Rust: five text ghost buttons "Edit", "Save as file", "Pause"/"Resume", "Remove", "Run", none of the titles | AutomationsScreen.tsx:365-408; shell.css:17683 | ui/routines_panel.rs:854-891 | words / layout | sure |
| AutomationsScreen | "Export" is called **"Save as file"** in Rust (its accessible name is still "Export …") | AutomationsScreen.tsx:365 | ui/routines_panel.rs:861 | words | sure |
| AutomationsScreen | **Remove does not ask.** Electron's Remove is an ArmedButton: the first press asks "Remove for good?", and it is disabled while the routine waits for review. Rust's "Remove" removes on the first press, at any time | AutomationsScreen.tsx:399-408 | ui/routines_panel.rs:876-887 | behaviour / state | sure |
| AutomationsScreen | Pause shows only on a routine with a schedule in Electron; Rust shows Pause/Resume on every routine | AutomationsScreen.tsx:377 | ui/routines_panel.rs:864-875 | extra / state | sure |
| AutomationsScreen | Colours swapped: "Last run: …" is **amber** in Electron, muted in Rust; the "waits for you" line is **muted** in Electron, amber in Rust | shell.css:17419-17434 | ui/routines_panel.rs:817-819, 896-898 | colour | sure |
| AutomationsScreen | The two add rows ("Save a routine from a finished conversation", "Start from a template"): Electron rows of the same card, transparent, a card-colour line on top, an 18px box with a + icon (border-strong, radius 7), the meta in mono; hover `--lc-bg-raised-2`. Rust: separate raised boxes with a "+" text glyph, meta in 12 interface, hover `p.selected` | shell.css:17656-17681 | ui/routines_panel.rs:922-984 | layout / colour / state | sure |
| AutomationsScreen | The empty shelf's savable card: Electron a card (edge, radius 10, padding 2), rows padded 6/8 with hairlines between and a hover; "Save as routine" a `.lc-button`. Rust: radius 8, padding 8, no edge, no row lines or hover, and **"Save as routine" is bare 13px secondary text** (the `button()` helper draws no box) | shell.css:3063-3086 | ui/routines_panel.rs:368-373, 1066-1083 | layout / state | sure |
| AutomationsScreen | The foot note: Electron has a 12px clock icon before "Routines run while Locust is open…" at 13 muted, 16 above it, and On/Off a link. Rust no icon, 12px, and On/Off the bare-text button. Also the editor and the import, export, run and template dialogs are drawn **in the page column above the list** in Rust, where Electron opens dialogs (RoutineDialog etc., not on this list) | AutomationsScreen.tsx:481-490; shell.css:11605 | ui/routines_panel.rs:268-281, 529-542 | missing / layout | sure (note) / likely (dialogs) |

## components/BackgroundRuns.tsx: DIFFERS (8 rows)

Rust: ui/background_runs.rs:128-320 (`view`, `header_badge`), placed in the right-hand pane row by main.rs:3177 and the badge by main.rs:3208. Every word matches (constants at background_runs.rs:13-22).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| BackgroundRuns | **How you get there.** Electron opens it from a Sidebar entry carrying the live count (and from choosing Background in the composer). Rust adds a **full-width band under the title bar**, raised with a hairline, holding a ghost button "In the background · N live", shown whenever there is a run or a note | App.tsx:9401-9403, 10990 | ui/background_runs.rs:128-158; main.rs:3208 | extra / layout | sure |
| BackgroundRuns | Pane: Electron `.lc-viewer.lc-beside`: `--lc-viewer-width` (clamp 420–520), `--lc-bg-chrome`, a hairline on its left only. Rust a column padded 16/12 on **`p.raised` with a hairline all round**, its width not set (takes what the pane row gives it) | shell.css:20883, 20913; tokens.css:655 | ui/background_runs.rs:185-194 | colour / size | sure (fill) / needs a picture (width) |
| BackgroundRuns | Head: Electron a band (padding 8/12, a hairline under it): a 14px **clock icon**, "In the background" 13.5 primary, "Claude Code" mono 11.5 **muted**, a spacer, then a **× icon** close. Rust no icon, no band or line, the title at 14, "Claude Code" mono secondary, and a **"Close" text** ghost button right after the words (no spacer) | BackgroundRuns.tsx:39-49; shell.css:21152-21161, 20924 | ui/background_runs.rs:167-181 | missing / words / size / colour | sure |
| BackgroundRuns | The trade line and the empty line: Electron 13 **muted**; Rust 13 secondary | shell.css:22541 | ui/background_runs.rs:218-235 | colour | sure |
| BackgroundRuns | A run: Electron is an unboxed section with a **hairline under it** (padding-bottom 12, 12 between runs, list padded 12). Rust a box with a **hairline all round**, padded 10/8, 8 apart | shell.css:22534, 22566 | ui/background_runs.rs:290-297, 172 | layout | sure |
| BackgroundRuns | The prompt: Electron at the body size, primary, **clamped to 3 lines**. Rust 14 primary, every line shown | shell.css:22573 | ui/background_runs.rs:298-303 | size / layout | sure |
| BackgroundRuns | The state line: Electron starts a live run with a **7px amber dot that breathes**, then the state words, then "· 2m ago" in mono; it is **lime** for a finished run and **amber** for blocked or failed. Rust: the words only, always secondary, no dot, no "ago" | BackgroundRuns.tsx:71-75; shell.css:22580-22600 | ui/background_runs.rs:304-310 | missing / colour / state | sure |
| BackgroundRuns | Buttons: Electron uses `.lc-button` for Open, Stop, Show and Remove, and the **primary button** for "Open it to answer". Rust: "Open it to answer" a **lime** `Tone::Active` button, Stop / Show / Remove **ghost buttons** (32 high, border-strong, 14px) | BackgroundRuns.tsx:77-86 | ui/background_runs.rs:241-285 | colour / size | sure |

## components/BenchmarksScreen.tsx: DIFFERS (9 rows)

Rust: ui/benchmarks_panel.rs:22-304 (`view`, `render_across`, `render_row`). The words all match (the two MISSes are an aria-label and a title). Unlike Routines and Board, this screen does not use the shared screen header.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| BenchmarksScreen | **Header.** Electron `ScreenHeader`: 60 high, padding 0/24, `--lc-bg-chrome`, "Benchmarks" at **20/650**, the meta at 13 muted, no buttons. Rust: padded 20/14 with no set height, **no chrome fill**, the title at **16/600**, the meta in mono 10.5 (`ty.label`), and an **extra "Back" button** at the end | shell.css:11529, 26130, 25967; BenchmarksScreen.tsx:124-127 | ui/benchmarks_panel.rs:44-70 | size / colour / extra | sure |
| BenchmarksScreen | Empty: Electron `.lc-empty`, centred, no box, both lines 13 **muted**. Rust a **raised box** (radius 8, hairline, padding 18), the first line 13 **primary**, the second mono 10.5 | shell.css:3342, 5776, 3020 | ui/benchmarks_panel.rs:74-95 | layout / colour / size | sure |
| BenchmarksScreen | The list: Electron one `.lc-settingcard` (card edge, radius 10, raised) 24 in from each side, rows edge to edge with a card-colour line between. Rust a raised box (hairline, radius 8) **padded 10** with rows **6 apart**, each row radius 6 filled `p.bg` (darker boxes inside the box) | shell.css:12472, 17509, 17522-17538 | ui/benchmarks_panel.rs:103-114, 275-283 | layout / colour | sure |
| BenchmarksScreen | A row: Electron a grid of 22px **face** (the teammate, or a target icon), the question (14/500 `--lc-text-name`) over the meta (mono 11.5 muted), the chip, the **"ago"** (mono 11.5 muted), and a **chevron**. Rust: question (13.5/**600** primary) over the meta (mono 10.5), then the chip; no face, no ago, no chevron | BenchmarksScreen.tsx:144-179; shell.css:17552-17645 | ui/benchmarks_panel.rs:275-297 | missing / size | sure |
| BenchmarksScreen | Row hover: Electron `--lc-bg-raised-2` and the chevron turns primary. Rust `hover-surface` | shell.css:17542-17550 | ui/benchmarks_panel.rs:283 | state | sure |
| BenchmarksScreen | **The leader chip.** Electron: a bordered chip (border-strong, radius 7, 13 muted) holding the leader's name(s) in secondary (cut at 26ch, "tie" never cut), a **44×4 green meter** filled to the score, and the score in mono **green**. Rust: a lime `.lc-chip` pill ("Name · 82"), mono 11, no meter, no green | BenchmarksScreen.tsx:166-176; shell.css:17588-17638 | ui/benchmarks_panel.rs:262-269; look/controls.rs:101-112 | layout / colour / missing | sure |
| BenchmarksScreen | Running and "not scored yet" chips: Electron the same bordered chip (radius 7, mono, secondary for running). Rust: running is a **lime pill** (radius 999, lime tint and edge) with mono 11 primary; not-scored a `.lc-chip` pill | shell.css:17588-17600 | ui/benchmarks_panel.rs:257-271 | colour / layout | sure |
| BenchmarksScreen | "Across your benchmarks": Electron a `.lc-settingcard` padded 8, the label mono 10.5 tracked 0.06em, a real `.lc-table` (cells padded 4/6, hairline under each row, header 500 secondary, numbers tabular, the best score 600 green). Rust a raised box padded 14 radius 8 with **flex rows** (Model column grow 2, others grow 1), header in mono 10.5 muted, cells 13 primary, no row lines; best score green but not bold | shell.css:17514, 14524, 19050-19078, 14769-14773 | ui/benchmarks_panel.rs:127-228 | layout / size | sure |
| BenchmarksScreen | The note under the table: Electron 12 interface muted; Rust mono 10.5 muted (`ty.label`) | shell.css:14555 | ui/benchmarks_panel.rs:228 | size | sure |

## components/BesideConversation.tsx: DIFFERS (7 rows)

Rust: ui/beside.rs:47-157 (`beside_panel`). It is a much thinner port: the head plus the turn's asked and answered text, not a Thread.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| BesideConversation | **The body is not a Thread.** Electron renders the whole `Thread` beside (earlier turns, tool steps, hand-offs, peer messages, errors, cancelled state, the restored mission). Rust draws the prompt in a your-bubble box, then each user/assistant text as a 13px line (`beside_lines`); no tool steps, no earlier turns, no errors | BesideConversation.tsx:77-102 | ui/beside.rs:37-45, 58-82 | missing / layout | sure |
| BesideConversation | Pane: Electron `--lc-viewer-width` (clamp 420–520) on `--lc-bg-chrome`. Rust a fixed **320** on `p.sidebar` | shell.css:20883, 20913; tokens.css:655 | ui/beside.rs:89-91 | size / colour | sure |
| BesideConversation | Head: Electron starts with the owner's **22px face** (working while the run goes); Rust has no face | BesideConversation.tsx:64; botSizes.ts:53 | ui/beside.rs:94-105 | missing / state | sure |
| BesideConversation | Head band: Electron padded 8/12 with a **hairline under it**; the name 13.5 primary, the title mono 11.5 muted. Rust padded 12/10, no line, the name 13/**600**, the title 12 interface muted | shell.css:21152-21161, 20924 | ui/beside.rs:92-110 | size / layout | sure |
| BesideConversation | Open here / Close: Electron **icon buttons** (maximize, ×; 13px, padding 3, radius 7, muted, hover primary on bg-control) with titles "Open it here, to answer it" and "Close". Rust: the **words "Open it here" and "Close"** as 12px text, no hover | BesideConversation.tsx:70-75; shell.css:21173-21190 | ui/beside.rs:111-132 | words / layout / state | sure |
| BesideConversation | **Extra visible line:** Rust draws its accessible name "Beside: <title>" as a muted 12px line under the head; in Electron that is only the `aria-label` | BesideConversation.tsx:62 | ui/beside.rs:135-143 | extra / words | sure |
| BesideConversation | The prompt box: Rust padding 12, radius 8, `your_bubble`, 13px. Electron's prompt is the Thread's own user bubble (see the Thread audit in half 2); not compared further here | BesideConversation.tsx:79 | ui/beside.rs:60-74 | layout | needs a picture |

## components/Bot.tsx: DIFFERS (2 rows; needs a picture)

Rust: src/look/bots.rs (drawing, 1441 lines), src/look/bot_stage.rs (clock, power-on, glances, pointer pull, CRT flick), core/src/bot_rig.rs and bot_spec.rs (the rig and the 23 shapes, the geometry of bot-avatars 0.2.2). The behaviour Bot.tsx names is all ported and cited line by line in bot_stage.rs (first draw before the clock, power-on once per face per session, the 1.5 s glance hold, the pointer pull, the CRT rule, the mood poses). Whether it LOOKS the same cannot be settled from code, because the two draw with different painters.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| Bot | **Different painter.** Electron draws every bot with the library's own `drawBotAvatarFrame` on a canvas 2× the box (`lc-bot__supersample`), its body shaded by the library's `warmBotAvatarPlastic` (plush pile included). Rust re-draws the outline, faces and chest mark as vector paths on rune's `Shape`, with its own `draw_plastic_sheen`. Shading, edge softness and the plastic's highlights are likely to differ; compare a picture of the same bot at 22, 40 and 96px | Bot.tsx:1782-1800, 2255-2260, 2335 | look/bots.rs:301, 716-747 | colour / layout | needs a picture |
| Bot | The overscan: Electron draws on a canvas `BOT_AVATAR_OVERSCAN` times the box, pulled back by negative margins, so a hop or a turn is never clipped. Rust has the constant in the rig (bot_stage.rs / bot_rig.rs) but whether a hop is clipped at the slot's edge in every place a face is drawn was not checked | Bot.tsx:2255, 2509 | look/bot_stage.rs; core/src/bot_rig.rs | layout | needs a picture |

## components/BrowserPanel.tsx: DIFFERS (13 rows)

Rust: ui/browser_panel.rs:292-534 (`view`), the point button from ui/page_points_ui.rs:57. **This is the roughest port on the list so far**: every control is bare text with `on_press`, and the panel has none of Electron's bands, icons or hairlines. 18 of its strings are missing.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| BrowserPanel | Pane: Electron `.lc-viewer` (`--lc-viewer-width`, `--lc-bg-chrome`, a hairline on the left), bands stacked edge to edge with hairlines between. Rust a fixed **440** (min 240) on **`p.field`**, padded 10 with 8px gaps, no hairlines | shell.css:20883, 24672; tokens.css:655 | ui/browser_panel.rs:303-310 | size / colour / layout | sure |
| BrowserPanel | Head: Electron "Browser" 13.5 primary, the partition in **mono 11.5 muted** (a teammate's: secondary with a **6px hue dot**), a spacer, a **+ icon** (New tab) and a **× icon** (Hide browser), titles on both. Rust "Browser" at the default size, the partition 12 interface muted with no dot, then a **"+" text glyph** and the words **"Hide browser"** right after it (no spacer), no titles | BrowserPanel.tsx:203-255; shell.css:24673-24684 | ui/browser_panel.rs:311-329 | layout / words / missing | sure |
| BrowserPanel | New-tab menu: Electron opens a band (raised, hairline under) of **bordered buttons** "New tab" and "As <name>" with each teammate's **hue dot**; only shown when there are profiles (otherwise + opens a tab at once). Rust a column of bare text: "New tab", "**New tab as** <name>", and one line per teammate "**<name> · Own browser sign-ins: on/off**" (a switch Electron keeps in teammate settings) | BrowserPanel.tsx:222-287; shell.css:24686-24688 | ui/browser_panel.rs:339-395 | words / extra / layout | sure |
| BrowserPanel | **Tabs:** Electron a tab strip with a hairline under it, each tab 13px padded 6/8, up to 200px with an ellipsis, the chosen one on `--lc-bg-selected` in primary, a teammate's tab underlined 2px in its hue, a 12px × icon; "New Tab" for an untitled tab. Rust: each tab a 12px word cut at **25 characters** (no ellipsis), chosen primary / others muted, no fill, no hue, a "×" glyph; **"Loading…"** replaces the title while loading; an untitled tab shows nothing | BrowserPanel.tsx:289-327; shell.css:24674-24682 | ui/browser_panel.rs:396-420 | layout / words / state | sure |
| BrowserPanel | **Order:** Electron head → menu → tabs → address bar. Rust head → (temporary note) → menu → **"Forget sign-ins"** → tabs → **Back/Forward/Reload row** → **address row** — the nav buttons and the address are two rows | BrowserPanel.tsx:203-390 | ui/browser_panel.rs:420-506 | layout | sure |
| BrowserPanel | **Extra controls:** "Forget sign-ins" (Rust, on a teammate's tab) and the amber temporary-sign-ins line are not in BrowserPanel.tsx | BrowserPanel.tsx (none) | ui/browser_panel.rs:330-338, 420-430 | extra | sure |
| BrowserPanel | **Address bar:** Electron one band (padding 6/10, hairline under): **icon buttons** Back / Forward (disabled when it can't) / Reload-or-Stop (refresh / × icon), the **point button**, then the address input (mono, bg-field, control edge, radius 7, padding 5/8) and a `.lc-button` "Go". Rust: the words "Back", "Forward", "Reload"/"Stop" in 12px (**never disabled**); a second row with a 13px interface input on `p.raised` padded 8 with no edge, "Go" as 12px text, then the point button | BrowserPanel.tsx:329-390; shell.css:24690-24692 | ui/browser_panel.rs:431-506 | layout / words / state | sure |
| BrowserPanel | Address placeholder: Electron "https://example.com, localhost:3000, or ./index.html"; Rust "Enter a web address or localhost URL" | BrowserPanel.tsx:380 | ui/browser_panel.rs:480 | words | sure |
| BrowserPanel | Error: Electron a band on `--lc-red-tint` with red text, padded 8/12, hairline under. Rust 12px red text in the column. Electron's own refusal sentences ("There is no page to point at…", "The page could not be pointed at…", "The address did not open. The current page stayed open.") are not in Rust | shell.css:24695; BrowserPanel.tsx:122, 138, 189 | ui/browser_panel.rs:507-515 | colour / layout / words | sure |
| BrowserPanel | **Missing: the activity strip** (a pulsing live dot and "who · what — detail" in mono while a teammate drives the page) and the **runtime note** | BrowserPanel.tsx:392-402; shell.css:24693 | ui/browser_panel.rs (none) | missing | sure |
| BrowserPanel | **Missing: the pointing hint** "Click a part of the page to ask about it. Esc stops." (a raised band) and the amber "said" line after pointing | BrowserPanel.tsx:410-415; shell.css:24908-24909 | ui/browser_panel.rs (none) | missing | sure |
| BrowserPanel | Empty page: Electron two paragraphs (13 muted, max 360, with `code` for https:, http:, localhost, file:, persist:locust-browser) explaining the partition and the approval cards; viewport `--lc-bg-chrome`, centred, min 240 high. Rust one line "Open a page to browse here." on `p.bg`; and Rust adds "Local preview · web requests are blocked" for a locust-page: tab | BrowserPanel.tsx:421-433; shell.css:24696-24699 | ui/browser_panel.rs:516-532 | words / colour / extra | sure |
| BrowserPanel | The point button: Electron a 13px **target icon** (a sentence only when it has one to say), titled with the shortcut, `is-active` while pointing. Rust: page_points_ui.rs's own button (not compared further here) | BrowserPanel.tsx:440-468 | ui/page_points_ui.rs:57 | layout | needs a check |

## components/CallWords.tsx: DIFFERS (9 rows)

Rust: ui/call_words.rs:46-250 (`draw_with_live`, `handed_summary`); the live call's approval cards come from voice_panel::connector_cards (not compared here). The counting words ("N lines said · asked X N times", "Call ended · …", the to-do states) match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CallWords | The folded call row: Electron a button padded 10/14 with a `--lc-border-card` edge, radius 10, on **`--lc-bg-terminal`**, starting with a **30px round mark holding a waveform icon**; the title 500 weight, the note 13 muted, "Show what was said" 13 secondary; hover lifts the edge. Rust padded 10, radius 8, on `p.raised`, **no edge, no mark**, every line 12px | CallWords.tsx:149-156; shell.css:23745-23775 | ui/call_words.rs:77-101 | missing / colour / size | sure |
| CallWords | **An open call has a divider, not the row.** Electron swaps the row for a mono uppercase rule "— CALL WITH NAME · 3:41 PM — Hide —" (lime 6px dot while live). Rust keeps the same boxed row with its action turned to "Hide"; a live call gets a plain `thread_marker` "Call with <name>" (no time, no dot) | CallWords.tsx:157-165; shell.css:23704-23727 | ui/call_words.rs:62-75 | layout / words / missing | sure |
| CallWords | **What was said.** Electron: your lines are **right-aligned bubbles** (max 78%, `--lc-bg-bubble-user`, radius 10, padded 8/12) with a "🎤 Said" mark under them; the teammate's lines have a **20px face** in a 24px gutter and the words in the **prose font** at the prose size, line-height 1.6, no box. Rust: every line a full-width box (padding 8, radius 8; yours `p.selected`, theirs `p.raised`) headed "**You · Said**" / "**<name> · Said**" at 12 muted, the words 13 interface | CallWords.tsx:31-52; shell.css:23729-23742 | ui/call_words.rs:103-131 | layout / colour / words / missing | sure |
| CallWords | The "Said" mark: Electron a mic icon and "Said" **under** each finished line, 13 muted, and none on a line still coming in. Rust writes "· Said" into the header of every line, partial or not | CallWords.tsx:28-30, 40, 49 | ui/call_words.rs:118-122 | words / state | sure |
| CallWords | Partial lines (still coming in): Electron the same bubble / face line, in muted. Rust a bare 13 muted line with no who | shell.css:23742; CallWords.tsx:167-168 | ui/call_words.rs:133-137 | layout | sure |
| CallWords | The approval asked on a call: Electron draws it here as an amber `.lc-card` "Approval required — exact action / On the call with X" with a receipt (Action, Exact, fields, Data sent, Reversible), Allow once / Deny and the note "Nothing has happened yet. Saying yes on the call does not allow it; Allow once does." Rust hands it to voice_panel::connector_cards; whether that card matches was not checked (the MISS on "Allow ${ask.what}?" is only its aria-label) | CallWords.tsx:63-93 | ui/call_words.rs:138 | layout | needs a check |
| CallWords | "From the call": Electron a bare section, its label **mono 10.5 uppercase muted**, rows on a 4-column grid (who 12/600 primary, task 13 secondary one line with ellipsis, a `.lc-status` pill, an **Open boxed control**). Rust a **raised box** (padding 10, radius 8), the title 12 primary in sentence case, rows of 12px words, status as coloured text, "Open" as 12px text | CallWords.tsx:100-125; shell.css:23783-23788 | ui/call_words.rs:185-245 | layout / size / colour | sure |
| CallWords | To-do task: Electron one line with an ellipsis (title on hover); Rust 12 primary (not secondary), whether it wraps not checked | shell.css:23788 | ui/call_words.rs:224-229 | colour | likely |
| CallWords | Status colours: Rust colours "Working" secondary, "Failed" red, "Done" green, "Needs you" amber as plain text; Electron uses `lc-status--<tone>` from CALL_TODO_WORDS (a pill with its own tint) | CallWords.tsx:119 | ui/call_words.rs:212-217 | colour / layout | likely |

## components/ChatCommands.tsx: MISSING in Rust

Electron draws it in Settings › Chat under "Your commands" (Screens.tsx:2095): two setting rows, "On this computer" and "This folder", each listing its `/name` commands in mono with their descriptions (or "None yet. Add a Markdown file to the folder." / "None in this folder yet.") and an "Open folder" `.lc-button`. Rust's Settings › Chat has no arm in `page_body` (ui/settings_panel.rs:1252-2010), so it falls to `_ =>` (ui/settings_panel.rs:2006) and draws each heading as a `deferred` stand-in (ui/settings_panel.rs:1129: the heading over "runs in Locust for now"). Rust does read the commands (ui/own_commands_ui.rs) and offers them in the composer's slash menu, so only this settings list is missing.

## components/CloudComputers.tsx: MISSING in Rust

Electron draws it at the foot of Settings › Cloud computers (Screens.tsx:2589-2618): the hours used this month (with "Exact hours on GitHub"), and one row per GitHub Codespace with its state (Starting, Stopped, Busy on GitHub, "Waking the computer, about a minute and a half…"), the agents signed in on it (Signed in / Not signed in, Sign out, OpenCode "Free models, nothing to sign in"), Stop / Stop now, and Delete… with Keep it; plus "Asking GitHub…", "Allow it in GitHub", "Check again" and the empty line "None yet. Pick Cloud for an OpenCode teammate, …". Rust's `SettingsPageId::Cloud` (settings_pages.rs:567) has no arm in `page_body`, so the page shows only the "Cloud computers" heading over "runs in Locust for now" (ui/settings_panel.rs:2006, 1129). The page's own lede and More text (Screens.tsx:2591-2616) are missing with it. The words that matched (Starting, Stopped, Stop, Sign out, Delete, Keep it) match strings used elsewhere in Rust, not this list.

## components/CloudSetupDialog.tsx: MISSING in Rust

Electron asks with this dialog the first time Cloud or Cloud computer is picked in a repository with no cloud computer (CloudSetupDialog.tsx:1-30): what it is (Size; "Free each month 60 hours, from GitHub"; "After that $0.18 an hour"; when it stops), "Set it up" / "Not now", then each step as it happens ("Making the computer", "Computer made", "Letting it set itself up", "Waking your cloud computer"), and for Claude Code and Codex the sign-in ("Once, for this computer.", "Opening your browser.", "Finish in your browser, then come back here.", "Allow it in GitHub", "Check again"). None of its 20 own sentences is in apps/native. Rust has the dispatch (core/src/cloud_turn_dispatch.rs) and an "On your cloud computer" line in the thread (ui/messages.rs:150), but nothing that sets the computer up or signs its agents in. The words that matched (Close, Done, Stop, Try again, Not now, Signed in) are shared words found elsewhere.

## components/CloudTurn.tsx: DIFFERS (5 rows; the change card is missing)

Rust: only the marker, ui/messages.rs:142-151 (`cloud_marker`). The rest of CloudTurn.tsx, the change a cloud turn made and what to do with it, has no Rust counterpart: 13 of its sentences are missing.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CloudTurn | **The change card is missing.** Electron's `.lc-cloudchange` section "The change is on your cloud computer": file counts, up to FILES_LISTED files (path, +/- or "binary", "and N more"), Show the change (the patch, "Reading the change…"), **Apply** (brings it into this folder, not committed), Open a pull request / Add to pull request #N with a Message box, **Discard…** with "Put the cloud copy back to where this conversation began there?" / Keep it, and its notes. Rust draws none of it, so a cloud turn's change can't be seen, applied, sent or discarded from the thread | CloudTurn.tsx:161-287 | ui/messages.rs (none) | missing | sure |
| CloudTurn | **The state notes are missing**: "Reading what it changed on your cloud computer…", "No files changed on your cloud computer", "Its change was put back on your cloud computer", the could-not-read line, and the after-Apply / sent-to-a-pull-request lines (`is-home`, `is-pr`, with the PR link) | CloudTurn.tsx:75-115 | ui/messages.rs (none) | missing | sure |
| CloudTurn | The marker has no rules and no icon: Electron "—— ☁ On your cloud computer  repo · branch · 2 CPUs, 8 GB ——", a hairline on each side and a 14px cloud icon. Rust the two texts centred with nothing either side | CloudTurn.tsx:21-27; shell.css:22618-22635 | ui/messages.rs:148-151 | missing / layout | sure |
| CloudTurn | Marker sizes: Electron "On your cloud computer" 13 interface secondary; Rust **mono 10.5** (`ty.label`) secondary. The where-part: Electron mono 11.5 muted on one line with an ellipsis; Rust mono 11.5 muted, **wrapping** | shell.css:22618, 22635-22639 | ui/messages.rs:150-151 | size / layout | sure |
| CloudTurn | The repository: Electron shows only its last part (`repo.split('/').pop()`, "locust"); Rust shows `place.repository` as recorded (whether that is "owner/name" depends on the record) | CloudTurn.tsx:25 | ui/messages.rs:145-147 | words | likely |

## components/CloudTasks.tsx: DIFFERS (11 rows)

Rust: ui/claude_cloud_panel.rs:415-873 (`beside`, `view` = the head and the not-on-GitHub part, `sessions_view` / `session_row` = ClaudeCloudSessions / ClaudeCloudRow) and ui/cloud_tasks.rs:560-967 (Codex's task rows). The state sentences are Electron's; the frame and the controls are redrawn.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CloudTasks | Pane: Electron `.lc-viewer.lc-beside` (`--lc-viewer-width` 420–520, `--lc-bg-chrome`, hairline on the left; list padded 12 with 12 gaps). Rust a fixed **380** on **`p.raised` with a hairline all round**, each part padded 16 | shell.css:20883, 20913, 22534 | ui/claude_cloud_panel.rs:434-443, 814-816, 619 | size / colour | sure |
| CloudTasks | Head: Electron a band (padding 8/12, hairline under): a 14px **cloud icon**, "Cloud tasks" 13.5 primary over the place in mono 11.5 **muted** (stacked, `lc-beside__who`), a **× icon** close. Rust one row, no icon, no band line, the title 14 and the place mono **secondary side by side**, and a **"Close" ghost button** (32 high, border-strong) | CloudTasks.tsx:86-98; shell.css:21152-21161, 20917-20924 | ui/claude_cloud_panel.rs:817-829 | missing / layout / words / colour | sure |
| CloudTasks | Order: Electron problem → Claude's sessions → not-on-GitHub → Codex notes → no-environment → empty → Codex tasks. Rust puts the **not-on-GitHub part first**, under the head, then Claude's sessions, then Codex's | CloudTasks.tsx:99-251 | ui/claude_cloud_panel.rs:440-442, 830-871 | layout | sure |
| CloudTasks | Folders that are on GitHub: Electron a list (name, repo mono, an "Open" `.lc-button`), then "📁 Choose a folder…" a `.lc-button` with a 13px **folder icon**. Rust "Open" and "Choose a folder…" as **ghost buttons** (32 high, 14px), no icon; notes 13 secondary where Electron's are 13 **muted** | CloudTasks.tsx:135-150; shell.css:22541 | ui/claude_cloud_panel.rs:808, 838-858 | colour / missing / size | sure |
| CloudTasks | The "is not on GitHub" sentence: Electron sets the folder name in **bold primary** (`<strong>`); Rust one plain string | CloudTasks.tsx:121-127; shell.css:22985 | ui/claude_cloud_panel.rs:830-831 | colour | likely |
| CloudTasks | A session / task row: Electron an unboxed section with a **hairline under it** (padding-bottom 12); the prompt clamped to 3 lines; the state line 13 secondary (lime when ready/applied, amber when failed), a breathing amber dot while pending. Rust a **box with a hairline all round**, radius 7, padded 10; the prompt 13 primary unclamped; the state as a 13 secondary note, no dot and no tone | shell.css:22566-22600 | ui/claude_cloud_panel.rs:648-664; ui/cloud_tasks.rs:885-891 | layout / colour / state | sure |
| CloudTasks | **"Continue in terminal" is missing** from Claude's row, and so is its note ("Continue in terminal opens its own copy in a fresh worktree…") and its after-words | CloudTasks.tsx:416-423, 436 | ui/claude_cloud_panel.rs:666-704 | missing | sure |
| CloudTasks | Remove from the list: Electron a 13px **× icon button** titled "Remove from this list (the session itself stays on claude.ai)". Rust a ghost button with the word **"Remove"** | CloudTasks.tsx:432-434 | ui/claude_cloud_panel.rs:697-703 | words / layout | sure |
| CloudTasks | Button titles: none of Electron's explaining titles are in Rust ("Claude Code brings the session in out of sight…", "Read every 90 seconds; stops after two unchanged reads, 30 minutes, or when you hide this row", "This session, on claude.ai", "The task in Codex, in your browser", "Its change comes into this folder, not committed…") | CloudTasks.tsx:222, 226, 404, 407, 413, 428 | ui/claude_cloud_panel.rs:675-697 | missing / words | sure |
| CloudTasks | What it did: Electron lists the exchanges as an `<ol>` (the ask, then the reply rendered by **AgentText**, i.e. markdown) and each changed file as a **full DiffView** with its path, status and LineCounts. Rust: each ask and reply as plain 13px text, and each file as one mono line "path  +a −r", **no diff** | CloudTasks.tsx:448-482 | ui/claude_cloud_panel.rs:723-737 | missing / layout | sure |
| CloudTasks | Codex rows: "Show the change" / "Hide the change" in Electron carries a 13px **diff icon** and shows the DiffView under the row; Rust's button has no icon (diff shown as in the row above, not checked further) | CloudTasks.tsx:216-248 | ui/cloud_tasks.rs:910-940 | missing | likely |

## components/ConnectorHealth.tsx: DIFFERS (5 rows)

Rust: ui/connectors_section.rs:74-137 (`section`). The words match (the MISS is the bridge-failure sentence). Same redraw as AddConnector's results list, which shares Electron's `.lc-connectorhealth__row`.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ConnectorHealth | List: Electron (settings pane) a hairline above the list and under each row, rows padded 10/0 with no fill, on a grid 112px state / name / where, the detail under the name across columns 2–3. Rust a **bordered box** (radius 8) with rows padded 10, the state pill then a column | shell.css:7781-7831, 13243-13254 | ui/connectors_section.rs:94-130 | layout | sure |
| ConnectorHealth | State: Electron 12/500 **sentence case** with a 3px tone dot before it, no box. Rust **UPPERCASE** in a hairline **pill** (padding 8/2, radius 999) | shell.css:26142-26171 | ui/connectors_section.rs:126 | words / layout | sure |
| ConnectorHealth | Name and where: Electron the name at the body size primary (one line with an ellipsis) and where in mono **13** muted. Rust the name at **12**, where in mono **12** | shell.css:7818-7826 | ui/connectors_section.rs:110-115 | size | sure |
| ConnectorHealth | "Check again" / "Copy report": Electron `.lc-button`s (30 high, control fill and edge, 13 secondary; 50% when disabled). Rust 12px text in a **hairline outline**, radius 6, padded 12/6, **no fill**, and no disabled look (it just ignores the press) | shell.css:686-710; ConnectorHealth.tsx:66-73 | ui/connectors_section.rs:131-138 | colour / size / state | sure |
| ConnectorHealth | The notes ("Reading your connectors…", "Your Claude Code has no connectors.", the notice): Electron `.lc-settings__note` in the pane, 12/1.42 secondary; Rust 13 secondary | shell.css:25730 | ui/connectors_section.rs:80-92, 140-142 | size | likely |

## components/DocPreview.tsx: DIFFERS (7 rows)

Rust: ui/activity_drawers.rs:831-893 (`doc_preview`, `page_preview`). The doc words and the two switches match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| DocPreview | Frame: Electron a band across the card, a hairline above and below, on `--lc-bg-raised` (transparent when showing the change). Rust a plain column, no lines, no fill | shell.css:2401-2407 | ui/activity_drawers.rs:864-870 | colour / layout | sure |
| DocPreview | **The page is not clipped.** Electron's page is max **340 high**, padded 12/16/6, in the prose font, faded at the bottom when cut (`is-clipped` mask), with "The rest is in the file." in the foot. Rust draws the whole document through `reply_with_copy` (a reply's renderer **with a copy button**), never clipped, never faded, and never says "The rest is in the file." | shell.css:2411-2419; DocPreview.tsx:130-145 | ui/activity_drawers.rs:869 | layout / state / words / extra | sure |
| DocPreview | "Show the change" / "Show it as a document": Electron a bare **13 muted link** pushed to the right (`margin-left: auto`), underlined on hover. Rust a `.lc-button` (30 high, control fill and edge), left in the row | shell.css:2464-2474 | ui/activity_drawers.rs:837-843, 863 | layout / colour | sure |
| DocPreview | "Open <name>": Electron a **pill** (26 high, radius 999, control fill, primary text) with a 12px **file icon**. Rust a `.lc-button` (radius 7), no icon | shell.css:2433-2449; DocPreview.tsx:136-141 | ui/activity_drawers.rs:852-858 | layout / missing | sure |
| DocPreview | Foot: Electron padded 4/12/6, 13 muted, 8px gaps. Rust 8px gaps, no padding, the note at 12 | shell.css:2424 | ui/activity_drawers.rs:850, 861 | size | likely |
| DocPreview | A web page: Electron runs it **inside the card** in a sandboxed iframe 360 high on white ("Opening the page…" until it opens; "This page runs in Locust on your computer." in a browser). Rust shows RUNS_APART and a page control that runs it in the browser beside the conversation, and "Show it as a page" for the way back (Electron's wording there is "Show it as a document") | DocPreview.tsx:46-73, 114-116; shell.css:21251-21260 | ui/activity_drawers.rs:873-893 | layout / behaviour / words | sure |
| DocPreview | A CSV/TSV file: Electron a compact **SheetView** with the same foot as a document (Open, the note, Show the change). Rust `compact_sheet_preview` draws a grid of 90-wide 12px cells (no SheetView look checked) and **no foot at all**: no Open, no "Show the change" | DocPreview.tsx:125-149; shell.css:21409 | ui/activity_drawers.rs:564, 580-613 | missing / layout | sure (foot) / needs a picture (grid) |

## components/CompareBenchmark.tsx: DIFFERS (9 rows)

Rust: ui/compare_view.rs:3438-3700 (the benchmark block of the comparison) and ui/compare_chart.rs:16 (`score_chart`, ScoreChart). The lead sentences, the column names and the table's numbers match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CompareBenchmark | Frame: Electron no box, max 720 wide, padded 0/24/12, 6px gaps. Rust a **raised box** (hairline, radius 8, padding 14, 10 gaps), full width | shell.css:14717 | ui/compare_view.rs:3516-3523 | layout / colour | sure |
| CompareBenchmark | The lead: Electron 13 **secondary**; Rust 13 primary | shell.css:14733 | ui/compare_view.rs:3540 | colour | sure |
| CompareBenchmark | "Run 3 more times" before any rerun: Electron the **primary button** (ivory/ink, 32 high); Rust a **lime** `Tone::Active` button. While running, Electron's step words are 13 secondary; Rust's 13 primary | CompareBenchmark.tsx:81; shell.css:14748 | ui/compare_view.rs:3489-3500, 3470-3474 | colour | sure |
| CompareBenchmark | **Missing notes.** Before a rerun Electron says "The runs go one after another and keep going with the window in the <tray>. They belong to this comparison, not to the conversation list." and shows `view.problem`; after reruns it ends with "Each run asks the same models the same question…, and the same judge scores it on the same points." Rust has neither the first note nor the problem line, and adds the "Each run asks…" words only for setups, glued before the score note | CompareBenchmark.tsx:96-97, 115, 176 | ui/compare_view.rs:3537-3541, 3661-3672 | missing / words | sure |
| CompareBenchmark | Table: Electron a real `.lc-table` (cells padded 4/6, a hairline under each row, header 500 secondary, best score **600** green). Rust flex rows inside a **`p.bg` box** (hairline, radius 6, padding 10), header mono 10.5 muted, best score green but not bold | shell.css:19050-19078, 14769-14773 | ui/compare_view.rs:3570-3600 | layout / size | sure |
| CompareBenchmark | A model that missed runs: Electron writes "answered N of M runs" (12 muted) under its name. Rust does not | CompareBenchmark.tsx:135; shell.css:14761 | ui/compare_view.rs:3613-3618 | missing | sure |
| CompareBenchmark | Cost cell for a "-free" model: Electron writes "free" when it cost $0; Rust always uses `cost_cell` | CompareBenchmark.tsx:147 | ui/compare_view.rs:3611 | words | likely |
| CompareBenchmark | "Use for <name>": Electron disabled and "Setting…" while one is being set. Rust never disabled, no "Setting…" | CompareBenchmark.tsx:153-155 | ui/compare_view.rs:3643-3655 | state / words | sure |
| CompareBenchmark | The runs: Electron **pills** (radius 999, control edge, transparent, 12 secondary) holding "Run 2" and the run's **state in mono muted** (scored, answering…). Rust `.lc-button`s with the name only, no state | CompareBenchmark.tsx:168-175; shell.css:14844-14864 | ui/compare_view.rs:3679-3699 | layout / missing | sure |

## components/IssueList.tsx: DIFFERS (8 rows)

Rust: ui/issue_list.rs:185-260, placed in thread_view.rs:1004 above the message box (the same place as Electron's, inside the form above the box). Every word matches (`tools/w064 IssueList`); the search, arrows, Enter and Escape match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| IssueList | Frame: Electron `--lc-bg-raised-2` (#1b1e1f dark), `--lc-border-card` edge, padding 6, gap 4, margin 0/4/6, **max 280 high** (the rows scroll). Rust `p.raised` (#191c1d, `--lc-bg-raised`), hairline 0.06, padding 8, gap 4, full width, **no height limit** (a long list pushes the box down) | shell.css:24923-24933 | ui/issue_list.rs:197-205 | colour / size / layout | sure (fill, padding) / needs a picture (height) |
| IssueList | Search field: Electron padding 4/6, a `--lc-border-control` edge, radius 7, `font: inherit` (13.5), focus ring `--lc-focus-edge` + 3px glow. Rust padding 6, radius 6, **no edge**, 13 (`type_::BODY`), no focus ring | shell.css:24934-24948 | ui/issue_list.rs:207-215 | size / state | sure |
| IssueList | Rows: Electron padding 4/6, 4 gap between title and meta, radius 7. Rust padding 5/8, 2 gap, radius 6 | shell.css:24954-24967 | ui/issue_list.rs:236-242 | size | sure |
| IssueList | Title line: Electron 13.5 (`--lc-text-body`) primary, the `#N` in mono **in the same primary colour**, wrapping. Rust 12 (`type_::LABEL`), `#N` mono **muted**, title cut to one line | shell.css:24971, 54; IssueList.tsx:79 | ui/issue_list.rs:244-248 | size / colour / layout | sure |
| IssueList | Meta line (author · age · labels): Electron 13.5 muted. Rust 12 muted | shell.css:24974 | ui/issue_list.rs:252 | size | sure |
| IssueList | Empty / "No issue matches that." / the could-not-read note: Electron 13.5 **muted**. Rust 13 **secondary** | shell.css:24978-24982 | ui/issue_list.rs:226, 230 | colour / size | sure |
| IssueList | Chosen row: Electron `--lc-hover-surface` (white 6%), and **hovering a row makes it the chosen one** (onMouseEnter). Rust `p.selected` (opaque #1e2223), and the mouse does nothing until a press | shell.css:24968; IssueList.tsx:76 | ui/issue_list.rs:254-256 | colour / state | sure |
| IssueList | **Extra**: after choosing, Rust shows a line "#N · title" (12 secondary) above the box while the box still holds the brief. Electron shows nothing once the list closes | (none) | ui/issue_list.rs:186-193 | extra | sure |

## components/KeyCard.tsx: DIFFERS (9 rows)

Rust: ui/key_card.rs:123-169 (`card`, KeyCard) and 171-221 (`field`, TeammateKeysField). Every visible sentence matches; the missed words are aria labels (`Keys for <name>`) and the two "could not be changed" fallbacks, which Rust takes from core's answer instead.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| KeyCard | **Frame**: Electron a `.lc-diagnostic` line, no box: a 2px `--lc-border-card` rule on the **left**, padding-left 8, a 12px **shield icon** first, 8 gap, 13 (`--lc-text-description`), whole card **muted** (`lc-tone-muted`). Rust a **raised box** (`bg-raised`, hairline all round, radius 8, padding 12), no icon, no left rule | KeyCard.tsx:29-30; shell.css:10609, 10601, 19031 | ui/key_card.rs:127 | layout / missing / colour | sure |
| KeyCard | Words: Electron 13 and **muted** (the tone on the card), the key's name in **mono** `<code>`. Rust every line 12 (`type_::LABEL`) **secondary**, the key's name in the interface font | shell.css:10598, 10604, 10609; KeyCard.tsx:69, 87 | ui/key_card.rs:104-106, 147 | size / colour | sure |
| KeyCard | A kept key: Electron a 12px **check icon** before "<name> has KEY…" (role status). Rust the words only | KeyCard.tsx:59-60 | ui/key_card.rs:138-140 | missing | sure |
| KeyCard | The box and Keep: Electron `.lc-input` (34 high, padding 0/11, radius 8, `--lc-border-card` edge, `--lc-bg-raised` fill, 14px, **mono**, focus ring) with the button in a wrapping row **max 520 wide**. Rust 30 high, padding 6, radius 6, `bg-control` fill, no edge, 13 interface font, full width | shell.css:10821-10846, 10606-10607 | ui/key_card.rs:107-121, 149-153 | size / colour / layout | sure |
| KeyCard | Gaps: Electron 4 between requests, 6 inside one. Rust 8 everywhere | shell.css:10602-10603 | ui/key_card.rs:127 | size | sure |
| KeyCard | A problem: Electron under its own request, **red** (`lc-tone-red`, role alert). Rust one line at the end of the card in **amber** | KeyCard.tsx:94 | ui/key_card.rs:163-167 | colour / layout | sure |
| KeyCard | The browser case ("Keys are given in Locust on your computer, never from a browser.") is not in Rust; the Rust window is always on the computer, so this is expected | KeyCard.tsx:66-72 | (none) | missing | sure (not a fault) |
| TeammateKeysField | Label "Keys": Electron `.lc-fieldlabel` 13 **600** secondary; Rust 12 regular secondary. Kept keys: Electron each a **row box** (`--lc-border-hairline`, radius 7, `--lc-bg-raised`, padding 4/6, 14 primary) with a **ghost** Remove (32 high, `--lc-border-strong`, transparent); Rust a bare row, mono name, a `.lc-button`-style Remove. The block: Electron gap 6 and 12 above; Rust gap 6, no top margin | shell.css:10815, 25073-25076, 11272; KeyCard.tsx:137-147 | ui/key_card.rs:173-184 | size / layout / colour | sure |
| TeammateKeysField | The key's name box: Electron **upper-cases** what is typed and turns anything outside A-Z, 0-9, _ into `_`; it grows (`flex 1 1 160px`). Rust takes the text as typed, fixed 160 wide; the problem line is amber where Electron's is red | KeyCard.tsx:151, 157 | ui/key_card.rs:194-205, 218 | behaviour / colour | sure |

## components/GitHubAccount.tsx: DIFFERS (9 rows)

Rust: ui/github_section.rs:139-246, placed at settings_panel.rs:1571 (Settings › Connectors › GitHub). The mark is Electron's path; every state's words match; the missed words are the bridge's "could not be started" fallbacks, which Rust gets from core instead. Electron draws it inside `.lc-settings__pane`, so the pane rule at shell.css:13235 applies.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| GitHubAccount | **Frame**: in the settings pane Electron's card is **not a box**: padding 12/0, a hairline **above and below** only, no fill, no radius, 8 gap. Rust a box with a hairline **all round**, radius 8, padding 12, 10 gap | shell.css:13235, 8385 | ui/github_section.rs:211 | layout | sure |
| GitHubAccount | Name (login or "GitHub"): Electron 13.5 **600** primary, cut with an ellipsis. Rust 12 regular primary | shell.css:8419 | ui/github_section.rs:207 | size | sure |
| GitHubAccount | The state line: Electron 13 **muted**. Rust 13 **secondary** | shell.css:8428 | ui/github_section.rs:208 | colour | sure |
| GitHubAccount | Mark when not signed in: Electron `--lc-text-secondary`; Rust `p.muted` (signed in, both primary). Head gap: Electron 8, Rust 12 | shell.css:8394-8410 | ui/github_section.rs:198-201 | colour / size | sure |
| GitHubAccount | **Buttons are not Locust's buttons.** Electron primary = `.lc-primarybutton` (32 high, padding 0/16, radius 8, `--lc-primary-bg` #f2efe9 on `--lc-primary-fg`, **14 / 600**, hover lighter, press shrinks); others = `.lc-button` (30 high, padding 0/12, radius 7, `--lc-bg-control` fill, `--lc-border-control` edge, 13 secondary, hover). Rust's own `button()`: text 12 regular, padding 6/12, radius 6; primary `p.text` fill with `p.bg` words (no weight), others **no fill**, hairline edge; **no hover, no press** | shell.css:11317-11340, 686-715 | ui/github_section.rs:139-142, 168-182 | size / colour / state | sure |
| GitHubAccount | Actions: Electron gap 4, wrap, kept to the right. Rust gap 8, no wrap. "Get it from GitHub" becomes the primary button when there is no install; Rust always secondary (Rust always has the install, so this only matters if that changes) | shell.css:8433; GitHubAccount.tsx:197 | ui/github_section.rs:161-166 | size / layout | sure |
| GitHubAccount | The code and the update notes: Electron sit in a block **under a hairline rule** (padding-top 8, gap 8), the note on **its own line** (`flex-basis 100%`), 13 secondary (pane: 12, 1.42 line height). Rust a plain row with no rule, the note **beside** the code and button, 13 secondary | shell.css:8446-8458, 25730 | ui/github_section.rs:213-241 | layout | sure |
| GitHubAccount | The code: Electron 16 regular mono with **0.12em letter spacing**, selectable. Rust 16 **600** mono, no letter spacing | shell.css:8459-8464 | ui/github_section.rs:231 | size | sure |
| GitHubAccount | Around the card (Screens.tsx, noted here as it frames this card): Electron says the lede "Teammates push and open pull requests as you, through your own GitHub CLI." **before** the card and the More **before** it too. Rust has no lede and puts More **after** the card | Screens.tsx:2625-2642 | settings_panel.rs:1571 | missing / layout | sure |

## components/ExchangeStrip.tsx: DIFFERS (9 rows)

Rust: ui/exchange_strip.rs:97-229 (placed at thread_view.rs:1157). Not found by the component name (the module has no header); found by "automatic replies". Note `l.ty.label` in Rust is Electron's mono label: 10.5 mono 500, tracked (look/mod.rs:195).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ExchangeStrip | **Frame**: Electron no fill, as wide as the thread (`max-width --lc-thread-max-width`, centred), padding 4/8, gap 6/8, wraps, hairline under. Rust a **filled band** (`bg-raised`) the full width of the pane, padding 8/24, gap 12 (8 folded), no wrap | shell.css:3533-3545 | ui/exchange_strip.rs:124-132, 171-179 | layout / colour | sure |
| ExchangeStrip | **Type**: Electron names 13 primary, routes and facts 11.5 **mono** muted, the "Exchange" label 12 **600 secondary** in the interface font (the group-label rule). Rust **everything** in the 10.5 mono label style: names primary, label/routes/facts muted | shell.css:3547-3590, 25913-25952 | ui/exchange_strip.rs:138-199 | size / colour | sure |
| ExchangeStrip | **Icons missing**: Electron a 12px **users** icon before "Exchange" (both open and folded) and a 12px **chevron-right** at the end of the folded line; the fold button is a 12px **chevron-down**. Rust no icons; the fold is a `.lc-button` reading "**Collapse**" | ExchangeStrip.tsx:53, 65, 80, 84 | ui/exchange_strip.rs:180-193 | missing / words | sure |
| ExchangeStrip | Folded line: Electron a transparent row, padding 5/0, whole line **muted**, turns **primary on hover**; no "Exchange" word (users icon instead). Rust a `bg-raised` band with the word "Exchange" in muted and the line in **primary**; hover fills `hover-surface` | shell.css:3497-3524; ExchangeStrip.tsx:41-66 | ui/exchange_strip.rs:111-146 | colour / words / state | sure |
| ExchangeStrip | Separators: Electron each "·" in `--lc-text-faint` with 6 gap (folded line is a wrapping flex). Rust " · " typed into the one string, in the line's colour; open strip's dots muted | shell.css:9314, 3515 | ui/exchange_strip.rs:117-121, 154 | colour | sure |
| ExchangeStrip | Live dot: Electron lime (`lc-tone-lime`) and **pulsing**; Rust `p.green`, still | ExchangeStrip.tsx:91; shell.css:478 | ui/exchange_strip.rs:158-160 | colour / state | sure (colour) / needs a picture (lime vs green value) |
| ExchangeStrip | Route words: Electron "<Runtime> / default" for the account default and "<Runtime> / <raw id>" for non-mission runtimes. Rust spells every route the chat chip's way ("Codex", "Codex / GPT-6 Luna"), on purpose (comment cites 0.723's declutter) | ExchangeStrip.tsx:98-102 | ui/exchange_strip.rs:6-13 | words | sure (deliberate) |
| ExchangeStrip | Stop button: Electron `.lc-button--danger` (red edge, red words, red tint). Rust Tone::Neutral (grey) | shell.css:16055; ExchangeStrip.tsx:124 | ui/exchange_strip.rs:210-215 | colour | sure |
| ExchangeStrip | Hover titles: Electron's route (exact id), facts ("Automatic replies used of the budget set in Settings", "Everything every run…reported spending") and Stop ("Stop every run in this exchange. Nothing is deleted; the records stay.") all have tooltips. Rust none | ExchangeStrip.tsx:93, 111, 117, 127 | ui/exchange_strip.rs | missing | sure |

## components/MetalSend.tsx: MISSING in Rust (the plain send button stands in)

MetalSend has no visible words of its own; it wraps the composer's send button in the `metal-fx` shader. Rust has no shader, no bend and no reading of the four metal settings anywhere in apps/native/src: `metal`, `metalStrength`, `metalMotion`, `metalBend` are only parsed and written back by core/src/workspace_settings.rs:39-73, 179-228. The Rust send button (look/controls.rs:405-441, `send_circle`) is what Electron draws with `preset: 'off'` or with no WebGL: the 40px circle, ivory with the arrow when ready (shell.css:26185, 22137).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| MetalSend | **No metal on the send button.** Electron (default `silver`, `standard`, `hover`) casts a metal ring on the 40px send circle with an inner-shadow rim, wakes it (glow, motion) while the pointer or focus is on the button, freezes it 240ms after, and bends it under the cursor when `bend` is on. Rust always the plain circle | MetalSend.tsx:60-265; Composer.tsx:2375-2409 | look/controls.rs:405-441 | missing | sure |
| MetalSend | **The four settings change nothing** in Rust: the preset (including `off`), strength, motion (`hover` / `always`) and bend are kept in the settings file but nothing draws them. Settings › Look lists a "Send button" heading in settings_pages.rs:242 (whether Rust draws its controls belongs to Screens.tsx in half 2) | Screens.tsx:1748-1751, 1875-1878 | core/src/workspace_settings.rs:39-73; settings_pages.rs:242-260 | missing / behaviour | sure |
| MetalSend | How it looks in motion (rim, glow strength, bend) can only be compared with a picture, and Rust has none to compare | metal-fx | (none) | needs a picture | (n/a) |

## components/Icon.tsx: DIFFERS (1 row; every glyph matches)

Rust: look/icons.rs (67 icons; Electron's 55 plus 12 of Rust's own) drawn through look/controls.rs:228 (`glyph`). Compared mechanically with `tools/icons_cmp.py` (every shape's tag and geometry attributes, element by element): **all 55 Electron glyphs are in Rust with identical paths**, the same 24 viewBox, and the same stroke (1.7, round caps and joins, no fill). Where an icon looks a different size, that is the caller's size, recorded under its component.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| Icon | Colour when the caller names none: Electron `stroke="currentColor"`, so an icon is always its text's colour (it greys with muted words, reddens in a red tone, follows hover). Rust's `glyph(.., None)` paints `--lc-text-control-fg` whatever the words around it are, and does not follow the parent's hover colour | Icon.tsx:182 | look/controls.rs:228-230 | colour / state | likely (depends on each caller; most pass a colour) |

## components/KeptInstructions.tsx: DIFFERS (12 rows)

Rust: ui/compare_view.rs:3703-3790 (`kept_tune_banner`, `kept_tune_offer`) and 4022-4275 (`render_kept_tune_strip`), placed at compare_view.rs:2729. Rust redraws this strip on its own plan: one row of every button at once, where Electron shows the instructions offer, the skill offer and the lesson row as separate steps. Nine of Electron's sentences are not in Rust (`tools/w064 KeptInstructions`).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| KeptInstructions | **Lead sentence**: Electron "The setup you kept uses different instructions from <name>’s own." (or "Combined <A> with <B>: <note>"). Rust "You tried N setups on <model> and kept <setup>.", a sentence Electron does not have | KeptInstructions.tsx:158-164 | ui/compare_view.rs:3705-3727, 4085 | words | sure |
| KeptInstructions | **After Use**: Electron replaces the offer with "These instructions take effect from the next turn. You can edit them in Edit teammate." (and for a skill "<name> has this skill from the next turn. You can remove it in Edit teammate."). Rust a green 10.5 mono line "Saved for <name>." / "Saved <skill> for <name>." and **keeps the buttons** | KeptInstructions.tsx:153-157, 196-200 | ui/compare_view.rs:3833, 3858, 4087-4089 | words / behaviour | sure |
| KeptInstructions | **Layout**: Electron a wrapping strip (padding 6/16, gap 4/6, 14 secondary, hairline under, **no fill**): the sentence then its own Use / Not now pair, then "Review the instructions" as a **disclosure** (`<details>`), then the skill sentence with its own pair and "Review the skill" disclosure, then a row of the cost note + "Note what this tune showed" + "Combine both edits". Rust a `p.raised` **filled** column (padding 12/20, gap 8) with **one wrapping row of up to seven buttons** (Use instructions, Combine, Use skill, Review skill, Review instructions, Note, Not now) and the cost under it | shell.css:25062-25072; KeptInstructions.tsx:151-310 | ui/compare_view.rs:4078-4183 | layout / colour | sure |
| KeptInstructions | **Buttons**: Electron every one `.lc-ghostbutton` (32 high, padding 0/15, `--lc-border-strong`, transparent, 14 secondary). Rust `.lc-button` look, with "Use these instructions" and "Use this skill" in **lime** (`Tone::Active`) | shell.css:11272; KeptInstructions.tsx:139, 169, 185, 211, 214, 230, 269 | ui/compare_view.rs:4096-4170 | colour / size | sure |
| KeptInstructions | **The skill sentence is missing**: Electron "The setup you kept adds a skill, <skill>." / "<setup> added a skill, <skill>, which can go beside the setup you kept." Rust offers "Use this skill for <name>" with no sentence saying what the skill is. The replace note: Electron " It replaces the skill of that name <name> has." in the sentence; Rust a separate amber "This replaces <name>'s existing <skill> skill." | KeptInstructions.tsx:201-207 | ui/compare_view.rs:4111-4140, 4172-4180 | missing / words / colour | sure |
| KeptInstructions | **Two "Not now"s become one**: Electron dismisses the instructions offer and the skill offer separately. Rust one Not now that hides the **whole strip** for that comparison (lesson row included) | KeptInstructions.tsx:185, 214 | ui/compare_view.rs:4161-4169 | behaviour | sure |
| KeptInstructions | **Review**: Electron a disclosure ("Review the instructions" muted 13, opening a mono `<pre>` box: hairline, radius 7, `--lc-bg-raised`, primary words, pre-wrap; "No standing instructions." when empty). Rust a button that toggles plain 13 **secondary interface-font** text, no box; no empty wording (the button is hidden when empty) | shell.css:25065-25067; KeptInstructions.tsx:190-195, 219-224 | ui/compare_view.rs:4141-4155, 4185-4207 | layout / words | sure |
| KeptInstructions | **Cost note words**: Electron "One side turn on <model> — free / counts against your plan." (`TUNE_LESSON_COST(model, free)`). Rust a fixed "Starts one quick turn on this teammate’s account." in core, no model, no free | shared/tune.ts:75-76; KeptInstructions.tsx:260, 266 | core/src/tune.rs:15; ui/compare_view.rs:4171 | words | sure |
| KeptInstructions | Cost note type: Electron 13 muted interface font, beside the Note button. Rust 10.5 **mono** muted, on its own line under all buttons | shell.css:25070 | ui/compare_view.rs:4171 | size / layout | sure |
| KeptInstructions | **Busy words**: Electron "Noting what this tune showed…" and "Combining the two edits…" on the pressed button; Rust only greys the button (labels unchanged) | KeptInstructions.tsx:140, 303 | ui/compare_view.rs:4104-4106, 4153-4158 | words / state | sure |
| KeptInstructions | **A kept lesson**: Electron the lesson line (`tuneLessonLine`) in 14 primary beside a ghost Remove, replacing the Note row. Rust "Lesson kept: <line>" in 10.5 mono **green** with a `.lc-button` Remove, and adds per-edit verdict lines ("How it works: <verdict> — <did>", muted) Electron does not show | shell.css:25071; KeptInstructions.tsx:225-257 | ui/compare_view.rs:4224-4272 | words / colour / extra | sure |
| KeptInstructions | Problems: Electron one red line at the end (`lc-tone-red`, role alert), the note/combine messages 13 muted on their own line. Rust red and secondary lines in the 10.5 mono label style; the "could not be saved / removed" fallbacks Electron words are absent | KeptInstructions.tsx:143-147, 305-309 | ui/compare_view.rs:4211-4223 | size / words | sure |

## components/CompareView.tsx: DIFFERS (20 rows)

Rust: ui/compare_view.rs:2550-3290 (`view`), 3291-3425 (`render_scorecard`); the benchmark block and the kept-tune strip are under CompareBenchmark and KeptInstructions. The lead sentences, the Keep titles, the judge notes and the scorecard words match. Missing words (`tools/w064 CompareView`): the column tools, "Not asked this.", "No answer was recorded.", YOUR RECORD, ASK ANOTHER MODEL, the judge pickers.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| CompareView | **Each answer is plain text.** Electron draws each column's turn with **ThreadItems** (markdown, steps, tool cards, approvals, edit-check card, the page it made running inside the cell). Rust draws the newest snapshot's final text as one wrapped 13px string, a page as a "Preview <file>" button | CompareView.tsx:418-466 | ui/compare_view.rs:2829-2888 | layout / missing | sure |
| CompareView | **One turn only.** Electron shows every turn: each question in a user bubble (`--lc-bg-bubble-user`, radius 10, centred, max 720) across the columns, then each column's answer to it. Rust shows `cmp.prompt` once as a 14/600 heading above the columns and only the newest answer | shell.css:14999-15018; CompareView.tsx:404-470 | ui/compare_view.rs:2731-2737, 2584 | layout / missing | sure |
| CompareView | **Columns are boxes.** Electron a grid of columns separated by `--lc-border-card` rules (no box, no fill, padding 0/12), each at least 300 wide, side-scrolling past that. Rust a row of `p.raised` boxes (hairline, radius 8, padding, 12 gap), the kept one **lime-edged**, all squeezed to fit | shell.css:14451-14509, 14869-14881 | ui/compare_view.rs:2740, 2840-2852 | layout / colour | sure |
| CompareView | **Head**: Electron a sticky row on the window background (padding 12/10, card-coloured rule): a 13px **runtime mark**, the name (600, primary), Judge's pick badge (pill, 11 muted, control edge), the runtime in 11.5 mono muted ("· in a copy" with a title when it is a copy), the state as a **pill** at the right (mono 11.5, card edge, radius 999), then **Copy** and **Focus** tools (24px, 14px icons). Rust: no mark, name 13.5/600, "Kept" and pick as lime `chip`s, runtime and state in 10.5 mono with no pill, **no Copy, no Focus** | shell.css:14882-14998, 23261; CompareView.tsx:349-401 | ui/compare_view.rs:2759-2826 | missing / layout / size | sure |
| CompareView | **Focus a column is missing**: Electron's expand tool gives one answer the width and rails the others to 168px heads (click a rail to focus it); "Show every answer" undoes it. Rust has no way to widen a column | CompareView.tsx:304-306, 341-353, 386-399 | (none) | missing | sure |
| CompareView | **Copy an answer is missing** ("Copy <name>'s answer", check when copied; "No answer to copy yet." when empty) | CompareView.tsx:378-385 | (none) | missing | sure |
| CompareView | Empty cells: Electron "Not asked this." (or the refusal), "Starting…" / "No answer was recorded." in 13 muted. Rust "Working…", "No terminal receipt was recorded.", "No answer yet." in 13 **primary** | CompareView.tsx:421-426; shell.css:15099 | ui/compare_view.rs:2829-2840 | words / colour | sure |
| CompareView | **Feet**: Electron a fixed row **below the scroll** (padding 10/12, hairline above), one foot per column lined up with its column: the numbers then the button. Rust each column's foot inside its box, under a rule | shell.css:15106-15123; CompareView.tsx:578-631 | ui/compare_view.rs:2915-2930 | layout | sure |
| CompareView | Keep: Electron `.lc-primarybutton` (ivory, 14/600). Rust a **lime** `.lc-button` (Tone::Active) | CompareView.tsx:606-623 | ui/compare_view.rs:2946-2966 | colour | sure |
| CompareView | Try again **replaces** Keep in Electron when the answer cannot be kept (title "Ask it again, on the same model…", "Starting…" while it starts, disabled while keeping). Rust shows Try again **and** a disabled Keep, no title, no "Starting…" | CompareView.tsx:595-605 | ui/compare_view.rs:2933-2945 | layout / words / state | sure |
| CompareView | After keeping: Electron the kept foot says "Kept" in mono 11.5 primary with a lime edge (radius 6, padding 2/8); others nothing. Rust a lime "Kept" chip in the **head** and nothing in the feet | shell.css:15149; CompareView.tsx:624-626 | ui/compare_view.rs:2792-2794, 2932 | layout | sure |
| CompareView | Bar: Electron padding 10/16, 13 **muted**, Back reads "**Back to the conversation**" ("Back to the benchmark" / "Back to Benchmarks" from those places); a benchmark run begins "A run of your benchmark, comparing…". Rust padding 12/20, 13 **primary**, Back reads "**Back**", always "Comparing…" (a benchmark run gets a separate "A run of your benchmark." box at the bottom with "Back to benchmark") | shell.css:14467; CompareView.tsx:156, 312, 324-328; App.tsx:9901 | ui/compare_view.rs:2680-2722, 3242-3270 | words / colour / layout | sure |
| CompareView | Judge, ask and record blocks: Electron **unboxed**, max 720 wide, padding 0/24/12, gap 4, the notes 12 muted interface font. Rust each a `p.raised` **box** (hairline, radius 8, padding 14, gap 8-10), full width, notes in 10.5 **mono** | shell.css:14515-14558 | ui/compare_view.rs:2996-3008, 3056-3065 | layout / size | sure |
| CompareView | **The judge's model cannot be chosen.** Electron a model **Select** (grouped by agent) before the points box, and with three judges a second row "with [judge 2] [judge 3]  One judge". Rust has no picker (`judge_picks` is never written), so the judge is always the first offered model | CompareView.tsx:704-724 | ui/compare_view.rs:146, 1015-1020, 3056-3140 | missing | sure |
| CompareView | Judge controls: Electron one row [model][points (one line, grows)][**Judge**] (`.lc-button`, "Asking…"), the label switching ASK A JUDGE / ASK ANOTHER JUDGE / ASK THREE (OTHER) JUDGES, and "Ask three judges to vote" / "Draft the points from your question with <model>, then edit them." as **inline links** in the note; "End a point with ×2 to count it twice." once points are written. Rust: label always "ASK A JUDGE", a 60-high box, a "Draft the points" button, a toggle button "One judge" / "Three judges (voting)" and a lime "Ask a judge" / "Ask three judges"; no ×2 hint, no "<model> is drafting…" | CompareView.tsx:706-750 | ui/compare_view.rs:3065-3140 | words / layout / missing | sure |
| CompareView | Judge's words: Electron through ThreadItems (steps show while it reads); "No answer was recorded." when empty; a failed judge says why. Rust plain 13 text of the prose; no failed wording | CompareView.tsx:505-522 | ui/compare_view.rs:3029-3033 | layout / missing | sure |
| CompareView | **YOUR RECORD is missing**: Electron's table of every model compared (Model, Kept "N of M", Typical time, Typical tokens), under the answers once one is kept | CompareView.tsx:544-575 | (none) | missing | sure |
| CompareView | **Ask another model**: Electron an unboxed block "ASK ANOTHER MODEL", a model Select, "Ask it too" ("Asking…"), and "It is asked the same question, as a new column. What you kept stays kept."; it shows even after keeping. Rust a "Add another model" toggle that opens up to **six buttons**, one per model, only **before** keeping | CompareView.tsx:528-531, 943-962 | ui/compare_view.rs:3160-3214 | layout / words / behaviour | sure |
| CompareView | **Extra**: Rust has its own follow-up box ("Ask a follow-up to all columns…" + lime "Ask all") in the comparison; Electron asks follow-ups from the chat box below, not from a box in the view | (none) | ui/compare_view.rs:3141-3159 | extra | sure |
| CompareView | Scorecard: Electron a real `.lc-table` (points as row headers, "met" / "not met" at 500 in green / red, vote dots 6px with strong edge, ×N weight in mono with a title, Score 600 with the best green). Rust flex rows, header 10.5 mono, verdicts 13 regular **muted for met and not met alike**, the votes as words "(2 of 3 judges said met)" instead of dots, why 10.5 mono | CompareView.tsx:838-930; shell.css:14629-14704 | ui/compare_view.rs:3291-3425, 3339-3350 | layout / colour / size | sure |

## components/FirstLaunch.tsx: DIFFERS (12 rows)

FirstLaunch is Home's body (the cover, intro, accounts, team, folder, starters, install notes). HomeCover, HomeTeam, AwayList and StarterList have their own sections; this covers the rest. Rust: ui/home_panel.rs:1214-1295 (`intro_line`, `home_agents`), 1295-1460 (`home_view`), and ui/agents_section.rs:943-1130 (`home_section`, which is **Settings › AI agents drawn on Home**). The words match (`tools/w064 FirstLaunch`) except the install log's "Show output" / "Hide output" and "A name, a face and a model of its own…".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| FirstLaunch | **The expanded accounts list is the Settings section, not Home's panel.** Electron: a "Connected accounts" head (the group-label style) with its note, then **one panel in two columns** (`--lc-bg-raised`, card edge, radius 10, hairline dividers), each cell 44 high, padding 8/14: a 6px **dot** (green / red / lime / muted / pulsing), a 13px **runtime mark**, the name (13, 128 wide), the need ("ready to install · no account needed"), then "Ready · 1.2" in 11 mono green **or** one quiet action (Install / Get it ↗ / Check again / Sign in). Rust: the Settings heading "**AI agents & accounts**" (13/600) and its lede "Each AI agent starts with this <computer>'s sign-in.", then **one column** of 12-padded rows with name 14 + version mono, sentences under the name, a **pill tag** at the right ("READY", "ready to install"), and the Settings extras (update lines, ACP abilities, Sign in again, setup, CliArtifacts) | FirstLaunch.tsx:701-850; shell.css:6323-6420, 7602-7660 | ui/agents_section.rs:945-1116, 19-24 | layout / words / extra / missing | sure |
| FirstLaunch | No **dots** and no **runtime marks** on the expanded rows | FirstLaunch.tsx:752-756 | ui/agents_section.rs:982-990 | missing | sure |
| FirstLaunch | Install button: Electron a small bordered button (padding 4/12, `--lc-bg-control`, 13) and **lime-edged** for the free-start runtime; others are quiet text buttons (no edge). Rust `install_part` under the name (look checked under AcpAgentsSettings / Settings), no lime for the free start | shell.css:5820-5890, 7645 | ui/agents_section.rs:678-700, 1036-1040 | colour / layout | likely |
| FirstLaunch | **Check again** at the foot: Electron only on a row that gave up ("Check again", quiet). Rust always adds a "Check again" text button under the whole list | FirstLaunch.tsx:796-806 | ui/agents_section.rs:1118-1129 | extra | sure |
| FirstLaunch | Folded line: Electron a row with a hairline **above** (padding-top 12): "Connected accounts" (group label: 12 / 600 secondary), "N ready" 11 **mono** green, "· checking …" 11 mono muted, the marks (AgentMark, with usage), the usage chip, "Show all" (13 secondary, padding 3/8, radius 7), then the usage line. Rust no rule above, "Connected accounts" **14 primary**, "N ready" 10.5 mono-label, marks 13, "Show all" at 10.5 mono, padding 2/6, radius 4; **no usage chip or usage line** | shell.css:6467-6494, 6756, 7029-7044, 25913; FirstLaunch.tsx:657-697 | ui/home_panel.rs:1251-1293 | size / colour / missing | sure (sizes) / likely (usage, checked only here) |
| FirstLaunch | Head note on the open list: Electron 11 mono, **green** when something is ready and nothing checking. Rust 10.5 mono-label, always muted | shell.css:6488-6496; FirstLaunch.tsx:704 | ui/agents_section.rs:968-970 | colour | sure |
| FirstLaunch | **Folder strip**: Electron one **row**: the label in the group-label style (12/600 secondary), the path line in primary, and "Choose folder" (`.lc-button`) at the **right**; "No folder chosen" is **amber** (amber edge, amber tint). Rust a **column**: a 14px folder icon + label at 14 primary, the line at 13 secondary, a **ghost** "Choose folder" underneath; never amber | shell.css:3423-3461, 25913; FirstLaunch.tsx:450-497 | ui/home_panel.rs:1336-1357 | layout / colour / size | sure |
| FirstLaunch | The "looking for the AI agents on this machine" / "Locust could not look for AI agents — nothing of yours was read" claim (11 mono muted, centred) while discovery runs: in Rust only in the boot screen's text (boot_view.rs:12, 402), not on Home | FirstLaunch.tsx:890-897; shell.css:5767 | boot_view.rs:12; ui/home_panel.rs:1313-1316 | missing | likely |
| FirstLaunch | Intro: Electron 13.5, line height 1.7, max 66ch, balanced, with "Use a free model" as an **inline link** after it. Rust 13 secondary, centred, **no "Use a free model" link** on Home | shell.css:6427; FirstLaunch.tsx:912-955 | ui/home_panel.rs:1314-1316 | size / missing | sure |
| FirstLaunch | **New teammate** without templates: Electron "+ New teammate" (`.lc-button`, 13px plus icon) with "A name, a face and a model of its own, and a place for its conversations. It grants no new access." beside it. Rust has no such block (only the templates path) | FirstLaunch.tsx:430-440 | (none) | missing | sure |
| FirstLaunch | Roster notice: Electron the first line in the default colour, the second 11 mono. Rust the first **amber** 13, the second 12 mono muted | FirstLaunch.tsx:972-977 | ui/home_panel.rs:1451-1461 | colour | likely |
| FirstLaunch | Install log after a failure: Electron "Show output" / "Hide output" (ghost) opens the npm output in a mono `<pre>`; while installing, the running command, the last line live and the same toggle. Rust has neither words (`tools/w064`); whether it shows the output another way needs a picture | FirstLaunch.tsx:1130-1220 | ui/agents_section.rs:678-700 | missing | likely / needs a picture |

## components/NewTeammateDialog.tsx: DIFFERS (14 rows)

Rust: ui/people_panel.rs:908-1199 (`edit_form`), 423-478 (`model_row`), with ui/look_picker.rs for the face and look and ui/key_card.rs for Keys. 96 strings match; 26 do not (`tools/w064 NewTeammateDialog`), several of them whole sections.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| NewTeammateDialog | **A dialog in Electron, a card on the page in Rust.** Electron opens a `.lc-dialog` over the scrim (560 wide, head with title, "lives on this machine" and a × close, a scrolling body, a fixed foot). Rust draws the form as a `bg-raised` card (radius 10, padding 16, gap 8) inside the Team screen (people_panel.rs:870), no scrim, no close ×, no sub-title | NewTeammateDialog.tsx:498-506; shell.css:10661-10790 | ui/people_panel.rs:870, 913-921 | layout / missing | sure |
| NewTeammateDialog | Title: Electron "New teammate" / "**Edit teammate**", 15/600 in the dialog head. Rust "New teammate" / "**Edit <name>**", 14.5/500 | NewTeammateDialog.tsx:500 | ui/people_panel.rs:912, 921 | words / size | sure |
| NewTeammateDialog | **The opening note is missing**: "A teammate is a name, a face and a place to keep conversations. It grants no new access." (13 muted, first in the body) | NewTeammateDialog.tsx:509-511; shell.css:11248 | (none) | missing | sure |
| NewTeammateDialog | **Role is a free text box in Rust.** Electron a 2-column **grid of role cards** (each a box, padding 10/12, radius 9, name 14 primary + description 13 muted; the chosen one lime-edged on lime tint), and only for **Custom** a "What they do" box (max 60, "e.g. Release manager, or Reviews every PR for security") with "Shown beside their name, and told to their AI agent as their role." Rust a plain "Role" text field | NewTeammateDialog.tsx:768-800; shell.css:11134-11170 | ui/people_panel.rs:973-977 | layout / missing / behaviour | sure |
| NewTeammateDialog | Labels: Electron `.lc-fieldlabel` 13 / **600** secondary. Rust 12 regular secondary (and "Own copy", "Tune lessons", "Skills" in **primary**) | shell.css:10815 | ui/people_panel.rs:942, 976, 1049, 1065, 1112, 1159 | size / colour | sure |
| NewTeammateDialog | **Model**: Electron the route name (with the account first when there is one) and "· the chat box's, until you pick one" on **one line** with Change (`.lc-button`, "Cancel" while open), the RoutePicker opening **under it**, the **EffortSlider** for effort, and the hint "Their messages, rooms and routines run on it. Picking another model in a chat with them changes it too." Rust a column: name, the "until you pick one" line on its own row (muted, no "·"), a Change button, the chat box's model menu, and effort as a row of **chips** ("Effort" Low Medium High); **no hint**. Rust's Change label never turns to Cancel | NewTeammateDialog.tsx:575-622 | ui/people_panel.rs:423-478 | layout / words / missing | sure |
| NewTeammateDialog | **Extra**: Rust has an "Account" row of pick buttons ("This computer's sign-in", each account, "(sign in)") when the agent has named accounts. Electron picks the account in the RoutePicker and shows it in the model's name | (none) | ui/people_panel.rs:989-1036 | extra / layout | sure |
| NewTeammateDialog | **Connectors are missing**: Electron's "Connectors" switch and the list of connectors this teammate may use, with the Off / On sentences about Claude Code's load | NewTeammateDialog.tsx:888-930 | (none) | missing | sure |
| NewTeammateDialog | **Own browser sign-ins is missing** (the switch and its On / Off sentences) | NewTeammateDialog.tsx:932-950 | (none) | missing | sure |
| NewTeammateDialog | **Voice is missing**: Electron a Select ("Talk’s own voice, from Settings", or one voice — about) | NewTeammateDialog.tsx:1071-1080 | (none) | missing | sure |
| NewTeammateDialog | **Pets** (the pet tiles, the other pets, "N removed. …") are not drawn in Rust's form; look_picker only knows a worn pet in the face | NewTeammateDialog.tsx:727-765 | ui/look_picker.rs:33, 81-117 | missing | likely |
| NewTeammateDialog | **Monthly limit**: Electron "No limit" placeholder and "Enter an amount like 5 or 12.50, or leave it empty for no limit." on bad input. Rust no placeholder; the error comes from core in red | NewTeammateDialog.tsx:952-980 | ui/people_panel.rs:1065-1079 | words | likely |
| NewTeammateDialog | **Instructions**: Electron a textarea with the placeholder "Answer in short bullet points. Ask before adding a dependency." Rust a text field with no placeholder. Rust shows the approval-mode sentence as a 12 secondary line after the folder; Electron shows it at the end as a **summary card** (padding 11/13, radius 9, card edge, raised) with "APPROVALS" in mono | NewTeammateDialog.tsx:983-995, 1086-1099; shell.css:11223 | ui/people_panel.rs:973-977, 986 | layout / words | sure |
| NewTeammateDialog | **Foot**: Electron "Cancel" (ghost) then "Create teammate" / "Save changes" (**primary**, ivory), right-aligned in the dialog foot. Rust the save button **first**, then Cancel, both its own plain `button()`; Tune lessons and Skills Remove also plain buttons where Electron uses ghost | NewTeammateDialog.tsx:1104-1116 | ui/people_panel.rs:1191-1198, 113-127 | layout / colour | sure |
