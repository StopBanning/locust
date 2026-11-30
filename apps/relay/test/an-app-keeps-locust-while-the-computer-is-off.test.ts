import { createHash, randomBytes } from 'node:crypto'
import { describe, expect, it } from 'vitest'
import { roomCore, type Attachment, type Peer, type RoomHost } from '../src/room-core.js'
import { MAX_HELLO_KEYS } from '../src/mcp.js'

/**
 * AN APP KEEPS LOCUST WHILE THE COMPUTER IS OFF (30 Nov 2026, mcp.ts). Claude gave up on the connector for good when its
 * hello met a closed or frozen Locust, and the person had to connect it again by hand after every restart. The relay now
 * answers the hello with the PC's own last answer, for a key the PC accepted, and keeps no key to do it.
 */
const hash = (text: string): string => createHash('sha256').update(text).digest('base64url')
const rpc = (method: string, id?: number): string => JSON.stringify({ jsonrpc: '2.0', method, ...(id === undefined ? {} : { id }) })
const INIT = { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'locust', version: '0.882.0', title: 'Locust on Mac mini (Mac)' } }
const TOOLS = { tools: [{ name: 'list_teammates', description: 'Teammates (Locust on Mac mini (Mac).)', inputSchema: { type: 'object' } }] }

async function fixture() {
  const stored = new Map<string, unknown>()
  let puts = 0
  let attachment: Attachment = { as: 'new', at: 0 }
  const pc: Peer = { get attachment() { return attachment }, attach: (next) => { attachment = next }, send: () => undefined, close: () => undefined }
  const host: RoomHost = {
    store: { get: async <T>(key: string) => structuredClone(stored.get(key)) as T | undefined, put: async (key, value) => { puts += 1; stored.set(key, structuredClone(value)) }, delete: async (keys) => { for (const key of keys) stored.delete(key) }, deleteAll: async () => { stored.clear() } },
    peers: () => [pc], now: () => 1_800_000_000_000, setAlarm: async () => undefined, random: (size) => randomBytes(size).toString('base64url'), sha256: async (text) => hash(text)
  }
  const core = roomCore(host)
  const say = (frame: unknown) => core.message(pc, JSON.stringify(frame))
  await say({ t: 'auth', as: 'pc', token: randomBytes(32).toString('base64url') })
  await say({ t: 'mcp-open', id: 'o' })
  const key = randomBytes(32).toString('base64url')
  // The PC, on, accepts the app's key and answers its hello.
  const greet = async (with_: string = key) => {
    await core.mcp.noteAnswer(with_, rpc('initialize', 1), 200, JSON.stringify({ jsonrpc: '2.0', id: 1, result: INIT }))
    await core.mcp.noteAnswer(with_, rpc('tools/list', 2), 200, JSON.stringify({ jsonrpc: '2.0', id: 2, result: TOOLS }))
  }
  return { core, say, stored, key, greet, puts: () => puts }
}

describe('an app whose computer is off', () => {
  it('is answered its hello with the PC’s own last answers, under the id it asked with', async () => {
    const room = await fixture()
    await room.greet()
    expect(await room.core.mcp.standIn(room.key, rpc('initialize', 41))).toEqual({ status: 200, body: JSON.stringify({ jsonrpc: '2.0', id: 41, result: INIT }) })
    expect(JSON.parse((await room.core.mcp.standIn(room.key, rpc('tools/list', 42)))!.body)).toEqual({ jsonrpc: '2.0', id: 42, result: TOOLS })
    expect(JSON.parse((await room.core.mcp.standIn(room.key, rpc('ping', 43)))!.body)).toEqual({ jsonrpc: '2.0', id: 43, result: {} })
    expect(await room.core.mcp.standIn(room.key, rpc('notifications/initialized'))).toEqual({ status: 202, body: '' })
  })

  it('is still told the computer is off for a tool call: nothing is done in Locust’s name', async () => {
    const room = await fixture()
    await room.greet()
    expect(await room.core.mcp.standIn(room.key, JSON.stringify({ jsonrpc: '2.0', id: 9, method: 'tools/call', params: { name: 'list_teammates' } }))).toBeUndefined()
  })

  it('stands in only for a key the PC accepted, and keeps that key as a hash, never the key', async () => {
    const room = await fixture()
    await room.greet()
    expect(await room.core.mcp.standIn(randomBytes(32).toString('base64url'), rpc('initialize', 1))).toBeUndefined()
    expect(JSON.stringify([...room.stored.values()])).not.toContain(room.key)
    expect(JSON.stringify([...room.stored.values()])).toContain(hash(room.key))
  })

  it('forgets a key the moment the PC refuses it, so a removed app is not kept connected', async () => {
    const room = await fixture()
    await room.greet()
    await room.core.mcp.noteAnswer(room.key, rpc('tools/list', 3), 401, JSON.stringify({ error: 'invalid_token' }))
    expect(await room.core.mcp.standIn(room.key, rpc('initialize', 4))).toBeUndefined()
  })

  it('learns a renewed key from any answer the PC accepted, not only a hello', async () => {
    const room = await fixture()
    await room.greet()
    const renewed = randomBytes(32).toString('base64url')
    await room.core.mcp.noteAnswer(renewed, JSON.stringify({ jsonrpc: '2.0', id: 5, method: 'tools/call', params: {} }), 200, JSON.stringify({ jsonrpc: '2.0', id: 5, result: { content: [] } }))
    expect(JSON.parse((await room.core.mcp.standIn(renewed, rpc('initialize', 6)))!.body).result).toEqual(INIT)
  })

  it('writes only when something changed, so a call is not a storage write', async () => {
    const room = await fixture()
    await room.greet()
    const before = room.puts()
    await room.greet()
    await room.core.mcp.noteAnswer(room.key, rpc('tools/call', 7), 200, '{"jsonrpc":"2.0","id":7,"result":{}}')
    expect(room.puts()).toBe(before)
  })

  it('keeps at most MAX_HELLO_KEYS keys, the oldest going first', async () => {
    const room = await fixture()
    const keys = Array.from({ length: MAX_HELLO_KEYS + 1 }, () => randomBytes(32).toString('base64url'))
    for (const one of keys) await room.greet(one)
    expect(await room.core.mcp.standIn(keys[0]!, rpc('ping', 1))).toBeUndefined()
    expect(await room.core.mcp.standIn(keys.at(-1)!, rpc('ping', 1))).toBeDefined()
  })

  it('is forgotten with every app when From anywhere is turned off', async () => {
    const room = await fixture()
    await room.greet()
    await room.say({ t: 'mcp-close', id: 'c' })
    expect(room.stored.has('mcp-hello')).toBe(false)
  })
})
