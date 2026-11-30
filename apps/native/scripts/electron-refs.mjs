#!/usr/bin/env node
// Electron's reference pictures for the Rust window's locked scenes (picture_tests.rs LOCKED): the Electron renderer,
// drawn headless in the same made-up state as each Rust scene, beside the Rust render and their difference.
//
//   node scripts/electron-refs.mjs [--only empty,people] [--deps <node_modules>] [--rust-bin <locust-native>]
//        [--sheets <folder>] [--no-sheets] [--keep]   (--keep leaves the bundle and main.cjs in the temp folder)
//
// What it does, all of it offscreen:
//  1. bundles apps/desktop's own renderer (this checkout's source) with esbuild, behind a made-up `window.desktop`:
//     the real desktopApiOver (shared/desktop-api.ts) over a fake ipcRenderer that answers each call from the scene's
//     state below -- the Rust scene's teammates, conversations and settings, never a real profile;
//  2. opens it in an Electron BrowserWindow with show:false (never on screen), 1215x800 at scale 1 as the Rust
//     pictures are, puts the window where the scene is (a click or two, as a person would) and captures the page into
//     pictures/electron/NAME.png;
//  3. renders the Rust side with the release binary's headless scene mode (`--scene NAME --snap out.png --at 1
//     --scale 1`, through scripts/isolated-test-runner.py, as scripts/picture-lock.sh does) and writes one sheet per
//     scene, Rust | Electron | difference, into --sheets (default ~/work/scratch/evidence/electron-refs), with the
//     share of pixels that differ by more than picture_tests.rs's tolerance (8 levels).
//
// Dependencies: Electron, esbuild (vite's) and the renderer's packages come from a node_modules that has them:
// --deps, else LOCUST_ELECTRON_DEPS, else apps/desktop/node_modules when installed, else the main checkout's
// (~/work/locust/apps/desktop/node_modules). The source drawn is always this checkout's. Nothing is sent anywhere,
// nothing is signed in to, and no Locust data folder is read: the window's profile is a throwaway folder.

import { spawn, spawnSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { homedir, tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const NATIVE = resolve(here, '..')
const REPO = resolve(NATIVE, '..', '..')
const DESKTOP = join(REPO, 'apps', 'desktop')
const args = process.argv.slice(2)
const option = (name, fallback) => (args.includes(name) ? args[args.indexOf(name) + 1] : fallback)

const depsCandidates = [option('--deps'), process.env.LOCUST_ELECTRON_DEPS, join(DESKTOP, 'node_modules'), join(homedir(), 'work', 'locust', 'apps', 'desktop', 'node_modules')]
const DEPS = depsCandidates.find((dir) => dir !== undefined && existsSync(join(dir, 'electron', 'package.json')))
if (DEPS === undefined) throw new Error(`no node_modules with Electron in: ${depsCandidates.filter(Boolean).join(', ')}`)
const require = createRequire(join(DEPS, '..', 'package.json'))
const esbuild = createRequire(require.resolve('vite/package.json'))('esbuild')
const electron = require('electron')

const OUT = join(NATIVE, 'pictures', 'electron')
const SHEETS = option('--sheets', join(homedir(), 'work', 'scratch', 'evidence', 'electron-refs'))
const RUST_BIN = option('--rust-bin', process.env.LOCUST_NATIVE_BIN ?? join(process.env.CARGO_TARGET_DIR ?? join(homedir(), 'work', 'scratch', 'native-target'), 'release', 'locust-native'))
const WIDTH = 1215
const HEIGHT = 800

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
const TURNS = {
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
  // scenes.rs thread_next_scene (THREAD_NEXT_PROMPT, THREAD_NEXT_REPLY).
  next: {
    prompt: 'Clean up the update images.',
    events: [
      ['run.started', {}],
      reply('reply-next', "Done: the update images are cleaned up after an install.\n\n<locust-next>\nClean the Linux cache too :: Do the same for the AppImage cache, keeping the one waiting to install.\nTell people in What's new :: Add a line to the next changelog saying old updates no longer pile up after an install, which folders were touched, how much space each one gave back, and that the one waiting to install is always kept.\n</locust-next>"),
      ['run.completed', {}]
    ]
  }
}

/*
 * THE SCENES: each Rust scene's name, its theme, and where the Electron window is put. `go` is run in the page once
 * it has drawn, as a person's clicks would be; `note` says how close the two made-up states are.
 */
const SCENES = {
  empty: { theme: 'dark', open: 'codec', go: [] },
  'empty-light': { theme: 'light', open: 'codec', go: [] },
  'thread-rich': { theme: 'dark', open: 'codec', thread: true, go: [] },
  'thread-rich-light': { theme: 'light', open: 'codec', thread: true, go: [] },
  people: { theme: 'dark', open: 'codec', go: ['team'] },
  'people-light': { theme: 'light', open: 'codec', go: ['team'] },
  settings: { theme: 'dark', open: 'codec', go: ['settings-appearance'] },
  'settings-light': { theme: 'light', open: 'codec', go: ['settings-appearance'] },
  'thread-next': { theme: 'dark', turn: 'next', go: ['open-next'] },
  'thread-quiet': { theme: 'dark', turn: 'quiet', go: [] },
  'thread-steps': { theme: 'dark', turn: 'steps', go: ['open-steps'] }
}
const only = option('--only')?.split(',')
const wanted = Object.keys(SCENES).filter((name) => only === undefined || only.includes(name))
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
const HUES = ['lime', 'blue', 'violet', 'clay', 'teal', 'butter', 'rose', 'slate', 'pearl', 'indigo', 'coral']
const hueFor = (id) => { const s = seedAvatar(id + '#hue'); return HUES[(s.headwear * 12 + s.accessory * 4 + s.mouth) % HUES.length] }
const CREATED = '2026-11-01T09:00:00.000Z'
const teammates = TEAM.map((t) => ({ ...t, hue: hueFor(t.teammateId), avatar: seedAvatar(t.teammateId), createdAt: CREATED }))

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
const mission = (missionId, owner, prompt, phase, at, events) => ({
  missionId, runId: 'run_' + missionId, workspaceId: WS, prompt,
  runtime: teammates.find((t) => t.teammateId === owner).route.runtime,
  model: teammates.find((t) => t.teammateId === owner).route.model,
  requestedRouteId: 'made-up', resolvedRouteId: 'made-up', cliVersion: null, createdAt: at, lastUpdatedAt: at, phase,
  events: events.map(([type, payload, minutesAgo], n) => ({ id: missionId + '_' + n, missionId, runId: 'run_' + missionId, sequence: n + 1, occurredAt: minutesAgo === undefined ? at : new Date(Date.now() - minutesAgo * 60000).toISOString(), sourceAdapter: 'made-up', type, payload: { runtimeThreadId: 'thread_' + missionId, evidence: { redacted: true }, ...payload } })),
  eventCount: events.length, eventsTruncated: false, integrityIssueCount: 0, sandbox: 'read-only', mode: 'ask', checkpoints: [], peerMessages: []
})
const PHASE = { completed: 'completed', failed: 'failed', running: 'interrupted' }
const missions = RECENT.map(([id, owner, title, state, at]) => mission(id, owner, title, PHASE[state], at, state === 'running' ? [['run.started', {}]] : []))
const live = ['sample-2']
if (scene.thread) {
  // Stamped as the page loads: the live turn has just started, so no elapsed clock (Rust's scene draws none).
  missions.unshift(mission('synthetic-ledger', 'codec', THREAD_RICH.prompt, 'interrupted', new Date().toISOString(), THREAD_RICH.events))
  live.push('synthetic-ledger')
}
if (scene.turn) {
  // A finished turn, the newest of Codec's conversations: opened by the scene's "open their conversation" click.
  const turn = TURNS[scene.turn]
  const began = turn.events[0][2] === undefined ? new Date() : new Date(Date.now() - turn.events[0][2] * 60000)
  missions.unshift(mission('synthetic-ledger', 'codec', turn.prompt, turn.live ? 'interrupted' : 'completed', began.toISOString(), turn.events))
  if (turn.live) live.push('synthetic-ledger')
}
const owners = Object.fromEntries(missions.map((m) => [m.missionId, RECENT.find((r) => r[0] === m.missionId)?.[1] ?? 'codec']))
const titles = Object.fromEntries(RECENT.map(([id, , title]) => [id, title]))
const SETTINGS = { swarm: false, relay: true, relayHopCap: 2, memoryMode: 'auto', autoMode: false, askConnectors: false, keepATodoList: false, layout: 'auto', tube: 'full', replySize: 'standard' }
const READY = TEAM.map((t) => t.route.runtime)
const RUNTIMES = ['codex', 'claude', 'opencode', 'antigravity', 'cursor', 'copilot']
const ok = (data) => ({ ok: true, data })
Object.assign(window.__refAnswers, {
  'app:info': { name: 'Locust', version: '0.883.0', packaged: true, platform: 'darwin', osRelease: '25.0.0', arch: 'arm64', workspaceName: '', workspacePath: '', workspaceMade: false },
  'teammates:list': ok({ teammates, missionOwners: owners, missionTitles: titles, missionPins: [] }),
  'mission-history:list': ok({ missions, liveMissionIds: live, currentWorkspaceId: WS, issueCount: 0, unreadableCount: 0, limitedRuntimes: {}, usageWindows: {} }),
  'mission-history:read': (id) => { const m = missions.find((one) => one.missionId === id); return m ? ok({ mission: m }) : { ok: false, error: { code: 'MISSION_UNAVAILABLE', message: 'made-up' } } },
  // The three teammates' agents are installed and ready, as Rust draws them (idle, working, "Message Codec…"); with
  // none ready Electron opens its install screen instead. Rust's foot still says "0 agents ready" (a known difference).
  'runtime-discovery:get': ok({ checkedAt: '2026-11-08T21:00:00Z', runtimes: RUNTIMES.map((id) => (READY.includes(id) ? { id, displayName: id, installed: true, version: '1.0.0', auth: 'authenticated', ready: true, status: 'ready' } : { id, displayName: id, installed: false, version: null, auth: 'unknown', ready: false, status: 'not-installed' })), npmPresent: true }),
  'workspace-settings:read': SETTINGS,
  'models:list': ok({ models: [] }),
  'app:changelog': { version: '0.883.0', firstRun: false, entries: [] },
  'groups:list': ok({ groups: [], members: {}, left: {} }),
  'routines:list': ok({ routines: [] }),
  'rooms:list': ok({ rooms: [] }),
  'memory:list': ok({ memories: [], forgotten: [], workspaceId: WS, workspaceName: '' }),
  'runtime:setup': ok({ runtimes: {}, workspaceBrief: null }),
  'worktrees:list': ok({ worktrees: [], reason: undefined }),
  'folder:list': { folders: [], currentId: undefined },
  'remote-mcp:get': { enabled: false, apps: [], asking: [] },
  'usage:read': { ok: false, message: 'made-up' },
  'agent-accounts:call': { ok: true, accounts: [] },
  'runtime:commands': {},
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

const work = await mkdtemp(join(tmpdir(), 'locust-electron-refs-'))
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
    '@teammate/runtime-adapters/provider-error': join(REPO, 'packages', 'runtime-adapters', 'src', 'provider-error.ts'),
    '@teammate/runtime-adapters': join(REPO, 'packages', 'runtime-adapters', 'src', 'index.ts')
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
const sheets = !args.includes('--no-sheets')
if (sheets) {
  if (!existsSync(RUST_BIN)) throw new Error(`no release binary at ${RUST_BIN}: pass --rust-bin or set LOCUST_NATIVE_BIN`)
  await mkdir(RUST_DIR, { recursive: true })
  for (const scene of wanted) {
    const run = spawnSync('python3', [join(NATIVE, 'scripts', 'isolated-test-runner.py'), RUST_BIN, '--scene', scene, '--snap', join(RUST_DIR, scene + '.png'), '--at', '1', '--scale', '1'], { cwd: NATIVE, stdio: ['ignore', 'ignore', 'inherit'] })
    if (run.status !== 0) throw new Error(`rust render of ${scene} failed (${run.status})`)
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
  // A finished turn's sidebar row, by its title (TURNS above).
  'open-next': ['Clean up the update images.'],
  'open-steps': ['What does this project do? Check its tests.']
}
const NAMES = { codec: 'Codec' }

/* Rust | Electron | difference, side by side; the difference is red where a channel differs by more than 8. */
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
    const win = new BrowserWindow({ show: false, width: W, height: H, useContentSize: true, paintWhenInitiallyHidden: true, backgroundColor: scene.theme === 'light' ? '#f3f2ee' : '#090a0c', webPreferences: { backgroundThrottling: false } })
    win.webContents.on('console-message', (e) => { if (e.level === 'error') process.stderr.write('[' + name + '] ' + String(e.message).slice(0, process.env.REF_LONG ? 4000 : 300) + '\\n') })
    await win.loadFile(${JSON.stringify(join(work, 'page', 'index.html'))}, { query: { scene: name } })
    await sleep(2500)
    const steps = []
    if (!scene.thread && scene.open) steps.push(await win.webContents.executeJavaScript(click(NAMES[scene.open] + ' — open their conversation')))
    for (const step of scene.go) for (const label of STEPS[step]) { steps.push(await win.webContents.executeJavaScript(click(label))); await sleep(700) }
    await sleep(1200)
    writeFileSync(join(${JSON.stringify(work)}, name + '.asked.json'), await win.webContents.executeJavaScript('JSON.stringify([...window.__refAsked])'))
    writeFileSync(join(${JSON.stringify(work)}, name + '.txt'), await win.webContents.executeJavaScript('document.body.innerText'))
    if (process.env.REF_DEBUG) process.stdout.write(String(await win.webContents.executeJavaScript(process.env.REF_DEBUG)) + '\\n')
    let picture = await win.webContents.capturePage()
    if (picture.getSize().width !== W) picture = picture.resize({ width: W, height: H, quality: 'best' })
    writeFileSync(join(OUT, name + '.png'), picture.toPNG())
    const share = RUST_DIR ? sheet(name, picture) : undefined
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
  const child = spawn(electron, [mainPath, '--force-device-scale-factor=1'], { stdio: ['ignore', 'inherit', 'inherit'] })
  child.on('close', done)
})
if (!args.includes('--keep')) await rm(work, { recursive: true, force: true })
else console.log(`kept ${work}`)
process.exit(code ?? 1)
