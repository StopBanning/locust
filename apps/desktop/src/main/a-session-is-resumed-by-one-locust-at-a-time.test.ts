import { mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { MissionLedger, Workroom } from '@teammate/mission-store'
import type { RuntimeDiscovery, RuntimeProcessCompletion, RuntimeProcessRecordStream, RuntimeProcessRun } from '@teammate/runtime-adapters'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { createCodexMissionService } from './codex-mission.js'
import { lockName, type SessionLockSeams } from './session-lock.js'

/**
 * 2 Dec 2026: the Rust app and this one each answered the same decision on one conversation, two minutes apart, and
 * both resumed one Claude Code session at once. A follow-up resumes a runtime session only once it holds that
 * session's lock (session-lock.ts); held by the other app, the send is refused, nothing is recorded or spawned, and
 * nothing waits to go later.
 */
const NOW = '2026-12-02T06:40:09.000Z'
const roots: string[] = []
afterEach(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true })
})

describe('a follow-up resumes its runtime session only when no other Locust is running it', () => {
  const runtime: RuntimeDiscovery = {
    id: 'codex',
    kind: 'agent-runtime',
    displayName: 'Codex CLI',
    optional: false,
    availability: 'available',
    readiness: 'ready',
    executable: {
      commandName: 'codex',
      discoveredPath: process.platform === 'win32' ? 'C:\\tools\\codex.exe' : '/tools/codex',
      executablePath: process.platform === 'win32' ? 'C:\\tools\\codex.exe' : '/tools/codex',
      prefixArgs: [],
      kind: 'native'
    },
    version: { raw: 'codex-cli 0.151.0', version: '0.151.0', major: 0, minor: 151, patch: 0 },
    supportedFeatures: ['non-interactive', 'jsonl-events', 'stdin-prompt', 'workspace-selection', 'read-only-sandbox'],
    requiredFeatures: ['non-interactive', 'jsonl-events', 'stdin-prompt', 'workspace-selection', 'read-only-sandbox'],
    diagnostics: []
  }
  const completion = (): RuntimeProcessCompletion => ({
    exitCode: 0,
    signal: null,
    stderr: '',
    stderrTruncated: false,
    recordCount: 2,
    cancelled: false,
    forcedTerminationAttempted: false,
    terminationUnconfirmed: false,
    inputDeliveryFailed: false,
    outputLimitExceeded: false,
    oversizedRecordsDropped: 0,
    startedAt: NOW,
    finishedAt: NOW
  })
  const stream = (values: readonly Record<string, unknown>[]): RuntimeProcessRecordStream => ({
    async *[Symbol.asyncIterator]() {
      for (const [index, value] of values.entries()) yield { sequence: index + 1, raw: JSON.stringify(value) }
    },
    drainAvailable: () => []
  })
  const workroom: Workroom = {
    post: async () => {
      throw new Error('not used')
    },
    unread: async () => ({ messages: [], remaining: 0 }),
    markDelivered: async () => undefined,
    read: async () => ({ messages: [], deliveries: [], issues: [] }),
    flush: async () => undefined
  }
  /** The turn a follow-up continues, as the ledger gives it back. */
  const prior = (missionId: string, compacted: boolean) => ({
    metadata: {
      missionId,
      runId: 'run_prior',
      prompt: 'earlier',
      runtime: 'codex',
      model: 'account-default',
      requestedRouteId: 'codex',
      resolvedRouteId: 'codex-account:default',
      cliVersion: null,
      workspaceId: 'ws_test',
      sandbox: 'read-only',
      mode: 'ask',
      executionPolicyVersion: 1,
      createdAt: NOW
    },
    events: [
      { id: 'e1', runId: 'run_prior', missionId, sequence: 1, type: 'run.started', occurredAt: NOW, sourceAdapter: 'codex', payload: { runtimeThreadId: 'thread-1', evidence: { redacted: true } } },
      ...(compacted
        ? [{ id: 'e2', runId: 'run_prior', missionId, sequence: 2, type: 'adapter.diagnostic', occurredAt: NOW, sourceAdapter: 'codex', payload: { code: 'codex.context_compacted', level: 'info', message: 'x', terminal: false, evidence: { redacted: true } } }]
        : [])
    ],
    hostFailures: [],
    checkpoints: [],
    peerLinks: [],
    editChecks: [], approvals: [],
    phase: 'completed',
    lastUpdatedAt: NOW,
    ledgerSequence: 2,
    issues: []
  })


  const service = (locks: SessionLockSeams, refuseRecord = false) => {
    const created: string[] = []
    const notes: string[] = []
    const ledger = {
      createMission: async (metadata: { missionId: string }) => {
        if (refuseRecord) throw new Error('disk full')
        created.push(metadata.missionId)
      },
      appendEvents: async (_missionId: string, events: readonly { type: string; payload: { code?: string } }[]) => {
        for (const event of events) if (event.type === 'adapter.diagnostic' && event.payload.code?.startsWith('host.session_lock')) notes.push(event.payload.code)
      },
      appendHostFailure: async () => undefined,
      createCheckpoint: async () => {
        throw new Error('not used')
      },
      appendPeerLinks: async () => undefined, appendEditCheck: async () => undefined, appendApproval: async () => undefined,
      getMission: async (missionId: string) => prior(missionId, false),
      listMissions: async () => ({ missions: [], issues: [], unreadableCount: 0 }),
      flush: async () => undefined
    } as unknown as MissionLedger
    let release: (() => void) | undefined
    const start = vi.fn((): RuntimeProcessRun => ({
      records: stream([{ type: 'thread.started', thread_id: 'thread-1' }, { type: 'turn.completed' }]),
      completion: new Promise<RuntimeProcessCompletion>((resolve) => {
        release = () => resolve(completion())
      })
    }))
    const scheduled: Array<() => void> = []
    let nextId = 0
    const missions = createCodexMissionService({
      workspacePath: process.platform === 'win32' ? 'C:\\safe-workspace' : '/safe-workspace',
      discover: async () => [runtime],
      runner: { start },
      ledger,
      workroom,
      sessionLocks: locks,
      createId: () => String(++nextId),
      now: () => new Date(NOW),
      schedule: (task) => scheduled.push(task)
    })
    const drain = async (): Promise<void> => {
      while (scheduled.length > 0) scheduled.shift()!()
      for (let i = 0; i < 20; i += 1) await new Promise((resolve) => setImmediate(resolve))
    }
    return { missions, start, created, notes, drain, finish: () => release?.() }
  }
  const locks = (over: Partial<SessionLockSeams> = {}): SessionLockSeams => {
    const root = mkdtempSync(join(tmpdir(), 'locust-lock-service-'))
    roots.push(root)
    return { root, pid: 100, app: 'electron', now: () => Date.parse(NOW), alive: () => true, isLocust: () => true, ...over }
  }
  const lockFile = (root: string): string => join(root, lockName('codex', 'thread-1'))
  const heldByRust = (root: string): void =>
    writeFileSync(lockFile(root), JSON.stringify({ runtime: 'codex', sessionId: 'thread-1', pid: 60050, app: 'native', missionId: 'mission_native_60050', takenAt: NOW, beatAt: NOW }))

  it('refuses a follow-up while the other app runs its session: nothing recorded, spawned or queued', async () => {
    const seams = locks()
    heldByRust(seams.root)
    const { missions, start, created } = service(seams)
    const answer = await missions.start('Restart it now (I restart from the Mac). Continue with that.', 'codex', 'ask', {}, () => undefined, undefined, undefined, 'mission_parent')
    // SESSION_HELD, never RUN_ALREADY_ACTIVE: the window queues the latter, and a queued answer would go to the agent
    // again after the other app's run already acted on it.
    expect(answer).toMatchObject({ ok: false, error: { code: 'SESSION_HELD', message: 'the Rust app is running this conversation right now.' } })
    expect(start).not.toHaveBeenCalled()
    expect(created).toEqual([])
    // The other app's lock is untouched.
    expect(readdirSync(seams.root)).toEqual([lockName('codex', 'thread-1')])
  })

  it('takes the lock for its own run, and lets it go when the run ends', async () => {
    const seams = locks()
    const { missions, start, drain, finish } = service(seams)
    const answer = await missions.start('Go on.', 'codex', 'ask', {}, () => undefined, undefined, undefined, 'mission_parent')
    expect(answer.ok).toBe(true)
    expect(start).toHaveBeenCalledTimes(1)
    expect(readdirSync(seams.root)).toEqual([lockName('codex', 'thread-1')])
    // The other app, asking now, would be refused.
    finish()
    await drain()
    // The run's end lets the lock go without waiting (codex-mission.ts clearActive): its read and delete are real disk
    // calls, slower than a few ticks on Windows CI, so wait for the folder itself to empty.
    await vi.waitFor(() => expect(readdirSync(seams.root)).toEqual([]), { timeout: 5000 })
  })

  it('takes over a lock the other app left when it quit, and starts', async () => {
    const seams = locks({ alive: (pid) => pid !== 60050 })
    heldByRust(seams.root)
    const { missions, start, notes, drain, finish } = service(seams)
    const answer = await missions.start('Go on.', 'codex', 'ask', {}, () => undefined, undefined, undefined, 'mission_parent')
    expect(answer.ok).toBe(true)
    expect(start).toHaveBeenCalledTimes(1)
    finish()
    await drain()
    // The switch is in the turn's record (AGENTS.md), under a host code Runtime notices never show.
    expect(notes).toEqual(['host.session_lock.taken_over'])
  })

  it('runs unlocked when the lock folder cannot be written, and records why', async () => {
    const seams = locks()
    const blocker = join(seams.root, 'not-a-folder')
    writeFileSync(blocker, 'x')
    const { missions, start, notes, drain, finish } = service({ ...seams, root: join(blocker, 'session-locks') })
    const answer = await missions.start('Go on.', 'codex', 'ask', {}, () => undefined, undefined, undefined, 'mission_parent')
    expect(answer.ok).toBe(true)
    expect(start).toHaveBeenCalledTimes(1)
    finish()
    await drain()
    expect(notes).toEqual(['host.session_lock.unavailable'])
  })

  it('lets the lock go when the start fails after taking it, so the next send is not refused', async () => {
    const seams = locks()
    const { missions, start } = service(seams, true)
    const answer = await missions.start('Go on.', 'codex', 'ask', {}, () => undefined, undefined, undefined, 'mission_parent')
    expect(answer.ok).toBe(false)
    expect(start).not.toHaveBeenCalled()
    expect(readdirSync(seams.root)).toEqual([])
  })
})
