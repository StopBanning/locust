#!/usr/bin/env node
// Electron's reference pictures for the Rust window's locked scenes (picture_tests.rs LOCKED): the Electron renderer,
// drawn headless in the same made-up state as each Rust scene, beside the Rust render and their difference.
//
//   node scripts/electron-refs.mjs [--only empty,people] [--deps <node_modules>] [--rust-bin <locust-native>]
//   node scripts/electron-refs.mjs --gemini-reply --out <folder> --sheets <folder> [--gemini-width 1215] [--gemini-height 2050]
//        [--sheets <folder>] [--no-sheets] [--keep]
//   --settings-sections: match Settings sections at their own bounds.
//   --referee <checkout at REFEREE>: draw from that checkout instead of an archive of REFEREE (below).
//   node scripts/electron-refs.mjs --replay <cut.jsonl> --now <ms> [--assume-live] --out <folder>
//   --keep leaves the bundle and main.cjs in the temp folder.
//   --register <tsv>: the register the compare applies (default apps/native/parity/differences.tsv).
//
// What it does, all of it offscreen:
//  1. bundles apps/desktop's own renderer as it was at the referee commit (REFEREE below) with esbuild, behind a
//     made-up `window.desktop`: the real desktopApiOver (shared/desktop-api.ts) over a fake ipcRenderer that answers each call from the scene's
//     state below -- the Rust scene's teammates, conversations and settings, never a real profile;
//  2. opens it in an Electron BrowserWindow with show:false (never on screen), with parity/decided.css laid over its
//     styles, 1215x800 at scale 1 as the Rust
//     pictures are, puts the window where the scene is (a click or two, as a person would) and captures the page into
//     pictures/electron/NAME.png;
//  3. renders the Rust side with the release binary's headless scene mode, which only a build with the test tooling
//     has (`gentle-cargo.py build --release --features tooling`) (`--scene NAME --snap out.png --at 1
//     --scale 1`, through scripts/isolated-test-runner.py, as scripts/picture-lock.sh does) and writes one sheet per
//     scene, Rust | Electron | difference, into --sheets (default ~/work/scratch/evidence/electron-refs), with the
//     share of pixels that differ by more than picture_tests.rs's tolerance (8 levels): pictures for eyes only;
//  4. the element compare (scripts/parity-compare.mjs): each full scene's Rust `--tree` (SHEETS/rust/NAME.tree.json)
//     against the page's own elements (SHEETS/electron/NAME.dom.json, domElements below), matched by their words. The
//     mismatches, each approved or not by apps/native/parity/differences.tsv, go to SHEETS/compare/NAME.mismatches.tsv
//     and .json, which parity-ratchet.mjs and parity-pictures.mjs read. The share of pixels is never the ranking.
//
// Dependencies: Electron, esbuild (vite's) and the renderer's packages come from a node_modules that has them:
// --deps, else LOCUST_ELECTRON_DEPS, else apps/desktop/node_modules when installed, else the main checkout's
// (~/work/locust/apps/desktop/node_modules). The source drawn is always the referee's. Nothing is sent anywhere,
// nothing is signed in to, and no Locust data folder is read: the window's profile is a throwaway folder.

import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { existsSync, realpathSync } from 'node:fs'
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { homedir, tmpdir } from 'node:os'
import { basename, dirname, join, resolve, sep } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { DECIDED_PATH, KEYED, REGISTER_PATH, compareFolder, decidedMark, deadRowWarnings, readRegister } from './parity-compare.mjs'
import { GEMINI_REFEREE, GEMINI_SCENES } from './electron-gemini-referee.mjs'

// CSSOM serializes generated text as a CSS string, which can still contain CSS escapes.
export function parsePseudoContent(content) {
  const quoted = /^("(?:[^"\\\n\r\f]|\\[^\n\r\f])*"|'(?:[^'\\\n\r\f]|\\[^\n\r\f])*')$/.exec(content)
  if (!quoted) return undefined
  const text = content.slice(1, -1).replace(/\\(?:([\da-f]{1,6})(?:\r\n|[\t\n\r\f ])?|([^\n\r\f]))/gi, (_, hex, char) => {
    if (!hex) return char
    const code = parseInt(hex, 16)
    return code === 0 || code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff) ? '\ufffd' : String.fromCodePoint(code)
  })
  return /[^\p{White_Space}\p{Cc}\p{Cf}]/u.test(text) ? text : undefined
}

export function placePseudoText({ kind, box, width, height, sides = {}, neighbor, before, gap, matrix, origin }) {
  if (!(width > 0 && height > 0) || ![width, height].every(Number.isFinite)) return undefined
  let x, y
  if (kind === 'absolute') {
    // CSS Positioned Layout: the positioned host's padding box supplies the insets.
    x = Number.isFinite(sides.left) ? box.left + sides.left : box.right - sides.right - width
    y = Number.isFinite(sides.top) ? box.top + sides.top : box.bottom - sides.bottom - height
  } else if (kind === 'flex' && neighbor && Number.isFinite(gap)) {
    // Flexbox puts ::before/::after at the corresponding end of the row.
    x = before ? neighbor.left - gap - width : neighbor.right + gap
    y = box.top + (box.bottom - box.top - height) / 2
    if (x < box.left - 0.5 || x + width > box.right + 0.5) return undefined
  }
  if (!Number.isFinite(x) || !Number.isFinite(y)) return undefined
  if (!matrix) return { x, y, width, height }
  // CSS Transforms maps the corners about transform-origin.
  const [a, b, c, d, e, f] = matrix
  const [ox, oy] = origin
  const points = [[0, 0], [0, height], [width, 0], [width, height]].map(([u, v]) => [
    x + ox + a * (u - ox) + c * (v - oy) + e,
    y + oy + b * (u - ox) + d * (v - oy) + f,
  ])
  const xs = points.map(([u]) => u), ys = points.map(([, v]) => v)
  const left = Math.min(...xs), top = Math.min(...ys)
  return { x: left, y: top, width: Math.max(...xs) - left, height: Math.max(...ys) - top }
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
const here = dirname(fileURLToPath(import.meta.url))
const NATIVE = resolve(here, '..')
const WORKTREE = resolve(NATIVE, '..', '..')
const args = process.argv.slice(2)
const option = (name, fallback) => {
  const index = args.indexOf(name)
  if (index < 0) return fallback
  const value = args[index + 1]
  if (!value || value.startsWith('--')) throw new Error(name + ' needs a value')
  return value
}
const replayPath = option('--replay')
const replayNow = Number(option('--now'))
const replayFile = replayPath && realpathSync(replayPath)
if (replayFile) {
  const scrubbed = realpathSync(join(homedir(), 'work/scratch/real-input/scrubbed'))
  if (!replayFile.startsWith(scrubbed + sep) || !replayFile.endsWith('.jsonl') ||
      !Number.isSafeInteger(replayNow) || Number.isNaN(new Date(replayNow).valueOf()) || !option('--out')) {
    throw new Error('replay needs a scrubbed JSONL, valid --now milliseconds, and --out')
  }
} else if (args.includes('--now') || args.includes('--assume-live')) {
  throw new Error('--now and --assume-live require --replay')
}
const work = await mkdtemp(join(tmpdir(), 'locust-electron-refs-'))
const settingsSections = args.includes('--settings-sections')
const geminiReply = args.includes('--gemini-reply')
if (geminiReply && (settingsSections || replayFile || args.includes('--register') || args.includes('--elements'))) {
  throw new Error('--gemini-reply is a standalone reference, not an input to the picture lock or parity register')
}
const geminiWidthOption = option('--gemini-width')
const geminiWidth = Number(geminiWidthOption ?? '1215')
if (geminiWidthOption && (!geminiReply || !Number.isInteger(geminiWidth) || geminiWidth < 720 || geminiWidth > 1920)) {
  throw new Error('--gemini-width needs --gemini-reply and a width from 720 to 1920')
}
const geminiHeightOption = option('--gemini-height')
const geminiHeight = Number(geminiHeightOption ?? '2050')
if (geminiHeightOption && (!geminiReply || !Number.isInteger(geminiHeight) || geminiHeight < 800 || geminiHeight > 3800)) {
  throw new Error('--gemini-height needs --gemini-reply and a height from 800 to 3800')
}
if (geminiReply && (!option('--out') || (!args.includes('--no-sheets') && !option('--sheets')))) {
  throw new Error('--gemini-reply needs --out and (unless --no-sheets) --sheets, away from the pinned pictures')
}
/*
 * THE REFEREE: every Electron picture, crop and element dump is drawn from apps/desktop at this one commit of main, never
 * from this checkout's own apps/desktop (which follows whatever branch it is on) and never from a moving main. Bumping it
 * is a decision of its own: change it here, rerun the whole compare, and commit the new pictures with it, so a
 * "regression" is never Electron moving under the Rust window (Big Brother's parity review, 2 Dec).
 * --referee <checkout> may stand in for the archive when that checkout is at exactly this commit.
 */
const REFEREE = '3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f'
/** The looks Colin or Big Brother decided to differ, over the referee's own styles (parity/decided.css). */
const DECIDED = await readFile(DECIDED_PATH, 'utf8')
// The picture in the attached-files scenes: the file scenes.rs draws from.
const ATTACHED_PICTURE = 'data:image/png;base64,' + (await readFile(join(NATIVE, 'assets', 'bots', 'pill-eyes-pearl.png'))).toString('base64')
async function loadReferee(REFEREE, referee) {
  if (referee && execFileSync('git', ['rev-parse', 'HEAD'], { cwd: referee, encoding: 'utf8' }).trim() !== REFEREE) {
    throw new Error('--referee must be a checkout at ' + REFEREE.slice(0, 9))
  }
  const REPO = referee ? resolve(referee) : join(work, 'referee')
  if (!referee) {
    await mkdir(REPO)
    const archive = execFileSync('git', ['archive', REFEREE, 'apps/desktop', 'packages', 'tsconfig.base.json'], {
      cwd: WORKTREE, maxBuffer: 128 * 1024 * 1024
    })
    execFileSync('tar', ['-xf', '-', '-C', REPO], { input: archive })
  }
  return REPO
}
const sourceCommit = geminiReply ? GEMINI_REFEREE : REFEREE
const REPO = await loadReferee(sourceCommit, option('--referee'))
const DESKTOP = join(REPO, 'apps', 'desktop')

const depsCandidates = [option('--deps'), process.env.LOCUST_ELECTRON_DEPS, join(WORKTREE, 'apps', 'desktop', 'node_modules'), join(homedir(), 'work', 'locust', 'apps', 'desktop', 'node_modules')]
const DEPS = depsCandidates.find((dir) => dir !== undefined && existsSync(join(dir, 'electron', 'package.json')))
if (DEPS === undefined) throw new Error(`no node_modules with Electron in: ${depsCandidates.filter(Boolean).join(', ')}`)
const require = createRequire(join(DEPS, '..', 'package.json'))
const esbuild = createRequire(require.resolve('vite/package.json'))('esbuild')
const electron = require('electron')

const OUT = resolve(option('--out', join(NATIVE, 'pictures', 'electron')))
const SHEETS = option('--sheets', join(homedir(), 'work', 'scratch', 'evidence', 'electron-refs'))
const RUST_BIN = option('--rust-bin', process.env.LOCUST_NATIVE_BIN ?? join(process.env.CARGO_TARGET_DIR ?? join(homedir(), 'work', 'scratch', 'native-target'), 'release', 'locust-native'))
const WIDTH = geminiReply ? geminiWidth : replayFile ? 1100 : 1215
const HEIGHT = geminiReply ? geminiHeight : settingsSections ? 3800 : replayFile ? 780 : 800

/*
 * THE MADE-UP STATE, as the Rust scenes build it (src/ui/scenes.rs team_scene, empty_scene, thread_rich_scene,
 * people_scene; src/ui/settings_panel.rs scene). Rust's teammates carry no hue or look: they wear the seeded look of
 * their id (bot_spec::seed_avatar, the same FNV as avatar.ts seedAvatar) and bot_spec::fallback_hue_for's hue, which
 * the page works out the same way below.
 */
const TEAM = [
  { teammateId: 'codec', name: 'Codec', role: 'Code & Migrations', route: { runtime: 'codex', model: 'gpt-6.1-sol', mode: 'ask' } },
  { teammateId: 'argon', name: 'Argon', role: 'Code & Migrations', route: { runtime: 'antigravity', model: 'Gemini 3.8 Flash', mode: 'ask' } },
  { teammateId: 'scout', name: 'Scout', role: 'Custom', route: { runtime: 'opencode', model: 'deepseek-v4.1-flash-free', mode: 'ask' } }
]
// Recent, as team_scene's four rows: [id, teammate, title, state, updated].
const RECENT = [
  ['sample-1', 'scout', 'A real Markdown answer', 'completed', '2026-11-08T21:23:37.380Z'],
  ['sample-2', 'argon', 'Review the native preview', 'running', '2026-11-08T21:18:00Z'],
  ['sample-3', 'codec', 'Check the conversation sidebar', 'failed', '2026-11-08T19:00:00Z'],
  ['sample-4', 'scout', 'A longer conversation title that should end in an ellipsis', 'completed', '2026-11-07T12:00:00Z']
]
// thread_rich_scene's turn, as the ledger rows it applies (the user's words, then these events).
const THREAD_RICH = {
  prompt: 'Inspect this synthetic fixture.',
  events: [
    ['run.started', {}],
    ['plan.updated', { itemId: 'plan', plan: [{ step: 'Read the fixture', status: 'completed' }, { step: 'Check the result', status: 'in_progress' }, { step: 'Write the report', status: 'pending' }] }],
    ['step.started', { itemId: 'thought', stepKind: 'reasoning' }],
    ['step.completed', { itemId: 'thought', stepKind: 'reasoning', message: '**Checking the fixture**\nCompare the synthetic input with the expected result.', durationMs: 12000 }],
    ['tool.started', { itemId: 'command', name: 'Bash', title: 'Check the fixture', command: "printf 'synthetic result\\n'" }],
    ['tool.completed', { itemId: 'command', name: 'Bash', output: 'synthetic result\n1 check passed', exitCode: 0, durationMs: 1500 }],
    ['tool.started', { itemId: 'helper', name: 'Agent', title: 'Review the fixture', status: 'Explore', command: 'Review the synthetic fixture and report what it contains.' }],
    ['tool.started', { itemId: 'child', parentItemId: 'helper', name: 'Read', command: 'fixture.txt' }],
    ['tool.completed', { itemId: 'child', parentItemId: 'helper', name: 'Read', output: 'Synthetic fixture.' }],
    ['tool.completed', { itemId: 'helper', name: 'Agent', output: 'The synthetic fixture contains one passing check.' }]
  ]
}

/*
 * FINISHED TURNS a scene opens with `turn: NAME`: Codec's newest conversation, opened by a click on its sidebar row. Each is the Rust scene's items as the events Electron reads (src/ui/scenes.rs, named beside each).
 */
const reply = (itemId, text) => ['message.delta', { itemId, operation: 'replace', text, final: true }]
// scenes.rs thread_files_turn, call for call: two edit calls naming no file, then three counted files.
const filesTurn = (seen) => {
  const change = (path, added) => added
    ? { text: `diff --git a/${path} b/${path}\nnew file mode 100644\n--- /dev/null\n+++ b/${path}\n@@ -0,0 +1,2 @@\n+plan\n+steps\n`, truncated: false, added: 2, removed: 0 }
    : { text: `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n@@ -1 +1 @@\n-before\n+after\n`, truncated: false, added: 1, removed: 1 }
  const call = (itemId, toolKind, name, command, status, patch) => [
    ['tool.started', { itemId, name, command, toolKind, phase: 'started', ...(status ? { status } : {}) }],
    ['tool.completed', { itemId, name, command, toolKind, phase: 'completed', ...(status ? { status } : {}), ...(patch ? { patch } : {}) }]
  ]
  return [
    ['run.started', {}],
    ...call('t1', 'file_change', 'edit_file', ''),
    ...call('t2', 'file_change', 'write_file', ''),
    ...call('f1', 'file_change', 'Edit', 'src/receipt.ts', undefined, change('src/receipt.ts', false)),
    ...call('f2', 'file_change', 'Write', 'notes/plan.md', undefined, change('notes/plan.md', true)),
    ...call('f3', 'file_change', 'Edit', 'src/rows.ts', undefined, change('src/rows.ts', false)),
    ['message.delta', { itemId: 'reply-files', operation: 'replace', text: 'The receipt module is tidied and the plan is in notes/plan.md.', final: true }, '2026-12-06T21:04:12Z'],
    ['run.completed', { process: { exitCode: 0 } }, '2026-12-06T21:04:12Z'],
    ...(seen ? call('obs', 'observed_edit', 'edit', 'fixtures/totals.bin', 'observed on disk') : [])
  ]
}
const TURNS = {
  // scenes.rs context_menu_picture: a settled Claude turn, whose last context reading is in the completion.
  context: {
    prompt: 'Summarize this context fixture.',
    at: '2026-11-08T21:24:00.000Z',
    events: [
      ['run.started', {}],
      reply('context-answer', 'The synthetic context fixture is ready.'),
      ['run.completed', { usage: { contextTokens: 118000, contextWindow: 400000 }, process: {} }]
    ]
  },
  // scenes.rs thread_quiet_scene: running, begun 10 minutes ago, its last word 7 minutes ago (an event's third entry
  // is how many minutes ago it happened).
  quiet: {
    prompt: 'Create notes/a.txt containing the word ALPHA. Then say ONE.',
    live: true,
    events: [
      ['run.started', {}, 10],
      ['message.delta', { itemId: 'm1', operation: 'replace', text: 'ONE', final: true }, 7]
    ]
  },
  // scenes.rs thread_steps_scene (THREAD_STEPS_EVENTS): a finished turn of words, steps and words, then its receipt.
  steps: {
    at: '2026-11-08T21:24:00.000Z', // Fixed, as scenes.rs stamps its saved turn: the Started marker must not read the wall clock.
    prompt: 'What does this project do? Check its tests.',
    events: [
      ['run.started', {}],
      reply('m1', "I'll look at the project first."),
      ['tool.started', { itemId: 'c1', name: 'Bash', command: 'ls src' }],
      ['tool.completed', { itemId: 'c1', name: 'Bash', output: 'main.rs\nlib.rs', exitCode: 0, durationMs: 200 }],
      ['tool.started', { itemId: 'c2', name: 'Bash', command: 'cat README.md' }],
      ['tool.completed', { itemId: 'c2', name: 'Bash', output: 'A small command-line tool.', exitCode: 0, durationMs: 200 }],
      ['step.started', { itemId: 't1', stepKind: 'reasoning' }],
      ['step.completed', { itemId: 't1', stepKind: 'reasoning', message: '**Planning the checks**', durationMs: 3000 }],
      reply('m2', 'Now the tests and the lint.'),
      ['tool.started', { itemId: 'c3', name: 'Bash', command: 'npm test' }],
      ['tool.completed', { itemId: 'c3', name: 'Bash', output: '12 passing', exitCode: 0, durationMs: 4200 }],
      ['tool.started', { itemId: 'c4', name: 'Bash', command: 'npm run lint' }],
      ['tool.completed', { itemId: 'c4', name: 'Bash', output: 'no problems', exitCode: 0, durationMs: 1800 }],
      reply('m3', 'Both pass. The project is a small command-line tool, and its tests and lint are clean.'),
      ['run.completed', {}]
    ]
  },
  // scenes.rs thread_command_scene (THREAD_COMMAND_PROMPT, THREAD_COMMAND_LINE): live, begun 8 minutes ago, its one
  // command open for 7m 54s. No set-up in front of the command (cd, export): Locust's line leaves it out on purpose and
  // Electron's does not, so with one the two lines could not be compared (Big Brother, 29 Dec).
  command: {
    prompt: 'Build the release and run its tests.',
    live: true,
    events: [
      ['run.started', {}, 8],
      ['message.delta', { itemId: 'm1', operation: 'replace', text: 'Building the release first.', final: true }, 477 / 60],
      ['tool.started', { itemId: 'c1', toolKind: 'commandExecution', name: 'shell', command: 'cargo test --release --manifest-path apps/native/Cargo.toml' }, 474 / 60]
    ]
  },
  // scenes.rs thread_failed_scene (THREAD_FAILED_PROMPT): a step of two commands, one failing, then a lone failure.
  failed: {
    at: '2026-11-08T21:24:00.000Z', // Fixed, as scenes.rs stamps its saved turn: the Started marker must not read the wall clock.
    prompt: 'Run the tests and the build.',
    events: [
      ['run.started', {}],
      reply('m1', 'Running the tests first.'),
      ['tool.started', { itemId: 'c1', name: 'Bash', command: 'npm test' }],
      ['tool.failed', { itemId: 'c1', name: 'Bash', output: '1 failing', exitCode: 1, durationMs: 4200 }],
      ['tool.started', { itemId: 'c2', name: 'Bash', command: 'npm run lint' }],
      ['tool.completed', { itemId: 'c2', name: 'Bash', output: 'no problems', exitCode: 0, durationMs: 1800 }],
      reply('m2', 'One test fails. Now the build.'),
      ['tool.started', { itemId: 'c3', name: 'Bash', title: 'Build the release', command: 'npm run build' }],
      ['tool.failed', { itemId: 'c3', name: 'Bash', output: 'build failed', exitCode: 2, durationMs: 900 }],
      reply('m3', 'The build fails too.'),
      ['run.completed', {}]
    ]
  },
  // scenes.rs thread_next_scene (THREAD_NEXT_PROMPT, THREAD_NEXT_REPLY).
  next: {
    at: '2026-11-08T21:24:00.000Z', // The saved turn's fixed timestamp, as thread_next_scene uses.
    prompt: 'Clean up the update images.',
    events: [
      ['run.started', {}],
      reply('reply-next', "Done: the update images are cleaned up after an install.\n\n<locust-next>\nClean the Linux cache too :: Do the same for the AppImage cache, keeping the one waiting to install.\nTell people in What's new :: Add a line to the next changelog saying old updates no longer pile up after an install, which folders were touched, how much space each one gave back, and that the one waiting to install is always kept.\n</locust-next>"),
      ['run.completed', {}]
    ]
  },
  // scenes.rs thread_stopped_scene: a cancelled turn with a plan, one settled command and one cut-off command.
  stopped: {
    at: '2026-11-08T21:24:00.000Z',
    phase: 'cancelled',
    prompt: 'Check the project and run its tests.',
    events: [
      ['run.started', {}],
      ['plan.updated', { itemId: 'plan', plan: [
        { step: 'List the source files', status: 'completed' },
        { step: 'Run the test suite', status: 'in_progress' },
        { step: 'Write the summary', status: 'pending' }
      ] }],
      ['tool.started', { itemId: 'c1', name: 'Bash', command: 'ls src' }],
      ['tool.completed', { itemId: 'c1', name: 'Bash', output: 'main.rs\nlib.rs', exitCode: 0, durationMs: 200 }],
      ['tool.started', { itemId: 'c2', name: 'Bash', command: 'npm test' }],
      ['run.cancelled', {}]
    ]
  },
  // scenes.rs thread_decision_scene / thread_decision_light_scene: a finished turn ending in <locust-ask>.
  decision: {
    at: '2026-11-08T21:24:00.000Z',
    prompt: 'Clean up the duplicate notes files.',
    events: [
      ['run.started', {}],
      reply('reply-decision', 'I found two notes files in the folder.\n\n<locust-ask>\nWhich file should we keep?\n- Keep notes.md :: the newer file with the updated defaults\n- Keep NOTES.txt :: preserves the original uppercase name\n</locust-ask>'),
      ['run.completed', {}]
    ]
  },
  // scenes.rs thread_attachment_scene: a finished turn sent with a .txt attachment.
  attachment: {
    at: '2026-11-08T21:24:00.000Z',
    prompt: 'Read this file in the workspace before you answer:\n- .locust/attachments/notes.txt\n\nSummarize it.',
    events: [
      ['run.started', {}],
      reply('reply-attach', 'The notes say herons gather by the lock.'),
      ['run.completed', {}]
    ]
  },
  // scenes.rs thread_host_failure_scene: the turn stopped on Locust's own side, after a first sentence.
  'host-failure': {
    at: '2026-11-08T21:24:00.000Z',
    prompt: 'Read the notes.',
    phase: 'failed',
    hostFailure: 'The connection to Codex dropped before it finished. Nothing it had done was undone.',
    events: [['run.started', {}], reply('reply-host', 'Reading the notes now.')]
  },
  // scenes.rs thread_end_scene: a finished Claude Code turn with 7 changed files (including new, deleted, and
  // unreported counts), a turn-owned memory, and an adapter diagnostic.
  end: {
    at: '2026-11-29T12:00:00.000Z',
    sourceAdapter: 'claude',
    prompt: 'Update the receipt fixtures and summarize what changed.',
    events: [
      ['run.started', {}],
      ['adapter.diagnostic', { level: 'info', code: 'claude.unknown_event', message: 'Claude Code kept its setup note with this turn.' }],
      ['tool.started', { itemId: 'edit_0', name: 'Edit', command: 'src/receipt.ts', toolKind: 'file_change', phase: 'started' }],
      ['tool.completed', { itemId: 'edit_0', name: 'Edit', command: 'src/receipt.ts', toolKind: 'file_change', phase: 'completed', patch: { text: 'diff --git a/src/receipt.ts b/src/receipt.ts\n--- a/src/receipt.ts\n+++ b/src/receipt.ts\n@@ -1 +1 @@\n-before\n+after\n', truncated: false, added: 1, removed: 1 } }],
      ['tool.started', { itemId: 'edit_1', name: 'Edit', command: 'src/trace.ts', toolKind: 'file_change', phase: 'started' }],
      ['tool.completed', { itemId: 'edit_1', name: 'Edit', command: 'src/trace.ts', toolKind: 'file_change', phase: 'completed', patch: { text: 'diff --git a/src/trace.ts b/src/trace.ts\n--- a/src/trace.ts\n+++ b/src/trace.ts\n@@ -1 +1 @@\n-before\n+after\n', truncated: false, added: 1, removed: 1 } }],
      ['tool.started', { itemId: 'edit_2', name: 'Edit', command: 'src/rows.ts', toolKind: 'file_change', phase: 'started' }],
      ['tool.completed', { itemId: 'edit_2', name: 'Edit', command: 'src/rows.ts', toolKind: 'file_change', phase: 'completed', patch: { text: 'diff --git a/src/rows.ts b/src/rows.ts\n--- a/src/rows.ts\n+++ b/src/rows.ts\n@@ -1 +1 @@\n-before\n+after\n', truncated: false, added: 1, removed: 1 } }],
      ['tool.started', { itemId: 'edit_3', name: 'Edit', command: 'tests/receipt.test.ts', toolKind: 'file_change', phase: 'started' }],
      ['tool.completed', { itemId: 'edit_3', name: 'Edit', command: 'tests/receipt.test.ts', toolKind: 'file_change', phase: 'completed', patch: { text: 'diff --git a/tests/receipt.test.ts b/tests/receipt.test.ts\n--- a/tests/receipt.test.ts\n+++ b/tests/receipt.test.ts\n@@ -1 +1 @@\n-before\n+after\n', truncated: false, added: 1, removed: 1 } }],
      ['tool.started', { itemId: 'edit_4', name: 'Edit', command: 'fixtures/added.txt', toolKind: 'file_change', phase: 'started' }],
      ['tool.completed', { itemId: 'edit_4', name: 'Edit', command: 'fixtures/added.txt', toolKind: 'file_change', phase: 'completed', patch: { text: 'diff --git a/fixtures/added.txt b/fixtures/added.txt\nnew file mode 100644\n--- /dev/null\n+++ b/fixtures/added.txt\n@@ -0,0 +1 @@\n+fixture added\n', truncated: false, added: 1, removed: 0 } }],
      ['tool.started', { itemId: 'edit_5', name: 'Edit', command: 'fixtures/deleted.txt', toolKind: 'file_change', phase: 'started' }],
      ['tool.completed', { itemId: 'edit_5', name: 'Edit', command: 'fixtures/deleted.txt', toolKind: 'file_change', phase: 'completed', patch: { text: 'diff --git a/fixtures/deleted.txt b/fixtures/deleted.txt\ndeleted file mode 100644\n--- a/fixtures/deleted.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-fixture retired\n', truncated: false, added: 0, removed: 1 } }],
      ['tool.started', { itemId: 'edit_6', name: 'Edit', command: 'fixtures/counts-unknown.txt', toolKind: 'file_change', phase: 'started' }],
      ['tool.completed', { itemId: 'edit_6', name: 'Edit', command: 'fixtures/counts-unknown.txt', toolKind: 'file_change', phase: 'completed' }],
      ['message.delta', { itemId: 'reply-thread-end', operation: 'replace', text: 'The receipt fixtures are updated. One runtime edit did not report its line counts.', final: true }, '2026-11-29T12:07:41Z'],
      ['run.completed', { process: { exitCode: 0 } }, '2026-11-29T12:07:41Z']
    ]
  },
  // scenes.rs thread_files_turn: a finished Claude Code turn, no folder open, whose files card lists two edit calls
  // that named no file, then three counted files, in the order made (Colin's ask 45). `files-seen` ends with a file the
  // host saw change and could not diff (ask 40).
  files: {
    at: '2026-12-06T21:00:00.000Z',
    sourceAdapter: 'claude',
    prompt: 'Tidy the receipt module and write down the plan.',
    events: filesTurn(false)
  },
  'files-seen': {
    at: '2026-12-06T21:00:00.000Z',
    sourceAdapter: 'claude',
    prompt: 'Tidy the receipt module and write down the plan.',
    events: filesTurn(true)
  },
  // scenes.rs thread_limit_edits_turn: Argon's stopped Antigravity turn (Colin's ask 29), the events the Antigravity
  // normalizer reads from scripts/fixtures/agy/limit-after-two-edits.jsonl, in its order: the turn's step, two edit_file
  // calls naming no file (held until the run ends, as a write in a read-only run is), the turn's step closing at the
  // result, then the quota and the failure.
  'limit-edits': {
    at: '2026-12-06T21:00:00.000Z',
    phase: 'failed',
    sourceAdapter: 'antigravity',
    prompt: 'Tidy the receipt rows.',
    events: [
      ['step.started', { stepKind: 'turn' }, '2026-12-06T21:00:00Z'],
      ['tool.started', { itemId: 'tool_1', toolKind: 'edit_file', name: 'edit_file', phase: 'started' }, '2026-12-06T21:00:20Z'],
      ['tool.started', { itemId: 'tool_2', toolKind: 'edit_file', name: 'edit_file', phase: 'started' }, '2026-12-06T21:01:40Z'],
      ['tool.completed', { itemId: 'tool_1', toolKind: 'edit_file', name: 'edit_file', phase: 'completed', durationMs: 900 }, '2026-12-06T21:00:20Z'],
      ['tool.completed', { itemId: 'tool_2', toolKind: 'edit_file', name: 'edit_file', phase: 'completed', durationMs: 800 }, '2026-12-06T21:01:40Z'],
      ['step.completed', { stepKind: 'turn' }, '2026-12-06T21:03:10Z'],
      ['route.limit_detected', { kind: 'quota-exhausted', message: "Antigravity's quota is used up" }, '2026-12-06T21:03:10Z'],
      ['run.failed', { kind: 'process-failed', message: "Antigravity's quota is used up for now, so it stopped before finishing. Pick another model to carry on, or send again once it resets.", runtimeTerminal: 'failed', process: { exitCode: 1 } }, '2026-12-06T21:03:10Z']
    ]
  },
  // scenes.rs thread_code_path_scene: a finished Claude Code turn whose reply holds a code block named by a file path
  // (Colin's ask 41): Electron labels it in the corner like any named block and draws nothing more.
  'code-path': {
    at: '2026-12-06T21:00:00.000Z',
    sourceAdapter: 'claude',
    prompt: 'Show me the receipt total change.',
    events: [
      ['run.started', {}],
      [...reply('reply-code', 'Here is the change:\n\n```src/receipt.ts\nexport const total = (rows: number[]) => rows.reduce((a, b) => a + b, 0)\n```\n\nNothing else moved.'), '2026-12-06T21:04:12Z'],
      ['run.completed', { process: { exitCode: 0 } }, '2026-12-06T21:04:12Z']
    ]
  },
  // scenes.rs thread_folder_scene: a finished turn run in another folder (Codex) than the window's open folder (locust).
  folder: {
    at: '2026-11-08T21:24:00.000Z',
    workspaceId: 'ws_other',
    prompt: 'Check the build in Codex.',
    events: [
      ['run.started', {}],
      reply('reply-folder', 'The Codex folder is ready.'),
      ['run.completed', {}]
    ]
  }
}

if (geminiReply) {
  // Exactly the same text and prompt as thread_gemini_reply_scene. The fixture
  // is data, not a command or a set of links for this harness to open.
  const text = await readFile(join(NATIVE, 'tests', 'fixtures', 'gemini-reply-fixture.md'), 'utf8')
  TURNS['gemini-reply'] = {
    at: '2026-12-06T21:00:00.000Z',
    sourceAdapter: 'antigravity',
    prompt: 'How much time does Antigravity add?',
    events: [
      ['run.started', {}],
      [...reply('reply-gemini', text), '2026-12-06T21:04:12Z'],
      ['run.completed', { process: { exitCode: 0 } }, '2026-12-06T21:04:12Z']
    ]
  }
  const short = await readFile(join(NATIVE, 'tests', 'fixtures', 'gemini-inline-code-list.md'), 'utf8')
  TURNS['gemini-inline-list'] = {
    ...TURNS['gemini-reply'],
    prompt: 'What is the leanest Gemini route?',
    events: [
      ['run.started', {}],
      [...reply('reply-gemini-inline-list', short), '2026-12-06T21:04:12Z'],
      ['run.completed', { process: { exitCode: 0 } }, '2026-12-06T21:04:12Z']
    ]
  }
}

/*
 * THE SCENES: each Rust scene's name, its theme, and where the Electron window is put. `go` is run in the page once
 * it has drawn, as a person's clicks would be; `note` says how close the two made-up states are.
 */
const SCENES = {
  home: { theme: 'dark', go: [], rustScene: 'home-reference', newChat: 'codec' },
  empty: { theme: 'dark', open: 'codec', go: [] },
  'empty-light': { theme: 'light', open: 'codec', go: [] },
  'context-menu': { theme: 'dark', turn: 'context', go: ['open-context', 'context-menu'] },
  'context-menu-light': { theme: 'light', turn: 'context', go: ['open-context', 'context-menu'] },
  'thread-rich': { theme: 'dark', open: 'codec', thread: true, go: [] },
  'thread-rich-light': { theme: 'light', open: 'codec', thread: true, go: [] },
  people: { theme: 'dark', open: 'codec', go: ['team'] },
  'people-light': { theme: 'light', open: 'codec', go: ['team'] },
  settings: { theme: 'dark', open: 'codec', go: ['settings-appearance'] },
  'settings-light': { theme: 'light', appearance: 'light', open: 'codec', go: ['settings-appearance'] },
  'thread-next': { theme: 'dark', turn: 'next', go: ['open-next'] },
  'thread-quiet': { theme: 'dark', turn: 'quiet', go: [] },
  'thread-steps': { theme: 'dark', turn: 'steps', go: ['open-steps'] },
  // The quiet turn with Stop offered (scenes.rs thread_stop_scene): Electron's run is live, so the same turn, opened by
  // its row so the composer addresses its owner (status.ts ownerToSelect), as Rust's open conversation does.
  'thread-stop': { theme: 'dark', turn: 'quiet', go: ['open-quiet'] },
  'thread-failed': { theme: 'dark', turn: 'failed', go: ['open-failed'] },
  // A live turn with a command running (scenes.rs thread_command_scene), opened by its row.
  'thread-command': { theme: 'dark', turn: 'command', go: ['open-command'] },
  // thread-rich's live turn, its planned step running (scenes.rs thread_plan_scene).
  'thread-plan': { theme: 'dark', open: 'codec', thread: true, go: [] },
  // A cancelled turn with plan, settled and cut-off commands (scenes.rs thread_stopped_scene).
  'thread-stopped': { theme: 'dark', turn: 'stopped', go: ['open-stopped'] },
  // A finished turn ending in a decision card (scenes.rs thread_decision_scene / thread_decision_light_scene).
  'thread-decision': { theme: 'dark', turn: 'decision', go: ['open-decision'] },
  'thread-decision-light': { theme: 'light', turn: 'decision', go: ['open-decision'] },
  // A finished turn sent with a .txt attachment (scenes.rs thread_attachment_scene).
  'thread-attachment': { theme: 'dark', turn: 'attachment', go: ['open-attachment'] },
  // Three files waiting above the message box: words, a picture and one brought in from outside (scenes.rs
  // attached_files_scene). A press on a tile is a decided difference; how it looks is not.
  'attached-files': { theme: 'dark', turn: 'attachment', attach: true, go: ['open-attachment', 'attach-files'] },
  'attached-files-light': { theme: 'light', turn: 'attachment', attach: true, go: ['open-attachment', 'attach-files'] },
  'thread-host-failure': { theme: 'dark', turn: 'host-failure', go: ['open-host-failure'] },
  // A finished turn that changed files and remembered a thing (scenes.rs thread_end_scene).
  'thread-end': { theme: 'dark', turn: 'end', go: ['open-end'] },
  // A finished turn's files card in the order made, Open/Copy/Show on each counted file (scenes.rs thread_files_scene).
  'thread-files': { theme: 'dark', turn: 'files', go: ['open-files'] },
  'thread-files-light': { theme: 'light', turn: 'files', go: ['open-files'] },
  // The same card ending with a file the host saw change and could not diff, inset like the rows above it (ask 40;
  // scenes.rs thread_files_seen_scene).
  'thread-files-seen': { theme: 'dark', turn: 'files-seen', go: ['open-files'] },
  'thread-files-seen-light': { theme: 'light', turn: 'files-seen', go: ['open-files'] },
  // Argon's stopped Antigravity turn: the limit card, the steps line, the files card's row and the foot (scenes.rs
  // thread_limit_edits_scene).
  'thread-limit-edits': { theme: 'dark', turn: 'limit-edits', go: ['open-limit-edits'] },
  'thread-limit-edits-light': { theme: 'light', turn: 'limit-edits', go: ['open-limit-edits'] },
  // A reply's code block named by a file path, labelled in its corner and nothing more (scenes.rs thread_code_path_scene).
  'thread-code-path': { theme: 'dark', turn: 'code-path', go: ['open-code-path'] },
  'thread-code-path-light': { theme: 'light', turn: 'code-path', go: ['open-code-path'] },
  // A finished turn run in another folder than the window's open folder (scenes.rs thread_folder_scene).
  'thread-folder': { theme: 'dark', turn: 'folder', go: ['open-folder'] },
  // Home cover unobstructed with agents ready and no teammate running (scenes.rs home_cover_scene).
  'home-cover': { theme: 'dark', idle: true, go: ['home'] },
  // The four composer footer dropdowns over thread-next's finished turn (scenes.rs menu_*_scene).
  'menu-model': { theme: 'dark', turn: 'next', go: ['open-next', 'open-menu-model'] },
  'menu-mode': { theme: 'dark', turn: 'next', go: ['open-next', 'open-menu-mode'] },
  'menu-folder': { theme: 'dark', turn: 'next', go: ['open-next', 'open-menu-folder'] },
  'menu-plus': { theme: 'dark', turn: 'next', go: ['open-next', 'open-menu-plus'] }
}
if (geminiReply) {
  SCENES[GEMINI_SCENES[0]] = { theme: 'dark', turn: 'gemini-reply', go: ['open-gemini-reply'] }
  SCENES[GEMINI_SCENES[1]] = { theme: 'light', appearance: 'light', turn: 'gemini-reply', go: ['open-gemini-reply'] }
  SCENES[GEMINI_SCENES[2]] = { theme: 'dark', turn: 'gemini-inline-list', go: ['open-gemini-inline-list'] }
  SCENES[GEMINI_SCENES[3]] = { theme: 'light', appearance: 'light', turn: 'gemini-inline-list', go: ['open-gemini-inline-list'] }
}
if (settingsSections) {
  // Resolve each crop in the real app after navigating to its Settings page.
  const settings = (page, scene, heading, crop, rustKey, pressed) =>
    ({ theme: 'dark', open: 'codec', go: [page], rustScene: scene, heading, crop, rustKey, pressed })
  const general = (heading, crop, rustKey) => settings('settings-general', 'settings-reference-general', heading, crop, rustKey)
  Object.assign(SCENES, {
    'settings-theme': settings('settings-appearance', 'settings', 'Theme', '.lc-settings__section', 'settings-theme'),
    'settings-voice-typing': general('Voice typing', '[data-setting=voice-typing]', 'settings-line-voice-typing'),
    'settings-talk-voice': general('Talk’s voice', '[data-setting=talk-voice]', 'settings-line-talk-voice'),
    'settings-phone': general('Your phone', '[data-setting=phone]', 'phone-settings-box'),
    'settings-account': general('Your account', '[data-setting=your-account]', 'your-account-settings-box'),
    'settings-remote-mcp': general('Use from anywhere', '.lc-settingline--sub', 'remote-mcp'),
    'settings-remote-control': settings('settings-agents', 'settings-reference-agents', undefined, '.lc-settingrows:has(button[aria-label="Let me start sessions on this computer from claude.ai"])', 'remote-control'),
    'settings-scout': general('Scout keeps watch', '[data-setting=scout]', 'scout-setting'),
    'settings-saved-approvals': settings('settings-teammates', 'settings-reference-approvals', 'Saved approvals', '.lc-settings__section', 'saved-approvals'),
    'settings-own-command': {
      theme: 'dark', open: 'codec', go: [], rustScene: 'settings-reference-command', crop: '.lc-commandlog',
      rustKey: 'command-log', command: 'printf hello'
    },
    'settings-own-copies': { ...settings('settings-workspace', 'settings-reference-workspace', undefined, '.lc-policyrow--stack:not(:has(input, button))', 'own-copies'), workspace: '/projects/shop' },
    'settings-own-models': settings('settings-models', 'settings-reference-models', undefined, '.lc-ownmodels', 'own-models', 'Test')
  })
}
const packageEntry = (name) => join(REPO, 'packages', name, 'src', 'index.ts')
const aliases = {
  '@teammate/mission-store': packageEntry('mission-store'),
  '@teammate/runtime-adapters/provider-error': join(REPO, 'packages/runtime-adapters/src/provider-error.ts'),
  '@teammate/runtime-adapters': packageEntry('runtime-adapters')
}

function freezeDate(now) {
  const RealDate = globalThis.Date
  globalThis.Date = new Proxy(RealDate, {
    apply: () => new RealDate(now).toString(),
    construct: (target, parameters, receiver) => Reflect.construct(target, parameters.length ? parameters : [now], receiver),
    get: (target, property, receiver) => property === 'now' ? () => now : Reflect.get(target, property, receiver)
  })
}

async function readReplay() {
  const root = join(work, 'ledger')
  const id = basename(replayFile, '.jsonl')
  await mkdir(root)
  await writeFile(join(root, basename(replayFile)), await readFile(replayFile))
  const reader = join(work, 'reader.mjs')
  const path = (file) => JSON.stringify(file)
  await esbuild.build({
    stdin: {
      resolveDir: REPO, loader: 'ts', contents:
        'export { readMissionHistory, readOneMission, withLiveMissionIds } from ' + path(join(DESKTOP, 'src/main/mission-history.ts')) + ';' +
        'export { createFileMissionLedger } from ' + path(packageEntry('mission-store')) + ';'
    },
    outfile: reader, bundle: true, platform: 'node', format: 'esm', alias: aliases, nodePaths: [DEPS],
    banner: { js: 'import { createRequire } from "node:module"; const require = createRequire(import.meta.url);' }
  })
  freezeDate(replayNow)
  const { createFileMissionLedger, readMissionHistory, readOneMission, withLiveMissionIds } =
    await import(pathToFileURL(reader).href)
  const ledger = createFileMissionLedger({ rootDirectory: root })
  const history = await readMissionHistory(ledger, undefined, work)
  const one = await readOneMission(ledger, undefined, id)
  if (!history.ok || !one.ok || !history.data.missions.some((mission) => mission.missionId === id)) {
    throw new Error('Electron history readers did not recover the cut (' +
      (history.ok ? history.data.missions.length + ' listed, ' + history.data.issueCount + ' issues' : history.error.code) +
      ', read ' + (one.ok ? 'ok' : one.error.code) + ')')
  }
  // The archived ledger knows the original folder by ID. Give the isolated renderer a
  // stand-in folder with that ID so the real sidebar can list and open its conversation.
  const liveHistory = withLiveMissionIds(history, args.includes('--assume-live') ? [id] : [])
  const folder = { id: one.data.mission.workspaceId, path: join(work, 'project'), name: 'Replay' }
  return { id, history: { ok: true, data: { ...liveHistory.data, currentWorkspaceId: folder.id } }, one, folder }
}

const replay = replayFile ? await readReplay() : null
if (replay) SCENES.replay = { theme: 'dark', go: [] }
const only = replay ? ['replay'] : option('--only')?.split(',') ??
  (geminiReply ? GEMINI_SCENES : settingsSections ? Object.keys(SCENES).filter((name) => SCENES[name].crop) : undefined)
const wanted = Object.keys(SCENES).filter((name) => only === undefined || only.includes(name))
if (geminiReply && wanted.some((name) => !GEMINI_SCENES.includes(name))) {
  throw new Error('the Gemini referee may only draw the four Gemini scenes')
}
for (const name of only ?? []) if (!(name in SCENES)) throw new Error(`no scene ${name}: one of ${Object.keys(SCENES).join(', ')}`)

const src = (path) => JSON.stringify(join(DESKTOP, 'src', path).split('\\').join('/'))

/* The page: a made-up window.desktop, then the renderer's own entry (main.tsx), unchanged. */
const ENTRY = `
import { desktopApiOver } from ${src('shared/desktop-api.ts')}
import { seedAvatar } from ${src('shared/avatar.ts')}

const SCENES = ${JSON.stringify(SCENES)}
const TEAM = ${JSON.stringify(TEAM)}
const RECENT = ${JSON.stringify(RECENT)}
const THREAD_RICH = ${JSON.stringify(THREAD_RICH)}
const TURNS = ${JSON.stringify(TURNS)}
const sceneName = new URLSearchParams(location.search).get('scene')
const scene = SCENES[sceneName]
const replay = ${JSON.stringify(replay)}
if (replay) {
  (${freezeDate.toString()})(${replay ? replayNow : 0})
  Object.defineProperty(performance, 'now', { value: () => 0 })
} else if (scene.turn === 'quiet') {
  // Match scenes.rs: both the quiet events and the renderer's elapsed label use a fixture clock.
  (${freezeDate.toString()})(1795910400000)
} else if (scene.go?.includes('team')) {
  // The day scenes.rs's people_scene reads its ages on, or every "3 weeks ago" here would grow with the calendar.
  (${freezeDate.toString()})(1796083200000)
}
const HUES = ['lime', 'blue', 'violet', 'clay', 'teal', 'butter', 'rose', 'slate', 'pearl', 'indigo', 'coral']
const hueFor = (id) => { const s = seedAvatar(id + '#hue'); return HUES[(s.headwear * 12 + s.accessory * 4 + s.mouth) % HUES.length] }
const CREATED = '2026-11-01T09:00:00.000Z'
const teammates = TEAM.map((t) => ({
  ...t, hue: hueFor(t.teammateId), avatar: seedAvatar(t.teammateId), createdAt: CREATED,
  ...(['context', 'end', 'files', 'files-seen'].includes(scene.turn) ? (t.teammateId === 'codec' ? { route: { runtime: 'claude', model: 'sonnet', mode: 'ask' } } : {}) : {}),
  ...(scene.turn?.startsWith('gemini-') && t.teammateId === 'codec' ? { route: { runtime: 'antigravity', model: 'gemini-4-neon', mode: 'ask' } } : {}),
  ...(scene.turn === 'limit-edits' && t.teammateId === 'codec' ? { route: { runtime: 'antigravity', model: 'Gemini 3.8 Flash', mode: 'ask' } } : {})
}))

/* Errors the page logs, with their stacks, for REF_DEBUG='window.__refErrors.join("\\n")'. */
window.__refErrors = []
const logError = console.error.bind(console)
console.error = (...a) => { for (const x of a) if (x && x.stack) window.__refErrors.push(String(x.stack)); logError(...a) }
const asked = new Map()
window.__refAsked = asked
const listeners = new Map()
window.__refEmit = (channel, ...payload) => { for (const l of listeners.get(channel) ?? []) l({}, ...payload) }
const answer = (channel, ...rest) => {
  const h = window.__refAnswers[channel]
  return typeof h === 'function' ? h(...rest) : h
}
window.__refAnswers = {}
const ipc = {
  invoke: async (channel, ...rest) => {
    asked.set(channel, (asked.get(channel) ?? 0) + 1)
    return answer(channel, ...rest)
  },
  send: (channel) => { asked.set('send:' + channel, (asked.get('send:' + channel) ?? 0) + 1) },
  on: (channel, listener) => { if (!listeners.has(channel)) listeners.set(channel, new Set()); listeners.get(channel).add(listener) },
  removeListener: (channel, listener) => { listeners.get(channel)?.delete(listener) }
}
/* The missions: team_scene's four Recent rows (sample-2 running), and thread_rich's live turn with Codec. */
const WS = 'ws_electron_refs'
const mission = (missionId, owner, prompt, phase, at, events, sourceAdapter = 'made-up', workspaceId = WS) => ({
  missionId, runId: 'run_' + missionId, workspaceId, prompt,
  runtime: teammates.find((t) => t.teammateId === owner).route.runtime,
  model: teammates.find((t) => t.teammateId === owner).route.model,
  requestedRouteId: 'made-up', resolvedRouteId: 'made-up', cliVersion: null, createdAt: at, lastUpdatedAt: at, phase,
  events: events.map(([type, payload, minutesAgo], n) => ({ id: missionId + '_' + n, missionId, runId: 'run_' + missionId, sequence: n + 1, occurredAt: typeof minutesAgo === 'string' ? minutesAgo : minutesAgo === undefined ? at : new Date(Date.now() - minutesAgo * 60000).toISOString(), sourceAdapter, type, payload: { runtimeThreadId: 'thread_' + missionId, evidence: { redacted: true }, ...payload } })),
  eventCount: events.length, eventsTruncated: false, integrityIssueCount: 0, sandbox: 'read-only', mode: 'ask', checkpoints: [], peerMessages: []
})
const PHASE = { completed: 'completed', failed: 'failed', running: 'interrupted' }
const missions = RECENT.map(([id, owner, title, state, at]) => {
  const effective = scene.idle && state === 'running' ? 'completed' : state
  return mission(id, owner, title, PHASE[effective], at, effective === 'running' ? [['run.started', {}]] : [])
})
const live = scene.idle ? [] : ['sample-2']
if (scene.thread) {
  // Stamped as the page loads: the live turn has just started, so no elapsed clock (Rust's scene draws none).
  missions.unshift(mission('synthetic-ledger', 'codec', THREAD_RICH.prompt, 'interrupted', new Date().toISOString(), THREAD_RICH.events))
  live.push('synthetic-ledger')
}
if (scene.turn) {
  // A finished turn, the newest of Codec's conversations: opened by the scene's "open their conversation" click.
  const turn = TURNS[scene.turn]
  const began = turn.at ? new Date(turn.at) : turn.events[0][2] === undefined ? new Date() : new Date(Date.now() - turn.events[0][2] * 60000)
  missions.unshift(mission('synthetic-ledger', 'codec', turn.prompt, turn.phase ?? (turn.live ? 'interrupted' : 'completed'), began.toISOString(), turn.events, turn.sourceAdapter ?? 'made-up', turn.workspaceId ?? WS))
  if (turn.hostFailure) missions[0].hostFailureMessage = turn.hostFailure
  if (turn.live) live.push('synthetic-ledger')
}
const owners = Object.fromEntries(missions.map((m) => [m.missionId, RECENT.find((r) => r[0] === m.missionId)?.[1] ?? 'codec']))
const titles = Object.fromEntries(RECENT.map(([id, , title]) => [id, title]))
const SETTINGS = { swarm: false, relay: true, relayHopCap: 2, memoryMode: 'auto', autoMode: false, askConnectors: false, keepATodoList: false, layout: 'auto', tube: 'full', replySize: 'standard' }
const READY = [...teammates.map((t) => t.route.runtime), ...(${settingsSections} ? ['claude'] : [])]
const RUNTIMES = ['codex', 'claude', 'opencode', 'antigravity', 'cursor', 'copilot']
const ok = (data) => ({ ok: true, data })
let activeFolder = scene.turn === 'folder'
  ? { id: WS, path: '/tmp/locust-scene-locust', name: 'locust' }
  : scene.turn === 'end'
    ? { id: WS, path: '/tmp/locust-thread-end-fixture', name: 'locust-thread-end-fixture' }
    : undefined
const allFolders = scene.turn === 'folder'
  ? [activeFolder, { id: 'ws_other', path: '/tmp/locust-scene-Codex', name: 'Codex' }]
  : activeFolder ? [activeFolder] : []
Object.assign(window.__refAnswers, {
  'app:info': () => ({
    name: 'Locust', version: '0.883.0', packaged: true, platform: 'darwin', osRelease: '25.0.0', arch: 'arm64',
    workspaceName: activeFolder?.name ?? '',
    workspacePath: activeFolder?.path ?? '',
    workspaceMade: false
  }),
  'teammates:list': ok({ teammates, missionOwners: owners, missionTitles: titles, missionPins: [] }),
  ...(scene.attach ? {
    'workspace:attach': { ok: true, paths: ['notes.md', 'cover.png', '.locust/attachments/report.txt'], copied: ['.locust/attachments/report.txt'] },
    'workspace:image': { ok: true, dataUrl: ${JSON.stringify(ATTACHED_PICTURE)}, path: '/tmp/locust-scene-attached/cover.png' }
  } : {}),
  'mission-history:list': () => ok({ missions, liveMissionIds: live, currentWorkspaceId: activeFolder?.id ?? WS, issueCount: 0, unreadableCount: 0, limitedRuntimes: {}, usageWindows: {} }),
  'mission-history:read': (id) => { const m = missions.find((one) => one.missionId === id); return m ? ok({ mission: m }) : { ok: false, error: { code: 'MISSION_UNAVAILABLE', message: 'made-up' } } },
  // The three teammates' agents are installed and ready, as Rust draws them (idle, working, "Message Codec…"); with
  // none ready Electron opens its install screen instead. Rust seeds the same ready agents in the paired scenes.
  'runtime-discovery:get': ok({ checkedAt: '2026-11-08T21:00:00Z', runtimes: RUNTIMES.map((id) => (READY.includes(id) ? { id, displayName: id, installed: true, version: '1.0.0', auth: 'authenticated', ready: true, status: 'ready' } : { id, displayName: id, installed: false, version: null, auth: 'unknown', ready: false, status: 'not-installed' })), npmPresent: true }),
  // Home is unaddressed in Electron. Give it the same route and mode as the native capture.
  'workspace-settings:read': scene.newChat === undefined ? SETTINGS : {
    ...SETTINGS,
    newChatRoute: { ...teammates.find((t) => t.teammateId === scene.newChat).route, mode: 'accept-edits' }
  },
  'models:list': ok({ models: [] }),
  'app:changelog': { version: '0.883.0', firstRun: false, entries: [] },
  'groups:list': ok({ groups: [], members: {}, left: {} }),
  'routines:list': ok({ routines: [] }),
  'rooms:list': ok({ rooms: [] }),
  'memory:list': ok({
    memories: scene.turn === 'end' ? [{
      memoryId: 'mem_thread_end_fixture', missionId: 'synthetic-ledger',
      text: 'Keep synthetic receipt fixtures separate from production.',
      scope: 'global', status: 'kept',
      by: { kind: 'teammate', id: 'codec', name: 'Codec' },
      createdAt: '2026-11-29T12:07:41Z', updatedAt: '2026-11-29T12:07:41Z', tags: []
    }] : [],
    forgotten: [], workspaceId: WS, workspaceName: ''
  }),
  'runtime:setup': ok({ runtimes: {}, workspaceBrief: null }),
  'worktrees:list': ok({ worktrees: [], reason: undefined }),
  'folder:list': () => ({ folders: allFolders, currentId: activeFolder?.id }),
  'folder:switch': (id) => {
    const found = allFolders.find((f) => f.id === id)
    if (!found) return { ok: false, message: 'unknown folder' }
    activeFolder = found
    return { ok: true, folder: found }
  },
  'remote-mcp:get': { enabled: false, apps: [], asking: [] },
  'usage:read': { ok: false, message: 'made-up' },
  'agent-accounts:call': { ok: true, accounts: [] },
  'runtime:commands': scene.turn === 'context'
    ? { claude: [{ name: 'compact', description: 'Clear conversation history but keep a summary', argumentHint: '' }] }
    : {},
  'mission:claude-context': (id) => scene.turn === 'context' && id === 'synthetic-ledger' ? {
    used: 118000, window: 400000,
    categories: [
      { name: 'Messages', tokens: 75000 }, { name: 'Skills', tokens: 20000 }, { name: 'System prompt', tokens: 15000 },
      { name: 'MCP tools', tokens: 8000 }, { name: 'Free space', tokens: 282000 }
    ]
  } : undefined,
  'queued-messages:read': { ok: true, rows: [] },
  'compare:reruns': [],
  'compare:list': ok({ compares: [] }),
  'panel-runs:list': [],
  'teammate:tune-lesson-list': ok({ lessons: [] }),
  'teammate:skills-list': ok({ skills: [] }),
  'login-item:get': { openAtLogin: false, available: true },
  'keep-running:get': { keepRunning: false },
  'stay-awake:get': { stayAwake: false },
  'runtime-updates:read': { automatic: false, checkedAt: undefined, agents: [] },
  'file:editors': [],
  'cloud:list': [],
  'cloud:where': { repo: undefined, branch: undefined, unpushed: undefined, dirty: false, codexReady: false },
  'away:since': {},
  'keychain:asking': { asking: false },
  'background:list': [],
  'claude-cloud:list': [],
  'own-commands:list': { ok: true, commands: [] },
  'calls:list': [],
  'cloud-turn:list': [],
  'runtime-artifacts:list': [],
  'conversation:references': { ok: true, references: [] }
})
// The preload theme paints the window; ThemeSetting.tsx reads the saved choice separately.
// A scene on a project folder (settings-own-copies): the Project folder page draws its rows only with one open.
if (scene.workspace) Object.assign(window.__refAnswers['app:info'], { workspacePath: scene.workspace, workspaceName: 'shop', workspaceMade: true })
if (scene.turn?.startsWith('gemini-')) window.__refAnswers['app-queue:read'] = []
if (scene.appearance) window.__refAnswers['appearance:get'] = { theme: scene.appearance, resolved: scene.theme, liquid: false }
if (${settingsSections}) Object.assign(window.__refAnswers, {
  'appearance:get': { theme: 'dark', resolved: 'dark', liquid: false },
  'voice:settings-read': { mode: 'openai', hasKey: true, openaiConsent: false },
  'voice-call:voices': 'cove',
  'phone:settings': { enabled: false, addresses: [] },
  'phone:anywhere': { enabled: false, connected: false, devices: [], nightApprovals: false },
  'account:status': { signedIn: { login: 'sample' }, sync: 'off', hasKey: true, syncing: false },
  'claude-remote-control:get': { enabled: false, phase: 'off', stdout: 'synthetic output', stderr: 'synthetic error', truncated: false },
  'scout:state': { settings: { on: true, everyMinutes: 10, watches: { comments: true, github: true, teammates: true, check: false }, notify: true, waitWhileWorking: true }, cards: [], lookIds: [] },
  'scout:away-status': { state: 'off' },
  'approval-rules:list': { ok: true, rules: [{ ruleId: 'sample-rule', effect: 'allow', kind: 'command', pattern: 'git status', createdAt: '2026-11-08T21:00:00Z', uses: 2 }] },
  'ownModels:list': ok({ models: [{ ownId: 'sample-model', name: 'Acme Chat', model: 'sample-model', baseUrl: 'https://example.invalid/v1', hasKey: false, chatOnly: false, createdAt: '2026-11-08T21:00:00Z' }] }),
  'ownModels:test': () => new Promise(() => {}),
  'own-commands:run': () => ({ ok: true, id: 'reference-command' })
})
if (replay) {
  const baseInfo = window.__refAnswers['app:info']()
  window.__refAnswers['app:info'] = { ...baseInfo, workspacePath: replay.folder.path, workspaceName: replay.folder.name, workspaceMade: true }
  window.__refAnswers['folder:list'] = { folders: [replay.folder], currentId: replay.folder.id }
  window.__refAnswers['mission-history:list'] = replay.history
  window.__refAnswers['mission-history:read'] = (id) => id === replay.id ? replay.one : undefined
  window.__refAnswers['teammates:list'] = ok({ teammates, missionOwners: { [replay.id]: 'codec' }, missionTitles: {}, missionPins: [] })
}
window.__refState = { scene, teammates, missions }
window.desktop = desktopApiOver(ipc, { platform: 'darwin', initialTheme: scene.theme, initialLiquid: false })
await import(${src('renderer/src/main.tsx')})
`

/* Vite's own import suffixes, as the app's build reads them: ?raw the file's text, ?inline a data URL, ?url a URL. */
function viteQueries() {
  return {
    name: 'vite-queries',
    setup(build) {
      build.onResolve({ filter: /\?(raw|inline|url|worker&url)$/ }, (a) => {
        const [path, query] = a.path.split('?')
        return { path: resolve(a.resolveDir, path), namespace: 'vite-query', pluginData: query }
      })
      build.onLoad({ filter: /.*/, namespace: 'vite-query' }, async (a) => {
        const bytes = await readFile(a.path)
        if (a.pluginData === 'raw') return { contents: bytes.toString('utf8'), loader: 'text' }
        if (a.pluginData === 'inline') return { contents: bytes, loader: 'dataurl' }
        // A worker's URL: the voice worklet, which no scene starts.
        return { contents: 'export default "about:blank"', loader: 'js' }
      })
    }
  }
}

await writeFile(join(work, 'entry.tsx'), ENTRY, 'utf8')
await esbuild.build({
  entryPoints: [join(work, 'entry.tsx')],
  bundle: true,
  format: 'esm',
  splitting: false,
  platform: 'browser',
  target: 'es2022',
  jsx: 'automatic',
  outdir: join(work, 'page'),
  entryNames: 'page',
  define: { 'process.env.NODE_ENV': '"production"', 'import.meta.env': '{"DEV":false,"PROD":true,"MODE":"production"}' },
  loader: { '.woff2': 'file', '.woff': 'file', '.ttf': 'file', '.png': 'file', '.svg': 'file', '.webp': 'file', '.jpg': 'file', '.jpeg': 'file', '.gif': 'file', '.mp3': 'file', '.wav': 'file', '.onnx': 'file', '.wasm': 'file' },
  alias: {
    '@renderer': join(DESKTOP, 'src', 'renderer', 'src'),
    ...aliases
  },
  plugins: [viteQueries()],
  nodePaths: [DEPS],
  absWorkingDir: DESKTOP,
  logLevel: 'error'
})
await writeFile(join(work, 'page', 'index.html'), '<!doctype html><html lang="en"><head><meta charset="UTF-8"><link rel="stylesheet" href="page.css"></head><body><div id="root"></div><script type="module" src="page.js"></script></body></html>', 'utf8')
console.log(`bundled into ${work}`)

await mkdir(OUT, { recursive: true })

/* The Rust side first: the release binary's headless scene mode, at picture-lock.sh's time and scale, isolated. */
const RUST_DIR = join(SHEETS, 'rust')
const sheets = !replay && !args.includes('--no-sheets')
if (sheets) await mkdir(join(SHEETS, 'electron'), { recursive: true })
if (sheets) {
  if (!existsSync(RUST_BIN)) throw new Error(`no release binary at ${RUST_BIN}: pass --rust-bin or set LOCUST_NATIVE_BIN`)
  await mkdir(RUST_DIR, { recursive: true })
  for (const scene of wanted) {
    const { rustScene, rustKey } = SCENES[scene]
    const crop = rustKey ? ['--size', WIDTH + 'x' + (SCENES[scene].command ? 800 : HEIGHT), '--fps', '10', '--crop', rustKey] : []
    if (geminiReply && !rustKey) crop.push('--size', WIDTH + 'x' + HEIGHT)
    const tree = rustKey ? [] : ['--tree', join(RUST_DIR, scene + '.tree.json')]
    const run = spawnSync('python3', [join(NATIVE, 'scripts', 'isolated-test-runner.py'), RUST_BIN, '--scene', rustScene ?? scene, '--snap', join(RUST_DIR, scene + '.png'), ...tree, '--at', '1', '--scale', '1', ...crop], { cwd: NATIVE, stdio: ['ignore', 'ignore', 'inherit'] })
    if (run.status !== 0) {
      if (!settingsSections) throw new Error(`rust render of ${scene} failed (${run.status})`)
      console.error(`rust: ${scene} unavailable (${run.status})`)
      continue
    }
    console.log(`rust: ${scene}`)
  }
}

/*
 * The Electron side. NOTHING MAY REACH THE SCREEN: error boxes are silenced and any uncaught error exits before
 * anything else runs, every window is show:false, and the file is syntax-checked (node --check) before Electron
 * is started on it. No top-level await: a .cjs file cannot have one.
 */
const MAIN = `'use strict'
const { app, dialog, BrowserWindow, nativeImage } = require('electron')
dialog.showErrorBox = () => {}
process.on('uncaughtException', (e) => { console.error(e); app.exit(1) })
process.on('unhandledRejection', (e) => { console.error(e); app.exit(1) })
const { writeFileSync, existsSync } = require('node:fs')
const { join } = require('node:path')
app.commandLine.appendSwitch('force-device-scale-factor', '1')
app.setPath('userData', ${JSON.stringify(join(work, 'profile'))})
app.on('window-all-closed', () => {})
if (process.platform === 'darwin' && app.dock) app.dock.hide()
setTimeout(() => { process.stderr.write('electron-refs: timed out\\n'); app.exit(2) }, 300000)
const SCENES = ${JSON.stringify(Object.fromEntries(wanted.map((name) => [name, SCENES[name]])))}
const OUT = ${JSON.stringify(OUT)}
const RUST_DIR = ${JSON.stringify(sheets ? RUST_DIR : '')}
const SHEETS = ${JSON.stringify(SHEETS)}
const W = ${WIDTH}, H = ${HEIGHT}, TOLERANCE = 8
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

/* A person's click, by an accessible name or a button's own words. */
const click = (label) => \`(() => {
  const want = \${JSON.stringify(label)}
  const all = [...document.querySelectorAll('button, [role=button], [role=tab], a')]
  const hit = all.find((b) => b.getAttribute('aria-label') === want) ?? all.find((b) => (b.innerText || '').trim() === want)
  if (!hit) return 'missing: ' + want
  hit.click(); return 'clicked: ' + want
})()\`
const STEPS = {
  team: ['Team'],
  'settings-appearance': ['Settings', 'Appearance'],
  'settings-general': ['Settings', 'General'],
  'settings-agents': ['Settings', 'AI agents'],
  'settings-teammates': ['Settings', 'Teammates'],
  'settings-models': ['Settings', 'Your own models'],
  'settings-workspace': ['Settings', 'Project folder'],
  // A finished turn's sidebar row, by its title (TURNS above).
  'open-context': ['Summarize this context fixture.'],
  'open-next': ['Clean up the update images.'],
  'open-steps': ['What does this project do? Check its tests.'],
  'open-failed': ['Run the tests and the build.'],
  'open-quiet': ['Create notes/a.txt containing the word ALPHA. Then say ONE.'],
  'open-command': ['Build the release and run its tests.'],
  'open-stopped': ['Check the project and run its tests.'],
  'open-decision': ['Clean up the duplicate notes files.\\nneeds you'],
  'open-attachment': ['Summarize it.'],
  'open-host-failure': ['Read the notes.'],
  'attach-files': ['Attach files or choose a folder', 'Attach files'],
  'open-end': ['Update the receipt fixtures and summarize what changed.'],
  'open-folder': ['Check the build in Codex.'],
  'open-files': ['Tidy the receipt module and write down the plan.'],
  'open-limit-edits': ['Tidy the receipt rows.'],
  'open-code-path': ['Show me the receipt total change.'],
  'open-gemini-reply': ['How much time does Antigravity add?'],
  'open-gemini-inline-list': ['What is the leanest Gemini route?'],
  home: ['Home'],
  'open-menu-model': ['GPT-6.1 Sol'],
  'open-menu-mode': ['Permission mode'],
  'open-menu-folder': ['No folder'],
  'open-menu-plus': ['Attach files or choose a folder']
}
const NAMES = { codec: 'Codec' }
const KEYED = ${JSON.stringify(KEYED)}
const ELEMENTS_DIR = ${JSON.stringify(sheets ? join(SHEETS, 'electron') : '')}
const REPLAY_ID = ${JSON.stringify(replay?.id ?? null)}
const visibleText = () => {
  const runs = []
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node.textContent.trim()
    if (!text || node.parentElement.closest('script,style,svg')) continue
    const style = getComputedStyle(node.parentElement)
    if (style.visibility === 'visible' && node.parentElement.checkVisibility({ opacityProperty: true })) {
      const range = document.createRange()
      range.selectNodeContents(node)
      const box = range.getBoundingClientRect()
      if (style.visibility !== 'visible' || box.width <= 0 || box.height <= 0) continue
      let bounds = [0, 0, innerWidth, innerHeight]
      for (let parent = node.parentElement; parent; parent = parent.parentElement) {
        const css = getComputedStyle(parent)
        const rect = parent.getBoundingClientRect()
        if (css.overflowX !== 'visible') {
          bounds[0] = Math.max(bounds[0], rect.left)
          bounds[2] = Math.min(bounds[2], rect.right)
        }
        if (css.overflowY !== 'visible') {
          bounds[1] = Math.max(bounds[1], rect.top)
          bounds[3] = Math.min(bounds[3], rect.bottom)
        }
      }
      if (![...range.getClientRects()].some(r => r.right > bounds[0] && r.left < bounds[2] &&
          r.bottom > bounds[1] && r.top < bounds[3])) continue
      const within = (selector) => Boolean(node.parentElement.closest(selector))
      let kind = 'text'
      if (within('.lc-livestep__quiet')) kind = 'quiet line'
      else if (within('.lc-livestep__clock')) kind = 'live clock'
      else if (within('.lc-livestep')) kind = 'live status'
      else if (within('.lc-steps__line')) kind = 'activity summary'
      else if (within('.lc-conv, .lc-teammate__mission')) kind = 'sidebar text'
      else if (within('.lc-msg, .lc-thread')) kind = 'thread text'
      runs.push({ text, role: 'text', kind,
        rect: [box.x, box.y, box.width, box.height], color: style.color, font: parseFloat(style.fontSize) })
    }
  }
  return runs
}

/*
 * THE ELEMENT DUMP the compare reads (scripts/parity-compare.mjs), from the page as drawn:
 *  - one text item per element that holds words directly (its inline children folded in, as a line of a paragraph
 *    reads), with the words as shown (text-transform applied), the box of the words themselves, the text colour, the
 *    ground behind them (every background from the first opaque one down, laid over each other; groundFallback and
 *    groundLayers when no opaque one was found and the theme ground stood in) and the alignment;
 *  - one keyed item per element of KEYED (Rust key -> its selector) found on the page: elements with no words of their own
 *    (the send button, rings) that the words cannot anchor;
 *  - one labelled item per other element with an aria-label (or a title) and no words (the mic, the face buttons, the
 *    header's toggles), with its box, fill, ground and, when it draws one, its ring (a border, outline or spread shadow:
 *    the selected face's focus edge). Form fields are left out: their words are a placeholder or a value.
 * Every colour is #rrggbbaa in sRGB, read back through a canvas, as the Rust tree writes its colours.
 */
const parsePseudoContent = ${parsePseudoContent.toString()}
const placePseudoText = ${placePseudoText.toString()}
const domElements = (KEYED, themeGround) => {
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = 1
  const ctx = canvas.getContext('2d', { willReadFrequently: true })
  const rgba = (css) => {
    ctx.clearRect(0, 0, 1, 1)
    ctx.fillStyle = '#00000000'
    ctx.fillStyle = css
    ctx.fillRect(0, 0, 1, 1)
    return [...ctx.getImageData(0, 0, 1, 1).data]
  }
  const hex = (c) => '#' + c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('')
  const over = (top, under) => {
    const a = top[3] / 255
    return [0, 1, 2].map((i) => top[i] * a + under[i] * (1 - a)).concat(255)
  }
  // The ground behind an element, and whether the page drew it: groundFallback is true when no element under it has an
  // opaque background, so the theme ground stands in for the window's vibrancy the hidden window cannot draw; then
  // groundLayers holds the translucent backgrounds it does draw over that (a selected row's fill), top first, each with
  // the lc- classes (or tag) of the element that draws it.
  const groundOf = (el) => {
    const layers = [], from = []
    for (let at = el; at; at = at.parentElement) {
      const c = rgba(getComputedStyle(at).backgroundColor)
      if (c[3] > 0) { layers.push(c); from.push(([...at.classList].filter((n) => n.startsWith('lc-')).slice(0, 2).join('.')) || at.tagName.toLowerCase()) }
      if (c[3] === 255) break
    }
    const drawn = layers.length > 0 && layers[layers.length - 1][3] === 255
    const own = drawn ? [] : layers.map((c, i) => ({ color: hex(c), at: from[i] }))
    let g = drawn ? layers.pop() : rgba(themeGround)
    while (layers.length) g = over(layers.pop(), g)
    return { ground: hex(g), groundFallback: !drawn, ...(own.length ? { groundLayers: own } : {}) }
  }
  const visibleIn = (el, rects) => {
    if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false
    let bounds = [0, 0, innerWidth, innerHeight]
    for (let parent = el; parent; parent = parent.parentElement) {
      const css = getComputedStyle(parent)
      if (css.overflowX === 'visible' && css.overflowY === 'visible') continue
      const rect = parent.getBoundingClientRect()
      if (css.overflowX !== 'visible') { bounds[0] = Math.max(bounds[0], rect.left); bounds[2] = Math.min(bounds[2], rect.right) }
      if (css.overflowY !== 'visible') { bounds[1] = Math.max(bounds[1], rect.top); bounds[3] = Math.min(bounds[3], rect.bottom) }
    }
    const inside = rects.filter((r) => r.width > 0 && r.height > 0 && r.right > bounds[0] && r.left < bounds[2] && r.bottom > bounds[1] && r.top < bounds[3])
    // The part that shows: words cut off by an ellipsis or a scroll edge count only up to that edge.
    return inside.length ? inside.map((r) => DOMRect.fromRect({ x: Math.max(r.left, bounds[0]), y: Math.max(r.top, bounds[1]),
      width: Math.min(r.right, bounds[2]) - Math.max(r.left, bounds[0]), height: Math.min(r.bottom, bounds[3]) - Math.max(r.top, bounds[1]) })) : undefined
  }
  const transform = (text, how) => how === 'uppercase' ? text.toUpperCase() : how === 'lowercase' ? text.toLowerCase()
    : how === 'capitalize' ? text.replace(/\\b\\p{L}/gu, (c) => c.toUpperCase()) : text
  const holders = new Map()
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const parent = node.parentElement
    if (!node.data.trim() || !parent || parent.closest('script,style,svg,template')) continue
    let holder = parent
    while (holder.parentElement && ['inline', 'contents'].includes(getComputedStyle(holder).display) && holder !== document.body) holder = holder.parentElement
    const range = document.createRange()
    range.selectNodeContents(node)
    const rects = visibleIn(parent, [...range.getClientRects()])
    if (!rects) continue
    const css = getComputedStyle(parent)
    if (!holders.has(holder)) holders.set(holder, { parts: [], rects: [], color: css.color, font: parseFloat(css.fontSize) })
    const h = holders.get(holder)
    const drawn = rects
    const last = h.rects[h.rects.length - 1]
    const gap = last && drawn[0] && Math.abs(drawn[0].top - last.top) < 2 && drawn[0].left - last.right > 2
    if (gap && !/\\s$/.test(h.parts[h.parts.length - 1]) && !/^\\s/.test(node.data)) h.parts.push(' ')
    h.parts.push(transform(node.data, css.textTransform))
    h.rects.push(...drawn)
  }
  const box = (rects) => {
    const l = Math.min(...rects.map((r) => r.left)), t = Math.min(...rects.map((r) => r.top))
    const r = Math.max(...rects.map((r) => r.right)), b = Math.max(...rects.map((r) => r.bottom))
    return [l, t, r - l, b - t].map((v) => Math.round(v * 100) / 100)
  }
  const where = (el) => {
    const names = []
    for (let at = el; at && at !== document.body; at = at.parentElement) {
      const cls = [...at.classList].filter((c) => c.startsWith('lc-')).slice(0, 2)
      if (cls.length) names.push(cls.join('.'))
    }
    return names.reverse().join(' > ')
  }
  const items = []
  for (const [holder, h] of holders) {
    const text = h.parts.join('').replace(/\\s+/g, ' ').trim()
    if (!text || !h.rects.length) continue
    const css = getComputedStyle(holder)
    items.push({ kind: 'text', text, rect: box(h.rects), color: hex(rgba(h.color)), ...groundOf(holder), font: h.font,
      align: ['center', '-webkit-center'].includes(css.textAlign) ? 'center' : ['right', 'end', '-webkit-right'].includes(css.textAlign) ? 'right' : 'left',
      where: where(holder) })
  }
  const pseudoTextNotPlaced = []
  const px = (value) => /^-?(?:\\d+\\.?\\d*|\\.\\d+)px$/.test(value) ? parseFloat(value) : NaN
  const place = (el, css, before, otherHasBox) => {
    const host = getComputedStyle(el)
    const bounds = el.getBoundingClientRect()
    // Client boxes have transformed coordinates; only the pseudo's own 2D transform is handled here.
    for (let at = el; at; at = at.parentElement) {
      const style = getComputedStyle(at)
      if (style.transform !== 'none' || style.rotate !== 'none' || style.scale !== 'none'
        || style.translate !== 'none' || Number(style.zoom) !== 1) return undefined
    }
    if (css.writingMode !== 'horizontal-tb' || css.direction !== 'ltr'
      || ['Top', 'Right', 'Bottom', 'Left'].some(side => px(css['margin' + side]) !== 0
        || px(css['border' + side + 'Width']) !== 0 || px(css['padding' + side]) !== 0)) return undefined
    const metrics = { width: px(css.width), height: px(css.height) }
    if (css.transform !== 'none') {
      const matrix = new DOMMatrixReadOnly(css.transform)
      const origin = css.transformOrigin.split(' ').map(px)
      if (!matrix.is2D || !origin.slice(0, 2).every(Number.isFinite)) return undefined
      metrics.matrix = [matrix.a, matrix.b, matrix.c, matrix.d, matrix.e, matrix.f]
      metrics.origin = origin
    }
    if (css.position === 'absolute' && host.position !== 'static' && el.getClientRects().length === 1
      && host.display !== 'inline' && el.scrollLeft === 0 && el.scrollTop === 0) {
      const box = { left: bounds.left + px(host.borderLeftWidth), top: bounds.top + px(host.borderTopWidth),
        right: bounds.right - px(host.borderRightWidth), bottom: bounds.bottom - px(host.borderBottomWidth) }
      return placePseudoText({ kind: 'absolute', box, ...metrics,
        sides: { top: px(css.top), bottom: px(css.bottom), left: px(css.left), right: px(css.right) } })
    }
    if (!['flex', 'inline-flex'].includes(host.display) || host.flexDirection !== 'row'
      || host.flexWrap !== 'nowrap' || host.direction !== 'ltr' || host.writingMode !== 'horizontal-tb'
      || host.alignItems !== 'center' || !['auto', 'center'].includes(css.alignSelf)
      || !['normal', 'start', 'flex-start', 'center', 'end', 'flex-end'].includes(host.justifyContent)
      || css.position !== 'static' || css.order !== '0' || otherHasBox) return undefined
    const gap = host.columnGap === 'normal' ? 0 : px(host.columnGap)
    const children = [...el.childNodes].filter(node => node.nodeType === Node.ELEMENT_NODE || node.nodeType === Node.TEXT_NODE && node.data.trim())
    if (children.some(node => node.nodeType === Node.ELEMENT_NODE && (
      Number(getComputedStyle(node).order) !== 0 || getComputedStyle(node).display === 'contents'
    ))) return undefined
    const candidates = before ? children : children.reverse()
    let neighbor
    for (const node of candidates) {
      if (node.nodeType === Node.ELEMENT_NODE) {
        const style = getComputedStyle(node)
        if (style.display === 'none' || ['absolute', 'fixed'].includes(style.position)) continue
        if (style.position !== 'static' || style.transform !== 'none'
          || px(style.marginLeft) !== 0 || px(style.marginRight) !== 0) return undefined
        neighbor = node.getBoundingClientRect()
      } else {
        // A single text run supplies the adjacent anonymous flex item's edge.
        if (/\\s/.test(node.data[0]) || /\\s/.test(node.data.at(-1)) || host.textIndent !== '0px'
          || !['start', 'left'].includes(host.textAlign) || host.whiteSpace !== 'normal') return undefined
        const range = document.createRange()
        range.selectNodeContents(node)
        const rects = range.getClientRects()
        if (rects.length !== 1) return undefined
        neighbor = rects[0]
      }
      break
    }
    const box = {
      left: bounds.left + px(host.borderLeftWidth) + px(host.paddingLeft),
      right: bounds.right - px(host.borderRightWidth) - px(host.paddingRight),
      top: bounds.top + px(host.borderTopWidth) + px(host.paddingTop),
      bottom: bounds.bottom - px(host.borderBottomWidth) - px(host.paddingBottom),
    }
    return placePseudoText({ kind: 'flex', box, ...metrics, neighbor, gap, before })
  }
  for (const el of [document.body, ...document.body.querySelectorAll('*')]) {
    if (el.closest('script,style,svg,template') || !visibleIn(el, [...el.getClientRects()])) continue
    const pseudos = ['::before', '::after'].map(pseudo => [pseudo, getComputedStyle(el, pseudo)])
    for (const [pseudo, css] of pseudos) {
      const parsed = parsePseudoContent(css.content)
      if (!parsed || css.display === 'none' || css.visibility !== 'visible' || Number(css.opacity) === 0
        || rgba(css.color)[3] === 0) continue
      const text = transform(parsed, css.textTransform).replace(/\\s+/g, ' ').trim()
      if (!text) continue
      const other = pseudos[pseudo === '::before' ? 1 : 0][1]
      const otherHasBox = !['none', 'normal'].includes(other.content)
        && other.display !== 'none' && !['absolute', 'fixed'].includes(other.position)
      const rect = place(el, css, pseudo === '::before', otherHasBox)
      const at = where(el)
      if (!rect) {
        pseudoTextNotPlaced.push({ text, pseudo, where: at })
        continue
      }
      const visible = visibleIn(el, [DOMRect.fromRect(rect)])
      if (!visible) continue
      items.push({ kind: 'text', text, rect: box(visible), color: hex(rgba(css.color)), ...groundOf(el),
        font: parseFloat(css.fontSize), align: css.textAlign === 'center' ? 'center'
          : ['right', 'end'].includes(css.textAlign) ? 'right' : 'left',
        where: at ? at + ' > ' + pseudo : pseudo })
    }
  }
  for (const [key, { selector }] of Object.entries(KEYED)) {
    const el = [...document.querySelectorAll(selector)].find((one) => visibleIn(one, [one.getBoundingClientRect()]))
    if (!el) continue
    const r = el.getBoundingClientRect()
    items.push({ kind: 'keyed', key, rect: box([r]), fill: hex(rgba(getComputedStyle(el).backgroundColor)), ...groundOf(el), where: where(el) })
  }
  const keyedEls = new Set(Object.values(KEYED).flatMap(({ selector }) => [...document.querySelectorAll(selector)]))
  const ringOf = (css) => {
    const line = (style, width, color) => {
      const w = style === 'none' || style === 'hidden' ? 0 : parseFloat(width) || 0
      const c = rgba(color)
      return w > 0 && c[3] > 0 ? { color: hex(c), width: w } : undefined
    }
    const shadow = /^(rgba?[(][^)]*[)]) 0px 0px 0px ([0-9.]+)px/.exec(css.boxShadow)
    const spread = shadow && line('solid', shadow[2], shadow[1])
    return line(css.borderTopStyle, css.borderTopWidth, css.borderTopColor) ?? line(css.outlineStyle, css.outlineWidth, css.outlineColor) ?? spread
  }
  for (const el of document.querySelectorAll('[aria-label], [title]')) {
    if (keyedEls.has(el) || el.closest('script,style,template') || el.matches('input, textarea, select')) continue
    // PlusMenu.tsx:186–195: closed satellites share the trigger's box but are hidden and cannot be reached.
    // Their labels count only once the person opens the menu; the trigger is independently named.
    if (el.matches('.lc-plusmenu__satellite[aria-hidden="true"]')) continue
    const label = (el.getAttribute('aria-label') || el.getAttribute('title') || '').replace(/\\s+/g, ' ').trim()
    if (!label || (el instanceof HTMLElement && el.innerText.trim())) continue
    const r = el.getBoundingClientRect()
    if (!visibleIn(el, [r])) continue
    const css = getComputedStyle(el)
    const ring = ringOf(css)
    items.push({ kind: 'labelled', label, rect: box([r]), fill: hex(rgba(css.backgroundColor)), ...groundOf(el), ...(ring ? { ring } : {}), where: where(el) })
  }
  return { viewport: [innerWidth, innerHeight], elements: items, pseudoTextNotPlaced }
}

/* Rust | Electron | difference, side by side; the difference is red where a channel differs by more than 8. */
// Sections can be different heights. Align their top left and count uncovered pixels as different.
function sectionSheet(scene, electronPng) {
  const rustPath = join(RUST_DIR, scene + '.png')
  if (!existsSync(rustPath)) return undefined
  const rust = nativeImage.createFromPath(rustPath)
  const rs = rust.getSize(), es = electronPng.getSize()
  const r = rust.toBitmap(), e = electronPng.toBitmap()
  const w = Math.max(rs.width, es.width), h = Math.max(rs.height, es.height)
  const out = Buffer.alloc(w * 3 * h * 4)
  let differ = 0
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const rp = x < rs.width && y < rs.height ? (y * rs.width + x) * 4 : -1
    const ep = x < es.width && y < es.height ? (y * es.width + x) * 4 : -1
    const off = (y * w * 3 + x) * 4
    if (rp >= 0) r.copy(out, off, rp, rp + 4)
    if (ep >= 0) e.copy(out, off + w * 4, ep, ep + 4)
    const diff = rp < 0 || ep < 0 || [0, 1, 2].some(i => Math.abs(r[rp + i] - e[ep + i]) > TOLERANCE)
    if (diff) differ++
    const p = off + w * 8
    out[p] = diff ? 40 : 60
    out[p + 1] = diff ? 40 : 60
    out[p + 2] = diff ? 230 : 60
    out[p + 3] = 255
  }
  console.log(scene + ' size: Rust ' + rs.width + '×' + rs.height + ', Electron ' + es.width + '×' + es.height)
  writeFileSync(join(SHEETS, scene + '.sheet.png'), nativeImage.createFromBitmap(out, { width: w * 3, height: h }).toPNG())
  return differ / (w * h)
}
function sheet(scene, electronPng) {
  const rustPath = join(RUST_DIR, scene + '.png')
  if (!existsSync(rustPath)) return undefined
  const rust = nativeImage.createFromPath(rustPath)
  const r = rust.getSize().width === W ? rust.toBitmap() : rust.resize({ width: W, height: H, quality: 'best' }).toBitmap()
  const e = electronPng.toBitmap()
  const out = Buffer.alloc(W * 3 * H * 4)
  let differ = 0
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const i = (y * W + x) * 4
      const row = y * W * 3 * 4
      r.copy(out, row + x * 4, i, i + 4)
      e.copy(out, row + (W + x) * 4, i, i + 4)
      const d = Math.max(Math.abs(r[i] - e[i]), Math.abs(r[i + 1] - e[i + 1]), Math.abs(r[i + 2] - e[i + 2]))
      const o = row + (2 * W + x) * 4
      if (d > TOLERANCE) { differ++; out[o] = 40; out[o + 1] = 40; out[o + 2] = 230; out[o + 3] = 255 }
      else { const g = Math.round((r[i] + r[i + 1] + r[i + 2]) / 3 * 0.35); out[o] = g; out[o + 1] = g; out[o + 2] = g; out[o + 3] = 255 }
    }
  }
  const image = nativeImage.createFromBitmap(out, { width: W * 3, height: H })
  writeFileSync(join(SHEETS, scene + '.sheet.png'), image.toPNG())
  return differ / (W * H)
}

async function main() {
  await app.whenReady()
  const report = {}
  for (const name of Object.keys(SCENES)) {
    const scene = SCENES[name]
    const win = new BrowserWindow({ show: false, width: W, height: scene.command ? 800 : H, useContentSize: true, paintWhenInitiallyHidden: true, backgroundColor: scene.theme === 'light' ? '#f3f2ee' : '#090a0c', webPreferences: { backgroundThrottling: false, ...(${geminiReply} && process.platform === 'linux' ? { offscreen: true } : {}) } })
    win.webContents.on('console-message', (e) => { if (e.level === 'error') process.stderr.write('[' + name + '] ' + String(e.message).slice(0, process.env.REF_LONG ? 4000 : 300) + '\\n') })
    await win.loadFile(${JSON.stringify(join(work, 'page', 'index.html'))}, { query: { scene: name } })
    await win.webContents.insertCSS(${JSON.stringify(DECIDED)})
    await sleep(2500)
    const steps = []
    if (REPLAY_ID) {
      const row = '[data-mission-id=' + JSON.stringify(REPLAY_ID) + '], .lc-teammate__mission'
      if (!await win.webContents.executeJavaScript('(() => { const rows = document.querySelectorAll(' + JSON.stringify(row) + '); if (rows.length !== 1) return false; rows[0].click(); return true })()')) {
        if (process.env.REF_DEBUG) console.log(await win.webContents.executeJavaScript(process.env.REF_DEBUG))
        throw new Error('replay conversation row was not listed')
      }
    }
    if (!scene.thread && scene.open) steps.push(await win.webContents.executeJavaScript(click(NAMES[scene.open] + ' — open their conversation')))
    for (const step of scene.go) {
      if (step === 'context-menu') {
        const clicked = await win.webContents.executeJavaScript(\`(() => {
          const ring = document.querySelector('button.lc-contextring__button')
          if (!ring) return false
          ring.click()
          return true
        })()\`)
        if (!clicked) throw new Error(name + ': no context ring button for the completed Claude turn')
        steps.push('clicked: context ring')
      } else {
        for (const label of STEPS[step]) { steps.push(await win.webContents.executeJavaScript(click(label))); await sleep(700) }
      }
    }
    await sleep(1200)
    if (scene.turn === 'context' && !await win.webContents.executeJavaScript(
      \`Boolean(document.querySelector('.lc-menu--context .lc-contextbreakdown'))\`
    )) throw new Error(name + ': the context menu did not draw its /context breakdown')
    writeFileSync(join(${JSON.stringify(work)}, name + '.asked.json'), await win.webContents.executeJavaScript('JSON.stringify([...window.__refAsked])'))
    writeFileSync(join(${JSON.stringify(work)}, name + '.txt'), await win.webContents.executeJavaScript('document.body.innerText'))

    if (scene.turn?.startsWith('gemini-')) {
      const drawn = await win.webContents.executeJavaScript(\`(() => {
        const root = document.querySelector('.lc-thread__column')
        if (!root) return null
        const styles = el => {
          const css = getComputedStyle(el)
          return { text: el.textContent, tag: el.tagName, fontSize: css.fontSize, lineHeight: css.lineHeight,
            fontWeight: css.fontWeight, fontStyle: css.fontStyle, color: css.color, top: el.getBoundingClientRect().y }
        }
        const measure = selector => [...root.querySelectorAll(selector)].map(styles)
        return { headings: measure('.lc-heading'), emphasis: measure('em'), lists: measure('.lc-list li'),
          colors: measure('.lc-code__coloured span'), codeRuns: measure('.lc-code'),
          tables: root.querySelectorAll('.lc-table').length, rows: root.querySelectorAll('.lc-table tbody tr').length,
          code: [...root.querySelectorAll('.lc-code__lang')].map(el => el.textContent),
          links: [...root.querySelectorAll('.lc-linklabel')].map(el => el.textContent),
          rules: root.querySelectorAll('.lc-hr').length,
          viewport: [innerWidth, innerHeight], theme: document.documentElement.dataset.theme }
      })()\`)
      if (!drawn || drawn.viewport[0] !== W || drawn.viewport[1] !== H || drawn.theme !== scene.theme || (scene.turn === 'gemini-reply' && (
        drawn.headings.length !== 7 || drawn.tables !== 1 || drawn.rows !== 4 || drawn.rules !== 2 ||
        drawn.code.join(',') !== 'markdown,bash,json' || !drawn.links.includes('wire.log') || drawn.colors.length === 0
      )) || (scene.turn === 'gemini-inline-list' && drawn.lists.length !== 4)) {
        const errors = await win.webContents.executeJavaScript('window.__refErrors')
        throw new Error(name + ': the renderer did not draw the Gemini fixture in the requested theme: ' + JSON.stringify({ drawn, errors }))
      }
      writeFileSync(join(OUT, name + '.typography.json'), JSON.stringify(drawn, null, 2))
    }
    if (name === 'settings-light') {
      // ThemeSetting.tsx's Light case must have finished reading the fake saved choice before this is a reference.
      const theme = await win.webContents.executeJavaScript(\`(() => {
        const control = document.querySelector('[aria-label="Which theme Locust is drawn in"]')
        return {
          drawn: document.documentElement.dataset.theme,
          selected: control?.querySelector('[aria-checked=true]')?.textContent,
          lede: control?.closest('.lc-settingline')?.querySelector('.lc-settings__lede')?.textContent
        }
      })()\`)
      if (theme.drawn !== 'light' || theme.selected !== 'Light' || theme.lede !== 'Light. For a bright room, or a desktop that is light.') {
        throw new Error('settings-light did not draw its saved Light choice: ' + JSON.stringify(theme))
      }
    }
    if (process.env.REF_DEBUG) process.stdout.write(String(await win.webContents.executeJavaScript(process.env.REF_DEBUG)) + '\\n')
    if (REPLAY_ID) {
      const asked = await win.webContents.executeJavaScript('[...window.__refAsked.keys()]')
      const errors = await win.webContents.executeJavaScript('window.__refErrors.length')
      if (errors) throw new Error('replay renderer recorded errors')
      if (!await win.webContents.executeJavaScript('Boolean(document.querySelector(' + JSON.stringify('[data-mission-id=' + JSON.stringify(REPLAY_ID) + '][aria-current=true], .lc-teammate__mission.is-active') + '))')) {
        throw new Error('replay conversation row did not open')
      }
      win.webContents.debugger.attach('1.3')
      const ax = await win.webContents.debugger.sendCommand('Accessibility.getFullAXTree')
      const dom = await win.webContents.debugger.sendCommand('DOMSnapshot.captureSnapshot', {
        computedStyles: ['color', 'font-size']
      })
      win.webContents.debugger.detach()
      const geometry = new Map()
      for (const { nodes, layout } of dom.documents) {
        layout.nodeIndex.forEach((index, offset) => {
          const [color, font] = layout.styles[offset].map(value => dom.strings[value])
          geometry.set(nodes.backendNodeId[index], { rect: layout.bounds[offset], color, font })
        })
      }
      const accessibility = ax.nodes.map(node => ({ ...node, ...geometry.get(node.backendDOMNodeId) }))
      const elements = await win.webContents.executeJavaScript('(' + visibleText.toString() + ')()')
      writeFileSync(join(OUT, name + '.json'), JSON.stringify({ viewport: [W, H], elements, accessibility }))
      const faked = asked.filter(channel => !['mission-history:list', 'mission-history:read'].includes(channel))
      process.stdout.write('stubbed IPC: ' + faked.sort().join(', ') + '\\n')
    }
    if (ELEMENTS_DIR && !scene.crop) {
      const ground = JSON.stringify(scene.theme === 'light' ? '#f3f2ee' : '#090a0c')
      const dump = await win.webContents.executeJavaScript('(() => { const parsePseudoContent = ' + parsePseudoContent.toString() + '; const placePseudoText = ' + placePseudoText.toString() + '; return (' + domElements.toString() + ')(' + JSON.stringify(KEYED) + ', ' + ground + ') })()')
      writeFileSync(join(ELEMENTS_DIR, name + '.dom.json'), JSON.stringify({ scene: name, referee: ${JSON.stringify(sourceCommit)}, decided: ${JSON.stringify(decidedMark(DECIDED))}, ...dump }, null, 1))
    }
    if (scene.command) {
      const command = JSON.stringify('!' + scene.command)
      await win.webContents.executeJavaScript('(() => { const el = document.querySelector("textarea[aria-label=Message]"); if (!el) throw Error("missing command composer"); Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,"value").set.call(el, ' + command + '); el.dispatchEvent(new InputEvent("input",{bubbles:true})); })()')
      await win.webContents.executeJavaScript('document.querySelector("textarea[aria-label=Message]").dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true,cancelable:true}))')
      await win.webContents.executeJavaScript('window.__refEmit("own-commands:done",{id:"reference-command",output:"hello",exitCode:0,stopped:false})')
      await win.webContents.executeJavaScript('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))')
    }
    let clip
    if (scene.crop) {
      const label = JSON.stringify(scene.heading ?? ''), selector = JSON.stringify(scene.crop)
      clip = await win.webContents.executeJavaScript('(() => { const heading = [...document.querySelectorAll("h2,h3")].find(el => el.textContent.trim() === ' + label + '); const parent = heading && heading.closest(' + selector + '); const el = ' + label + ' ? parent : document.querySelector(' + selector + '); if (!el) return; el.setAttribute("data-locust-reference-section", ""); el.scrollIntoView({block:"nearest"}); const r = el.getBoundingClientRect(); if (r.y < 0 || r.bottom > innerHeight) return; return {x: Math.floor(r.x), y: Math.floor(r.y), width: Math.ceil(r.right) - Math.floor(r.x), height: Math.ceil(r.bottom) - Math.floor(r.y)}; })()')
      if (!clip) throw new Error('unavailable or clipped section: ' + name + ' (' + scene.heading + ')')
      if (scene.pressed) {
        const tool = JSON.stringify(scene.pressed), section = JSON.stringify('[data-locust-reference-section]')
        const pressed = await win.webContents.executeJavaScript('(() => { const el = document.querySelector(' + section + '); const b = el && [...el.querySelectorAll("button")].find(b => b.innerText.trim() === ' + tool + '); if (!b) return false; b.click(); return true; })()')
        if (!pressed) throw new Error('could not press ' + scene.pressed + ' in ' + name)
        await win.webContents.executeJavaScript('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))')
        clip = await win.webContents.executeJavaScript('(() => {const r = document.querySelector(' + section + ').getBoundingClientRect();return {x:Math.floor(r.x),y:Math.floor(r.y),width:Math.ceil(r.right)-Math.floor(r.x),height:Math.ceil(r.bottom)-Math.floor(r.y)};})()')
      }
    }
    if (clip) {
      const selector = JSON.stringify('[data-locust-reference-section]')
      const visible = await win.webContents.executeJavaScript('(() => { const element = document.querySelector(' + selector + '); if (!element) return ""; return element.innerText; })()')
      if (scene.command && (!visible.includes('!printf hello') || !visible.includes('Exit 0'))) {
        throw new Error('command fixture did not reach the completed row: ' + visible)
      }
      await win.webContents.executeJavaScript('Promise.allSettled([...(document.querySelector(' + selector + ')?.getAnimations({subtree:true}) ?? [])].filter(a => Number.isFinite(a.effect.getComputedTiming().endTime)).map(a => a.finished))')
    }
    let picture = await win.webContents.capturePage()
    if (clip) picture = picture.crop(clip)
    if (!clip && picture.getSize().width !== W) picture = picture.resize({ width: W, height: H, quality: 'best' })
    writeFileSync(join(OUT, name + '.png'), picture.toPNG())
    const share = RUST_DIR ? (clip ? sectionSheet(name, picture) : sheet(name, picture)) : undefined
    report[name] = { steps, differ: share }
    process.stdout.write('electron: ' + name + ' ' + steps.join('; ') + (share === undefined ? '' : ' | ' + (share * 100).toFixed(1) + '% of pixels differ') + '\\n')
    win.destroy()
  }
  if (RUST_DIR) writeFileSync(join(SHEETS, 'report.json'), JSON.stringify(report, null, 2))
  app.exit(0)
}
main().catch((error) => { process.stderr.write('electron-refs: ' + String((error && error.stack) || error) + '\\n'); app.exit(1) })
`
const mainPath = join(work, 'main.cjs')
await writeFile(mainPath, MAIN, 'utf8')
const check = spawnSync(process.execPath, ['--check', mainPath], { stdio: 'inherit' })
if (check.status !== 0) throw new Error(`main.cjs failed node --check (${mainPath}): Electron not started`)

const code = await new Promise((done) => {
  const flags = geminiReply && process.platform === 'linux' && !process.env.DISPLAY
    ? ['--ozone-platform=headless', '--screen-info={1920x' + String(Math.max(2400, HEIGHT)) + '}', '--disable-gpu']
    : settingsSections && process.platform === 'linux' && process.env.DISPLAY ? ['--ozone-platform=x11', '--disable-gpu'] : []
  const child = spawn(electron, [mainPath, '--force-device-scale-factor=1', ...flags], { stdio: ['ignore', 'inherit', 'inherit'] })
  child.on('close', done)
})
/* The element compare: each full scene's Rust tree against its Electron dump, mismatches into SHEETS/compare. */
// Gemini is a case-specific comparison on a newer referee, not a picture-ratchet input.
if (code === 0 && sheets && !geminiReply) {
  const compared = compareFolder(SHEETS, wanted.filter((name) => !SCENES[name].crop), option('--register'))
  for (const [name, { counts }] of Object.entries(compared)) {
    console.log(`compare: ${name} ${counts.open} open, ${counts.approved} approved ${JSON.stringify(counts.byKind)}`)
  }
  const lists = Object.fromEntries(Object.entries(compared).map(([name, { mismatches }]) => [name, mismatches]))
  for (const line of deadRowWarnings(readRegister(option('--register') ?? REGISTER_PATH), lists)) console.log(line)
}
if (!args.includes('--keep')) await rm(work, { recursive: true, force: true })
else console.log(`kept ${work}`)
process.exit(code ?? 1)
}
