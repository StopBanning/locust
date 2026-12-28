# Rune: the pin, the kept copy, and moving the pin

The window is built on [Rune](https://github.com/anomalyco/rune), a Rust UI toolkit by the OpenCode team. It is young
(first public commit 22 Oct 2026), changes every day, and does not take pull requests. So the app pins one commit and
keeps a copy of its source.

## The pin

`Cargo.toml` takes `rune` and `rune-kit` (features `markdown` and `mermaid`) from git at
`39301f6793266450a057f270da06b048a689be96`. `Cargo.lock` also takes `rune-mermaid`, `rune-motion`, `rune-staging` and
`rune-taffy` from the same commit. All six move together.

## The kept copy

A full mirror of Rune's repository is kept on the Mac mini at `~/Archive/rune-mirror-2026-11-11/rune.git` (taken
11 Nov 2026, 178 MB; it holds the pinned commit). If Rune's repository disappears or rewrites history, the app still
builds from it:

```bash
R=~/work/scratch/rune-from-mirror
mkdir -p "$R"
git -C ~/Archive/rune-mirror-2026-11-11/rune.git archive 39301f6793266450a057f270da06b048a689be96 | tar -x -C "$R"
```

then add to `Cargo.toml`:

```toml
[patch."https://github.com/anomalyco/rune"]
rune = { path = "<R>/crates/rune" }
rune-kit = { path = "<R>/crates/rune-kit" }
rune-mermaid = { path = "<R>/crates/rune-mermaid" }
rune-motion = { path = "<R>/crates/rune-motion" }
rune-staging = { path = "<R>/crates/rune-staging" }
rune-taffy = { path = "<R>/crates/rune-taffy" }
```

Checked on 11 Nov 2026: with that patch, `cargo build --release --offline` built the app in 1 min 47 s with no network
(crates.io dependencies came from the local cargo cache).

To refresh the copy before moving the pin: `git -C ~/Archive/rune-mirror-2026-11-11/rune.git remote update`.

## The local patch

Since 23 Nov 2026 the app builds `rune`, `rune-motion`, `rune-staging` and `rune-taffy` from a copy of the pinned
commit at `vendor/rune` (repository root), through a `[patch."https://github.com/anomalyco/rune"]` table at the end of
`Cargo.toml`; rune-kit and rune-mermaid are in the copy as well (below). The original copy is in two commits,
so the patch reads on its own:

1. `Vendor Rune 39301f67 for a local patch (unpatched)`: the archive of the pinned commit, those crates and `procwatch`,
   Rune's `Cargo.lock` and `LICENSE`, its root `Cargo.toml` with the members cut to the five. Its only edit: eight
   made-up test fixtures end in `// public-guard: allow`, so this public repository's commit guard takes them.
2. The patch, two changes, each with a Rune-level test in `crates/rune/src/system_material/tests.rs`:
   - **`SystemMaterial::Sidebar`** (`system_material/mod.rs`): `NSVisualEffectView` with the `.sidebar` material (7),
     behind window, state follow-window (0). Rune had `Popover` (6, always active) and `Glass` only; Electron's Mac window
     is made with `vibrancy: 'sidebar'` and `visualEffectState: 'followWindow'` (`main/window-chrome.ts`), so the
     sidebar goes flat when the window loses focus, as Finder's does. `make_view` (`system_material/macos.rs`) now takes
     the material and state from `effect_view_settings`, so `Popover` is made exactly as before. Test:
     `the_sidebar_material_is_the_sidebar_effect_following_its_window_and_popover_stays_always_active`.
   - **`ElementInfo::material`** (`runtime/elements.rs`; filled in `elements()`, `None` for flight and link entries and
     `ElementInfo::default`): the element's `El::system_material`. Without it nothing outside Rune can see a material
     in a headless frame (it draws the element's fill as a stand-in), so no window test could fail when a
     `.system_material(...)` call is removed. Test: `element_info_names_each_elements_material_and_none_for_the_rest`.

   To get the shaders and font Rune's own lib tests read with `include_str!`/`include_bytes!` (not used by the app's
   build), 22 `.wgsl` files from `rune-fx` and `rune-light` and IBM Plex Mono with its licence from
   `themes/opencode/assets/fonts` sit at their usual paths under `vendor/rune`, with no crate around them.

Run Rune's tests in the copy with `cargo test -p rune --lib system_material` from `vendor/rune` (its own workspace). Building
them takes about 20 GB of memory, so use a large machine.

**Later changes to the copy** (each in its own commit, with its tests; `git log -- vendor/rune` lists them):
- **Anchored transient menu scrolling** (Job 208): opt-in `El::modal_scroll_anchor` lets a
  wheel reach a Rune viewport behind the menu scrim, but not through the menu surface.
  The opening input’s viewport ancestry and the real offset after scroll, not pointer coordinates
  or layout movement, decide when to dismiss (Electron ContextMenu.tsx:240–245 and
  useDismissOnOutsidePress.ts:55–72). Ordinary modals keep their wheel policy. Held by the
  mounted context-menu tests and the inline ordinary-modal test.
- **HTML source scopes** (Job 178): `rune_kit::syntax::html_source` opts FileViewer's
  Source pre into the pinned ColouredCode scopes (FileViewer.tsx:369, codeColors.ts:37,
  140–143 and shell.css:1544–1561). Tags take string ink, attributes function ink,
  assignments keyword ink and delimiters the text's foreground. Ordinary HTML fences and
  embedded code retain the existing scanner. Held by `rune-kit/tests/html_source.rs`.
- **Breakable inline change marks** (Job 175): `Span::inline_bg` reserves horizontal space at
  the range's two endpoints with zero-height boxes, without inserting text or making the range
  atomic. Font-box backgrounds follow each wrapped fragment, with the caller's corner rather than
  Rune's default four points (`DocumentChange.tsx:19–30`, `shell.css:21580–21602`).
  `tests/inline_marks.rs` holds the advance, byte ranges, corner and line height.
- **Last text baseline** (`text::line_descent`): exposes the room below a shaped line's baseline
  for the wrapped turn footer. Locust uses it to align final lines or the clipped inline-block's
  bottom (Electron `shell.css:12370–12373,15072–15097`).
- **Written prose gaps** (`Markdown::prose_paragraph_gaps`): opt-in root-paragraph spacing from
  the parser's source offsets, at the prose line height (Electron `agentText.ts:219–224,420–424`,
  `ThreadItems.tsx:589–594` and `shell.css:17152–17157`). Block keys, maps, links, selection,
  and non-prose gaps stay as they were. `prose_edges` lets the app use the same cached
  block classification at inline-math segment edges.
- **Native busy accessibility state** (`El::a11y_busy`): opt-in AccessKit busy flag and
  tree-dump state, independent of disabled, matching `TeamTemplates.tsx:54–61`.
  The mounted `template_press_waits_off_frame_and_its_refusal_stays_in_section`
  verifies it before, during and after an actual save request.

- A canvas can paint multiple independently cycled polygon fills on one existing presentation loop, keeping painter order and the held/rebased clock without a layout node for every fill.

- **Paint-only frame deadlines** (`Tx::paint_after`, `Tx::poll_for_data`): frame-clock writers
  can update Live paint without treating each step as an inbox or storage wake. The ordinary
  data timers and AppHandle wake still poll, and a hidden surface drops paint deadlines.
  Locust's mounted running-row and live-orb tests count both lanes separately.


- `El::current_page` opts a navigation control into AccessKit's `AriaCurrent::Page` property and clears the
  property when the page is no longer current. This changes no rendering or focus; the real Team pill test
  asserts it in the mounted accessibility tree (Sidebar.tsx:1313).

- `El::secondary_text_span` opts only selected glyph ranges into secondary press, without creating a link,
  a keyboard stop, primary click paint, or changing drag selection. Rune Kit's
  `Markdown::on_inline_code_secondary` opts individual inline code spans into it. Held through
  `tests/rune_inline_code_secondary.rs` and the mounted reply file menu.
  `El::secondary_text_span_with_help` can also expose a tooltip over that glyph range.
  Rune Kit's `Markdown::passive_links` combines it with a relative span style and no primary link or Tab stop.
  The Gemini reply fixture checks the local path label and keeps web links interactive.

- `Span::tracking` changes a text range's horizontal advance without changing its font or line metrics.
  Rune Kit uses this for inline-code padding, so a padded chip cannot raise a wrapped list's leading.
  Held by the mounted Gemini inline-code list.

- Code inside emphasised words stays upright (`flatten_spans`). Rune Kit's unwrapped reply
  tables keep the first text baseline since inline chips no longer raise it.
  The reply highlight hook can opt into shell arguments as string tokens; the normal scanner
  default is unchanged. The mounted Gemini fixture checks those reply choices.

- `El::menu_popup` opts a control into AccessKit’s menu-popup property, independently of its expanded state. The Room task action test exercises the property through the mounted button.
- Rune-kit keeps the most recently shown closed diagram artwork (64 entries; source, colours, hover and font generation are part of the key). Live diagrams continue through Rune's streaming layout. Verified through the mounted reply in `src/diagram_drawn_tests.rs`.
- The runtime keeps a separate ambient epoch per window. Blur and loss of drawable visibility hold both the scrubbable and wall-clock loop samples, not merely their wake deadlines; returning rebases the clocks instead of jumping ahead. Data commits and input timers still run. Verified through the real root in `src/face_window_presence_tests.rs`.
- `LoopSpec::vertical_cycle` moves a wrapper and its hit region by eased/stepped keyframe fractions of its height without moving layout. It shares its surface’s frame cadence instead of creating a second timer. The subtle working teammate and the puppet use Electron's stepped lift (shell.css:5466–5500), pinned by `src/look/teammate_bot_markup_tests.rs` and `src/look/puppets_tests.rs`.
- Periodic loops opt in to visible non-key windows with `LoopSpec::while_unfocused`; Boot alone uses it. Hidden windows and reduced motion remain quiet. Held in `tests/rune_unfocused_loading_loop.rs`.

- `El::first_line_that_fits` opts a plain label into fitting its authored text and ordered shorter forms to the
  space left by its siblings, before paint. The row reflows to the selected text, widening retries the complete text,
  and the optional whole-sentence tooltip is shown only when the selected words differ. No additional frame is
  scheduled. Locust uses it for Electron's steps line; covered in `tests/rune_first_line_that_fits.rs`.
- `App::on_close_request` lets desktop apps handle an individual window close before its cleanup runs, without intercepting an app quit. Locust uses it to ask or send its Mac window to the existing AppKit tray. The transaction and bypass are covered in `window/lifecycle.rs`.
- `App::on_open_url_at` keeps the original monotonic arrival time through the native URL queue. The old hook still receives only the URL. Covered by `open_url/incoming_tests.rs` and consumed by Locust's one-minute link inbox. A dev-only fixture drives the same isolated incoming inbox and App builder callback without an OS event loop.
- `Cx::focus_on_activation_keys` opts a view into the web's keyboard focus visibility also on plain Enter, Space and Escape, without changing Rune's default. Locust's window uses this for Electron's inputModality.ts:12–28; covered in `tests/rune_focus_activation_keys.rs` and through the application window.
- `El::arrow_list` moves keyboard focus up and down among marked rows without collapsing their individual Tab stops. Covered in `tests/rune_arrow_list.rs`.
- An inline modal starts on one of its own controls, even when a separate pane has a positive Tab order. Covered in `tests/rune_modal_focus.rs` and by the app’s live-plan Escape check.
- `ScrollBarStyle::scroll_overlay` paints a transparent track and an inset thumb, shown by scrolling and held by hover over the visible thumb. Settings and the conversation use it; `tests/rune_content_scrollbar.rs` checks the virtual-clock hold and fade.
- `El::wheel_soft_stop` lets a vertical reading pane glide onto the edge when a wheel delta crosses it. It leaves in-range wheel deltas, programmatic scroll, touch and reduced motion alone. Tested by `tests/rune_content_scrollbar.rs`.
- A bottom scroll releases only the scroll anchor in its own pane. A press can keep its sidebar row in place while sending the conversation to the end. Covered in `tests/rune_scroll_keep.rs`.
- `LoopSpec::shifted_cycle` shares an eased keyframe curve between opacity and a vertical shift in points, with optional delay and a still pose under reduced motion. Jump to Bottom uses it for Electron's bobbing dots. Tested by `tests/rune_shifted_cycle.rs`.
- Consent that a focus loss withdraws can opt into `El::on_focus_change_before_next_input`. It delivers that
  focus notification before another queued input is sent, without moving other controls' focus notifications.
  Your account uses it; `tests/rune_focus_before_next_input.rs` covers two presses in one frame.
- `Latest::sibling` creates an independent background request that wakes the same window. Saved approvals uses it to wait for a store change without blocking the frame. Tested by `tests/rune_latest_sibling.rs`.
- `El::auto_scrollbar_lane` reserves a non-overlay vertical scrollbar’s width only while its content overflows, and reflows it before the frame is drawn. Settings uses it for Electron’s nav and pane. Tested by `tests/rune_auto_scrollbar_lane.rs`.
- Pass the pointer click count to press handlers (zero for key and accessibility activation). This lets a destructive confirmation ignore the second click of one double-click, as in Electron.
- `El::flex_basis(points)` makes a growing, shrinkable child wrap at its CSS flex basis instead of at zero. Chat Apps uses it for the 220pt token and Telegram side columns. Tested by `tests/rune_flex_basis.rs`.
- `Tx::copy_with_status` reports the clipboard worker’s write outcome without reading what was already there. Chat Apps says “Copied” only after this write succeeds. Tested by `tests/rune_clipboard_write_status.rs`.
- `El::focus_within_motion(curve)` is the curve a `focus_within_ring` and `focus_within_glow` come in on when focus enters the box and go out on when it leaves (a `focus-within` track per element); without it, under Reduce Motion, and when focus arrives before the box has drawn (a field focused as it mounts, as CSS runs no transition on an element's first style), they land at once. `look::controls::composer_box` uses it so the message box's rim fades over `--lc-motion-hover` as Electron's box-shadow transition does (Big Brother M14). Tested by `tests/rune_focus_within_motion.rs`.
- `El::press_motion(release)` is the curve the press overlay (`El::press`) and the press scale (`El::press_scale`) go back to rest on; the press still lands on the down, and without it Rune keeps its own springs. `look::press` uses it so the quiet controls' pressed state lets go over `--lc-motion-press` (Big Brother M1). A press whose colour is dropped while it is held (the model chip drops its press colour once the pointer leaves) still goes back to rest, on that curve when the element keeps it, rather than staying pressed. Tested by `tests/rune_press_motion.rs`.
- `HelpLook::fade_in(seconds, easing)` fades a tooltip the view draws in its own look (`Cx::help_look`) in from the moment its delay is due, as a web tooltip's `opacity` transition does; `build` asks for frames only while it fades, and `Runtime::help_tooltip_opacity` reads how far in it is. Without it a tooltip shows whole at once, as before. `look::tooltip` uses it for the window's 100 ms fade (Big Brother M6). Tested by `tests/rune_help_fade.rs`.
- `Property::BandPeak` and `El::text_gradient_band_live(peak, half_width, ink, overlay)` bind a text band's peak to a `Live<f32>`: the latch writes it into the scene (`P_BAND_PEAK`) and `paint/content.rs` reads it in place of the band's built peak, so a moving band repaints with no rebuild of the view. Locust's working shimmer uses it (perf pass, 11 Dec: the band's 20 steps a second rebuilt the whole window). Tested by the app's `working_shimmer_tests::moving_the_peaks_repaints_the_band_with_no_rebuild` and `band_steps_window_tests`.

- `El::max_w_frac` caps a child by the parent’s content width without turning the child’s natural width into a fixed percentage. The conversation header uses it for Electron’s 60% title cap; `apps/native/tests/rune_fractional_max_width.rs` covers two widths.
- `9e0ada3bf` (26 Nov): a window behind another app's asks for no frames for its loops.
- `c3451d29a` (26 Nov): a running turn still moves in a window that shows behind another app's.
- `b714ce6d3` (27 Nov, Hover 1 row 1): the pointing hand on everything pressable.
- `fb24da5db` (27 Nov, Hover 1 row 2): `El::hover_border`, a border that lights on hover as CSS `:hover` sets it, and
  `f69749df7`: reaching or leaving an element whose only hover look is its border asks for a frame.
- `1371591d1` (27 Nov): a focused window stops re-triangulating unchanged outlines and re-checking a row's owner path.
- `56bf9b4cd` (27 Nov, Speed 2 row 1): a moving face moves with no rebuild.

- rune-kit, 29 Nov (Type 1): copied in unchanged at the pin (`b21daf760`) and added to the `[patch]` table (`bc0a35683`), so the
  Markdown renderer is built from `vendor/rune/crates/rune-kit` too. Then one
  change on top (`ac8af631a`): `MarkdownStyle::block_flow` and `list_font`, so a reply's blocks sit 8 apart as Electron's
  body sets them and a list item keeps the body size. Additive like the rest; to drop it, remove the copy and its patch line
  and go back to rune-kit's own margins.

- rune-mermaid: copied byte-for-byte from `crates/rune-mermaid` at the same pin; the local patch and rune-kit
  both use that copy. Its MIT terms still come from `vendor/rune/LICENSE`, identical to the upstream root licence.
  The app licence generator uses Cargo’s linked package list and reads those shared terms, as it does for rune-kit.

- Reply look follow-up (29 Nov): optional fenced code cards and unwrapped table scrollers,
  opt-in prose line breaks in the saved and streaming parser, flex gaps for all outer Markdown
  blocks, and separate list marker and small-heading styles. Rune's no-wrap and balanced-heading
  modes are opt-in. Locust exercises them through the mounted window; other Markdown readers
  keep their defaults.
  Its lane check added one read-only getter, `MarkdownStyle::header_weight_drawn`, so a test can
  hold the table header's weight to Electron's `th { font-weight: 500 }` (a sub-point width change
  the drawn window rounds away).

- Composer outlines use opt-in hover and focus-within paint. The hover ring takes no layout
  space, and a separate glow sits behind the focused edge. Existing outlines keep their behavior.

- Job 74: opt-in `TextEdit::html_input_max_length` for the Electron 44.7 plain input's
  UTF-16 insertion and selection behavior. `TextEdit::max_utf16` keeps its existing budget.
  Tested through Locust Native's `rune_html_input_max_length` integration target.

- Job 74: `El::shrink_weight` passes a numeric CSS shrink factor to Taffy without changing
  the existing `shrink()` weight. Tested in Locust Native's `rune_flex_shrink_weight`.

- Job 74: vertical textarea grip, measured against Chromium 152's native used-size behavior.
  A mounted editor keeps the height independently of its text or focus. Verified through
  Locust Native's rune_vertical_textarea integration target.

- Job 74: opt-in CSS pretty breaking for plain paragraphs, separate from balanced headings.
  The fitting candidates are Parley's own Unicode breaks; the non-justified score and final
  four-line window are Chromium 152's. The same shaping is shared, not the line-break cache key.
  Tested through Locust Native's `rune_pretty_wrap` integration and the actual setup card.

- Job 74: `El::items_baseline` passes the laid-out first text baseline (with its border
  and padding) to Taffy. Nested rows keep that baseline, decoration stays out of it,
  and ordinary centering is unchanged. Gates through Locust Native's `rune_text_baseline`.

- Job 74: horizontal linear paint clipped at the actual glyph mask, as a replacement
  fill or as a second paint over the label. It shapes the text once and preserves the
  ordinary precompiled shader for other frames. Per-fragment CPU/GPU layout and pixel
  behaviour are checked through Locust Native's glyph gradient tests.

- Job 74, effort slider: `El::liquid_move` paints an opt-in rounded control surface. The selected position stays in
  layout while the surface follows a substepped spring, deforms along its horizontal velocity, filters its source mask
  through Gaussian blur and alpha contrast, then casts shadows from that filtered boundary. The paint uses Rune's
  streaming raster atlas, not a second thumb or a shader change for other controls. Exercised in
  `apps/native/tests/rune_liquid_surface.rs` without building Rune's own unit suite.

- Job 74, effort slider: `El::layout_motion` lets a box take a fixed CSS tween without
  changing its descendants' motion, its paints, or how explicit transaction curves work.
  Tested against a real window's reported box in `tests/rune_layout_curve.rs`.

- Send metal (4 Dec): `El::on_focus_change`, told `true` when focus moves onto the element or into its subtree and
  `false` when it leaves, as React's `onFocus`/`onBlur` bubble. Queued from `set_focus` as `Action::FocusChange`, only
  for nodes that carry the handler; nothing else changes. Locust uses it so Tab onto Send wakes the baked metal as
  MetalSend's `awake = hover || focused` does (`keyboard_focus_on_send_wakes_the_metal`).

- An optional affirmative label on a folder chooser (`FileDialogOptions::accept_label`), rather than replacing the OS
  dialog when the app needs a different verb. Other chooser kinds keep their existing defaults. The same window-owned
  chooser reads it on Linux (XDG FileChooser `accept_label`), macOS (the parent sheet's `NSOpenPanel.setPrompt`), and
  Windows (`IFileOpenDialog.SetOkButtonLabel` and the owning HWND). Headless requests record `acceptLabel`. Settings
  uses Electron’s "Work here" (`tests/rune_folder_dialog_accept_label.rs` and `project_folder_settings_tests.rs`).

- A Settings receipt can now draw sentence case without changing its source text or accessible name. The Own copies
  tag uses it; `tests/rune_text_sentence_case.rs` checks both the rendered measure and the authored words.

- rune-kit Markdown, reply type (7 Dec, Big Brother rows 43 and 46): `MarkdownStyle::inline_code_text` and
  `inline_code_ring` give inline code its own ink and a border inside its chip (an `El::span_ring` per code span, as
  `.lc-code--inline`'s `border: 1px solid` draws); `inline_code_span_drawn` and `inline_code_ring_drawn` read them back,
  and the renderer draws code through the first, so a test can hold both to shell.css. `list_bullet_dot` draws a
  bulleted list's marker as a round dot of a given size and lift above the item's baseline, as Chromium paints
  `list-style: disc`, instead of the font's • glyph. All opt-in; held by `src/ui/reply_type_tests.rs`.

- A backdrop blur now replaces what is behind it inside its shape, as CSS `backdrop-filter` does, instead of laying the
  blur over the sharp backdrop (`backdrop_composite.wgsl` `fs_cover`, then `fs`; two draws per record in
  `render/backdrop_blur.rs`). Over an opaque ground the two agree. Over a see-through one (a Mac window whose ground is a
  native material, the Liquid look) the blurred backdrop is itself partly clear, and the sharp text showed through
  every frosted menu (18 Dec). `tests/backdrop_blur.rs` `over_a_see_through_ground_the_blur_replaces_what_is_behind`.
- `Tx::settles` reads whether a change asked `Tx::settle`, so the app's tests can hold which handlers open a screen with
  no fade (`src/ui/a_conversation_opens_at_once_tests.rs`, `switch_work_tests.rs`).

The two notes below were written for the first
two; the later ones are additive in the same way.

**To offer it upstream:** both changes are additive; the diff of the second commit under `vendor/rune`, without the
"Locust patch" doc lines, is the whole proposal. **To drop it:** when the pin moves to a Rune that has a sidebar
material and a way to read an element's material headless, delete `vendor/rune` and the `[patch]` table, switch
`window_glass.rs` to Rune's names, and keep the window tests in `src/ui/window_glass_tests.rs` passing. Moving the pin
while the patch is on means re-taking the copy from the new commit and re-applying the second commit's diff.
- Rows out of sight: a row nothing can show is placed without the long walk (`runtime/paint/unseen.rs`), and between two
  pictures of one commit whole runs of such rows keep what the last picture wrote, until a node in or above them moves
  (`runtime/paint/still_runs.rs`, `Scene::take_moved`). `RUNE_UNSEEN_ROAD=check` (debug builds) draws both ways and
  compares. Tests: `vendor/rune/crates/rune/tests/unseen_rows.rs`.

## Moving the pin

Move it on purpose, in its own commit, never alongside a feature.

1. Refresh the mirror, then read Rune's log from the old commit to the new one (`git log --oneline OLD..NEW` in the
   mirror). Note anything touching text input, IME, scrolling, images, `rune-kit` components, Markdown or Mermaid.
2. Change the `rev` in both lines of `Cargo.toml`, then `cargo update -p rune -p rune-kit`.
3. `cargo build --release` with no new warnings, and every test passing on GitHub.
4. Render the scenes headless and compare them with the last ones, at least `home`, `home-light`, `approval`,
   `approval-light`, `thread-rich-open`, `settings` and the composer scenes:
   `locust-native --snap out.png --scene <name> --size 1200x800 --scale 1`.
5. Use the window for a few minutes: type in the composer (including an accented character), scroll a long thread,
   open a menu, resize the window.
6. Write the old and new commit and what was checked in the commit message, and update the commit named above.
- `thread-fonts` (feature, on through the window's `tooling` feature, so in test builds only): a thread that makes its own window measures with that window's fonts and families from then on (`text/measure.rs` `note_fonts`), as a `with_families` guard does for one test. A test process runs many windows on many threads at once, and without it one test's window switched what another measured: the Mac CI job's font race of 7 Dec. App builds are unchanged: every window shares the main thread, and one switch still moves every thread. Tested by `tests/rune_thread_fonts.rs`.

- Liquid floating surfaces can opt in to a saturation multiplier on the existing
  per-element backdrop blur. Standard blur leaves saturation untouched.
- A frame blurs up to 24 surfaces, not 4 (`render/backdrop_blur.rs` `MAX_BACKDROP_BLURS`). They are counted in paint
  order, so past the limit it was the topmost, the dialog or menu in hand, that lost its frost. 24 counts every float
  with a place of its own over one conversation, so it is a ceiling, not a usual sight: eight of the thread's own
  (message box, find bar, way down, ask about a selection, plan card, status strip, commit form, and the menu of the one
  panel beside it), six on the message box (`/` or `@`, model, mode, direct or compare, folder, context), five over the
  window (the card under the pointer, the rail's card, the source list, the row menu and its list), a dialog's three
  (its dim, itself, a list in it) and the palette's two. The room for them is 48 KB of uniform buffer instead of 8,
  taken once with the first blur; the per-frame scratch is now sized by the blurs drawn. Tested by
  `tests/backdrop_blur.rs` `bars_past_the_cap_draw_only_their_fill` and the app's `what_floats_together_is_all_frosted`.
- An embedded `MaterialImage` may back native macOS Glass views. Its image view
  sits below the system material slots in their window transaction and is
  removed when the last glass image request goes away. Other platforms still
  draw the material's ordinary fallback fill. This is linked into the app; no
  Electron-style Node addon or external drive backdrop is required.

- WorkingSpark uses an opt-in stepped opacity loop: Rune wakes on wall-clock slot boundaries, not a rate measured from the last paint. The existing continuous opacity cycles keep their pacing.

**Nested reply markers (Job 169).** The Markdown style opt-in `browser_nested_bullets` keeps the outer disc but draws a
hollow circle on the next level and a filled square thereafter, following Chromium's defaults on Electron's nested
`<ul>`s (`ThreadItems.tsx:385–407`, `shell.css:16327–16343,19224–19227`). The existing dot's diameter, baseline and ink
still apply; only the reply opts in. Numbered lists and other consumers are unchanged.

**Reply code chip height (Job 169).** The Markdown `inline_code_font_box` style and span's vertical font-box padding
are opt-in paint only: inline code in Native replies follows Electron's mono ascent/descent plus vertical padding and
border (`shell.css:1861–1869,16313–16320`), including beside inline math. Default span decorations still use cap height
and none of these values affect the text line's own metrics.

**Primary control transform (Job 170).** `El::press_transition` opts into separate pointer-down and release curves.
The primary button uses CSS `transform var(--lc-motion-press) var(--lc-ease)` in both directions
(`shell.css:11327–11336`, `tokens.css:599–602`). Existing `press_motion` still lands on down and only eases out;
controls without either opt-in retain Rune's existing default.

- **Presentational text:** a text element explicitly marked both `role("presentation")` and `a11y_hidden()` still shapes
  and paints its glyphs at the normal advance, but its content is not emitted as words in element inspection. This is
  how the live register's two CSS-generated separators (Electron `shell.css:10162–10175`) stay in paint without
  becoming DOM text; a normal label or an accessibility-hidden ordinary text does not change.
- **Clipped canvas playback:** opt-in `El::on_intersection` reports the first sample and changes against the window and ancestor paint clips, including partial intersections. It leaves the existing half-visible `on_visible` rule intact. Locust binds the thread’s orb beat to this observer, as Electron’s `Orb.tsx:231–243` does.
- Command palette entry uses an opt-in `Transition::entry_curve` through Rune's presence track so
  Electron's fixed 160/200 ms CSS easing can run without changing existing spring-driven dialogs
  or leaving an exit frame (shell.css:10670–10690,13268–13285).
- **Long words in a paragraph field (22 Dec):** `text_input` breaks a word too long for its line, as Chromium's own sheet
  does in every `<textarea>`; it ran past the field and its end could not be seen. Ordinary words still break at spaces,
  and `single_line` fields still scroll sideways. Test: `multi_line_input_breaks_a_word_too_long_for_its_line`.

### Flowchart label spans

The local `rune-mermaid` patch reads bold, italic and code only in closed backtick
strings in flowchart labels. It passes Rune's spans to the same text measurement
and paint path, before sizing node outlines and placing edge labels and groups.
It does not interpret HTML or add link actions, and other diagram labels keep
their plain-text path. No dependency or licence changes.

- `rune::DRAWN_LAYER_Z`: the `zPosition` the window's drawing gets once the window has a system material, as a public
  constant. A native view meant to be seen over the drawing (Locust's web views) puts its own layer above it; being the
  later subview is not enough. Held by `src/ui/page_card_ui_tests.rs`.

- `pixels::fit_in`: a picture with `SurfaceFit::Fit` in a box less than a device pixel wide or high fills the box. It
  asked for a size between 1 and less than 1, which panics, and closed Code Buddy as a helper shrank away (28 Dec).
  Held by `a_picture_fits_a_box_smaller_than_a_pixel` and `src/the_buddy_lives_through_a_long_night_tests.rs`.
