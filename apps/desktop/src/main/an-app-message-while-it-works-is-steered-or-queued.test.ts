import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { CodexMissionStartResponse, MissionReadResponse, PublicRecoveredMission, TeammateListResponse } from '../shared/ipc.js'
import { createAppMessageQueue } from './app-message-queue.js'
import { createLocustMcpTools } from './locust-mcp-tools.js'

/**
 * AN APP'S MESSAGE WHILE A TURN WORKS (mid-turn.ts).
 *
 * `send_message` to a busy conversation used to send nothing ("No message is queued while it is working; poll
 * read_reply before sending"). Now it is given to the running turn where its runtime takes one at its next step --
 * Codex app-server, Claude Code -- and otherwise queued, to go as the next turn once the turn it waits behind
 * completes: drained by the host as the run ends, never by the window. An id the app gives makes a retry the same
 * message, steered or queued once.
 */
const teammates: TeammateListResponse = { ok: true, data: { teammates: [], missionOwners: {}, missionTitles: {} } } as unknown as TeammateListResponse
const turn = (missionId: string, phase: string, events: readonly unknown[] = []) => ({ missionId, runId: `run_${missionId}`, startedBy: { kind: 'mcp' }, prompt: 'Port the rows', runtime: 'codex', model: 'gpt-6.2-sol', mode: 'ask', phase, events, lastUpdatedAt: '2026-12-01T05:14:00.000Z' }) as unknown as PublicRecoveredMission
type Result = { content: readonly { text: string }[]; isError?: boolean; structuredContent?: Record<string, unknown> }

const folders: string[] = []
afterEach(async () => { for (const folder of folders.splice(0)) await rm(folder, { recursive: true, force: true }) })

/** The queue's rules, in memory: these tests are about what goes when, not about the disk (the store's own is below). */
function inMemory() {
  let saved: string | undefined
  return { read: async () => saved, write: async (text: string) => { saved = text } }
}

async function door(input: { steer: 'steered' | 'already' | 'unconfirmed' | 'refused' | undefined }) {
  const queue = createAppMessageQueue('/unused', () => new Date('2026-12-01T00:00:00.000Z'), inMemory())
  const missions = new Map<string, PublicRecoveredMission>([['mission_a', turn('mission_a', 'running')]])
  let newest = 'mission_a'
  const live = new Set<string>(['mission_a'])
  let next = 0
  const start = vi.fn(async (request: { prompt: string; followUpOf?: string }): Promise<CodexMissionStartResponse> => {
    next += 1
    const missionId = `mission_next_${String(next)}`
    missions.set(missionId, turn(missionId, 'running'))
    newest = missionId
    live.add(missionId)
    return { ok: true, data: { missionId, runId: `run_${missionId}`, runtime: 'codex', mode: 'ask', prompt: request.prompt } } as unknown as CodexMissionStartResponse
  })
  const steer = vi.fn(async () => input.steer ?? 'refused' as const)
  const noteQueued = vi.fn(() => true)
  const read = vi.fn(async (id: string): Promise<MissionReadResponse> => {
    const mission = missions.get(id)
    return mission === undefined ? { ok: false, error: { code: 'NOT_FOUND', message: 'no' } } as unknown as MissionReadResponse : { ok: true, data: { mission } }
  })
  const call = createLocustMcpTools({
    teammates: async () => teammates, busy: () => false, start, read, newest: async () => newest, owner: async () => undefined,
    live: (id) => live.has(id), background: async () => [],
    ...(input.steer === undefined ? {} : { steer }), appQueue: queue, noteQueued
  })
  const end = async (missionId: string, phase: 'completed' | 'failed' | 'cancelled'): Promise<void> => {
    live.delete(missionId)
    missions.set(missionId, turn(missionId, phase))
    await call.drain(missionId)
  }
  return { call, queue, start, steer, noteQueued, end, missions, live }
}

describe("an app's message while a turn works", () => {
  it('is given to a running turn that takes one: steered, nothing queued, nothing started', async () => {
    const f = await door({ steer: 'steered' })
    const reply = await f.call('send_message', { conversation_id: 'mission_a', message: 'Also do the tests.', message_id: 'm1' }) as Result
    expect(reply.isError).toBeUndefined()
    expect(reply.structuredContent).toMatchObject({ status: 'steered', message_id: 'm1' })
    expect(f.steer).toHaveBeenCalledWith('mission_a', { text: 'Also do the tests.', from: { kind: 'app' }, messageId: 'm1' })
    expect(await f.queue.list()).toEqual([])
    expect(f.start).not.toHaveBeenCalled()
  })

  it('does not steer twice for one id: a retry is answered from the turn\'s record', async () => {
    const f = await door({ steer: 'steered' })
    f.missions.set('mission_a', turn('mission_a', 'running', [{ type: 'adapter.diagnostic', payload: { code: 'host.steered', messageId: 'm1' } }]))
    const reply = await f.call('send_message', { conversation_id: 'mission_a', message: 'Also do the tests.', message_id: 'm1' }) as Result
    expect(reply.structuredContent).toMatchObject({ status: 'steered' })
    expect(f.steer).not.toHaveBeenCalled()
  })

  /*
   * REVIEW 13 DEC 2026, E1. A turn handed the message that did not say in time whether it took it may still take it at
   * its next step. Queued as well, it went twice. The Rust door's `unconfirmed` answer, here too.
   */
  it('says unconfirmed, and queues and starts nothing, when the turn did not answer in time', async () => {
    const f = await door({ steer: 'unconfirmed' })
    const reply = await f.call('send_message', { conversation_id: 'mission_a', message: 'Also do the tests.', message_id: 'm1' }) as Result
    expect(reply.isError).toBeUndefined()
    expect(reply.structuredContent).toMatchObject({ status: 'unconfirmed', message_id: 'm1' })
    expect(reply.content[0]?.text).toBe('Locust handed your message to its running turn and heard nothing back in time, so it may still take it and it was not queued as well. read_reply before sending it again.')
    expect(f.steer).toHaveBeenCalledTimes(1)
    expect(await f.queue.list()).toEqual([])
    expect(f.noteQueued).not.toHaveBeenCalled()
    expect(f.start).not.toHaveBeenCalled()
  })

  it('answers a retry of a message the turn did not answer on from its record, handing it over no more', async () => {
    const f = await door({ steer: 'refused' })
    f.missions.set('mission_a', turn('mission_a', 'running', [{ type: 'adapter.diagnostic', payload: { code: 'host.steer_unconfirmed', messageId: 'm1' } }]))
    const reply = await f.call('send_message', { conversation_id: 'mission_a', message: 'Also do the tests.', message_id: 'm1' }) as Result
    expect(reply.structuredContent).toMatchObject({ status: 'unconfirmed', message_id: 'm1' })
    expect(f.steer).not.toHaveBeenCalled()
    expect(await f.queue.list()).toEqual([])
  })

  it('answers a retry after the turn ended from its record, never starting it as a new turn', async () => {
    const f = await door({ steer: 'refused' })
    f.live.delete('mission_a')
    f.missions.set('mission_a', turn('mission_a', 'completed', [
      { type: 'adapter.diagnostic', payload: { code: 'host.steer_unconfirmed', messageId: 'm1' } },
      { type: 'adapter.diagnostic', payload: { code: 'host.steered', messageId: 'm2' } }
    ]))
    const unanswered = await f.call('send_message', { conversation_id: 'mission_a', message: 'Also do the tests.', message_id: 'm1' }) as Result
    expect(unanswered.structuredContent).toMatchObject({ status: 'unconfirmed', message_id: 'm1' })
    const taken = await f.call('send_message', { conversation_id: 'mission_a', message: 'And the docs.', message_id: 'm2' }) as Result
    expect(taken.structuredContent).toMatchObject({ status: 'steered', message_id: 'm2' })
    expect(f.start).not.toHaveBeenCalled()
    // A new message, under an id of its own, starts the next turn as before.
    await f.call('send_message', { conversation_id: 'mission_a', message: 'Now the release notes.', message_id: 'm3' })
    expect(f.start).toHaveBeenCalledTimes(1)
  })

  it('queues once on a runtime that cannot take one, and sends it once after the turn completes', async () => {
    const f = await door({ steer: 'refused' })
    const reply = await f.call('send_message', { conversation_id: 'mission_a', message: 'Then the docs.', message_id: 'm2' }) as Result
    expect(reply.structuredContent).toMatchObject({ status: 'queued', position: 1, message_id: 'm2' })
    expect(f.noteQueued).toHaveBeenCalledWith('mission_a', expect.objectContaining({ messageId: 'm2', position: 1 }))
    // A retry with the same id: the same row, the same place, nothing added.
    const again = await f.call('send_message', { conversation_id: 'mission_a', message: 'Then the docs.', message_id: 'm2' }) as Result
    expect(again.structuredContent).toMatchObject({ status: 'queued', position: 1 })
    expect(await f.queue.list()).toHaveLength(1)
    expect(f.noteQueued).toHaveBeenCalledTimes(1)
    // The turn ends: it goes, once, as the next turn of that conversation.
    await f.end('mission_a', 'completed')
    expect(f.start).toHaveBeenCalledTimes(1)
    expect(f.start.mock.calls[0]?.[0]).toMatchObject({ prompt: 'Then the docs.', followUpOf: 'mission_a' })
    expect(await f.queue.list()).toEqual([])
    // Another end of the same turn sends nothing more.
    await f.call.drain('mission_a')
    expect(f.start).toHaveBeenCalledTimes(1)
  })

  it('sends queued messages one turn at a time, the second behind the turn the first started', async () => {
    const f = await door({ steer: undefined })
    await f.call('send_message', { conversation_id: 'mission_a', message: 'One.' })
    const second = await f.call('send_message', { conversation_id: 'mission_a', message: 'Two.' }) as Result
    expect(second.structuredContent).toMatchObject({ status: 'queued', position: 2 })
    await f.end('mission_a', 'completed')
    expect(f.start.mock.calls.map((call) => call[0].prompt)).toEqual(['One.'])
    await f.end('mission_next_1', 'completed')
    expect(f.start.mock.calls.map((call) => call[0].prompt)).toEqual(['One.', 'Two.'])
  })

  it('falls back to the queue when a steer is refused', async () => {
    const f = await door({ steer: 'refused' })
    await f.call('send_message', { conversation_id: 'mission_a', message: 'Wait for me.' })
    expect(f.steer).toHaveBeenCalledTimes(1)
    expect(await f.queue.list()).toEqual([expect.objectContaining({ text: 'Wait for me.', conversationId: 'mission_a' })])
  })

  it('holds what waits behind a turn that failed or was stopped, and sends nothing', async () => {
    const f = await door({ steer: 'refused' })
    await f.call('send_message', { conversation_id: 'mission_a', message: 'Next.' })
    await f.end('mission_a', 'failed')
    expect(f.start).not.toHaveBeenCalled()
    expect(await f.queue.list()).toEqual([expect.objectContaining({ held: 'held — the turn before it failed' })])
  })

  it('holds a message whose start was not confirmed, and never sends it again on its own', async () => {
    const f = await door({ steer: 'refused' })
    await f.call('send_message', { conversation_id: 'mission_a', message: 'Next.' })
    f.start.mockImplementationOnce(async () => { throw new Error('lost') })
    await f.end('mission_a', 'completed')
    expect(await f.queue.list()).toEqual([expect.objectContaining({ held: expect.stringMatching(/could not tell whether it was sent/) })])
    await f.call.drain('mission_a')
    expect(f.start).toHaveBeenCalledTimes(1)
  })

  it('keeps a message waiting when its start is refused as busy, and sends it after the next turn ends', async () => {
    const f = await door({ steer: 'refused' })
    await f.call('send_message', { conversation_id: 'mission_a', message: 'Next.' })
    // The window's own queue started a turn first.
    f.start.mockImplementationOnce(async () => ({ ok: false, error: { code: 'RUN_ALREADY_ACTIVE', message: 'Codex is already active in another run.' } }) as unknown as CodexMissionStartResponse)
    await f.end('mission_a', 'completed')
    expect(await f.queue.list()).toEqual([expect.not.objectContaining({ held: expect.anything() })])
    await f.end('mission_a', 'completed')
    expect(f.start).toHaveBeenCalledTimes(2)
    expect(f.start.mock.calls[1]?.[0]).toMatchObject({ prompt: 'Next.' })
    expect(await f.queue.list()).toEqual([])
  })

  it('still sends a message queued just as the turn ended, after the run end had looked', async () => {
    const f = await door({ steer: undefined })
    // The turn ends while the call is queuing: the run end looks first, and finds nothing yet.
    f.steer.mockImplementation(async () => {
      f.live.delete('mission_a')
      f.missions.set('mission_a', turn('mission_a', 'completed'))
      await f.call.drain('mission_a')
      return 'refused' as const
    })
    const call = createLocustMcpTools({
      teammates: async () => teammates, busy: () => false, start: f.start,
      read: async (id) => ({ ok: true, data: { mission: f.missions.get(id)! } }) as MissionReadResponse,
      newest: async () => 'mission_a', owner: async () => undefined,
      live: (id) => f.live.has(id), background: async () => [], steer: f.steer, appQueue: f.queue
    })
    // The drain after the claim goes is not awaited by the call: wait for the start itself, not a poll on the clock.
    const started = new Promise<void>((resolve) => {
      const real = f.start.getMockImplementation()!
      f.start.mockImplementation(async (request) => { const answer = await real(request); resolve(); return answer })
    })
    const reply = await call('send_message', { conversation_id: 'mission_a', message: 'Late.' }) as Result
    expect(reply.structuredContent).toMatchObject({ status: 'queued' })
    await started
    expect(f.start).toHaveBeenCalledTimes(1)
    expect(f.start.mock.calls[0]?.[0]).toMatchObject({ prompt: 'Late.' })
  })

  it('keeps its rows on disk in the file Electron and the Rust app share, and never overwrites a damaged one', async () => {
    const folder = await mkdtemp(join(tmpdir(), 'locust-app-queue-'))
    folders.push(folder)
    const queue = createAppMessageQueue(folder)
    expect(await queue.add({ conversationId: 'c1', text: 'One.', messageId: 'm1' })).toMatchObject({ position: 1, added: true })
    expect(await queue.add({ conversationId: 'c1', text: 'One.', messageId: 'm1' })).toMatchObject({ position: 1, added: false })
    const saved = JSON.parse(await readFile(join(folder, 'app-queued-messages.json'), 'utf8')) as { schemaVersion: number; rows: unknown[] }
    expect(saved.schemaVersion).toBe(1)
    expect(saved.rows).toEqual([expect.objectContaining({ conversationId: 'c1', text: 'One.', messageId: 'm1' })])
    await writeFile(join(folder, 'app-queued-messages.json'), '{not json')
    await expect(queue.add({ conversationId: 'c1', text: 'Two.', messageId: 'm2' })).rejects.toThrow()
    expect(await readFile(join(folder, 'app-queued-messages.json'), 'utf8')).toBe('{not json')
  })

  it('sends at once when nothing is working', async () => {
    const f = await door({ steer: 'steered' })
    f.live.delete('mission_a')
    f.missions.set('mission_a', turn('mission_a', 'completed'))
    await f.call('send_message', { conversation_id: 'mission_a', message: 'Go on.' })
    expect(f.steer).not.toHaveBeenCalled()
    expect(f.start).toHaveBeenCalledTimes(1)
    expect(await f.queue.list()).toEqual([])
  })
})
