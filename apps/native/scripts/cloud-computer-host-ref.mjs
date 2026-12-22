#!/usr/bin/env node
// Offline: node --experimental-transform-types apps/native/scripts/cloud-computer-host-ref.mjs <Electron checkout>
// The checkout must be 3f8b2e0b2. All gh, git, process-start and wait ports are supplied by the fixture.
// Shell text is captured as data and never executed.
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
const { createCloudComputers, cloudDisplayName } = E

const repo = 'acme/hearth'
const name = 'locust-hearth-abc'
const task = 't_ab12cd34'
const base = 'a'.repeat(40)
const calls = {}
let kind = null
const say = (stdout) => ({ code: 0, stdout, stderr: '' })
const computers = createCloudComputers({
  gh: async (args, options) => {
    if (!kind) throw new Error('an unexpected transport call')
    ;(calls[kind] ??= []).push({
      args,
      ...(options?.input === undefined ? {} : { input: String(options.input) }),
      timeoutMs: options?.timeoutMs
    })
    const line = args.at(-1) ?? ''
    switch (kind) {
      case 'find':
      case 'list': return say(JSON.stringify([{ name, repository: repo, displayName: cloudDisplayName(repo), state: 'Available' }]))
      case 'make': return say(name + '\n')
      case 'when_ready': return say('Finished configuring codespace\n')
      case 'ensure_opencode': return say('1.18.27\n')
      case 'ensure_claude': return say('2.1.296 (Claude Code)\nLOCUST_HOME=/home/fixture\n')
      case 'ensure_codex': return say('codex-cli 0.162.1\nLOCUST_HOME=/home/fixture\n')
      case 'claude_status': return say('{"loggedIn":true}\nLOCUST_STATUS=0\n')
      case 'codex_status': return say('Logged in using ChatGPT\nLOCUST_STATUS=0\n')
      case 'count':
      case 'diff': return say(line.includes('--numstat') ? '1\t0\tgreeting.txt\n' : 'diff --git a/greeting.txt b/greeting.txt\n')
      case 'settle_here':
      case 'settle_pr': return say(base + '\n')
      case 'carry': return say('LOCUST_CARRIED\n')
      case 'push_new':
      case 'push_add': return say('LOCUST_BRANCH=locust/greeting\nLOCUST_INTO=main\n')
      case 'open_pr': return say('https://github.com/acme/hearth/pull/12\n')
      case 'pr_open': return say('{"state":"OPEN"}\n')
      case 'bring':
      case 'discard':
      case 'drop_branch':
      case 'stop':
      case 'remove': return say('')
      default: throw new Error('unhandled replay case')
    }
  },
  git: async (args) => {
    const value = args[0] === 'write-tree' ? 'b'.repeat(40) : args.includes('commit-tree') ? base : args[0] === 'bundle' ? 'fixture-bundle' : ''
    return { ...say(''), stdout: Buffer.from(value) }
  },
  start: () => { throw new Error('no process is permitted') },
  sleep: async () => { throw new Error('the fixture must settle at the first check') }
})
const take = async (label, run) => {
  kind = label
  try { await run() } finally { kind = null }
}
await take('find', () => computers.find(repo))
await take('list', () => computers.list())
await take('make', () => computers.make(repo, 'main'))
await take('when_ready', () => computers.whenReady(name))
await take('ensure_opencode', () => computers.ensureOpenCode(name, '1.18.27'))
await take('ensure_claude', () => computers.ensureAgent(name, 'claude', '2.1.296'))
await take('ensure_codex', () => computers.ensureAgent(name, 'codex', '0.162.1'))
await take('claude_status', () => computers.agentSignedIn(name, 'claude'))
await take('codex_status', () => computers.agentSignedIn(name, 'codex'))
await take('bring', () => computers.bring(name, repo, '/fixture/hearth', task))
await take('count', () => computers.counts(name, task, base))
await take('diff', () => computers.change(name, task, base))
await take('settle_here', () => computers.settle(name, task, 'here'))
await take('settle_pr', () => computers.settle(name, task, 'pull-request'))
await take('discard', () => computers.discard(name, task, base))
await take('carry', () => computers.carry(name, task, [{ path: '.locust/attachments/shot.png', bytes: Buffer.from('png') }]))
await take('push_new', () => computers.pushChange(name, repo, task, base, { kind: 'new', from: 'main', wanted: 'locust/greeting' }, 'Add a greeting'))
await take('push_add', () => computers.pushChange(name, repo, task, base, { kind: 'add', branch: 'locust/greeting' }, 'Add a greeting'))
await take('open_pr', () => computers.openPullRequest(repo, { head: 'locust/greeting', base: 'main', title: '--draft', body: 'A fixture' }))
await take('pr_open', () => computers.pullRequestOpen(repo, 12))
await take('drop_branch', () => computers.dropBranch(repo, 'locust/greeting'))
await take('stop', () => computers.stop(name))
await take('remove', () => computers.remove(name))
console.log(JSON.stringify({ source: '3f8b2e0b2', calls }, null, 2))
