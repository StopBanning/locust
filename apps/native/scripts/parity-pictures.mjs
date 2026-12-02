#!/usr/bin/env node
// A picture commit is a parity event. A pinned picture (apps/native/pictures/NAME.png) holds Rust to Rust: re-pinning
// one accepts whatever Rust now draws, so a commit that adds or changes one must carry that scene's element compare
// against Electron, with every mismatch gone or covered by a register row (Big Brother's parity review, "a re-pin is a
// parity event"; settings.png was re-pinned four times while its Boot screen row stood where Electron has Send button).
//
//   node scripts/parity-pictures.mjs (--commit SHA | --range BASE..HEAD)
//        (--results DIR | --electron DIR --head-bin BIN [--work DIR])
//
// For each pictures/NAME.png the commit(s) add or change:
//  - NAME needs an Electron twin (a SCENES entry in electron-refs.mjs): a picture with no twin cannot be judged, so it
//    cannot be pinned;
//  - its compare: DIR/NAME.mismatches.json from --results (electron-refs.mjs's SHEETS/compare), or drawn now from the
//    Electron dump in --electron and the release binary --head-bin;
//  - every mismatch must be approved by the register. The register applied is the one before the change unless the
//    change's new rows carry PARITY_REGISTER_APPROVED (parity-ratchet.mjs, "THE REGISTER").
// Exit 0: no picture changed, or every changed one matches Electron or is approved. 1: a picture fails. 2: bad input.

import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { NATIVE, REFEREE, compareScene, renderRustTree, withRegister, writeResult } from './parity-compare.mjs'
import { chooseRegister, registerAt, rowsOf } from './parity-ratchet.mjs'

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

/**
 * The verdict for each changed picture: { scene, ok, why, open }. results: { scene: mismatches } already compared (or a
 * function scene -> mismatches); rows: the register to apply; twins: electronScenes().
 */
export function judge (scenes, results, rows, twins) {
  return scenes.map((scene) => {
    if (!twins.includes(scene)) return { scene, ok: false, why: 'no Electron twin in electron-refs.mjs SCENES: it cannot be judged, so it cannot be pinned', open: [] }
    const list = typeof results === 'function' ? results(scene) : results[scene]
    if (!list) return { scene, ok: false, why: 'no element compare for this scene', open: [] }
    const open = withRegister(list, rows).filter((m) => !m.approved)
    return { scene, ok: open.length === 0, why: open.length ? `${open.length} mismatch(es) against Electron, not in the register` : 'matches Electron (or approved)', open }
  })
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2)
  const option = (name) => { const i = args.indexOf(name); return i < 0 ? undefined : args[i + 1] }
  let verdicts, register
  try {
    const range = option('--commit') ? [option('--commit') + '^', option('--commit')] : option('--range')?.split('..')
    if (!range || range.length !== 2 || !range[0] || !range[1]) throw new Error('usage: --commit SHA or --range BASE..HEAD')
    const changed = execFileSync('git', ['diff', '--name-only', '--diff-filter=ACMR', range[0], range[1], '--', ':(top)apps/native/pictures'],
      { cwd: NATIVE, encoding: 'utf8' }).split('\n').filter(Boolean)
    const scenes = pinnedPictures(changed)
    if (!scenes.length) { console.log('parity-pictures: no pinned picture changed'); process.exit(0) }
    register = chooseRegister(rowsOf(registerAt(range[0]), 'base register'), rowsOf(registerAt(range[1]), 'HEAD register'))
    const script = execFileSync('git', ['show', range[1] + ':apps/native/scripts/electron-refs.mjs'], { cwd: NATIVE, encoding: 'utf8' })
    const resultsDir = option('--results')
    const work = resolve(option('--work') ?? join(process.env.HOME, 'work', 'scratch', 'parity-pictures'))
    const results = (scene) => {
      const saved = resultsDir && join(resultsDir, scene + '.mismatches.json')
      if (saved && existsSync(saved)) {
        const result = JSON.parse(readFileSync(saved, 'utf8'))
        if (result.referee !== REFEREE) throw new Error(`${saved} was drawn against ${result.referee}, not the referee`)
        return result.mismatches
      }
      const dom = option('--electron') && join(option('--electron'), scene + '.dom.json')
      if (!dom || !existsSync(dom) || !option('--head-bin')) return undefined
      const tree = renderRustTree(option('--head-bin'), scene, join(work, 'rust'))
      return writeResult(join(work, 'compare'), scene, compareScene(tree, JSON.parse(readFileSync(dom, 'utf8')), scene)).mismatches
    }
    verdicts = judge(scenes, results, register.rows, electronScenes(script))
  } catch (error) {
    console.error('parity-pictures: ' + error.message)
    process.exit(2)
  }
  if (register.refused) console.log(`REGISTER: ${register.changed.length} row(s) added without PARITY_REGISTER_APPROVED; the base's rows were applied`)
  for (const v of verdicts) {
    console.log(`${v.ok ? 'ok' : 'FAIL'}: ${v.scene}: ${v.why}`)
    for (const m of v.open) console.log(`  ${m.region}\t${m.kind}\t${m.subject}\t${m.detail}`)
  }
  process.exit(verdicts.every((v) => v.ok) && !register.refused ? 0 : 1)
}
