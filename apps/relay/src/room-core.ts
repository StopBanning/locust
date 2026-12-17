import { mcpRoom } from './mcp.js'
import { isPushEndpoint, parseAwayPost, parseClientFrame, GITHUB_LOGIN, HOOK_BODY_CHARS, LETTERS_AT_ONCE, MAX_FRAME, MAX_NOTES, ROOM_ID, TOKEN, type Address, type AwayAlert, type ClientFrame, type ErrorCode, type HookLetter, type Letter, type LetterFrom, type Note, type NoteHeld, type RelayFrame } from './protocol.js'

/**
 * ONE PC'S ROOM (0.826). The room holds the connections of one PC, the devices paired with it and, while the PC
 * shows a code, phones being paired. It lets in a PC that has its token, a device the PC paired, and a phone with an
 * open code's token; it passes sealed messages between them and says who is connected. It cannot read a message.
 *
 * Written against RoomHost, not Cloudflare's objects, so the rules are tested where they are written (room.ts is
 * the Durable Object that hands it real connections and storage). Between messages the room's object may be put to
 * sleep and woken again, so nothing lives in memory here: what a connection is lives on the connection, and the
 * rest in storage. Called links (2026-10-25) leave readable letters for the PC, separate from the sealed phone traffic.
 */

/** What a connection is, kept on the connection itself. */
export type Attachment =
  | { readonly as: 'new'; readonly at: number }
  | { readonly as: 'pc'; readonly at: number; readonly rate: Rate }
  | { readonly as: 'device'; readonly device: string; readonly at: number; readonly rate: Rate }
  | { readonly as: 'pairing'; readonly tag: string; readonly at: number; readonly sent: boolean; readonly rate: Rate }

export interface Rate { readonly start: number; readonly count: number }

export interface Peer {
  readonly attachment: Attachment
  attach(next: Attachment): void
  send(frame: RelayFrame): void
  close(code: number, reason: string): void
}

export interface RoomStore {
  get<T>(key: string): Promise<T | undefined>
  put(key: string, value: unknown): Promise<void>
  delete(keys: readonly string[]): Promise<void>
  deleteAll(): Promise<void>
}

export interface RoomHost {
  readonly store: RoomStore
  /** Every connection the room holds now; one closing may still be among them. */
  peers(): readonly Peer[]
  now(): number
  setAlarm(at: number): Promise<void>
  /** `bytes` random bytes, base64url. */
  random(bytes: number): string
  /** SHA-256 of the text's UTF-8 bytes, base64url. */
  sha256(text: string): Promise<string>
  /**
   * Posts one sealed alert to a phone's push service, signed as this relay (vapid.ts): the push service's answer, or
   * undefined when this relay has no key to sign with. Never called for an address that is not a push service's.
   */
  push?(endpoint: string, body: string, urgency: 'normal' | 'high'): Promise<number | undefined>
  /**
   * Signing in with GitHub (0.838), on a relay that offers it: forgets that an account opens this room, when the room
   * lets the account go or is deleted. Without it, the room refuses to be tied to an account.
   */
  readonly github?: { forget(user: number, room: string): Promise<void> }
  /** The PC answered an app's request this room's object holds open (0.841, mcp.ts); room.ts sends it back. */
  answered?(ask: string, status: number, body: string): void
}

/** How long a new connection has to say who it is. */
export const AUTH_WITHIN_MS = 10_000
/** How long a phone being paired may stay connected. */
export const PAIRING_SOCKET_MS = 120_000
/** The longest a code stays open, whatever the PC asks. */
export const MAX_PAIRING_MS = 15 * 60_000
/** Right or wrong, the most tries one code gets. */
export const MAX_PAIRING_TRIES = 10
/** The most devices one PC pairs. */
export const MAX_DEVICES = 20
/**
 * Frames one connection may send in RATE_WINDOW_MS; past that it is told to slow down and the frame is dropped. A
 * device's, and since Locust in a browser (0.830) the PC's own is higher: it tells a browser that has the window
 * what its window is told, as a turn streams, a few times a second.
 */
export const RATE_LIMIT = 120
export const PC_RATE_LIMIT = 600
export const RATE_WINDOW_MS = 10_000
/** A room whose PC has been away this long is deleted, devices and all. */
export const IDLE_ROOM_MS = 180 * 24 * 60 * 60_000

/** How long a letter is kept for a PC or phone that has not come for it, and how many at most. */
export const LETTER_KEPT_MS = 7 * 24 * 60 * 60_000
export const MAX_LETTERS = 200
/** An away look comes every hour or two: more than this an hour is something else, and is refused. */
export const AWAY_POSTS_PER_HOUR = 12
/** Sixty calls an hour lets integrations burst, without one leaked link spending a plan in a tight loop. */
export const HOOK_POSTS_PER_HOUR = 60
/**
 * Wrong passwords one room turns away an hour before it answers 429 instead of 404. The link's password is random, so a
 * guess is never the worry; the worry is someone who once held it and keeps calling. Sixty is one a minute: a caller
 * left on a replaced password for a while is not locked out of learning so, and a right password is never counted.
 */
export const HOOK_MISSES_PER_HOUR = 60
/** As many hooks as routines; a room cannot grow an unbounded hash table. */
export const MAX_HOOKS = 64
/** The most times a day the away looks ring the phones, whatever they ask. */
export const AWAY_PUSHES_PER_DAY = 5
/** How long the person has to sign in to GitHub once the PC sent them there (0.838). */
export const GITHUB_LINK_MS = 10 * 60_000
/** A browser signed in with GitHub has this long to use its ticket, once. */
export const TICKET_MS = 10 * 60_000
/** The most tickets waiting at once, and handed out in an hour, for one room. */
export const MAX_TICKETS = 5
export const TICKETS_PER_HOUR = 20
const HOUR_MS = 60 * 60_000
const DAY_MS = 24 * HOUR_MS

/** The close codes a client acts on. */
export const CLOSE = { replaced: 4001, removed: 4003, reset: 4004, refused: 4401, timeout: 4408 } as const

interface DeviceEntry { readonly hash: string; readonly added: number }
interface LetterEntry { readonly id: string; readonly at: number; readonly from: LetterFrom | 'hook'; readonly hook?: string }
interface Hook { readonly hash: string; readonly posts: readonly number[]; readonly lost: number }
interface NoteEntry { readonly id: string; readonly at: number; readonly device: string; readonly held?: NoteHeld }
interface Away {
  /** SHA-256 of the away look's token. */
  readonly hash: string
  readonly since: number
  /** When it last posted, and last rang the phones: counted against the hour's and the day's limits. */
  readonly posts: readonly number[]
  readonly pushes: readonly number[]
}
interface Meta {
  /** SHA-256 of the PC's token. */
  readonly owner: string
  readonly created: number
  /** When the PC last connected or left. */
  readonly seen: number
  readonly devices: Readonly<Record<string, DeviceEntry>>
  readonly pairing?: { readonly hash: string; readonly until: number; readonly tries: number }
  readonly away?: Away
  readonly hooks?: Readonly<Record<string, Hook>>
  /** The letters kept, oldest first; each one's box is stored under its own key. */
  readonly letters?: readonly LetterEntry[]
  /** Phones' notes waiting for the PC (0.837), oldest first; each one's box under its own key. */
  readonly notes?: readonly NoteEntry[]
  /** While the PC has sent the person to GitHub (0.838): the link's hash, until when, and what a ticket will carry. */
  readonly githubLink?: { readonly hash: string; readonly until: number; readonly key: string; readonly name: string }
  /** The GitHub account this room is tied to, what a browser signing in as it is given, and the room's own id. */
  readonly github?: { readonly user: number; readonly login: string; readonly key: string; readonly name: string; readonly room: string; readonly since: number }
  /** Tickets handed to browsers signed in as that account: each good once, until it runs out. */
  readonly tickets?: readonly { readonly hash: string; readonly until: number }[]
  /** When tickets were handed out, for the hour's limit. */
  readonly ticketed?: readonly number[]
}
const META = 'meta'
const AWAY_ALERTS = 'away-alerts'
const letterKey = (id: string): string => `letter:${id}`
const noteKey = (id: string): string => `note:${id}`
/** Cloudflare values are capped at 128 KiB; 16K UTF-16 characters fit even when JSON must escape every character. */
const HOOK_PART_CHARS = 16 * 1024
type StoredHookLetter = Omit<HookLetter, 'body'> & { readonly parts: number }

/** What the away look is answered over HTTP: a status, and a few words of JSON. */
export interface AwayAnswer { readonly status: number; readonly body: Readonly<Record<string, unknown>> }

/** Two hashes compared without stopping at the first difference. */
function same(a: string, b: string): boolean {
  if (a.length !== b.length) return false
  let diff = 0
  for (let i = 0; i < a.length; i += 1) diff |= a.charCodeAt(i) ^ b.charCodeAt(i)
  return diff === 0
}

/** The name a connection is written to by: the PC, a device's id, or a phone being paired. */
export const addressOf = (attachment: Attachment): Address | undefined =>
  attachment.as === 'pc' ? 'pc' : attachment.as === 'device' ? attachment.device : attachment.as === 'pairing' ? `pairing:${attachment.tag}` : undefined

type Command = Extract<ClientFrame, { readonly t: 'allow' | 'remove' | 'pair-open' | 'pair-close' | 'reset' | 'push' | 'away-open' | 'away-close' | 'away-alerts' | 'post' | 'hook-open' | 'hook-close' | 'hook-collected' | 'hook-letters' | 'notes-collected' | 'github-open' | 'github-close' | 'mcp-open' | 'mcp-close' | 'mcp-keys' }>

export function roomCore(host: RoomHost) {
  const meta = (): Promise<Meta | undefined> => host.store.get<Meta>(META)
  const save = (next: Meta): Promise<void> => host.store.put(META, next)
  const pcBesides = (peer?: Peer): Peer | undefined => host.peers().find((other) => other !== peer && other.attachment.as === 'pc')
  /** Other apps from anywhere (0.841, mcp.ts): its own storage key, and the PC that answers them. */
  const mcp = mcpRoom({ ...host, exists: async () => (await meta()) !== undefined, pc: () => pcBesides() })
  const err = (peer: Peer, code: ErrorCode, id?: string): void => peer.send({ t: 'err', code, ...(id === undefined ? {} : { id }) })
  /** The account no longer opens this room: gone from the relay's list of rooms for it. */
  const forgetAccount = async (held: Meta | undefined): Promise<void> => {
    if (held?.github !== undefined) await host.github?.forget(held.github.user, held.github.room).catch(() => undefined)
  }
  /** What the PC is told of its account, by a relay that offers GitHub: the account, or false. */
  const accountOf = (held: Meta | undefined): { readonly github?: { readonly user: number; readonly login: string } | false } =>
    host.github === undefined ? {} : { github: held?.github === undefined ? false : { user: held.github.user, login: held.github.login } }
  const refuse = (peer: Peer, code: ErrorCode): void => { err(peer, code); peer.close(CLOSE.refused, code) }
  const forgetLetters = async (letters: readonly LetterEntry[]): Promise<void> => {
    for (const letter of letters) {
      const key = letterKey(letter.id)
      const box = letter.hook === undefined ? undefined : await host.store.get<HookLetter | StoredHookLetter>(key)
      const parts = box !== undefined && 'parts' in box ? Array.from({ length: box.parts }, (_, at) => `${key}:${String(at)}`) : []
      await host.store.delete([key, ...parts])
    }
  }
  /**
   * WRONG PASSWORDS ARE COUNTED IN MEMORY (2026-10-26). A miss writes nothing: a stored count would make every wrong
   * call cost a storage write. A room that sleeps forgets them, and one that is being called does not sleep. At most
   * HOOK_MISSES_PER_HOUR times are kept, so the list cannot grow.
   */
  const misses: number[] = []
  /** The link a password opens, or the answer for one that opens none. A password is checked before any body is read. */
  const openHook = async (secret: string): Promise<{ readonly held: Meta; readonly id: string; readonly hook: Hook } | AwayAnswer> => {
    // AN UNKNOWN ROOM COSTS THE SAME AS A KNOWN ONE (2026-10-25). The password is hashed before the room is read, and a room with no hooks still runs one compare, so the 404 is not the cheaper path. The body stays not-found.
    const hash = await host.sha256(secret)
    const held = await meta()
    const hooks = Object.entries(held?.hooks ?? {})
    if (hooks.length === 0) void same(hash, hash)
    const match = hooks.find(([, hook]) => same(hook.hash, hash))
    if (held !== undefined && TOKEN.test(secret) && match !== undefined) return { held, id: match[0], hook: match[1] }
    const now = host.now()
    while (misses.length > 0 && now - misses[0]! >= HOUR_MS) misses.shift()
    if (misses.length >= HOOK_MISSES_PER_HOUR) return { status: 429, body: { error: 'too-fast' } }
    misses.push(now)
    return { status: 404, body: { error: 'not-found' } }
  }
  const keepHookLetter = async (letter: HookLetter): Promise<void> => {
    const key = letterKey(letter.id)
    if (letter.body.length <= HOOK_PART_CHARS) { await host.store.put(key, letter); return }
    const { body, ...header } = letter
    const parts = Math.ceil(body.length / HOOK_PART_CHARS)
    for (let at = 0; at < parts; at += 1) await host.store.put(`${key}:${String(at)}`, body.slice(at * HOOK_PART_CHARS, (at + 1) * HOOK_PART_CHARS))
    await host.store.put(key, { ...header, parts } satisfies StoredHookLetter)
  }
  const readHookLetter = async (id: string): Promise<HookLetter | undefined> => {
    const key = letterKey(id)
    const box = await host.store.get<HookLetter | StoredHookLetter>(key)
    if (box === undefined) return undefined
    // Only the brief's bounded excerpt leaves storage; even escaped binary data fits comfortably in a socket frame.
    const body = 'body' in box ? box.body : await host.store.get<string>(`${key}:0`)
    if (body === undefined) return undefined
    return { id: box.id, at: box.at, hook: box.hook, contentType: box.contentType, body: body.slice(0, HOOK_BODY_CHARS + 1) }
  }

  /** One alarm, at the soonest thing the room must do on its own. `leaving` is a connection closing now. */
  const schedule = async (leaving?: Peer): Promise<void> => {
    const now = host.now()
    const times: number[] = []
    for (const peer of host.peers()) {
      if (peer === leaving) continue
      if (peer.attachment.as === 'new') times.push(peer.attachment.at + AUTH_WITHIN_MS)
      if (peer.attachment.as === 'pairing') times.push(peer.attachment.at + PAIRING_SOCKET_MS)
    }
    const held = await meta()
    if (held?.pairing !== undefined) times.push(held.pairing.until)
    if (held?.githubLink !== undefined) times.push(held.githubLink.until)
    for (const ticket of held?.tickets ?? []) times.push(ticket.until)
    if (held !== undefined && pcBesides(leaving) === undefined) times.push(held.seen + IDLE_ROOM_MS)
    const oldest = held?.letters?.[0]
    if (oldest !== undefined) times.push(oldest.at + LETTER_KEPT_MS)
    const oldestNote = held?.notes?.[0]
    if (oldestNote !== undefined) times.push(oldestNote.at + LETTER_KEPT_MS)
    if (times.length > 0) await host.setAlarm(Math.max(now + 1_000, Math.min(...times)))
  }

  /** The letters still kept: none older than a week, and only the newest MAX_LETTERS. */
  const kept = (letters: readonly LetterEntry[], now: number): { readonly stay: readonly LetterEntry[]; readonly gone: readonly LetterEntry[] } => {
    const fresh = letters.filter((letter) => now - letter.at < LETTER_KEPT_MS)
    const stay = fresh.slice(-MAX_LETTERS)
    return { stay, gone: letters.filter((letter) => !stay.includes(letter)) }
  }

  /** Expired or displaced calls leave a count, never a body, for the routine's history on return. */
  const prune = async (held: Meta): Promise<Meta> => {
    const { stay, gone } = kept(held.letters ?? [], host.now())
    if (gone.length === 0) return held
    const hooks = { ...held.hooks }
    for (const letter of gone) {
      const hook = letter.hook === undefined ? undefined : hooks[letter.hook]
      if (hook !== undefined) hooks[letter.hook!] = { ...hook, lost: hook.lost + 1 }
    }
    await forgetLetters(gone)
    const next = { ...held, hooks, letters: stay }
    await save(next)
    return next
  }

  /** A letter left for the PC and its phones: stored, then handed at once to whoever of them is connected. */
  const leave = async (held: Meta, from: LetterFrom, n: string, c: string, poster?: Peer): Promise<Letter> => {
    const now = host.now()
    const letter: Letter = { id: `${String(now).padStart(13, '0')}-${host.random(6)}`, at: now, from, n, c }
    await host.store.put(letterKey(letter.id), letter)
    const next = { ...held, letters: [...(held.letters ?? []), { id: letter.id, at: now, from }] }
    await save(next)
    await prune(next)
    for (const other of host.peers()) if (other !== poster && (other.attachment.as === 'pc' || other.attachment.as === 'device')) other.send({ t: 'letter', item: letter })
    await schedule()
    return letter
  }

  /** The letters a PC catching up asks for (after the last it read), or the newest few a phone shows. */
  const letters = async (peer: Peer, frame: Extract<ClientFrame, { readonly t: 'letters' }>): Promise<void> => {
    const at = peer.attachment
    if (at.as !== 'pc' && at.as !== 'device') { err(peer, 'not-owner', frame.id); return }
    const held = await meta()
    const index = (held === undefined ? [] : (await prune(held)).letters ?? []).filter((letter) => letter.from !== 'hook')
    const after = frame.after
    const rest = frame.newest !== undefined ? index.slice(-frame.newest) : after === undefined ? index : index.filter((letter) => letter.id > after)
    const chosen = rest.slice(0, LETTERS_AT_ONCE)
    const items = (await Promise.all(chosen.map((letter) => host.store.get<Letter>(letterKey(letter.id))))).filter((item): item is Letter => item !== undefined)
    peer.send({ t: 'letters', items, more: rest.length > chosen.length, ...(frame.id === undefined ? {} : { id: frame.id }) })
  }

  /** The notes still kept: none older than a week, and none from a phone no longer paired. Saved when that changed. */
  const pruneNotes = async (held: Meta): Promise<Meta> => {
    const now = host.now()
    const notes = held.notes ?? []
    const stay = notes.filter((note) => now - note.at < LETTER_KEPT_MS && held.devices[note.device] !== undefined)
    if (stay.length === notes.length) return held
    await host.store.delete(notes.filter((note) => !stay.includes(note)).map((note) => noteKey(note.id)))
    const next = { ...held, notes: stay }
    await save(next)
    return next
  }
  /** Each phone of this room that is connected now, told its notes changed. */
  const tellPhones = (): void => {
    for (const other of host.peers()) if (other.attachment.as === 'device') other.send({ t: 'notes-changed' })
  }

  /*
   * A PHONE'S NOTES (0.837). Only a paired phone leaves one, and only it takes its own back. The PC reads them all, with
   * their sealed boxes; a phone reads only its own, without: it keeps its own words. At most MAX_NOTES wait at once.
   */
  const notes = async (peer: Peer, frame: Extract<ClientFrame, { readonly t: 'note' | 'unnote' | 'notes' }>): Promise<void> => {
    const at = peer.attachment
    const id = frame.id === undefined ? {} : { id: frame.id }
    if (at.as !== 'device' && !(at.as === 'pc' && frame.t === 'notes')) { err(peer, 'not-owner', frame.id); return }
    const found = await meta()
    if (found === undefined) { err(peer, 'room', frame.id); return }
    const held = await pruneNotes(found)
    const kept = held.notes ?? []
    if (frame.t === 'notes') {
      if (at.as === 'device') {
        peer.send({ t: 'my-notes', items: kept.filter((note) => note.device === at.device).map((note) => ({ id: note.id, at: note.at, ...(note.held === undefined ? {} : { held: note.held }) })), ...id })
        return
      }
      const boxes = await Promise.all(kept.map(async (note) => {
        const box = await host.store.get<Note>(noteKey(note.id))
        return box === undefined ? undefined : { ...box, ...(note.held === undefined ? {} : { held: note.held }) }
      }))
      peer.send({ t: 'notes', items: boxes.filter((box): box is Note => box !== undefined), ...id })
      return
    }
    if (at.as !== 'device') return
    if (frame.t === 'unnote') {
      const mine = kept.find((note) => note.id === frame.note && note.device === at.device)
      if (mine === undefined) { err(peer, 'note-gone', frame.id); return }
      await host.store.delete([noteKey(mine.id)])
      await save({ ...held, notes: kept.filter((note) => note !== mine) })
      peer.send({ t: 'unnoted', note: mine.id, ...id })
      await schedule()
      return
    }
    if (kept.length >= MAX_NOTES) { err(peer, 'full', frame.id); return }
    const now = host.now()
    const note: Note = { id: `${String(now).padStart(13, '0')}-${host.random(6)}`, at: now, device: at.device, n: frame.n, c: frame.c }
    await host.store.put(noteKey(note.id), note)
    await save({ ...held, notes: [...kept, { id: note.id, at: now, device: at.device }] })
    peer.send({ t: 'noted', note: note.id, ...id })
    pcBesides()?.send({ t: 'notes-changed' })
    await schedule()
  }

  /** Each connection's frames are counted; one that sends too many is told so and the rest are dropped. */
  const within = (peer: Peer): boolean => {
    const at = peer.attachment
    if (at.as === 'new') return true
    const now = host.now()
    const rate: Rate = now - at.rate.start >= RATE_WINDOW_MS ? { start: now, count: 1 } : { start: at.rate.start, count: at.rate.count + 1 }
    peer.attach({ ...at, rate })
    return rate.count <= (at.as === 'pc' ? PC_RATE_LIMIT : RATE_LIMIT)
  }

  const auth = async (peer: Peer, frame: Extract<ClientFrame, { readonly t: 'auth' }>): Promise<void> => {
    const now = host.now()
    const rate = { start: now, count: 0 }
    const held = await meta()
    if (frame.as === 'pc') {
      const hash = await host.sha256(frame.token)
      // The first PC to come with a token makes the room: its id is 16 random bytes nobody else has.
      if (held === undefined) await save({ owner: hash, created: now, seen: now, devices: {} })
      else if (!same(held.owner, hash)) { refuse(peer, 'auth'); return }
      else await save({ ...held, seen: now })
      // One PC at a time: a second connection with the token is the same PC come back, and the old one is let go.
      for (const other of host.peers()) if (other !== peer && other.attachment.as === 'pc') other.close(CLOSE.replaced, 'replaced')
      peer.attach({ as: 'pc', at: now, rate })
      const online = [...new Set(host.peers().flatMap((other) => other.attachment.as === 'device' ? [other.attachment.device] : []))]
      peer.send({ t: 'ok', as: 'pc', devices: online, ...accountOf(await meta()) })
      for (const other of host.peers()) if (other.attachment.as === 'device' || other.attachment.as === 'pairing') other.send({ t: 'presence', pc: true })
      await schedule()
      return
    }
    if (held === undefined) { refuse(peer, 'room'); return }
    if (frame.as === 'device') {
      const entry = held.devices[frame.device]
      if (entry === undefined || !same(entry.hash, await host.sha256(frame.token))) { refuse(peer, 'auth'); return }
      peer.attach({ as: 'device', device: frame.device, at: now, rate })
      const pc = pcBesides(peer)
      peer.send({ t: 'ok', as: 'device', pc: pc !== undefined })
      pc?.send({ t: 'presence', device: frame.device, on: true })
      return
    }
    // A BROWSER SIGNED IN WITH GITHUB (0.838) comes with a ticket instead of a code's token: good once, then gone. It is
    // let in as a phone being paired is, and the PC checks the account with GitHub before it pairs it.
    const presented = await host.sha256(frame.token)
    const ticket = (held.tickets ?? []).find((one) => one.until > now && same(one.hash, presented))
    if (ticket !== undefined && held.github !== undefined) {
      await save({ ...held, tickets: (held.tickets ?? []).filter((one) => one !== ticket) })
      peer.attach({ as: 'pairing', tag: host.random(9), at: now, sent: false, rate })
      peer.send({ t: 'ok', as: 'pairing', pc: pcBesides(peer) !== undefined })
      await schedule()
      return
    }
    // A phone with the code's token. Every try counts, right or wrong, so a code cannot be guessed at.
    const window = held.pairing
    if (window === undefined || window.until <= now || window.tries >= MAX_PAIRING_TRIES) { refuse(peer, 'pairing-closed'); return }
    await save({ ...held, pairing: { ...window, tries: window.tries + 1 } })
    if (!same(window.hash, presented)) { refuse(peer, 'auth'); return }
    peer.attach({ as: 'pairing', tag: host.random(9), at: now, sent: false, rate })
    peer.send({ t: 'ok', as: 'pairing', pc: pcBesides(peer) !== undefined })
    await schedule()
  }

  const send = (peer: Peer, frame: Extract<ClientFrame, { readonly t: 'send' }>): void => {
    const at = peer.attachment
    const from = addressOf(at)
    if (from === undefined) return
    // A phone being paired says one thing, to the PC, with its public key; nobody else sends a key.
    if (at.as === 'pairing' ? frame.to !== 'pc' || at.sent || frame.k === undefined : frame.k !== undefined) { err(peer, 'bad-frame'); return }
    // A device talks to its PC only; the PC to anyone but itself.
    if ((at.as === 'device' && frame.to !== 'pc') || (at.as === 'pc' && frame.to === 'pc')) { err(peer, 'bad-frame'); return }
    const targets = host.peers().filter((other) => other !== peer && addressOf(other.attachment) === frame.to)
    if (targets.length === 0) { err(peer, frame.to === 'pc' ? 'pc-offline' : 'peer-offline'); return }
    if (at.as === 'pairing') peer.attach({ ...at, sent: true })
    for (const target of targets) target.send({ t: 'msg', from, n: frame.n, c: frame.c, ...(frame.k === undefined ? {} : { k: frame.k }) })
  }

  const command = async (peer: Peer, frame: Command): Promise<void> => {
    if (peer.attachment.as !== 'pc') { err(peer, 'not-owner', frame.id); return }
    const held = await meta()
    if (held === undefined) { err(peer, 'room', frame.id); return }
    const done = (): void => { if (frame.t !== 'hook-letters') peer.send({ t: 'done', of: frame.t, ...(frame.id === undefined ? {} : { id: frame.id }) }) }
    const now = host.now()
    switch (frame.t) {
      case 'hook-open': {
        if (held.hooks?.[frame.hook] === undefined && Object.keys(held.hooks ?? {}).length >= MAX_HOOKS) { err(peer, 'full', frame.id); return }
        const old = held.hooks?.[frame.hook]
        await save({ ...held, hooks: { ...held.hooks, [frame.hook]: { posts: old?.posts ?? [], lost: old?.lost ?? 0, hash: frame.hash } } })
        done()
        return
      }
      case 'hook-close': {
        const { [frame.hook]: _gone, ...hooks } = held.hooks ?? {}
        const gone = (held.letters ?? []).filter((letter) => letter.hook === frame.hook)
        await forgetLetters(gone)
        await save({ ...held, hooks, letters: (held.letters ?? []).filter((letter) => letter.hook !== frame.hook) })
        done()
        return
      }
      case 'hook-collected': {
        const gone = (held.letters ?? []).filter((letter) => letter.hook === frame.hook && frame.letters.includes(letter.id))
        await forgetLetters(gone)
        await save({ ...held, letters: (held.letters ?? []).filter((letter) => !gone.includes(letter)) })
        done()
        return
      }
      case 'notes-collected': {
        // Sent: gone from here. Held: kept, with why, for the phone that wrote it to decide.
        const kept = held.notes ?? []
        const gone = kept.filter((note) => frame.notes.includes(note.id))
        await host.store.delete(gone.map((note) => noteKey(note.id)))
        const why = new Map(frame.held.map((item) => [item.note, item.why]))
        await save({ ...held, notes: kept.filter((note) => !gone.includes(note)).map((note) => why.has(note.id) ? { ...note, held: why.get(note.id)! } : note) })
        done()
        tellPhones()
        await schedule()
        return
      }
      case 'hook-letters': {
        const fresh = await prune(held)
        const chosen = (fresh.letters ?? []).filter((letter) => letter.hook === frame.hook).slice(0, 10)
        const items = (await Promise.all(chosen.map((letter) => readHookLetter(letter.id)))).filter((item): item is HookLetter => item !== undefined)
        peer.send({ t: 'hook-letters', items, lost: fresh.hooks?.[frame.hook]?.lost ?? 0, ...(frame.id === undefined ? {} : { id: frame.id }) })
        return
      }
      case 'allow': {
        if (held.devices[frame.device] === undefined && Object.keys(held.devices).length >= MAX_DEVICES) { err(peer, 'full', frame.id); return }
        await save({ ...held, devices: { ...held.devices, [frame.device]: { hash: frame.hash, added: now } } })
        done()
        return
      }
      case 'remove': {
        const { [frame.device]: _gone, ...devices } = held.devices
        // A phone removed takes back every note it left.
        const its = (held.notes ?? []).filter((note) => note.device === frame.device)
        if (its.length > 0) await host.store.delete(its.map((note) => noteKey(note.id)))
        await save({ ...held, devices, notes: (held.notes ?? []).filter((note) => note.device !== frame.device) })
        // A phone removed is rung no more by the away looks either.
        const alerts = await host.store.get<readonly AwayAlert[]>(AWAY_ALERTS)
        if (alerts?.some((alert) => alert.device === frame.device)) await host.store.put(AWAY_ALERTS, alerts.filter((alert) => alert.device !== frame.device))
        for (const other of host.peers()) {
          if (other.attachment.as === 'device' && other.attachment.device === frame.device) {
            other.send({ t: 'removed' })
            other.close(CLOSE.removed, 'removed')
          }
        }
        done()
        return
      }
      case 'pair-open': {
        const until = Math.min(frame.until, now + MAX_PAIRING_MS)
        if (until <= now) { err(peer, 'bad-frame', frame.id); return }
        await save({ ...held, pairing: { hash: frame.hash, until, tries: 0 } })
        done()
        await schedule()
        return
      }
      case 'pair-close': {
        const { pairing: _closed, ...rest } = held
        await save(rest)
        done()
        return
      }
      case 'push': {
        // An alert for one of this PC's phones, sealed for that phone's browser: the relay signs and posts, and reads
        // nothing. Only to a push service's address, so the relay is never a way to reach anywhere else.
        if (!isPushEndpoint(frame.endpoint)) { err(peer, 'bad-frame', frame.id); return }
        if (host.push === undefined) { err(peer, 'push-off', frame.id); return }
        const status = await host.push(frame.endpoint, frame.body, frame.urgency).catch(() => 0)
        if (status === undefined) { err(peer, 'push-off', frame.id); return }
        if (status === 404 || status === 410) { err(peer, 'push-gone', frame.id); return }
        if (status < 200 || status >= 300) { err(peer, 'push-failed', frame.id); return }
        done()
        return
      }
      case 'away-open': {
        // A new token for the away look: the one before it stops working. Its counts carry on, so a new token is no
        // way around the day's limit.
        await save({ ...held, away: { posts: [], pushes: [], ...held.away, hash: frame.hash, since: now } })
        done()
        return
      }
      case 'away-close': {
        // Off: the away look is let go, and every letter and kept alert with it.
        const { away: _off, ...rest } = held
        const gone = (held.letters ?? []).filter((letter) => letter.from !== 'hook')
        if (gone.length > 0) await host.store.delete(gone.map((letter) => letterKey(letter.id)))
        await host.store.delete([AWAY_ALERTS])
        await save({ ...rest, letters: (held.letters ?? []).filter((letter) => letter.from === 'hook') })
        done()
        return
      }
      case 'away-alerts': {
        // Only for phones this PC paired.
        await host.store.put(AWAY_ALERTS, frame.alerts.filter((alert) => held.devices[alert.device] !== undefined))
        done()
        return
      }
      case 'post': {
        // What the PC told the person itself, so the away look that follows does not tell it again.
        await leave(held, 'pc', frame.n, frame.c, peer)
        done()
        return
      }
      case 'github-open': {
        if (host.github === undefined) { err(peer, 'github-off', frame.id); return }
        await save({ ...held, githubLink: { hash: frame.hash, until: now + GITHUB_LINK_MS, key: frame.key, name: frame.name } })
        done()
        await schedule()
        return
      }
      case 'github-close': {
        // Let go: no browser signs in with it any more, and tickets not yet used stop working.
        const { github: _account, githubLink: _link, tickets: _tickets, ...rest } = held
        await forgetAccount(held)
        await save(rest)
        done()
        return
      }
      case 'mcp-open': {
        await mcp.open()
        done()
        return
      }
      case 'mcp-close': {
        await mcp.close()
        done()
        return
      }
      case 'mcp-keys': {
        await mcp.keys(frame.keys)
        done()
        return
      }
      case 'reset': {
        await forgetAccount(held)
        await host.store.deleteAll()
        for (const other of host.peers()) if (other !== peer) other.close(CLOSE.reset, 'reset')
        done()
        return
      }
    }
  }

  return {
    /** A called link's password, before any of its body is read (2026-10-26): nothing when it opens a link, else the answer to give. */
    async hookGate(secret: string): Promise<AwayAnswer | undefined> {
      const opened = await openHook(secret)
      return 'status' in opened ? opened : undefined
    },
    /** A called link (2026-10-25): accepted into storage, without waiting for a PC or an agent. */
    async hook(request: { readonly method: string; readonly secret: string; readonly body: string; readonly contentType: string }): Promise<AwayAnswer> {
      if (request.method !== 'POST') return { status: 405, body: { error: 'method' } }
      const opened = await openHook(request.secret)
      if ('status' in opened) return opened
      if (new TextEncoder().encode(request.body).length > MAX_FRAME) return { status: 413, body: { error: 'too-big' } }
      const { held, id, hook } = opened
      const now = host.now()
      const posts = hook.posts.filter((at) => now - at < HOUR_MS)
      if (posts.length >= HOOK_POSTS_PER_HOUR) return { status: 429, body: { error: 'too-fast' } }
      const letter: HookLetter = { id: `${String(now).padStart(13, '0')}-${host.random(6)}`, at: now, hook: id, body: request.body, contentType: request.contentType.slice(0, 200) }
      await keepHookLetter(letter)
      const next: Meta = { ...held, hooks: { ...held.hooks, [id]: { ...hook, posts: [...posts, now] } }, letters: [...(held.letters ?? []), { id: letter.id, at: now, from: 'hook', hook: id }] }
      await save(next)
      await prune(next)
      pcBesides()?.send({ t: 'hook-letter', hook: id })
      await schedule()
      return { status: 202, body: { accepted: true } }
    },
    /**
     * THE PERSON SIGNED IN TO GITHUB FROM THIS PC (0.838). The Worker has GitHub's word for the account; the link the
     * PC sent them with says which room. Tied, the PC is told, and the answer says what the account's list of rooms keeps.
     */
    async githubLinked(request: { readonly room: string; readonly link: string; readonly user: number; readonly login: string }): Promise<AwayAnswer> {
      const held = await meta()
      const link = held?.githubLink
      if (held === undefined || host.github === undefined || !ROOM_ID.test(request.room) || !TOKEN.test(request.link) || !GITHUB_LOGIN.test(request.login)) return { status: 404, body: { error: 'room' } }
      if (link === undefined || link.until <= host.now() || !same(link.hash, await host.sha256(request.link))) return { status: 410, body: { error: 'link-gone' } }
      // Another account before it no longer opens this room.
      if (held.github !== undefined && held.github.user !== request.user) await forgetAccount(held)
      const { githubLink: _used, tickets: _old, ...rest } = held
      const github = { user: request.user, login: request.login, key: link.key, name: link.name, room: request.room, since: host.now() }
      await save({ ...rest, github })
      pcBesides()?.send({ t: 'github', account: { user: github.user, login: github.login } })
      return { status: 200, body: { key: github.key, name: github.name } }
    },
    /** A browser signed in as an account this room is tied to: a ticket in, good once, or 404 when it is not tied to it. */
    async githubTicket(request: { readonly user: number }): Promise<AwayAnswer> {
      const held = await meta()
      if (held?.github === undefined || held.github.user !== request.user || host.github === undefined) return { status: 404, body: { error: 'room' } }
      const now = host.now()
      const ticketed = (held.ticketed ?? []).filter((at) => now - at < HOUR_MS)
      if (ticketed.length >= TICKETS_PER_HOUR) return { status: 429, body: { error: 'too-fast' } }
      const ticket = host.random(32)
      const tickets = [...(held.tickets ?? []).filter((one) => one.until > now), { hash: await host.sha256(ticket), until: now + TICKET_MS }].slice(-MAX_TICKETS)
      await save({ ...held, tickets, ticketed: [...ticketed, now] })
      await schedule()
      return { status: 200, body: { ticket, key: held.github.key, name: held.github.name } }
    },

    /**
     * WHO MAY KEEP A COPY HERE (docs/PLAN-2026-10-30-ACCOUNTS.md): the room's own PC, by its token, once the room is
     * tied to a GitHub account. The answer names the account and the room, which is all sync.ts's rules need: a copy is
     * kept under the account, and written only under this room.
     */
    async syncWho(token: string | undefined): Promise<{ readonly status: 200; readonly user: number; readonly room: string } | { readonly status: number; readonly body: Readonly<Record<string, unknown>> }> {
      const held = await meta()
      if (held === undefined) return { status: 404, body: { error: 'room' } }
      if (token === undefined || !TOKEN.test(token) || !same(held.owner, await host.sha256(token))) return { status: 401, body: { error: 'auth' } }
      if (held.github === undefined || host.github === undefined) return { status: 403, body: { error: 'not-signed-in' } }
      return { status: 200, user: held.github.user, room: held.github.room }
    },

    /** Other apps from anywhere (0.841): the HTTP side, for room.ts. */
    mcp,

    /** A connection came in: it has AUTH_WITHIN_MS to say who it is. */
    async opened(): Promise<void> {
      await schedule()
    },

    async message(peer: Peer, text: string): Promise<void> {
      if (text.length > MAX_FRAME) { err(peer, 'too-big'); return }
      const frame = parseClientFrame(text)
      if (peer.attachment.as === 'new') {
        // A connection says who it is first, or it is closed.
        if (frame === undefined || frame.t !== 'auth') { refuse(peer, frame === undefined ? 'bad-frame' : 'auth'); return }
        await auth(peer, frame)
        return
      }
      if (!within(peer)) { err(peer, 'too-fast'); return }
      if (frame === undefined || frame.t === 'auth') { err(peer, 'bad-frame'); return }
      if (frame.t === 'send') { send(peer, frame); return }
      if (frame.t === 'letters') { await letters(peer, frame); return }
      if (frame.t === 'note' || frame.t === 'unnote' || frame.t === 'notes') { await notes(peer, frame); return }
      if (frame.t === 'mcp-answer') {
        if (peer.attachment.as !== 'pc') { err(peer, 'not-owner'); return }
        // A card's answer is kept for the page waiting on it; any other goes to the request held open for it.
        if (!(await mcp.answered(frame.ask, frame.status, frame.body))) host.answered?.(frame.ask, frame.status, frame.body)
        return
      }
      await command(peer, frame)
    },

    /**
     * The away look, over HTTPS with its own token (a workflow has no WebSocket to keep): GET asks whether the PC is
     * on and for the newest letter, so the look knows what was told already; POST leaves a letter, and may ring the
     * phones that are not open, with the alerts their PC sealed ahead of time, at most AWAY_PUSHES_PER_DAY a day.
     */
    async away(request: { readonly method: string; readonly token?: string; readonly body?: string }): Promise<AwayAnswer> {
      const held = await meta()
      if (held === undefined) return { status: 404, body: { error: 'room' } }
      if (held.away === undefined) return { status: 403, body: { error: 'away-off' } }
      if (request.token === undefined || !TOKEN.test(request.token) || !same(held.away.hash, await host.sha256(request.token))) return { status: 401, body: { error: 'auth' } }
      const pc = pcBesides() !== undefined
      if (request.method === 'GET') {
        const newest = (await prune(held)).letters?.filter((letter) => letter.from !== 'hook').at(-1)
        const latest = newest === undefined ? undefined : await host.store.get<Letter>(letterKey(newest.id))
        return { status: 200, body: { pc, ...(latest === undefined ? {} : { latest }) } }
      }
      if (request.method !== 'POST') return { status: 405, body: { error: 'bad-frame' } }
      const now = host.now()
      const posts = held.away.posts.filter((at) => now - at < HOUR_MS)
      if (posts.length >= AWAY_POSTS_PER_HOUR) return { status: 429, body: { error: 'too-fast' } }
      const post = request.body === undefined ? undefined : parseAwayPost(request.body)
      if (post === undefined) return { status: 400, body: { error: 'bad-frame' } }
      let pushes = held.away.pushes.filter((at) => now - at < DAY_MS)
      let rung = 0
      // With the PC on, it rings the phones itself.
      if (post.alert !== undefined && !pc && pushes.length < AWAY_PUSHES_PER_DAY && host.push !== undefined) {
        const alerts = (await host.store.get<readonly AwayAlert[]>(AWAY_ALERTS)) ?? []
        const open = new Set(host.peers().flatMap((peer) => peer.attachment.as === 'device' ? [peer.attachment.device] : []))
        const gone: string[] = []
        for (const alert of alerts) {
          if (open.has(alert.device) || held.devices[alert.device] === undefined || !isPushEndpoint(alert.endpoint)) continue
          const status = await host.push(alert.endpoint, alert[post.alert], 'normal').catch(() => 0)
          if (status === 404 || status === 410) gone.push(alert.device)
          else if (status !== undefined && status >= 200 && status < 300) rung += 1
        }
        if (gone.length > 0) await host.store.put(AWAY_ALERTS, alerts.filter((alert) => !gone.includes(alert.device)))
        if (rung > 0) pushes = [...pushes, now]
      }
      const letter = await leave({ ...held, away: { ...held.away, posts: [...posts, now], pushes } }, 'away', post.n, post.c)
      return { status: 200, body: { id: letter.id, rung } }
    },

    async closed(peer: Peer): Promise<void> {
      const at = peer.attachment
      if (at.as === 'pc' && pcBesides(peer) === undefined) {
        for (const other of host.peers()) if (other !== peer && (other.attachment.as === 'device' || other.attachment.as === 'pairing')) other.send({ t: 'presence', pc: false })
        const held = await meta()
        if (held !== undefined) await save({ ...held, seen: host.now() })
      }
      if (at.as === 'device' && !host.peers().some((other) => other !== peer && other.attachment.as === 'device' && other.attachment.device === at.device)) {
        pcBesides(peer)?.send({ t: 'presence', device: at.device, on: false })
      }
      await schedule(peer)
    },

    async alarm(): Promise<void> {
      const now = host.now()
      for (const peer of host.peers()) {
        const at = peer.attachment
        if (at.as === 'new' && now - at.at >= AUTH_WITHIN_MS) peer.close(CLOSE.timeout, 'auth timeout')
        if (at.as === 'pairing' && now - at.at >= PAIRING_SOCKET_MS) peer.close(CLOSE.timeout, 'pairing over')
      }
      const held = await meta()
      if (held !== undefined && pcBesides() === undefined && now - held.seen >= IDLE_ROOM_MS) {
        await forgetAccount(held)
        await host.store.deleteAll()
        for (const peer of host.peers()) peer.close(CLOSE.reset, 'room gone')
        return
      }
      if (held !== undefined) {
        let next: Meta = held
        if (next.pairing !== undefined && next.pairing.until <= now) {
          const { pairing: _over, ...rest } = next
          next = rest
        }
        if (next.githubLink !== undefined && next.githubLink.until <= now) {
          const { githubLink: _over, ...rest } = next
          next = rest
        }
        if (next.tickets?.some((ticket) => ticket.until <= now) === true) next = { ...next, tickets: next.tickets.filter((ticket) => ticket.until > now) }
        // Letters and notes a week old are deleted whether or not anyone came for them.
        next = await prune(next)
        next = await pruneNotes(next)
        if (next !== held) await save(next)
      }
      await schedule()
    }
  }
}
