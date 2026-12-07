# Reply-type lane: inline code, bullets, inline-maths paragraphs (7 Dec 2026)

Branch `batch/1207-reply-type`, pushed. HEAD **5c1bc960e** (one comment-only commit after the merge 2da9f0b83, which merges `origin/exec/native-engine` ae0859875, which already
holds `batch/1206-links`). `git status --short`: clean (nothing staged, nothing untracked).

Commits on top of 10f65f035:
- `cb119f0dc` rune-kit Markdown: inline code can have its own ink and a border inside its chip (its own commit)
- `a807a85a6` rune-kit Markdown: a bulleted list's marker can be a round dot
- `b732e4b83` A reply's inline code, bullets and maths paragraphs look as Electron draws them
- `5b2e7d96c` Re-lock reply-links and reply-links-light
- `0bed24d8a` Keep the recorded runs' thread text without the list bullets' • glyphs
- `2da9f0b83` Merge origin/exec/native-engine
- `5c1bc960e` reply_type_tests: name .lc-list by its own shell.css line (comment only)

## What changed

1. **Row 43, inline code.** `markdown_style` (src/main.rs) now draws `.lc-code--inline` as the cascade of
   shell.css:1858 and :16422 computes it. The fill is `--lc-diff-surface` and the corners are 4px (the later rule;
   Rune's chip radius is already 4). The border is 1px `--lc-border-hairline` (:1862; the later rule sets no border, so
   it stands). Padding is 5px plus that 1px, because Rune measures chip padding from the outer edge. The words are
   regular-weight mono at 0.92em in `--lc-text-secondary`. Before, Rust drew a `p.raised` chip with no border, in the
   reply's bright `--lc-text-primary`.
   - rune-kit had no border option and no ink option for inline code. Commit cb119f0dc adds `inline_code_text` and
     `inline_code_ring`. The ring is an `El::span_ring` per code span.
   - It also adds two read-only getters, `inline_code_span_drawn` and `inline_code_ring_drawn` (precedent:
     `header_weight_drawn`). The renderer draws code through the first.
   - The inline-maths paragraph (`inline_markdown_spans` / `inline_code_rings` in reply_actions.rs) takes the same span
     and ring from `markdown_style`, so the two paths cannot drift apart. Its padding spaces are sized like rune-kit's.
   - `reply_style` no longer sets its own inline-code font: `markdown_style` sets 0.92 and 400.
2. **Row 46, bullets.** Chromium paints `list-style: disc` as a round dot, not the • glyph
   (`ListMarker::RelativeSymbolMarkerRect`: `(ascent*2/3+1)/2` across, top `3*(ascent - ascent*2/3)/2` below the ascent
   line). The marker font is `.lc-list li::marker` (shell.css:16448): Geist Mono at 11.5px, whose ascent is 1005/1000 em,
   so 12px. That gives a dot **4px across, its bottom 2px above the item's baseline**, in `--lc-text-muted`.
   - The size comes from `type_::REPLY_LIST_BULLET`, computed by a const fn from `REPLY_LIST_MARKER.size` and
     `MONO_ASCENT_EM`.
   - rune-kit `list_bullet_dot` (a807a85a6) draws it. Numbered lists are unchanged.
3. **Inline-maths paragraph size.** `render_inline_math_para` / `prose_flex_items` / `body_text_metrics` set their words
   in `type_::BODY` (13px on a 1.55 line). They now take the font from the caller, which is
   `type_::prose(reply_size)`: 15/17/19px on a 1.7 line, the same as the reply's other paragraphs. This covers the words,
   the fallback TeX, and the words attached to a formula.

## Tests (one per fault, all in `src/ui/reply_type_tests.rs`, each with a `// case:` line)

- `a_replys_inline_code_is_a_quiet_hairline_chip_in_regular_mono`. Case: shell.css:1858 / :16422, ThreadItems.tsx:283.
  - Reads every property from shell.css with cascade order and checks it against both paths' spans and rings.
  - Checks the drawn chip's paint instance: fill, 4px radii, ring width and colour, and the glyph ink inside it.
  - Runs in dark and light at all three reply sizes.
- `a_reply_list_bullet_is_chromiums_round_disc_in_the_marker_colour`. Case: shell.css:16448.
  - Reads Geist Mono's head/hhea tables to recompute Chromium's disc.
  - Checks the drawn dot's size, radius, colour, its lift above the item baseline and its space before the words.
  - Checks that no "•" text is drawn.
- `a_paragraph_with_inline_maths_sets_its_words_in_the_replys_paragraph_type`. Case: `.lc-agentline p`.
  - Checks the phrases' widths against the prose font, and the line height and ink against a plain paragraph.
  - Runs at standard, large and largest.

Changed tests, not loosened:
- `inline_math_tests`: two helper calls got their new font argument (`type_::PROSE`).
- `every_runtime_keeps_its_output.thread-text.txt`: re-kept with `LOCUST_THREAD_TEXT=1`. The only diff is the two
  lines' "•" characters, because bullets are now shapes.

No inline code is in a locked scene.

**Full `cargo test -p locust-native`** (merged tree; Linux; lavapipe; `CARGO_PROFILE_TEST_DEBUG=0`): **4781 passed,
8 failed, 28 ignored**, run with `--skip uses_the_same_waiting_words_as_home_for_a_question` (see the stack overflow
below). Every failure also fails without this lane:
- 7 are on `parity/linux-not-yet.txt`: `claude_cloud_panel…a_follow_up_on_this_computer…` and 6 `window_drive_tests`.
- `recovery_card::tests::resume_press_shows_the_refusal_on_the_pressed_card_only` fails on base 10f65f035 too, at
  recovery_card.rs:365.
- `people_panel::team_screen_team2_tests::uses_the_same_waiting_words_as_home_for_a_question_a_command_and_another_approval`
  overflows its stack on base too. It holds three `State`s in an array on a debug stack. It aborts the whole test
  binary, so I skipped it to let the rest run.

**Checks:** `python3 scripts/recount.py --check`, `marks.py --check` and `test-ledger.py --check` all pass.

**Warnings:** none of the 98 warning locations is on a line this branch adds over exec. They are all pre-existing:
rune 2, locust-core 3, locust-native bin 79.

Environment note: this container needed the CI packages first (libasound2-dev, libxkbcommon-dev, sqlite3,
mesa-vulkan-drivers, libvulkan1). Without a Vulkan driver, the picture render exits the whole test process.

## Deliberate breaks (each applied alone, run, restored)

| # | Break | Caught by |
|---|---|---|
| 1 | rune-kit `select_inline`: no `span_ring` for code | inline-code test, "chip border width" (0 vs 1) |
| 2 | `markdown_style`: drop `.inline_code_text(text-secondary)` | inline-code test, "Markdown's code span" (colour None) |
| 3 | **call site** `render_inline_math_para(..., type_::BODY, ...)` instead of `type_::prose(reply_size)` | maths-paragraph test, width in the paragraph type |
| 4 | rune-kit bullet: `pt(base - d)` (no lift) | bullet test, "the dot sits 2 above the baseline" |
| 5 | **call site** `reply_style`: drop `.list_bullet_dot(...)` | bullet test, "no • glyph" |
| 6 | `inline_code_rings` rings Strong spans, not Code | inline-code test, "maths paragraph's chip border" |

## Electron sources

- shell.css:1858–1866 and :16422–16429 `.lc-code--inline`
- shell.css:16436–16452 `.lc-list`, `.lc-list li::marker`
- ThreadItems.tsx:283
- tokens.css: `--lc-diff-surface`, `--lc-border-hairline`, `--lc-text-secondary`, `--lc-text-muted`,
  `--lc-text-mono-caption`, `--lc-font-mono`
- `.lc-agentline p` (the reply's paragraph type)

## Values not from Electron's CSS

- **The bullet's 4px and 2px.** These are Chromium's own disc-marker rule applied to Geist Mono's ascent (1005/1000 from
  `assets/fonts/GeistMono-Variable.ttf`), not a CSS value. The brief said "the size of the text's x-height". Geist Mono's
  x-height at 11.5 is about 6px, and the item text's is about 7px. I followed Chromium's rule rather than the x-height:
  that is what `list-style: disc` paints. If a side-by-side still reads small, this is the place to look (orchestrator's
  call).
- The dot's right edge sits one marker-font space before the words, as the • glyph's did. Chromium may add 1px inside
  the symbol box; this is not modelled.
- The chip's height is Rune's: cap-height based, `base - 1.35·cap` to `base + 0.55·cap`. It is not CSS's content box
  plus 1px top and bottom padding. Unchanged by this lane.
- The rune-kit dot falls back to `line_px * 0.78` for the baseline only when ink can't be measured (same fallback as
  `body_text_metrics`).

## Re-locked pictures (looked at each, before and after)

- `reply-links`, `reply-links-light`: "The width check is w ≤ 1215, as the window notes say." is now the reply's
  paragraph size. It was visibly smaller. That paragraph and "Nothing else moved." moved down.
  - Outside the reply, 0.012% differs. That is icon anti-aliasing (Routines, globe, mic), lavapipe vs the Mac reference,
    under the 0.02% tolerance.
  - **Locked on Linux** with `scripts/picture-lock.sh` and the release binary. A Mac run sees that same small icon
    difference in reverse.
- `thread-rich`, `thread-rich-light` and the others were not affected: they have no reply Markdown, and all 40 picture
  tests pass.
- The hover test's coordinates still land on "window notes" (it passes unchanged).
- I also rendered a throwaway, unlocked scene with three inline code spans, a bullet list and a maths paragraph with
  code, in dark and light at 2x, and checked it by eye.

## Left

- The inline-maths paragraph's bold is still weight 600 (`inline_markdown_spans`), while rune-kit's Markdown default is
  670. Not in this brief.
- The gap between segments is still 12 where the reply flow uses 8.
- The math images keep their own size.
- `recovery_card` and the team-screen stack overflow fail on base. Not touched.
