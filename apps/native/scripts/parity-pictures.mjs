#!/usr/bin/env node
// A picture commit is a parity event. A pinned picture (apps/native/pictures/NAME.png) holds Rust to Rust: re-pinning
// one accepts whatever Rust now draws, so a commit that adds or changes one is judged against Electron (Big Brother's
// parity review, "a re-pin is a parity event"; settings.png was re-pinned four times while its Boot screen row stood
// where Electron has Send button).
//
//   node scripts/parity-pictures.mjs (--commit SHA | --range BASE..HEAD)
//        (--base-results DIR --results DIR | --electron DIR --base-bin BIN --head-bin BIN [--work DIR])
//
// THE RE-PIN RULE (Big Brother's harness review, fix 7, and his answer to Q4). For each pictures/NAME.png the change
// adds or alters:
//  - NAME needs an Electron twin (a SCENES entry in electron-refs.mjs): a picture with no twin cannot be judged;
//  - its compare on the base and on HEAD: DIR/NAME.mismatches.json from --base-results and --results (electron-refs.mjs's
//    SHEETS/compare, one run per side), or drawn now from the Electron dump in --electron and each side's release binary;
//  - the scene passes the ratchet against the base (parity-ratchet.mjs): no new mismatch, none worse;
//  - the commit carries the compare: the last commit in the range that changes the picture has the line
//    `compare: NAME N open, M approved` in its message (as electron-refs.mjs prints it), with N the open count this check
//    finds;
//  - a scene listed in parity/judged.tsv (at the base or at HEAD: taking one out does not loosen it) has been re-judged,
//    so it must have no open mismatch at all.
// A count alone is not the rule (fix one, break another, same count); the ratchet's ids are. Freezing every re-pin would
// teach people to skip pins. The register applied is the base's unless the change's new rows carry
// PARITY_REGISTER_APPROVED (parity-ratchet.mjs, "THE REGISTER").
// Exit 0: no picture changed, or every changed one passes. 1: a picture fails. 2: bad input.

import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { NATIVE, REFEREE, assertDump, compareScene, renderRustTree, withRegister, writeResult } from './parity-compare.mjs'
import { chooseRegister, ratchet, registerAt, rowsOf } from './parity-ratchet.mjs'

/** The pinned pictures among changed paths (repository-relative): apps/native/pictures/NAME.png, not electron/, .new or .diff. */
export function pinnedPictures (paths) {
  return paths.map((p) => /^apps\/native\/pictures\/([a-z0-9-]+)\.png$/.exec(p.trim())?.[1])
    .filter((name) => name && !/\.(new|diff)$/.test(name))
}

/** The scene names electron-refs.mjs's SCENES map draws (its full-window scenes, the ones a picture can be judged by). */
export function electronScenes (script = readFileSync(join(NATIVE, 'scripts', 'electron-refs.mjs'), 'utf8')) {
  const start = script.indexOf('\nconst SCENES = {')
  if (start < 0) throw new Error('electron-refs.mjs has no SCENES map')
  const body = script.slice(start, script.indexOf('\n}\n', start))
  return [...body.matchAll(/^ {2}'?([a-z0-9-]+)'?: \{/gm)].map((m) => m[1])
}

export const JUDGED_PATH = join(NATIVE, 'parity', 'judged.tsv')
/** parity/judged.tsv: `scene` and `date` (YYYY-MM-DD), tab-separated, the header first, `#` lines are comments. */
export function parseJudged (text) {
  const scenes = [], errors = []
  let header
  String(text).split('\n').forEach((line, n) => {
    if (!line.trim() || line.startsWith('#')) return
    const cells = line.split('\t').map((c) => c.trim())
    if (!header) {
      header = cells
      if (cells.join('\t') !== 'scene\tdate') errors.push(`line ${n + 1}: header must be scene, date`)
      return
    }
    if (cells.length !== 2 || !/^[a-z0-9-]+$/.test(cells[0]) || !/^\d{4}-\d{2}-\d{2}$/.test(cells[1])) {
      errors.push(`line ${n + 1}: needs a scene name and a YYYY-MM-DD date`)
      return
    }
    scenes.push(cells[0])
  })
  if (!header) errors.push('no header row')
  return { scenes, errors }
}

/** The judged scenes at REF (none when that commit has no judged.tsv). */
export function judgedAt (ref) {
  let text
  try {
    text = execFileSync('git', ['show', ref + ':apps/native/parity/judged.tsv'], { cwd: NATIVE, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })
  } catch {
    return []
  }
  const { scenes, errors } = parseJudged(text)
  if (errors.length) throw new Error(`judged.tsv at ${ref}: ` + errors.join('; '))
  return scenes
}

/** The compare the commit carries for SCENE: `compare: SCENE N open` in the last commit of the range changing its picture. */
export function carriedIn (message, scene) {
  const m = new RegExp('^compare: ' + scene.replace(/[-]/g, '\\-') + ' (\\d+) open\\b', 'm').exec(String(message ?? ''))
  return m ? { open: Number(m[1]) } : undefined
}

/**
 * The verdict for each changed picture: { scene, ok, why, open, failures }. results: { base, head }, each { scene:
 * mismatches } or a function scene -> mismatches; rows: the register to apply; twins: electronScenes(); judged: the
 * re-judged scenes; carried: { scene: { open } } as carriedIn found it.
 */
export function judge (scenes, results, rows, twins, judged = [], carried = {}) {
  const get = (side, scene) => typeof side === 'function' ? side(scene) : side?.[scene]
  return scenes.map((scene) => {
    const fail = (why) => ({ scene, ok: false, why, open: [], failures: [] })
    if (!twins.includes(scene)) return fail('no Electron twin in electron-refs.mjs SCENES: it cannot be judged, so it cannot be pinned')
    const head = get(results.head, scene)
    if (!head) return fail('no element compare for this scene')
    const base = get(results.base, scene)
    if (!base) return fail('no element compare on the base: the re-pin cannot be held to the ratchet')
    const open = withRegister(head, rows).filter((m) => !m.approved)
    const { failures } = ratchet({ [scene]: base }, { [scene]: head }, rows)
    const why = []
    if (failures.length) why.push(`${failures.length} mismatch(es) new or worse against the base`)
    if (judged.includes(scene) && open.length) why.push(`re-judged (parity/judged.tsv), so it must have no open mismatch: ${open.length} open`)
    const line = carried[scene]
    if (!line) why.push(`the commit does not carry the compare: put \`compare: ${scene} ${open.length} open, ...\` (electron-refs.mjs prints it) in its message`)
    else if (line.open !== open.length) why.push(`the commit carries a compare of ${line.open} open; this check finds ${open.length}`)
    return {
      scene, ok: why.length === 0, open, failures,
      why: why.length ? why.join('; ') : `passes the ratchet against the base, ${open.length} open` + (judged.includes(scene) ? ' (re-judged)' : '')
    }
  })
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2)
  const option = (name) => { const i = args.indexOf(name); return i < 0 ? undefined : args[i + 1] }
  let verdicts, register
  try {
    const range = option('--commit') ? [option('--commit') + '^', option('--commit')] : option('--range')?.split('..')
    if (!range || range.length !== 2 || !range[0] || !range[1]) throw new Error('usage: --commit SHA or --range BASE..HEAD')
    const git = (list) => execFileSync('git', list, { cwd: NATIVE, encoding: 'utf8' })
    const changed = git(['diff', '--name-only', '--diff-filter=ACMR', range[0], range[1], '--', ':(top)apps/native/pictures']).split('\n').filter(Boolean)
    const scenes = pinnedPictures(changed)
    if (!scenes.length) { console.log('parity-pictures: no pinned picture changed'); process.exit(0) }
    register = chooseRegister(rowsOf(registerAt(range[0]), 'base register'), rowsOf(registerAt(range[1]), 'HEAD register'))
    const judged = [...new Set([...judgedAt(range[0]), ...judgedAt(range[1])])]
    const script = git(['show', range[1] + ':apps/native/scripts/electron-refs.mjs'])
    const work = resolve(option('--work') ?? join(process.env.HOME, 'work', 'scratch', 'parity-pictures'))
    const side = (name, dirOption, binOption) => (scene) => {
      const saved = option(dirOption) && join(option(dirOption), scene + '.mismatches.json')
      if (saved && existsSync(saved)) {
        const result = JSON.parse(readFileSync(saved, 'utf8'))
        if (result.referee !== REFEREE) throw new Error(`${saved} was drawn against ${result.referee}, not the referee`)
        return result.mismatches
      }
      const dom = option('--electron') && join(option('--electron'), scene + '.dom.json')
      if (!dom || !existsSync(dom) || !option(binOption)) return undefined
      const drawn = JSON.parse(readFileSync(dom, 'utf8'))
      assertDump(drawn, scene)
      const tree = renderRustTree(option(binOption), scene, join(work, name, 'rust'))
      return writeResult(join(work, name, 'compare'), scene, compareScene(tree, drawn, scene)).mismatches
    }
    const carried = Object.fromEntries(scenes.map((scene) => [scene,
      carriedIn(git(['log', '-1', '--format=%B', range[0] + '..' + range[1], '--', `:(top)apps/native/pictures/${scene}.png`]), scene)]))
    verdicts = judge(scenes, { base: side('base', '--base-results', '--base-bin'), head: side('head', '--results', '--head-bin') },
      register.rows, electronScenes(script), judged, carried)
  } catch (error) {
    console.error('parity-pictures: ' + error.message)
    process.exit(2)
  }
  if (register.refused) console.log(`REGISTER: ${register.changed.length} row(s) added without PARITY_REGISTER_APPROVED; the base's rows were applied`)
  for (const v of verdicts) {
    console.log(`${v.ok ? 'ok' : 'FAIL'}: ${v.scene}: ${v.why}`)
    for (const m of v.failures) console.log(`  NEW: ${m.region}\t${m.kind}\t${m.subject}\t${m.detail}` + (m.was ? `\t(base: ${m.was})` : ''))
    if (!v.ok) for (const m of v.open) console.log(`  open: ${m.region}\t${m.kind}\t${m.subject}\t${m.detail}`)
  }
  process.exit(verdicts.every((v) => v.ok) && !register.refused ? 0 : 1)
}
