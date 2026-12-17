import { describe, expect, it } from 'vitest'

import type { CodexMissionStartResponse, PublicRoutine } from '../shared/ipc.js'
import { createRoutineRunner } from './routine-runner.js'
import type { RoutineRunnerOptions } from './routine-runner.js'

/*
 * A ROUTINE STEP AGAINST A SESSION THE OTHER APP HOLDS (2 Dec 2026, session-lock.ts). The lock is taken before the
 * mission is created, so a SESSION_HELD refusal PROVES nothing started. It must never read as "Dispatch not confirmed
 * ... Review external work" -- the irreversible-uncertainty path (AGENTS.md) for something that is certain.
 */
const HELD = 'the Rust app is running this conversation right now.'

const routine: PublicRoutine = {
  routineId: 'rt_1',
  name: 'Nightly check',
  teammateId: 'tm_wren',
  route: { runtime: 'claude', model: 'opus', mode: 'accept-edits' },
  steps: ['Check the build.', 'Say done.'],
  learnedFrom: [],
  createdAt: '2026-09-05T00:00:00.000Z',
  runs: 0
} as PublicRoutine

const harness = (answers: readonly ('ok' | 'held')[]) => {
  const map = new Map([[routine.routineId, routine]])
  const phases = new Map<string, 'completed'>()
  let counter = 0
  const options: RoutineRunnerOptions = {
    workspaceId: 'ws_test',
    routines: {
      get: async (id) => map.get(String(id)),
      list: async () => [...map.values()],
      recordRun: async () => undefined,
      saveProgress: async (id, execution) => {
        map.set(id, { ...map.get(id)!, execution })
      },
      clearProgress: async (id) => {
        const { execution: _execution, ...rest } = map.get(id)!
        map.set(id, rest)
      },
      abandon: async () => undefined,
      keepSchedule: async () => undefined
    },
    peerContextFor: async () => ({ self: { teammateId: 'tm_wren', name: 'Wren', role: 'Code & Migrations' }, others: [] }),
    start: async () => {
      counter += 1
      if (answers[counter - 1] === 'held') return { ok: false, error: { code: 'SESSION_HELD', message: HELD } }
      return { ok: true, data: { runId: `run_${String(counter)}`, missionId: `mission_${String(counter)}`, runtime: 'claude', sandbox: 'workspace-write' } } as unknown as CodexMissionStartResponse
    },
    assignOwner: async () => undefined,
    phaseOf: async (missionId) => phases.get(missionId),
    askedAQuestion: async () => false,
    notify: () => undefined
  }
  return { map, phases, runner: createRoutineRunner(options) }
}

describe('a routine step on a session the other app holds', () => {
  it('step 1: its progress clears, nothing is held, the refusal is the answer', async () => {
    const h = harness(['held'])
    const response = await h.runner.run('rt_1')
    expect(response.ok).toBe(false)
    expect(!response.ok && response.error.message).toContain(HELD)
    expect(h.map.get('rt_1')?.execution).toBeUndefined()
  })

  it('a follow-up step: held as NOT STARTED in its own words, never uncertain, and able to go on', async () => {
    const h = harness(['ok', 'held'])
    await h.runner.run('rt_1')
    h.phases.set('mission_1', 'completed')
    await h.runner.onRunEnded({ missionId: 'mission_1' })
    const execution = h.map.get('rt_1')?.execution
    expect(execution?.status).toBe('held')
    expect(execution?.status === 'held' && execution.reason).toBe(`Step 2 was not started: ${HELD}`)
    expect(execution?.status === 'held' && execution.reason).not.toContain('Dispatch not confirmed')
    expect(execution?.status === 'held' && execution.canContinue).toBe(true)
  })
})
