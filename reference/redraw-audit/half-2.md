# Redraw audit, half 2 (redraw-audit-2)

Referee: Electron main 3f8b2e0b2 (`~/work/locust`, read via `git show`, copy unpacked in `redraw-audit/e2/`).
Subject: Rust `apps/native` in `~/work/locust-wt/opus` at 064ffa4e7.
Paths: `E:` = `apps/desktop/src/renderer/src/` at 3f8b2e0b2; `R:` = `apps/native/src/` at 064ffa4e7.
Read from code only; no pictures were taken. "needs a picture" marks rows code cannot settle.

SUMMARY: (filled in at the end)

## Global notes

- Tokens: Rust compiles in its own branch's copy of `tokens.css` (`R:look/mod.rs:30`). Against 3f8b2e0b2 the values are the same; the opus copy lacks the Paper Mono `@font-face`, the `:root[data-codefont='paper']` mono swap and the `data-input='pointer'` focus-ring rule (E:tokens.css, end of file). Rust never reads `shell.css`; every size there is re-typed in Rust by hand, so all component sizes below were compared rule by rule.
- **Group labels (affects many components):** at 3f8b2e0b2 Electron's "round 1" rule (E:shell.css:25898-25953, 0.862) sets every group label in the UI face at 12px, weight 600, sentence case, `--lc-text-secondary`. That covers `.lc-sectionlabel`, `.lc-thread__marker`, `.lc-receipt dt`, `.lc-hometeam__head`, `.lc-settings__group`, `.lc-select__group`, `.lc-handoff__label`, `.lc-ledgerfail__label`, `.lc-calldivider` and about 25 more. Rust's shared label (`R:look/controls.rs:222`, `controls::label`, and `l.ty.label`) is still the old look: UPPERCASE 10.5px mono, tracked 0.14em, `--lc-text-muted`. It is used about 150 times in about 23 files. Each component row below that says "uppercase mono label" is this one cause.
- **Settings boxes (affects every settings component):** at 3f8b2e0b2 Electron's "Settings as a Mac's own" block (E:shell.css:25598-25760, 0.858) puts every settings section in a rounded box: `--lc-settings-box` (text-primary at 3.5%), radius 12, a 0.5px inset edge (text-primary at 7%), padding 14/16, 20 between boxes; consecutive one-line settings join into one box with an inset 8% rule between them (the rule stops 16 short of each side). Inside, a line's name is 13px/500, its explanation 12px on a 1.42 line in text-secondary, max 58ch, 1 between them; a section's own name is 13px/600. Rust's `settings_panel::line` (R:ui/settings_panel.rs:440-462) says so itself: "no card and no fill", a full-width hairline above each line, 14 above and below, names in `l.ty.control` (14px, weight 400) and explanations in `l.ty.body` (13px, line 18) with 4 between. So every Rust settings page lacks the boxes. Rows below that say "no settings box" are this one cause.
- **"One line, the rest under More" (affects most settings switches):** Rust applies what its comments call "review change 6": a switch's explanation is one fixed line, and what Electron says as its state sentence ("Off. Turn it on to…", "On. Scan the code…", "On, from anywhere. …") moves under a "More" fold (`settings_panel::switch_more`). Electron at 3f8b2e0b2 still shows the state sentence as the lede, changing with the switch. Found in R:ui/phone_section.rs:32-37, remote_mcp_card.rs, remote_control_card.rs, your_account_section.rs, scout_setting.rs, settings_panel.rs:465-476. Rows below that say "state sentence under More" are this one cause. Whether Colin approved this for Rust is not settled by the code (the review file it names is not in the opus folder).
- **Round 3 badges (affects every `.lc-tag`):** E:shell.css:26122-26175 (0.862, round 3) turns every `.lc-tag` (and `.lc-connectorhealth__state`) into a Mac-style status: no border, no pill, no padding, the word in the UI face at 12px/500, lower-cased then first letter raised ("Ready", "Completed", "Allow"), with a 6px dot in the tone's colour painted 3px in from the left (12px left padding). The same block makes page titles (`.lc-screen__title`) 20px/650 sentence case and the filled Send disc text-primary. Any Rust tag drawn as UPPERCASE mono, or as a pill, differs for this one cause.
- Words also live in `apps/native/core/src` (`locust_core`); every word search covered both `src/` and `core/src/`.

## Components

### Sidebar — DIFFERS (16 rows)

Rust: `R:ui/sidebar.rs` (column, rows, footer), `R:ui/conversation_list.rs`. Checked: brand, search, places, pinned places, faces strip, narrowing line, section headings, conversation row, footer. Not checked line by line: the room/teammate/routine row branch (E:components/Sidebar.tsx:1350-1770) and the rename fields.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| Sidebar | Section headings ("Needs you", "Pinned", a project's name, "Ungrouped", "Recents") are 14px sentence-case UI text, weight 400, padding 8/16/4. Rust draws them as the 10.5px mono tracked label; "Needs you" is also UPPERCASED. | Sidebar.tsx:685-788; shell.css:20415 `.lc-project__head` (font-size `--lc-text-control` 14px), :20437 `.lc-project__name` | sidebar.rs:1001-1011 (`section_label` uppercases via controls.rs:222; `section_name` uses `l.ty.label`), :1297, :1301, :1531 | size / words | sure |
| Sidebar | A conversation title at rest is `--lc-text-secondary` (#c7c3bc) and turns `--lc-text-name` only on hover or when chosen. Rust always uses `text-name`, so idle rows are brighter than Electron's. | shell.css:19913 `.lc-conv { color: var(--lc-text-secondary) }`, :19933 hover, :19938 is-active | sidebar.rs:412 `.color(l.c("text-name"))` | colour / state | sure |
| Sidebar | Conversation row corner radius: 7 (`--lc-radius-control`) vs 8. | shell.css:19913 `border-radius: var(--lc-radius-control)` | sidebar.rs:494 `.radius(8.0)` | size | sure |
| Sidebar | The comparison "vs" tag comes BEFORE the title, as a boxed tag: 10px, text-primary, 1px lime-border, radius 4, padding 0 4. Rust puts plain "vs" AFTER the title, 11.5 mono, muted, with no box. | Sidebar.tsx:1016; shell.css:15157 `.lc-conv__vs` | sidebar.rs:422-424 | layout / colour / size | sure |
| Sidebar | The order of the marks before the title: Electron goes routine clock, then "vs", then the app plug. Rust goes app plug, then routine clock (and puts "vs" after the title). | Sidebar.tsx:1011-1026 | sidebar.rs:384-405 | layout | sure |
| Sidebar | "on a call" in the age slot: Electron has an 11px waveform icon before the words, mono 11.5, muted, gap 4. Rust has no icon and uses the 12px UI label in text-secondary. | Sidebar.tsx:1034; shell.css:20050 `.lc-conv__age`, :20064 `.lc-conv__oncall` | sidebar.rs:432-434 | missing / colour / size | sure |
| Sidebar | The row's `⋯` button hover text: "Actions — including Save as routine" vs "Actions". | Sidebar.tsx:1048 `title` | sidebar.rs:453 `head_icon(..., "Actions")` | words | sure |
| Sidebar | Rust draws a solid green "Finished while you were away" dot on rows finished while unseen. Electron has no such dot (the Rust comment says so). | Sidebar.tsx:976-985 (amber / working / phase tone only) | sidebar.rs:541-543, 569-570 `RowDot::Unseen` | extra | sure |
| Sidebar | The "In the background" place (clock icon, words, count) under the places bar is not in the Rust sidebar. The panel exists (`background_runs.rs`), but the sidebar has no way into it. | Sidebar.tsx:1190-1198 | sidebar.rs:1114-1145 (only Cloud tasks and Benchmarks) | missing | sure |
| Sidebar | Pinned places (Cloud tasks, Benchmarks): Electron draws them as places buttons: 12px words (shell.css:25957 applies, since the pinned row is also `.lc-sidebar__nav.lc-sidebar__places`), a 14px icon in the words' text-secondary, padding 6/3 (6 on the left), gap 4, radius 7, and hover only brightens the words. Rust gives them its own row: 13.5px words, a muted icon, gap 10, padding 7/10, radius 8, and a hover fill. Benchmarks has no count in Rust. | Sidebar.tsx:1182-1208; shell.css:9589, :9623-9643, :25957 | sidebar.rs:1117-1145 | size / colour / state / missing | sure |
| Sidebar | Places bar hover: Electron changes the words to text-primary on hover; Rust has no hover on the three places. Top padding 4 (`--lc-space-2`) above the bar is missing in Rust (Rust puts 8 under the search instead). | shell.css:9562 padding `4px 6px 6px`, :9617 hover | sidebar.rs:1086-1110, :1115, :1651 `.pb(8.0)` | state / size | sure |
| Sidebar | Search box: Electron is inset 14 each side, magnifier 13px; on hover the border turns `--lc-border-hover`, on focus `--lc-focus-edge` plus a 3px glow. Rust is inset 10, magnifier 14, and has no hover or focus change. | Sidebar.tsx:1098; shell.css:276-325 `.lc-search` | sidebar.rs:1651-1671 | size / state | sure |
| Sidebar | Faces strip: faces are 32 (`BOT_SIZE.sidebarFaces`) in Electron, 26 in Rust (the Rust comment cites a 248 column, but its column is now 268). Strip padding is 4/6/6 in Electron and 2/10/10 in Rust. | botSizes.ts:27; shell.css `.lc-faces` padding `var(--lc-space-2) var(--lc-space-3) var(--lc-space-3)` | sidebar.rs:1761, :1824 `STRIP_FACE = 26` | size | sure |
| Sidebar | The Team pill at the end of the faces strip: Electron's is 11.5 UI text, padding 4/4, gap 4, radius 7; hover turns the words text-secondary; on the Team page it wears bg-selected with text-primary (`aria-current`). Rust: padding 4/6, gap 5, radius 8, a fill-only hover, and no chosen state. | Sidebar.tsx:1313; shell.css `.lc-faces__team`, `:hover`, `[aria-current='page']` | sidebar.rs:1810-1817 | state / size | sure |
| Sidebar | Narrowing line ("… of N conversations · Clear"): Electron margin 0 6 4, padding 4/6, gap 6, radius 7, 11.5px; Clear turns text-name on hover. Rust margin 10/8, padding 4/10, gap 10, radius 8, 12px, and Clear has no hover. | shell.css `.lc-faces__clear`, `.lc-faces__clearlink:hover` | sidebar.rs:1170-1180 | size / state | sure |
| Sidebar | Footer: Electron padding 6/8/8, Settings/Board words 13px (`--lc-text-description`), gap 5, padding 7/4. Rust padding 8/10/10, words 12px, gap 4. | shell.css:16975 `.lc-sidebar__footer`, :16994 `button` | sidebar.rs:1836-1860 | size | sure |

### Thread — DIFFERS (9 rows)

Rust: `R:ui/thread_view.rs` (column, header, composer and pickers), `R:ui/messages.rs` (turns), `R:ui/failed_turn_cards.rs` (receipt), `R:ui/cancellation_card.rs`, `R:ui/edit_message.rs`, `R:ui/handed_files.rs`, `R:ui/handoff_divider.rs`. Checked: column width and padding, person bubble, thread marker, end-of-turn offers (`.lc-rerun`), error cards, receipt, stopped note. The bubble matches: padding 12/16, radius 10, `--lc-bg-bubble-user`, max 78%, the turn gap (messages.rs:473-489). The column width matches: clamp(760, 68vw, 840) (thread_view.rs:1754).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| Thread | The thread marker ("Started from a voice call", "Started from another app · …", "Started …") is 12px UI, weight 600, sentence case, text-secondary. Rust draws it as the uppercase mono label. | Thread.tsx:866; shell.css:940, :25914 | messages.rs:81-89 `thread_marker` (`to_uppercase`, `l.ty.label`) | words / size / colour | sure |
| Thread | The end-of-turn offer rows ("No tool had run…" + Send again; "Ask mode…" + Run again with edits allowed): Electron indents them 36, draws a 2px green-border rule on the left, uses 13px muted words and gap 12, and gives the button a lime tint (lime-border, lime-tint, lime-text, 28 high) with a play or diff icon. Rust: no indent, no rule, 12px words, gap 10, a neutral button with no icon. | Thread.tsx:1949-1956, :2066-2085; shell.css:16494-16525 `.lc-rerun` | messages.rs:889-925 | layout / colour / size / missing | sure |
| Thread | A plan run's offer is missing: "This is the plan, not the work: nothing in the workspace has changed." with **Build this plan**. Also missing: Ask mode's "Ask mode answers in the conversation, so this stayed in the reply…" (answered with code). Rust only has the mode-refused sentence. | Thread.tsx:2066-2085 | messages.rs:909-925 (only `MODE_REFUSED_SENTENCE`); no "Build this plan" anywhere in R | missing | sure |
| Thread | "What the runtime said" (a fold under the mode-refused offer, holding the error) is missing. | Thread.tsx:2079-2083; shell.css:16531 `.lc-rerun__said` | — | missing | sure |
| Thread | The red ledger-failure card ("Stopped — the mission ledger could not be written", why line, safe/at-risk rows, **Show the ledger folder** and its path) is not drawn. `core/src/ledger_failure.rs` has the words, but nothing in `src/ui` calls it. | Thread.tsx:1966-2042 | core/src/ledger_failure.rs (unused by the UI) | missing | sure |
| Thread | The generic red card "The run could not continue" (shield icon, the error as its body), shown when the error is not already a line in the thread, is not in Rust. Rust shows errors only as coloured note lines. | Thread.tsx:2045-2054 | failed_turn_cards.rs:1-4 (error = a line) | missing | fairly sure (depends on when `errorAlreadyShown` is false; needs a picture) |
| Thread | "Stopped before it replied" is a `.lc-thread__note`: 13px muted, with a 2px border-button rule on the left and padding 2/0/2/10. Rust draws it as a plain 12px muted line with no rule. | Thread.tsx:1750; shell.css:879 | messages.rs:647-651 | size / layout | sure |
| Thread | The opened durable receipt: Electron's labels are 12px/600 text-secondary (the round-1 rule) and its values text-secondary, mono only for Runtime, Ran on, Run and cost. Rust's labels are 12px/400 muted at a fixed 88 wide, and every value is mono text-primary. Rust also lacks the **Unverified**, **Events** and cost rows, and the green/amber tone on the Ledger value and on the summary's verification word. | Thread.tsx:799-858; shell.css:2826-2850, :25914 | failed_turn_cards.rs:323-346 | missing / colour / size | sure |
| Thread | The receipt head's tag ("COMPLETED", "FAILED"…) is a `.lc-tag`, which round 3 draws as a 6px tone dot + the word in sentence case, UI 12/500 ("Completed"); the card is `.lc-card is-terminal is-<tone>`. Rust draws the tag as bare UPPERCASE mono words in the tone's ink with no dot, on a border-only card. (Corrected in the restart: the first run called Electron's tag a pill; round 3 at shell.css:26122 removed the pill.) | Thread.tsx:743-748; shell.css:26145-26175 | failed_turn_cards.rs:301-312 | words / colour / size | sure (the card's fill needs a picture) |


### TitleBar — DIFFERS (4 rows)

Rust: `R:ui/rail.rs:668-740` (`title_bar_with_needs_you`). Matches: height 38, padding 0 12, centred title 13px/600 muted, `Locust <build>` with no folder, right-side gap 12, the run count words "N running" in 11.5 mono muted, the needs-you words (`needs_you_chip`). Window controls are Windows/Linux only and were not compared (this is a Mac build).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| TitleBar | The needs-you chip's words are amber (`--lc-amber-text`), weight 400; Rust's are text-primary, weight 500. | shell.css:107 `.lc-needsyou` color amber-text | rail.rs:706 | colour / size | sure |
| TitleBar | The needs-you chip's hover: Electron shows a `--lc-border-strong` outline (transparent at rest), radius 7, padding 3/4 with a -4 margin, gap 6. Rust fills with hover-surface, radius 6, padding 3/8, no margin. | shell.css:107, :123 | rail.rs:697-703 | state / size | sure |
| TitleBar | The running dot is monochrome text-primary (`lc-tone-live`, "working is monochrome", 0.430) and pulses 1 → 0.28. Rust's dot is green and pulses 0.35 → 1. | TitleBar.tsx:46; shell.css:19011 `.lc-tone-live`, :470 `.lc-dot`, tokens.css:1025 `lcPulse` | rail.rs:716-722 `fill(p.green)` | colour | sure |
| TitleBar | Gap between the running dot and "N running": 6 vs 8. | shell.css:92 `.lc-runstate` gap space-3 | rail.rs:714 `.gap(8.0)` | size | sure |

### RailFlyout — DIFFERS (6 rows)

Rust: `R:ui/rail.rs:335-482` (`flyout`). Matches: card 268 wide, bg-raised-2, border-strong, radius 12; head 12/12/10 with a 30 face, name 14.5/500 text-name, status 13px in its tone, route 10.5 mono muted with the runtime mark 11; label row padding 9/12/5 and the mono count; rows 30 high, padding 0 8, gap 8, radius 7, 13px text-secondary, bg-selected + text-name when live or open; the turns pill; foot padding 6, actions 30 high, gap 9, 14px faint icons, all three action wordings; the filter action only beside the wide list.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RailFlyout | "Conversations" is a `.lc-fieldlabel`: 13px, weight 600, sentence case, text-secondary. Rust uses the uppercase 10.5 mono label. | RailFlyout.tsx:144; shell.css:10815 `.lc-fieldlabel` | rail.rs:387 `controls::label` | words / size / colour | sure |
| RailFlyout | "All of X's conversations" carries the shortcut "Ctrl 1" at its right (10.5 mono muted). Rust has no shortcut on that action. | RailFlyout.tsx:208-211; shell.css:18716 `.lc-railflyout__key` | rail.rs:451-457 | missing | sure |
| RailFlyout | Row dot tones come from `missionPhaseView` (no list quieting here): running = text-primary and pulsing, completed = blue, completed with a broken record = amber, interrupted/failed = red, cancelled = muted. Rust: running green and still, failed red, waiting/blocked amber, everything else faint (so finished rows are grey, not blue, and interrupted is not red). | RailFlyout.tsx:154, :187; status.ts:490-507 | rail.rs:396-401 | colour / state | sure |
| RailFlyout | Right-click on a row opens the same conversation menu as the sidebar (rename, Save as routine…), and Rename turns the row into a 30-high field in place. Rust rows only open on a press; no menu, no rename field in the flyout. | RailFlyout.tsx:155-185 | rail.rs:403-440 | missing / behaviour | sure |
| RailFlyout | The empty line ("X has no conversations yet…") is padded 2/12/12; Rust pads 10/12 (8 more above). | shell.css:18671 `.lc-railflyout__empty` | rail.rs:378 `.px(12.0).py(10.0)` | size | sure |
| RailFlyout | Pinned close: Electron closes on Esc or a press outside the card but not on the rail slot itself; Rust makes the card modal (`modal(true, close)`). Whether a press on another rail face then reopens in one press needs a picture/try. | RailFlyout.tsx:93-111 | rail.rs:475 | behaviour | needs a picture |

### ThreadItems — DIFFERS (10 rows)

Rust: `R:ui/reply_actions.rs:1044-1110` (`reply_style`, `REPLY_FLOW`: the Markdown), `R:ui/activity_drawers.rs:377-505` (plan answer, plan card), `R:ui/messages.rs:757-830` (live step line), `R:ui/failed_turn_cards.rs:155-170` (`diagnostic`), `R:ui/free_offer.rs:273-295` (quiet line). Matches: paragraph/heading/list/quote/rule/table sizes and spacing, code block (diff-surface #16191a, border-card, radius 8, padding 10/12, mono 11.5 on 1.6), inline code 0.92em, table header 500 text-secondary with hairline rules, the plan card's box (border-card, radius 10, bg-raised), head padding 8/12, "N of M done", "N not checked off" in amber only when stopped and both hover sentences, step markers (green ring + 11 check, lime ring while running, 0.55 when unreached), the 34 face and the 6 gap before the orb on the live line. Not checked: PullLinkChip/IssueLinkChip (see PullRequestChip), the table's row actions, AgentAvatar.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ThreadItems | A link in a reply shows its host inline after the words, " (host)" in mono 0.86em muted. Rust puts the host only in the link's hover help. | ThreadItems.tsx:87; shell.css:16393 `.lc-link__host` | reply_actions.rs:805, :1154 `.link_help(link_host)` | missing / layout | fairly sure |
| ThreadItems | A link the system refused to open says why beside it ("That link could not be opened. Nothing in the conversation changed.", or the host's message). Rust has no such line. | ThreadItems.tsx:76-97 `.lc-link__refusal` | — (word not in R) | missing | sure |
| ThreadItems | Plan as the answer (Plan mode, no run): the steps are in the mono face (`.lc-plan__step` font-family is not overridden by `.is-answer`), 13.5, text-primary, letter-spacing -0.01em; the ordinal is 11.5 mono muted, right-aligned in an 18 gutter (24 past nine); gaps 6; 6 above the list. Rust: steps in the UI face 13, ordinal 13 mono in a 14/22 gutter, gaps 8, nothing above. | shell.css:9914, :9938-9965 | activity_drawers.rs:380-397 | size / layout | sure (the mono face needs a picture to confirm) |
| ThreadItems | Live line: the clock, "step N of M" and the trailing notes are `.lc-rail__meta`: mono 11.5 muted. Rust draws them in the UI face at 12 (`type_::LABEL`). | ThreadItems.tsx:1233, :1246; shell.css:9461 `.lc-rail__meta` | messages.rs:795-797, :801-802 | size | sure |
| ThreadItems | Live line: "step N of M" is a pill control (border-button, radius 999, padding 1/6/1/8, a chevron with gap 3; hover and open turn it text-primary with border-hover). Rust draws it as plain words with a hover fill and no chevron. | shell.css:10359-10386 `.lc-livestep__step.is-control` | messages.rs:805-812 | layout / state | sure |
| ThreadItems | "no word for N min" with Stop sits ON the live line after the clock, in amber mono 11.5, Stop an amber link. Rust draws it as a separate row under the thread (padding 0 24 12), in muted 12 UI, with Stop in text colour. | ThreadItems.tsx:1235-1244; shell.css:10167, :19196, :10177 | free_offer.rs:273-293 | layout / colour / size | sure |
| ThreadItems | Rust's live line says "Stopping…" and stands still after Stop is pressed; Electron keeps saying what it was doing (Rust comment says Colin approved this on 26 Nov). | Composer.tsx:2315-2333 (dims Stop only) | messages.rs:764-767 | extra (approved) | sure |
| ThreadItems | Diagnostic line: the rule on the left is always `--lc-border-card` (only the words and shield take the tone); text is 13px. Rust colours the rule red-border/amber-border and uses 12px. | ThreadItems.tsx:1453; shell.css:10609 `.lc-diagnostic` | failed_turn_cards.rs:158-169 | colour / size | sure |
| ThreadItems | A diagnostic with an action has a pill button under the words (26 high, radius 999, border-control, bg-control, text-primary). Rust's `diagnostic` takes no action, so no button can appear. | ThreadItems.tsx:1462-1474; shell.css:10630 | failed_turn_cards.rs:156 (signature has no action) | missing | sure |
| ThreadItems | The running plan step's marker grows to 20×20 with a transparent ring while the orb is in it; when the turn is running but not "underway" (no orb) Electron still uses the 20 box, Rust the 16 lime ring. Edge case. | shell.css:21718 | activity_drawers.rs:455-472 | size | needs a picture |

### ThemeSetting — DIFFERS (4 rows)

Rust: `R:ui/settings_panel.rs:1253-1310` (Appearance page, Theme). Matches: the words (heading "Theme", the three ledes via `workspace_settings::theme_lede`, Dark / Light / Match computer).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ThemeSetting | Layout: Electron is one `.lc-settingline` — name and lede on the left, the choice on the RIGHT of the same line. Rust stacks heading, lede, then the buttons underneath, and does not use its own `line()` helper here. | ThemeSetting.tsx:33-56; shell.css:13018 `.lc-settingline` | settings_panel.rs:1264-1310 (a `col`) | layout | sure |
| ThemeSetting | The choice is a segmented control: one track (`--lc-segment-track`, radius 9, padding 2, hairline inset), 24-high buttons at radius 7, muted words at 500; the chosen one gets `--lc-segment-thumb` and its shadow in text-primary. Rust draws three separate buttons (LABEL 12/400, padding 7, radius 6, gap 6; chosen = bg-selected, others = field fill). | shell.css:3608-3647 `.lc-segmented` | settings_panel.rs:101-107 `active_button`, :1284-1308 | layout / colour / size | sure |
| ThemeSetting | The name "Theme" is 13px/500 in the settings pane; Rust uses TITLE 13/600. | shell.css:25722 | settings_panel.rs:1271 `type_::TITLE` | size | sure |
| ThemeSetting | No settings box around it (see global note); Rust pads it 10 on all sides instead. | shell.css:25614 | settings_panel.rs:1268 `.padding(10.0)` | layout / colour | sure |

### VoiceSettings — DIFFERS (4 rows)

Rust: `R:ui/voice_settings.rs:72-158` (`section`). Matches: the three choices' words, "(Windows only for now)" and Fast/Accurate disabled off Windows, the key note words, "Replace saved key" / "API key", Save key / Remove key, "API key saved on this computer." / "API key removed.".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| VoiceSettings | The model is a dropdown (`Select`, one closed control showing the chosen mode). Rust draws all three choices as a stacked column of buttons, 320 wide. | VoiceSettings.tsx:34-39 | voice_settings.rs:81-98 | layout | sure |
| VoiceSettings | The key field and buttons: Electron's field is `.lc-input` and "Save key" is the boxed control (`lc-control--boxed`), "Remove key" an unboxed control. Rust: a 32-high field with padding 6 and radius 6 on bg-control, both buttons neutral `controls::button`. | VoiceSettings.tsx:42-44 | voice_settings.rs:105-142 | colour / size | needs a picture |
| VoiceSettings | The notes are `.lc-settings__note` (12px, line 1.42, text-secondary in the pane); Rust uses `l.ty.body` (13) in text-muted. | shell.css:25730 | voice_settings.rs:125, :148 | size / colour | sure |
| VoiceSettings | No settings box (global note). | shell.css:25614 | settings_panel.rs:440 | layout | sure |

### TalkVoice — DIFFERS (3 rows)

Rust: `R:ui/voice_settings.rs:161-210` (`talk_section`). Matches: heading "Talk's voice" and its lede, "Name — about" choice wording.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| TalkVoice | The voice is a `Select` dropdown; Rust draws a button with the chosen name that, pressed, opens a column of one button per voice below it in the page. | TalkVoice.tsx:31-41 | voice_settings.rs:173-201 | layout / behaviour | sure |
| TalkVoice | "Hear it" (VoicePlay) beside the dropdown is missing: no way to hear a voice before choosing it. | TalkVoice.tsx:43 | — ("Hear it" not in R) | missing | sure |
| TalkVoice | The read-failure line "Talk's voice could not be read. Calls use ChatGPT's default." is not in Rust (Rust has a `talk_error` line but not these words). | TalkVoice.tsx:21 | voice_settings.rs:205-208 | words | fairly sure |

### VoicePlay — MISSING

"Hear it" / "Getting X…" / "Stop", the play/pause icon 13, the hover sentence "Hear X say hello. The first time takes a few seconds, on your ChatGPT plan." and "X could not be played. Try again." have no Rust counterpart (no match for any of them in `src/` or `core/src/`).

### TalkShortcutSetting — MISSING (Windows only)

Electron draws it only on Windows (`platform !== 'win32'` returns nothing), so on a Mac both apps show nothing. Rust has no drawing of it on any platform: none of "Off. Turn it on to start Talk from any app with a key press.", "Press the new keys…", "Press keys…", or the Talk-from-any-app switch is in `src/`. `core/src/talk_shortcut.rs` has the shortcut's logic (`valid`, `from_press`, a status/`set`), and `settings_pages.rs:107` lists "Talk from any app" as a search word, but nothing in `src/ui` draws the line.

### PhoneSettings — DIFFERS (5 rows)

Rust: `R:ui/phone_section.rs:1366-1600` (`section`), words at :30-60. Matches: every sentence of the Wi-Fi, relay, pairing, GitHub and quiet-hours parts (same constants), the QR code (dark on white, same generator), the two ways' words, Pair a phone / Copy the link / Open in your browser / New code, device state words ("Open now", "Last open …", "· signed in with GitHub", "· alerts on").

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| PhoneSettings | The lede changes with the state ("Off. Turn it on to check on…", "On, from anywhere. …", "On. Scan the code…"). Rust always shows "Check on your teammates from your phone…" and puts the state sentence, without its "On."/"Off." start, under More. | PhoneSettings.tsx:107-113 | phone_section.rs:32-40, :1417-1428 | words / layout | sure |
| PhoneSettings | "From anywhere / Only on this Wi-Fi" is a `.lc-segmented` track (see ThemeSetting). Rust draws two separate rounded rows (padding 6/10, radius 7). | PhoneSettings.tsx:117-124; shell.css:3608 | phone_section.rs:1440-1460 `way_button` | layout / colour | sure |
| PhoneSettings | "With Full window on, open app.locust.lol/desk in that device's browser…" (shown when a device has Full window on) is missing. | PhoneSettings.tsx:162 | — | missing | sure |
| PhoneSettings | The read/change failures "This setting could not be read. It is unchanged." / "This setting could not be changed. It is unchanged." are not in Rust. | PhoneSettings.tsx:67, :79 | — | words | sure |
| PhoneSettings | When the phone host is absent Rust shows its own line "Your phone opens when Locust runs on its own engine." in a padded column; Electron has no such state. Notes use `l.ty.body` 13 instead of `.lc-settings__note` 12; no settings box (global notes). | — | phone_section.rs:1367-1374 | extra / size | sure |

### YourAccountSettings — DIFFERS (3 rows)

Rust: `R:ui/your_account_section.rs`. Checked words and structure (signed-out guide, sync switch, recovery code, bring-here form, ask/approve, Sync now / Delete my copy); sizes only through the shared settings causes.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| YourAccountSettings | "Off. Your copy stays as it was; turning sync on again needs no new code." is said as the lede; Rust drops "Off." and puts it under More (state sentence under More). | YourAccountSettings.tsx:99 | your_account_section.rs:16-17 | words / layout | sure |
| YourAccountSettings | "Your account could not be read. Nothing changed." and "That did not finish. Nothing changed." are not in Rust. | YourAccountSettings.tsx:49, :73 | — | words | sure |
| YourAccountSettings | No settings box; notes at 13 instead of 12; the green "copy saved" note (`lc-settings__note lc-tone-green`) needs a picture to confirm Rust's tone. | shell.css:25614, :25730 | your_account_section.rs | layout / size | needs a picture |

### RemoteMcpSettings — DIFFERS (2 rows)

Rust: `R:ui/remote_mcp_card.rs` (LEDE_ON/LEDE_OFF at :20-21). Words of the apps list and "stay" switch match.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RemoteMcpSettings | The lede starts "On." / "Off." and changes with the switch; Rust's constants drop "On."/"Off." (state sentence under More). | RemoteMcpSettings.tsx:60-61 | remote_mcp_card.rs:20-21 | words | sure |
| RemoteMcpSettings | Electron's line is `.lc-settingline--sub` (indented under Your phone, its own heading at 13/500). Rust: no settings box, sizes 14/13 (global notes). | RemoteMcpSettings.tsx; shell.css `.lc-settingline--sub` | remote_mcp_card.rs | layout | needs a picture |

### RemoteControlSetting — DIFFERS (3 rows)

Rust: `R:ui/remote_control_card.rs:76-140`. Matches: the label, the output/errors rows' words, "Only the start…".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RemoteControlSetting | The lede is always "<state> It needs your claude.ai sign-in; API keys do not work. Team and Enterprise owners must allow Remote Control." Rust, when running or off, shows a fixed LINE and puts state + sign-in under More. | RemoteControlSetting.tsx:70-73 | remote_control_card.rs:80-84 | words / layout | sure |
| RemoteControlSetting | The organization note (`ManagedPolicyNote`) under the label when phone access is managed is not drawn; Rust only disables the switch. | RemoteControlSetting.tsx:68 | remote_control_card.rs:76-100 | missing | sure |
| RemoteControlSetting | Output rows: Electron `.lc-remoteoutput` label + `<pre>` text; Rust LABEL 12 muted + 12 mono text-primary, row padding 10 / gap 16 (Electron `.lc-settingrow`). Needs a picture for exact sizes. | RemoteControlSetting.tsx:77-82 | remote_control_card.rs:103-125 | size | needs a picture |

### ScoutSetting — DIFFERS (6 rows)

Rust: `R:ui/scout_setting.rs` (`setting_line` :101, away line :293-356, the rest :880-1070). Matches: the headings and ledes of the watches, How often, Morning brief, Quiet hours, Wait while you're working; "Every hour"/"Every N minutes"; "Last away look: …".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ScoutSetting | How often / Morning brief / Quiet hours / fixer teammate / fixes a day are dropdowns (`Select`). Rust draws each as a wrapping row of option chips. | ScoutSetting.tsx:40-46, :321-346 | scout_setting.rs:913-1029 `option_chip` | layout | sure |
| ScoutSetting | The last line is "Tell me in Windows" (Electron says Windows even on a Mac) and Quiet hours says "nothing in Windows". Rust says "Desktop notifications" and "no desktop notifications". Rust's words are better on a Mac, but differ. | ScoutSetting.tsx:337, :359 | scout_setting.rs:1028, :1053 | words | sure |
| ScoutSetting | "No away look yet: the first comes once your computer is off." (on, never looked) is missing; Rust says nothing then. | ScoutSetting.tsx:94 | scout_setting.rs:326-328 | missing | sure |
| ScoutSetting | Waiting for the merge: "Merge the pull request in R to start. Locust notices once it is merged." vs Rust "Merge the pull request in R. Scout starts looking from there once it's merged." | ScoutSetting.tsx:90 | scout_setting.rs:318 | words | sure |
| ScoutSetting | The away lede "…the 2,000 free Actions minutes your private repository gets…" vs Rust core "…a private repository gets…". | ScoutSetting.tsx:83 | core/src/scout_away.rs:1651 | words | sure |
| ScoutSetting | Rust's own `setting_line` here is not the settings-panel one: heading TITLE 13/600 (Electron 13/500), lede LABEL 12, padding 10, gap 12 (Electron 24), and the `--sub` indent is absent. Plus "Scout's setting was not changed. Try again." is missing. | shell.css:25722, :25747; ScoutSetting.tsx:200 | scout_setting.rs:101-125 | size / layout / words | sure |

### SavedApprovalRules — DIFFERS (3 rows)

Rust: `R:ui/people_panel.rs:600-850` (words from `core/src/approval_rule_store.rs`). Matches: lede, note, empty line, "Answered N card(s).", Remove / Remove all / Keep them / Start over / Remove all rules, the try-a-rule field and placeholder.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| SavedApprovalRules | ALLOW / NEVER is a `.lc-tag`, which round 3 draws as "Allow" / "Never": sentence case, UI 12/500, a 6px dot before it, in lime-text (near-white #f2efe9 in dark) or red-text. Rust draws "ALLOW"/"NEVER" in capitals, 12/400, green or red, no dot. | SavedApprovalRules.tsx:79; shell.css:26145-26175, :19006 | people_panel.rs:651-670 | words / colour | sure |
| SavedApprovalRules | The rules sit in a `.lc-settingcard` with `.lc-policyrow` rows and ghost buttons; "Remove all" is the red `.lc-denybutton`. Rust uses one neutral `button` for all of them. | SavedApprovalRules.tsx:76-129 | people_panel.rs:766, :801, :816 | colour | fairly sure |
| SavedApprovalRules | "The saved rules could not be read. Every card asks until they can." and "The rules could not be removed. They still answer cards; try again." are not in Rust. | SavedApprovalRules.tsx:26, :55 | — | words | sure |

### OwnCommand — DIFFERS (7 rows)

Rust: `R:ui/own_commands_ui.rs:177-212` (`ask_card`, CommandAsk), `R:ui/terminal_panel.rs:302-365` (the `!` command entries, CommandEntry). Matches: the ask sentence, Allow / Not now, "Running"/"Stopped"/"Ended"/"Exit N", "Stop this command".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| OwnCommand | CommandAsk card: padding 8, gap 6, margin 0 4 6, bg-raised-2, border-strong, radius 10. Rust: padding 10, gap 8, no margin, bg-raised, hairline border, radius 9. | shell.css:24861 `.lc-commandask` | own_commands_ui.rs:186-193 | colour / size | sure |
| OwnCommand | CommandAsk lines are a bulleted list indented 16, mono 11.5. Rust lists them without bullets or indent in the terminal mono at text-primary. | OwnCommand.tsx:24-26; shell.css:24872 | own_commands_ui.rs:181-183 | layout | sure |
| OwnCommand | CommandEntry: the whole entry is right-aligned, max 78% wide, like a sent message; the `!command` is a person bubble (`.lc-bubble`). Rust draws it left-aligned, full width, the command as plain 12px text with no bubble. | OwnCommand.tsx:44-46; shell.css:24812, :24823 | terminal_panel.rs:312-319 | layout / colour | sure |
| OwnCommand | The output sits in a card (bg-raised, border-card, radius 10, padding 8), mono 11.5, text-primary. Rust: no card, mono in text-secondary. | shell.css:24827 `.lc-command__output` | terminal_panel.rs:321-327 | layout / colour | sure |
| OwnCommand | The status bar is mono 11.5 muted, only the status word. Rust adds " · <duration>" and uses 12px UI. | OwnCommand.tsx:41, :48-50; shell.css:24846 | terminal_panel.rs:340-344 | extra / size | sure |
| OwnCommand | While running: Electron "Running" in muted mono plus a Stop `.lc-button`. Rust: "Running" in amber, Stop as bare secondary words. | OwnCommand.tsx:49-52 | terminal_panel.rs:346-352 | colour / layout | sure |
| OwnCommand | The omitted-output note is mono 11.5 muted; Rust uses the default text style in muted. | shell.css:24841 | terminal_panel.rs:330 | size | fairly sure |

### OwnModels — DIFFERS (2 rows)

Rust: `R:ui/own_models_card.rs`. Checked words and structure only (kept list, Test, the tools switch with its hover words, Remove, the add form's five fields and Add model); sizes only through the shared settings causes.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| OwnModels | While Test waits Electron says "Testing… A model that is starting up can take a minute to answer."; Rust has no waiting words. | OwnModels.tsx:24 `OWN_MODEL_TESTING` | own_models_card.rs:160 (no such text) | missing | sure |
| OwnModels | Test's failure lines "That model could not be tested. It is kept as it was." / "…Nothing was added." are not in Rust. | OwnModels.tsx:99, :219 | — | words | sure |

### TelegramSettings — MATCHES (words and structure; sizes only through the shared settings causes)

Rust: `R:ui/chat_apps_section.rs` (Discord, Slack and Telegram share one row walker). Every visible sentence, button and QR label matches; the two word-check misses are the aria-label of the chat list and a template. The settings box and note-size causes (global notes) apply.

### PlusMenu — DIFFERS (4 rows)

Rust: `R:ui/thread_view.rs:1782-1844` (`plus_button`, `plus_menu`). Matches: the + at the box's left, disabled while a turn runs, its label and hover words, the two choices' names.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| PlusMenu | Electron's menu is the "liquid" + : pressing it sends two round 36px buttons (file and folder icons, 16px) flying out of the + in a gooey blob (550ms bouncy, 40ms stagger; up 64, and right 54/up 34), each with a small frosted label beside it (13px/500, padding 5/11, radius 9, a card-edge inset; round 3 at shell.css:26196). Rust opens an ordinary 280-wide popover menu (bg-raised-2, border-strong, radius 11, padding 4) with two rows. | PlusMenu.tsx:20-60, :167-235; shell.css:21979, :22063-22090 | thread_view.rs:1798-1844 | layout / behaviour | sure |
| PlusMenu | Rust's rows add a second line Electron does not have: "Their paths go with your message" and "The folder teammates work in" / "None is chosen yet". | — | thread_view.rs:1820, :1836 | extra / words | sure |
| PlusMenu | Electron's "Choose a folder" is disabled (with the on-the-computer reason as its hover) in a browser copy, and named "Choose a folder — none is chosen yet" when no folder is set. Rust never disables it. | PlusMenu.tsx:190-192 | thread_view.rs:1836 | state | fairly sure (the browser copy may not apply to Rust) |
| PlusMenu | The + itself: Electron's is a 36 round button in `--lc-chip-text` inside the liquid surface; Rust uses the generic `head_icon`. | shell.css:21979 | thread_view.rs:1785 | size / colour | needs a picture |

### StatusChip — DIFFERS (3 rows)

Rust: `R:ui/reply_actions.rs:419-462` (`status_pressed`, `status_strip`); the chip itself is a styled link span (`markdown_prep::reply_link_look`). Matches: only where the thread has a box, the other statuses offered, the drafted sentence (`status_ask`).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| StatusChip | The other statuses open as a small dropdown right under the chip (absolute, 4 below; bg-raised, hairline border, radius 7, padding 4, dropdown shadow; items stacked, padding 3/4, hover bg-control). Rust puts a wrapping strip of choices under the whole reply, inline in the flow. | StatusChip.tsx:24-39; shell.css:8279, :8293, :8301 | reply_actions.rs:429-461 | layout | sure |
| StatusChip | Rust's strip starts with the visible words "Change the status of X"; in Electron those words are only the chip's hover title. | StatusChip.tsx:19 (title) | reply_actions.rs:438 | extra / words | sure |
| StatusChip | The chips: Electron pill (radius 999, padding 1/8, 13px, line 1.5, a transparent 1px border); hover brightens 1.15. Rust's choice chips are 12px, padding 4, radius 3, no hover. | shell.css:8235, :8274 | reply_actions.rs:442 | size / state | sure |

### Select — DIFFERS (2 rows)

Rust: one real dropdown, the sidebar's source picker (`R:ui/sidebar.rs:595-680`, `rune_kit::Select`), with Select.tsx's keyboard (`R:look/select_keys.rs`). Not compared rule by rule: that picker's menu against `.lc-select__menu`.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| Select | Electron uses its dropdown in CompareView, NewTeammateDialog, RoutineDialog, RoutineFileDialog, RoutineInputs, ScoutSetting (×5), Sidebar, TalkVoice, VoiceSettings and App. Rust uses `rune_kit::Select` only in the sidebar; every other place draws the choices open instead (rows of chips or a column of buttons; see VoiceSettings, TalkVoice, ScoutSetting). | grep `<Select` over E:components | sidebar.rs:595 is the only `rune_kit::Select` | layout | sure |
| Select | The menu's group headings (`.lc-select__group`) are still the old uppercase mono label in Electron's CSS at :13516, but the round-1 rule at :25913 restyles them as 12px/600 sentence case. Rust's only Select has no groups, so this cannot differ yet. | shell.css:13516, :25913 | — | (none yet) | sure |

### TimeMarker — DIFFERS (2 rows)

Rust: `R:ui/time_marker.rs`. Matches: hairline – words – hairline, muted, "day · time · elapsed · note".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| TimeMarker | The words are in the UI face at 12px (a later rule: "sentences about the conversation… not machine output"). Rust uses mono 11.5 (`l.ty.mono`). | shell.css:26073-26080 (overrides :2749) | time_marker.rs:45 | size | sure |
| TimeMarker | Gap 12 and padding 6/0; Rust gap 16 and padding 8/0. | shell.css:2736 `.lc-timemark` | time_marker.rs:38-39 | size | sure |

### UsageLine — DIFFERS (5 rows)

Rust: `R:ui/usage_line.rs:25-58`, placed on Home at `R:ui/home_panel.rs:1524`. Matches: shown only with turns, the words "Usage", "last 30 days", the facts, "Details" + 12 chevron, bar hover words, 3-wide bars 14 high.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| UsageLine | "Usage" is an `.lc-agenthead__label`: after rounds 1 and Home's step up, 13px/600 text-secondary. Rust: 14px/400 text-primary. | shell.css:25913, :26060 | usage_line.rs:36 | size / colour | sure |
| UsageLine | "last 30 days" is mono 11 muted; Rust UI 13 muted. | shell.css:6488 `.lc-agenthead__note` | usage_line.rs:37 | size | sure |
| UsageLine | The facts follow the note (gap 9) and the press area fills the rest, with Details pushed to the far right (`margin-left: auto`) and gap 14 between facts and spark. Rust puts a spacer after the note, so facts, spark and Details are grouped at the right with gaps 10. | shell.css:6467, :23853, :23917 | usage_line.rs:31-50 | layout | sure |
| UsageLine | Colours: facts and Details text-secondary, turning text-primary on hover (bars to muted on hover); bars faint, today's text-secondary, an empty day a 2px border-strong stub. Rust: Details text-primary always, no hover; bars muted, today's text-primary, empty day 1.5px hairline. | shell.css:23853-23913 | usage_line.rs:30, :46-49 | colour / state | sure |
| UsageLine | In a window under 740 high the line hides and a small "Usage" chip with the spark appears in the accounts row (`UsageChip`). Rust has no chip and always shows the line. | UsageLine.tsx:80-90; shell.css:23928, :23956-23960 | — | missing | sure |

### TurnUndo — DIFFERS (5 rows)

Rust: `R:ui/turn_undo.rs:121-196`. Matches: every sentence (undone, nothing put back, left-alone lines, the ask, "Too large to have been kept", Undo / Undoing… / Keep them), when it shows.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| TurnUndo | Text size 13 (`--lc-text-description`); Rust 12 (`type_::LABEL`) throughout. | shell.css:23419 `.lc-turnundo` | turn_undo.rs:8, :141, :164 | size | sure |
| TurnUndo | Asking: the question and its buttons flow on one wrapping line (baseline, gaps 4/6), the words text-secondary. Rust stacks the question over a separate button row, and the question is text-primary. | shell.css:23419, :23448 | turn_undo.rs:168-176 | layout / colour | sure |
| TurnUndo | Buttons: "Undo these changes" is muted, padding 3/6, radius 7, pulled 6 left, hover bg-control + text-secondary; "Undo" has a bg-control fill in text-primary (hover adds a border-strong outline); "Keep them" like the ask. Rust: all three the same — text-secondary words, padding 6, no fill, no hover. | shell.css:23427-23464 | turn_undo.rs:7-9 | colour / state / size | sure |
| TurnUndo | The left-alone files are a list indented 8 under the line, "<path> left as it is: why" in one sentence. Rust draws each as a row of two texts with no indent. | TurnUndo.tsx:60-68; shell.css:23469 | turn_undo.rs:142-149 | layout | fairly sure |
| TurnUndo | Rust adds "Undo could not finish: <why>" under the ask on a refusal; Electron shows no refusal line (it just sets the new state). | TurnUndo.tsx:96-103 | turn_undo.rs:180-182 | extra | sure |

### ThreadFind — DIFFERS (5 rows)

Rust: `R:ui/thread_find_bar.rs:1-100`. Matches: the placeholder/label "Find in this conversation", the count words (`find_count_words`), "Also search the N earlier turn(s)", Enter / Shift+Enter / Esc.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ThreadFind | Electron's find is a small floating box pinned at the top-RIGHT of the thread (sticky, height 0 so nothing moves; margin 6 from the top, 8 from the side), a card: bg-raised, border-card, radius 10, the menu shadow. Rust draws a full-width strip across the top (bg-raised with a bottom hairline, padding 8/12) that pushes the thread down. | shell.css:7063-7065 | thread_find_bar.rs:19-27 | layout | sure |
| ThreadFind | A 13px magnifier starts the box; Rust has none. | ThreadFind.tsx:162 | thread_find_bar.rs:19-40 | missing | sure |
| ThreadFind | The field is borderless and 180 wide, 13.5px, faint placeholder, sitting in the box; focus lights the whole box (focus-edge + 3px glow). Rust's field grows to fill the strip on its own field fill, radius 6, no focus ring. | shell.css:7066-7071 | thread_find_bar.rs:30-37 | size / state | sure |
| ThreadFind | Previous / Next / Close are 26×26 icon buttons (chevron up, chevron down, ×) with the hover words "Previous match (Shift+Enter)", "Next match (Enter)", "Close (Esc)". Rust draws them as the words "Previous match", "Next match", "Close find" (12px), with no icons and no hover sentence. | ThreadFind.tsx:170-178; shell.css:7073-7077 | thread_find_bar.rs:44-75 | layout / words | sure |
| ThreadFind | The count is mono 11.5 muted, right-aligned in at least 64; Rust 12px UI. "Also search…" is a small bordered button under the box (border-card, radius 7, bg-raised); Rust's is padded words (6/12). | shell.css:7072, :7078 | thread_find_bar.rs:41, :86-93 | size / layout | sure |

### PromptRail — MATCHES

Rust: `R:ui/prompt_rail.rs` (a port of promptRail.ts and PromptRail.tsx). Checked: shown from 4 of your messages, the 14-wide track, 14 marks with a 6 dot (muted; brighter when current or hovered), the tip (max 240, padding 6/10, radius 10, bg-raised, border-card, 13px line in text-primary and the keys line muted). No difference found from the code.

### NextSteps — DIFFERS (7 rows)

Rust: `R:ui/next_steps.rs:35-172`. Matches: "1 suggested task" / "N suggested tasks", title, brief cut at two lines on 1.45, "Do it here", "Start", "Put away: <title>" label, × puts it away.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| NextSteps | Electron is ONE card (max 560 wide, 10 above) with a head strip (padding 9/14, a card rule under it) and the tasks as rows inside it (padding 11/14/12, a card rule between rows). Rust is a padded card (12, gap 8) holding each task as its own inset box (bg-window, border-control, radius 6, padding 10). No max width in Rust. | shell.css:6952-6986 | next_steps.rs:72-80, :158-168 | layout / colour | sure |
| NextSteps | "Start all" (a link button at the right of the head when there are two or more tasks) is not in Rust (its header says why). | NextSteps.tsx:30-41; shell.css:4029 `.lc-linkbutton` | next_steps.rs:2-3, :69-71 | missing | sure |
| NextSteps | The task title is weight 500; Rust 400 (`l.ty.body`). | shell.css:6992 | next_steps.rs:92-94 | size | sure |
| NextSteps | The × is a 28×28 icon button (radius 8, muted, hover hover-surface-strong + text-primary, presses to 0.94) with the hover words "Put it away". Rust: padding 6/2, radius 4, hover-surface fill only, no hover words. | shell.css:248, :17683-17695; NextSteps.tsx:49 | next_steps.rs:105-116 | size / state / words | sure |
| NextSteps | "Do it here" is a ghost button (transparent border and fill). Rust draws it as the filled neutral button, same as Start. | shell.css:7017 `.lc-nextstep__here` | next_steps.rs:124 | colour | sure |
| NextSteps | The buttons sit at the RIGHT of the row (`justify-content: flex-end`), gap 6. Rust puts them at the left, gap 8. | shell.css:7010 | next_steps.rs:120 | layout | sure |
| NextSteps | Electron shows the cards only when no turn is running (Thread passes no `nextSteps` while `running`). Rust keeps them during a running turn and only drops Do it here (its own test, "busy"). | Thread.tsx:1853 | next_steps.rs:121, tests `offer_no_do_it_here…` | behaviour | sure |

### OnTheComputer — MATCHES (not applicable)

Electron draws something only when the page runs in a browser (the controls disabled in a bare fieldset, plus a 13px text-secondary note "where they work"); on the computer it draws its children untouched. The Rust window is always on the computer, so it draws the children untouched too. No Rust code is needed; none found (`R:` has no browser desk).

### OpenInTerminal — MATCHES

Rust: `R:ui/terminal_panel.rs:686-760` (`terminal_offer`, `opened`), `R:ui/header_menu.rs:15-18`. Electron no longer draws the `</>` button (App.tsx:10360-10365: "in the menu only"); the entry is "Open in terminal (<runtime>)" in the header `⋯`, first after Verbose, absent while a run holds the session. Rust: same place, same words, same rules (RESUMABLE / COMES_BACK lists, own models refused, the two "Opened in …" sentences). No difference found.

### Orb — MATCHES (the drawing itself needs a picture)

Rust: `R:look/orb.rs` with `orb_shapes.rs`. Same per-shape choice (the six dense shapes take the 64 design painted down 4×; shaping, breathing and working keep the 20 design; listening on a plan step forced to 20), same 30-a-second beat, a still frame when not turning. Boxes: live 26, plan head 24, plan step 20. Whether the dots come out the same is a pixel question code cannot settle.

### PagePointChips — DIFFERS (6 rows)

Rust: `R:ui/page_points_ui.rs:205-278` (`chips`). Matches: "Pointed parts of the page", selector / source / style summary / picture note / "Add a note" / "Note on …" / "Remove …" / "Remove this part and its picture", the 72×48 picture slot, the order.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| PagePointChips | Chip box: bg-raised-2 fill, border-control, radius 7, padding 6/8, gap 4. Rust: no fill, a hairline border, radius 8, padding 6 all round, gap 8. List gap 4 (and 4 in from the sides and under) vs 6. | shell.css:24910-24911 | page_points_ui.rs:209, :234 | colour / size | sure |
| PagePointChips | Text sizes: selector and source are mono 11.5 (text-primary / text-secondary), styles mono 11.5 muted on ONE line with "…", picture note 11.5 in text-secondary. Rust: selector/source mono 12; styles 12 UI face and wrapping; the picture note 12 in AMBER. | shell.css:24915-24918 | page_points_ui.rs:213-221 | size / colour | sure |
| PagePointChips | The note field: bg-field, a 1px border-control edge, radius 7, padding 4/6, 13px. Rust: bg-raised, no edge, no radius, padding 4, 12px. | shell.css:24919 | page_points_ui.rs:224-233 | colour / size | sure |
| PagePointChips | The picture: always 72×48, cropped to fill (`object-fit: cover`), radius 7, bg-chrome behind. Rust fits the picture inside 72×48 (no crop), radius 4, bg-raised; before it loads Rust shows the word "Picture", Electron an empty slot. | shell.css:24912-24913 | page_points_ui.rs:236-256 | size / words | sure |
| PagePointChips | Remove: a 12px close icon in a padded (3) button, radius 7, muted, hover text-primary on bg-control. Rust: a "×" character in 12px text, muted, no hover. | PagePointChips.tsx:45-47; shell.css:24920-24921 | page_points_ui.rs:260-269 | size / state | sure |
| PagePointChips | Rust adds a hover word on the selector (the page address) — Electron has the same (`title={url}`); and Rust labels the picture "Picture of <selector>", which Electron does not say. | PagePointChips.tsx:30 | page_points_ui.rs:245 | extra (words, screen reader only) | sure |

### PdfPages — DIFFERS (4 rows)

Rust: `R:ui/pdf_pages_ui.rs:137-166` (`pages`). Matches: "N of M", the more-pages sentence, "<name>, page N", "Page N, being drawn".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| PdfPages | Pages are as wide as the viewer up to 820, centred, radius 4, a 1px border-strong ring plus the pending shadow. Rust draws every page at a fixed 300 wide, left-aligned, with a square hairline border and no shadow. | shell.css:24497-24523 | pdf_pages_ui.rs:149-152 | size / layout / colour | sure |
| PdfPages | Gaps: 18 between pages, 7 between a page and its number, 12 above and 16 below the list. Rust: 12 between pages, 4 to the number, no top/bottom padding. | shell.css:24497, :24505 | pdf_pages_ui.rs:144, :157 | size | sure |
| PdfPages | A page still being drawn is an 8.5:11 box in bg-control at the page width. Rust: 300×400 in bg-raised. | shell.css:24523 | pdf_pages_ui.rs:152 | size / colour | sure |
| PdfPages | The page number is mono 11.5 with tabular figures, centred; the more-sentence is 13px muted, centred, max 46ch. Rust: both 12px UI face, left-aligned, the sentence full width. | shell.css:24528, :24535 | pdf_pages_ui.rs:159, :163 | size / layout | sure |

### PdfTile — DIFFERS (5 rows)

Rust: `R:ui/pdf_pages_ui.rs:54-87` (`card`), placed by `R:ui/thread_view.rs:906-921`. Matches: "PDF" / "PDF · N pages", the name without the path, the first page once drawn.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| PdfTile | PRESSING IT: Electron opens every page in the viewer beside the conversation ("Open <name>" on hover). Rust's whole chip is a press that REMOVES the attachment; nothing opens the viewer from it and there is no hover word. | PdfTile.tsx:36; | thread_view.rs:916-920 | behaviour / words | sure |
| PdfTile | The card: 200-320 wide, padding 7/14/7/7, gap 11, border-card, radius 10, bg-raised; hover lifts to border-strong on hover-surface-strong; a 1.5px focus ring. Rust: the generic attachment chip (padding 4, radius 4, bg-raised, hairline) with gap 8 inside, no width bounds, no hover. | shell.css:24414-24437 | thread_view.rs:911-914; pdf_pages_ui.rs:76-79 | size / state | sure |
| PdfTile | The page: 38×49, radius 3, a WHITE page (text-primary fill) ringed in border-strong, the picture cropped to its top. Rust: 22×28, sidebar fill, hairline, picture fitted inside. | shell.css:24443-24459 | pdf_pages_ui.rs:62-72 | size / colour | sure |
| PdfTile | While waiting the page is bg-control and says "PDF" in mono 9.5, tracked, in RED text. Rust: "PDF" in the 12px UI face, muted. | shell.css:24455, :24467 | pdf_pages_ui.rs:74 | colour / size | sure |
| PdfTile | The name is 13px/500 text-primary with "…"; the meta is mono 11.5 muted. Rust: both 12px UI face, weight 400, no truncation. | shell.css:24481-24490 | pdf_pages_ui.rs:84-85 | size | sure |

### PeerThread — DIFFERS (9 rows)

Rust: `R:ui/peer_thread.rs:123-290` (`cards_for_mission`); HandedOut in `R:ui/handed_out.rs` (its call card is CallTodoList, in half 1). Matches: "N message(s) with / to / from <name>", short exchanges open by themselves (≤2), the snippet while closed, "This message is no longer in the workroom.", "Open <name>'s conversation ↗", a message opens the conversation it reached.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| PeerThread | Electron has no card: the exchange is a CENTRED pill-like toggle (padding 5/11, radius 8, no fill; once open it wears chip-bg), and the messages sit under it on their own. Rust boxes the whole exchange in a card (bg-raised, hairline, radius 8, padding 10) with a full-width toggle row. | shell.css:15492-15523 | peer_thread.rs:182-191, :232-240 | layout / colour | sure |
| PeerThread | The toggle shows the peer's FACE (20px bot) and their NAME in their hue colour (lime/blue/violet/clay) after the count words. Rust writes the name into the label in text-primary and draws no face. | PeerThread.tsx:166-168; botSizes.ts:39; shell.css:15550-15570 | peer_thread.rs:164-170, :200-204 | missing / colour | sure |
| PeerThread | The toggle words are 13px muted (hover text-secondary on hover-surface). Rust: the 10.5 mono label in text-primary. | shell.css:15498, :15514 | peer_thread.rs:200-204 | size / colour | sure |
| PeerThread | "sent <when>" (mono 11.5 muted) after the name when a single message is older than a few seconds. Rust never shows it on the toggle; instead it adds " · <when>" to each "<name> sent" line. | PeerThread.tsx:130-134, :169; shell.css:19256 | peer_thread.rs:246-250 | missing / extra | sure |
| PeerThread | Snippet: max 42ch, muted at 85%. Rust cuts at 72 characters in the mono label. | shell.css:15532 | peer_thread.rs:172, :205-213 | size | sure |
| PeerThread | "Open <name>'s conversation ↗" is a bare mono 10.5 muted link (hover text-secondary) under the toggle at the left, 6 in. Rust draws it as a full neutral button at the right of the header row. | shell.css:19240-19252 | peer_thread.rs:222-230 | layout / colour / size | sure |
| PeerThread | Each message has its author's face (26px bot) beside it, gap 10. Rust has no faces. | PeerThread.tsx:186; botSizes.ts:37; shell.css:15575 | peer_thread.rs:243-283 | missing | sure |
| PeerThread | The message is a bubble: padding 12/16, radius 10, bg-bubble-peer, in the prose face; a missing one is muted italic; a link-bubble lifts on hover and says "Open the conversation this message reached". Rust: plain 13px text with no bubble, no italic for missing, a hover fill, no hover sentence. | shell.css:15619-15629, :17958-17968; PeerThread.tsx:223 | peer_thread.rs:257-282 | layout / colour / words / state | sure |
| PeerThread | "<name> sent" is 11.5 UI in the author's hue, 4 above the bubble. Rust: mono label, muted. | shell.css:15586, :15550-15570 | peer_thread.rs:251-255 | colour / size | sure |

### PetPicks — DIFFERS (7 rows)

Rust: `R:ui/pet_picks.rs:325-485` (`row_of_pets`, `tile`, `removal_controls`). Matches: the 21 picks, every sentence (removal report, "Tick the pets to remove", "Removing…", "Remove N", the tile hover words, the credit sentence), removed picks hidden unless shown.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| PetPicks | The credit is ONE sentence with two inline links ("openpets.dev", "Report a pet") in text-secondary, no underline. Rust breaks the sentence with two 32-high bordered ghost buttons in 14px text. | PetPicks.tsx:308-317; shell.css:10994, :11000 | pet_picks.rs:447-455; controls.rs:461-471 | layout / size | sure |
| PetPicks | "Remove some…", "Cancel", "Remove N" are 13px text links in text-secondary (hover text-primary + underline); "Remove N" is RED when it can be pressed; disabled at 60%. Rust draws each as a 32-high bordered ghost button in 14px, none red, disabled at 45%. | shell.css:11012-11033 | pet_picks.rs:355-375 | layout / colour / size | sure |
| PetPicks | A ticked tile has a RED border and a 16px red disc with "×" at its top-right corner. Rust: an AMBER border and no disc. | shell.css:11038-11050 | pet_picks.rs:390-395 | colour / missing | sure |
| PetPicks | The picture is 32×34 (contained) with a faint light drop-shadow edge. Rust: 36×36, no edge. | shell.css:11092-11099 | pet_picks.rs:329-333 | size | sure |
| PetPicks | A removed pick, when shown, is at 45% with a DASHED border (85% on hover). Rust: 55%, solid border, no hover change. | shell.css:11060-11065 | pet_picks.rs:414-416 | state | sure |
| PetPicks | A pick downloading steps its picture through a 1.2s fetching animation (still at 55% under reduced motion), with a progress cursor; other tiles are held at 55%. Rust dims the busy tile to 60% and does not dim the others. | shell.css:11082-11128 | pet_picks.rs:351, :417-419 | state | sure |
| PetPicks | Caption and notices are 13px; Rust 12 (`type_::LABEL`). The "Pets" heading is drawn by the caller in Electron (the Look picker); Rust's own "Pets" head is 12px text-secondary. | shell.css:10994 | pet_picks.rs:447, :461-468 | size | fairly sure |

### PetPuppet — MATCHES (spot check; motion needs a picture)

Rust: `R:look/puppets.rs`, numbers in `core/src/pet_puppets.rs` (TURN_SHIFT 3, NOD_SHIFT, PUPPET_SQUASH, the per-pet motion table incl. tmuxai 0.4 and nori's jiggle, transform, body box). Electron draws one `.lc-bot` canvas; no words, no CSS beyond it. Whether the motion looks the same is a picture question.

### PetSprite — MATCHES (spot check; motion needs a picture)

Rust: `R:ui/pet_faces.rs`, `R:look/bot_stage.rs`, `R:look/bots.rs`, `core/src/buddy_moves.rs`. Electron's PetSprite is one `.lc-bot` canvas driven by its sheet and rig; no words, no other CSS. Not compared frame by frame.

### PixelFace — MATCHES (not drawn in Electron either)

Only its presence-dot tones are still used by Electron (TeammateBot imports them; nothing renders the PixelFace chip). Rust ports the tones (`R:look/bots.rs:114`, :1413-1414: working monochrome, approval amber, blocked red, idle none) and draws no chip, the same.

### TeammateBot — MATCHES (spot check; needs a picture)

Rust: `R:look/bots.rs`, `R:look/faces.rs`, `R:look/bot_stage.rs`. Electron draws the `.lc-bot` canvas with `.lc-bot__ring` / `.lc-bot__mark` / the presence dot; Rust draws the rig, ring and marks as shapes (`puppet_marks_shape`). Sizes come from botSizes per caller, compared under each caller (e.g. Sidebar's faces strip 32 vs 26, PeerThread's missing faces). Not compared frame by frame.

### PoweredLockup — MATCHES (spot check; the lighting needs a picture)

Rust: `R:look/lockup.rs` (power 2.6s / relight 2.2s, the tube keyframes, CSS ease-out, the 7-10 s wait), `R:ui/home_panel.rs:1101-1140` (the name 700 weight tracked 0.14em, the scan and sweep in boot-glow-soft), with tests `home_lockup_tests.rs`, `home_lockup_power_tests.rs`. Sizes on the cover are scaled by the cover (compared under HomeCover, half 1). No difference found from the code.

### PublishedCards — DIFFERS (5 rows)

Rust: `R:ui/published_cards.rs:58-100` (`cards`). Matches: "What this reply links to", the file icon at 16, "<kind> · <host>", "Open", the address as the hover, a refusal said under the pressed card.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| PublishedCards | The card has a bg-raised fill, a HAIRLINE edge, radius 7, padding 10/12, gap 8; hover lifts the edge to border-strong. Rust: no fill, border-card edge, radius 8, padding 10, gap 10, no hover. The list has no max width (Electron 560) and no 6 above it. | shell.css:8311, :8325-8340 | published_cards.rs:64-73 | colour / size / state | sure |
| PublishedCards | Title is 13.5/600 text-primary; Rust 14/400 (`ty.control`). | shell.css:8362 | published_cards.rs:80 | size | sure |
| PublishedCards | "<kind> · <host>" is 13 MUTED with "…"; Rust 13 text-secondary, no truncation. | shell.css:8371 | published_cards.rs:81 | colour | sure |
| PublishedCards | "Open" is text-secondary; Rust text-primary. The file icon is text-secondary; Rust muted. | shell.css:8349, :8379 | published_cards.rs:76, :83 | colour | sure |
| PublishedCards | The refusal is amber-text at 0.86em, inline, gap 2 under the card; and when the bridge itself throws Electron says "That link could not be opened. Nothing in the conversation changed.", which Rust does not have (Rust's own two refusals come from `published_links`). | shell.css:16403; PublishedCards.tsx:40 | published_cards.rs:89-93 | size / words | fairly sure |

### PullRequestChip — DIFFERS (5 rows)

Rust: `R:ui/pull_request_chip.rs:483-560` (`chip_view`, `watch_toggle`, `control`). Matches: the GitHub mark at 13, "#N", a 6px tone dot (blue merged, muted closed/draft, red/amber/green by checks), the state word, the hover and label sentences, Watch only for open or draft, watched list kept.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| PullRequestChip | Chip and Watch are ordinary `.lc-button`s: 30 high, padding 0 12, 13px, gap 6 (chip). Rust: 26 high, padding 8, 12px, gap 5. | shell.css:686, :7849 | pull_request_chip.rs:490-492, :528-529 | size | sure |
| PullRequestChip | "#N" is mono with tabular figures; Rust uses the UI face. | shell.css:7855 | pull_request_chip.rs:505-507 | size | sure |
| PullRequestChip | The state word is text-secondary; Rust text-primary. | shell.css:7868 | pull_request_chip.rs:511-513 | colour | sure |
| PullRequestChip | "Watching" is GREEN text on a green border over the usual control fill. Rust: lime text on a lime border over a lime tint. | shell.css:8229 | pull_request_chip.rs:521-523 | colour | sure |
| PullRequestChip | Watch / Watching carry a hover sentence ("Watch it: Locust looks every few minutes and says when a check fails, a review lands or it conflicts." / "Watching: … Press to stop."). Rust's toggle has no hover words, and no pressed state for a screen reader (`aria-pressed`). | PullRequestChip.tsx:76-78 | pull_request_chip.rs:534-540 | words / state | sure |

### PullRequestNewsBanner — DIFFERS (4 rows)

Rust: `R:ui/pull_request_chip.rs:598-663` (`news_banner_view`). Matches: "Pull request #N: <said>.", "Ask <name> to fix it" / "Ask to fix it" (only when it needs work), "Open on GitHub", "Dismiss", the ask's words.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| PullRequestNewsBanner | A plain one (no work needed) is a `.lc-notice.is-plain`: transparent fill, border-card, MUTED words. Rust fills it bg-raised and writes in text-primary. A work one is amber tint + amber border with AMBER-TEXT words; Rust keeps the words text-primary. | shell.css:8214, :8662 | pull_request_chip.rs:609-613, :655-658 | colour | sure |
| PullRequestNewsBanner | Shape: padding 8/12, radius 8, gap 8, 13px words, 8 under it, max the thread's width and centred, actions gap 4 and wrapping. Rust: radius 10, gap 10, 12px words, full width, actions gap 6. | shell.css:8208, :8223, :8640 | pull_request_chip.rs:645-658, :615 | size / layout | sure |
| PullRequestNewsBanner | Dismiss is a `.lc-ghostbutton` (32 high, padding 15, border-strong, 14px). Rust's Dismiss: see `R:` :636-643 — drawn with Rust's own control (not the ghost button). | shell.css:11272 | pull_request_chip.rs:636-643 | size | needs a picture |
| PullRequestNewsBanner | Electron says it as a live status (`role="status"`, polite); Rust's banner has no status role. | PullRequestNewsBanner.tsx:24 | pull_request_chip.rs:645-650 | behaviour (screen reader) | sure |

### ReferenceChips — DIFFERS (8 rows)

Rust: `R:ui/reference_chips.rs:95-262` (`folder_menu`, `view`). Matches: "Add a reference", "Close reference picker", the lede, "Five references are attached…", "Folder on this computer", "GitHub repository", the field and its placeholder, "Add repository", the shallow-copy sentence, "Adding reference…", "Remove reference <name>", the folder and close icons at 12, the access note per chip.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ReferenceChips | The entry in the folder menu says "Add a reference..." with "Read another folder or GitHub repository" under it. Rust: "Add a reference…" with "Read another folder" (drops "or GitHub repository"). | Composer.tsx:2653 | reference_chips.rs:105-106 | words | sure |
| ReferenceChips | "Folder on this computer", "GitHub repository" and "Add repository" are composer chip buttons: 36 high, fully round (radius 50), chip-bg with the chip ring, padding 0 14 0 11, gap 6; the folder one has a 13px folder icon. Rust: ordinary 30-high neutral buttons, radius 7, no icon. | ReferenceChips.tsx:94-97; shell.css:21845-21873 | reference_chips.rs:157-168 | size / colour / missing | sure |
| ReferenceChips | The picker: padding 6, 4 above and below, 13.5px text-primary; its paragraphs MUTED with 4 above and below. Rust: padding 10, gap 8, head in 14px, the lede in text-SECONDARY 13. | shell.css:25013-25015 | reference_chips.rs:130-150 | size / colour | sure |
| ReferenceChips | A chip: padding 4 all round, gap 4, its name and note both 10.5px (name mono, note UI face). Rust: padding 4/8/2, gap 6, both in mono 11.5. Chips gap 4 vs 6. | shell.css:25006-25011 | reference_chips.rs:226-249 | size | sure |
| ReferenceChips | A reference the mode leaves out is drawn with a DASHED border. Rust fades it to 60% instead (its comment says so). | shell.css:25008 | reference_chips.rs:257-260 | state | sure |
| ReferenceChips | When the list cannot be read Electron says "References could not be read. Nothing was sent." and offers a "Retry references" button. Rust has neither the sentence nor the Retry. The other failure sentences ("…could not be saved", "…are not available yet. Nothing was added.", "…could not be added/removed. Nothing was sent.") are not in Rust either. | ReferenceChips.tsx:52, :61, :71, :74, :85, :102 | reference_chips.rs (no Retry) | missing / words | fairly sure |
| ReferenceChips | "Adding reference…" and an error are 10.5px UI face, muted, error as an alert. Rust: mono 11.5, the error with no alert role. | shell.css:25011; ReferenceChips.tsx:100-101 | reference_chips.rs:218-223 | size / behaviour | sure |
| ReferenceChips | The GitHub field: transparent, border-control, radius 7, padding 4. Rust: bg-raised, no border, radius 8, padding 8. | shell.css:25021 | reference_chips.rs:183-189 | colour / size | sure |

### RemoteConnectCard — DIFFERS (4 rows)

Rust: `R:ui/remote_mcp_card.rs:321-350` (`card`). Matches: "<app> wants to use your Locust team", the relay sentence with the host and the six digits, the note, Allow / Deny, shown over every screen, the first one waiting.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RemoteConnectCard | The card is inset 6 from the edges with radius 10, padding 8, gaps 6/8, and wraps its buttons under the words when narrow. Rust: full width, square corners, padding 12, gap 12, never wraps. | shell.css:25276-25277 | remote_mcp_card.rs:329-337 | layout / size | sure |
| RemoteConnectCard | Title 15px/600 in text-name, balanced wrap. Rust: 14px/400 text-primary. | shell.css:25278 | remote_mcp_card.rs:343 | size / colour | sure |
| RemoteConnectCard | The six digits are bold, mono, tracked 0.08em, text-primary, never broken. Rust writes them as plain words in the sentence. The sentence is inherited text colour (Electron's rule names a size token as a colour, so it falls back to the page's), Rust text-secondary. | RemoteConnectCard.tsx:31; shell.css:25279-25281 | remote_mcp_card.rs:325-326, :344 | size / colour | sure |
| RemoteConnectCard | Allow is a boxed control (14px, padding 4/6, radius 7, border-control on bg-control); Deny a bare control with only a hover fill; gap 4. Rust uses its card button pair (`button(.., true/false, ..)`); sizes not matched to `.lc-control`. | shell.css:9095-9128, :25282 | remote_mcp_card.rs:347-348 | size | needs a picture |

### ReplyDiagram — DIFFERS (6 rows)

Rust: `R:ui/reply_actions.rs:1177-1262` (`diagram_frame`, and `code_frame` for the not-drawn caption), words in `R:diagram.rs`. Matches: "Diagram" / "Code" tabs, "Show the diagram or its text", "A diagram in this reply", the kind words, "Drawing the diagram…", "Not drawn as a diagram (…). Its text is above, as written."

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ReplyDiagram | The diagram sits in a card (bg-raised, border-card, radius 10, 10 above and below) whose bar has a card rule under it (padding 6/8/6/6). Rust has no card and no rule: the bar and the drawing stack with gap 8. | shell.css:23131-23139 | reply_actions.rs:1251-1258 | layout / colour | sure |
| ReplyDiagram | The two tabs are a segmented pair on a bg-field track (padding 2, radius 8, gap 2); a tab is padding 3/10, radius 6, 13px text-secondary, the chosen one bg-control with text-primary; hover text-primary. Rust: two separate tabs, padding 6, radius 4, 12px, filled bg-selected / bg-raised, gap 4, no hover. | shell.css:23147-23184 | reply_actions.rs:1189-1226 | size / colour / state | sure |
| ReplyDiagram | The kind ("Flowchart" …) is pushed to the RIGHT end of the bar, 13px muted. Rust puts it right after the tabs, 12px. | shell.css:23218 | reply_actions.rs:1227-1236 | layout / size | sure |
| ReplyDiagram | The Code tab shows the source as a COLOURED code block (mono, the language tag, scrolls past 480). Rust shows it as plain uncoloured 12px UI-face text with "mermaid" over it. | ReplyDiagram.tsx:35-40; shell.css:23198 | reply_actions.rs:1245-1255 | colour / size | sure |
| ReplyDiagram | While drawing, Electron shows "Drawing the diagram…" centred in a 120-high stage in place of the picture. Rust only says it in the bar, and only for a fence still open. | ReplyDiagram.tsx:68-69; shell.css:23206, :23238 | reply_actions.rs:1237-1243 | state / layout | sure |
| ReplyDiagram | The picture sits in a stage padded 20/18, centred, at its own size, scrolling sideways when wide. Rust draws rune-kit's diagram card; size and centring need a picture. | shell.css:23225-23230 | reply_actions.rs:1257 (`card`) | size | needs a picture |

### ReplyPage — DIFFERS (4 rows)

Rust: `R:ui/reply_page_ui.rs:1-60` (`control`, `open_page`). The Rust header says why: "this window has no frame inside a reply, so the page opens beside the thread and its code stays where it is."

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ReplyPage | Electron runs the page INSIDE the reply: a card (bg-raised, border-card, radius 10) with a Page / Code segmented pair, the page live in a 16:10 frame (max 70% of the window, white behind). Rust has no card and no in-reply page: a green "Open the page" word over the code block opens it in the browser panel beside the thread. | ReplyPage.tsx:46-80; shell.css:23131-23189 | reply_page_ui.rs:1-4, :10-20 | layout / behaviour | sure |
| ReplyPage | Missing words: "Page" / "Code" tabs, "Show the page or its code", "Live · try it", "Reload" with "Start the page again", "Opening the page…", "The page in this reply, running", "This page cannot run here. Its code is in the Code tab.", "This page runs in Locust on your computer…". | ReplyPage.tsx:27-76 | — | missing / words | sure |
| ReplyPage | Rust's own refusal says "This page could not be opened. Its code is in the reply." where Electron says "…Its code is in the Code tab.", and Rust says it in the window's status line rather than in the card. | ReplyPage.tsx:40, :70 | reply_page_ui.rs:7, :22-26 | words / layout | sure |
| ReplyPage | Rust adds "Open the page" (12px green), which Electron does not have. | — | reply_page_ui.rs:6, :16-18 | extra | sure |

### ResumeCard — DIFFERS (7 rows)

Rust: `R:ui/recovery_card.rs:52-123` (`card`). Matches: "Cannot be resumed from here", "Interrupted — the last checkpoint was kept", "checkpoint N", the note, "Resume from checkpoint" / "Resume anyway", the caution sentence, "Not resumed: <why>".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ResumeCard | The resume card is an OUTLINED box (border-card, radius 10, no fill, padding 12, gap 8). Rust: a FILLED box (bg-raised, no border, radius 9). | shell.css:1610 | recovery_card.rs:63-68 | colour / size | sure |
| ResumeCard | The refused card is a "standing" note: no box, a 2px border-card rule down its left, 8 in; head in text-secondary at 14, body 13 text-secondary. Rust draws it in the same filled box as the resume card, head text-primary. | shell.css:1891-1907, :18229-18241 | recovery_card.rs:69-73 | layout / colour | sure |
| ResumeCard | Head: the title has a 13px diff icon, weight 600; on the same line at the right, "<started> · checkpoint N" in mono 11.5 muted (or "time not recorded"). Rust: no icon, title weight 400, "checkpoint N" on its own line in 12px UI face with no start time. | ResumeCard.tsx:51-57; shell.css:1619-1627, :9461 | recovery_card.rs:79-85 | missing / layout / size / words | sure |
| ResumeCard | The unverified names are a bulleted list (16 in), mono, 13px MUTED. Rust: plain lines in AMBER, UI face, no bullets. | shell.css:1643; ResumeCard.tsx:64-70 | recovery_card.rs:87-89 | colour / layout | sure |
| ResumeCard | The button carries a 13px diff icon before its words. Rust's button has no icon. | ResumeCard.tsx:74 | recovery_card.rs:96-99 | missing | sure |
| ResumeCard | "Not resumed: …" is RED text, 13px. Rust: text-primary. The note and caution are 13 (Rust: note 13 body default, caution 12). | shell.css:1635, :1657, :1665 | recovery_card.rs:104-110, :121 | colour / size | sure |
| ResumeCard | Rust adds a second "Cannot be resumed from here" under a resume offer when this engine cannot do it (not the native engine, no runtime). Electron always offers the button for a resume offer (disabled only while busy). | ResumeCard.tsx:72-75 | recovery_card.rs:113-115 | extra / state | sure |

### ReviewChanges — DIFFERS (9 rows)

Rust: `R:ui/review_changes.rs:306-630` (`panel`, `land_card`, `file_diff`). Matches: every sentence (summary, nothing-new, uncommitted, every land-block sentence, landed, resolve prompt, the commit note, "Land on <branch>", "Land it" / "Landing…", "Cancel", "N files as one commit", too-large, no-text-difference), "Review <name>'s changes", "Read it again" / "Read the branch again", "Close", the diff icon at 14, the whole-change and turn tabs with index, file count, merge words and age.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ReviewChanges | It is the side viewer (`.lc-viewer`), its head a strip padded 8/12 over a hairline, the body padded 12 with gap 8. Rust: a 440-wide panel on bg-raised with a hairline edge, padded 14 all round, head and body in one column with gap 10 and no rule under the head. | shell.css:20944, :21152 | review_changes.rs:616-625, :474 | layout / colour / size | fairly sure |
| ReviewChanges | Head: "Review <name>'s changes" is the viewer's name style (not 12); the branch line mono muted. Rust: name 12px text-primary, branch line mono 12 muted. "Reading the branch…" while it loads is not in Rust's head. | ReviewChanges.tsx:116-118 | review_changes.rs:479-483 | size / missing | fairly sure |
| ReviewChanges | Notes are 13 MUTED by default (the summary too). A warning note (problem, uncommitted, a block) is a BOX: amber tint + amber border, radius 8, padding 6/8, amber text. A done note is text-secondary. Rust: all notes plain 13 text; summary text-secondary; warnings amber words with no box; done note GREEN. | shell.css:20954-20969 | review_changes.rs:306-309, :498-520, :528-538 | colour / layout | sure |
| ReviewChanges | The land card: bg-raised, border-card, radius 8, padding 8, gap 6. Rust: no fill, hairline, radius 8, padding 12, gap 8. | shell.css:20978 | review_changes.rs:327 | colour / size | sure |
| ReviewChanges | "Land on…", "Land it", "Ask … to resolve" are the dialog's primary button (32 high, 14px semibold, ivory fill); "Cancel" an `.lc-button` (30 high, 13px). Rust: text chips 12px, padding 12/6, radius 6 (primary filled text-primary, Cancel hairline). | ReviewChanges.tsx:361, :384-389, :393; controls.rs:84 | review_changes.rs:311-317 | size | sure |
| ReviewChanges | The commit message box: bg-chrome, border-card, radius 8, padding 8/10, MONO, rows 4-10, resizable. Rust: bg-window, no border, 13px UI face, min 88 high. | shell.css:21000 | review_changes.rs:374-381 | colour / size | sure |
| ReviewChanges | A turn tab: padding 6/10, radius 6, NO fill at rest (hover hover-surface), 13px text-secondary, the chosen one hover-surface-strong with text-primary; index and meta mono 11.5 muted. Rust: padding 8/5, every tab FILLED bg-raised, chosen bg-selected; words 12px text-primary always. | shell.css:21020-21052 | review_changes.rs:549-585 | colour / size / state | sure |
| ReviewChanges | A turn tab's hover shows "<sha12>: <files>". Rust has no hover words on a tab, and no "What to show" tablist label. | ReviewChanges.tsx:161, :179 | review_changes.rs:563-597 | words | sure |
| ReviewChanges | File head: mono 11.5 text-secondary, the status muted, with the +/- line counts. Rust: mono 12/500 text-primary, status 12 UI face muted, plus a "Copy" word Electron's review head does not have (the line counts: not found in this head). | shell.css:21065-21082; ReviewChanges.tsx:204-208 | review_changes.rs:434-450 | size / colour / extra / missing | fairly sure |

### RoomScreen — DIFFERS (11 rows; partly checked)

Rust: `R:ui/room_screen.rs` (3083 lines): header :1260-1325, room menu :1333-1372, feed :1386-1420, `view_post` :1706-1900, `view_answer_card` :2321-2420, `view_task_board` :1448, `view_composer` :2448. Checked: header, room menu, empty room, a post and its head, an answer card's actions. Not checked line by line: the room-making form and templates, the exchange view (`.lc-roomsaid`), the task board's menus, the @ mention list. Matches: the headline words (`post_headline`), "To <names>", the waiting / absent / refused lines, "Reply" / "Build on" / "Merge" / "Open" and when each shows, the Build on and Merge drafts, "Post to <room>…" / "Ask <names> in <room>…", side-by-side columns from 320.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RoomScreen | The room's name is a button: press it to rename in place (an input; Enter or leaving keeps it, Esc drops it), hover underlines it, "Rename this room". Rust: the name is plain 16/600 text; renaming goes through a separate "Rename room" button. | RoomScreen.tsx:880-908; shell.css:3305-3324 | room_screen.rs:1287, :1347-1354 | behaviour / layout | sure |
| RoomScreen | Side by side is an ICON button (13px diff icon, `.lc-button`, lime when on, pressed state) with the hover "Answers side by side, to compare them" / "Answers one under another". Rust: the WORDS "Side by side" in a 12px chip (padding 10/6, radius 6, hairline, bg-selected when on), no hover words. | RoomScreen.tsx:919-929 | room_screen.rs:1295-1315 | layout / words / colour | sure |
| RoomScreen | "More actions" (⋯ icon) opens the window's menu titled "This room": All rooms, Rename this room, Remove this room (asks "Remove for good?", red). Rust: a "Room" word button opens an inline strip under the header with "Rename room" and "Remove room", then "Remove room permanently" / "Keep room". "All rooms" is not in it. | RoomScreen.tsx:930-962 | room_screen.rs:1316-1372 | layout / words / missing | sure |
| RoomScreen | Members under the name are mono 11.5 muted; Rust uses the 10.5 mono label. | shell.css:3297 | room_screen.rs:1288-1292 | size | sure |
| RoomScreen | An empty room says "Nothing posted yet. …" as a plain settings note (13 text-secondary). Rust puts it in a boxed card (bg-raised, hairline, radius 8, padding 16) in muted. | RoomScreen.tsx:975-977 | room_screen.rs:1390-1404 | layout / colour | sure |
| RoomScreen | Your post is a right-aligned BUBBLE (max 70% wide, bg-bubble-user, radius 10, padding 6/8) with "To … · <clock>" in mono 11.5 muted under it at the right. Rust: the post is a full-width card (bg-raised, hairline, radius 10, padding 14) holding the text in 13px with the meta line under it. | shell.css:4270-4289; RoomScreen.tsx:1003-1015 | room_screen.rs:1843-1860 | layout / colour | sure |
| RoomScreen | Post head is a sticky strip (min 38 high, radius 10) with the headline (mono 11.5 text-secondary) at the left and the faces at the right; each face is a BUTTON that jumps to that answer, with a 7px pip at its corner (green answered, amber running, red failed, an empty ring waiting, none not asked) and the hover "<name> · <state>". Rust: 20px faces in a row, not pressable, no pips, no hover words, the not-asked/absent ones at 45% (Electron dims only the waiting ones). | RoomScreen.tsx:1020-1073; shell.css:4518-4606 | room_screen.rs:1814-1840 | missing / behaviour / state | sure |
| RoomScreen | An answer is a column with only a hairline down its LEFT (padding-left 6), no box. Rust: a card (bg-window, padding 12, radius 8). | shell.css:4465 | room_screen.rs:2392-2400 | layout / colour | sure |
| RoomScreen | Reply / Build on / Merge are `.lc-ghostbutton`s (32 high, padding 15, border-strong, 14px) at the right, gap 4, with hover sentences ("Put your next post to <name> only", "Your next post, to everyone, building on <name>'s answer", "…to <name> only: merge the answers into one"). Rust: neutral 30-high buttons, gap 6, no hover sentences. | RoomScreen.tsx:1272-1284; shell.css:4676-4691, :11272 | room_screen.rs:2347-2390 | size / words | sure |
| RoomScreen | The thread's posts are 16 apart and it scrolls as a screen (`lc-screen__scroll`). Rust: feed gap 16, padding 20 — equal gap; the page padding needs a picture. | shell.css:4252 | room_screen.rs:1386 | size | needs a picture |
| RoomScreen | Posting shows "Posting…" in the composer's note; the send's hover says "Post to <room> — Shift+Enter for a new line" (or "Ask <names> — …"); the asked-only chip strip is labelled "Asking <names> only" with "Stop asking <name>" on each. None of these words are in Rust. | RoomScreen.tsx:1608-1675 | room_screen.rs:2448-2600 | words / missing | fairly sure |

### RoutePicker — DIFFERS (10 rows)

Rust: `R:ui/thread_view.rs:1181-1635` (`model_picker`, `picker_card_with`), level slider in `R:ui/effort_slider.rs`. Matches: 420 wide on bg-raised-2 with a strong edge, radius 11 and the menu shadow; list max 330 with padding 6; a row's 10 gap, radius 7, bg-selected hover, lime tint + lime border when active; group order (`order_route_rows`), Claude's "Older versions" fold with its count, "N more models · type to search them", the search.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RoutePicker | Rust adds a first row "Teammate's own — its saved model and level" (choosing it drops the turn's pick). Electron has no such row. | RoutePicker.tsx (no such row) | thread_view.rs:1222-1227 | extra | sure |
| RoutePicker | Group headings are 11.5px weight 600 muted, padding 12/8/4. Rust: 13px weight 400 muted, padding 12/9/4. | shell.css:14168 | thread_view.rs:1393-1397 | size | sure |
| RoutePicker | A row's tag (READY muted, SIGN IN red, PREVIEW / EXPERIMENTAL amber, ACTIVE lime) is mono 10.5 at the row's end. Rust shows only ACTIVE (mono 11.5) as a tag; SIGN IN / AT LIMIT go into the detail text in muted, READY is never shown, PREVIEW / EXPERIMENTAL not at all. | RoutePicker.tsx:595-609; shell.css:14306 | thread_view.rs:1214-1216, :1402-1410 | colour / size / missing | fairly sure |
| RoutePicker | Label and detail share ONE baseline line (label at most 60% wide with "…", detail filling the rest with "…"). Rust puts the detail in a growing column after the label without truncation. Row padding 8/9 vs Rust 7/9. | shell.css:14235, :14278-14296 | thread_view.rs:1200-1210 | layout / size | sure |
| RoutePicker | "Recent" heading carries the hint "· shortcuts to rows below" (11.5 muted) and no runtime mark; its rows are 30 high, transparent, with NO detail or tag, only a "↓ <mark> <where it is below>" pointer. Rust: "Recent" in 13px with no hint; its rows are full rows with a detail (resolved name or AT LIMIT) and the same ACTIVE tag. | RoutePicker.tsx:662-668, :587-594; shell.css:16844-16889 | thread_view.rs:1258-1278 | missing / layout / words | sure |
| RoutePicker | "N more models …" is 10px with wide tracking; Rust mono 11.5. The fold is indented 30 (padding 6/9/6/30) with a hover (bg-selected, text-primary) and 13px; Rust is not indented, has no hover. | shell.css:14175, :14189-14206 | thread_view.rs:1464-1480, :1503-1510 | size / state | sure |
| RoutePicker | While the list is empty Electron says "Still reading the model list…" (or "Nothing matches that." when a search finds none). Rust says "Reading the models…". | RoutePicker.tsx:348-350 | thread_view.rs:1196 | words | sure |
| RoutePicker | The dialog is labelled "Choose runtime and model"; the search head starts with a mono "/" and its border lightens while focused. Not found in Rust's head. | RoutePicker.tsx:617-627; shell.css:14096-14104 | thread_view.rs:1557-1600 | missing / state | fairly sure |
| RoutePicker | Picking for a comparison: Electron's foot says "Pick two or three models. Each answers the same ask without changing files." (or "…Each works in its own copy of your folder."), "N picked. Your ask runs twice / three times, once on each.", and for a third slot "Compare two instead of three." with "Remove this model"; rows get a 14px tick box. None of these words are in Rust. | RoutePicker.tsx:722-740; shell.css:14362-14374 | — | missing / words | fairly sure |
| RoutePicker | A user-made ACP agent's group is named "<name> · your own agent" (fallback "Your agent"); the account-default route is "Account Default". Neither word is in Rust. | RoutePicker.tsx:224, :265 | — | missing / words | fairly sure |

### RoutineInputs — DIFFERS (7 rows)

Rust: `R:ui/routines_panel.rs:1810-1915` (`inputs_editor`) and :1915-2010 (the run dialog). Matches: "Inputs", "Input N key" / "Input N label" labels, "Required", "Add input" (up to the limit), "Run <name>", "Value for <label>", the run dialog's folder / choice / text fields.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RoutineInputs | The editor opens with a note: "Write {{key}} in a step where an answer belongs. Automatic runs use defaults; required answers without defaults must be entered by hand." Rust has no note. | RoutineInputs.tsx:15 | routines_panel.rs:1811-1812 | missing / words | sure |
| RoutineInputs | Each input is a fieldset titled "Input N" with LABELLED fields stacked (Key, Label, Kind, Required, Default). Rust: one row of two unlabelled fields + "Kind: …" + "☐ Required" + "Remove" buttons, the default under it; no "Input N" title, no visible field names. | RoutineInputs.tsx:16-33 | routines_panel.rs:1819-1882 | layout / words | sure |
| RoutineInputs | Kind is a dropdown with the words Text / Long text / Choice / Folder. Rust: a button "Kind: text" that cycles through the raw ids (text → long-text → choice → folder). | RoutineInputs.tsx:22-25 | routines_panel.rs:1813-1818, :1847-1853 | words / behaviour | sure |
| RoutineInputs | Choices are typed "Choices, one per line" in a 4-row box; the default for a choice is a dropdown ("No default" + the choices); a long-text default is a 3-row box; a folder has no default and says "Chosen with the folder picker when you run; no default." Rust: "Choices (comma-separated)" in a one-line field; the default always a one-line "Default (optional)" field, a folder too; no folder sentence. | RoutineInputs.tsx:27-32 | routines_panel.rs:1874-1893 | words / behaviour / missing | sure |
| RoutineInputs | "Remove input N" / "Add input" are 32-high ghost buttons. Rust: "Remove" and "Add input" in its own `button` style. | RoutineInputs.tsx:33-39 | routines_panel.rs:1866-1870, :1896 | words / size | fairly sure |
| RoutineInputs | Run dialog: a label says "<label> (required)"; a folder shows "No folder chosen" and "Choose <label>"; a choice says "Choose an answer"; Cancel (ghost) and "Run routine" / "Starting…" (primary) at the foot; the unsettled reason in a note. The folder-picker failure says "The folder picker could not be opened. Choose the folder again before running." and a start failure "The routine start could not be confirmed. Check its conversation before starting it again." The last three sentences are not in Rust. | RoutineInputs.tsx:52-72 | routines_panel.rs:1915-2010 | words / missing | fairly sure |
| RoutineInputs | Fields are `.lc-input`s (the shared field look); Rust's are 12px on a field fill with padding 6 and no border. | RoutineInputs.tsx (lc-input) | routines_panel.rs:1830-1846 | size / colour | needs a picture |

### RoutineFileDialog — DIFFERS (6 rows)

Rust: `R:ui/routines_panel.rs:2200-2375` (the import preview and the export-paths dialog). Matches: "Add a starter routine" / "Import routine", "Import <name>" / the starter's name, Steps with "Source role: …" and "Waits for your OK before it starts", Inputs lines ("· required", "· default:", "· choices:") or "None", "Connectors it needs" (left out for a starter with none) with present / missing or "None named", "Made for <runtime>. It will use your selected teammate's route.", both "Every step goes to this teammate…" notes, "Add routine" / "Import routine", "Paths in this routine" and its sentence, "Make paths inputs", "Keep paths".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RoutineFileDialog | The head has a × close; Cancel (ghost) sits in the FOOT before the primary. Rust puts a "Cancel" button in the HEAD and the foot has only the confirm. | RoutineFileDialog.tsx:20, :26 | routines_panel.rs:2214-2224, :2286-2296 | layout | sure |
| RoutineFileDialog | "Give it to" is a dropdown starting at "Choose a teammate". Rust: a wrapping row of one button per teammate (chosen one bg-selected). | RoutineFileDialog.tsx:25 | routines_panel.rs:2263-2276 | layout / words | sure |
| RoutineFileDialog | Steps are a numbered list (`<ol>`) in the step style; Rust writes "N. <step>" lines in 12px. Field labels (`.lc-fieldlabel`) vs Rust's 12px muted heads. | RoutineFileDialog.tsx:22 | routines_panel.rs:2226-2229, :2203 | layout / size | fairly sure |
| RoutineFileDialog | While it works the button says "Importing…" / "Adding…"; a failure with no message says "Import could not be confirmed. Check Routines before importing again." Neither in Rust. A missing connector is plain in Electron; Rust paints it amber. | RoutineFileDialog.tsx:26-30 | routines_panel.rs:2255, :2286 | words / colour | fairly sure |
| RoutineFileDialog | Export: each flagged path is "Step N: <path>" in the step style; Cancel, Keep paths (ghost), Make paths inputs (primary) in that order. Rust: Make paths inputs first, then Keep paths, both the same button; Cancel in the head. | RoutineFileDialog.tsx:44-46 | routines_panel.rs:2342-2375 | layout / colour | sure |
| RoutineFileDialog | Export failure with no message: "The routine could not be exported. Check the destination folder and try again." Not in Rust. | RoutineFileDialog.tsx:41 | — | missing / words | fairly sure |

### RoutineChanges — DIFFERS (5 rows)

Rust: `R:ui/routines_panel.rs:1467-1503` (`changes_card`) on the Routines screen; the Board's version is `board_wait_card` (:1505-). Matches: every sentence ("Waiting for you · its last run changed N file(s) in its copy", the four names + "and N more", "(deleted)", the Keep / Discard line), Keep, Discard asking "Discard for good?", Open the copy.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RoutineChanges | Its own box: border-button edge, radius 10, padding 8/12, gap 6, under the routine row (spanning its columns). Rust draws no box; the lines sit inside the routine's card, gap 6. | shell.css:17721-17726 | routines_panel.rs:1483-1486 | layout | sure |
| RoutineChanges | The head: "Waiting for you" BOLD in text-primary, the rest muted. Rust: the whole line in AMBER, weight 400. | shell.css:17738-17742 | routines_panel.rs:1487 | colour | sure |
| RoutineChanges | File names are mono 13 in text-secondary; the sentence 13 muted, max 72ch. Rust: names in 12px UI face text-primary; the sentence 12px text-secondary. | shell.css:17746-17753 | routines_panel.rs:1488-1489 | size / colour | sure |
| RoutineChanges | Keep is the PRIMARY button, Discard a ghost button (32 high, border-strong), Open the copy a LINK; gap 6. Rust: all three in the same plain button style, gap 10. (The Board's card uses lime / ghost.) | RoutineChanges.tsx:38-51 | routines_panel.rs:1491-1500 | colour / layout | sure |
| RoutineChanges | The group is labelled "Changes waiting from <name>"; Discard's label "Discard the changes from <name>". Rust's screen card has neither (the Board's card has the Discard label). | RoutineChanges.tsx:31, :41 | routines_panel.rs:1483-1497 | words (screen reader) | sure |

### RoutineRecovery — DIFFERS (6 rows)

Rust: `R:ui/routines_panel.rs:1333-1466` (`recovery_card`). Matches: every sentence of the OK-wait and review-wait cards (heads, reason with "Review required:" dropped, Stop here, last-step, cannot-continue, Keep/Abandon explainer, the acknowledgement), "Go ahead with step N", "Stop here", "Open the saved conversation", "Keep the schedule" / "Keep the routine", "Continue remaining steps", "Abandon attempt and remove schedule".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RoutineRecovery | Its own box with an AMBER border (radius 10, padding 8/12, gap 6) under the routine row. Rust: no box, the lines inside the routine card. | shell.css:17714, :17771 | routines_panel.rs:1359-1412 | layout / colour | sure |
| RoutineRecovery | Head: only the state ("Waiting for your OK", "Waiting for your review", "Attempt abandoned") is bold amber; the " · Step … · started …" rest is muted. Rust: the whole head line amber, weight 400. | shell.css:17787; RoutineRecovery.tsx:52-55, :82-85 | routines_panel.rs:1373, :1402-1410 | colour | sure |
| RoutineRecovery | The route and the saved steps are folded under "Review saved steps and route" (a disclosure with the mono route line and a numbered list of steps). Rust shows the route line openly (12px UI face, muted) and never lists the steps, and has no "Review saved steps and route". | RoutineRecovery.tsx:98-101 | routines_panel.rs:1418-1423 | missing / layout | sure |
| RoutineRecovery | The three buttons are always shown, DISABLED until the box is ticked (and Continue disabled when it cannot continue). Rust HIDES all of them until ticked, and leaves Continue out entirely when it cannot continue. | RoutineRecovery.tsx:113-122 | routines_panel.rs:1450-1462 | state / behaviour | sure |
| RoutineRecovery | The acknowledgement is a checkbox with its sentence beside it; buttons are ghost buttons (32 high), "Go ahead with step N" the primary. Rust: the tick is drawn as a button with "☐/☑ …" words; all buttons in its plain style, gap 10 (Electron 6). | RoutineRecovery.tsx:107-110, :68-71; shell.css:17812-17830 | routines_panel.rs:1386-1390, :1444-1449 | layout / colour | sure |
| RoutineRecovery | On a record failure Electron says "Could not record your decision. Reload routines and check the saved attempt before trying again." in red; the OK-wait card also shows "Step N: <words>" (cut at 280) and "Open the conversation". Rust has no failure sentence; the step words and Open: not found in Rust's OK card. | RoutineRecovery.tsx:35, :60-66 | routines_panel.rs:1365-1392 | missing / words | fairly sure |

### RoutineTemplates — MATCHES

Rust: `R:ui/routines_panel.rs:2083-2160` (`template_list`, `templates_dialog`). Same card (padding 2, radius 10, bg-raised, border-card), rows padding 6/8 with a hairline between, hover hover-surface, name 14 text-primary with "…", meta at 12 UI face muted (Electron's round-1 override makes it 12px UI too, shell.css:26051), summary 13 muted, "It asks: …" on hover, "Start from a template" with its note and ×. Only nit: Electron sets the summary on a 1.45 line, Rust on 18px (≈1.38) — too small to list as a difference.

### RoutineDialog — DIFFERS (8 rows; partly checked)

Rust: `R:ui/routines_panel.rs:520-805` (the editor in the Routines panel body), `:1116-1140` (who takes a step), `:1245-1300` (`where_and_goal`). Checked: frame, title, steps, schedule kinds, days, foot. Not checked line by line: the mode / copy rows, the hook link (`RoutineHook`), the goal tries. Matches: "Edit routine" / "New routine" / "Save as routine", "Name", "Add a step", "Runs on its own", the truncated-steps sentence, the file-watch and while-open notes, the hand-off note, "Who takes step N".

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| RoutineDialog | Electron edits a routine in a MODAL dialog over the screen (scrim, dialog head with title, the sub "replayed step by step", ×). Rust draws the editor INLINE in the Routines panel's body, its title a 12px line, no sub, no ×. | RoutineDialog.tsx:227-236 | routines_panel.rs:552-555 | layout / missing / words | sure |
| RoutineDialog | Foot: Cancel (ghost) and the primary "Save routine" (new) / "Save changes" (editing). Rust's save button always says "Save changes", in its plain button style. | RoutineDialog.tsx:754-785 | routines_panel.rs:739, :802 | words / colour | sure |
| RoutineDialog | The steps note: "Each step runs only after the one before it finishes. A step that fails ends the routine there." plus, with 2+ steps, the OK-wait sentence. Rust has only its hand-off sentence ("Each step can go to another teammate; …"), not the first two. | RoutineDialog.tsx:743-748 | routines_panel.rs:578 | missing / words | sure |
| RoutineDialog | Days of a weekly routine are a segmented control ("Days it runs", lime when on, pressed state) and the LAST day cannot be turned off. Rust: seven separate buttons (bg-selected when on) and every day can be turned off, leaving a weekly schedule with no days. | RoutineDialog.tsx:638-655 | routines_panel.rs:705-735 | layout / behaviour | sure |
| RoutineDialog | A watched-folder name that is not valid gets "A folder inside the project, by name, such as inbox." in mono under the field; a one-time date already past gets "That time has passed, so it will not run on its own.". Neither in Rust. | RoutineDialog.tsx:686-689, :723 | — | missing / words | fairly sure |
| RoutineDialog | Steps are numbered text areas with a × remove ("Remove step N"); Rust: "Step N" label, field, and a "Remove step" button under each. | RoutineDialog.tsx:458-470 | routines_panel.rs:583-600 | layout / words | fairly sure |
| RoutineDialog | The hook link: a read-only "Routine link" field, with "The link could not be read. Open this editor again to try." on failure. Not found in Rust. | RoutineDialog.tsx:27, :47 | — | missing | fairly sure |
| RoutineDialog | "Fixes at most" (a 1-5 dropdown) for "keep going until the check passes". Rust's goal row ("When its steps are done") has no such label. | RoutineDialog.tsx:345 | routines_panel.rs:1245-1300 | words | needs a picture |

### RuntimeMark — MATCHES

Rust: `R:look/controls.rs:232-275` (`mark_drawn`, `runtime_mark`). Claude's mark in `--lc-mark-claude`, Gemini's gradient star (plain when muted), others in the words' colour, a label when given. The muted form: Electron sets 50% opacity on the inherited colour; Rust passes the caller's `words` colour — the 50% is up to each caller (not seen applied in `runtime_mark`), so a muted mark may be brighter in Rust. Logged here, not as a row, because the callers were compared in their own components.

### SaveRecordDialog — DIFFERS (5 rows)

Rust: `R:ui/save_record.rs:115-190` (`view`). Matches: "Save the record", the claim sentence, "Include the raw record (JSON, not scrubbed)", "Saved to …" / "…and the raw record beside it at …", "The record could not be saved. Nothing was written.", Close, "Save the record…", the × close.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| SaveRecordDialog | The dialog frame: 460 wide, bg-raised-2, the dialog edge, radius 14, a 1px top highlight and the palette shadow; a head strip (min 56, padding 12/12/12/20, title 15/600 text-name, hairline under); a body padded 18 with gap 18; a FOOT strip (padding 12/16/12/20, hairline above, bg-raised). Rust: one 440-wide card (bg-raised, hairline, radius 12, padding 20, gap 14), title 13/600 text-primary, no head or foot strips. | shell.css:10705-10785, :11262, :23372 | save_record.rs:118-139, :172-176 | layout / size / colour | sure |
| SaveRecordDialog | The claim is 13 MUTED; Rust text-secondary. | shell.css:23382 | save_record.rs:140-145 | colour | sure |
| SaveRecordDialog | Close is an `.lc-button` (30 high, filled control); Rust uses the ghost button (32 high, border-strong, transparent). | SaveRecordDialog.tsx:70 | save_record.rs:177-180 | colour / size | sure |
| SaveRecordDialog | The result line is in the claim style (13 muted) and is a status for a screen reader; an error is not red. Rust: 12px, RED for an error, text-secondary otherwise, no status role. | SaveRecordDialog.tsx:63-67 | save_record.rs:156-168 | colour / size | sure |
| SaveRecordDialog | Rust says "Saving…" on the button while it works; Electron keeps "Save the record…" (disabled). | SaveRecordDialog.tsx:73-74 | save_record.rs:112-116 | words / extra | sure |

### ScoutCards — DIFFERS (6 rows; partly checked)

Rust: `R:ui/scout_cards.rs:1197-1300` (`home_section`), `render_card` :809, `render_fix_line` :711, words in `core/src/scout/view.rs`. Checked: the section head, the watching line, the model-said line, Show all / Show fewer. Not checked line by line: each card's body, the fix line's states, the invite dialog. Matches: "Show all N" / "Show fewer" past three, "looked … · nothing needs you" / "its first look is on its way", "Look now" / "Looking…", "… The cards below are in Locust's words.", urgent cards first.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| ScoutCards | The head: a 13px EYE icon then "<Scout's name> noticed · N" in the uppercase mono label (10.5, tracked; this one is not in the round-1 list). Rust: no icon, the fixed word "Scout" (not the teammate's own name), 12px weight 600 muted, sentence case. | ScoutCards.tsx:189-190; shell.css:7059 | scout_cards.rs:1253-1258; core scout/view.rs:197 | missing / words / size | sure |
| ScoutCards | Nothing noticed: Electron shows a head line — eye + "<name> keeps watch", then the looked line in mono 11.5 muted, then a GHOST "Look now" — with no box. Rust: a boxed row (bg-raised, border-card, radius 8, padding 10) saying "Scout is watching · <line>" in 12.5 text-secondary, with a filled neutral button. | ScoutCards.tsx:216-222; shell.css:7085-7086 | scout_cards.rs:1206-1240 | layout / words / colour | sure |
| ScoutCards | The model-said line is plain mono 11.5 muted. Rust boxes it in amber (tint, border, amber text, 12.5). | shell.css:7060 | scout_cards.rs:1276-1292 | colour / layout | sure |
| ScoutCards | Section gap 6 (head min 24 high). Rust: gap 10 between head, line and cards, and 10 between cards. | shell.css:7057-7058 | scout_cards.rs:1274, :1294 | size | sure |
| ScoutCards | The section is labelled "<name> noticed" for a screen reader; Rust's has no label. | ScoutCards.tsx:188 | scout_cards.rs:1274 | words (screen reader) | sure |
| ScoutCards | Fallback sentences "The fix could not be applied. Nothing in your folder changed." and "The edit could not be saved. Your comment has not been posted." are not in Rust (two others are only partly: "It could not be prepared again…", "It could not be skipped…"). | ScoutCards.tsx:48, :63-64, :138 | scout_cards.rs:711-808 | words | fairly sure |

### Screens — DIFFERS (12 rows; partly checked)

Screens.tsx (3909 lines) holds ScreenHeader, MissionsScreen, TeammatesScreen, SettingsScreen and the update banners. Rust: `R:settings_pages.rs` (pages, groups, headings), `R:ui/settings_panel.rs:1237-2100` (`page_body`, `view`), `R:ui/missions_screen.rs`, `R:ui/backup_section.rs`, `R:ui/update_banner.rs`. Checked: the settings frame and nav, which headings each page draws, the words of the whole file against Rust. Not checked line by line: MissionsScreen and TeammatesScreen layouts, the update banners (their own components in half 1). The per-setting components (ThemeSetting, PhoneSettings, …) have their own sections above. Matches: the 13 pages, their groups, icons, headings and search words (`SETTINGS_PAGES` ported one for one).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| Screens | Settings › **Chat** ("Your commands", "How to write one") draws nothing real in Rust: both headings fall to the placeholder "runs in Locust for now". | Screens.tsx:2090-2110 | settings_panel.rs:1251-2010 (no `Chat` arm → `_ => deferred`, :2006-2009); settings_pages.rs:642 | missing | sure |
| Screens | Settings › **Cloud computers** is the same placeholder in Rust (Electron: where a teammate works on Cloud, the copy sentence, the sign-in and GitHub sentences). | Screens.tsx:2597-2629 | settings_panel.rs:2006-2009 | missing | sure |
| Screens | Appearance › **Send button** (Which metal: Silver / Chromatic / Off, How strong, When it moves: On hover…, Cursor bend, and the design-pass notes) is the placeholder in Rust. | Screens.tsx:3277-3402 | settings_panel.rs:1487-1488 (`deferred`) | missing | sure |
| Screens | Terminal faces' words: "On. A teammate with a screen for a face wears it, its eyes lit code that says what it is doing. Choose each one's face in its look." / "Off. Every teammate keeps its own eyes." Rust: one fixed line, "Draw CRT screen expressions on screen-ready bots and Codex Buddy. Turn off for classic eyes everywhere." Same for Plush: Electron "On. Every teammate is soft faux fur, …" / "Off. Every teammate is smooth plastic."; Rust "Soft felt and brushed-fur contours instead of glossy plastic." Plush's three-pet preview (cat, cloud, clover) and Terminal faces' preview row are not in Rust. | Screens.tsx:3160-3172, :3218-3230, :1677-1690 | settings_panel.rs:1436-1480 | words / missing | sure |
| Screens | The settings nav: 208 wide; an item padding 6/10, radius 9, 13px text-secondary, icon gap 10, NO fill at rest, hover bg-raised-2 + text-primary, the chosen one bg-selected with weight 500. Rust: 200 wide, padding 7, radius 6, 12px, gap 8, every item FILLED (field fill) at rest, no hover, chosen weight 400. The group names are 11.5 muted with 16 above; Rust 12 muted, padding 6/8. | shell.css:5916-6015 | settings_panel.rs:2029-2068 | size / colour / state | sure |
| Screens | The nav is labelled "Settings sections" for a screen reader; Rust's nav has no label. | Screens.tsx:2004 | settings_panel.rs:2029 | words (screen reader) | sure |
| Screens | Rust draws the page's own name as a 13/600 line at the top of every page whose name is not one of its headings; Electron's page head is the round-3 page title (20/650) — needs a picture to say which pages. | shell.css round 3 (26122-) | settings_panel.rs:1244-1249 | size | needs a picture |
| Screens | Project folder: "Changing the folder reopens Locust, so stop anything running first.", "Teammates work in a folder Locust made …", "Pick a project folder before the first mission.", "Choose another folder. Locust reopens in it.", "Locust reopens in the folder you choose. Stop anything running first.", and "None in this folder. Add a notes file named LOCUST.md at its root …" are not in Rust. | Screens.tsx:2126-2176 | settings_panel.rs:1686-1867 | words / missing | fairly sure |
| Screens | AI agents › connectors asking: "Asking. A Claude Code teammate stops and asks before every connector call." / "On. Every connector call raises an approval card first." / "Off. Connectors you have are used without asking." / "Stop asking before connector calls" are not in Rust. | Screens.tsx:2651-2680 | settings_panel.rs:1581-1602 | words / missing | fairly sure |
| Screens | Memory: "Teammates keep a shared memory per folder, plus a smaller set marked everywhere.", "Nothing remembered yet." and the "Open memory" button are not in Rust's Memory page. | Screens.tsx:3022-3061 | settings_panel.rs:1642-1685 | words / missing | fairly sure |
| Screens | Privacy & data: "Backing up…", "Reading the backup…", "Asking for the restore…", "On disk", and the deleting / crash / who-sees-feedback paragraphs are not in Rust. | Screens.tsx:1230-1267, :1522, :3758-3801 | settings_panel.rs:1540-1567; backup_section.rs | words / missing | fairly sure |
| Screens | Teammates screen: "Share team" with "Save your team as an image anyone with Locust can add", "Add the teammates on a Locust team card", and the remove-refusal "Waiting for your review: check it and abandon it before removing it" are not in Rust; Missions: the cost cell ("What the runtime reported this run cost") is not in Rust. | Screens.tsx:596, :887, :918-924 | missions_screen.rs; people_panel.rs | missing | fairly sure |

### SelectionAsk — DIFFERS (4 rows)

Rust: `R:ui/side_chat.rs:384-415` (`selection_ask_chip`). Matches: "Ask about this", padding 6/12, fully round, border-strong, the quote put into the conversation's own box (`quote_of`, the 1,500 cap).

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| SelectionAsk | WHERE: Electron floats the button 10 to the RIGHT of the selection's last line (or centred under it, or above when there is no room below). Rust pins it to a fixed spot, 22 from the right and 14 from the bottom of the window, whatever was selected. | SelectionAsk.tsx:51-60 | side_chat.rs:393 (`pin(None, None, Some(22.0), Some(14.0))`) | layout | sure |
| SelectionAsk | Fill bg-raised with the pending shadow; hover hover-surface-strong. Rust: bg-raised-2, no shadow, hover bg-selected. | shell.css:22502-22517 | side_chat.rs:397-399 | colour / state | sure |
| SelectionAsk | Text 13px; Rust the 10.5 mono label (`l.ty.label`). | shell.css:22502 | side_chat.rs:402 | size | sure |
| SelectionAsk | Electron hides it on scroll, resize and Esc, and only for a selection with both ends inside one reply. Not checked in Rust (the state is set elsewhere). | SelectionAsk.tsx:38-42, :66-79 | side_chat.rs:384-388 | behaviour | needs a picture |

### SentNotes — DIFFERS (5 rows)

Rust: `R:ui/diff_notes_ui.rs:257-305` (`sent_notes`). Matches: the place (path relative to the folder, ":line", the whole path for a screen reader), the outcome words, the quoted code (mono, text-secondary, one line), the note's text, the count label.

| component | what differs | Electron | Rust | kind | how sure |
|---|---|---|---|---|---|
| SentNotes | One CARD under the sent message, at the right (`align-self: flex-end`, min(78%, 560) wide, border-card, radius 10), the notes as rows inside it (padding 8/12) with a hairline between. Rust: a plain column of notes with gap 6, no card, no rules, no right alignment or width. | shell.css:1062-1081 | diff_notes_ui.rs:263-266, :297-302 | layout / colour | sure |
| SentNotes | The place and outcome sit at opposite ends of the head line (space-between); the outcome is plain mono 11.5 muted text (GREEN when it landed on the line). Rust: the outcome right after the place, as a small boxed tag (bg-raised, hairline, radius 4, padding 6/1.5) in 12px UI face. | shell.css:1085, :1101-1107 | diff_notes_ui.rs:274-296 | layout / colour / size | sure |
| SentNotes | The place is mono 11.5 muted with "…" when long; Rust mono 12, no truncation. | shell.css:1092 | diff_notes_ui.rs:277-283 | size | sure |
| SentNotes | The note's text is 13 text-primary — the same in Rust (body 13). Gap inside a note 4; Rust 2. | shell.css:1073, :1120 | diff_notes_ui.rs:297 | size | sure |
| SentNotes | The code line is mono 11.5; Rust mono 12. | shell.css:1111 | diff_notes_ui.rs:300-303 | size | sure |
