#!/usr/bin/env node
// Run offline with Node 24: node --experimental-transform-types apps/native/scripts/cloud-computer-lines-ref.mjs <Electron checkout>
// > apps/native/core/src/cloud_computer/lines_ref.json
// The checkout must be 3f8b2e0b2. This imports the actual TypeScript and evaluates pure builders
// (the one spawn callback is a fake). No output is executed and no gh or git work occurs.
import { execFileSync } from 'node:child_process'
import { registerHooks } from 'node:module'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

if (process.argv.length !== 3) throw new Error('Give the Electron referee checkout.')
const referee = resolve(process.argv[2])
const head = execFileSync('git', ['-C', referee, 'rev-parse', 'HEAD'], { encoding: 'utf8' }).trim()
if (!head.startsWith('3f8b2e0b2')) throw new Error('Expected the pinned Electron referee (3f8b2e0b2).')
registerHooks({
  resolve(specifier, context, next) {
    try {
      return next(specifier, context)
    } catch (error) {
      if (error.code !== 'ERR_MODULE_NOT_FOUND' || !specifier.startsWith('.') || !specifier.endsWith('.js')) throw error
      return next(specifier.slice(0, -3) + '.ts', context)
    }
  }
})
const source = pathToFileURL(resolve(referee, 'apps/desktop/src/main/cloud-computer.ts')).href
const E = await import(source)
const task = 't_ab12cd34'
const dir = '/workspaces/.locust/' + task
const repo = '/workspaces/hearth'
const base = 'a'.repeat(40)
const greet = 'locust/add-a-greeting'
const png = Buffer.from([137, 80, 78, 71, 13, 10])
const server = ['serve', '--port', '0', '--hostname', '127.0.0.1']
const config = '{"permission":{"edit":"allow"}}'
const bring = E.bringSteps(repo, task, base)
const newPr = E.pullRequestSteps(repo, task, base, { kind: 'new', from: 'main', wanted: greet })
const defaultPr = E.pullRequestSteps(repo, task, base, { kind: 'new', wanted: greet })
const addPr = E.pullRequestSteps(repo, task, base, { kind: 'add', branch: greet })
let forward
E.cloudServeSpawn({
  codespace: 'locust-hearth-abc123xyz',
  dir,
  port: 57033,
  start: args => {
    forward = args
    return { write() {}, kill() {}, onData() {}, onExit() {} }
  }
})('opencode', server, { OPENCODE_SERVER_PASSWORD: 'pw' })
const permission = [
  'HTTP 403: Forbidden',
  'must have the codespace scope',
  'scope needed for codespace',
  'admin:org',
  'it just timed out',
  'codespace\nscope'
]
console.log(JSON.stringify({
  referee: head,
  shellWord: E.shellWord('model or folder'),
  jsonShellWord: E.shellWord('{"mode":"test"}'),
  jsonAgentLine: E.agentLine({
    dir, executable: '~/.locust/npm/bin/opencode', args: ['{"mode":"test"}'], env: {}
  }),
  emptyShellWord: E.shellWord(''),
  envAssignment: E.envAssignment('OPENCODE_CONFIG_CONTENT', config),
  emptyEnvAssignment: E.envAssignment('OPENCODE_CONFIG_CONTENT', ''),
  guard: E.AGENT_GUARD,
  agentLine: E.agentLine({
    dir, executable: '~/.locust/npm/bin/opencode',
    args: ['serve', '--port', '4096', '--hostname', '127.0.0.1'],
    env: { OPENCODE_CONFIG_CONTENT: config }
  }),
  forward,
  bringSteps: bring,
  bringLine: E.ownLine(bring),
  ownLine: E.ownLine(['git fetch -q origin', 'echo done']),
  patchLine: E.changeLine(task, base, 'patch'),
  countsLine: E.changeLine(task, base, 'counts'),
  changeFiles: E.changeFilesOf('12\t4\tsrc/dates.ts\r\n6\t2\ttests/dates.test.ts\n-\t-\tlogo.png\nbad line\n'),
  installLine: E.openCodeInstallLine('1.18.27'),
  carryScript: E.carryScript([
    { path: '.locust/attachments/a shot.png', bytes: png },
    { path: '.locust/attachments/spec/page-1.png', bytes: Buffer.alloc(0) },
    { path: '.locust/attachments/76columns.bin', bytes: Buffer.alloc(100, 255) }
  ]),
  carryQuoted: E.carryScript([{ path: ".locust/attachments/Colin's photo.png", bytes: png }]),
  newPr,
  newPrLine: E.ownLine(newPr),
  defaultPr,
  defaultPrLine: E.ownLine(defaultPr),
  addPr,
  addPrLine: E.ownLine(addPr),
  permission: Object.fromEntries(permission.map(words => [words, E.needsCodespacePermission(words)]))
}, null, 2))
