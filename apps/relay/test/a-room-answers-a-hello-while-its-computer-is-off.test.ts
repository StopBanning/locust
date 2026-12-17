import { createHash, randomBytes } from 'node:crypto'

import { afterEach, describe, expect, it, vi } from 'vitest'

import { HELLO_WAIT_MS, MCP_ASK_MS } from '../src/mcp.js'
import { Room } from '../src/room.js'

/**
 * A ROOM ANSWERS A HELLO WHILE ITS COMPUTER IS OFF (30 Nov 2026, room.ts mcpFetch). The Durable Object itself, with a
 * PC on a fake socket: a hello for a key the PC listed is answered from what the PC last said when the PC is gone or
 * frozen, sooner than a tool call waits; a tool call and any other key are still told the computer is off.
 */
const digest = (text: string): string => createHash('sha256').update(text).digest('base64url')
const INIT = { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'locust', title: 'Locust on Mac mini (Mac)' } }
const TOOLS = { tools: [{ name: 'list_teammates', description: 'Teammates', inputSchema: { type: 'object' } }] }

afterEach(() => { vi.useRealTimers() })
/** Real async work (hashing) done, with the fake clock standing still. */
const settle = async () => { for (let turn = 0; turn < 50; turn += 1) await new Promise((resolve) => setImmediate(resolve)) }

async function room() {
  const scope = globalThis as unknown as { WebSocketRequestResponsePair?: new (request: string, response: string) => object }
  scope.WebSocketRequestResponsePair ??= class { constructor(readonly request: string, readonly response: string) {} }
  const stored = new Map<string, unknown>()
  let attachment: unknown = null
  let answering = true
  let online = true
  let durable: Room | undefined
  let asked = 0
  // The PC: answers every app request the room passes it, while `answering`; never, once frozen.
  const ws = {
    serializeAttachment: (next: unknown) => { attachment = structuredClone(next) },
    deserializeAttachment: () => attachment,
    send: (text: string) => {
      const frame = JSON.parse(text) as { t: string; ask?: string; body?: string }
      if (frame.t === 'mcp-ask') asked += 1
      if (frame.t !== 'mcp-ask' || !answering) return
      const method = (JSON.parse(frame.body ?? '{}') as { method?: string; id?: number })
      const result = method.method === 'initialize' ? INIT : method.method === 'tools/list' ? TOOLS : { content: [] }
      queueMicrotask(() => { void durable!.webSocketMessage(ws as unknown as WebSocket, JSON.stringify({ t: 'mcp-answer', ask: frame.ask, status: 200, body: JSON.stringify({ jsonrpc: '2.0', id: method.id, result }) })) })
    },
    close: () => undefined
  }
  durable = new Room({
    storage: {
      get: async <T>(key: string) => structuredClone(stored.get(key)) as T | undefined,
      put: async (key: string, value: unknown) => { stored.set(key, structuredClone(value)) },
      delete: async (keys: string[]) => { for (const key of keys) stored.delete(key); return keys.length },
      deleteAll: async () => { stored.clear() },
      setAlarm: async () => undefined
    },
    acceptWebSocket: () => undefined,
    getWebSockets: () => (online ? [ws] : []),
    setWebSocketAutoResponse: () => undefined
  } as unknown as DurableObjectState, {} as never)
  const pc = (frame: unknown) => durable!.webSocketMessage(ws as unknown as WebSocket, JSON.stringify(frame))
  await pc({ t: 'auth', as: 'pc', token: randomBytes(32).toString('base64url') })
  await pc({ t: 'mcp-open', id: 'o' })
  const key = randomBytes(32).toString('base64url')
  await pc({ t: 'mcp-keys', id: 'k', keys: [{ h: digest(key), until: Date.now() + 30 * 24 * 60 * 60_000 }] })
  const ask = (bearer: string, method: string, id = 7) => durable!.fetch(new Request(`https://example.test/v1/room/${'r'.repeat(22)}/mcp`, {
    method: 'POST', headers: { authorization: `Bearer ${bearer}`, 'content-type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id, method })
  }))
  // The PC, on, answers the hello once: the room keeps that.
  expect((await ask(key, 'initialize', 1)).status).toBe(200)
  expect((await ask(key, 'tools/list', 2)).status).toBe(200)
  /** Until the room has passed the PC this many requests: its wait starts only then (the key's hash is real async). */
  const askedFor = async (count: number) => { while (asked < count) await new Promise((resolve) => setImmediate(resolve)) }
  return { key, ask, stored, askedFor, asks: () => asked, gone: () => { online = false }, freeze: () => { answering = false } }
}

describe('a room whose computer is off', () => {
  it('answers a listed key’s hello from the PC’s last answer, under its own id, and still refuses a tool call', async () => {
    const made = await room()
    made.gone()
    const init = await made.ask(made.key, 'initialize', 41)
    expect(init.status).toBe(200)
    expect(await init.json()).toEqual({ jsonrpc: '2.0', id: 41, result: INIT })
    expect(await (await made.ask(made.key, 'tools/list', 42)).json()).toEqual({ jsonrpc: '2.0', id: 42, result: TOOLS })
    const called = await (await made.ask(made.key, 'tools/call', 43)).json() as { error?: { message: string } }
    expect(called.error?.message).toContain('Locust is not running')
  })

  it('answers a frozen computer’s listed key’s hello within HELLO_WAIT_MS, while a tool call waits the full MCP_ASK_MS', async () => {
    const made = await room()
    made.freeze()
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    let done = false
    const init = made.ask(made.key, 'initialize', 51).then((reply) => { done = true; return reply })
    await made.askedFor(made.asks() + 1)
    await vi.advanceTimersByTimeAsync(HELLO_WAIT_MS - 100)
    await settle()
    expect(done).toBe(false)
    await vi.advanceTimersByTimeAsync(200)
    expect(await (await init).json()).toEqual({ jsonrpc: '2.0', id: 51, result: INIT })
    let called = false
    const before = made.asks()
    const call = made.ask(made.key, 'tools/call', 52).then((reply) => { called = true; return reply })
    await made.askedFor(before + 1)
    await vi.advanceTimersByTimeAsync(HELLO_WAIT_MS + 1_000)
    await settle()
    expect(called).toBe(false)
    await vi.advanceTimersByTimeAsync(MCP_ASK_MS)
    expect(((await (await call).json()) as { error: { message: string } }).error.message).toContain('did not answer in time')
  })

  it('tells a key the PC never listed that the computer is off, with nothing kept shown to it', async () => {
    const made = await room()
    made.gone()
    const reply = await (await made.ask(randomBytes(32).toString('base64url'), 'initialize', 61)).text()
    expect(reply).toContain('Locust is not running')
    expect(reply).not.toContain('Mac mini')
  })
})
