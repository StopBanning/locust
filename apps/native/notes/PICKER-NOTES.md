# The model picker, the effort control and the route chip (exec/native-picker, 18 Nov 2026)

Hand-off: `HANDOFF-picker-1.md` (not committed). Branch `exec/native-picker` from 732e9fe7, worktree
`~/work/locust-wt/opus`. Breaks and logs: `~/work/scratch/picker/`.

A conflict, settled: `~/work/locust-wt/phone/HANDOFF-phone-1.md`'s Hard rules list `src/ui/thread_view.rs` as
do-not-edit, while this hand-off names it as this lane's home. This hand-off's file lists win (the phone rule was that
lane's); the rest of the phone rules apply. `thread_view.rs` churn is kept small: logic in new files, one call in.

## Part 1: the effort control (done, 18 Nov)

Electron mounts `EffortSlider` in the RoutePicker's effort slot (Composer.tsx), so it replaces the picker foot's
Level chips.

- `core/src/effort_levels.rs`: `effortLevels.ts` (`effort_name`, `effort_description`, `effort_footer`),
  `effortScale.ts` (`split_effort`, `effort_rank`, `effort_scale`, `join_effort`, `levels_line`), `status.ts`
  `defaultEffort`, and EffortSlider's geometry (`EFFORT_TRACK_WIDTH` 216, `THUMB_WIDTH` 16, inset 13,
  `stop_position`, `held_at`, `nearest_stop`, `MOVE`). `nearest_stop` rounds halves up, as `Math.round` does.
- `src/ui/effort_slider.rs`: the panel. Effort, the level's name (" · Fast" on a fast variant), the ? with a hover tip
  (`hover::tip`); Faster and Smarter; a 20 track, the fill to the thumb, a 2px dot per stop (`effort-notch-passed-N`
  up to the level), one 16 x 20 white thumb with 4px corners and both token shadows. The track is the slider for the
  keyboard and screen reader (range, step 1, value text, arrows, Home and End; disabled with one level) and takes the
  pointer (`on_drag`, track-local x): the held thumb follows the pointer, the level is picked as the nearest stop
  changes, letting go settles it. The Fast variant switch where a level has `-fast`; the Cursor footer.
- `thread_view::model_picker`: the foot draws the panel, on the turn's level or `default_effort` of the model's levels
  with the runtime's own effort as its default.
- `State::effort_held`: where the held thumb is.

Not drawn: the gooey squash and stretch (Rune has no goo filter). The thumb is Claude Code's rectangle at rest.
A drag on the track cannot scroll the model list: the foot sits outside the list's scroll.
Not this part: the people panel's team form still has its own level chips (`for_team` draws no foot).

Tests (all passed by name, nextest and release): core `effort_levels::tests::*` (15), window
`effort_slider::tests::*` (15, one through the real `model_picker`). Suite: 4,290 passed (nextest); release
3,409 + 881 passed; `build --release` passed; `Cargo.lock` unchanged.

Breaks (37, all caught; `core-a/b`, `ui-a/b/c` logs):

| Break | Caught by |
|---|---|
| "Extra high" -> "Extra High" | a_level_is_named_in_words_as_claude_code_names_it |
| unknown word lower-cased | a_level_this_build_does_not_know_keeps_the_runtimes_own_word_capitalised_never_renamed |
| description case-sensitive | is_not_case_sensitive_because_runtimes_are_not_consistent |
| high described "thinks better" | talks_about_time_and_cost_not_about_how_good_the_answer_will_be |
| footer for every runtime but codex | draws_no_note_for_a_runtime_it_has_nothing_true_to_say_about |
| one-stop branch of stop_position | puts_the_stops_end_to_end_along_the_track |
| held_at not clamped at the first stop | a_held_thumb_never_leaves_the_stops_... |
| nearest_stop floors | letting_go_settles_on_the_nearest_stop_... |
| nearest_stop not clamped at the last | letting_go_never_names_a_stop_that_is_not_there |
| MOVE.trail 0.35 | leaves_no_tail |
| scale sorted most to least | cursors_eight_levels_are_four_stops_and_a_fast_switch_sorted_least_to_most |
| join_effort invents an unlisted level | the same |
| thumb 16 tall | the_thumb_fills_the_tracks_height_... and the_thumb_is_claude_codes_... |
| thumb radius 8 / thumb not white | the_thumb_is_claude_codes_a_white_rounded_rectangle_16_by_20_with_4px_corners |
| fill on the track colour | the_thumb_sits_on_a_fill_that_shows_as_claude_codes_does |
| the level's own stop not passed | the_control_names_the_ends_faster_to_smarter_and_draws_a_stop_for_every_level_the_model_has |
| "Smarter" -> "Smart" | the same |
| thumb not centred on its x | the_control_puts_the_thumb_on_its_level (+2 track tests) |
| letting go keeps the hold | the_track_takes_the_pointer_and_picks_as_the_held_thumb_crosses_each_stop |
| picks only on the press, not mid-drag | the same, and the_track_does_not_start_a_selection_with_a_drag |
| fill at the stop while held | the_track_keeps_the_fill_under_a_held_thumb |
| arrows step backwards / one level not disabled / value text "high" | the_control_is_a_real_range_control_over_the_track_... |
| no " · Fast" / switch never checked / switch on every model | the_control_offers_the_fast_variant_as_a_switch_... |
| ? hover without the cost | the_control_reads_effort_max_with_a_question_mark_that_says_what_the_level_costs |
| picker foot ignores the default level / defaultEffort not medium | the_model_pickers_foot_is_the_effort_control_on_the_models_default_level |

## Part 2, first slice: the picker list (done, 18 Nov)

- `core/src/route_rows.rs`: `orderRouteRows` (RUNTIME_BAND, flagshipRank, Your models first, `localeCompare`
  approximated by lower-case order), `freeTagOf`, `unfoldedRows`, `olderByGroup`, the row line and hover title,
  `nextFreeModel` (on `connectors_off::free_models_best_first`), `quietFreeRun`.
- `core/src/models.rs`: `claude_older_models` (the registry), `claude_older_offered` (claudeModelsFrom's rule), and
  `catalogue_description` (Claude Code's alias and older words, the account default's).
- `thread_view::model_picker`: groups and rows in `order_route_rows` order; each row one line
  (`row_detail`) with its full hover (`hover::tip`, key `model-RUNTIME-ID-tip`); Claude Code's Older versions fold
  (`State::older_models_open`), never folding the route in use, searched rows shown without opening.
- Older versions do not reach `s.models` (`door_tools::list_models` hides them, as the app door should), so the
  window adds them from `models::claude_older_offered`.
- `window_drive_tests::the_picker_and_model_chip_show_the_name_earned_from_local_history` asserted the row line was
  exactly the resolved name; Electron's line is the catalogue words then the resolved name, so it now checks that the
  line contains it.

Tests (passed by name): core `route_rows::tests::*` (24), `models::tests::what_the_fold_holds_*` (2) and
`the_fold_skips_the_version_an_alias_means_now`; window `route_picker_tests::*` (6). Suite 4,318 passed (nextest);
release 3,435 + 887 passed after touching `core/src/lib.rs` (the shared target first handed over a stale
locust-core without the new modules); `build --release` passed; `Cargo.lock` unchanged.

Breaks (`core-c` to `core-f`, `ui-d`, `ui-e` logs). All caught in the end:
- Caught by the Electron cases: SIGN IN band, best row (min), alphabetical inside a band, ACTIVE first, freeTagOf
  length and space, unfoldedRows and olderByGroup keeping Recent, levels line, hover detail, nextFreeModel's runtime
  and wrap, quietFreeRun's two minutes, Claude's alias words (window hover test).
- Survived the Electron values, so tests were added: NOT INSTALLED level with PLANNED (the Electron pair is already
  alphabetical) -> `what_does_not_exist_sinks_below_what_is_not_installed_even_against_the_alphabet`; recent and
  flagship order -> `inside_a_group_what_was_used_comes_first_then_the_flagships_then_the_rest`; Your models first
  -> `your_models_lead_their_band`; an older version an alias means now -> `the_fold_skips_the_version_an_alias_means_now`.
- Window: group order ignored -> `the_window_lifts_what_can_run_...`; no hover -> `keeps_what_the_catalogue_says_...`;
  search not reaching into the fold -> `lets_a_search_reach_into_the_fold_...`; route in use folded ->
  `never_folds_away_the_route_in_use`; fold drawn open or open shows nothing -> `keeps_older_versions_out_...`.
- One window run of the Your-models break was "caught" by `window_drive_tests::quitting_asks_about_a_turn_started_outside_the_window`,
  which has nothing to do with it: that test looks flaky under load. The break is caught properly by
  `your_models_lead_their_band` on locust-core.

## Fixes after review (18 Nov)

- A Claude account's group drew its fold and older rows under the plain group's keys; they carry `:ACCOUNT` now, as
  its rows do (`route_picker_tests::a_claude_accounts_group_has_its_own_fold_keyed_as_its_rows_are`; break: no
  suffix, caught by it).
- `order_route_rows` reads each group's band once (Electron's `groupBand`), and the picker reads places from maps
  instead of rescanning per row. Break "the last row decides the band" survived Electron's values (its best row is
  listed last), so `takes_a_group_on_its_best_row_wherever_it_is_listed` was added and catches it.
- `models::tests::the_opus_alias_reads_opus_5_5` backs a-model-is-one-line's naming half.
- A folded older version sends as picked: `native::send_from` refuses an effort only for Cursor (read, not driven by a
  test).
- Suite 4,324 passed (nextest); release 3,437 + 888; `build --release` passed.

## Left

- Part 2, second slice: `a-default-route-names-its-model` (not started; the chip already uses
  `resolved_model_names`, but no hover reads "its own default model, X on its last run" and `liveModelNames` is not
  ported); the chip's Free tag (`free_tag_of` is ready); the busy and quiet offers in the thread (functions ready, the
  thread rows are in `src/ui/messages.rs`, the other lane's).
- Part 3, the chip and header (4 files), and part 4, the rest of the thread's waiting rows (6 files): not started.

## Round 2 (18 Nov 2026)

### Part 2, second slice (done, 18 Nov)
- `core/src/model_alias.rs`: `live_model_names` (`LiveRun`) ports `liveModelNames`, tested by `names_the_model_of_a_run_under_way_from_its_start_record`.
- `core/src/teammate_tooltip.rs`: `short_runtime_name` (`Codex`, `Claude`, `Cursor`, `Gemini`, `Copilot`, else `runtime_display_name`).
- `src/look/controls.rs`: `composer_route_chip` draws `Free` as its own non-truncating tag (`model-chip-free`) outside the truncated model text.
- `src/ui/thread_view.rs`: `account-default` shows the resolved model name (or `short_runtime_name` until known, never `account-default`) with `hover::tip` (`model-chip-tip`) reading `"{runtime_display_name} / its own default model[, {name} on its last run]"`; `free_tag_of` splits `Free` onto `model-chip-free`; `free_offer::view(s, p)` is called under `message_column`.
- `src/ui/free_offer.rs`: draws the busy-free offer (`busy-free-offer`) and quiet-free offer (`quiet-free-offer`, `quiet-free-offer-action`), stopping the run, switching `s.picks` to the next free model, and handing the prompt back to `s.draft`.
- Tests passed: `model_alias::tests::*` (6), `route_picker_tests::*` (10), `free_offer::tests::*` (3), `window_drive_tests::the_picker_and_model_chip_show_the_name_earned_from_local_history` (1).
- Breaks (`slice2-core.breaks`, `slice2-ui.breaks`): all 7 killed by their named tests.

### Part 3, first three: chip reading, header cost, connectors mode note (done, 18 Nov)
- `core/src/effort_levels.rs`: `effort_phrase` and `route_chip_reading` (`Haiku 5.5 · Medium`, `Opus 5.5 · High · Fast`); `thread_view.rs` formats `model-chip` with them.
- `core/src/benchmark.rs`: `money_line` and `header_cost_tail` (dollars or premium requests only, never tokens or subscription); `thread_view.rs` appends it to `thread-header-route`.
- `core/src/mode_facts.rs`: `connectors_note(runtime, mode, has_connectors)`; `thread_view.rs` attaches it to `mode-chip` via `hover::tip` (`mode-chip-tip`).
- Tests passed: `effort_levels::tests::*` (17), `benchmark::tests::*`, `mode_facts::tests::*` (11), `route_picker_tests::*` (13).
- Breaks (`part2a-core.breaks`, `part2a-ui.breaks`): all 7 killed by their named tests.

### Part 3, fourth: managed controls say who set them (done, 18 Nov)
- `src/ui/settings_panel.rs`: `org_policy_section` draws `"Managed by your organization"` (or `role="alert"` on error) with `policy.path` and `org_policy::setting_words`; `door_section` disables `otherApps` with `"Set by your organization."`.
- `src/ui/phone_section.rs`: `managed` adds `"Set by your organization."`.
- `src/ui/thread_view.rs`: `mode_menu` filters modes with `org_policy::mode_allowed`.
- `src/ui/people_panel.rs`: `edit_form` shows `"Set by your organization"` and `"Maximum {cap:.2} USD. You can set a lower amount."`.
- Tests passed: `managed_controls_tests::*` (3).
- Breaks (`part2b-ui.breaks`): all 5 killed by their named tests.

### Part 4: the rest of the thread's waiting rows (done, 18 Nov)
- `core/src/route_rows.rs`: `row_detail_repeats_heading`, `quiet_minutes` (`QUIET_MINUTES_BEFORE_SAYING_SO = 5`), and `place_menu` (`placeMenu`).
- `core/src/effort_levels.rs`: `swarm_effort_for` (`swarmEffortFor`, all 8 Electron cases).
- `src/ui/thread_view.rs`: `model_picker` omits detail lines where `row_detail_repeats_heading` is true (keeping hover tooltips) and omits `READY` tags; restored queue strip + `queue_error` already present and tested.
- `src/ui/free_offer.rs`: `view_at` draws `"no word for {mins} min"` + `Stop` (`quiet-turn-row`, `quiet-turn-stop`) when a turn has been quiet >= 5 minutes without a running tool.
- Partial rows: `a-context-menu-stays-in-the-window.test.tsx` (`place_menu` carried, no right-click `ContextMenu` in Rust), `swarm.test.ts` (`swarm_effort_for` carried, no swarm toggle in Rust composer), `main/three-placements.test.ts` (`peer_thread` already says `"{from} sent"`, mission strip / left-ruled note register not in Rust).
- Tests passed: `route_rows::tests::*` (30), `effort_levels::tests::*` (19), `route_picker_tests::*` (16), `free_offer::tests::*` (4).
- Breaks (`part3-core.breaks`, `part3-ui.breaks`, `part3-native.breaks`): `quiet_minutes`, `place_menu`, `swarm_effort_for`, `row_detail_repeats_heading`, and `free_offer` `quiet-turn-row` killed by their named tests.

## Round 3 (18 Nov 2026)

### Part 1: the right-click menu and three placements (done, 18 Nov)
- `src/ui/context_menu.rs` (new): the right-click menu (`ContextMenu.tsx`). Own surface, not rune-kit's `Menu`: the kit
  has no accessible name for the menu and draws shortcuts as given. Placed by `route_rows::place_menu` from its measured
  size (`cx.layout("row-menu")`, an estimate before the first layout) inside `app-body`. No title bar (the title is the
  `role="menu"` label), upper-case key at each row's end that chooses the row, hairlines where `divider_above` and
  index > 0, Delete red and arming "Delete for good?" before acting, lists behind `›` opened on hover or press, refused
  rows greyed with the reason drawn under the label (no `›`). Escape (modal) or a press on the scrim closes it.
- `src/ui/sidebar.rs`: `mission_row` opens `context_menu::conversation_menu` on `on_secondary_press` at the pointer:
  Open, Open beside, Rename, Pin/Unpin, Settle/Bring back, Snooze ›, Move to project ›, Save the record…, Copy its
  record id, Delete (refused while running). The DOTS inline `org_menu` stays as it was (its tests use its keys).
  Not in the Rust menu: Assign to and Save as routine (no such actions in Rust yet). Not wired: rail teammates, rooms,
  Changes panel (git lane), file viewer, activity cards (reply lane).
- `core/src/mission_strip.rs` (new): `mission_strip(runtime, model, phase, cost_tail)`; `thread_view.rs` draws
  `thread-header-route` as runtime · strip · "runs in Locust for now" (without calling `agent_line`).
- `src/ui/peer_thread_tests.rs` (new): the four attribution cases on `cards_for_mission`.
- three-placements stays partial (7 of 9): the note-vs-marker register is drawn in `src/ui/messages.rs` (reply lane).
- Tests passed: `context_menu::tests::*` (9), `peer_thread::tests::*` (4), `mission_strip::tests::*` (3),
  `route_picker_tests::the_conversations_header_names_the_model_and_says_the_phase_only_when_it_is_news`.
- Breaks (`~/work/scratch/picker3/part1-*.breaks`, `c1`, `c2`): all 13 killed by their named tests.
- Gates: nextest 4518 passed; `test --release --workspace` 3520 + 998 passed; `build --release` ok.

### Part 2: Settings headings held to the index (19 Nov, picked up from the lane by the Mac chat)
- Every Settings section title is a heading (`role("heading")`, level 2): `section_heading` in `settings_panel.rs`
  and the titles in agents, backup, chat apps, phone, scout, trash, feedback and quit-guard.
- `src/ui/settings_pages_real_tests.rs` (new, Electron `settings-pages-are-real.test.ts`, 3 of 3 + one of ours): every
  page drawn headless; its level-2 headings equal its index entries; nothing indexed goes undrawn; each page says its
  own name once besides the nav.
- Found by it: Project folder drew no "Project folder" heading, only the native-only "Native data folder" block as one.
  Now the heading opens the page (Electron's h2); the data-folder block is a level-3 sub-heading.
- Five pages whose name is also a heading (Between teammates, Your own models, Connectors, Cloud computers, Project
  folder) said the name twice: once as the plain page title and once as the heading. The plain title is now skipped.
- `core/src/org_policy.rs`: `use_policy_on_this_thread`. The page test needs a policy for "Managed by your
  organization", and the process-wide one made the door tests fail under `cargo test` (one process). Tested in
  `org_policy_tests::a_policy_on_one_thread_is_not_seen_on_another_and_leaves_when_cleared`.
- Breaks (`~/work/scratch/pick3-breaks*.txt`): 5 of 5 killed by the page tests.
- `src/settings_search_words_tests.rs` (new, `settings-search-knows-the-words.test.ts`, 9 of 9): the index already
  matched Electron's; breaks 3 of 4 killed, the survivor (dropping "worktree") is equal since "worktrees" contains it.
- Auto mode (Teammates) was a "runs in Locust for now" placeholder. Now `auto_mode_section`: heading, "Set by your
  organization." when `mode_allowed(.., "auto")` is false, the on/off sentence, and a switch named "Auto mode" that
  flips `auto_mode` and saves (drawn but deaf when held off). Its "How it works" fold came in Round 5.
- `src/ui/settings_switches_tests.rs` (new, `every-settings-switch-says-what-it-is.test.ts`, 3 of 3 + 2 of ours);
  breaks 6 of 6 killed.
- Project settings dialog (`group-settings-dialog.test.tsx`, 5 of 5 by name in `group_settings_dialog.rs`). Two
  differences fixed: the route was "Runtime / Model · Mode · level" from the catalog's names, and is now Electron's
  `routeLabel` (`core/src/teammate_tooltip.rs` `route_chrome`, new, with Electron's values from four test files in
  `route_name_tests`); with a route picked, the foot said the picked route, and now names the composer's.
  Breaks 9 of 9 killed (two only by the core test).
- Stay awake (Startup): Rust said its own subtitle ("Prevents idle sleep on AC power...") and never Electron's note.
  Now Electron's one sentence names the row and the switch, and "Only the sleep that comes when nobody uses it..."
  shows while it is on. `stay_awake_tests` holds Electron's case by name; breaks 2 of 2 killed.
- Remote Control (`a-remote-control-switch-shows-claudes-own-words.test.tsx`): the card already matched; 6 of 6 cases in
  `src/ui/remote_control_card_tests.rs` (new); breaks 5 of 5 killed.
- Other apps (`other-app-access-is-an-explicit-setting.test.tsx`, now 6 of 8): Rust said "can ask teammates and read
  replies" though its door runs routines; now Electron's "ask teammates, run your routines and read replies". The
  OpenClaw line is new end to end (`door::setup` returns three lines; `State.openclaw_command`; the engine's door JSON
  carries `openclawCommand`), drawn with "Copy the OpenClaw command" under "Add Locust to Claude Code, Codex or
  OpenClaw by hand"; each Copy is named for what it copies. Presses are tested through `main.rs` `TEST_DOOR` (this
  thread only). Still partial: the editor switch is not built. Breaks 6 of 6 killed (one by the core door test).
- Chat apps (`chat-apps-say-each-step-in-settings.test.tsx`, 5 of 5 in `src/ui/chat_apps_steps_tests.rs`, new): the
  steps were built, but every token field showed the token as it was pasted. Now `.secure()` (Electron's
  type="password"), with a test that a typed token is never drawn. Breaks 3 of 3 killed.
- Suite on picker-3 before the chat change: nextest 4554 passed.

## Round 4 (19 Nov, the Mac chat took it over)

- **What's new**: Electron's nine cases named. The home splash reads the repository CHANGELOG.md first (`changelog_paths`); Settings > What's new shows the Rust app's own notes. Every big build from 0.276 holds, in Electron's order.
- **Usage drawn**: the dialog's heatmap is now Electron's grid (`usage_panel::heatmap`, `usage::heat_columns`). `compact_count` rounded a half to even and wrote 12.5 billion as 12B; it now goes through `benchmark::to_fixed` (13B), the same JS rounding as the cost words.
- **The look offered**: 4 of 6. The Rust window draws no macOS or Windows glass, so `liquid_offered` is never set and the Look row never shows; the two glass-panel geometry cases wait for a glass window.

### What Locust can stop (19 Nov)
- `core/src/what_locust_can_stop.rs`: Electron's table, rewritten from this engine's own run flags, not copied. Claude
  Code loads no connectors here (`--strict-mcp-config`), so Electron's connector clauses are left out.
- Copilot in Ask and Plan now passes `--disable-mcp-server` for each server in `~/.copilot/mcp-config.json`
  (`copilot::mcp_server_names`, `mcp_off_args`, called from `copilot::command`), as Electron does since 0.824; the row
  says so. Not measured against a live Copilot (Electron's own note: every turn here is refused by policy).
- Drawn in Settings > AI agents (`src/ui/what_locust_can_stop_ui.rs`), replacing the heading-only placeholder.
- Breaks: 5 UI, 9 core, all caught by name (Kilo's reach and the Copilot sentence needed a tighter test first).

## Round 5 (19 Nov, settings read like Claude's)

- `settings-read-like-claudes.test.ts`: 6 of 6 named in `src/ui/settings_read_like_claudes_tests.rs` (new), drawn
  headless. The row stays partial: what is not drawn is listed below.
- **Icons**: `SettingsPage.icon` (`src/settings_pages.rs`), Electron's icon per page. The list draws it at 16 pt before
  the name (`settings-navicon-<id>`), and each entry is one button row (`settings-nav-<id>`, labelled with the page name).
- **How it works**: `src/ui/how_it_works.rs` (new) is Electron's `<More>`. It starts closed. The summary is a chevron
  and the words in sentence case, a button that says whether it is open. Open folds are kept by key in
  `settings_panel.folds`. The words are in `how_it_works::FOLDS`, word for word from Screens.tsx (copied from Electron,
  not read at test time, so a test cannot catch a word drifting from Electron's). The fold is under 8 of Electron's 24
  `<More>`: Auto mode, Report a problem, Between teammates, Your own models, GitHub, What your team remembers, Chat
  apps, and Privacy & local data. Left out: the sections Rust does not draw, plus four whose words would describe what
  Rust has not built. Those four are Connectors (the ask-first switch), Your phone (the relay; Rust has only the Wi-Fi
  half), AI agents & accounts (hooks under each agent), and Project folder (changing the folder). The muted "How it
  works" that ended every page was not a fold, and it is gone.
- **No card**: Startup, Report a problem and each chat app were filled, rounded boxes. They are now flat, and each chat
  app has a hairline under it (`.lc-chatapp`). The GitHub card stays: Electron draws `.lc-github` as its own card. The
  no-card case now also scans every page for a filled, rounded box in the pane.
- **One line**: `settings_panel::line` puts a 1 pt hairline above the setting, with no fill and no radius. The name and
  description sit left and the control right, centred on the line. Auto mode, the door's switches (`setting_line`),
  What a face says, and Code font, Terminal faces and Sidebar all go through it; the last three were columns with the
  control underneath. Still not drawn: Plans, Your skills, Reply text size, Boot screen, Voice typing ("runs in
  Locust for now"). The first line on a page keeps its hairline; Electron drops it (`:first-child`).
- Breaks (`~/work/scratch/picker5/breaks.txt`, `breaks2.txt`): 15 of 15, each caught by name. Swapping an icon was caught by the
  icons case; no nav glyph by the beside-each-name case; a group label on every page by the said-once case; the fold
  open by default, uppercased, or never closing by the sentence-case case; Sidebar back to a column, or the words and
  control swapped, by the one-line case; a filled, rounded row, or no hairline, by the no-card case.
  Second set: a fold left off GitHub, and every fold toggling Auto mode's, were caught by
  `each_section_electron_folds_says_how_it_works_under_it_and_opens_on_its_own_words`. The chat app, Startup and
  Report a problem cards put back were caught by the no-card case.
- Release gate: `permission_host_tests::always_is_the_tool_not_the_connector_each_card_keyed_by_its_own_tool` (core,
  untouched here) failed once with "no card was raised" at load 6-7, and passed when run again.

## Memory round 1 (19 Nov, what a teammate remembers)

Branch `exec/native-memory-1`, tests in `core/src/memory_round_tests.rs` (new), one per Electron case.

- **Forget with nothing remembered** (0.785): `people::forget_target` answers `NothingRemembered`, `NothingMatched` or
  `Ambiguous(candidates)`. `record_reply` now returns the lines the thread should say (`Ok(Vec<String>)`), and
  `native.rs` posts each as an amber relay notice. A miss used to return `Err` and abort every later line of the reply;
  now it is collected and the rest are read. Nothing remembered says nothing. A miss opens with a capital ("A
  conversation tried to forget..."). A proposed change is never a forget candidate.
- **First memory** (0.810): `memory_section` already left the reading rules out when empty; it now has the tests.
  `MEMORY_HEADING`, `MEMORY_RULES` and `MEMORY_WRITE` are named in `people.rs`.
- **Over the cap** (A5.3): `briefing::assemble_with_room_history` drops the memory paragraphs, and only them, when the
  brief is still over 12,000 after shedding waiting messages. LOCUST.md and the reply formats stay, and the person's
  words stay last. Electron did this only for a run that is nobody's; here it is every brief, because a teammate's
  over-cap brief had nothing to give up.
- **Nobody's run**: an unreadable `memories.json` briefs Electron's "TEAM MEMORY could not be read for this run..."
  (`people::MEMORY_NOT_READ`) instead of failing the turn. An unreadable `teammates.json` still fails it (not a case).
- **The memory file** (`core/src/memory_file.rs`, new): `cited_paths`, `out_of_date`, `changed_since`,
  `memory_file_text`, `write_memory_file`, `retire_memory_file`. Before a run, `native.rs` calls
  `people::write_brief_memory_file`, which writes `.locust/memory.md` where the run stands (its own copy for a worktree)
  and adds `.locust/` to `.git/info/exclude`. With memory off, it retires a file left from before (A1.7). The brief
  names the file, and pastes 8 lines rather than 24, only when the file is there and matches what the store holds
  (`memory_file_is`). So a test, or any brief built without a run, writes nothing into a folder. Until now the Rust
  tidy brief told the teammate to read a `.locust/memory.md` that nothing wrote. The constant is
  `MEMORY_FILE_IN_FOLDER`: the profile scan reads every `pub const *_FILE` as a profile file, and this file is not one.
  One stricter case than Electron's: `file:src/net.ts` is no path (the scheme check had no case that needed it).
- **Out of date** (A1.3): each briefed memory carries `changedSince` (2 s grace, at most 5 files, only inside the
  folder) into the brief line ("; may be out of date: src/net.ts changed since") and the file line.
- **Credit** (A1.6): the brief and the file name `updatedBy` before `by` (`memory_file::writer`). The person's edit
  credits "you" (only when the words change). An `updatedBy` with a blank name, over 80 characters or a bad id is
  dropped when the file is read.
- Breaks (`~/work/scratch/memory1/b01..b12`): 12 of 12, each caught by name:
  b01 nothing-remembered says a miss -> `says_nothing_in_the_thread`;
  b02 lower-case opening -> `still_says_a_miss_when_something_is_remembered_opening_with_a_capital`;
  b03 no shedding -> `sheds_the_team_memory_first_...` and `still_gives_the_memory_paragraphs_up_first_...`;
  b04 outside the folder allowed and b05 any save counts -> `a_named_file_saved_after_the_memory_is_listed_...`;
  b06 the brief names `by` -> `a_teammates_rewrite_keep_and_tell_me_credited_to_the_teammate_...`;
  b07 the edit credits nobody -> `the_persons_own_edit_and_put_it_back_credited_to_the_person`;
  b08 a blank writer trusted -> `a_writer_in_the_file_that_does_not_read_is_dropped_not_trusted`;
  b09 retire rewrites a retired file -> `writes_nothing_in_a_folder_that_never_had_the_file_...`;
  b10 unreadable memory fails the turn -> `runs_on_the_persons_words_alone_when_there_is_no_memory_to_read`;
  b11 no stale mark in the brief -> `the_brief_says_so_beside_the_memory`;
  b12 no scheme check -> `takes_paths_and_project_file_names_...` (survived until the `file:src/net.ts` line was added).
- **Memory screen** (`src/ui/memory_screen_round_tests.rs`, new, drawn headless):
  - Under a kept memory, when not editing, the screen says "No teammate has been given this in N days." It reads
    `days_unused` from `lastBriefedAt` and the file's `briefTrackingSince`.
  - It also says "May be out of date: src/net.ts changed since." It reads `people_panel.changed_since`, which
    `reload()` fills from the open folder (`changed_in_folder`) when the screen loads, never per frame.
  - "Waiting for you" now comes before "How memory is kept".
  - The notice (`people_panel.memory_notice`, with `memory_notice_waits`) is drawn at the top with a Dismiss. One that
    points at something waiting goes once nothing waits (`memory_card::notice_waits`). **Not done:** nothing sets
    the notice yet. A finished run's memory changes have no way to the Memory screen, so the row stays partial.
- **Briefs are noted** (A1.4): `people::note_brief_given` runs after each brief in `native.rs`. It notes exactly what
  `briefed_memories` pasted (same prompt, same file), at most once a day per memory, and never a proposal. The first
  note sets `briefTrackingSince`. The memory file says "not given to a teammate in N days" too. Row
  `main/a-memory-nobody-is-given-says-so` (145) is still partial: its own five cases are not named yet.
- Screen breaks: 7 of 7 caught by name (`~/work/scratch/memory1/s1..s6`, `b13`):
  s1 notice kept with nothing waiting -> `is_gone_once_nothing_is_but_a_notice_about_what_already_happened_...`;
  s2 counting from before it began -> `says_nothing_for_one_given_lately_or_before_a_month_of_counting`;
  s3 changed files inverted -> `the_screen_checks_the_open_folder_once_when_it_loads`;
  s4 a tidy notice that does not wait -> `points_at_what_is_waiting_and_says_so_of_itself`;
  s5 the explanation first -> `puts_what_is_waiting_for_an_answer_above_how_memory_works`;
  s6 the screen names `by` -> `names_the_writer_of_the_words_shown_not_who_first_kept_it`;
  b13 noted on every brief -> `a_brief_notes_what_it_gave_once_a_day_and_starts_the_count`.
- **Tidy pass** (A1.2): `people::propose_tidy_from` is Electron's `proposeTidy` as one batch. Each proposal carries
  its writer and mission (the old code had `by: you` fixed). Refusals are per kind ("to forget"/"to change", and a
  merge across this folder and everywhere). A key in new wording is refused, and so is anything past the 400 cap.
  Asked twice gives one of each, and a newer rewrite updates the one waiting. `propose_tidy` is now the person's own
  one-suggestion wrapper. A kept merge takes the proposal's mission. A named "Ask me first" rewrite (`add_memory`
  proposed) carries a `basis`, so the hash gate covers it.
  `record_reply_for(.., mission, prompt)` (native.rs passes the run's id and prompt) answers `(line, level)`: the
  forget miss (warning), refused suggestions (warning), lines it could not read (warning, Electron's words), and
  "Nothing from this tidy pass waits on the Memory screen." (info, only when the prompt is the tidy prompt). Partial:
  Electron sends refused suggestions to the Memory screen's notice through its memory-changed update; Rust has no
  such update, so the conversation says them.
- Tidy breaks: 9 of 9 caught by name (`~/work/scratch/memory1/t1..t9`):
  t1 mixed-scope merge allowed -> `refuses_what_it_cannot_stand_behind_and_says_why`;
  t2 a merge asked twice, and t3 the newer rewrite dropped -> `asked_twice_still_one_of_each_...`;
  t4 proposals by "you" -> `a_merge_a_retirement_and_a_rewrite_wait_beside_...` and two more;
  t5 the merge's mission dropped -> `merge_them_the_first_takes_the_words_...`;
  t6 no basis on a named proposal -> `the_gate_covers_an_ask_me_first_rewrite_too_...`;
  t7 unread lines unsaid -> `says_in_the_conversation_how_many_lines_...` and `says_so_even_when_nothing_...`;
  t8 the quiet line on every reply -> `says_quietly_when_a_tidy_pass_put_nothing_...`;
  t9 refusals unsaid -> `a_tidy_suggestion_the_store_refuses_never_drops_the_ones_after_it`.
- **A resumed session is told only what changed** (A2.5): `core/src/brief_sessions.rs` (new) is Electron's
  `brief-sessions.ts` plus `standingFor`, `paragraphKey` and `stillHoldsLine`. `briefing::assemble_held` and
  `people::turn_brief_held` take the keys the session holds. The old `assemble_with_room_history` and
  `turn_brief_with_group_room_and_copy` wrap them with none held.
  - In `native.rs`, a reply that resumes its session (same agent, same mode, a thread) plans from
    `brief-sessions.json`. A compaction in the prior ledger (`Prior.compacted`), no record, or 8 turns gone by gives
    a full brief.
  - The record is written once the turn's id is minted. A bare command, a side question and a sealed run record
    none.
  - Over the cap, the keys of shed memory paragraphs are left out of the record. A re-sent memory list (with its
    "replaces" line) still counts as memory there.
  - `brief_held` sorts what was held: a set has no order, where Electron's keeps insertion order. Only which keys go
    first past 400 differs.
  - Tests: `core/src/brief_sessions_tests.rs` (12) and
    `briefs_a_resumed_turn_with_what_changed_and_in_full_again_after_the_session_compacted` in
    `native/codex_mission_tests.rs`, which runs three real turns through the fake app-server.
- Resumed-session breaks: 11 of 11 caught by name (`~/work/scratch/memory1/r01..r11`). r11 (shed keys still recorded)
  survived at first, and `a_brief_shed_for_length_is_recorded_as_told_only_what_went` was written for it. r01, r02,
  r03, r08, r09 and r10 were caught by their own plan, record and compaction cases. r04 (identity) was caught by the
  later-turn case, r05 (replaces line) by the changed-paragraph case, and r06 (compaction ignored in native.rs) and
  r07 (no record written) by the mission-service case.
- **Memory recall** (0.454), partial: `people::memories_for_brief_by` and `briefed_memories_by` take recall's
  `similarity`. They rank every note by it, newer first on a tie, and ignore an answer of the wrong length or one
  with no question, which gives exactly the keyword brief. Nothing produces a similarity yet. Electron's recall runs
  all-MiniLM-L6-v2 through onnxruntime-web, and this round allows no new crate. The tokenizer, cache and wait were
  left unported rather than built around a model that is not there.
  Breaks: q1 (tie order) -> `pastes_the_closest_first_the_newer_first_on_a_tie`; q2 (an answer of the wrong length
  trusted) -> `is_exactly_the_keyword_brief_when_recall_did_not_answer`.
- **Left after round 1:**
  - The Memory screen's notice has nothing to set it: Electron's memory-changed update has no Rust channel, which
    keeps `a-tidy-answered-leaves-no-banner` and `a-tidy-pass-only-suggests` partial.
  - Recall by meaning is in since 21 Dec (`core/src/memory_recall.rs`): Electron's own model, run by tract-onnx.
  - Row `main/a-memory-nobody-is-given-says-so` (145) still names none of its cases, though `note_briefed` now does
    its work.
- `window_drive_tests::group_standing_instructions_brief_turns_after_folder_and_render_join_note_in_window` checks
  the section order of a full brief on a follow-up. The follow-up now resumes and gets only the new group paragraph
  (A2.5), so the test removes `brief-sessions.json` before turn 2.
- **Call sites, broken once each** (`~/work/scratch/memory1/w1..w5`). Each break above was inside a function its
  tests call directly, so these check that the app calls them.
  - w1 (no memory file before a turn) and w2 (briefs not noted) ->
    `a_turn_writes_the_memory_file_where_it_stands_and_notes_what_its_brief_was_given`, one real turn through the
    fake app-server.
  - w3 (thread notices dropped) -> `a_forget_that_missed_is_said_in_the_thread_in_amber` and
    `a_tidy_pass_that_put_nothing_to_the_person_says_so_quietly_in_the_thread`. The fake replies with a block via
    `commands-reply.json`.
  - w4 (the prompt not passed) -> the tidy-pass one.
  - w5 (`reload` not reading changed files) -> `the_screen_reads_what_changed_when_it_loads`.
  - w3, w4 and w5 survived until those tests were written.
- The host's own `.locust/memory.md` write is not a change the turn made. It is written before the turn's checkpoint
  begins. The plain walk skips `.locust/`, and in a repository `.locust/` is in `.git/info/exclude`.

## Skills round 1 (19 Nov, skills a teammate is given and kept from GitHub)

Seven Electron files, 47 cases, each with a Rust test by its own words. Breaks are in `~/work/scratch/skills1/`, run
through `breaks_core.run` with a filter (`skill`, `skill_library`, `skills_from_github`); every one listed was caught
by the named test.

- **A run is handed its own skills** (`runtime/run_skills_tests.rs`, 9 cases), carried. Codex: the fake app-server
  logs what it is asked, and answers `skills/extraRoots/set` slowly, so a thread that did not wait would show first.
  Native's OpenCode 1 always runs `opencode serve`, so Electron's run and serve routes are one config per mode, with
  Approve each among them. Every native Copilot run gets the command guard's `--plugin-dir` after its argv is built.
  So "nowhere when there is none" reads: no skills plugin, only the guard's. The ACP route needs the `copilot` binary
  to build its command, and the test checks it only where one is installed (it is on this Mac). Fixed: Antigravity
  took a relative skills folder; `antigravity::command` now refuses one before looking for `agy`.
  Breaks: extraRoots not sent -> `names_the_runs_skill_folder_after_the_handshake_and_before_the_thread_starts`; a
  refusal made fatal -> `runs_the_turn_without_them_when_the_server_does_not_know_the_request`; `/**` for `/*` ->
  `allows_only_the_runs_skills_subtree_and_leaves_every_other_mode_rule_in_place`; relative accepted ->
  `adds_the_runs_folder_on_every_mode_as_an_absolute_add_dir_and_still_only_lends_a_reference_folder_to_a_read_only_run`.
- **An OpenCode run keeps the person's skill paths** (`core/src/opencode_skill_paths.rs`, 4 cases), carried. This
  was a real gap: the run's config named only Locust's folder, and OpenCode keeps only the last config's
  `skills.paths`, so the person's own paths were dropped. The reader follows OpenCode's order: global, then
  `OPENCODE_CONFIG`, then each folder from the repository root down, then `.opencode` and `OPENCODE_CONFIG_DIR`, then
  `OPENCODE_CONFIG_CONTENT`. A small JSONC reader handles comments outside strings and trailing commas (no crate).
  `with_skills` now takes the person's paths and puts them first, then the config's, then the run's folder, keeping
  `urls`. Native reads Locust's own HOME and environment, not the child `Command`'s, because `configure` points the
  child's `XDG_CONFIG_HOME` at Locust's OpenCode home. A settings file that is not JSON refuses the run before it
  starts, in Electron's sentence. One difference: native canonicalizes the work folder (`skill_project_folders`)
  where Electron uses `resolve`.
  Breaks: person's paths dropped -> `adds_to_configured_paths_on_both_routes_and_preserves_the_skill_urls`; folders
  read root-last, a later list appended, `OPENCODE_CONFIG` ignored ->
  `keeps_the_last_config_that_names_them_in_opencodes_own_order_without_changing_any_file`; `true` not honored ->
  `does_not_load_disabled_project_config_and_names_a_file_it_cannot_read`; empty strings kept ->
  `keeps_an_empty_configuration_empty_and_returns_only_string_paths`.
- **A Claude teammate gets its skills** (`core/src/skills_claude_tests.rs`, 6 cases), carried. `skills::copies_of`
  and `remove_copies` are what `native.rs` now calls when a run ends. Breaks: copies left ->
  `the_folders_skills_always_as_the_plugin_project_named_the_way_a_run_calls_them`; an empty base made ->
  `a_folder_with_no_skills_hands_over_nothing_and_leaves_nothing_behind`. Not built: Electron also clears every
  copy folder when the app starts (`clearClaudeSkillCopies`), so a crashed run's copies are left behind in native
  until that is added.
- **A skill row names its skill** (`core/src/skill_row_tests.rs`, 5 cases), carried. `signal_rail::skill_called`
  and `skill_words` are now the one place for this, used by the rail, by `tool_fold::shown_name` (the row) and by
  `thread_view::live_action` ("Using the review skill", which the live line did not say before). Bug fixed:
  `path_words` mapped a run's copy back to `.claude/skills/...` only for Electron's uuid folder. Native names its
  copies `<pid>-<nanos>` (`skills::fresh`), so its own copies were shown by their profile path. The regex now
  takes both; it was fixed there rather than in `fresh`, because one profile can hold either.
  Breaks: uuid only -> `a_skills_own_file_reads_as_the_file_it_is_a_copy_of_not_the_runs_copy`; prefix kept ->
  `reads_as_the_skill_used_without_the_prefix_locust_added`; live line says Used ->
  `the_live_line_and_the_rail_say_the_same`; tool id read as a skill name ->
  `one_with_no_name_still_reads_as_a_skill_never_as_the_tool_id`.
- **Skills kept from GitHub and popular packs** (`core/src/skill_library.rs`, 19 + 1 cases). Preview, a verified
  keep, look again, remove, redirects only to GitHub's two hosts, the rate-limit and offline sentences, and the
  popular and trending snapshots. The kept skills go to the native profile's `skill-library/skills`, which
  `sources_for_store` already hands every run, with `library.json` in Electron's own shape. The HTTP client is
  passed in (`chat_http::HttpClient`), so the tests answer for GitHub. The git blob id is a hand-written SHA-1,
  checked against `git hash-object` (`hello\n` and the empty file), because no new crate was allowed.
  Done differently: files are fetched one at a time. Electron's six lanes let a refused keep's cleanup race a file
  still being written (0.711). With one request at a time, nothing is writing when the staging folder goes.
  Breaks: SHA-1 round -> `git_blob_ids_are_gits_own`; blob not checked or staging kept ->
  `a_file_that_does_not_arrive_as_github_lists_it_keeps_nothing_at_all`; any redirect followed ->
  `follows_a_redirect_only_to_githubs_own_hosts`; links carried or mode 100755 ignored ->
  `lists_each_skill_with_its_files_the_ones_that_run_marked_and_keeps_nothing_yet`; 20 MB ceiling ->
  `a_font_bearing_skill_above_five_mb_is_kept_and_handed_to_claude_code_but_ten_mb_remains_the_ceiling`; copy rank
  inverted -> `agent_copies_choose_skills_then_claude_then_agents_then_any_without_hiding_real_name_clashes`; name
  clash across repositories -> `a_name_kept_from_one_repository_is_held_in_another_and_refused_if_asked_anyway`;
  link folder ignored -> `keeps_the_folder_the_link_named_not_a_same_named_one_elsewhere_nor_nothing_for_a_root_skill`;
  keptAt lost or the old keep not replaced -> `looking_again_shows_what_is_kept_and_keeping_again_replaces_it_with_the_new_commit`;
  rate limit unread -> `says_plainly_what_github_would_not_give`. The private check survived, because the fake answers
  a private repository with 404 as GitHub does. `a_repository_github_calls_private_is_refused_even_when_it_answers`
  holds it now, and catches the break. A link with another word where `tree` goes ->
  `refuses_what_is_not_one`. A first weak break of that check (`blob` refused alone) survived and was replaced.
  `skills-kept-from-github` stays partial, for two reasons:
  - The real client is `MacUrlSessionClient`, and NSURLSession follows a redirect itself before Locust sees it. So
    the GitHub-hosts-only rule holds for any client that hands Locust the 3xx, but not for the real one yet. It needs
    a session delegate that refuses redirects.
  - The screen has no box to paste a repository of your own.
- **The screen** (`src/ui/skills_from_github.rs`, Settings › Teammates › Skills from GitHub, 4 cases), carried. It
  draws both rows of tiles, which look and never keep (a shelf look picks every offered skill), and each tile's
  Repository link. The preview lists each skill's files that run, what is held and why, Pick by pressing, Cancel and
  Keep. Each kept pack has a row with Look for changes and a two-press Remove. Electron's cases also grep its `.tsx`
  source for strings (`look(pack.source, true)`, no `installSkillLibrary` in the tile). A Rust source has nothing to
  grep, so the test presses a tile and checks nothing is kept until Keep. The look runs off the window's thread. Tests
  never reach GitHub: without a fake, nothing is asked. Breaks: "1 file that run" ->
  `a_kept_pack_says_how_many_of_its_files_run_in_a_sentence_that_agrees`; a shelf look picking nothing, Runs line
  dropped, Repository link to the wrong page ->
  `the_popular_shelf_shows_five_packs_and_opens_the_existing_look_before_any_keep`; trending meta as popular ->
  `the_new_this_week_row_uses_the_same_tile_and_says_how_long_each_pack_has_been_climbing`; a look that also keeps ->
  `the_popular_shelf_shows_five_packs_and_opens_the_existing_look_before_any_keep`. A first try (Keep pressed from
  the tile) survived because Keep is refused while a look is out; it was replaced by that one.
- **Left:** a session delegate so the real client refuses redirects; the paste box; the startup sweep of stale skill
  copies.
