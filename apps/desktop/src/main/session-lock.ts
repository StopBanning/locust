/**
 * One runtime process per runtime session, across Locust's two apps (2 Dec 2026).
 *
 * On 2 Dec the Rust app and this one each answered the same decision on one conversation, two minutes apart, and
 * both resumed the same Claude Code session at once (two claude processes on thread 784d63d2). Every way a turn
 * reaches a runtime -- a typed send, a decision press, a queued message, the door, "Do it here" -- ends in resuming a
 * runtime session, so the guard sits there: a lock file per (runtime, session id) in a folder both apps share, beside
 * their own data folders (neither writes into the other's). The Rust app keeps the same format
 * (apps/native/core/src/session_lock.rs); session-lock.fixture.json is read by both test suites.
 *
 * - Taken before the process is spawned. Held by a live Locust: never a second process.
 * - Stale at once when the holder is gone or the process at its pid is not a Locust (a reused pid). A live Locust's
 *   lock goes stale only when it has not been beaten for STALE_AFTER_MS (ten minutes): the holder beats each lock whose
 *   run is still in its table of running turns, and again on wake, so a lock its run left without a release stops
 *   beating and blocks for ten minutes at most, while a Mac that slept or stalled in swap keeps its lock.
 * - A lock folder that cannot be written (permissions, a full disk) never blocks a send: the turn runs unlocked, as
 *   before this guard, and says why in its record.
 * - Taken over only if the stale file is still the one that was read, then created again: two takers, one winner.
 * - Released by its holder at the run's end, however it ends.
 */
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { promises as fs } from 'node:fs'
import { dirname, join } from 'node:path'

export type LockApp = 'electron' | 'native'

export interface SessionLockBody {
  readonly runtime: string
  readonly sessionId: string
  readonly pid: number
  readonly app: LockApp
  readonly missionId: string
  readonly takenAt: string
  /** When the holder last confirmed its run is still going (every BEAT_MS while it is). */
  readonly beatAt?: string
}

export interface SessionLockSeams {
  /** The folder the locks live in (session-locks beside both apps' data folders; a temp folder in tests). */
  readonly root: string
  /** This app's own process id and name. */
  readonly pid: number
  readonly app: LockApp
  readonly now: () => number
  /** Whether a process with this id is running. */
  readonly alive: (pid: number) => boolean
  /** Whether the process at this id is a Locust (either app), so a pid reused by something else is not trusted. */
  readonly isLocust: (pid: number) => boolean
  /** Tests only: runs between a beat's look and its write, where another app's takeover could land. */
  readonly beforeBeatWrite?: () => Promise<void>
  /** Tests only: runs between finding a stale lock unchanged and removing it, the window two takers once both got
   * through. */
  readonly afterStaleCheck?: () => Promise<void>
}

/** How often a holder beats the locks of its running turns, and how long after the last beat a live holder's lock is
 * stale (long enough for a sleep or a swap stall; a dead holder's lock is stale at once). */
export const BEAT_MS = 20_000
export const STALE_AFTER_MS = 10 * 60_000

export interface HeldLock {
  readonly ok: true
  /** The lock a stale holder left, when this take replaced it (for the turn's record). */
  readonly tookOver?: SessionLockBody
  /** Confirms the run is still going (every BEAT_MS while it is in the app's table of running turns, and on wake). */
  readonly beat: () => Promise<void>
  /** True once another holder replaced this lock: it is never beaten or released again. */
  readonly lost: () => boolean
  /** Lets it go; only ever removes a lock that is still this one. */
  readonly release: () => Promise<void>
}

export interface RefusedLock {
  readonly ok: false
  readonly holder: SessionLockBody
  /** The holder is this same app (its own queue applies), not the other one. */
  readonly own: boolean
}

/** The lock folder could not be used: the turn runs unlocked, as before the guard, and records why. */
export interface UnlockedRun {
  readonly ok: 'unlocked'
  readonly why: string
}

export type TakeResult = HeldLock | RefusedLock | UnlockedRun

/** Whose turn holds a conversation, in the words both apps show (the Rust app says the same two, word for word). */
export function heldBy(app: LockApp): string {
  return app === 'native' ? 'the Rust app is running this conversation right now.' : 'Locust is running this conversation right now.'
}

/** The lock file's name: a hash of the pair, so no raw id becomes a path. */
export function lockName(runtime: string, sessionId: string): string {
  return `${createHash('sha256').update(`${runtime}\0${sessionId}`).digest('hex').slice(0, 32)}.json`
}

/** The default folder: beside the app's own data folder (`.../@teammate/desktop` -> `.../@teammate/session-locks`). */
export function defaultLockRoot(userData: string): string {
  return join(dirname(userData), 'session-locks')
}

function parse(text: string): SessionLockBody | undefined {
  try {
    const body = JSON.parse(text) as Partial<SessionLockBody>
    if (typeof body.pid !== 'number' || typeof body.missionId !== 'string' || typeof body.takenAt !== 'string') return undefined
    if (body.app !== 'electron' && body.app !== 'native') return undefined
    return body as SessionLockBody
  } catch {
    return undefined
  }
}

/** Whether a lock no longer guards anything. A body that cannot be read is stale (a crash mid-write cannot happen:
 * a lock is written whole before it is linked into place, so this is a damaged file). */
export function isStale(body: SessionLockBody | undefined, seams: Pick<SessionLockSeams, 'now' | 'alive' | 'isLocust'>): boolean {
  if (body === undefined) return true
  if (!seams.alive(body.pid) || !seams.isLocust(body.pid)) return true
  const last = Date.parse(body.beatAt ?? body.takenAt)
  return !Number.isFinite(last) || seams.now() - last > STALE_AFTER_MS
}

async function readText(path: string): Promise<string | undefined> {
  return fs.readFile(path, 'utf8').catch(() => undefined)
}

/** Writes the body to a file of its own, then links it into place: the link fails if a lock is already there, and a
 * reader never sees a half-written lock. */
async function createWhole(path: string, body: SessionLockBody): Promise<boolean> {
  const scratch = `${path}.${body.pid}.${body.missionId}.tmp`
  await fs.writeFile(scratch, JSON.stringify(body))
  try {
    await fs.link(scratch, path)
    return true
  } catch (cause) {
    if ((cause as NodeJS.ErrnoException).code === 'EEXIST') return false
    throw cause
  } finally {
    await fs.unlink(scratch).catch(() => undefined)
  }
}

/** How many times a take reads the lock again before it settles on who holds it. A taker that finds another one
 * replacing a stale lock waits a few milliseconds each time, so this covers that replacement. */
const TAKE_TRIES = 200

/** A takeover left by a taker that died mid-replacement is abandoned after this long. */
const TAKEOVER_ABANDONED_MS = 30_000

/** The right to replace one stale lock, held as `<lock>.takeover` while it is removed and created again. Undefined:
 * another taker holds it now. */
async function claimTakeover(path: string): Promise<string | undefined> {
  const turn = `${path}.takeover`
  try {
    await (await fs.open(turn, 'wx')).close()
    return turn
  } catch (cause) {
    if ((cause as NodeJS.ErrnoException).code !== 'EEXIST') throw cause
    const at = await fs.stat(turn).then((s) => s.mtimeMs).catch(() => undefined)
    if (at !== undefined && Date.now() - at > TAKEOVER_ABANDONED_MS) await fs.unlink(turn).catch(() => undefined)
    return undefined
  }
}

export async function takeSessionLock(
  seams: SessionLockSeams,
  wanted: { readonly runtime: string; readonly sessionId: string; readonly missionId: string }
): Promise<TakeResult> {
  try {
    return await take(seams, wanted)
  } catch (cause) {
    // Only an existing lock means held; anything else the folder does fails open, as the app behaved before the guard.
    return { ok: 'unlocked', why: cause instanceof Error && cause.message.length > 0 ? cause.message : 'the lock folder could not be used' }
  }
}

async function take(
  seams: SessionLockSeams,
  wanted: { readonly runtime: string; readonly sessionId: string; readonly missionId: string }
): Promise<TakeResult> {
  await fs.mkdir(seams.root, { recursive: true })
  const path = join(seams.root, lockName(wanted.runtime, wanted.sessionId))
  const mine: SessionLockBody = {
    runtime: wanted.runtime,
    sessionId: wanted.sessionId,
    pid: seams.pid,
    app: seams.app,
    missionId: wanted.missionId,
    takenAt: new Date(seams.now()).toISOString()
  }
  let tookOver: SessionLockBody | undefined
  for (let attempt = 0; attempt < TAKE_TRIES; attempt += 1) {
    if (await createWhole(path, mine)) return held(path, mine, tookOver, seams.now, seams.beforeBeatWrite)
    const seen = await readText(path)
    if (seen === undefined) continue // released between the two steps: try again
    const holder = parse(seen)
    if (!isStale(holder, seams)) return { ok: false, holder: holder!, own: holder!.pid === seams.pid && holder!.app === seams.app }
    // Only one taker may replace a stale lock: reading it again and removing it are two steps, and a second taker that
    // read the same stale lock could otherwise remove the first taker's new lock (two winners).
    const turn = await claimTakeover(path)
    if (turn === undefined) {
      await new Promise((resolve) => setTimeout(resolve, 5))
      continue
    }
    try {
      // Removed only if it is still the stale lock that was read; another taker that got there first keeps its own.
      if ((await readText(path)) !== seen) continue
      await seams.afterStaleCheck?.()
      await fs.unlink(path).catch(() => undefined)
      tookOver = holder
      if (await createWhole(path, mine)) return held(path, mine, tookOver, seams.now, seams.beforeBeatWrite)
    } finally {
      await fs.unlink(turn).catch(() => undefined)
    }
  }
  const last = parse((await readText(path)) ?? '')
  if (last !== undefined) return { ok: false, holder: last, own: last.pid === seams.pid && last.app === seams.app }
  throw new Error('The session lock could not be taken.')
}

function held(path: string, mine: SessionLockBody, tookOver: SessionLockBody | undefined, now: () => number, beforeBeatWrite?: () => Promise<void>): HeldLock {
  let lost = false
  const stillMine = async (): Promise<SessionLockBody | undefined> => {
    const body = parse((await readText(path)) ?? '')
    return body !== undefined && body.pid === mine.pid && body.app === mine.app && body.missionId === mine.missionId ? body : undefined
  }
  return {
    ok: true,
    ...(tookOver === undefined ? {} : { tookOver }),
    lost: () => lost,
    async beat() {
      if (lost) return
      if ((await stillMine()) === undefined) {
        lost = true
        return
      }
      await beforeBeatWrite?.()
      const text = JSON.stringify({ ...mine, beatAt: new Date(now()).toISOString() })
      const scratch = `${path}.${mine.pid}.${mine.missionId}.beat.tmp`
      await fs.writeFile(scratch, text)
      // Looked at again with the new body ready, so the write follows the look at once: a takeover since the first look
      // (only possible once this lock went ten minutes unbeaten) is seen here, and this lock is lost, never written
      // over theirs. The window left is the rename itself.
      if ((await stillMine()) === undefined) {
        lost = true
        await fs.unlink(scratch).catch(() => undefined)
        return
      }
      await fs.rename(scratch, path)
    },
    async release() {
      if (lost) return
      if ((await stillMine()) !== undefined) await fs.unlink(path).catch(() => undefined)
    }
  }
}

/** Whether a process with this id is running (a process owned by another user still counts). */
export function processAlive(pid: number): boolean {
  if (!Number.isInteger(pid) || pid <= 0) return false
  try {
    process.kill(pid, 0)
    return true
  } catch (cause) {
    return (cause as NodeJS.ErrnoException).code === 'EPERM'
  }
}

/** Whether the process at this id is one of Locust's apps, by its executable's name (a pid reused by anything else is
 * not). Asked only when a lock is found held, never on a send that finds the session free. Windows has no `ps`: there
 * a live process at the pid is trusted, as before this check. */
export function processIsLocust(pid: number, run: (file: string, args: readonly string[]) => string = runQuietly): boolean {
  if (process.platform === 'win32') return true
  const name = run('ps', ['-p', String(pid), '-o', 'comm=']).trim()
  const base = name.split('/').at(-1) ?? ''
  if (/^Locust( Native)?$/.test(base) || /^locust-native/.test(base)) return true
  // The development build runs as Electron: trusted only when its arguments show this app.
  if (base === 'Electron') return /apps[\\/]desktop/.test(run('ps', ['-p', String(pid), '-o', 'args=']))
  return false
}

function runQuietly(file: string, args: readonly string[]): string {
  try {
    return execFileSync(file, [...args], { encoding: 'utf8', timeout: 2_000, stdio: ['ignore', 'pipe', 'ignore'] })
  } catch {
    return ''
  }
}

/** The seams the app runs with: the shared folder beside its own data folder, its own pid, the real process checks. */
export function appSessionLockSeams(userData: string, app: LockApp = 'electron'): SessionLockSeams {
  return { root: defaultLockRoot(userData), pid: process.pid, app, now: Date.now, alive: processAlive, isLocust: (pid) => processIsLocust(pid) }
}
