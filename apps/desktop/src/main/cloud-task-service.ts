import { spawn } from 'node:child_process'
import { readFile, rename, writeFile } from 'node:fs/promises'
import { createInterface } from 'node:readline'

import { releaseProcessTree } from '@teammate/runtime-adapters'
import type { ExecutableLaunch } from '@teammate/runtime-adapters'

import { CLOUD_MAY_BE_RUNNING, CLOUD_START_UNCERTAIN, OPEN_CLOUD_CHANGES, cloudCliVersion, cloudThreadUrl, environmentOf, folderOnGitHub, isCloudThread, refusalFor, startAnswer, statusAnswer } from './cloud-tasks.js'
import type { CloudEnvironment, CloudState, CloudTask, FolderOnGitHub, Ran, Runner } from './cloud-tasks.js'

/**
 * The cloud tasks a person started from Locust, kept on disk so a restart
 * still knows them, and the four things Locust does with one: start it,
 * look at it, show its change, bring the change home (cloud-tasks.ts has the
 * why). Every `codex cloud` call goes through `codex`, every git call through
 * `git`: both no-shell, and both stand-ins in the tests.
 */
export interface CloudTaskServiceOptions {
  readonly file: string
  readonly codex: Runner
  readonly cloudExec?: Runner
  readonly versionKey?: () => Promise<string | undefined>
  readonly git: Runner
  readonly now?: () => Date
}

export type CloudStartResult =
  | { readonly ok: true; readonly task: CloudTask; readonly notes: readonly string[] }
  | { readonly ok: false; readonly message: string }

export interface CloudTaskService {
  list(folder?: string): Promise<readonly CloudTask[]>
  where(folder: string): Promise<FolderOnGitHub>
  legacyCloud(folder: string): Promise<boolean>
  environment(repo: string, folder: string): Promise<CloudEnvironment>
  start(input: { readonly folder: string; readonly prompt: string; readonly teammateId?: string }): Promise<CloudStartResult>
  refresh(taskId: string): Promise<CloudTask | undefined>
  diff(taskId: string): Promise<string | undefined>
  apply(taskId: string): Promise<{ readonly ok: true; readonly task: CloudTask } | { readonly ok: false; readonly message: string }>
}

const KEEP = 200
const DISCONNECT = 'app-server stream disconnected: Cloud stream ended. Reopen the conversation to reconnect.'
const SIGN_IN = 'Sign in with ChatGPT and reopen Codex to use Cloud.'
const LEGACY_CHANGES = 'Open the task in Codex to review its changes and bring them into your folder.'

export function createCloudTaskService(options: CloudTaskServiceOptions): CloudTaskService {
  const now = options.now ?? (() => new Date())
  const following = new Set<string>()
  let checked: { key: string; version: Promise<ReturnType<typeof cloudCliVersion>> } | undefined
  const mode = async (folder: string) => {
    const key = options.versionKey === undefined ? 'runner' : await options.versionKey()
    if (key === undefined) return undefined
    if (checked?.key === key) return checked.version
    const check = {
      key,
      version: options.codex(['--version'], folder).then(cloudCliVersion).catch(() => undefined)
    }
    checked = check
    const result = await check.version
    if (result === undefined && checked === check) checked = undefined
    return result
  }
  const legacyCloud = async (folder: string) => await mode(folder) === 'legacy'

  const read = async (): Promise<CloudTask[]> => {
    try {
      const value: unknown = JSON.parse(await readFile(options.file, 'utf8'))
      return Array.isArray(value) ? (value as CloudTask[]).filter((task) =>
        typeof task?.taskId === 'string' && (/^task_[A-Za-z0-9_]+$/.test(task.taskId) || isCloudThread(task.taskId))) : []
    } catch {
      return []
    }
  }
  const present = (task: CloudTask, active: ReadonlySet<string> = following): CloudTask => {
    const url = cloudThreadUrl(task.taskId)
    return url === undefined ? task : { ...task, url, following: task.status.state === 'pending' && (active.has(task.taskId) || following.has(task.taskId)) }
  }
  let writes = Promise.resolve()
  const save = (task: CloudTask): Promise<void> => {
    const write = writes.then(async () => {
      const tasks = await read()
      const index = tasks.findIndex((entry) => entry.taskId === task.taskId)
      if (index < 0) tasks.push(task)
      else tasks[index] = task
      const staged = `${options.file}.tmp`
      await writeFile(staged, JSON.stringify(tasks.slice(-KEEP)), 'utf8')
      await rename(staged, options.file)
    })
    writes = write.catch(() => undefined)
    return write
  }
  const find = async (taskId: string): Promise<CloudTask | undefined> => (await read()).find((task) => task.taskId === taskId)

  const startExec = (base: Omit<CloudTask, 'taskId' | 'url'>, notes: readonly string[]): Promise<CloudStartResult> =>
    new Promise((resolve) => {
      let task: CloudTask | undefined
      let saved: Promise<void> | undefined
      let state: CloudState = 'unknown'
      const line = (text: string) => {
        let event: { type?: unknown; thread_id?: unknown } | null
        try { event = JSON.parse(text) as typeof event } catch { return }
        if (event?.type === 'thread.started' && task === undefined && typeof event.thread_id === 'string') {
          const id = event.thread_id
          const url = cloudThreadUrl(id)
          if (url === undefined) return
          const receipt = { ...base, taskId: id, url, branch: undefined }
          task = receipt
          following.add(id)
          saved = save(receipt).then(
            () => resolve({ ok: true, task: present(receipt), notes }),
            () => resolve({ ok: false, message: `Locust could not save Cloud thread ${id}. It may still be running. Check Codex before sending again.` })
          )
        } else if (task !== undefined && (event?.type === 'turn.completed' || event?.type === 'turn.failed')) {
          state = event.type === 'turn.completed' ? 'ready' : 'failed'
        }
      }
      const follow = async () => {
        const run = options.cloudExec ?? options.codex
        const ran = await run(['exec', '--cloud', '--json', '--', base.prompt === '-' ? '-\n' : base.prompt], base.folder, line)
          .catch((): Ran => ({ code: -1, stdout: '', stderr: '' }))
        const diagnostics = ran.stderr.split(/\r?\n/).map((text) => text.trim().replace(/^Error: /, ''))
        if (task === undefined) {
          resolve({ ok: false, message: diagnostics.includes(SIGN_IN) ? SIGN_IN
            : diagnostics.includes(DISCONNECT) ? 'The Cloud task may have started and may still be running. Check your Cloud threads in Codex before sending again.'
              : CLOUD_START_UNCERTAIN })
          return
        }
        const id = task.taskId
        const approval = `Cloud thread ${id} is waiting for approval or user input. Open it in an interactive client to continue.`
        const message = state === 'unknown' ? (diagnostics.includes(approval) ? approval : CLOUD_MAY_BE_RUNNING) : undefined
        try {
          await saved
          await save({ ...task, status: { ...task.status, state }, ...(message === undefined ? {} : { message }) })
        } finally {
          following.delete(id)
        }
      }
      void follow().catch(() => resolve({ ok: false, message: CLOUD_START_UNCERTAIN }))
    })

  return {
    async list(folder) {
      const active = new Set(following)
      const tasks = await read()
      return (folder === undefined ? tasks : tasks.filter((task) => task.folder.toLowerCase() === folder.toLowerCase())).map((task) => present(task, active))
    },
    where: (folder) => folderOnGitHub(folder, options.git),
    legacyCloud,
    environment: async (repo, folder) => await legacyCloud(folder) ? environmentOf(options.codex, repo, folder) : 'unknown',

    async start(input) {
      const prompt = input.prompt.trim()
      if (prompt.length === 0) return { ok: false, message: 'Say what the cloud task should do.' }
      const where = await folderOnGitHub(input.folder, options.git)
      if (where.repo === undefined) {
        return { ok: false, message: 'A cloud task works on a GitHub repository, and this folder has none. Push it to GitHub first, or send it here instead.' }
      }
      // What the cloud cannot see, said before it runs rather than after.
      const notes = [
        ...(where.unpushed !== undefined && where.unpushed > 0 ? [`${String(where.unpushed)} ${where.unpushed === 1 ? 'commit' : 'commits'} on ${where.branch ?? 'this branch'} ${where.unpushed === 1 ? 'is' : 'are'} not on GitHub, so the cloud works without ${where.unpushed === 1 ? 'it' : 'them'}.`] : []),
        ...(where.dirty ? ['Uncommitted changes in this folder stay here: the cloud works from what GitHub has.'] : [])
      ]
      const cli = await mode(input.folder)
      if (cli === undefined) return { ok: false, message: 'Locust could not check the installed Codex CLI version.' }
      const base: Omit<CloudTask, 'taskId' | 'url'> = {
        runtime: 'codex',
        repo: where.repo,
        branch: where.branch,
        prompt,
        folder: input.folder,
        createdAt: now().toISOString(),
        ...(input.teammateId === undefined ? {} : { teammateId: input.teammateId }),
        status: { state: 'pending', title: undefined, added: undefined, removed: undefined, files: undefined }
      }
      if (cli === 'exec') return startExec(base, [...notes, 'Codex Cloud chooses the starting branch.'])
      const ran = await options.codex(['cloud', 'exec', '--env', where.repo, ...(where.branch === undefined ? [] : ['--branch', where.branch]), ...(prompt.startsWith('-') ? ['--'] : []), prompt], input.folder)
        .catch(() => undefined)
      if (ran === undefined) return { ok: false, message: CLOUD_START_UNCERTAIN }
      const answer = startAnswer(ran, where.repo)
      if (!answer.ok) {
        if (answer.problem.kind === 'other' && (ran.code <= 0 || ran.code >= 124 || (ran.stdout + ran.stderr).trim() === '')) {
          return { ok: false, message: CLOUD_START_UNCERTAIN }
        }
        return { ok: false, message: refusalFor(answer.problem) }
      }
      const task: CloudTask = { ...base, taskId: answer.taskId, url: answer.url }
      await save(task)
      return { ok: true, task, notes }
    },

    async refresh(taskId) {
      const active = new Set(following)
      const task = await find(taskId)
      if (task === undefined) return undefined
      if (isCloudThread(taskId) || task.appliedAt !== undefined || !await legacyCloud(task.folder)) return present(task, active)
      const ran = await options.codex(['cloud', 'status', taskId], task.folder).catch(() => undefined)
      if (ran === undefined) return task
      const status = statusAnswer(`${ran.stdout}\n${ran.stderr}`)
      if (status.state === 'unknown') return task
      const next = { ...task, status }
      await save(next)
      return next
    },

    async diff(taskId) {
      const task = await find(taskId)
      if (task === undefined || isCloudThread(taskId) || !await legacyCloud(task.folder)) return undefined
      const ran = await options.codex(['cloud', 'diff', taskId], task.folder).catch(() => undefined)
      return ran?.code === 0 && /^diff --git /m.test(ran.stdout) ? ran.stdout : undefined
    },

    async apply(taskId) {
      const task = await find(taskId)
      if (task === undefined) return { ok: false, message: 'That cloud task is not one Locust started.' }
      if (task.appliedAt !== undefined) return { ok: false, message: 'Its change is already in this folder.' }
      if (isCloudThread(taskId)) return { ok: false, message: OPEN_CLOUD_CHANGES }
      if (!await legacyCloud(task.folder)) return { ok: false, message: LEGACY_CHANGES }
      const ran = await options.codex(['cloud', 'apply', taskId], task.folder).catch((error: unknown) => ({ code: 1, stdout: '', stderr: error instanceof Error ? error.message : String(error) }))
      if (ran.code !== 0) {
        const said = `${ran.stderr}\n${ran.stdout}`.split(/\r?\n/).map((line) => line.trim()).filter((line) => line.length > 0 && !/is ignored|unrecognized configuration/i.test(line)).pop()
        return { ok: false, message: `The change could not be applied here: ${said ?? 'Codex did not say why'}. Nothing in the folder was changed by Locust.` }
      }
      const next = { ...task, appliedAt: now().toISOString(), status: { ...task.status, state: 'applied' as const } }
      await save(next)
      return { ok: true, task: next }
    }
  }
}

/**
 * Run arguments directly. Legacy calls have a deadline and end the process tree
 * on timeout. A streamed Cloud turn stays attached until the process closes.
 */
export function launchRunner(launch: () => Promise<ExecutableLaunch | undefined>, timeoutMs: number): Runner {
  return async (args, cwd, onLine) => {
    const executable = await launch()
    if (executable === undefined) return { code: 127, stdout: '', stderr: 'Codex CLI is not installed or not signed in.' }
    return new Promise((resolve) => {
      const child = spawn(executable.executablePath, [...executable.prefixArgs, ...args], {
        cwd,
        windowsHide: true,
        shell: false,
        stdio: ['ignore', 'pipe', 'pipe'],
        env: { ...process.env, ...(executable.env ?? {}) }
      })
      let stdout = ''
      let stderr = ''
      const timer = onLine === undefined ? setTimeout(() => {
        if (process.platform === 'win32' && child.pid !== undefined) void releaseProcessTree(child.pid).catch(() => false).finally(() => child.kill())
        else child.kill()
        resolve({ code: 124, stdout, stderr: `${stderr}\nTook longer than ${String(Math.round(timeoutMs / 1000))} s.` })
      }, timeoutMs) : undefined
      if (onLine !== undefined) createInterface({ input: child.stdout, crlfDelay: Infinity }).on('line', onLine)
      else child.stdout.setEncoding('utf8').on('data', (chunk: string) => { if (stdout.length < 8_000_000) stdout += chunk })
      child.stderr.setEncoding('utf8').on('data', (chunk: string) => { stderr = (stderr + chunk).slice(-200_000) })
      child.on('error', (error) => {
        clearTimeout(timer)
        resolve({ code: 127, stdout, stderr: error.message })
      })
      child.on('close', (code) => {
        clearTimeout(timer)
        resolve({ code: code ?? 1, stdout, stderr })
      })
    })
  }
}
