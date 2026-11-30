import { createHash, randomBytes } from 'node:crypto'
import { describe, expect, it } from 'vitest'
import { roomCore, type Attachment, type Peer, type RoomHost } from '../src/room-core.js'
import { HELLO_WAIT_MS, MCP_ASK_MS } from '../src/mcp.js'
import { parseClientFrame, MAX_MCP_KEYS, type RelayFrame } from '../src/protocol.js'

/**
 * AN APP KEEPS LOCUST WHILE THE COMPUTER IS OFF (30 Nov 2026, mcp.ts). Claude gave up on the connector for good when its
 * hello met a closed or frozen Locust, and the person had to connect it again by hand after every restart. The relay now
 * answers the hello with the PC's own last answer, for a key on the list of live keys the PC sends, and keeps no key.
 */
const hash = (text: string): string => createHash('sha256').update(text).digest('base64url')
const rpc = (method: string, id?: number): string => JSON.stringify({ jsonrpc: '2.0', method, ...(id === undefined ? {} : { id }) })
const INIT = { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'locust', version: '0.882.0', title: 'Locust on Mac mini (Mac)' } }
const TOOLS = { tools: [{ name: 'list_teammates', description: 'Teammates (Locust on Mac mini (Mac).)', inputSchema: { type: 'object' } }] }
const DAY = 24 * 60 * 60_000

async function fixture() {
  let now = 1_800_000_000_000
  const stored = new Map<string, unknown>()
  let puts = 0
  const frames: RelayFrame[] = []
  let attachment: Attachment = { as: 'new', at: 0 }
  const pc: Peer = { get attachment() { return attachment }, attach: (next) => { attachment = next }, send: (frame) => { frames.push(frame) }, close: () => undefined }
  const host: RoomHost = {
    store: { get: async <T>(key: string) => structuredClone(stored.get(key)) as T | undefined, put: async (key, value) => { puts += 1; stored.set(key, structuredClone(value)) }, delete: async (keys) => { for (const key of keys) stored.delete(key) }, deleteAll: async () => { stored.clear() } },
    peers: () => [pc], now: () => now, setAlarm: async () => undefined, random: (size) => randomBytes(size).toString('base64url'), sha256: async (text) => hash(text)
  }
  const core = roomCore(host)
  const say = (frame: unknown) => core.message(pc, JSON.stringify(frame))
  await say({ t: 'auth', as: 'pc', token: randomBytes(32).toString('base64url') })
  await say({ t: 'mcp-open', id: 'o' })
  const key = randomBytes(32).toString('base64url')
  const list = (...keys: string[]) => say({ t: 'mcp-keys', id: 'k', keys: keys.map((one) => ({ h: hash(one), until: now + 30 * DAY })) })
  // The PC, on, lists the app's key and answers its hello.
  const greet = async () => {
    await core.mcp.noteAnswer(rpc('initialize', 1), 200, JSON.stringify({ jsonrpc: '2.0', id: 1, result: INIT }))
    await core.mcp.noteAnswer(rpc('tools/list', 2), 200, JSON.stringify({ jsonrpc: '2.0', id: 2, result: TOOLS }))
  }
  await list(key)
  await greet()
  return { core, say, stored, frames, key, list, greet, puts: () => puts, tick: (ms: number) => { now += ms } }
}

describe('an app whose computer is off', () => {
  it('is answered its hello with the PC’s own last answers, under the id it asked with', async () => {
    const room = await fixture()
    expect(await room.core.mcp.standIn(room.key, rpc('initialize', 41))).toEqual({ status: 200, body: JSON.stringify({ jsonrpc: '2.0', id: 41, result: INIT }) })
    expect(JSON.parse((await room.core.mcp.standIn(room.key, rpc('tools/list', 42)))!.body)).toEqual({ jsonrpc: '2.0', id: 42, result: TOOLS })
    expect(JSON.parse((await room.core.mcp.standIn(room.key, rpc('ping', 43)))!.body)).toEqual({ jsonrpc: '2.0', id: 43, result: {} })
    expect(await room.core.mcp.standIn(room.key, rpc('notifications/initialized'))).toEqual({ status: 202, body: '' })
  })

  it('is still told the computer is off for a tool call: nothing is done in Locust’s name', async () => {
    const room = await fixture()
    expect(await room.core.mcp.standIn(room.key, JSON.stringify({ jsonrpc: '2.0', id: 9, method: 'tools/call', params: { name: 'list_teammates' } }))).toBeUndefined()
  })

  it('stands in only for a key on the PC’s list, and keeps that list as hashes, never a key', async () => {
    const room = await fixture()
    expect(await room.core.mcp.standIn(randomBytes(32).toString('base64url'), rpc('initialize', 1))).toBeUndefined()
    expect(JSON.stringify([...room.stored.values()])).not.toContain(room.key)
    expect(JSON.stringify([...room.stored.values()])).toContain(hash(room.key))
  })

  it('stops for a key the moment the PC’s list leaves it out: Remove ends it even with the computer off after', async () => {
    const room = await fixture()
    await room.list()
    expect(await room.core.mcp.standIn(room.key, rpc('initialize', 4))).toBeUndefined()
  })

  it('stops for a key once it runs out, without waiting for a new list', async () => {
    const room = await fixture()
    room.tick(30 * DAY + 1)
    expect(await room.core.mcp.standIn(room.key, rpc('initialize', 5))).toBeUndefined()
  })

  it('waits only a few seconds for a frozen computer on a listed key’s hello, the full wait for anything else', async () => {
    const room = await fixture()
    expect(await room.core.mcp.waitFor(room.key, rpc('initialize', 1))).toBe(HELLO_WAIT_MS)
    expect(await room.core.mcp.waitFor(room.key, rpc('tools/list', 2))).toBe(HELLO_WAIT_MS)
    expect(await room.core.mcp.waitFor(room.key, rpc('notifications/initialized'))).toBe(HELLO_WAIT_MS)
    expect(await room.core.mcp.waitFor(room.key, rpc('tools/call', 3))).toBe(MCP_ASK_MS)
    expect(await room.core.mcp.waitFor(randomBytes(32).toString('base64url'), rpc('initialize', 4))).toBe(MCP_ASK_MS)
    expect(HELLO_WAIT_MS).toBeLessThanOrEqual(5_000)
  })

  it('writes the PC’s answers only when they changed, so a call is not a storage write', async () => {
    const room = await fixture()
    const before = room.puts()
    await room.greet()
    await room.core.mcp.noteAnswer(rpc('tools/call', 7), 200, '{"jsonrpc":"2.0","id":7,"result":{}}')
    expect(room.puts()).toBe(before)
  })

  it('takes a key list only from the PC, only while it is on, and only of hashes', async () => {
    expect(parseClientFrame(JSON.stringify({ t: 'mcp-keys', id: 'k', keys: [{ h: 'short', until: 1 }] }))).toBeUndefined()
    expect(parseClientFrame(JSON.stringify({ t: 'mcp-keys', id: 'k', keys: Array.from({ length: MAX_MCP_KEYS + 1 }, () => ({ h: 'a'.repeat(43), until: 1 })) }))).toBeUndefined()
    expect(parseClientFrame(JSON.stringify({ t: 'mcp-keys', id: 'k', keys: [{ h: 'a'.repeat(43), until: 1, key: 'x' }] }))).toBeUndefined()
    const room = await fixture()
    await room.say({ t: 'mcp-close', id: 'c' })
    await room.list(room.key)
    expect(room.stored.has('mcp-hello')).toBe(false)
  })

  it('is forgotten with every app when From anywhere is turned off', async () => {
    const room = await fixture()
    await room.say({ t: 'mcp-close', id: 'c' })
    expect(room.stored.has('mcp-hello')).toBe(false)
  })
})
