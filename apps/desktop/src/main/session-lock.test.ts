import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, utimesSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'
import {
  STALE_AFTER_MS,
  defaultLockRoot,
  heldBy,
  isStale,
  lockName,
  processIsLocust,
  takeSessionLock,
  type SessionLockBody,
  type SessionLockSeams
} from './session-lock.js'

const roots: string[] = []
afterEach(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true })
})

const T0 = Date.parse('2026-12-02T06:38:10.000Z')

function seams(over: Partial<SessionLockSeams> = {}): SessionLockSeams {
  const root = over.root ?? mkdtempSync(join(tmpdir(), 'locust-session-lock-'))
  roots.push(root)
  return { root, pid: 100, app: 'electron', now: () => T0, alive: () => true, isLocust: () => true, ...over }
}

const session = { runtime: 'claude', sessionId: '784d63d2-d9ba-4ae8-a987-7c9d60584c31' }

describe('one runtime process per runtime session, across both apps', () => {
  it('a second take of a held session is refused, and says who holds it', async () => {
    const mine = seams()
    const first = await takeSessionLock(mine, { ...session, missionId: 'mission_a' })
    expect(first.ok).toBe(true)
    const other = await takeSessionLock({ ...mine, pid: 200, app: 'native' }, { ...session, missionId: 'mission_b' })
    expect(other).toMatchObject({ ok: false, own: false, holder: { pid: 100, app: 'electron', missionId: 'mission_a' } })
    // The same app asking again is told it is its own (its queue applies), not the other app's.
    const again = await takeSessionLock(mine, { ...session, missionId: 'mission_c' })
    expect(again).toMatchObject({ ok: false, own: true })
  })

  it('a released lock can be taken by the other app', async () => {
    const mine = seams()
    const first = await takeSessionLock(mine, { ...session, missionId: 'mission_a' })
    if (first.ok !== true) throw new Error('not taken')
    await first.release()
    const other = await takeSessionLock({ ...mine, pid: 200, app: 'native' }, { ...session, missionId: 'mission_b' })
    expect(other.ok).toBe(true)
  })

  it('a lock whose holder has died is taken over, and the take says whose it was', async () => {
    const base = seams()
    await takeSessionLock({ ...base, pid: 300 }, { ...session, missionId: 'mission_dead' })
    const taker = await takeSessionLock({ ...base, alive: (pid) => pid !== 300 }, { ...session, missionId: 'mission_new' })
    expect(taker).toMatchObject({ ok: true, tookOver: { pid: 300, missionId: 'mission_dead' } })
  })

  it('a holder pid now owned by something that is not Locust is stale', () => {
    const body: SessionLockBody = { ...session, pid: 300, app: 'native', missionId: 'm', takenAt: new Date(T0).toISOString() }
    expect(isStale(body, { now: () => T0, alive: () => true, isLocust: () => false })).toBe(true)
    expect(isStale(body, { now: () => T0, alive: () => true, isLocust: () => true })).toBe(false)
    if (process.platform !== 'win32') {
      const ps = (comm: string, args = '') => (_file: string, argv: readonly string[]) => (argv.includes('comm=') ? comm : args)
      expect(processIsLocust(4242, ps('/Applications/Locust.app/Contents/MacOS/Locust\n'))).toBe(true)
      expect(processIsLocust(4242, ps('/Users/x/work/dogfood-bin/locust-native-233d16c46\n'))).toBe(true)
      expect(processIsLocust(4242, ps('/usr/sbin/cupsd\n'))).toBe(false)
      // The development build is Electron running this app; any other Electron app on a reused pid is not Locust.
      expect(processIsLocust(4242, ps('Electron', '/x/Electron /Users/x/work/locust/apps/desktop'))).toBe(true)
      expect(processIsLocust(4242, ps('Electron', '/Applications/Slack.app/Contents/MacOS/Electron'))).toBe(false)
    }
  })

  it('a lock its live holder stopped beating goes stale, so a missed release cannot block the session for ever', async () => {
    let now = T0
    const base = seams({ now: () => now })
    const held = await takeSessionLock({ ...base, pid: 300, app: 'native' }, { ...session, missionId: 'mission_leaked' })
    if (held.ok !== true) throw new Error('not taken')
    now = T0 + STALE_AFTER_MS - 1_000
    await held.beat()
    now = T0 + STALE_AFTER_MS + 5_000
    expect((await takeSessionLock(base, { ...session, missionId: 'mission_b' })).ok).toBe(false)
    now = T0 + 2 * STALE_AFTER_MS + 5_000
    expect(await takeSessionLock(base, { ...session, missionId: 'mission_b' })).toMatchObject({ ok: true, tookOver: { missionId: 'mission_leaked' } })
  })

  it('a live holder that slept or stalled keeps its lock well past a missed beat', async () => {
    let now = T0
    const base = seams({ now: () => now })
    await takeSessionLock({ ...base, pid: 300, app: 'native' }, { ...session, missionId: 'mission_asleep' })
    // Five minutes with the lid shut: no beats, holder alive. The other app must not take it over.
    now = T0 + 5 * 60_000
    expect(await takeSessionLock(base, { ...session, missionId: 'mission_b' })).toMatchObject({ ok: false, own: false })
  })

  it('a beat that lands after another app took the lock over marks it lost and leaves the new holder alone', async () => {
    const base = seams()
    const path = join(base.root, lockName(session.runtime, session.sessionId))
    const theirs = JSON.stringify({ ...session, pid: 500, app: 'native', missionId: 'mission_theirs', takenAt: new Date(T0).toISOString() })
    let mine: Awaited<ReturnType<typeof takeSessionLock>> | undefined
    mine = await takeSessionLock({ ...base, beforeBeatWrite: async () => writeFileSync(path, theirs) }, { ...session, missionId: 'mission_mine' })
    if (mine.ok !== true) throw new Error('not taken')
    await mine.beat()
    // The beat saw theirs before writing: it says it is lost, wrote nothing, and never beats or releases again.
    expect(mine.lost()).toBe(true)
    expect(readFileSync(path, 'utf8')).toBe(theirs)
    await mine.beat()
    await mine.release()
    expect(readFileSync(path, 'utf8')).toBe(theirs)
  })

  it('a lock folder that cannot be written runs the turn unlocked and says why', async () => {
    const base = seams()
    const blocker = join(base.root, 'not-a-folder')
    writeFileSync(blocker, 'x')
    const result = await takeSessionLock({ ...base, root: join(blocker, 'session-locks') }, { ...session, missionId: 'mission_a' })
    expect(result).toMatchObject({ ok: 'unlocked' })
  })

  it('two takers of one stale lock: exactly one wins', async () => {
    const base = seams()
    await takeSessionLock({ ...base, pid: 300 }, { ...session, missionId: 'mission_dead' })
    const dead = (pid: number): boolean => pid !== 300
    const [a, b] = await Promise.all([
      takeSessionLock({ ...base, pid: 400, alive: dead }, { ...session, missionId: 'mission_a' }),
      takeSessionLock({ ...base, pid: 500, app: 'native', alive: dead }, { ...session, missionId: 'mission_b' })
    ])
    expect([a.ok, b.ok].filter(Boolean)).toHaveLength(1)
    const body = JSON.parse(readFileSync(join(base.root, lockName(session.runtime, session.sessionId)), 'utf8')) as SessionLockBody
    expect([400, 500]).toContain(body.pid)
    expect(readdirSync(base.root).filter((name) => name.endsWith('.tmp'))).toEqual([])
  })

  // Regression (Rust port's CI, 6 Dec): both takers of one stale lock won. Each pauses between finding the stale lock
  // unchanged and removing it; without the takeover the second removes the first one's new lock.
  it('two takers paused inside the stale check still leave exactly one winner', async () => {
    const base = seams()
    await takeSessionLock({ ...base, pid: 300 }, { ...session, missionId: 'mission_dead' })
    const dead = (pid: number): boolean => pid !== 300
    const pause = (ms: number) => () => new Promise<void>((resolve) => setTimeout(resolve, ms))
    const [a, b] = await Promise.all([
      takeSessionLock({ ...base, pid: 400, alive: dead, afterStaleCheck: pause(10) }, { ...session, missionId: 'mission_a' }),
      takeSessionLock({ ...base, pid: 500, app: 'native', alive: dead, afterStaleCheck: pause(60) }, { ...session, missionId: 'mission_b' })
    ])
    expect([a.ok, b.ok].filter((ok) => ok === true)).toHaveLength(1)
    expect(readdirSync(base.root).filter((name) => name.endsWith('.takeover'))).toEqual([])
  })

  it('a takeover left by a dead taker is cleared once old, and a fresh one is respected', async () => {
    const base = seams()
    await takeSessionLock({ ...base, pid: 300 }, { ...session, missionId: 'mission_dead' })
    const path = join(base.root, lockName(session.runtime, session.sessionId))
    const turn = `${path}.takeover`
    writeFileSync(turn, '')
    const dead = (pid: number): boolean => pid !== 300
    const fresh = await takeSessionLock({ ...base, pid: 400, alive: dead }, { ...session, missionId: 'mission_a' })
    expect(fresh.ok).not.toBe(true)
    const old = new Date(Date.now() - 60_000)
    utimesSync(turn, old, old)
    const taken = await takeSessionLock({ ...base, pid: 400, alive: dead }, { ...session, missionId: 'mission_a' })
    expect(taken.ok).toBe(true)
    expect(existsSync(turn)).toBe(false)
  })

  it('a stale lock another taker replaced between the look and the removal is left alone', async () => {
    const base = seams()
    await takeSessionLock({ ...base, pid: 300 }, { ...session, missionId: 'mission_dead' })
    const path = join(base.root, lockName(session.runtime, session.sessionId))
    let raced = false
    // While this taker judges the dead holder's lock, the other app takes it over first and writes its own.
    const alive = (pid: number): boolean => {
      if (pid === 300 && !raced) {
        raced = true
        writeFileSync(path, JSON.stringify({ ...session, pid: 500, app: 'native', missionId: 'mission_other', takenAt: new Date(T0).toISOString() }))
      }
      return pid !== 300
    }
    const taker = await takeSessionLock({ ...base, pid: 400, alive }, { ...session, missionId: 'mission_mine' })
    expect(taker).toMatchObject({ ok: false, own: false, holder: { pid: 500, missionId: 'mission_other' } })
    expect(JSON.parse(readFileSync(path, 'utf8'))).toMatchObject({ pid: 500, missionId: 'mission_other' })
  })

  it('a release only removes a lock that is still its own', async () => {
    const base = seams()
    const first = await takeSessionLock({ ...base, pid: 300 }, { ...session, missionId: 'mission_a' })
    if (first.ok !== true) throw new Error('not taken')
    // Taken over by another app after it went stale; the old holder's late release must not remove the new lock.
    const path = join(base.root, lockName(session.runtime, session.sessionId))
    writeFileSync(path, JSON.stringify({ ...session, pid: 500, app: 'native', missionId: 'mission_b', takenAt: new Date(T0).toISOString() }))
    await first.release()
    expect(JSON.parse(readFileSync(path, 'utf8'))).toMatchObject({ pid: 500, missionId: 'mission_b' })
  })

  it('reads a lock the Rust app wrote (the shared fixture)', () => {
    const fixture = JSON.parse(readFileSync(join(__dirname, 'session-lock.fixture.json'), 'utf8')) as {
      readonly runtime: string
      readonly sessionId: string
      readonly fileName: string
      readonly body: SessionLockBody
    }
    expect(lockName(fixture.runtime, fixture.sessionId)).toBe(fixture.fileName)
    expect(isStale(fixture.body, { now: () => Date.parse(fixture.body.takenAt), alive: () => true, isLocust: () => true })).toBe(false)
  })

  it('names the app that holds it, in the words both apps show', () => {
    expect(heldBy('native')).toBe('the Rust app is running this conversation right now.')
    expect(heldBy('electron')).toBe('Locust is running this conversation right now.')
  })

  it('lives beside both apps\' data folders, never inside either', () => {
    // Built with the platform's own separators: CI runs this on Windows too.
    const teammate = join('Users', 'x', 'Library', 'Application Support', '@teammate')
    expect(defaultLockRoot(join(teammate, 'desktop'))).toBe(join(teammate, 'session-locks'))
    expect(defaultLockRoot(join(teammate, 'desktop-native'))).toBe(join(teammate, 'session-locks'))
  })
})
