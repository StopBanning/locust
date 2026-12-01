import { createHash, randomBytes, timingSafeEqual } from 'node:crypto'
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { dirname } from 'node:path'

import type { RemoteMcpApp, RemoteMcpAsking, RemoteMcpState } from '../shared/remote-mcp.js'
import { mcpText, type McpToolResult } from './locust-mcp-host.js'
import { replaceFile } from './replace-file.js'

/**
 * OTHER APPS, FROM ANYWHERE (0.841). Claude on the web, Claude Duet, and any app that takes a remote MCP server, use
 * the person's Locust team at an address on Locust's relay (apps/relay/src/mcp.ts). The relay passes each request
 * here; this computer decides every one of them:
 *
 *   - An app signs in the way MCP asks (OAuth 2.1 with PKCE). Its sign-in becomes a card in Locust's window naming it,
 *     where it sends the person back to, and six digits the sign-in page shows too. Only Allow there makes a code.
 *   - The code, and the keys the app trades it for, are made here and kept here as hashes. The relay passes keys on
 *     and never holds one: it cannot let an app in. A key lasts thirty days; the app renews it with its refresh key,
 *     which lasts ninety days of not being used, and is replaced each time. The one it replaced still renews for ten minutes or until
 *     the app uses what it got, so a renewal whose answer was lost on the way (a frozen Locust, the relay's wait run out)
 *     does not cost the app its sign-in.
 *   - The tools are exactly what an app on this computer gets (locust-mcp-tools.ts, resources/locust-mcp-bridge.mjs):
 *     Ask mode unless the person turned on each teammate's own mode, and every approval card answered only in Locust.
 *   - Remove takes one app's keys away at once. Turning this off takes every app's.
 */

export const REMOTE_MCP_FILE = 'remote-mcp.json'
/**
 * An access key's life: renewed by the app with its refresh key, while this computer is on. Thirty days, not one
 * (30 Nov 2026): every renewal that met a closed or frozen Locust cost the person a fresh sign-in, and a key is
 * checked here on every call, so Remove still takes it away at once.
 */
export const ACCESS_MS = 30 * 24 * 60 * 60_000
export const REFRESH_MS = 90 * 24 * 60 * 60_000
/** How long the person has to answer the card, and a code to be traded once allowed. */
export const ASKING_MS = 5 * 60_000
export const CODE_MS = 5 * 60_000
/** How long the refresh key a renewal replaced still renews: a retry after a lost answer comes within minutes. */
export const BEFORE_MS = 10 * 60_000
/** Apps connected at once: the one used longest ago goes, past this. */
export const MAX_APPS = 10
/** The longest answer sent back through the relay; a tool's answer past it is said to be too long. */
export const MAX_ANSWER_CHARS = 240 * 1024
const PROTOCOLS = ['2025-06-18', '2025-03-26', '2024-11-05'] as const

const schema = (properties: Record<string, unknown> = {}, required: readonly string[] = []) => ({ type: 'object', properties, required, additionalProperties: false })
const name = { type: 'string', minLength: 1, maxLength: 200 }
const message = { type: 'string', minLength: 1, maxLength: 8000 }
const effort = { type: 'string', minLength: 1, maxLength: 40 }
const flag = { type: 'boolean' }
const mode = { type: 'string', enum: ['ask', 'plan', 'accept-edits', 'approve-each', 'auto'] }
const folder = { type: 'string', minLength: 1, maxLength: 1000 }
const READ_ONLY = { readOnlyHint: true }
/**
 * The tools, as the bridge an app on this computer runs lists them (resources/locust-mcp-bridge.mjs): word for word,
 * which a test checks, so an app is never told something different from anywhere.
 */
export const REMOTE_MCP_TOOLS = [
  { name: 'list_teammates', description: 'List Locust teammates: id, name, role, the folder Locust has open (every turn works there; the person changes it in Locust), runtime, model, whether busy, and runs_in: the mode a turn started from here would use. Read only.', inputSchema: schema(), annotations: READ_ONLY },
  { name: 'start_conversation', description: 'Ask a Locust teammate by name or id, or start a conversation with no teammate on an AI agent you name as runtime, from list_models with no teammate, as the person can in Locust\'s window. Ask mode (read only), unless the person has turned on "Use each teammate\'s own mode" in Locust; then the mode the teammate is set to there, or the mode you name: ask, plan, accept-edits, approve-each or auto (Auto only if Locust\'s Settings allow it). With that switch on you may also name a folder, a full path: one Locust knows, a folder inside one, or a worktree of one of their repositories; the turn works there instead of the open folder, and the conversation stays there. Any approval is answered by the person in Locust\'s window, never from here. Optionally a model and effort for this turn alone, from list_models; left out, the teammate\'s own, or with no teammate the account\'s default model. read_only true runs it in Ask whatever else is named. The reply says the mode and folder used. No automatic teammate handoffs. Shares remain visible in Locust. API/account usage and Locust monthly limits apply. Returns a conversation id; use read_reply to poll.', inputSchema: schema({ teammate: name, runtime: effort, message, model: name, effort, read_only: flag, mode, folder }, ['message']) },
  { name: 'send_message', description: 'Continue a conversation started by this server, or, while the person lets apps see their conversations, any of theirs, a teammate\'s or one with no teammate, with no automatic teammate handoffs: in the conversation\'s own mode and folder, unless you name others as start_conversation takes them. Optionally a model, effort and read_only for this turn, as start_conversation takes them. While it is working, the message is given to its running turn, which sees it at its next step without stopping (status steered), where its AI agent can take one; otherwise it waits and goes as the next turn once this one finishes (status queued, with its place in line). Give message_id, an id of your own, so a retried call is the same message, steered or queued once.', inputSchema: schema({ conversation_id: name, message, model: name, effort, read_only: flag, mode, folder, message_id: name }, ['conversation_id', 'message']) },
  { name: 'read_reply', description: 'Read the newest finished answer, current activity while still working (including a wait for the person to approve an action in Locust), or Locust\'s own failure words. An answer that asks the person to choose also gives the question and its numbered options, for answer_question. Optionally wait_seconds, up to 20, to wait for the turn to finish first. Read only.', inputSchema: schema({ conversation_id: name, wait_seconds: { type: 'integer', minimum: 0, maximum: 20 } }, ['conversation_id']), annotations: READ_ONLY },
  { name: 'answer_question', description: 'Answer the question a finished turn asked with choices (its card in Locust), by the option\'s number or label from read_reply: the next turn is sent exactly what pressing that option in Locust sends, in the conversation\'s own mode and folder. Approvals of an action are never answered from here.', inputSchema: schema({ conversation_id: name, choice: { oneOf: [{ type: 'integer', minimum: 1, maximum: 4 }, { type: 'string', minLength: 1, maxLength: 90 }] } }, ['conversation_id', 'choice']) },
  { name: 'stop_turn', description: 'Stop a turn started from here that is still working, by its conversation id. What it already changed stays, and the person can undo it in Locust. Never stops a turn the person started, unless they let apps see their conversations.', inputSchema: schema({ conversation_id: name }, ['conversation_id']) },
  { name: 'list_conversations', description: 'List the recent conversations in the folder Locust has open, the person\'s own too, newest first: id, teammate, title, who started it, AI agent, model, and state, including a turn stopped because its plan ran out or because Locust closed while it worked, which carry_on can pick up. Only while the person has turned on "Let apps see your conversations" in Locust. Read only.', inputSchema: schema(), annotations: READ_ONLY },
  { name: 'carry_on', description: 'Carry a conversation whose turn stopped because its plan ran out, or its provider failed first, on to another AI agent and model from list_models, as that turn\'s card in Locust does: the new turn is told what was already done. A turn Locust closed under while it worked is carried on too, on its own agent or another. A finished turn moves to another agent with a message for its next turn; a message also follows the carry-on words of a stopped turn. It runs in the stopped turn\'s own mode, and only an Ask turn unless the person has turned on "Use each teammate\'s own mode" in Locust.', inputSchema: schema({ conversation_id: name, runtime: name, model: name, message }, ['conversation_id', 'runtime']) },
  { name: 'read_usage', description: 'What Locust last read of each AI agent\'s usage: how much of each window is used and when it resets, from that agent\'s newest run here and dated by it, and which agents are at their limit now. Read only.', inputSchema: schema(), annotations: READ_ONLY },
  { name: 'set_teammate_model', description: 'Set the model, and optionally the effort, a teammate runs on from now on, from list_models: its agent, account and mode stay. Only while the person has turned on both "Let apps see your conversations" and "Use each teammate\'s own mode" in Locust.', inputSchema: schema({ teammate: name, model: name, effort: effort }, ['teammate', 'model']) },
  { name: 'list_models', description: 'List the models a teammate\'s AI agent offers in this Locust, with the efforts each takes, and the model and effort it runs on now. With no teammate, every AI agent this Locust can run and its models, for carry_on. Read only.', inputSchema: schema({ teammate: name }), annotations: READ_ONLY },
  { name: 'list_background_runs', description: 'List Claude turns running in the background. Read only; never starts or stops them.', inputSchema: schema(), annotations: READ_ONLY },
  { name: 'list_routines', description: 'List Locust routines (saved multi-step workflows): each step\'s teammate and mode, the inputs a run asks for, whether it changes files, and whether run_routine can start it from here. Read only.', inputSchema: schema(), annotations: READ_ONLY },
  { name: 'run_routine', description: 'Run a Locust routine by id or name, with values for its inputs. A routine that changes files runs only if the person has turned on "Use each teammate\'s own mode" in Locust; any approval is answered by the person in Locust\'s window, never from here. A routine that asks for a folder runs only from Locust. API/account usage and Locust monthly limits apply. Returns the routine id; poll routine_status.', inputSchema: schema({ routine: name, values: { type: 'object', additionalProperties: { type: 'string', maxLength: 4000 }, maxProperties: 12 } }, ['routine']) },
  { name: 'routine_status', description: 'The step a routine started by run_routine is on, a wait for the person in Locust, or, once it ends, its last answer. Read only.', inputSchema: schema({ routine: name }, ['routine']), annotations: READ_ONLY }
] as const

/** What the relay passes on: an app's request, and what the PC sends back. */
export interface RemoteMcpAsk { readonly ask: string; readonly kind: 'connect' | 'token' | 'call'; readonly body: string; readonly auth?: string }
export interface RemoteMcpReply { readonly status: number; readonly body: string }

interface Grant {
  readonly id: string
  readonly name: string
  readonly clientId: string
  readonly host: string
  readonly added: number
  readonly used?: number
  readonly access: string
  readonly accessUntil: number
  readonly refresh: string
  readonly refreshUntil: number
  /** The refresh key this one replaced, by hash: it still renews until the app uses what it was given, or BEFORE_MS. */
  readonly before?: string
  readonly beforeUntil?: number
}
interface Saved { readonly v: 1; readonly enabled: boolean; readonly grants: readonly Grant[] }
interface Code { readonly hash: string; readonly clientId: string; readonly redirect: string; readonly challenge: string; readonly name: string; readonly host: string; readonly until: number }
interface Asking extends RemoteMcpAsking { readonly clientId: string; readonly redirect: string; readonly challenge: string; readonly settle: (allowed: boolean) => void }

const hashOf = (text: string): string => createHash('sha256').update(text, 'utf8').digest('base64url')
const sameHash = (one: string, other: string): boolean => one.length === other.length && timingSafeEqual(Buffer.from(one), Buffer.from(other))
const reply = (status: number, body: unknown): RemoteMcpReply => ({ status, body: JSON.stringify(body) })
const oauthError = (error: string, words: string): RemoteMcpReply => reply(400, { error, error_description: words })
const VERIFIER = /^[A-Za-z0-9._~-]{43,128}$/
const KEY = /^[A-Za-z0-9_-]{43}$/

/** Where an app sends the person back, as the card names it: the host, never a whole address. */
export function hostOf(redirect: string): string {
  try {
    const url = new URL(redirect)
    return url.protocol === 'http:' ? 'an app on the computer it was started on' : url.host
  } catch { return 'an address it did not make clear' }
}

/** What an app is told of the computer it reached: the person's name for it, and which kind it is. */
const onComputer = (computer: string): string =>
  `This is Locust on ${computer}. Its teammates work in folders on that computer only. When the person has Locust on more ` +
  'than one computer, each is a connector of its own: use the one on the computer they name, and say which one you used.'

/** The computer's name as its owner knows it: the host name without its network domain, and Mac, Windows or Linux. */
export function computerLabel(host: string, platform: string): string {
  const name = host.replace(/\.(local|lan|home|localdomain)$/i, '').replace(/[^A-Za-z0-9 ._'-]/g, '').trim().slice(0, 60)
  const kind = platform === 'darwin' ? 'Mac' : platform === 'win32' ? 'Windows' : platform === 'linux' ? 'Linux' : undefined
  if (name.length === 0) return kind === undefined ? 'this computer' : `this ${kind}`
  return kind === undefined ? name : `${name} (${kind})`
}

export function createRemoteMcp(options: {
  readonly file: string
  /** Locust's tool calls, as an app on this computer makes them. */
  readonly call: (name: string, args: unknown) => Promise<McpToolResult>
  /** Where apps connect, while From anywhere is on: undefined otherwise. */
  readonly address: () => string | undefined
  /** The relay is told it may take apps, or no longer. */
  readonly open: (on: boolean) => Promise<boolean>
  /**
   * The relay is told the apps' live keys, by hash, with when each runs out (30 Nov 2026): it answers an app's hello for
   * these only while this computer is off, so Remove, a renewal or Off ends that at once.
   */
  readonly share?: (keys: readonly { readonly h: string; readonly until: number }[]) => Promise<unknown>
  readonly refusal?: () => string | undefined
  /** Told whenever what Settings and the card show changed. */
  readonly changed?: (state: RemoteMcpState) => void
  /** An app asks to connect: said where the person may be, besides the card. */
  readonly asked?: (name: string) => void
  readonly now?: () => number
  readonly version?: string
  /** Which computer this is, as an app is told it (computerLabel): with Locust on two computers, each is a connector of its own. */
  readonly computer?: () => string | undefined
}) {
  const now = options.now ?? Date.now
  let saved: Saved = { v: 1, enabled: false, grants: [] }
  let message: string | undefined
  const codes: Code[] = []
  const asking = new Map<string, Asking>()
  let writing: Promise<void> = Promise.resolve()
  let usedTimer: ReturnType<typeof setTimeout> | undefined

  const persist = (): Promise<void> => {
    const next = writing.then(async () => {
      await mkdir(dirname(options.file), { recursive: true })
      await writeFile(`${options.file}.tmp`, JSON.stringify(saved), 'utf8')
      await replaceFile(`${options.file}.tmp`, options.file)
    })
    writing = next.catch(() => undefined)
    return next
  }
  const state = (): RemoteMcpState => {
    const address = options.address()
    const shown = [...asking.values()].filter((one) => one.until > now())
    return {
      enabled: saved.enabled,
      ...(saved.enabled && address !== undefined ? { address } : {}),
      apps: saved.grants.map((grant): RemoteMcpApp => ({ id: grant.id, name: grant.name, host: grant.host, added: new Date(grant.added).toISOString(), ...(grant.used === undefined ? {} : { used: new Date(grant.used).toISOString() }) })),
      asking: shown.map(({ request, name: shownName, host, match, until }) => ({ request, name: shownName, host, match, until })),
      ...(message === undefined ? {} : { message })
    }
  }
  const tell = (): void => { options.changed?.(state()) }

  /** A card the person answers: Allow makes a code the app trades for keys; Deny, or no answer, makes none. */
  const connect = async (body: string): Promise<RemoteMcpReply> => {
    let asked: Record<string, unknown>
    try { asked = JSON.parse(body) as Record<string, unknown> } catch { return reply(400, { error: 'bad-ask' }) }
    const clientId = typeof asked.client_id === 'string' ? asked.client_id : ''
    const redirect = typeof asked.redirect === 'string' ? asked.redirect : ''
    const challenge = typeof asked.challenge === 'string' ? asked.challenge : ''
    const match = typeof asked.match === 'string' && /^\d{6}$/.test(asked.match) ? asked.match : ''
    const shownName = typeof asked.client === 'string' && asked.client.trim().length > 0 ? asked.client.slice(0, 80) : 'An app'
    if (!saved.enabled || options.refusal?.() !== undefined || clientId === '' || redirect === '' || !/^[A-Za-z0-9_-]{43}$/.test(challenge) || match === '') return reply(403, { error: 'denied' })
    const request = randomBytes(12).toString('base64url')
    const allowed = await new Promise<boolean>((settle) => {
      const until = now() + ASKING_MS
      const timer = setTimeout(() => { asking.delete(request); settle(false); tell() }, ASKING_MS)
      asking.set(request, { request, name: shownName, host: hostOf(redirect), match, until, clientId, redirect, challenge,
        settle: (yes) => { clearTimeout(timer); asking.delete(request); settle(yes); tell() } })
      tell()
      options.asked?.(shownName)
    })
    if (!allowed || !saved.enabled) return reply(403, { error: 'denied' })
    const code = randomBytes(32).toString('base64url')
    codes.push({ hash: hashOf(code), clientId, redirect, challenge, name: shownName, host: hostOf(redirect), until: now() + CODE_MS })
    return reply(200, { code })
  }

  /** The relay's list of live keys: told after every change, and on every line to it (sync). */
  const shareKeys = async (): Promise<void> => {
    const at = now()
    await options.share?.(saved.enabled ? saved.grants.filter((grant) => grant.accessUntil > at).map((grant) => ({ h: grant.access, until: grant.accessUntil })) : [])?.catch(() => undefined)
  }

  const keys = async (grant: Omit<Grant, 'access' | 'accessUntil' | 'refresh' | 'refreshUntil' | 'before' | 'beforeUntil'> & { readonly before?: string; readonly beforeUntil?: number }): Promise<RemoteMcpReply> => {
    const access = randomBytes(32).toString('base64url')
    const refresh = randomBytes(32).toString('base64url')
    const made: Grant = { ...grant, access: hashOf(access), accessUntil: now() + ACCESS_MS, refresh: hashOf(refresh), refreshUntil: now() + REFRESH_MS }
    const others = saved.grants.filter((one) => one.id !== grant.id)
    // Past MAX_APPS, the app used longest ago goes.
    const kept = [...others].sort((one, other) => (other.used ?? other.added) - (one.used ?? one.added)).slice(0, MAX_APPS - 1)
    saved = { ...saved, grants: [...saved.grants.filter((one) => kept.includes(one)), made] }
    await persist()
    tell()
    void shareKeys()
    return reply(200, { access_token: access, token_type: 'Bearer', expires_in: Math.floor(ACCESS_MS / 1000), refresh_token: refresh, scope: 'locust' })
  }

  /** RFC 6749 with PKCE: a code for keys, once; or a refresh key for new keys, the old ones gone. */
  const token = async (body: string): Promise<RemoteMcpReply> => {
    if (!saved.enabled || options.refusal?.() !== undefined) return oauthError('invalid_grant', 'This Locust no longer takes apps from anywhere.')
    let fields: URLSearchParams
    try {
      fields = body.trimStart().startsWith('{') ? new URLSearchParams(Object.entries(JSON.parse(body) as Record<string, string>).map(([key, value]): [string, string] => [key, String(value)])) : new URLSearchParams(body)
    } catch { return oauthError('invalid_request', 'The request could not be read.') }
    const grantType = fields.get('grant_type')
    if (grantType === 'authorization_code') {
      const code = fields.get('code') ?? ''
      const presented = hashOf(code)
      const at = codes.findIndex((one) => sameHash(one.hash, presented))
      if (at < 0) return oauthError('invalid_grant', 'That code is not one this Locust made, or it was used already.')
      // Good once, right or wrong: a code tried is gone.
      const found = codes.splice(at, 1)[0]!
      const verifier = fields.get('code_verifier') ?? ''
      if (found.until <= now()) return oauthError('invalid_grant', 'That code ran out. Connect again from the app.')
      if (fields.get('client_id') !== found.clientId || (fields.get('redirect_uri') ?? found.redirect) !== found.redirect) return oauthError('invalid_grant', 'That code was made for another app.')
      if (!VERIFIER.test(verifier) || !sameHash(createHash('sha256').update(verifier, 'ascii').digest('base64url'), found.challenge)) return oauthError('invalid_grant', 'The app could not prove it started this sign-in.')
      return keys({ id: randomBytes(9).toString('base64url'), name: found.name, clientId: found.clientId, host: found.host, added: now() })
    }
    if (grantType === 'refresh_token') {
      const presented = hashOf(fields.get('refresh_token') ?? '')
      // The current key, or the one it replaced while the app has not yet used what replaced it (an answer lost on the way).
      const grant = saved.grants.find((one) => sameHash(one.refresh, presented)) ?? saved.grants.find((one) => one.before !== undefined && (one.beforeUntil ?? 0) > now() && sameHash(one.before, presented))
      if (grant === undefined || grant.refreshUntil <= now()) return oauthError('invalid_grant', 'That refresh key is not one this Locust holds. Connect again from the app.')
      if (fields.get('client_id') !== null && fields.get('client_id') !== grant.clientId) return oauthError('invalid_grant', 'That refresh key was made for another app.')
      const { access: _a, accessUntil: _b, refresh: _c, refreshUntil: _d, before: _e, beforeUntil: _f, ...rest } = grant
      // A renewal with the replaced key keeps that key's first deadline: retrying never stretches it.
      const again = grant.before !== undefined && sameHash(grant.before, presented)
      return keys({ ...rest, used: now(), before: presented, beforeUntil: again ? grant.beforeUntil : now() + BEFORE_MS })
    }
    return reply(400, { error: 'unsupported_grant_type' })
  }

  /** The app's last use, kept at most once a minute: a call is not a disk write. */
  const noteUse = (grant: Grant): void => {
    const at = now()
    // The app has what the last renewal gave it: the refresh key that renewal replaced renews nothing any more.
    saved = { ...saved, grants: saved.grants.map((one) => (one.id === grant.id ? (({ before: _gone, beforeUntil: _until, ...kept }) => ({ ...kept, used: at }))(one) : one)) }
    if (usedTimer !== undefined) return
    usedTimer = setTimeout(() => { usedTimer = undefined; void persist().catch(() => undefined); tell() }, 60_000)
    usedTimer.unref?.()
  }

  const rpc = (id: unknown, result: unknown): RemoteMcpReply => {
    const text = JSON.stringify({ jsonrpc: '2.0', id, result })
    if (text.length <= MAX_ANSWER_CHARS) return { status: 200, body: text }
    return reply(200, { jsonrpc: '2.0', id, result: mcpText('That answer is too long to send through Locust’s relay. Read it in Locust.', true) })
  }
  const rpcError = (id: unknown, code: number, words: string): RemoteMcpReply => reply(200, { jsonrpc: '2.0', id: id ?? null, error: { code, message: words } })

  /** One MCP request, with the key it came with. JSON-RPC, one at a time, answered as JSON. */
  const call = async (auth: string | undefined, body: string): Promise<RemoteMcpReply> => {
    const presented = auth !== undefined && KEY.test(auth) ? hashOf(auth) : undefined
    const grant = presented === undefined ? undefined : saved.grants.find((one) => sameHash(one.access, presented))
    if (!saved.enabled || options.refusal?.() !== undefined || grant === undefined || grant.accessUntil <= now()) return reply(401, { error: 'invalid_token' })
    let request: Record<string, unknown>
    try {
      const value: unknown = JSON.parse(body)
      if (typeof value !== 'object' || value === null || Array.isArray(value)) return rpcError(null, -32600, 'Send one JSON-RPC request at a time.')
      request = value as Record<string, unknown>
    } catch { return rpcError(null, -32700, 'The request is not JSON.') }
    noteUse(grant)
    const method = request.method
    if (request.jsonrpc !== '2.0' || typeof method !== 'string') return rpcError(request.id, -32600, 'Invalid request.')
    // A notification is answered with nothing.
    if (request.id === undefined) return { status: 202, body: '' }
    const params = typeof request.params === 'object' && request.params !== null ? request.params as Record<string, unknown> : {}
    if (method === 'initialize') {
      const asked = PROTOCOLS.find((one) => one === params.protocolVersion)
      const computer = options.computer?.()
      return rpc(request.id, {
        protocolVersion: asked ?? PROTOCOLS[0],
        capabilities: { tools: {} },
        serverInfo: { name: 'locust', version: options.version ?? '1', ...(computer === undefined ? {} : { title: `Locust on ${computer}` }) },
        ...(computer === undefined ? {} : { instructions: onComputer(computer) })
      })
    }
    if (method === 'ping') return rpc(request.id, {})
    if (method === 'tools/list') {
      // Every Locust's tools have one name and one description: an app with two connected (a Mac and a Windows PC)
      // could not tell them apart, and called the one it met first (22 Nov, a person with both). Each tool says its computer.
      const computer = options.computer?.()
      return rpc(request.id, { tools: computer === undefined ? REMOTE_MCP_TOOLS : REMOTE_MCP_TOOLS.map((tool) => ({ ...tool, description: `${tool.description} (Locust on ${computer}.)` })) })
    }
    if (method === 'tools/call') {
      const tool = REMOTE_MCP_TOOLS.find((one) => one.name === params.name)
      if (tool === undefined) return rpcError(request.id, -32602, 'Unknown Locust tool.')
      const result = await options.call(tool.name, params.arguments ?? {}).catch(() => mcpText('Locust could not complete that request. Nothing was retried.', true))
      return rpc(request.id, result)
    }
    return rpcError(request.id, -32601, 'Method not found.')
  }

  return {
    async load(): Promise<RemoteMcpState> {
      try {
        const read = JSON.parse(await readFile(options.file, 'utf8')) as Partial<Saved>
        const grants = Array.isArray(read.grants) ? read.grants.filter((grant): grant is Grant => typeof grant === 'object' && grant !== null && typeof (grant as Grant).access === 'string' && typeof (grant as Grant).refresh === 'string') : []
        saved = { v: 1, enabled: read.enabled === true && options.refusal?.() === undefined, grants: grants.filter((grant) => grant.refreshUntil > now()) }
      } catch { /* Never turned on: off. */ }
      return state()
    },
    settings: (): RemoteMcpState => state(),
    /** The relay is told again, as the PC connects: it answers apps only while this says so. */
    sync: async (): Promise<void> => { await options.open(saved.enabled).catch(() => false); await shareKeys() },
    async setEnabled(next: unknown): Promise<RemoteMcpState> {
      message = undefined
      if (typeof next !== 'boolean') return state()
      if (next) {
        const refused = options.refusal?.()
        if (refused !== undefined) { message = refused; return state() }
        if (options.address() === undefined) { message = 'Turn on From anywhere under Your phone first: apps reach Locust through the same relay.'; return state() }
        if (!(await options.open(true))) { message = 'The relay could not be reached. Nothing was turned on; try again in a moment.'; return state() }
        saved = { ...saved, enabled: true }
      } else {
        // Off takes every app's keys away, here and at the relay.
        for (const one of asking.values()) one.settle(false)
        codes.length = 0
        saved = { v: 1, enabled: false, grants: [] }
        await options.open(false).catch(() => false)
      }
      await persist().catch(() => { message = 'The setting could not be saved. It may change back when Locust restarts.' })
      if (saved.enabled) await shareKeys()
      tell()
      return state()
    },
    async remove(id: unknown): Promise<RemoteMcpState> {
      saved = { ...saved, grants: saved.grants.filter((grant) => grant.id !== id) }
      await persist().catch(() => undefined)
      // The relay stops answering this app's hello too, even if the computer is off from now on.
      await shareKeys()
      tell()
      return state()
    },
    /** The person's answer to a card. */
    answerSignIn(request: unknown, allow: unknown): RemoteMcpState {
      const one = typeof request === 'string' ? asking.get(request) : undefined
      if (one !== undefined && typeof allow === 'boolean') one.settle(allow && saved.enabled)
      return state()
    },
    /** An app's request the relay passed on. */
    async answer(asked: RemoteMcpAsk): Promise<RemoteMcpReply> {
      if (asked.kind === 'connect') return connect(asked.body)
      if (asked.kind === 'token') return token(asked.body)
      return call(asked.auth, asked.body)
    },
    dispose(): void {
      clearTimeout(usedTimer)
      for (const one of asking.values()) one.settle(false)
    }
  }
}
