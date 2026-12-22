#!/usr/bin/env node
// Offline: node --experimental-transform-types apps/native/scripts/cloud-computer-sign-in-ref.mjs <Electron checkout>
// GitHub transports, processes and the browser-open callback are all fakes. URLs are synthetic.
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
const draft = 'locust-hearth-x7q9'
const pages = {
  claude: 'https://claude.com/cai/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A42233%2Fcallback',
  codex: 'https://auth.openai.com/oauth/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback'
}
const commands = {}
for (const agent of ['claude','codex']) {
  const processes = []
  const opened = []
  let ready
  const sawWaiting = new Promise((resolve) => { ready = resolve })
  const computers = E.createCloudComputers({
    gh: async () => { throw new Error('the fixture must not run gh') },
    git: async () => { throw new Error('the fixture must not run git') },
    start: (args) => {
      const callbacks = []
      const p = { args, say: (line) => { for (const f of callbacks) f(line) } }
      processes.push(p)
      return { onData: (f) => callbacks.push(f), onExit: () => {}, write: () => {}, kill: () => {} }
    },
    portFree: async () => true,
    reaches: async () => true
  })
  const done = computers.signIn(draft, agent, {
    open: (url) => { opened.push(url) },
    waiting: () => ready()
  })
  processes[0].say('LOCUST_OPEN ' + pages[agent] + '\n')
  await sawWaiting
  processes[0].say('LOCUST_DONE 0\n')
  await done
  if (opened.length !== 1 || opened[0] !== pages[agent]) throw new Error('unexpected fake open sequence')
  commands[agent] = {
    script: E.signInScript(agent),
    relay: processes[0].args,
    forward: processes[1].args
  }
}
console.log(JSON.stringify({ source: '3f8b2e0b2', machine: draft, scriptLine: E.scriptLine('printf fixed'), pages, commands }, null, 2))
