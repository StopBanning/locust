# Picture tests: an approved screen keeps its look (Shots 1, 26 Nov 2026)

Branch `exec/native-shots-1`. Why: on 26 Nov the owner drove the Rust port beside Electron and found screens that every
test called "carried" but that looked wrong. Behaviour is locked by tests; the look was not. Now a screen approved by
eye keeps its render as a reference picture, and a picture test fails when that render changes unasked.

## What runs

`src/picture_tests.rs`, in the `locust-native` binary's own tests (`cargo nextest run -p locust-native picture_tests`;
every full nextest run includes them). Each locked scene is rendered **in-process**, through the same
`rune::tooling::headless` path `locust-native --scene NAME --snap out.png` takes, by `picture_render` in `src/main.rs`
(right after `main`), and compared with `pictures/NAME.png`.

The hook builds the same `App` as `main`: setup, poll, keys, fonts, 1215x800, `HEADLESS` on, and the default code font.
The window's glass options, glyph smoothing and frame come from `main_window_look`, which `main` and the hook now both
call. A copy of those three lines in the hook broke two existing tests, which hold `main.rs` to exactly one smoothing
line (`type_tests`) and two `.chrome(WINDOW_CHROME)` (`mac_frame_tests`). Sharing them keeps the counts and means the
hook cannot drift on them; `the_app_window_and_the_picture_render_take_their_look_from_one_place` holds `main()` and the
hook to building their `App` inside `main_window_look`. A look option set on `main`'s `App` anywhere else is **not**
seen by the picture tests (they never run `main`): put it in `main_window_look`.

The hook (`src/main.rs`, after `main`): `main_window_look` (5 lines) and `picture_render` (18 lines), plus
`main_window_look(` around `main`'s own `App::new(AppSpec {` and the `.maximized(..)` line that now closes it.

Locked (10): `settings`, `settings-light`, `people`, `people-light`, `thread-rich`, `thread-rich-light`, `empty`,
`empty-light`, `context-menu`, and `context-menu-light`. Rendered at `--at 1 --scale 1`: one second in, at 1x.
The two Context menu scenes hold a finished Claude turn and its synthetic `/context` reading.
`context-menu-compact` is available for review but is not pinned: Electron has no Auto-compact dropdown twin.
2x would be ~4x that, and 1x still shows a few pixels' move or a recoloured label.

**The time is checked, not left to the pixels.** Each render reads its own snap time back from its `--tree` dump (`t`),
and `check` fails a render not taken at `AT` before comparing a pixel. The pixels could not tell: in-process, every
locked scene is already settled at frame 0 except the title bar's green working dot (6x6 at 1126,16), which pulses on
Rune's frame clock (opacity 0.35 at 0 s, 0.84 at 1 s), plus a second pulse in `thread-rich`. That is 32 pixels
(96 in `thread-rich`), under the 0.02% share, so a render at 0 passed all eight picture tests (row 1's break run,
27 Nov). `a_render_is_taken_at_the_locked_time_and_one_at_zero_fails` shows both halves.

## Approving a render

1. Build the release binary: `python3 scripts/gentle-cargo.py build --release`.
2. Render the scene and look at it, e.g. `python3 scripts/isolated-test-runner.py <target>/release/locust-native --scene
   people --snap /tmp/people.png --at 1 --scale 1`. When a test failed, it already left `pictures/NAME.new.png` (the
   new render) and `pictures/NAME.diff.png` (the reference dimmed, changed pixels in magenta) to look at.
3. If it is right: `scripts/picture-lock.sh people` (several names at once are fine). That re-renders into
   `pictures/people.png` at the tests' `--at 1 --scale 1`, and removes the `.new` and `.diff` files. Commit the PNG
   with the change that moved it. It refuses (exit 2, nothing drawn) any name that is not a `LOCKED` line; an
   `UNLOCKED` key such as `settings-meta`, or a prefix such as `sett`, is not one. Two tests run the real script in a
   scratch copy of the tree with a stand-in runner, so they never touch `pictures/`.

The test never writes a reference; only the lock script does, and only for scenes in `LOCKED`. To lock a new scene,
add it to `LOCKED` with a test that calls `holds("name")`, then lock it. `every_locked_scene_has_a_test_and_an_approved_picture`
fails until both exist.

The lock script renders through `scripts/isolated-test-runner.py`: the empty HOME and data folders every test gets.
That is not optional. With the real HOME, `Store::local()` seeds `teammates.json` from this Mac's Electron folder. Its
settings say `codeFont: "paper"`, so a plain `--snap` drew every mono line (model names, chips, the RECENT and RUNS
labels) in Paper Mono, not the default Geist Mono. The first references were drawn that way, and every scene failed
against them by 0.3-0.6%. **Any `--snap` run with the real HOME shows the owner's own code font, not the default.**

## The tolerance

A pixel counts as changed when its red, green or blue moves by more than **8 levels** (of 255). A scene fails when more
than **0.02%** of its compared pixels changed (~190 of 1215x800).

Why: anti-aliasing noise moves an edge pixel by a few levels, so 8 lets it through. Any real recolour moves every pixel
it covers by more. The 0.02% share lets a few strays through, but not a moved, recoloured or missing element; one short
label already covers several hundred pixels. In practice, renders of the same scene matched within 1 level outside the
unlocked elements below.

**One element is left out of the comparison** (`UNLOCKED`). Its rectangle is read from the render's own `--tree`
by element key, so it follows the element if the layout moves it. The left-out area may be at most 2.5% of the picture
(`left_out_too_much`); it is ~1.6%.
- `settings-meta`, the Settings header's "Locust 0.883.0 · local only". It names the version, which every release
  bumps. A debug build (the tests) also adds " · development build" (`cfg!(debug_assertions)`, settings_panel.rs),
  which the release-drawn references never show. The element grows across the header, so its rectangle is the strip
  from after "Settings" to Close (832x19).

The sidebar's working row ("Review the native preview", `conversation-title-sample-2`) was left out too until 27 Nov:
every locked scene is built on the team fixture, whose Argon is working, so this title shimmers, and the band ran on
the wall clock (an `Instant` started at the first shimmer drawn). Where it stood in a snap depended on how fast the
machine drew the 60 frames before it (two runs of one release binary moved ~500 pixels of it by up to 134 levels). The
band now takes its time from the window's clock, `poll`'s `now` (`State::frame_clock`, `working_shimmer::title`). A
scene's view is built only when its state changes, so a snap draws the band where the window's clock stood at the last
build, the same on every run, and the title is compared (harden-1;
`the_working_title_is_compared_and_two_renders_draw_its_band_alike`). A real window builds its view every 50 ms while a
row works, so there the band moves.

## How long it takes

After the build, the 27 tests in `picture_tests` take ~2-4 s under nextest (27 Nov: 1.6-3.4 s; one in-process
debug render is 0.4-1.9 s). They add nothing to the build beyond one more test module. Approving is one release-binary
render per scene, about a second each.

## Scenes not locked, and why

Every one of the 134 scenes (`--list-scenes`) was rendered twice by the release binary under the isolated runner and
compared under the rule above (26 Nov):
- **116 differ only in the shimmering working title** (the box at 49-157 x 323-333). With `UNLOCKED`, they could be
  locked as they are.
- **`reviews-live`** also differs elsewhere: 700 pixels in 49-374 x 229-546, up to 202 levels (a live review's own
  motion). Not lockable until that is on the frame clock too.
- **18 were byte-identical**, most only because the run reached the snap before the band entered the title. The
  `quick-*` Quick Ask scenes, `kit` and `icons` have no working row at all.
- **`--at 0` is not usable for any scene.** With the release binary, frame 0 differed from itself across runs (top
  bar and content still loading: 150-660 pixels) and from the settled frame. In-process it differs from the settled
  frame only by the pulsing working dot (above), which is why the time is checked directly.

The first eight were the ones the brief named. More are a `LOCKED` line, a test and a lock away.

## Breaks (mut6)

Each break was applied alone, the tests run, and the file put back (`~/work/scratch/mut6.py`, 27 Nov). Every one below
was caught by a failing test, not by a failed build.

**Row 3: the look itself.** Each is caught by the picture tests:
- (a) A colour token: `look::tokens` reads `--lc-text-faint` where `--lc-text-muted` is asked for (`src/look/mod.rs`).
  Caught by all eight picture tests (and `look::tests`' palette check).
- (b) An element removed: the team fixture keeps only its first two teammates (`.take(2)` in `src/ui/scenes.rs`).
  Caught by all eight.
- (c) Spacing: a row's gap 9 to 12 px (`src/look/controls.rs`, line 291), caught by all eight; a switch's padding
  2 to 4 px (`controls::switch`), caught by `settings` and `settings-light`, the two locked screens with switches.
- The harness's own tolerance raised to accept everything: `MAX_CHANGED_SHARE` 1.0, caught by `a_recoloured_label_fails`,
  `a_moved_element_fails`, `a_missing_element_fails` and the failure-path test; `CHANNEL_TOLERANCE` 255, caught by
  those and five more.

6 of 6 caught. Rows 1 and 2:
- **Row 1, the harness:** 14 breaks, 13 caught at first. The survivor rendered at `--at 0` and passed every picture
  test (see "The time is checked" above). After the fix, it and four more were run: rendering at 0 (both in `check`
  and in the render's arguments), the time check bypassed, its call in `check_at` removed, and `main()`'s window
  built outside `main_window_look`. 5 of 5 caught.
- **Row 2, the lock script:** a time of 0, a scale of 2, the old loose `LOCKED` grep, a prefix-matching grep, a refused
  name that does not exit, the isolated runner bypassed, the `.new`/`.diff` files left behind. 7 of 7 caught.

## The element compare: Rust against Electron (parity harness, 2 Dec 2026)

The pinned pictures above hold Rust to **Rust**: a pin stops drift from the day it was locked, but it never proved the
look matched Electron, and every re-pin quietly accepts whatever Rust now draws. The share of differing pixels between
the two renderers cannot judge parity either: dark pairs sit at 28-30% and light ones at 11-16% whatever is fixed (the
sidebar's vibrancy, the title bar, every line under one offset). So Rust against Electron is judged element by element,
anchored on the words both show (Big Brother's parity review, 2 Dec).

**What runs.** `node scripts/electron-refs.mjs` (Mac, offscreen; `--rust-bin` the release binary) now also writes, per
full-window scene, the Rust `--tree` (`SHEETS/rust/NAME.tree.json`), the Electron page's own elements
(`SHEETS/electron/NAME.dom.json`: words, the box of the words, text colour, the ground behind them, alignment, and the
`KEYED` elements with no words such as the send button) and the compare (`SHEETS/compare/NAME.mismatches.tsv` and
`.json`, by `scripts/parity-compare.mjs`). The sheets stay, as pictures for eyes; the pixel share is printed, never
ranked.

**One referee.** Every Electron render, crop and dump is drawn from apps/desktop at `3f8b2e0b2` (`REFEREE` in
electron-refs.mjs and parity-compare.mjs), from a `git archive` of that commit, never from this checkout's apps/desktop.
A dump or result from another commit is refused. Bumping the referee is its own change: rerun everything with it.

**Matching.** Words that appear once on each side pair wherever they are; repeated words pair within a region (title,
sidebar, foot, header, Settings navigation, content, composer), and when they are split across regions differently on the two sides the
result is `ambiguous`, never a guess. A leftover on each side at the same spot (once the region's shift is taken out) is
one `words` mismatch. Kinds: `missing` (Electron only), `extra` (Rust only), `words`, `ambiguous`, `moved`, `resized`,
`text-colour`, `ground`, `fill`, `shifted`, `stepped`. Words that differ only in their numbers are marked `fixture`: the made-up
states differ. Elements with no words are matched by `KEYED` (Rust key -> CSS selector) or by their label (round 2,
below).

**Round 2 (2 Dec, Big Brother's harness review, fixes 1-7):**
- **Shifts, not cascades.** Each region's matched elements (words, keyed, labelled) give a median offset. An axis of it
  beyond 2 px, in a region with at least 3 matched elements, is one `shifted` item (`region:NAME`), and every pair in the
  region is measured after it. Under 3, a median is no shift: one moved element would drag the other.
- **Steps, not cascades.** A persistent offset starting partway through a region is one `stepped` item
  (`region:NAME from LABEL`). The suffix must agree within the region's position tolerance, and at least three
  matched elements must move beyond that tolerance on the stepped axis. Only the suffix is measured after the step.
  Settings navigation is a separate region from the scrolling page, so navigation labels cannot split a page's step.
  Several labels on just one control row are not a step down the region.
- **Stable holders for fixture words.** The footer's agent count and the permission chip are identifiable even
  when their words differ. The compare measures the holder's words, position and ink separately, so fixing the
  fixture cannot make an already visible offset or colour suddenly count as a new mismatch.
- **Signed ratchet.** A residual (`moved`, `resized`) passes within 2 px of the base's or of zero; a `shifted` or `stepped` passes when
  each axis is no farther from zero than the base's and has not flipped sign. Fixing a 30 px source is one item gone.
- **The base register is required.** `--base-register TSV`, `--base-ref REF`, or with neither the register at
  `git merge-base HEAD stopbanning/exec/native-engine`. No base found is exit 2; never HEAD's own rows.
- **Region-scoped rows.** `region:NAME/<glob>` approves a subject inside one region only. `region:NAME` alone approves
  every mismatch of its kinds in the region: wide, so prefer the scoped form.
- **No-words elements by label.** A Rust element with a `label`, no words of its own and none under it, against an
  Electron element with that aria-label (or title) and no words: `label:LABEL`, compared by box and ground. A ring
  Electron draws on one (border, outline, spread shadow) is `ring:LABEL`. Rune's `tree_json` includes
  `ElementInfo.border` and its width, so the compare checks each ring's colour (the region's colour tolerance)
  and stroke width (within 0.25 px). A legacy dump without those fields still explains why a ring cannot be seen.
  A ring drawn on a different node, or by a mechanism other than a Rune border, can still be unmatched.
- **Grounds masked only where Electron fell back.** The dump says per element whether the page drew its ground
  (`groundFallback`) and which translucent layers it drew over the fallback (`groundLayers`, with the element). In the
  title bar, sidebar and foot the ground is compared where the page drew one (an opaque row fill as it is, a translucent
  one over the Rust region's ground), and masked only where it fell back with nothing but the region's own wash
  (`.lc-sidebar` `#1313156b` dark, `#f6f4f275` light). The selected conversation row and the selected face are compared.
- **Dead rows warn.** The compare, electron-refs.mjs and the ratchet print a WARNING per register row that approves
  nothing in the scenes run (`behaviour` rows left out). On the 15 scenes: the two dark-glass rows.
- **The re-pin rule** (below).

**Tolerances**, per region (`REGION_RULES`): 2 px for position and size, 8 levels a channel for colour, and the ground
masked in the title bar, sidebar and foot where Electron's fell back to the theme ground (the hidden Electron window
cannot draw the vibrancy, so those grounds always differ; round 2 below). Text boxes are compared by their anchor (left
edge, centre or right edge as Electron aligns them) and vertical centre, and by width only when Rust's words are narrower: Rune gives a label its row's width and the line's height. No
font check: the Rust tree has no font field. **Tuned on the 8 locked scenes** (2 Dec): of 219 words that appear once on
each side, 189 sit within 2 px across and 79 within 2 px down; the rest sit at real offsets, the nearest cluster a steady
2.5 px (every Settings row under Code font, the sidebar foot), so 3 px would hide real drift. Colours are within 2 levels
(201) or more than 16 apart (12): nothing between, so 8 stays.

**The register**, `parity/differences.tsv`: scene, element, difference, why, decided_by, date. A mismatch a row covers
is `approved`. **Lanes never write a row**: they propose one in their report; a row lands only in the change the main
chat names as approved with Big Brother (or by Colin). `tests/parity_harness.rs` holds the rows, so a row added without
editing that test fails, and the ratchet refuses new rows without `PARITY_REGISTER_APPROVED`. No quotes in the file (the
repository is public); Colin's words stay in the private docs/KNOWN-DIFFERENCES.md, which each row names.

**The ratchet**, `scripts/parity-ratchet.mjs`: the compare on the base and on HEAD, every scene with an Electron twin,
failing on any mismatch HEAD has that the base does not (or has worse: moved further, another colour, other words) and
no row approves. The Electron side is the referee's, the same for both, so only the Rust side is drawn twice:
`--electron SHEETS/electron --base-bin BASE_BIN --head-bin HEAD_BIN`. A scene the base compared cannot be dropped.

**A picture commit is a parity event**, `scripts/parity-pictures.mjs --commit SHA` (or `--range`) with
`--base-results DIR --results DIR` (or `--electron DIR --base-bin BIN --head-bin BIN`): each `pictures/NAME.png` the
change adds or alters needs an Electron twin in electron-refs.mjs, and its scene must pass the ratchet against the base
(no new mismatch id, none worse), and the last commit changing it must carry the line `compare: NAME N open, ...` that
electron-refs.mjs prints, with the open count the check finds. A scene in `parity/judged.tsv` (scene, date; read at the
base and at HEAD) has been re-judged and must have no open mismatch. No scene is listed yet. A count alone is not the
rule (fix one, break another, same count). The commit that pinned Boot screen into settings.png (f90ae91ea) is
replayed by a test: stopped because it carried no compare, and once settings is judged, stopped by the row itself.

**Every reference can be rebuilt.** `picture_tests` holds every `pictures/electron/*.png` to a `SCENES` entry in
electron-refs.mjs. thread-command, thread-failed, thread-plan and thread-stop were drawn by an uncommitted copy of the
script; their entries are now in it.

**The step pill** has the same words in both apps, so it is a `KEYED` element: Rust's `live-step-peek` button against
Electron's `.lc-livestep__peek` (drawn only while the plan card is off screen). In thread-rich and thread-plan it is
an `extra` element today.

**Breaks** (2 Dec; lists in ~/work/scratch/evidence/parity-harness/breaks). Each was put into the Rust source alone, the
release binary rebuilt, and the ratchet run against the clean binary on all 15 pairs; the source was put back each time.
The ratchet with no change: 0 new, exit 0.
- The step pill's words removed (messages.rs `live-step-peek-words` empty): `missing step 2 of 3` in thread-plan,
  thread-rich and thread-rich-light; exit 1.
- A label's words swapped (the sidebar's Rooms reads Routines): `missing Rooms`, `extra Routines` and a `moved` in all 15
  scenes; exit 1.
- The send button 6 px right (`.offset(6.0, 0.0)`): `moved key:send dx 6` in the 11 scenes with a composer. Every one
  already sat 11.5 px high, so it was a mismatch on the base too; the ratchet fails it because it moved further; exit 1.
- One text recoloured (the sidebar's Team words in text-primary): `text-colour Team` in 13 scenes (on the Team page itself
  it is already lit); exit 1. A first try named a colour token that does not exist and the window drew its crash
  screen instead: caught too (every word missing), but not as a recolour, so it was redone.
And the harness itself, each mutation alone against `tests/parity_harness.rs` and the two `picture_tests`: the
tolerance at 255, the ratchet never finding worse, a register change never refused, the register approving everything,
the picture check always passing, the twin check gone, drawing this checkout's apps/desktop, a reference with no entry,
an ambiguity guessed, a dropped scene allowed, the sidebar ground unmasked, the referee check dropped: 12 of 12 caught.

**Round 2 breaks** (2 Dec; ~/work/scratch/evidence/parity-harness-2/breaks, each alone against tests/parity_harness.rs
and the referee picture tests): noWorse unsigned again (residuals; a shift allowed to flip), the ratchet falling back to
HEAD's register (no base given; HEAD's rows applied as the base's), a region-scoped row approving outside its region,
the label pass removed (Rust side; Electron side), the sidebar mask covering everything (the rule; page-drawn grounds
masked; own layers ignored): 10 of 10 caught.

**Second run** (2 Dec, ~/work/scratch/evidence/parity-harness-2/second-run and before-after.tsv; the 15 scenes, the
round-1 gate's release binary, referee offscreen). Round 1's compare on the same renders against round 2's: words and
keyed elements 519 open -> 440 (345 `moved` -> 220, plus 46 `shifted`), and 306 label and ring items checked for the
first time. Thread scenes collapse (thread-rich content: 9 words 30 px low, now one shift). **Settings does not**
(37 moved -> 30): its offset is a 2.5 px step from Code font down, half the content, not the region's median, so a
region shift cannot take it out. A step finder (an offset that starts at one element and holds for the rest of the
region) would. Applying a region's dx to its keyed elements can turn a raw 0 into a move (composer, content: the
chips and plan rows sit 3-4.6 px right, the send button does not).

**What it does not catch.** Elements with no words, no `KEYED` entry and no label; rings not represented by a border
on a labelled element; fonts, motion, hover, and anything the fixtures do not draw. Pixel sheets stay the backstop there.
