import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'

import { createCloudTaskService, launchRunner } from './cloud-task-service.js'
import type { Ran, Runner } from './cloud-tasks.js'

/**
 * CLOUD TASKS, END TO END ON STAND-INS (0.503): what Locust sends `codex cloud`
 * and git, and what it keeps. The answers are the ones Codex CLI 0.159 gave
 * for the first real task on 2026-09-30.
 */
const ran = (stdout: string, code = 0, stderr = ''): Ran => ({ code, stdout, stderr })
const dirs: string[] = []
afterEach(async () => {
  for (const dir of dirs.splice(0)) await rm(dir, { recursive: true, force: true })
})
const setup = async (git: Partial<Record<string, Ran>> = {}) => {
  const dir = await mkdtemp(join(tmpdir(), 'locust-cloud-'))
  dirs.push(dir)
  const calls: string[][] = []
  const codex: Runner = async (args) => {
    calls.push([...args])
    if (args[0] === '--version') return ran('codex-cli 0.174.0\n')
    if (args[1] === 'exec') return ran('https://chatgpt.com/codex/tasks/task_e_abc123\n')
    if (args[1] === 'status') return ran('[READY] Update greeting in greet.js acme/widgets  •  1m ago +2/-2 • 2 files\n')
    if (args[1] === 'diff') return ran('diff --git a/greet.js b/greet.js\n--- a/greet.js\n+++ b/greet.js\n@@ -1 +1 @@\n-a\n+b\n')
    return ran('Applied.\n')
  }
  const gitRunner: Runner = async (args) =>
    git[args[0]!] ?? (args[0] === 'remote' ? ran('https://github.com/acme/widgets.git\n') : args[0] === 'rev-parse' ? ran('main\n') : args[0] === 'rev-list' ? ran('0\n') : ran(''))
  const service = createCloudTaskService({ file: join(dir, 'cloud-tasks.json'), codex, git: gitRunner, now: () => new Date('2026-09-30T12:00:00Z') })
  return { service, calls }
}

describe('a cloud task', () => {
  it('starts on the folder\'s own repository and branch, and is kept', async () => {
    const { service, calls } = await setup()
    const started = await service.start({ folder: '/w', prompt: 'Make the greeting louder.' })
    expect(started).toMatchObject({ ok: true, task: { taskId: 'task_e_abc123', repo: 'acme/widgets', branch: 'main' }, notes: [] })
    expect(calls[0]).toEqual(['--version'])
    expect(calls[1]).toEqual(['cloud', 'exec', '--env', 'acme/widgets', '--branch', 'main', 'Make the greeting louder.'])
    expect((await service.list('/w')).map((task) => task.taskId)).toEqual(['task_e_abc123'])
  })

  it('says, before it runs, what the cloud will not see', async () => {
    const { service } = await setup({ 'rev-list': ran('2\n'), status: ran(' M greet.js\n') })
    const started = await service.start({ folder: '/w', prompt: 'x' })
    expect(started.ok && started.notes).toEqual([
      '2 commits on main are not on GitHub, so the cloud works without them.',
      'Uncommitted changes in this folder stay here: the cloud works from what GitHub has.'
    ])
  })

  it('refuses a folder with no GitHub repository, and starts nothing', async () => {
    const { service, calls } = await setup({ remote: ran('', 2, 'fatal: No such remote') })
    expect(await service.start({ folder: '/w', prompt: 'x' })).toMatchObject({ ok: false, message: expect.stringMatching(/GitHub repository, and this folder has none/) as unknown })
    expect(calls).toEqual([])
  })

  it('is followed to READY, its change fetched, and applied only when asked', async () => {
    const { service, calls } = await setup()
    await service.start({ folder: '/w', prompt: 'x' })
    expect((await service.refresh('task_e_abc123'))?.status).toMatchObject({ state: 'ready', added: 2, removed: 2, files: 2 })
    expect(await service.diff('task_e_abc123')).toMatch(/^diff --git a\/greet.js/)
    expect(calls.some((call) => call[1] === 'apply')).toBe(false)
    const applied = await service.apply('task_e_abc123')
    expect(applied).toMatchObject({ ok: true, task: { appliedAt: '2026-09-30T12:00:00.000Z', status: { state: 'applied' } } })
    expect(await service.apply('task_e_abc123')).toMatchObject({ ok: false, message: 'Its change is already in this folder.' })
  })

  it('never applies a task it did not start', async () => {
    const { service, calls } = await setup()
    expect(await service.apply('task_e_someone_elses')).toMatchObject({ ok: false })
    expect(calls).toEqual([])
  })
})

const threadId = '12345678-1234-4321-8123-123456789abc'
const modern = async (mode: 'wait' | 'die' | 'invalid' | 'failed') => {
  const dir = await mkdtemp(join(tmpdir(), 'locust-cloud-exec-'))
  dirs.push(dir)
  const script = join(dir, 'codex.cjs')
  await writeFile(script, `
const fs = require('node:fs')
const args = process.argv.slice(2)
fs.appendFileSync('calls', JSON.stringify(args) + '\\n')
if (args[0] === '--version') {
  console.log('codex-cli 0.175.0')
} else if (args[0] === 'exec') {
  const mode = ${JSON.stringify(mode)}
  process.stderr.write('x'.repeat(205000) + '\\n', () => {
    const id = ${JSON.stringify(threadId)} + (mode === 'invalid' ? '/other' : '')
    process.stdout.write(JSON.stringify({type: 'thread.started', thread_id: id}) + '\\n')
    if (mode === 'invalid' || mode === 'die') {
      process.stderr.write('Error: app-server stream disconnected: Cloud stream ended. Reopen the conversation to reconnect.\\n')
      process.exitCode = 1
    } else if (mode === 'failed') {
      console.log(JSON.stringify({type: 'turn.failed', error: {message: 'turn failed'}}))
      process.exitCode = 1
    } else {
      const until = Date.now() + 3000
      const timer = setInterval(() => {
        if (fs.existsSync('release')) {
          clearInterval(timer)
          console.log(JSON.stringify({type: 'turn.completed', usage: {}}))
        } else if (Date.now() > until) {
          clearInterval(timer)
          fs.writeFileSync('timed-out', '')
          process.exitCode = 1
        }
      }, 10)
    }
  })
}
`)
  const codex = launchRunner(async () => ({
    commandName: 'codex', discoveredPath: script, executablePath: process.execPath, prefixArgs: [script], kind: 'native'
  }), 4000)
  const git: Runner = async (args) => args[0] === 'remote' ? ran('https://github.com/acme/widgets.git') : ran('topic')
  const options = { codex, git, file: join(dir, 'cloud-tasks.json') }
  const service = createCloudTaskService(options)
  const input = { folder: dir, prompt: '--help; keep this one argument' }
  const calls = async (): Promise<unknown[]> => (await readFile(join(dir, 'calls'), 'utf8')).trim().split('\n').map((line) => JSON.parse(line) as unknown)
  return { service, options, input, calls, dir }
}

describe('Codex exec Cloud', () => {
  it('persists and returns the receipt before completion, with stderr already drained', async () => {
    const { service, options, input, calls, dir } = await modern('wait')
    const result = await service.start(input)
    try {
      expect(result).toMatchObject({
        ok: true, task: { taskId: threadId, url: `https://chatgpt.com/local/${threadId}`, branch: undefined, following: true, status: { state: 'pending' } }
      })
      expect(JSON.parse(await readFile(options.file, 'utf8'))).toMatchObject([{ taskId: threadId, status: { state: 'pending' } }])
      expect(await createCloudTaskService(options).list()).toMatchObject([{ following: false, status: { state: 'pending' } }])
    } finally {
      await writeFile(join(dir, 'release'), '')
    }
    await expect.poll(async () => (await service.refresh(threadId))?.status.state).toBe('ready')
    expect(await service.list()).toHaveLength(1)
    expect(await service.environment('acme/widgets', dir)).toBe('unknown')
    expect(await service.diff(threadId)).toBeUndefined()
    expect(await service.apply(threadId)).toMatchObject({ ok: false, message: expect.stringMatching(/Open the Cloud thread in Codex/) as unknown })
    expect(await calls()).toEqual([['--version'], ['exec', '--cloud', '--json', '--', input.prompt]])
  })

  it('keeps a thread with an uncertain outcome after the stream disconnects', async () => {
    const { service, input, calls } = await modern('die')
    expect(await service.start(input)).toMatchObject({ ok: true, task: { taskId: threadId } })
    await expect.poll(async () => (await service.refresh(threadId))?.status.state).toBe('unknown')
    expect(await service.list()).toMatchObject([{ taskId: threadId, message: expect.stringMatching(/may still be running/) as unknown }])
    expect(await calls()).toHaveLength(2)
  })

  it('records a terminal failure only when Codex reports turn.failed', async () => {
    const { service, input, calls } = await modern('failed')
    expect(await service.start(input)).toMatchObject({ ok: true, task: { taskId: threadId } })
    await expect.poll(async () => (await service.refresh(threadId))?.status.state).toBe('failed')
    expect(await calls()).toHaveLength(2)
  })

  it('keeps no invalid thread ID and reports the uncertain start without relaunching', async () => {
    const { service, input, calls } = await modern('invalid')
    expect(await service.start(input)).toMatchObject({ ok: false, message: expect.stringMatching(/may have started.*may still be running/) as unknown })
    expect(await service.list()).toEqual([])
    expect(await calls()).toHaveLength(2)
  })
})
