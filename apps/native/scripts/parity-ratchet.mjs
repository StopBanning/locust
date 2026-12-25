#!/usr/bin/env node
// The parity ratchet: the element compare on the base and on HEAD, and a failure for any mismatch HEAD has that the
// base does not, unless a register row approves it. Mismatches may only go down. It needs no judgement about which
// scenes a change touches: it runs every scene with an Electron twin (Big Brother's parity review, rule 3).
//
//   node scripts/parity-ratchet.mjs --base DIR --head DIR [--base-ref REF | --base-register TSV] [--register TSV]
//       DIR: compare results (NAME.mismatches.json, as electron-refs.mjs writes into SHEETS/compare).
//   node scripts/parity-ratchet.mjs --electron DIR --base-bin BIN --head-bin BIN [--scenes a,b] [--work DIR] ...
//       DIR: Electron dumps (NAME.dom.json, electron-refs.mjs's SHEETS/electron). The Electron side is the referee's,
//       the same for base and head, so only the Rust side is drawn twice: each binary's --tree, compared to it.
//       After a change to parity/decided.css, --base-electron DIR names the dumps drawn with the base's own text of it.
//
// The Electron dumps come from `node scripts/electron-refs.mjs` (Mac, offscreen); BIN is a release build of each side
// with the test tooling (`python3 scripts/gentle-cargo.py build --release --features tooling`, one in a scratch
// checkout of the base; a base from before round 32 has no such feature and needs none).
//
// A mismatch counts as the base's when the base has one of the same scene, region, kind, words (and place among repeats), and
// HEAD's is no worse (noWorse, signed): a move or size within the region's tolerance of the base's own or of zero, a
// region's shift or step no farther from zero and on the same side, a colour within the tolerance of the base's colour, the
// same other words. Anything else is new.
//
// THE REGISTER: lanes never write a row. The rows HEAD's apps/native/parity/differences.tsv adds or changes against the
// base's are a failure of their own unless PARITY_REGISTER_APPROVED names the decision that approved them (the main chat
// with Big Brother, or Colin), and without it the base's rows are the ones applied: a lane cannot approve its own
// mismatch by writing a row. The base's register always comes from the base: --base-register TSV, or the register at
// --base-ref REF, or, with neither, at `git merge-base HEAD stopbanning/exec/native-engine` (BASE_BRANCH). There is no
// fallback to HEAD's own register: when no base can be found the run fails (exit 2). lane-check never sets
// PARITY_REGISTER_APPROVED; only the main chat does, in the commit that lands a decided row.
//
// parity/decided.css, the looks decided to differ that have a size or a colour, needs the same approval to change.
//
// Exit 0: nothing new. 1: new mismatches or an unapproved register change. 2: the run itself could not be made.

import { execFileSync } from 'node:child_process'
import { readFileSync, readdirSync, writeFileSync, mkdirSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  DECIDED_PATH, NATIVE, REFEREE, REGION_RULES, RING_WIDTH_TOLERANCE, REGISTER_PATH, assertDump, colourGap, compareScene, deadRowWarnings, parseRegister, renderRustTree, withRegister, writeResult
} from './parity-compare.mjs'

const MEASURED = new Set(['moved', 'resized'])
const COLOURED = new Set(['text-colour', 'ground', 'fill'])

/**
 * Whether HEAD's mismatch is no worse than the base's of the same id. Every measure is signed: an element 30 px low that
 * jumps to 30 px high moved 60 px, and is worse.
 *  - a residual (moved, resized: measured after the region's shift) passes within the region's `box` of the base's
 *    residual, or within `box` of zero;
 *  - a region's `shifted` or `stepped` passes when each axis is no farther from zero than the base's and has not flipped sign
 *    (SHIFT_SLACK only absorbs rounding), so fixing the source of a 30 px offset is one item getting better;
 *  - a colour within the region's tolerance of the base's colour; other words must be the same other words.
 */
export const SHIFT_SLACK = 0.01
export function noWorse (head, base) {
  const rule = REGION_RULES[head.region] ?? REGION_RULES.content
  if (head.region !== base.region) return false
  const pairs = (head.measure ?? []).map((v, i) => [v ?? 0, base.measure?.[i] ?? 0])
  if (head.kind === 'shifted' || head.kind === 'stepped') {
    return pairs.every(([h, b]) => Math.abs(h) <= Math.abs(b) + SHIFT_SLACK && !(h * b < 0))
  }
  if (MEASURED.has(head.kind)) {
    const tolerance = head.kind === 'resized' && head.subject?.startsWith('ring:') ? RING_WIDTH_TOLERANCE : rule.box
    return pairs.every(([h, b]) => Math.abs(h - b) <= tolerance || Math.abs(h) <= tolerance)
  }
  if (COLOURED.has(head.kind)) return colourGap(head.measure?.[0], base.measure?.[0]) <= rule.colour
  if (head.kind === 'words') return head.measure?.[0] === base.measure?.[0]
  return true
}

// A subject can appear in two places: the sidebar title and the same prompt in the thread.
// The dump's global ordinal can change when one clears. Count within a region instead;
// neither a move between regions nor a worse measurement may inherit the other baseline.
function byRegionOccurrence (list) {
  const seen = new Map()
  return new Map(list.map((m) => {
    const group = JSON.stringify([m.region, m.kind, m.subject])
    const ordinal = (seen.get(group) ?? 0) + 1
    seen.set(group, ordinal)
    return [group + ':' + ordinal, m]
  }))
}

/**
 * base, head: { scene: [mismatch] }. rows: the register to apply. Returns the new mismatches (failures), the base's
 * that are gone, and the scenes the base had and HEAD lost (a scene dropped is never a way out).
 */
export function ratchet (base, head, rows) {
  const failures = [], gone = [], lostScenes = [], applied = {}
  for (const scene of Object.keys(base)) if (!(scene in head)) lostScenes.push(scene)
  for (const [scene, list] of Object.entries(head)) {
    const before = byRegionOccurrence(base[scene] ?? [])
    applied[scene] = withRegister(list, rows)
    const now = byRegionOccurrence(applied[scene])
    for (const [key, m] of now) {
      if (m.approved) continue
      const was = before.get(key)
      if (!was || !noWorse(m, was)) failures.push(was ? { ...m, was: was.detail } : m)
    }
    for (const [key, m] of before) if (!now.has(key)) gone.push(m)
  }
  // Rows that approve nothing on HEAD: a warning, never a failure (fix 6).
  return { failures, gone, lostScenes, warnings: deadRowWarnings(rows, applied) }
}

const key = (row) => [row.scene, row.element, row.difference, row.why, row.decided_by, row.date].join('\t')
/** The rows HEAD's register adds or changes against the base's. */
export function registerChange (baseRows, headRows) {
  const had = new Set(baseRows.map(key))
  return headRows.filter((row) => !had.has(key(row)))
}

/** Which rows apply, and whether the register itself fails: lanes never write a row (see the header). */
export function chooseRegister (baseRows, headRows, approval = process.env.PARITY_REGISTER_APPROVED) {
  const changed = registerChange(baseRows, headRows)
  const removed = registerChange(headRows, baseRows)
  if (!changed.length) return { rows: headRows, changed, removed, refused: false }
  if (approval && approval.trim()) return { rows: headRows, changed, removed, refused: false, approval: approval.trim() }
  return { rows: baseRows, changed, removed, refused: true }
}

export function readResults (dir) {
  const out = {}
  for (const file of readdirSync(dir).filter((f) => f.endsWith('.mismatches.json')).sort()) {
    const result = JSON.parse(readFileSync(join(dir, file), 'utf8'))
    if (result.referee !== REFEREE) throw new Error(`${join(dir, file)} was drawn against ${result.referee}, not the referee ${REFEREE}`)
    out[result.scene] = result.mismatches
  }
  return out
}

const git = (args) => execFileSync('git', args, { cwd: NATIVE, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })

/** The branch every lane lands on: the ratchet's base, when none is named, is HEAD's merge-base with it. */
export const BASE_BRANCH = 'stopbanning/exec/native-engine'

/**
 * The register at REF: its apps/native/parity/differences.tsv, or a header alone when that commit has none (it is older
 * than the register). A REF that is not a commit is an error, never an empty register.
 */
export function registerAt (ref) {
  try {
    git(['rev-parse', '--verify', '--quiet', ref + '^{commit}'])
  } catch {
    throw new Error(`base ${ref} is not a commit here`)
  }
  try {
    return git(['show', ref + ':apps/native/parity/differences.tsv'])
  } catch {
    return 'scene\telement\tdifference\twhy\tdecided_by\tdate\n'
  }
}

/** The base commit when none is named: HEAD's merge-base with BASE_BRANCH. No base found is an error. */
export function defaultBaseRef () {
  try {
    return git(['merge-base', 'HEAD', BASE_BRANCH]).trim()
  } catch {
    throw new Error(`no base register: pass --base-ref REF or --base-register TSV (HEAD has no merge-base with ${BASE_BRANCH} here)`)
  }
}

/** The base's register text and where it came from: --base-register, --base-ref, else the merge-base. Never HEAD's own. */
export function baseRegister ({ baseRef, baseRegisterPath }) {
  if (baseRegisterPath) return { text: readFileSync(baseRegisterPath, 'utf8'), from: baseRegisterPath }
  const ref = baseRef ?? defaultBaseRef()
  return { text: registerAt(ref), from: baseRef ? ref : `${ref} (merge-base with ${BASE_BRANCH})` }
}
export const rowsOf = (text, where) => {
  const { rows, errors } = parseRegister(text)
  if (errors.length) throw new Error(where + ': ' + errors.join('; '))
  return rows
}

/**
 * parity/decided.css is the register's other half (its header says why), so a change to it needs an approval too: the
 * words that refuse HEAD's text, or nothing. `base` is the base commit's text, empty when it has none.
 */
export function decidedRefusal (base, head, approval = process.env.PARITY_REGISTER_APPROVED) {
  if (base === head || approval?.trim()) return ''
  return 'DECIDED: parity/decided.css changed without an approval (PARITY_REGISTER_APPROVED names the decision).'
}
const decidedAt = (ref) => { try { return git(['show', ref + ':apps/native/parity/decided.css']) } catch { return '' } }

/**
 * Both sides from Electron's dumps and two binaries; results under work/base and work/head. A change to decided.css moves
 * the referee, so the base is then measured against the dumps drawn with its own text (`baseElectron`, `baseDecided`):
 * against HEAD's it would look worse than it was, and hide what HEAD got wrong.
 */
export function drawBoth ({ electron, baseElectron = electron, baseBin, headBin, scenes, work, baseDecided }) {
  const names = scenes ?? readdirSync(electron).filter((f) => f.endsWith('.dom.json')).map((f) => f.slice(0, -9)).sort()
  const sides = {}
  for (const [side, bin, dumps, decided] of [['base', baseBin, baseElectron, baseDecided], ['head', headBin, electron]]) {
    sides[side] = {}
    for (const scene of names) {
      const dom = JSON.parse(readFileSync(join(dumps, scene + '.dom.json'), 'utf8'))
      assertDump(dom, scene, decided)
      const tree = renderRustTree(bin, scene, join(work, side, 'rust'))
      sides[side][scene] = writeResult(join(work, side, 'compare'), scene, compareScene(tree, dom, scene)).mismatches
    }
  }
  return sides
}

export function report ({ failures, gone, lostScenes, warnings = [] }, register) {
  const lines = [...warnings]
  if (register.refused) {
    lines.push(`REGISTER: ${register.changed.length} row(s) added or changed without an approval. Lanes never write a register row;`)
    lines.push('  propose it in your report. The base\'s rows were applied. Rows:')
    for (const row of register.changed) lines.push(`  ${row.scene}\t${row.element}\t${row.difference}`)
  } else if (register.approval) {
    lines.push(`register: ${register.changed.length} new row(s) applied, approved as: ${register.approval}`)
  }
  for (const scene of lostScenes) lines.push(`LOST: ${scene} is compared on the base and not on HEAD`)
  for (const m of failures) {
    lines.push(`NEW: ${m.scene}\t${m.region}\t${m.kind}\t${m.subject}\t${m.detail}` + (m.was ? `\t(base: ${m.was})` : ''))
  }
  lines.push(`ratchet: ${failures.length} new, ${gone.length} gone, ${lostScenes.length} scene(s) lost` +
    (register.refused ? ', register change refused' : ''))
  return lines.join('\n')
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2)
  const option = (name) => { const i = args.indexOf(name); return i < 0 ? undefined : args[i + 1] }
  let base, head, register, undecided, baseDecided
  try {
    const headRows = rowsOf(readFileSync(option('--register') ?? REGISTER_PATH, 'utf8'), 'HEAD register')
    const baseRows = baseRegister({ baseRef: option('--base-ref'), baseRegisterPath: option('--base-register') })
    register = chooseRegister(rowsOf(baseRows.text, 'base register'), headRows)
    console.log(`base register: ${baseRows.from}`)
    if (!option('--base-register')) baseDecided = decidedAt(option('--base-ref') ?? defaultBaseRef())
    undecided = baseDecided === undefined ? '' : decidedRefusal(baseDecided, readFileSync(DECIDED_PATH, 'utf8'))
    if (undecided) console.log(undecided)
    if (option('--electron')) {
      const work = resolve(option('--work') ?? join(process.env.HOME, 'work', 'scratch', 'parity-ratchet'))
      const sides = drawBoth({ electron: option('--electron'), baseElectron: option('--base-electron'), baseDecided, baseBin: option('--base-bin'), headBin: option('--head-bin'),
        scenes: option('--scenes')?.split(','), work })
      base = sides.base; head = sides.head
      console.log(`drawn into ${work}`)
    } else if (option('--base') && option('--head')) {
      base = readResults(option('--base')); head = readResults(option('--head'))
    } else {
      throw new Error('usage: --base DIR --head DIR, or --electron DIR --base-bin BIN --head-bin BIN (see the header)')
    }
    if (!Object.keys(head).length) throw new Error('no compare results on HEAD')
  } catch (error) {
    console.error('parity-ratchet: ' + error.message)
    process.exit(2)
  }
  const outcome = ratchet(base, head, register.rows)
  console.log(report(outcome, register))
  if (option('--json')) {
    mkdirSync(resolve(option('--json'), '..'), { recursive: true })
    writeFileSync(option('--json'), JSON.stringify({ ...outcome, register: { refused: register.refused, changed: register.changed } }, null, 1))
  }
  process.exit(outcome.failures.length || outcome.lostScenes.length || register.refused || undecided ? 1 : 0)
}
