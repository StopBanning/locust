#!/usr/bin/env node
// The element compare: the Rust window's `--tree` dump against the Electron page's element dump (electron-refs.mjs
// domElements) for the same scene, matched by the words they show. Its output is a list of mismatches, never a
// percentage: the share of differing pixels between two renderers is a floor (dark 28-30%, light 11-16% whatever is
// fixed), so it cannot rank anything (Big Brother's parity review, 2 Dec 2026, "The pixel share is a floor").
//
//   node scripts/parity-compare.mjs --rust R.tree.json --electron E.dom.json --scene NAME [--register TSV] [--out DIR]
//
// Writes DIR/NAME.mismatches.json and DIR/NAME.mismatches.tsv (default DIR: the --electron file's folder's parent) and
// prints the counts. Exit 0 whatever it finds: deciding is the ratchet's job (parity-ratchet.mjs) and the picture
// check's (parity-pictures.mjs). Exit 2 on unreadable input.
//
// WHAT IS MATCHED. Words: every element that shows words on either side, paired by its words, whitespace folded. Words
// that appear once on each side pair wherever they are. Words that repeat pair in reading order within a region;
// when both sides have some left over in different regions, that is reported as "ambiguous", never guessed. Then an
// element left over on one side and one left over on the other at the same place in the same region are one
// "words" mismatch (different words in one spot), not a missing plus an extra. Elements with no words are matched by
// KEYED (Rust key -> CSS selector), and the rest by their label (Big Brother's harness review, fix 4): a Rust element
// with a `label`, no words of its own and none under it, against an Electron element with that aria-label (or title)
// and no words (subject `label:LABEL`; buttons with words are already anchored by them). Their box is compared as a
// keyed element's is. Where Electron draws a ring on one (a border, outline or spread shadow: the selected face's
// focus edge), that ring is its own element, `ring:LABEL`, and Rust's twin is a border on the labelled element. The Rust
// tree carries the border colour and width; a legacy dump without these fields still reports that limitation.
//
// SHIFTS FIRST. Each region's matched elements (words, keyed and labelled) give a median offset; where an axis of it is
// beyond the region's `box` (and the region has at least SHIFT_MIN matched elements), the region gets one `shifted` item
// and every pair in it is measured after that offset is taken out. A sustained change partway through the region is
// one `stepped` item. One offset is then one item, not every line under it.
//
// WHAT IS MEASURED per matched pair (after its region's shift), against REGION_RULES:
//  - position: the words' anchor (left edge, centre or right edge, as the Electron text is aligned) and vertical centre,
//    within `box` px. Text boxes are compared by anchor, not by their four edges: Rune gives a label the width its row
//    allots and the line's height, where the DOM range is the words' own ink box, so a 742 px Rust step row and its 123 px
//    Electron twin hold the same words at the same place;
//  - size: keyed elements by width and height within `box` px; words only when Rust's are narrower than Electron's by
//    more than `box` (smaller or cut-off words; a wider Rust box is its allotted row and says nothing);
//  - text colour, each channel within `colour` levels (skipped when Electron's is fully transparent: gradient words
//    such as the working shimmer draw through background-clip, so the DOM colour is not what shows);
//  - the ground behind the words (or a keyed element's own fill), every background from the first opaque one down,
//    laid over each other, within `colour` levels, except where the region masks it (REGION_RULES, `fallback`).
// No font family or size check: the Rust tree has no font field (left to the eye).

import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const NATIVE = resolve(dirname(fileURLToPath(import.meta.url)), '..')

/** The referee: the one Electron commit every pair is drawn from (electron-refs.mjs REFEREE says why). */
export const REFEREE = '3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f'

/**
 * Elements the words cannot anchor, by Rust key: the selector of their Electron twin, and (`role`) the one Rust role
 * the key counts for when it names more than one shape. The map grows scene by scene.
 *  - send: the composer's send button (shell.css .lc-send).
 *  - live-step-peek: the running step's "step N of M" as a pill to open the plan (ThreadItems.tsx PlanPeek, 3f8b2e0b2
 *    :984), which Electron draws only while the plan card is off screen; plain words otherwise (:979). Rust's text-only
 *    form of the same key (messages.rs, "· step") is the words, not the pill, hence the role.
 */
export const KEYED = {
  send: { selector: '.lc-send' },
  'live-step-peek': { selector: '.lc-livestep__peek', role: 'button' }
}

/*
 * THE REGIONS and their tolerances (Big Brother's review, "Thresholds per region"): positions and sizes within 2 px at
 * 1x (Rune draws a ring inside the box where CSS draws it outside, 1 px a side), colours within 8 levels a channel (the
 * pins' own tolerance). Tuned against the 8 locked scenes on 2 Dec (notes/PICTURES.md, "The element compare"): matched
 * words sit within 2 px or far outside it, so 2 stays.
 * The ground in the title bar, the sidebar and its foot is `fallback` (Big Brother's harness review, fix 5): masked only
 * where Electron's ground fell back to the theme ground, no background of the page's own under the words, because the
 * hidden Electron window cannot draw the window's vibrancy there and a region always red teaches everyone to ignore red.
 * Where the page draws its own ground it is compared: an opaque one as it is, and translucent ones over the fallback (a
 * selected row's fill; not the region's own wash, WASH) laid over the Rust region's own ground (groundAgainst), so a
 * missing selection fill is caught.
 * A dump without groundFallback (drawn before it existed) is masked there as it was.
 */
export const REGION_RULES = {
  title: { box: 2, colour: 8, ground: 'fallback' },
  sidebar: { box: 2, colour: 8, ground: 'fallback' },
  foot: { box: 2, colour: 8, ground: 'fallback' },
  header: { box: 2, colour: 8, ground: true },
  'settings-nav': { box: 2, colour: 8, ground: true },
  content: { box: 2, colour: 8, ground: true },
  composer: { box: 2, colour: 8, ground: true },
  'context-popup': { box: 2, colour: 8, ground: true }
}
// A declared border width is not a layout box. Compare it within a quarter point for fractional/rounded strokes.
export const RING_WIDTH_TOLERANCE = 0.25
export const REGIONS = Object.keys(REGION_RULES)
export const KINDS = ['shifted', 'stepped', 'missing', 'extra', 'words', 'ambiguous', 'moved', 'resized', 'text-colour', 'ground', 'fill']
/** A register row may also approve a difference the pictures cannot show (a hover, a state over time): `behaviour`. */
export const REGISTER_KINDS = [...KINDS, 'behaviour']

const fold = (text) => String(text ?? '').replace(/\s+/g, ' ').trim()
const round = (v) => Math.round(v * 100) / 100

/** #rrggbb or #rrggbbaa to [r, g, b, a]. */
export function channels (hex) {
  const h = String(hex ?? '').replace(/^#/, '')
  if (!/^[0-9a-f]{6}([0-9a-f]{2})?$/i.test(h)) return undefined
  const v = (i) => parseInt(h.slice(i, i + 2), 16)
  return [v(0), v(2), v(4), h.length === 8 ? v(6) : 255]
}
const hex = (c) => '#' + c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('')
const over = (top, under) => {
  const a = top[3] / 255
  return [0, 1, 2].map((i) => top[i] * a + under[i] * (1 - a)).concat(255)
}
/** The largest channel difference between two colours (alpha included when `alpha`). */
export function colourGap (a, b, alpha = true) {
  const x = channels(a), y = channels(b)
  if (!x || !y) return Infinity
  return Math.max(...[0, 1, 2, ...(alpha ? [3] : [])].map((i) => Math.abs(x[i] - y[i])))
}

/* ---------------------------------------------------------------- the Electron side ---------------------------- */

/** An Electron element's region, from its chain of lc- classes. */
export function electronRegion (where) {
  const w = ' ' + String(where ?? '') + ' '
  const has = (cls) => new RegExp('[ .]' + cls.replace(/[-_]/g, (c) => '\\' + c) + '(?=[ .])').test(w)
  // ContextRing.tsx:114, nested in Composer.tsx:2721–2751. The dump carries both
  // classes in its ancestor chain. The popup moves independently of its host.
  if (has('lc-composer__context') && has('lc-menu')) return 'context-popup'
  if (has('lc-titlebar')) return 'title'
  if (has('lc-sidebar__footer')) return 'foot'
  if (has('lc-sidebar')) return 'sidebar'
  if (has('lc-settings__nav')) return 'settings-nav'
  if (has('lc-workroom__header') || has('lc-screen__header')) return 'header'
  if (has('lc-composer')) return 'composer'
  return 'content'
}

// These labels can change with their fixture, but their holders are the same controls. Match their words and
// geometry independently (Sidebar.tsx:2037–2041 and Composer.tsx:2605–2623 at the referee).
function electronWordAnchor (item) {
  const holder = item.where?.split(' > ').at(-1) ?? ''
  if (item.region === 'foot' && /^lc-connected(?:\.|$)/.test(holder)) return 'ready-count'
  if (item.region === 'composer' && holder === 'lc-control.lc-control--boxed' &&
      /^(Ask|Edit|Plan|Approve|Auto)$/.test(item.text)) return 'permission-mode'
}
function rustWordAnchor (e) {
  if (e.key === 'sidebar-ready-words') return 'ready-count'
  if (segments(e.path).includes('mode-chip')) return 'permission-mode'
}

// Electron lowers a badge's words and raises the first letter with CSS ::first-letter (shell.css:26142 to 26175 at the
// referee), the only such rule it has. The dump has the lowered words, so the letter is raised here. Only words whose own
// box is the badge: a badge further up the chain says nothing about theirs.
const RAISED_BY_CSS = new Set(['lc-tag', 'lc-connectorhealth__state'])
function wordsAsShown (text, where) {
  const words = fold(text)
  const box = String(where ?? '').split(' > ').at(-1).split('.')
  return box.some((cls) => RAISED_BY_CSS.has(cls)) ? words.charAt(0).toUpperCase() + words.slice(1) : words
}

export function electronItems (dom) {
  const out = []
  for (const e of dom.elements ?? []) {
    const item = { side: 'electron', kind: e.kind, rect: e.rect, region: electronRegion(e.where), where: e.where }
    if (e.groundFallback !== undefined) Object.assign(item, { groundFallback: e.groundFallback, groundLayers: e.groundLayers ?? [] })
    if (e.kind === 'text') Object.assign(item, { text: wordsAsShown(e.text, e.where), color: e.color, ground: e.ground, align: e.align ?? 'left' })
    else if (e.kind === 'keyed') Object.assign(item, { key: e.key, fill: e.fill, ground: e.ground })
    else if (e.kind === 'labelled') Object.assign(item, { label: fold(e.label), fill: e.fill, ground: e.ground })
    else continue
    if (item.kind === 'text') {
      if (!item.text) continue
      item.wordAnchor = electronWordAnchor(item)
      // The control's label leads a chevron; its starting edge is stable as different mode words change width.
      if (item.wordAnchor === 'permission-mode') item.align = 'left'
    }
    if (item.kind === 'labelled' && !item.label) continue
    out.push(item)
    if (item.kind === 'labelled' && e.ring) out.push({ ...item, kind: 'ring', ring: e.ring })
  }
  return out
}

/* ---------------------------------------------------------------- the Rust side -------------------------------- */

const segments = (path) => String(path).split('/')
/** Where the thread header sits in a Rust tree: the deepest path every `thread-header-*` element shares. */
function threadHeaderRoot (elements) {
  const paths = elements.filter((e) => /^thread-header-/.test(e.key ?? '')).map((e) => segments(e.path))
  if (paths.length < 2) return undefined
  const common = []
  for (let i = 0; paths.every((p) => i < p.length - 1 && p[i] === paths[0][i]); i++) common.push(paths[0][i])
  return common.length ? common.join('/') : undefined
}

/** A Rust element's region, from the keys along its path (`headerRoot`: threadHeaderRoot's answer). */
export function rustRegion (path, headerRoot) {
  const parts = segments(path)
  const any = (...names) => parts.some((p) => names.includes(p))
  // runtime_commands_ui.rs gives the menu its own key, both before and after
  // thread_view.rs anchors it. Use the key, not screen position or the host.
  if (any('context-ring-menu')) return 'context-popup'
  if (any('titlebar')) return 'title'
  if (any('sidebar-footer')) return 'foot'
  if (any('sidebar')) return 'sidebar'
  if (any('settings-nav')) return 'settings-nav'
  if (any('composer-column', 'composer')) return 'composer'
  if (any('team-header', 'settings-header') || (headerRoot && (path === headerRoot || String(path).startsWith(headerRoot + '/')))) return 'header'
  return 'content'
}

export function rustItems (tree, keyed = KEYED) {
  const elements = tree.elements ?? []
  const byPath = new Map(elements.map((e) => [e.path, e]))
  const [vw, vh] = tree.viewport ?? [Infinity, Infinity]
  const headerRoot = threadHeaderRoot(elements)
  const ancestors = (path) => {
    const parts = segments(path), list = []
    for (let n = parts.length - 1; n > 0; n--) {
      const up = byPath.get(parts.slice(0, n).join('/'))
      if (up) list.push(up)
    }
    return list
  }
  // The surface the words sit on: the key (or path step) of the nearest element with a fill of its own.
  const surface = (e) => {
    const at = [e, ...ancestors(e.path)].find((one) => (channels(one.fill)?.[3] ?? 0) > 0)
    return at ? at.key ?? segments(at.path).pop() : undefined
  }
  const ground = (e) => {
    const layers = []
    for (const at of [e, ...ancestors(e.path)]) {
      const c = channels(at.fill)
      if (c && c[3] > 0) layers.push(c)
      if (c && c[3] === 255) break
    }
    let g = layers.length && layers[layers.length - 1][3] === 255 ? layers.pop() : [0, 0, 0, 255]
    while (layers.length) g = over(layers.pop(), g)
    return hex(g)
  }
  // Shown: on screen, not faded out, and inside every scroll area around it (Rune clips there).
  const shown = (e) => {
    const [x, y, w, h] = e.rect ?? [0, 0, 0, 0]
    if (!(w > 0 && h > 0) || e.opacity < 0.05 || e.exiting) return false
    if (x + w <= 0 || y + h <= 0 || x >= vw || y >= vh) return false
    for (const up of ancestors(e.path)) {
      if (up.opacity < 0.05) return false
      const last = segments(up.path).pop()
      if (!/scroll/.test(up.key ?? last)) continue
      const [ux, uy, uw, uh] = up.rect
      if (x + w <= ux || y + h <= uy || x >= ux + uw || y >= uy + uh) return false
    }
    return true
  }
  const keyOf = new Set(Object.keys(keyed))
  const keyedHere = (e) => e.key && keyOf.has(e.key) && (!keyed[e.key].role || keyed[e.key].role === e.role)
  const visible = elements.filter(shown)
  // An element with words under it is anchored by them: the label pass is for elements with no words at all.
  const worded = visible.filter((e) => fold(e.text)).map((e) => e.path + '/')
  const wordsUnder = (e) => worded.some((p) => p.startsWith(e.path + '/'))
  const ringOf = (e) => {
    const c = channels(e.border)
    return c && c[3] > 0 && e.borderWidth > 0 ? { color: e.border, width: e.borderWidth } : undefined
  }
  // The ground of the region's own root (the title bar, the sidebar): Rust's stand-in for the vibrancy Electron's
  // hidden window cannot draw, under which a translucent Electron fill is laid (groundAgainst).
  const ROOTS = { title: 'titlebar', sidebar: 'sidebar', foot: 'sidebar' }
  const regionGround = (e, region) => {
    const root = ROOTS[region] && [e, ...ancestors(e.path)].find((at) => segments(at.path).pop() === ROOTS[region] || at.key === ROOTS[region])
    return root ? ground(root) : undefined
  }
  const out = []
  out.bordersKnown = elements.some((e) => 'border' in e)
  for (const e of visible) {
    const region = rustRegion(e.path, headerRoot)
    const under = regionGround(e, region)
    if (fold(e.text)) {
      out.push({ side: 'rust', kind: 'text', text: fold(e.text), wordAnchor: rustWordAnchor(e), rect: e.rect, color: e.color, ground: ground(e), ...(under ? { regionGround: under } : {}), surface: surface(e), region, path: e.path })
    }
    if (keyedHere(e)) {
      out.push({ side: 'rust', kind: 'keyed', key: e.key, rect: e.rect, fill: e.fill, ground: ground(e), ...(under ? { regionGround: under } : {}), surface: surface(e), region, path: e.path })
    // A text box's name is only read out, and electron-refs.mjs leaves Electron's out (`input, textarea`), so Rust's is too.
    } else if (!['textbox', 'searchbox'].includes(e.role) && fold(e.label) && !fold(e.text) && !wordsUnder(e)) {
      const item = { side: 'rust', kind: 'labelled', label: fold(e.label), rect: e.rect, fill: e.fill, ground: ground(e), ...(under ? { regionGround: under } : {}), surface: surface(e), region, path: e.path }
      out.push(item)
      const ring = ringOf(e)
      if (ring) out.push({ ...item, kind: 'ring', ring })
    }
  }
  return out
}

/* ---------------------------------------------------------------- matching ------------------------------------- */

const centreY = (r) => r[1] + r[3] / 2
const readingOrder = (a, b) => Math.round(centreY(a.rect) / 4) - Math.round(centreY(b.rect) / 4) || a.rect[0] - b.rect[0]
const anchorX = (r, align) => align === 'center' ? r[0] + r[2] / 2 : align === 'right' ? r[0] + r[2] : r[0]
const subjectOf = (item) => item.kind === 'keyed' ? 'key:' + item.key : item.kind === 'labelled' ? 'label:' + item.label
  : item.kind === 'ring' ? 'ring:' + item.label : item.text
const brief = (item) => item && { rect: item.rect.map(round), region: item.region, ...(item.color ? { color: item.color } : {}), ...(item.fill ? { fill: item.fill } : {}), ...(item.ring ? { ring: item.ring } : {}), ground: item.ground }

function pairUp (rust, electron) {
  const pairs = [], leftR = [], leftE = [], ambiguous = []
  const groups = new Map()
  const items = [...rust, ...electron]
  const anchorCounts = new Map()
  for (const item of items) {
    if (!item.wordAnchor) continue
    const counts = anchorCounts.get(item.wordAnchor) ?? { rust: 0, electron: 0 }
    counts[item.side]++
    anchorCounts.set(item.wordAnchor, counts)
  }
  for (const item of items) {
    const count = anchorCounts.get(item.wordAnchor)
    const id = count?.rust === 1 && count.electron === 1 ? 'word-anchor:' + item.wordAnchor : subjectOf(item)
    if (!groups.has(id)) groups.set(id, { rust: [], electron: [] })
    groups.get(id)[item.side].push(item)
  }
  for (const [subject, { rust: R, electron: E }] of groups) {
    R.sort(readingOrder); E.sort(readingOrder)
    if (R.length === 1 && E.length === 1) { pairs.push([R[0], E[0]]); continue }
    const restR = [], restE = []
    for (const region of REGIONS) {
      const r = R.filter((i) => i.region === region), e = E.filter((i) => i.region === region)
      if (r.length === e.length) {
        r.forEach((one, i) => pairs.push([one, e[i]]))
        continue
      }
      // Counts differ: each of the fewer side takes its nearest on the other, in reading order; the rest is left over.
      const [few, many] = r.length < e.length ? [r, e] : [e, r]
      const free = new Set(many)
      for (const one of few) {
        const near = [...free].sort((a, b) => Math.hypot(a.rect[0] - one.rect[0], centreY(a.rect) - centreY(one.rect)) -
          Math.hypot(b.rect[0] - one.rect[0], centreY(b.rect) - centreY(one.rect)))[0]
        free.delete(near)
        pairs.push(one.side === 'rust' ? [one, near] : [near, one])
      }
      ;(many === r ? restR : restE).push(...many.filter((i) => free.has(i)))
    }
    if (restR.length && restE.length) {
      const count = (list) => Object.fromEntries(REGIONS.map((g) => [g, list.filter((i) => i.region === g).length]).filter(([, n]) => n))
      ambiguous.push({ subject, region: restE[0].region, rust: count(R), electron: count(E), first: restE[0] })
    } else {
      leftR.push(...restR); leftE.push(...restE)
    }
  }
  return { pairs, leftR, leftE, ambiguous }
}

const median = (list) => {
  if (!list.length) return 0
  const s = [...list].sort((a, b) => a - b)
  return s.length % 2 ? s[(s.length - 1) / 2] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2
}

const pairOffset = ([r, e]) => e.kind === 'text'
  ? [anchorX(r.rect, e.align) - anchorX(e.rect, e.align), centreY(r.rect) - centreY(e.rect)]
  : [r.rect[0] - e.rect[0], r.rect[1] - e.rect[1]]
const inRegion = (pairs, region) => pairs.filter(([r, e]) => e.region === region && r.region === region && e.kind !== 'ring')

/**
 * How far each region's matched elements sit from Electron's, as the median of their offsets after any step.
 * Words count by their anchor and vertical centre, keyed and labelled elements by top left. Rings are their
 * element's, so they are not counted twice. `pushed` (pushedAlong) have no say in how far a region sits sideways.
 */
export function regionShifts (pairs, steps = {}, pushed = new Set()) {
  const shifts = {}
  for (const region of REGIONS) {
    const here = inRegion(pairs, region)
    if (!here.length) continue
    const step = steps[region]
    const base = (axis, of) => round(median(of.map((p) => pairOffset(p)[axis] - (step?.suffix.has(p[1]) ? step.delta[axis] : 0))))
    const across = here.filter(([, e]) => !pushed.has(e))
    shifts[region] = {
      dx: base(0, across),
      dy: base(1, here),
      matched: here.length,
      ...(across.length < here.length ? { across: across.length } : {})
    }
  }
  return shifts
}

/** The least matched elements a region needs before its median is a shift: with two, one moved element drags the other. */
export const SHIFT_MIN = 3

/** One sustained offset per region, in Electron reading order. For an axis to step, the whole suffix must fit its
 * median within the same tolerance as a shift, and at least SHIFT_MIN elements must actually move on that axis.
 * Score the two medians against one by how much absolute error they take out, using the best boundary. Each measured
 * axis must earn its own step: a vertical step must not wipe unrelated horizontal moves. A one-element prefix
 * must be within tolerance of zero; an outlier in the first position alone is not evidence of a second level.
 */
function regionSteps (pairs) {
  const steps = {}
  for (const region of REGIONS) {
    const box = REGION_RULES[region].box
    const here = inRegion(pairs, region).sort((a, b) => readingOrder(a[1], b[1]))
    const offsets = here.map(pairOffset)
    const axes = [0, 1].map((axis) => offsets.map((p) => p[axis]))
    const error = (values, centre) => values.reduce((sum, n) => sum + Math.abs(n - centre), 0)
    const full = axes.map((values) => error(values, median(values)))
    let best = 0
    for (let i = 1; i <= here.length - SHIFT_MIN; i++) {
      // A cluster of labels on a single control row is not a step down the region's reading flow.
      // Keep those as individual residuals; changing one chip's words can shift its neighbours.
      if (Math.abs(centreY(here.at(-1)[1].rect) - centreY(here[i][1].rect)) <= box) continue
      let score = 0
      const delta = axes.map((values, axis) => {
        const before = values.slice(0, i), after = values.slice(i)
        const pre = median(before), post = median(after)
        // Prefix drift inside the tolerance is not taken out as a region shift. Use the same zero here,
        // so a run of 2.5 px offsets can step after a prefix that already fits (e.g. 0.6 px).
        const origin = Math.abs(pre) > box ? pre : 0
        const amount = round(post - origin)
        if ((i === 1 && origin !== 0) || Math.abs(amount) <= box || after.some((v) => Math.abs(v - post) > box) ||
            after.filter((v) => Math.sign(amount) * (v - origin) > box).length < SHIFT_MIN) return 0
        if (Math.abs(after[0] - origin) <= box) return 0
        // A row independently displaced on the other axis is not good evidence for where the shared step begins.
        const other = axes[1 - axis].slice(i)
        if (Math.abs(other[0] - median(other)) > box) return 0
        const saved = full[axis] - error(before, pre) - error(after, post)
        if (saved <= 0) return 0
        score += saved
        return amount
      })
      if (score > best) {
        best = score
        const suffix = here.slice(i).map(([, e]) => e)
        steps[region] = { first: suffix[0], suffix: new Set(suffix), delta }
      }
    }
  }
  return steps
}

/**
 * The pairs that stand after other words on their line: words left over on both sides, to the left of the pair and level
 * with it. Those words' width moves the pair (the clock behind a shorter live line), so it is no sign that the region
 * sits elsewhere. Its own move is still reported, and needs a row of its own.
 */
export function pushedAlong (pairs, leftR, leftE) {
  const before = (item, left) => left.some((w) => w.kind === 'text' && w.region === item.region &&
    Math.abs(centreY(w.rect) - centreY(item.rect)) <= 3 && w.rect[0] < item.rect[0])
  return new Set(pairs.filter(([r, e]) => before(r, leftR) && before(e, leftE)).map(([, e]) => e))
}

/**
 * The part of each region's shift the compare takes out (Big Brother's harness review, fix 1): an axis whose median is
 * beyond the region's `box`, in a region with at least SHIFT_MIN matched elements; 0 otherwise. It is reported once, as the
 * region's `shifted` item, and every matched pair in the region is measured after it, so a 30 px offset at the top of a
 * screen is one item, never a cascade of every line under it, and fixing its source is one item getting better.
 */
export function takenShifts (shifts) {
  const out = {}
  for (const [region, s] of Object.entries(shifts)) {
    const box = (REGION_RULES[region] ?? REGION_RULES.content).box
    const axis = (v, matched) => matched >= SHIFT_MIN && Math.abs(v) > box ? v : 0
    out[region] = { dx: axis(s.dx, s.across ?? s.matched), dy: axis(s.dy, s.matched) }
  }
  return out
}

/**
 * The Electron ground a Rust ground is compared with, or undefined where it is masked (REGION_RULES): the region's
 * `ground: true` compares always; `fallback` masks only where Electron's ground fell back to the theme ground with no
 * layer of its own (or the dump does not say), and lays its own translucent layers over the Rust region's ground.
 */
export function groundAgainst (rule, r, e) {
  if (rule.ground === true) return e.ground
  if (rule.ground !== 'fallback' || e.groundFallback === undefined) return undefined
  if (!e.groundFallback) return e.ground
  const own = ownLayers(e.groundLayers)
  if (!own.length) return undefined
  let g = channels(r.regionGround ?? r.ground)
  for (const layer of [...own].reverse()) g = over(channels(layer.color), g)
  return hex(g)
}
/**
 * The translucent layers an element has of its own over the fallback: the shell's, the title bar's and the sidebar's
 * own wash are left out (Rust's region ground already stands for the vibrancy with its wash), so what is left is a row's
 * or a button's fill: the selection a mask must not hide.
 */
export const WASH = /^lc-(shell|body|titlebar|sidebar)(\.|$)/
export const ownLayers = (layers) => (layers ?? []).filter((l) => !WASH.test(l.at ?? ''))

/** Words that differ only in their numbers ("0 agents ready", "3 agents ready"): the two made-up states differ there. */
export const fixtureOnly = (a, b) => a !== b && a.replace(/\d+/g, '#') === b.replace(/\d+/g, '#')

/** Mismatches for one scene: compare(rustItems(tree), electronItems(dom), scene); `.shifts` holds regionShifts. */
export function compare (rust, electron, scene) {
  const { pairs, leftR, leftE, ambiguous } = pairUp(rust, electron)
  const steps = regionSteps(pairs)
  const shifts = regionShifts(pairs, steps, pushedAlong(pairs, leftR, leftE))
  const taken = takenShifts(shifts)
  const stepAt = (e) => {
    const step = steps[e.region]
    return step && readingOrder(e, step.first) >= 0 ? step.delta : [0, 0]
  }
  const out = []
  const add = (kind, region, subject, r, e, detail, measure) =>
    out.push({ scene, kind, region, subject, detail, measure, ...(r?.surface ? { surface: r.surface } : {}), rust: brief(r), electron: brief(e) })

  const addWords = (r, e) => {
    const fixture = fixtureOnly(r.text, e.text)
    add('words', e.region, e.text, r, e, 'Rust: ' + r.text + (fixture ? ' (fixture: only the numbers differ)' : ''), [r.text])
    if (fixture) out[out.length - 1].fixture = true
  }

  // Different words in one spot: a leftover on each side, same region, on the same line once the region's shift is
  // taken out (within 12 px), overlapping or beside each other; the nearest wins.
  const usedR = new Set()
  for (const e of leftE.filter((i) => i.kind === 'text').sort(readingOrder)) {
    const tol = REGION_RULES[e.region].box
    const shift = shifts[e.region] ?? { dx: 0, dy: 0 }
    const [dx, dy] = stepAt(e)
    const at = (r) => [r.rect[0] - shift.dx - dx, r.rect[1] - shift.dy - dy, r.rect[2], r.rect[3]]
    const near = leftR.filter((r) => r.kind === 'text' && !usedR.has(r) && r.region === e.region &&
      Math.abs(centreY(at(r)) - centreY(e.rect)) <= 12 &&
      at(r)[0] < e.rect[0] + e.rect[2] + 6 * tol && e.rect[0] < at(r)[0] + r.rect[2] + 6 * tol)
      .sort((a, b) => Math.hypot(at(a)[0] - e.rect[0], centreY(at(a)) - centreY(e.rect)) - Math.hypot(at(b)[0] - e.rect[0], centreY(at(b)) - centreY(e.rect)))
    if (near.length) {
      usedR.add(near[0]); e.used = true
      addWords(near[0], e)
    }
  }
  const unseenRing = rust.bordersKnown === false ? ' (the Rust tree carries no border, so a ring there cannot be seen)' : ''
  for (const e of leftE) if (!e.used) add('missing', e.region, subjectOf(e), undefined, e, 'in Electron, not in Rust' + (e.kind === 'ring' ? unseenRing : ''))
  for (const r of leftR) if (!usedR.has(r)) add('extra', r.region, subjectOf(r), r, undefined, 'in Rust, not in Electron')
  for (const a of ambiguous) {
    add('ambiguous', a.region, a.subject, undefined, a.first,
      'repeated words left unpaired: Rust ' + JSON.stringify(a.rust) + ', Electron ' + JSON.stringify(a.electron))
  }

  for (const [region, t] of Object.entries(taken)) {
    if (!t.dx && !t.dy) continue
    const s = shifts[region]
    add('shifted', region, 'region:' + region, undefined, undefined,
      `Rust's elements sit dx ${s.dx}, dy ${s.dy} from Electron's (median of ${s.matched}): one offset, find its source; every pair here is measured after it`,
      [t.dx, t.dy])
  }
  for (const [region, step] of Object.entries(steps)) {
    const [dx, dy] = step.delta
    const label = subjectOf(step.first)
    add('stepped', region, `region:${region} from ${label}`, undefined, step.first,
      `Rust's elements step dx ${dx}, dy ${dy} from ${label}: every later pair is measured after it`, step.delta)
  }

  // Every pair is measured after its region's shift and any step there: what is left is the pair's own move.
  const after = (region) => taken[region] ?? { dx: 0, dy: 0 }
  for (const [r, e] of pairs) {
    const region = e.region
    const rule = REGION_RULES[region]
    const subject = subjectOf(e)
    const shift = after(region)
    const [dxStep, dyStep] = steps[region]?.suffix.has(e) ? steps[region].delta : [0, 0]
    const off = { dx: shift.dx + dxStep, dy: shift.dy + dyStep }
    const shiftNote = dxStep || dyStep ? ' after the step' : shift.dx || shift.dy ? " after the region's shift" : ''
    if (e.kind === 'text') {
      if (r.text !== e.text) addWords(r, e)
      const dx = anchorX(r.rect, e.align) - anchorX(e.rect, e.align) - off.dx
      const dy = centreY(r.rect) - centreY(e.rect) - off.dy
      if (Math.abs(dx) > rule.box || Math.abs(dy) > rule.box || r.region !== e.region) {
        add('moved', region, subject, r, e, `dx ${round(dx)}, dy ${round(dy)}${shiftNote}` + (r.region !== e.region ? `, Rust in ${r.region}` : ''), [round(dx), round(dy)])
      }
      const dw = r.rect[2] - e.rect[2]
      if (r.text === e.text && dw < -rule.box) add('resized', region, subject, r, e, `Rust's words ${round(-dw)} px narrower`, [round(dw), 0])
      const textAlpha = channels(e.color)?.[3] ?? 0
      if (textAlpha > 0 && colourGap(r.color, e.color) > rule.colour) {
        add('text-colour', region, subject, r, e, `Rust ${r.color}, Electron ${e.color}`, [r.color])
      }
    } else if (e.kind === 'ring') {
      // The labelled pair already compares the box. Measure the stroke itself, not its box again.
      const dw = round(r.ring.width - e.ring.width)
      if (Math.abs(dw) > RING_WIDTH_TOLERANCE) add('resized', region, subject, r, e, `ring width Rust ${r.ring.width}, Electron ${e.ring.width}`, [dw])
      if (colourGap(r.ring.color, e.ring.color) > rule.colour) add('fill', region, subject, r, e, `ring Rust ${r.ring.color}, Electron ${e.ring.color}`, [r.ring.color])
      continue
    } else {
      const d = [0, 1, 2, 3].map((i) => r.rect[i] - e.rect[i])
      d[0] -= off.dx; d[1] -= off.dy
      if (Math.abs(d[0]) > rule.box || Math.abs(d[1]) > rule.box) add('moved', region, subject, r, e, `dx ${round(d[0])}, dy ${round(d[1])}${shiftNote}`, [round(d[0]), round(d[1])])
      if (Math.abs(d[2]) > rule.box || Math.abs(d[3]) > rule.box) add('resized', region, subject, r, e, `dw ${round(d[2])}, dh ${round(d[3])}`, [round(d[2]), round(d[3])])
      if (e.kind === 'keyed' && colourGap(r.fill, e.fill) > rule.colour) add('fill', region, subject, r, e, `Rust ${r.fill}, Electron ${e.fill}`, [r.fill])
    }
    const against = groundAgainst(rule, r, e)
    if (against && colourGap(r.ground, against, false) > rule.colour) {
      add('ground', region, subject, r, e, `Rust ${r.ground}, Electron ${against}` + (against !== e.ground ? ` (its own ${ownLayers(e.groundLayers).map((l) => l.color + ' at ' + l.at).join(' over ')} over Rust's region ground)` : ''), [r.ground])
    }
  }

  // Stable order and identity: the nth mismatch of one kind on one subject in a scene.
  out.sort((a, b) => REGIONS.indexOf(a.region) - REGIONS.indexOf(b.region) || KINDS.indexOf(a.kind) - KINDS.indexOf(b.kind) ||
    readingOrder({ rect: (a.electron ?? a.rust)?.rect ?? [0, 0, 0, 0] }, { rect: (b.electron ?? b.rust)?.rect ?? [0, 0, 0, 0] }))
  const seen = new Map()
  for (const m of out) {
    const base = [m.scene, m.kind, m.subject].join('|')
    const n = (seen.get(base) ?? 0) + 1
    seen.set(base, n)
    m.id = base + '|' + n
  }
  out.shifts = shifts
  return out
}

export function compareScene (tree, dom, scene) {
  return compare(rustItems(tree), electronItems(dom), scene)
}

/* ---------------------------------------------------------------- the register --------------------------------- */

export const REGISTER_COLUMNS = ['scene', 'element', 'difference', 'why', 'decided_by', 'date']
export const REGISTER_PATH = join(dirname(fileURLToPath(import.meta.url)), '..', 'parity', 'differences.tsv')
/** Looks decided to differ, laid over the referee when it is drawn; a dump says which text of it it was drawn with. */
export const DECIDED_PATH = join(dirname(fileURLToPath(import.meta.url)), '..', 'parity', 'decided.css')
export const decidedMark = (css) => createHash('sha256').update(css).digest('hex').slice(0, 16)
/** An Electron dump is fit to compare: drawn from the referee, with this checkout's decided looks over it. */
export function assertDump (dom, scene, decided = readFileSync(DECIDED_PATH, 'utf8')) {
  if (dom.referee !== REFEREE) throw new Error(`${scene}: Electron dump drawn from ${dom.referee}, not the referee`)
  // A checkout from before decided.css has none, and its dumps carry no mark.
  if (dom.decided !== (decided ? decidedMark(decided) : undefined)) throw new Error(`${scene}: Electron dump drawn without this parity/decided.css: draw it again (electron-refs.mjs)`)
}

/**
 * apps/native/parity/differences.tsv: tab-separated, the header row first, `#` lines are comments. Each row approves
 * one difference: `scene` a name or a glob (`*`, `thread-*`), `element` the mismatch's subject (its words, `key:NAME`)
 * as a glob, `region:NAME/<glob>` for that subject inside one region, or `region:NAME` for a whole region; `difference` one of KINDS, or several joined by `|`;
 * `decided_by` names Colin or Big Brother; `date` YYYY-MM-DD. Anything else is an error, never a silent skip.
 */
export function parseRegister (text) {
  const rows = [], errors = []
  let header
  String(text).split('\n').forEach((line, n) => {
    if (!line.trim() || line.startsWith('#')) return
    const cells = line.split('\t')
    if (!header) {
      header = cells
      if (cells.join('\t') !== REGISTER_COLUMNS.join('\t')) errors.push(`line ${n + 1}: header must be ${REGISTER_COLUMNS.join(', ')}`)
      return
    }
    if (cells.length !== REGISTER_COLUMNS.length) { errors.push(`line ${n + 1}: ${cells.length} cells, not ${REGISTER_COLUMNS.length}`); return }
    const row = Object.fromEntries(REGISTER_COLUMNS.map((c, i) => [c, cells[i].trim()]))
    row.line = n + 1
    if (REGISTER_COLUMNS.some((c) => !row[c])) errors.push(`line ${n + 1}: an empty cell`)
    const kinds = row.difference.split('|')
    if (kinds.some((k) => !REGISTER_KINDS.includes(k))) errors.push(`line ${n + 1}: difference ${row.difference} is not one of ${REGISTER_KINDS.join(', ')}`)
    if (!/^\d{4}-\d{2}-\d{2}$/.test(row.date)) errors.push(`line ${n + 1}: date ${row.date} is not YYYY-MM-DD`)
    if (!/\b(Colin|Big Brother)\b/.test(row.decided_by)) errors.push(`line ${n + 1}: decided_by must name Colin or Big Brother`)
    if (row.element.startsWith('region:')) {
      const { region, glob: within } = regionPattern(row.element)
      if (!REGIONS.includes(region)) errors.push(`line ${n + 1}: no region ${region}`)
      if (within === '') errors.push(`line ${n + 1}: ${row.element} has no glob after the /`)
    }
    rows.push(row)
  })
  if (!header) errors.push('no header row')
  return { rows, errors }
}

export function readRegister (path = REGISTER_PATH) {
  const { rows, errors } = parseRegister(readFileSync(path, 'utf8'))
  if (errors.length) throw new Error(path + ': ' + errors.join('; '))
  return rows
}

const glob = (pattern, value) => new RegExp('^' + pattern.split('*').map((s) => s.replace(/[.+?^${}()|[\]\\]/g, '\\$&')).join('.*') + '$').test(value)
/** `scene`: globs joined by commas; one starting with ! takes scenes out (`*,!*-light`: every dark scene). */
export const sceneMatches = (pattern, scene) => {
  const parts = pattern.split(',').map((p) => p.trim())
  return parts.some((p) => !p.startsWith('!') && glob(p, scene)) && !parts.some((p) => p.startsWith('!') && glob(p.slice(1), scene))
}
/** `region:NAME` or `region:NAME/<glob>` split: { region, glob } (glob undefined for the whole region). */
export function regionPattern (pattern) {
  const rest = pattern.slice('region:'.length)
  const slash = rest.indexOf('/')
  return slash < 0 ? { region: rest, glob: undefined } : { region: rest.slice(0, slash), glob: rest.slice(slash + 1) }
}
/**
 * `element`:
 *  - `region:NAME/<glob>`: a subject matching the glob, inside that region only (Big Brother's harness review, fix 3);
 *  - `region:NAME`: every mismatch of the row's kinds in the whole region. It is wide: it approves whatever lands there
 *    later, so prefer the scoped form;
 *  - `surface:KEY`: on the Rust element of that key;
 *  - anything else: a glob of the subject, in every region.
 */
export const elementMatches = (pattern, m) => {
  if (pattern.startsWith('region:')) {
    const { region, glob: within } = regionPattern(pattern)
    return region === m.region && (within === undefined || glob(within, m.subject))
  }
  return pattern.startsWith('surface:') ? glob(pattern.slice(8), m.surface ?? '') : glob(pattern, m.subject)
}

/** The register row that approves a mismatch, or undefined. */
export function approvedBy (m, rows) {
  return rows.find((row) => sceneMatches(row.scene, m.scene) && row.difference.split('|').includes(m.kind) && elementMatches(row.element, m))
}

export function withRegister (mismatches, rows) {
  const out = mismatches.map(({ approved, ...m }) => {
    const row = approvedBy(m, rows)
    return row ? { ...m, approved: `differences.tsv:${row.line}` } : m
  })
  out.shifts = mismatches.shifts
  return out
}

/**
 * The register rows that approve nothing in the results given ({ scene: mismatches, the register applied }): a row that
 * approves nothing today will one day approve something nobody looked at (Big Brother's harness review, fix 6). Rows
 * whose every kind is `behaviour` are left out: they approve what no picture shows.
 */
export function deadRows (rows, results) {
  const used = new Set()
  for (const list of Object.values(results)) for (const m of list) if (m.approved) used.add(m.approved)
  return rows.filter((row) => !row.difference.split('|').every((k) => k === 'behaviour') && !used.has(`differences.tsv:${row.line}`))
}
export const deadRowWarnings = (rows, results) => deadRows(rows, results).map((row) =>
  `WARNING: register row differences.tsv:${row.line} approves nothing in the ${Object.keys(results).length} scene(s) compared ` +
  `(${Object.keys(results).sort().join(', ')}): ${row.scene}\t${row.element}\t${row.difference}`)

/* ---------------------------------------------------------------- output --------------------------------------- */

export function summary (mismatches) {
  const open = mismatches.filter((m) => !m.approved)
  const byKind = Object.fromEntries(KINDS.map((k) => [k, open.filter((m) => m.kind === k).length]).filter(([, n]) => n))
  return { total: mismatches.length, approved: mismatches.length - open.length, open: open.length, byKind }
}

const cell = (v) => String(v ?? '').replace(/[\t\n]/g, ' ')
export function toTsv (mismatches) {
  const lines = Object.entries(mismatches.shifts ?? {}).map(([region, s]) => `# ${region}: Rust's elements sit dx ${s.dx}, dy ${s.dy} from Electron's (median of ${s.matched})`)
  lines.push(['region', 'kind', 'subject', 'detail', 'rust_rect', 'electron_rect', 'approved'].join('\t'))
  for (const m of mismatches) {
    lines.push([m.region, m.kind, m.subject, m.detail, m.rust?.rect?.join(','), m.electron?.rect?.join(','), m.approved ?? ''].map(cell).join('\t'))
  }
  return lines.join('\n') + '\n'
}

export function writeResult (dir, scene, mismatches, extra = {}) {
  mkdirSync(dir, { recursive: true })
  const result = { scene, referee: REFEREE, ...extra, counts: summary(mismatches), shifts: mismatches.shifts ?? {}, mismatches }
  writeFileSync(join(dir, scene + '.mismatches.json'), JSON.stringify(result, null, 1) + '\n')
  writeFileSync(join(dir, scene + '.mismatches.tsv'), toTsv(mismatches))
  return result
}

/** electron-refs.mjs's last step: each scene's rust/NAME.tree.json against electron/NAME.dom.json, results beside them. */
export function compareFolder (sheets, scenes, registerPath = REGISTER_PATH) {
  const rows = readRegister(registerPath)
  const results = {}
  for (const scene of scenes) {
    const tree = JSON.parse(readFileSync(join(sheets, 'rust', scene + '.tree.json'), 'utf8'))
    const dom = JSON.parse(readFileSync(join(sheets, 'electron', scene + '.dom.json'), 'utf8'))
    if (dom.referee !== REFEREE) throw new Error(`${scene}: Electron dump drawn from ${dom.referee}, not the referee ${REFEREE}`)
    results[scene] = writeResult(join(sheets, 'compare'), scene, withRegister(compareScene(tree, dom, scene), rows))
  }
  return results
}

/**
 * One Rust scene's tree, drawn as electron-refs.mjs and picture-lock.sh draw it: the release binary's headless scene
 * mode (a build with `--features tooling`) at one second and 1x, under the isolated runner (empty HOME: never this Mac's own fonts or teammates).
 */
// Electron's Home was captured with its accounts read and a teammate chosen: the Rust scene in that same state, which is
// the `rustScene` electron-refs.mjs draws for it. The plain `home` scene is still waiting for its accounts.
const RUST_TWINS = { home: 'home-reference' }

export function renderRustTree (bin, scene, dir) {
  if (!existsSync(bin)) throw new Error('no locust-native binary at ' + bin)
  mkdirSync(dir, { recursive: true })
  const tree = join(dir, scene + '.tree.json')
  const run = spawnSync('python3', [join(NATIVE, 'scripts', 'isolated-test-runner.py'), bin, '--scene', RUST_TWINS[scene] ?? scene, '--snap', join(dir, scene + '.png'),
    '--tree', tree, '--at', '1', '--scale', '1'], { cwd: NATIVE, stdio: ['ignore', 'ignore', 'inherit'] })
  if (run.status !== 0) throw new Error(`rust render of ${scene} failed (${run.status})`)
  return JSON.parse(readFileSync(tree, 'utf8'))
}

/* ---------------------------------------------------------------- command line --------------------------------- */

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2)
  const option = (name) => { const i = args.indexOf(name); return i < 0 ? undefined : args[i + 1] }
  try {
    const rustPath = option('--rust'), domPath = option('--electron'), scene = option('--scene')
    if (!rustPath || !domPath || !scene) throw new Error('usage: --rust TREE --electron DOM --scene NAME [--register TSV] [--out DIR]')
    const rows = readRegister(option('--register') ?? REGISTER_PATH)
    const tree = JSON.parse(readFileSync(rustPath, 'utf8'))
    const dom = JSON.parse(readFileSync(domPath, 'utf8'))
    const out = option('--out') ?? join(dirname(resolve(domPath)), '..', 'compare')
    const result = writeResult(out, scene, withRegister(compareScene(tree, dom, scene), rows))
    console.log(`${scene}: ${result.counts.open} open, ${result.counts.approved} approved ${JSON.stringify(result.counts.byKind)}`)
    for (const line of deadRowWarnings(rows, { [scene]: result.mismatches })) console.log(line)
  } catch (error) {
    console.error('parity-compare: ' + error.message)
    process.exit(2)
  }
}
