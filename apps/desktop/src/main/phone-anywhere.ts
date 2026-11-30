import { timingSafeEqual } from 'node:crypto'
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { join } from 'node:path'

import type { PhoneAnywhereSettings } from '../shared/phone.js'
import { privateMcpFile } from './locust-mcp-host.js'
import { answerPhone, MAX_BODY, type PhoneCalls } from './phone-host.js'
import { aadOf, deviceIdOf, importPrivateKey, linkKeys, newPcKeys, open, pairingProof, pairingToken, randomText, seal, sha256, type CryptoKey, type JsonWebKey, type LinkKeys } from './relay-crypto.js'
import { replaceFile } from './replace-file.js'
import type { PhoneAlert } from './phone-alerts.js'
import { encryptPush, type PushSubscriptionKeys } from './web-push.js'
import { HOOK_ID, LETTER_ID, MAX_FRAME, NOTE_HELD, type HookLetter, type Letter, type Note, type NoteHeld } from '../../../relay/src/protocol.js'
import { DESK_PART_CHARS, deskJoiner, deskParts, isDeskAsk, type DeskAsk, type DeskPart, type DeskTell } from '../shared/desk.js'

/*
 * YOUR PHONE, FROM ANYWHERE (0.826). The phone page (0.775) reaches Locust only on the home network. This reaches it
 * from anywhere through Locust's relay (apps/relay, at app.locust.lol): this PC connects out to it and keeps one quiet
 * connection open, so nothing here listens to the internet, and a phone paired by its code asks through it. Every
 * request and answer is sealed on one side and opened on the other (relay-crypto.ts); the relay passes along what
 * it cannot read, and keeps only hashes of the tokens it lets in.
 *
 * Pairing: the code holds this PC's room, its public key and a secret. The phone shows the relay a token made from
 * the secret, and this PC a proof made from it inside its sealed hello; the relay never sees the proof, so it cannot
 * pair a phone of its own. The phone is then given a token of its own, and the code is spent.
 */
export const PHONE_ANYWHERE_FILE = 'phone-relay.json'
export const DEFAULT_RELAY = 'https://app.locust.lol'
/** How long a code may be scanned. */
export const CODE_MS = 10 * 60_000
/** A phone's request whose time is further than this from this PC's clock is refused. */
const MAX_SKEW_MS = 10 * 60_000
/** Keep-alive: the relay answers 'ping' itself; silence for longer than STALE_MS means the line is dead. */
const PING_MS = 30_000
const STALE_MS = 75_000
const COMMAND_MS = 10_000
const MAX_NAME = 40

interface SavedDevice {
  readonly id: string
  readonly name: string
  /** The device's public key, base64url. */
  readonly key: string
  readonly added: number
  readonly seen?: number
  /** The last request number taken from it: one not above it is a copy, and dropped. */
  readonly seq: number
  /** Where its alerts go, once the phone turned them on (0.827): its browser's push subscription. */
  readonly push?: PushSubscriptionKeys
  /** It may open the full window in a browser (0.830), set on this computer only. */
  readonly desk?: true
  /** Each of its browser tabs' sessions, and the last frame taken from it: one not after it is a copy, and dropped. */
  readonly deskSeen?: Readonly<Record<string, number>>
  /** It came in by signing in with GitHub (0.838), not with a code. */
  readonly via?: 'github'
}

/** A push subscription as the phone sends it: an https address and the browser's two keys. */
const pushOf = (value: unknown): PushSubscriptionKeys | undefined => {
  if (typeof value !== 'object' || value === null) return undefined
  const said = value as Record<string, unknown>
  if (typeof said.endpoint !== 'string' || !/^https:\/\/[^\s]+$/.test(said.endpoint) || said.endpoint.length > 1024) return undefined
  if (typeof said.p256dh !== 'string' || !/^[A-Za-z0-9_-]{87}$/.test(said.p256dh) || typeof said.auth !== 'string' || !/^[A-Za-z0-9_-]{22}$/.test(said.auth)) return undefined
  return { endpoint: said.endpoint, p256dh: said.p256dh, auth: said.auth }
}

interface Saved {
  readonly v: 1
  readonly relay: string
  readonly room: string
  /** This PC's token for its room on the relay. */
  readonly token: string
  readonly key: JsonWebKey
  readonly publicKey: string
  readonly devices: readonly SavedDevice[]
  /** Whether approvals and questions buzz a phone in quiet hours (0.827). */
  readonly nightApprovals?: boolean
  /** The newest notes sent (0.837), by the phone's own id for each: one the relay hands back again is never sent twice. */
  readonly notesTaken?: readonly string[]
  /**
   * TURNING OFF WITHOUT THE LINE (2026-10-26). Off was asked for and the relay has not yet said it forgot the room.
   * Only the room and its token are kept, to ask once more: the token is the one thing that can reset the room.
   */
  readonly closing?: true
  /** The GitHub account a browser may sign in as to be let in (0.838), as the relay said it was tied. */
  readonly github?: GithubAccount
}

/*
 * SIGNED IN WITH GITHUB (0.838, apps/relay/src/github.ts). The person ties this computer's room to their GitHub
 * account once, from Settings; after that a browser where they sign in to GitHub comes with a ticket the relay gave it,
 * and GitHub's token. The relay's word is not enough: this computer asks GitHub itself whose the token is, and lets the
 * browser in only for the account it is tied to, with the full window. The token is used for that one question and
 * kept nowhere.
 */
interface GithubAccount { readonly user: number; readonly login: string }
const GITHUB_TOKEN = /^[A-Za-z0-9_]{20,255}$/
const accountOf = (value: unknown): GithubAccount | undefined => {
  if (typeof value !== 'object' || value === null) return undefined
  const said = value as Record<string, unknown>
  return typeof said.user === 'number' && Number.isSafeInteger(said.user) && said.user > 0 && typeof said.login === 'string' && /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/.test(said.login)
    ? { user: said.user, login: said.login }
    : undefined
}

/** Whose a GitHub token is, by GitHub's own answer: the account's number, or undefined when it gave none. */
export async function githubUserOf(token: string, api = 'https://api.github.com'): Promise<number | undefined> {
  const answer = await fetch(`${api.replace(/\/+$/, '')}/user`, {
    headers: { authorization: `Bearer ${token}`, accept: 'application/vnd.github+json', 'user-agent': 'Locust' },
    signal: AbortSignal.timeout(10_000)
  }).catch(() => undefined)
  if (answer === undefined || !answer.ok) return undefined
  const body = await answer.json().catch(() => undefined) as Record<string, unknown> | undefined
  return typeof body?.id === 'number' && Number.isSafeInteger(body.id) && body.id > 0 ? body.id : undefined
}

/** What a computer is called where a browser chooses between them: its name, kept to plain words. */
const computerNameOf = (value: string | undefined): string => {
  const text = (value ?? '').replace(/[^\p{L}\p{N} '.,()_-]/gu, '').replace(/\s+/g, ' ').trim().slice(0, 60)
  return text === '' ? 'Computer' : text
}

/** The part of a WebSocket this uses, so a test can stand an in-memory relay in its place. */
export interface RelaySocket {
  send(text: string): void
  close(): void
  onopen: (() => void) | null
  onmessage: ((text: string) => void) | null
  onclose: (() => void) | null
}

/** A real connection: Node's own WebSocket, which Locust's Electron has. */
export function webRelaySocket(url: string): RelaySocket {
  const ws = new WebSocket(url)
  const socket: RelaySocket = { send: (text) => ws.send(text), close: () => ws.close(), onopen: null, onmessage: null, onclose: null }
  ws.addEventListener('open', () => socket.onopen?.())
  ws.addEventListener('message', (event) => { if (typeof event.data === 'string') socket.onmessage?.(event.data) })
  ws.addEventListener('close', () => socket.onclose?.())
  // An error is always followed by a close, which is where it is handled.
  ws.addEventListener('error', () => undefined)
  return socket
}

const sameText = (a: string, b: string): boolean => a.length === b.length && timingSafeEqual(Buffer.from(a), Buffer.from(b))

/** A device's name as the phone gave it, kept to plain words: it is only ever shown in Settings. */
const cleanName = (value: unknown): string => {
  const text = typeof value === 'string' ? value.replace(/[^\p{L}\p{N} '.,()-]/gu, '').replace(/\s+/g, ' ').trim().slice(0, MAX_NAME) : ''
  return text === '' ? 'Phone' : text
}

interface Request { readonly id: string; readonly seq: number; readonly t: number; readonly path: string; readonly body?: unknown }
const isRequest = (value: unknown): value is Request => {
  if (typeof value !== 'object' || value === null) return false
  const said = value as Record<string, unknown>
  return said.v === 1 && said.kind === 'req' && typeof said.id === 'string' && said.id.length > 0 && said.id.length <= 64
    && typeof said.seq === 'number' && Number.isSafeInteger(said.seq) && said.seq > 0
    && typeof said.t === 'number' && Number.isFinite(said.t)
    && typeof said.path === 'string' && said.path.startsWith('/api/') && said.path.length <= 300
    && (said.body === undefined || (typeof said.body === 'object' && said.body !== null))
}

const isDeskFrame = (value: unknown): value is { readonly v: 1; readonly kind: 'desk'; readonly s: string; readonly q: number; readonly t: number; readonly items: readonly unknown[] } => {
  if (typeof value !== 'object' || value === null) return false
  const said = value as Record<string, unknown>
  return said.v === 1 && said.kind === 'desk' && typeof said.s === 'string' && /^[A-Za-z0-9_-]{8,32}$/.test(said.s)
    && typeof said.q === 'number' && Number.isSafeInteger(said.q) && said.q > 0 && typeof said.t === 'number' && Number.isFinite(said.t)
    && Array.isArray(said.items) && said.items.length <= 200
}
const isDeskPart = (value: unknown): value is DeskPart => {
  if (typeof value !== 'object' || value === null) return false
  const said = value as Record<string, unknown>
  return said.v === 1 && said.kind === 'desk-part' && typeof said.id === 'string' && said.id.length <= 64 && typeof said.n === 'number' && typeof said.of === 'number' && typeof said.text === 'string'
}

const isLetter = (value: unknown): value is Letter => {
  if (typeof value !== 'object' || value === null) return false
  const said = value as Record<string, unknown>
  return typeof said.id === 'string' && /^\d{13}-[A-Za-z0-9_-]{8}$/.test(said.id) && typeof said.at === 'number' && (said.from === 'away' || said.from === 'pc')
    && typeof said.n === 'string' && typeof said.c === 'string'
}

/*
 * WRITTEN WHILE THIS COMPUTER WAS OFF (0.837). A phone that cannot reach this PC leaves its message at the relay as a
 * note, sealed as its requests are. When the line is back, each note is opened and sent as the phone's message would
 * have been, through the same path. One written more than NOTE_SENDS_WITHIN_MS ago is not sent unasked: it is held,
 * and the phone that wrote it asks the person. A note whose conversation is gone, or that would not send, is held too,
 * with why. A conversation still working is tried again a minute later.
 */
export const NOTE_SENDS_WITHIN_MS = 12 * 60 * 60_000
export const NOTE_CHARS = 8_000
const NOTE_RETRY_MS = 60_000
const NOTES_TAKEN_KEPT = 200
export type NoteDelivery = 'sent' | 'busy' | NoteHeld

interface WrittenNote { readonly nid: string; readonly missionId: string; readonly text: string; readonly t: number }
const isWrittenNote = (value: unknown): value is WrittenNote => {
  if (typeof value !== 'object' || value === null) return false
  const said = value as Record<string, unknown>
  return said.v === 1 && said.kind === 'note' && typeof said.nid === 'string' && /^[A-Za-z0-9_-]{16,32}$/.test(said.nid)
    && typeof said.missionId === 'string' && said.missionId.length > 0 && said.missionId.length <= 200
    && typeof said.text === 'string' && said.text.trim().length > 0 && said.text.length <= NOTE_CHARS
    && typeof said.t === 'number' && Number.isFinite(said.t)
}
const isNoteBox = (value: unknown): value is Note => {
  if (typeof value !== 'object' || value === null) return false
  const said = value as Record<string, unknown>
  return typeof said.id === 'string' && LETTER_ID.test(said.id) && typeof said.at === 'number' && Number.isFinite(said.at)
    && typeof said.device === 'string' && /^[A-Za-z0-9_-]{22}$/.test(said.device) && typeof said.n === 'string' && typeof said.c === 'string'
    && (said.held === undefined || NOTE_HELD.includes(said.held as NoteHeld))
}

/** What a phone's two kept away alerts say (0.829): who and what kind, as every alert. */
export const AWAY_FOUND_ALERT = { title: 'Scout', body: 'Scout found something on GitHub while your computer is off.', tag: 'scout-away' } as const
export const AWAY_BRIEF_ALERT = { title: 'Scout', body: 'Your morning brief is ready.', tag: 'scout-brief' } as const

export function createPhoneAnywhere(options: {
  readonly directory: string
  readonly calls: PhoneCalls
  /** Where the relay is: Locust's own, unless the person runs theirs. */
  readonly relay?: () => string
  readonly refusal?: () => string | undefined
  /** Told whenever what Settings shows may have changed. */
  readonly changed?: (settings: PhoneAnywhereSettings) => void
  readonly connect?: (url: string) => RelaySocket
  readonly now?: () => number
  readonly protectFile?: (path: string) => Promise<void>
  /** The wait before the n-th try to reconnect. */
  readonly retryMs?: (attempt: number) => number
  /** Scout's away look (0.829, scout-away.ts), which leaves its letters in this PC's room. */
  readonly away?: {
    /** What a paired phone is given to open the letters: the away key and the repository, or nothing while it is off. */
    readonly forPhone: () => Promise<{ readonly key: string; readonly repo: string } | undefined>
    /** The line to the relay is up, or a phone's alerts changed: the away look's alerts and letters are seen to. */
    readonly refresh: () => void
    /** A letter came while the line was up. */
    readonly letter: (letter: Letter) => void
  }
  /** Called links (2026-10-25), readable by this PC alone; collected separately from Scout's sealed letters. */
  readonly hooks?: { readonly refresh: () => void }
  /** Locust in a browser (0.830, desk-host.ts): a device's asks, and a device that may no longer have the window. */
  readonly desk?: {
    readonly frame: (device: string, asks: readonly DeskAsk[]) => void
    readonly forget: (device: string) => void
  }
  /** Messages a phone wrote while this PC was off (0.837): each sent as the phone's own would be. */
  readonly notes?: { readonly deliver: (missionId: string, text: string) => Promise<NoteDelivery> }
  /** Whose a GitHub token is (0.838): GitHub's own answer, unless a test or drive stands in for it. */
  readonly githubUser?: (token: string) => Promise<number | undefined>
  /** What this computer is called, where a browser signed in to GitHub chooses between computers. */
  readonly computerName?: () => string
  /**
   * Other apps from anywhere (0.841, remote-mcp.ts): an app's request the relay passed on, answered here, and the
   * relay told again whether it may take apps each time this PC connects.
   */
  readonly mcp?: {
    readonly answer: (asked: { readonly ask: string; readonly kind: 'connect' | 'token' | 'call'; readonly body: string; readonly auth?: string }) => Promise<{ readonly status: number; readonly body: string }>
    readonly sync: () => void
  }
}) {
  const file = join(options.directory, PHONE_ANYWHERE_FILE)
  const now = options.now ?? Date.now
  const connectTo = options.connect ?? webRelaySocket
  const retryMs = options.retryMs ?? ((attempt: number) => Math.min(60_000, 1_000 * 2 ** Math.max(0, attempt - 1)))

  let saved: Saved | undefined
  let privateKey: CryptoKey | undefined
  const keys = new Map<string, LinkKeys>()
  let socket: RelaySocket | undefined
  let connected = false
  let refusedByRelay = false
  const online = new Set<string>()
  /** `desk` when Open in your browser made it (0.838): the device it pairs may open the full window from the start. */
  let pairing: { readonly secret: string; readonly hash: string; readonly until: number; used: boolean; readonly desk?: true } | undefined
  let message: string | undefined
  let attempt = 0
  let retryTimer: ReturnType<typeof setTimeout> | undefined
  let pingTimer: ReturnType<typeof setInterval> | undefined
  let heard = 0
  let saveTimer: ReturnType<typeof setTimeout> | undefined
  let disposed = false
  let queue: Promise<unknown> = Promise.resolve()
  let commandId = 0
  /** A command's answer: true when done, the relay's error code when not, false when it never answered. */
  const commands = new Map<string, (ok: true | string | false) => void>()
  /** This run's own session for what it tells browsers, and its frames in order (desk.ts). */
  const deskSession = randomText(9)
  let deskSent = 0
  /** A browser's frames too long for one box, put back together per device. */
  const deskJoins = new Map<string, ReturnType<typeof deskJoiner>>()
  /** A 'letters' command's answer, by its id. */
  const pages = new Map<string, (page: { readonly items: readonly Letter[]; readonly more: boolean }) => void>()
  const hookPages = new Map<string, (page: { readonly items: readonly HookLetter[]; readonly lost: number } | undefined) => void>()
  const notePages = new Map<string, (items: readonly Note[] | undefined) => void>()
  let collecting: Promise<void> | undefined
  let collectAgain = false
  let noteTimer: ReturnType<typeof setTimeout> | undefined
  const lines = new Map<string, Promise<void>>()
  /** Work a frame started that may still write: waited for before Locust lets go. */
  const inFlight = new Set<Promise<unknown>>()
  const track = (work: Promise<unknown>): void => {
    const held = work.catch(() => undefined)
    inFlight.add(held)
    void held.then(() => inFlight.delete(held))
  }

  const codeUrl = (held: Saved, secret: string, desk?: true): string => `${held.relay}/#p=${held.room}.${held.publicKey}.${secret}${desk === true ? '.d' : ''}`
  const settings = (): PhoneAnywhereSettings => {
    const open = saved !== undefined && pairing !== undefined && !pairing.used && pairing.until > now() ? pairing : undefined
    const refusal = options.refusal?.()
    const note = saved?.closing === true ? 'Turning off...' : refusal ?? message
    return {
      enabled: saved !== undefined && saved.closing !== true,
      connected,
      ...(saved !== undefined && saved.closing !== true && open !== undefined ? { code: { url: codeUrl(saved, open.secret, open.desk), until: new Date(open.until).toISOString(), ...(open.desk === true ? { desk: true } : {}) } } : {}),
      devices: (saved?.devices ?? []).map((device) => ({
        id: device.id,
        name: device.name,
        added: new Date(device.added).toISOString(),
        ...(device.seen === undefined ? {} : { seen: new Date(device.seen).toISOString() }),
        online: online.has(device.id),
        alerts: device.push !== undefined,
        ...(device.desk === true ? { desk: true } : {}),
        ...(device.via === 'github' ? { github: true } : {})
      })),
      ...(saved?.github !== undefined && saved.closing !== true ? { github: { login: saved.github.login } } : {}),
      ...(note === undefined ? {} : { message: note }),
      ...(saved?.nightApprovals === true ? { nightApprovals: true } : {})
    }
  }
  const tell = (): void => { if (!disposed) options.changed?.(settings()) }

  /** Saves one at a time, each writing what is held when its turn comes: none after Off brings the file back. */
  let writing: Promise<void> = Promise.resolve()
  const persist = (): Promise<void> => {
    clearTimeout(saveTimer)
    saveTimer = undefined
    const next = writing.then(writeNow)
    writing = next.catch(() => undefined)
    return next
  }
  const writeNow = async (): Promise<void> => {
    const held = saved
    if (held === undefined) return
    await mkdir(options.directory, { recursive: true })
    const temp = file + '.tmp'
    await rm(temp, { force: true })
    await writeFile(temp, '', { mode: 0o600, flag: 'wx' })
    // The keys are written only once the file is the account's alone, as the phone page's key is.
    await (options.protectFile ?? privateMcpFile)(temp)
    await writeFile(temp, JSON.stringify(held), { mode: 0o600 })
    await replaceFile(temp, file)
  }
  /** Request numbers and when a device was seen change every few seconds while a phone is open: saved a moment later. */
  const persistSoon = (): void => {
    if (saveTimer !== undefined) return
    saveTimer = setTimeout(() => { void persist().catch(() => undefined) }, 2_000)
  }
  const updateDevice = (id: string, change: (device: SavedDevice) => SavedDevice): void => {
    if (saved === undefined) return
    saved = { ...saved, devices: saved.devices.map((device) => device.id === id ? change(device) : device) }
  }

  const send = (frame: Record<string, unknown>): boolean => {
    if (socket === undefined || !connected) return false
    try { socket.send(JSON.stringify(frame)); return true } catch { return false }
  }
  /** A command to the relay, answered by its 'done' (true) or its error (false). */
  const command = (frame: Record<string, unknown>): Promise<boolean> => answerOf(frame).then((answer) => answer === true)
  const answerOf = (frame: Record<string, unknown>): Promise<true | string | false> => new Promise((resolve) => {
    commandId += 1
    const id = `c${String(commandId)}`
    const timer = setTimeout(() => { commands.delete(id); resolve(false) }, COMMAND_MS)
    commands.set(id, (ok) => { clearTimeout(timer); commands.delete(id); resolve(ok) })
    if (!send({ ...frame, id })) commands.get(id)?.(false)
  })

  const openCode = (): void => {
    if (pairing !== undefined && !pairing.used && pairing.until > now()) send({ t: 'pair-open', hash: pairing.hash, until: pairing.until })
  }

  const stopSocket = (): void => {
    clearTimeout(retryTimer)
    retryTimer = undefined
    clearInterval(pingTimer)
    pingTimer = undefined
    const old = socket
    socket = undefined
    connected = false
    online.clear()
    for (const resolve of [...commands.values()]) resolve(false)
    for (const resolve of [...pages.values()]) resolve({ items: [], more: false })
    for (const resolve of [...hookPages.values()]) resolve(undefined)
    for (const resolve of [...notePages.values()]) resolve(undefined)
    clearTimeout(noteTimer)
    noteTimer = undefined
    if (old !== undefined) {
      old.onclose = null
      old.onmessage = null
      try { old.close() } catch { /* Gone already. */ }
    }
  }

  const reconnectLater = (): void => {
    if (disposed || saved === undefined || refusedByRelay || retryTimer !== undefined) return
    attempt += 1
    retryTimer = setTimeout(() => { retryTimer = undefined; connect() }, retryMs(attempt))
  }

  /** The room is gone from the relay, and this PC: its keys, its file. */
  const forgetRoom = async (): Promise<void> => {
    stopSocket()
    saved = undefined
    privateKey = undefined
    keys.clear()
    pairing = undefined
    message = undefined
    refusedByRelay = false
    clearTimeout(saveTimer)
    saveTimer = undefined
    await writing
    // Retried as the stores' moves are (replace-file.ts): an antivirus scanning the file just written holds it a
    // moment, and a file left behind would turn this back on when Locust next starts.
    try {
      await rm(file, { force: true, recursive: true, maxRetries: 20, retryDelay: 100 })
    } catch {
      message = 'Locust could not delete what paired your phones. It will try again the next time you turn this off.'
    }
  }

  /** Off, as far as it can go now: reset when the line is up and forget once the relay says so; otherwise wait for the line. */
  const letGo = async (): Promise<void> => {
    if (saved?.closing !== true) return
    if (refusedByRelay) { await forgetRoom(); return }
    if (connected && await command({ t: 'reset' })) { await forgetRoom(); return }
    // No word from the relay: the line is made again and the reset sent when it is back ('ok' above).
    if (connected) stopSocket()
    reconnectLater()
  }

  /** A device let in: the relay told its token's hash, the device told its token, and the device kept. False when the relay would not. */
  const admit = async (from: string, device: string, key: string, link: LinkKeys, entry: Pick<SavedDevice, 'name' | 'desk' | 'via'>, admitted?: () => void): Promise<boolean> => {
    const held = saved
    if (held === undefined) return false
    const token = randomText(32)
    // The relay must know the device before the phone comes back as one: allowed first, then answered.
    if (!(await command({ t: 'allow', device, hash: await sha256(token) }))) return false
    const reply = await seal(link.seal, { v: 1, kind: 'paired', device, token }, aadOf(held.room, device, 'pc-to-device'))
    send({ t: 'send', to: from, ...reply })
    admitted?.()
    if (saved === undefined) return true
    const kept: SavedDevice = { id: device, key, added: now(), seen: now(), seq: 0, ...entry }
    saved = { ...saved, devices: [...saved.devices.filter((other) => other.id !== device), kept] }
    keys.set(device, link)
    message = undefined
    await persist().catch(() => { message = 'The new phone could not be saved. It works until Locust closes.' })
    tell()
    return true
  }

  const pairingHello = async (from: string, key: string, n: string, c: string): Promise<void> => {
    const held = saved
    if (held === undefined || privateKey === undefined) return
    const device = await deviceIdOf(key)
    let link: LinkKeys
    let said: unknown
    try {
      link = await linkKeys(privateKey, key, held.room, 'pc')
      said = await open(link.open, n, c, aadOf(held.room, device, 'device-to-pc'))
    } catch { return }
    const hello = typeof said === 'object' && said !== null ? said as Record<string, unknown> : {}
    if (hello.v !== 1) return
    if (hello.kind === 'signin') { await signedIn(from, device, key, link, hello); return }
    const code = pairing
    if (code === undefined || code.used || code.until <= now()) return
    if (hello.kind !== 'pair' || typeof hello.proof !== 'string' || !sameText(hello.proof, await pairingProof(code.secret))) return
    // One code, one phone.
    code.used = true
    const done = await admit(from, device, key, link, { name: cleanName(hello.name), ...(code.desk === true ? { desk: true as const } : {}) }, () => {
      void command({ t: 'pair-close' })
      if (pairing === code) pairing = undefined
    })
    if (!done) {
      code.used = false
      message = 'Locust’s relay did not take the new phone. Make a new code and scan it again.'
      tell()
    }
  }

  /** A browser the relay let in with a GitHub ticket: in, with the full window, only when GitHub says it is this room's account. */
  const signedIn = async (from: string, device: string, key: string, link: LinkKeys, hello: Record<string, unknown>): Promise<void> => {
    const refuse = async (words: string): Promise<void> => {
      const held = saved
      if (held !== undefined) send({ t: 'send', to: from, ...(await seal(link.seal, { v: 1, kind: 'refused', message: words }, aadOf(held.room, device, 'pc-to-device'))) })
    }
    const account = saved?.github
    if (account === undefined || saved?.closing === true) { await refuse('Locust on your computer is not signed in with GitHub any more. Pair this browser with a code instead.'); return }
    if (typeof hello.github !== 'string' || !GITHUB_TOKEN.test(hello.github)) return
    const user = await (options.githubUser ?? githubUserOf)(hello.github).catch(() => undefined)
    if (user === undefined) { await refuse('Locust on your computer could not check your account with GitHub. Sign in again in a moment.'); return }
    if (user !== account.user) { await refuse(`Locust on your computer is signed in with a different GitHub account (${account.login}). Sign in as that account.`); return }
    if (!(await admit(from, device, key, link, { name: cleanName(hello.name), desk: true, via: 'github' }))) await refuse('Locust’s relay did not take this browser. Sign in with GitHub again.')
  }

  /** The account the relay says the room is tied to, kept when it changed: none when it says false. */
  const syncGithub = (value: unknown): void => {
    if (saved === undefined || saved.closing === true) return
    const account = value === false ? undefined : accountOf(value)
    if (value !== false && account === undefined) return
    if (account?.user === saved.github?.user && account?.login === saved.github?.login) return
    const { github: _was, ...rest } = saved
    saved = account === undefined ? rest : { ...rest, github: account }
    void persist().catch(() => undefined)
    tell()
  }

  const request = async (device: string, n: string, c: string): Promise<void> => {
    const held = saved
    const link = keys.get(device)
    if (held === undefined || link === undefined) return
    let said: unknown
    try { said = await open(link.open, n, c, aadOf(held.room, device, 'device-to-pc')) } catch { return }
    if (isDeskPart(said)) {
      const join = deskJoins.get(device) ?? deskJoiner()
      deskJoins.set(device, join)
      const whole = join(said)
      if (whole === undefined) return
      try { said = JSON.parse(whole) as unknown } catch { return }
    }
    if (isDeskFrame(said)) { deskFrame(device, said); return }
    if (!isRequest(said)) return
    const asked = said
    const entry = saved?.devices.find((other) => other.id === device)
    // A number already taken is a copy of a request answered before: dropped, never done twice.
    if (entry === undefined || asked.seq <= entry.seq) return
    updateDevice(device, (other) => ({ ...other, seq: asked.seq, seen: now() }))
    persistSoon()
    const answered = await (async () => {
      // An organization that turns phones off is obeyed at once, not at the next start.
      const refused = options.refusal?.()
      if (refused !== undefined) return { status: 403, data: { message: refused } }
      if (Math.abs(asked.t - now()) > MAX_SKEW_MS) return { status: 400, data: { message: 'This phone’s clock is too far from this computer’s. Check the time on both.' } }
      if (asked.body !== undefined && JSON.stringify(asked.body).length > MAX_BODY) return { status: 400, data: { message: 'That message could not be read.' } }
      // Alerts are this way's own (0.827): the phone turns them on with its push subscription, or off.
      if (asked.path === '/api/alerts' && asked.body !== undefined) {
        const off = (asked.body as Record<string, unknown>).off === true
        const push = off ? undefined : pushOf(asked.body)
        if (!off && push === undefined) return { status: 400, data: { message: 'That alert sign-up could not be read.' } }
        updateDevice(device, (other) => { const { push: _old, ...rest } = other; return push === undefined ? rest : { ...rest, push } })
        await persist().catch(() => undefined)
        tell()
        options.away?.refresh()
        return { status: 200, data: { ok: true } }
      }
      // The away look's key (0.829), for this phone to open Scout's letters while the PC is off.
      if (asked.path === '/api/away') {
        const away = await options.away?.forPhone().catch(() => undefined)
        return { status: 200, data: away === undefined ? { off: true } : { key: away.key, repo: away.repo } }
      }
      try {
        return await answerPhone(options.calls, asked.body === undefined ? 'GET' : 'POST', asked.path, asked.body) ?? { status: 404, data: { message: 'Locust does not know that request.' } }
      } catch {
        return { status: 500, data: { message: 'Locust could not do that. Nothing was sent.' } }
      }
    })()
    const box = await seal(link.seal, { v: 1, kind: 'res', id: asked.id, status: answered.status, data: answered.data }, aadOf(held.room, device, 'pc-to-device'))
    send({ t: 'send', to: device, ...box })
  }

  /*
   * A BROWSER'S FRAME (0.830). Only from a device let open the full window; only with this computer's clock near its
   * own; and only in order within its tab's session, so a frame the relay kept and sent again is dropped. Its asks go to
   * the desk host (desk-host.ts), which says which may be done.
   */
  const deskFrame = (device: string, frame: { readonly s: string; readonly q: number; readonly t: number; readonly items: readonly unknown[] }): void => {
    const entry = saved?.devices.find((other) => other.id === device)
    if (entry === undefined || options.desk === undefined) return
    if (entry.desk !== true || options.refusal?.() !== undefined) {
      const ids = frame.items.flatMap((item) => (isDeskAsk(item) ? [item.id] : []))
      void tellDesk(device, ids.map((id) => ({ kind: 'res', id, ok: false, refused: true, message: options.refusal?.() ?? 'This browser may not open Locust’s window. On your computer, turn on Full window for it in Settings › General › Your phone.' })))
      return
    }
    if (Math.abs(frame.t - now()) > MAX_SKEW_MS) return
    const last = entry.deskSeen?.[frame.s]
    if (last !== undefined && frame.q <= last) return
    // The newest sixteen sessions: a tab's, then the next tab's, and so on.
    const seen = Object.entries({ ...entry.deskSeen, [frame.s]: frame.q }).sort((a, b) => b[1] - a[1]).slice(0, 16)
    updateDevice(device, (other) => ({ ...other, deskSeen: Object.fromEntries(seen), seen: now() }))
    persistSoon()
    options.desk.frame(device, frame.items.filter(isDeskAsk))
  }

  /** What a browser is told, sealed for it alone: in one frame, or in parts when it is too long for one. */
  const tellDesk = async (device: string, items: readonly DeskTell[]): Promise<boolean> => {
    const held = saved
    const link = keys.get(device)
    if (held === undefined || link === undefined || !connected || items.length === 0) return false
    deskSent += 1
    const text = JSON.stringify({ v: 1, kind: 'desk', s: deskSession, q: deskSent, t: now(), items })
    const boxes: readonly unknown[] = text.length <= DESK_PART_CHARS ? [JSON.parse(text) as unknown] : deskParts(`${deskSession}-${String(deskSent)}`, text)
    for (const box of boxes) {
      const sealed = await seal(link.seal, box, aadOf(held.room, device, 'pc-to-device'))
      if (!send({ t: 'send', to: device, ...sealed })) return false
    }
    return true
  }

  /** Every note waiting at the relay, with its sealed box; undefined when it did not answer. */
  const waitingNotes = (): Promise<readonly Note[] | undefined> => new Promise((resolve) => {
    commandId += 1
    const id = `c${String(commandId)}`
    const timer = setTimeout(() => { notePages.delete(id); resolve(undefined) }, COMMAND_MS)
    notePages.set(id, (items) => { clearTimeout(timer); notePages.delete(id); resolve(items) })
    if (!send({ t: 'notes', id })) notePages.get(id)?.(undefined)
  })

  /** The phones' notes, each sent once or held with why. One pass at a time; a call during one runs another after. */
  const collectNotes = (): Promise<void> => {
    if (collecting !== undefined) { collectAgain = true; return collecting }
    collecting = (async () => {
      do {
        collectAgain = false
        await collectOnce()
      } while (collectAgain && connected)
    })().finally(() => { collecting = undefined })
    return collecting
  }
  const collectOnce = async (): Promise<void> => {
    const deliver = options.notes?.deliver
    if (deliver === undefined || saved === undefined || saved.closing === true || !connected || options.refusal?.() !== undefined) return
    clearTimeout(noteTimer)
    noteTimer = undefined
    const items = await waitingNotes()
    if (items === undefined) return
    const collected: string[] = []
    const held: { note: string; why: NoteHeld }[] = []
    let busy = false
    for (const item of items) {
      // Held already: it waits for the phone that wrote it.
      if (item.held !== undefined) continue
      const room = saved?.room
      const link = keys.get(item.device)
      if (room === undefined || link === undefined) continue
      let said: unknown
      try { said = await open(link.open, item.n, item.c, aadOf(room, item.device, 'device-to-pc')) } catch { said = undefined }
      if (!isWrittenNote(said)) { held.push({ note: item.id, why: 'failed' }); continue }
      // A copy of one sent before: gone from the relay, never sent again.
      if (saved?.notesTaken?.includes(said.nid) === true) { collected.push(item.id); continue }
      // Whichever clock says it is older: a phone's slow clock cannot make an old note new.
      if (now() - Math.min(item.at, said.t) > NOTE_SENDS_WITHIN_MS) { held.push({ note: item.id, why: 'old' }); continue }
      // Kept as sent before it is sent: a crash between the two never sends it twice.
      const taken = (saved?.notesTaken ?? []).concat(said.nid).slice(-NOTES_TAKEN_KEPT)
      if (saved === undefined) return
      saved = { ...saved, notesTaken: taken }
      try { await persist() } catch { saved = { ...saved, notesTaken: taken.filter((nid) => nid !== said.nid) }; continue }
      const result = await deliver(said.missionId, said.text.trim()).catch((): NoteDelivery => 'failed')
      if (result === 'sent') { collected.push(item.id); continue }
      if (saved !== undefined) {
        saved = { ...saved, notesTaken: (saved.notesTaken ?? []).filter((nid) => nid !== said.nid) }
        await persist().catch(() => undefined)
      }
      if (result === 'busy') busy = true
      else held.push({ note: item.id, why: result })
    }
    if (collected.length > 0 || held.length > 0) await command({ t: 'notes-collected', notes: collected, held })
    if (busy && connected && !disposed) noteTimer = setTimeout(() => { noteTimer = undefined; void collectNotes() }, NOTE_RETRY_MS)
  }

  const heardFrame = (text: string): void => {
    heard = now()
    if (text === 'pong') return
    let frame: Record<string, unknown>
    try { frame = JSON.parse(text) as Record<string, unknown> } catch { return }
    if (frame.t === 'ok' && frame.as === 'pc') {
      connected = true
      attempt = 0
      message = undefined
      online.clear()
      if (saved?.closing === true) {
        // The line is back: the reset that had to wait is sent now, and nothing else is told or opened on this room.
        void serial(async () => { await letGo(); return settings() }).then(tell, () => undefined)
        return
      }
      for (const device of Array.isArray(frame.devices) ? frame.devices : []) if (typeof device === 'string') online.add(device)
      // A relay that offers GitHub says which account the room is tied to; one that does not says nothing.
      if (frame.github !== undefined) syncGithub(frame.github)
      openCode()
      tell()
      options.away?.refresh()
      options.hooks?.refresh()
      options.mcp?.sync()
      track(collectNotes())
      return
    }
    // An app's request (0.841): answered, however long the person takes over a card; the relay holds the rest.
    if (frame.t === 'mcp-ask' && options.mcp !== undefined && typeof frame.ask === 'string' && /^[A-Za-z0-9_-]{16}$/.test(frame.ask)
      && (frame.kind === 'connect' || frame.kind === 'token' || frame.kind === 'call') && typeof frame.body === 'string'
      && (frame.auth === undefined || typeof frame.auth === 'string')) {
      const ask = frame.ask
      const asked = { ask, kind: frame.kind as 'connect' | 'token' | 'call', body: frame.body, ...(typeof frame.auth === 'string' ? { auth: frame.auth } : {}) }
      track(options.mcp.answer(asked).catch(() => ({ status: 500, body: JSON.stringify({ error: 'locust-failed' }) }))
        .then((answer) => { send({ t: 'mcp-answer', ask, status: answer.status, body: answer.body }) }))
      return
    }
    if (frame.t === 'notes-changed') { track(collectNotes()); return }
    if (frame.t === 'github') { syncGithub(frame.account); return }
    if (frame.t === 'notes' && typeof frame.id === 'string' && Array.isArray(frame.items)) {
      notePages.get(frame.id)?.(frame.items.filter(isNoteBox))
      return
    }
    if (frame.t === 'done' && typeof frame.id === 'string') { commands.get(frame.id)?.(true); return }
    if (frame.t === 'hook-letter') { options.hooks?.refresh(); return }
    if (frame.t === 'hook-letters' && typeof frame.id === 'string' && Array.isArray(frame.items) && Number.isSafeInteger(frame.lost) && Number(frame.lost) >= 0) {
      const items = frame.items.filter((value): value is HookLetter => {
        if (typeof value !== 'object' || value === null) return false
        const item = value as Record<string, unknown>
        return typeof item.id === 'string' && LETTER_ID.test(item.id) && typeof item.hook === 'string' && HOOK_ID.test(item.hook)
          && typeof item.at === 'number' && Number.isFinite(item.at) && typeof item.body === 'string' && Buffer.byteLength(item.body) <= MAX_FRAME
          && typeof item.contentType === 'string' && item.contentType.length <= 200
      })
      hookPages.get(frame.id)?.({ items, lost: Number(frame.lost) })
      return
    }
    if (frame.t === 'letters' && typeof frame.id === 'string' && Array.isArray(frame.items)) {
      pages.get(frame.id)?.({ items: frame.items.filter(isLetter), more: frame.more === true })
      return
    }
    if (frame.t === 'letter') {
      if (isLetter(frame.item)) options.away?.letter(frame.item)
      return
    }
    if (frame.t === 'err') {
      if (typeof frame.id === 'string' && commands.has(frame.id)) { commands.get(frame.id)?.(typeof frame.code === 'string' ? frame.code : false); return }
      if (!connected && frame.code === 'auth') {
        // Someone else's token is on this room: it is not this PC's any more. Starting over makes a new one.
        refusedByRelay = true
        message = 'Locust’s relay no longer knows this computer. Turn this off and on again, then scan the new code.'
        stopSocket()
        // A room this token cannot reset is not this PC's to close: there is nothing left to wait for.
        if (saved?.closing === true) void serial(async () => { await letGo(); return settings() }).then(tell, () => undefined)
        tell()
      }
      return
    }
    if (frame.t === 'presence' && typeof frame.device === 'string' && typeof frame.on === 'boolean') {
      if (frame.on) online.add(frame.device)
      else online.delete(frame.device)
      updateDevice(frame.device, (device) => ({ ...device, seen: now() }))
      persistSoon()
      tell()
      return
    }
    if (frame.t !== 'msg' || typeof frame.from !== 'string' || typeof frame.n !== 'string' || typeof frame.c !== 'string') return
    const { from, n, c } = frame as { from: string; n: string; c: string }
    if (from.startsWith('pairing:')) {
      if (typeof frame.k === 'string') track(pairingHello(from, frame.k, n, c))
      return
    }
    // One line per device, so its requests are taken in the order it numbered them.
    const line = (lines.get(from) ?? Promise.resolve()).then(() => request(from, n, c)).catch(() => undefined)
    lines.set(from, line)
    track(line)
    void line.then(() => { if (lines.get(from) === line) lines.delete(from) })
  }

  function connect(): void {
    const held = saved
    if (disposed || held === undefined || socket !== undefined || refusedByRelay || options.refusal?.() !== undefined) return
    const url = `${held.relay.replace(/^http/, 'ws')}/v1/room/${held.room}`
    let made: RelaySocket
    try { made = connectTo(url) } catch { reconnectLater(); return }
    socket = made
    heard = now()
    made.onopen = () => { try { made.send(JSON.stringify({ t: 'auth', as: 'pc', token: held.token })) } catch { /* The close follows. */ } }
    made.onmessage = heardFrame
    made.onclose = () => {
      if (socket !== made) return
      stopSocket()
      tell()
      reconnectLater()
    }
    clearInterval(pingTimer)
    pingTimer = setInterval(() => {
      if (socket !== made) return
      // A line that went quiet (the PC slept, the network changed) is let go and made again.
      if (now() - heard > STALE_MS) { stopSocket(); tell(); reconnectLater(); return }
      try { made.send('ping') } catch { /* The close follows. */ }
    }, PING_MS)
  }

  const start = async (held: Saved): Promise<void> => {
    privateKey = await importPrivateKey(held.key)
    keys.clear()
    for (const device of held.devices) {
      try { keys.set(device.id, await linkKeys(privateKey, device.key, held.room, 'pc')) } catch { /* A key that will not load pairs nothing. */ }
    }
    saved = held
    refusedByRelay = false
    connect()
  }

  const isSaved = (value: unknown): value is Saved => {
    if (typeof value !== 'object' || value === null) return false
    const held = value as Record<string, unknown>
    return held.v === 1 && typeof held.relay === 'string' && /^https?:\/\//.test(held.relay) && typeof held.room === 'string' && /^[A-Za-z0-9_-]{22}$/.test(held.room)
      && typeof held.token === 'string' && /^[A-Za-z0-9_-]{43}$/.test(held.token) && typeof held.key === 'object' && held.key !== null
      && typeof held.publicKey === 'string' && /^[A-Za-z0-9_-]{43}$/.test(held.publicKey) && Array.isArray(held.devices)
  }

  const serial = (work: () => Promise<PhoneAnywhereSettings>): Promise<PhoneAnywhereSettings> => {
    const task = queue.then(work)
    queue = task.catch(() => undefined)
    return task
  }

  const newCode = async (desk?: true): Promise<void> => {
    const secret = randomText(16)
    pairing = { secret, hash: await sha256(await pairingToken(secret)), until: now() + CODE_MS, used: false, ...(desk === true ? { desk } : {}) }
    openCode()
  }

  return {
    settings: async (): Promise<PhoneAnywhereSettings> => { await queue; return settings() },

    /** The room and GitHub account Settings › Your account syncs as (accounts slice 3): only once signed in with GitHub. */
    accountLink: async (): Promise<{ readonly relay: string; readonly room: string; readonly token: string; readonly user: number; readonly login: string } | undefined> => {
      await queue
      return saved === undefined || saved.closing === true || saved.github === undefined
        ? undefined
        : { relay: saved.relay, room: saved.room, token: saved.token, user: saved.github.user, login: saved.github.login }
    },

    load: () => serial(async () => {
      if (disposed || saved !== undefined) return settings()
      try {
        const held = JSON.parse(await readFile(file, 'utf8')) as unknown
        if (isSaved(held) && held.closing === true) {
          // Off was asked for and never confirmed: stays off, and asks the relay again.
          saved = held
          refusedByRelay = false
          connect()
        } else if (isSaved(held)) await start(held)
      } catch { /* Missing or unreadable stays off. */ }
      return settings()
    }),

    setEnabled: (enabled: unknown) => serial(async () => {
      if (disposed || typeof enabled !== 'boolean') return settings()
      if (enabled) {
        // Still being turned off: a new room waits until the old one is let go.
        if (options.refusal?.() !== undefined || saved?.closing === true) return settings()
        if (saved === undefined) {
          const pc = await newPcKeys()
          const held: Saved = { v: 1, relay: (options.relay?.() ?? DEFAULT_RELAY).replace(/\/+$/, ''), room: randomText(16), token: randomText(32), key: pc.privateJwk, publicKey: pc.publicKey, devices: [] }
          try {
            saved = held
            await persist()
          } catch {
            saved = undefined
            message = 'Locust could not save what pairs your phone. It is still off.'
            return settings()
          }
          await start(held)
        } else connect()
        await newCode()
        message = undefined
        return settings()
      }
      // Off unpairs every phone: the relay forgets the room, and this PC its keys. The next time it is on, it is a new room.
      for (const device of saved?.devices ?? []) options.desk?.forget(device.id)
      if (saved !== undefined && saved.closing !== true) {
        // THE ROOM'S TOKEN OUTLIVES OFF UNTIL THE RELAY CONFIRMS (2026-10-26). It is the only thing that can reset the
        // room. Deleted with the line down, nothing could close it, and called links would keep taking calls until the
        // relay's idle sweep. The phones' keys go now; the token stays, marked as being let go.
        saved = { ...saved, key: {}, devices: [], closing: true }
        privateKey = undefined
        keys.clear()
        pairing = undefined
        message = undefined
        await persist().catch(() => undefined)
      }
      // Nothing held, or a file that was never read: still removed, as it was before the room was kept to be reset.
      if (saved === undefined) await forgetRoom()
      else await letGo()
      return settings()
    }),

    /*
     * OPEN IN YOUR BROWSER (0.838). A code for this computer's own browser, opened at once: the browser it pairs goes
     * on to the full window, already let have it. Undefined when there is no line to the relay to open it on.
     */
    deskCode: async (): Promise<string | undefined> => {
      const made = await serial(async () => {
        if (disposed || saved === undefined || saved.closing === true) return settings()
        await newCode(true)
        return settings()
      })
      const held = pairing
      if (made.code?.desk !== true || held === undefined || !connected) return undefined
      // Opened at the relay before the browser comes for it.
      return (await command({ t: 'pair-open', hash: held.hash, until: held.until })) ? made.code.url : undefined
    },

    /** Where to send the person to tie this computer to their GitHub account, or undefined with why in Settings' note. */
    githubLink: async (): Promise<string | undefined> => {
      const held = saved
      if (held === undefined || held.closing === true || !connected) {
        message = 'Locust is not connected to its relay yet. Try again in a moment.'
        tell()
        return undefined
      }
      const link = randomText(32)
      const answer = await answerOf({ t: 'github-open', hash: await sha256(link), key: held.publicKey, name: computerNameOf(options.computerName?.()) })
      if (answer !== true) {
        message = answer === 'github-off' ? 'Locust’s relay does not offer signing in with GitHub yet.' : 'Locust’s relay did not answer, or does not offer signing in with GitHub yet. Try again in a moment.'
        tell()
        return undefined
      }
      message = undefined
      tell()
      return `${held.relay}/v1/github/start?room=${held.room}&link=${link}`
    },

    /** No browser signs in with GitHub any more. Browsers already let in stay paired until they are removed. */
    githubSignOut: () => serial(async () => {
      if (disposed || saved === undefined || saved.github === undefined) return settings()
      if (!(await command({ t: 'github-close' }))) {
        message = 'Locust’s relay did not answer. Signing in with GitHub is still on; try again in a moment.'
        return settings()
      }
      const { github: _gone, ...rest } = saved
      saved = rest
      message = undefined
      await persist().catch(() => undefined)
      return settings()
    }),

    /** A new code, for the next phone: the one before it stops working. */
    newCode: () => serial(async () => {
      if (disposed || saved === undefined || saved.closing === true) return settings()
      await newCode()
      return settings()
    }),

    /**
     * One buzz, to every paired phone that turned alerts on and is not open right now (an open page shows it itself).
     * Sealed here for each phone's browser; the relay only signs and posts it. A phone whose push service says its
     * subscription is gone stops being sent to.
     */
    alert: async (alert: PhoneAlert): Promise<number> => {
      const held = saved
      if (held === undefined || !connected || options.refusal?.() !== undefined) return 0
      let sent = 0
      for (const device of held.devices) {
        if (device.push === undefined || online.has(device.id)) continue
        const body = Buffer.from(await encryptPush(device.push, JSON.stringify({ title: alert.title, body: alert.body, tag: alert.tag }))).toString('base64url')
        const answer = await answerOf({ t: 'push', endpoint: device.push.endpoint, body, urgency: alert.kind === 'approval' || alert.kind === 'question' ? 'high' : 'normal' })
        if (answer === true) sent += 1
        else if (answer === 'push-gone') {
          updateDevice(device.id, (other) => { const { push: _gone, ...rest } = other; return rest })
          await persist().catch(() => undefined)
          tell()
        }
      }
      return sent
    },

    /** Where other apps reach this PC from anywhere (0.841): its room's MCP address, while From anywhere is on. */
    mcpAddress: (): string | undefined => (saved === undefined || saved.closing === true ? undefined : `${saved.relay}/v1/room/${saved.room}/mcp`),
    /** The relay takes apps for this room, or no longer: off forgets every app it registered. */
    mcpOpen: (on: boolean): Promise<boolean> => (saved === undefined || saved.closing === true ? Promise.resolve(!on) : command({ t: on ? 'mcp-open' : 'mcp-close' })),
    /** The apps' live keys, by hash (remote-mcp.ts share): the relay answers their hello while this computer is off. */
    mcpKeys: (keys: readonly { readonly h: string; readonly until: number }[]): Promise<boolean> => (saved === undefined || saved.closing === true ? Promise.resolve(false) : command({ t: 'mcp-keys', keys })),

    /** This PC's room on the relay, for Scout's away look; nothing while phones are off. */
    room: (): { readonly relay: string; readonly room: string } | undefined => (saved === undefined || saved.closing === true ? undefined : { relay: saved.relay, room: saved.room }),
    connected: (): boolean => connected,

    /** The away look's token, by its hash: the relay lets it leave letters here. */
    awayOpen: (hash: string): Promise<boolean> => (saved?.closing === true ? Promise.resolve(false) : command({ t: 'away-open', hash })),
    /** Off: the relay lets the away look go, with every letter and kept alert. */
    awayClose: (): Promise<boolean> => command({ t: 'away-close' }),
    hookOpen: (hook: string, hash: string): Promise<boolean> => (saved?.closing === true ? Promise.resolve(false) : command({ t: 'hook-open', hook, hash })),
    hookClose: (hook: string): Promise<boolean> => command({ t: 'hook-close', hook }),
    hookCollected: (hook: string, letters: readonly string[]): Promise<boolean> => command({ t: 'hook-collected', hook, letters }),
    hookLetters: (hook: string): Promise<{ readonly items: readonly HookLetter[]; readonly lost: number } | undefined> => new Promise((resolve) => {
      commandId += 1
      const id = `c${String(commandId)}`
      const timer = setTimeout(() => { hookPages.delete(id); resolve(undefined) }, COMMAND_MS)
      hookPages.set(id, (page) => { clearTimeout(timer); hookPages.delete(id); resolve(page) })
      if (!send({ t: 'hook-letters', hook, id })) hookPages.get(id)?.(undefined)
    }),

    /**
     * Each phone with alerts on gets two alerts kept at the relay, sealed here for its browser ahead of time, so an away
     * look can ring it with this PC off: something found, and the morning brief. They say who and what kind only.
     */
    keepAwayAlerts: async (): Promise<boolean> => {
      const held = saved
      if (held === undefined || !connected) return false
      const alerts = []
      for (const device of held.devices) {
        if (device.push === undefined) continue
        const sealedFor = async (said: { readonly title: string; readonly body: string; readonly tag: string }): Promise<string> => Buffer.from(await encryptPush(device.push!, JSON.stringify(said))).toString('base64url')
        alerts.push({ device: device.id, endpoint: device.push.endpoint, found: await sealedFor(AWAY_FOUND_ALERT), brief: await sealedFor(AWAY_BRIEF_ALERT) })
      }
      return command({ t: 'away-alerts', alerts })
    },

    /** A letter from this PC: what Scout told the person itself, for the next away look. */
    post: (box: { readonly n: string; readonly c: string }): Promise<boolean> => command({ t: 'post', n: box.n, c: box.c }),

    /** The letters after the last one read, a page at a time; undefined when the relay did not answer. */
    letters: (after?: string): Promise<{ readonly items: readonly Letter[]; readonly more: boolean } | undefined> => new Promise((resolve) => {
      commandId += 1
      const id = `c${String(commandId)}`
      const timer = setTimeout(() => { pages.delete(id); resolve(undefined) }, COMMAND_MS)
      pages.set(id, (page) => { clearTimeout(timer); pages.delete(id); resolve(page) })
      if (!send({ t: 'letters', ...(after === undefined ? {} : { after }), id })) { clearTimeout(timer); pages.delete(id); resolve(undefined) }
    }),

    /** Told to a browser that has the window: answers, and what the window is told (desk-host.ts). */
    tellDesk,

    /** Whether a paired device may open the full window in a browser (0.830): set here, on this computer, only. */
    setDesk: (device: unknown, on: unknown) => serial(async () => {
      if (disposed || saved === undefined || typeof device !== 'string' || typeof on !== 'boolean' || !saved.devices.some((other) => other.id === device)) return settings()
      updateDevice(device, (other) => { const { desk: _was, deskSeen: _seen, ...rest } = other; return on ? { ...rest, desk: true as const } : rest })
      await persist().catch(() => { message = 'That setting could not be saved. It lasts until Locust closes.' })
      if (!on) options.desk?.forget(device)
      tell()
      return settings()
    }),

    setNightApprovals: (on: unknown) => serial(async () => {
      if (disposed || saved === undefined || saved.closing === true || typeof on !== 'boolean') return settings()
      const { nightApprovals: _was, ...rest } = saved
      saved = on ? { ...rest, nightApprovals: true } : rest
      await persist().catch(() => { message = 'That setting could not be saved. It lasts until Locust closes.' })
      return settings()
    }),

    remove: (device: unknown) => serial(async () => {
      if (disposed || saved === undefined || typeof device !== 'string' || !saved.devices.some((other) => other.id === device)) return settings()
      saved = { ...saved, devices: saved.devices.filter((other) => other.id !== device) }
      keys.delete(device)
      online.delete(device)
      options.desk?.forget(device)
      await persist().catch(() => undefined)
      // Without the relay's word the phone still has no key this PC will answer: it is removed here either way.
      if (connected) await command({ t: 'remove', device })
      return settings()
    }),

    dispose: async (): Promise<void> => {
      disposed = true
      await queue.catch(() => undefined)
      // No new frames, then what the last ones started, then what is still to be saved.
      stopSocket()
      await Promise.all([...inFlight])
      if (saveTimer !== undefined) await persist().catch(() => undefined)
    }
  }
}
