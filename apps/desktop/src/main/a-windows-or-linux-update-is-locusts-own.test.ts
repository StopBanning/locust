import { createHash, generateKeyPairSync } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { createServer, request } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { ElectronHttpExecutor, NET_SESSION_NAME } from 'electron-updater/out/electronHttpExecutor.js'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { publicHalf, signatureFile, signUpdate } from '../../../../_tools/update-signature.mjs'
import { OwnKeyAppImageUpdater, OwnKeyNsisUpdater, signatureReader } from './own-key-updaters.js'
import type { OwnKeyOptions } from './own-key-updaters.js'
import { NOT_LOCUSTS_OWN, NotLocustsOwn } from './update-signature.js'
import { createUpdateService } from './updates.js'
import type { UpdaterLike } from './updates.js'

/*
 * A WINDOWS OR LINUX UPDATE IS LOCUST'S OWN, OR IT IS NOT INSTALLED (13 Dec 2026; the code review's S3, Colin:
 * "our own key"). electron-updater checks a download only against the sha512 its own feed states, and whoever could
 * change the feed could change both. So each Windows installer and Linux AppImage is signed as it is published, with
 * a `.sig` beside it (_tools/publish-downloads.mjs), and a copy checks the bytes it downloaded against that signature
 * before it offers the update, and again before anything installs them. The Mac's side: a-mac-update-is-locusts-own.
 *
 * These drive electron-updater's own updaters -- the check, the download, its cache, its quit handler -- against a
 * feed on this machine. Only the network client (Node's http, as Electron's is not here) and the installer's run are
 * stood in for. Signed as the release step signs, with keys made for the test: Locust's own is on one Mac only.
 */
const newKey = (): string => generateKeyPairSync('ed25519').privateKey.export({ format: 'pem', type: 'pkcs8' }).toString()
const KEY = newKey()
const OTHER_KEY = newKey()
const VERSION = '0.884.0'
const NEW_LOCUST = Buffer.from('a new Locust, for the test')
const sha256 = (bytes: Buffer): string => createHash('sha256').update(bytes).digest('hex')
const sha512 = (bytes: Buffer): string => createHash('sha512').update(bytes).digest('base64')

/** electron-updater's own client, reaching the feed through Node's http: Electron's network is not here in a test. */
class NodeHttp extends ElectronHttpExecutor {
  override createRequest(options: Parameters<ElectronHttpExecutor['createRequest']>[0], callback: (response: unknown) => void): Electron.ClientRequest {
    const sent = request(options)
    sent.on('response', callback)
    return sent as unknown as Electron.ClientRequest
  }
}

type App = NonNullable<ConstructorParameters<typeof OwnKeyNsisUpdater>[1]>
type Updater = OwnKeyNsisUpdater | OwnKeyAppImageUpdater

interface System {
  readonly system: string
  readonly name: (version: string) => string
  /** The updater, with the installer's run recorded instead of done. */
  readonly updater: (own: OwnKeyOptions, app: App, installs: string[]) => Updater
}

const SYSTEMS: readonly System[] = [
  {
    system: 'Windows',
    name: (version) => `Locust-${version}-setup.exe`,
    updater: (own, app, installs) => new (class extends OwnKeyNsisUpdater {
      protected override doInstall(): boolean {
        installs.push(this.installerPath ?? 'no installer')
        return true
      }
    })(own, app)
  },
  {
    system: 'Linux',
    name: (version) => `Locust-${version}-x86_64.AppImage`,
    updater: (own, app, installs) => new (class extends OwnKeyAppImageUpdater {
      protected override doInstall(): boolean {
        installs.push(this.installerPath ?? 'no installer')
        return true
      }
    })(own, app)
  }
]

let cleanup: (() => Promise<void>)[] = []
afterEach(async () => {
  for (const step of cleanup.reverse()) await step()
  cleanup = []
  vi.unstubAllEnvs()
})

/** What the feed on this machine serves; changed between checks to stand for a publisher or an attacker. */
interface Served {
  version: string
  bytes: Buffer
  /** The feed's sha512 for the file: the file's own, unless a test makes it lie. */
  digest?: string
  /** The `.sig` beside the file, or none. */
  signature: string | undefined
}

async function setup(system: System, served: Served, own: Partial<OwnKeyOptions> = {}, root?: string) {
  const folder = root ?? await mkdtemp(join(tmpdir(), 'locust-own-key-'))
  if (root === undefined) cleanup.push(() => rm(folder, { recursive: true, force: true, maxRetries: 5 }))
  const name = system.name(served.version)
  const asked: string[] = []
  const server = createServer((req, res) => {
    const path = (req.url ?? '/').split('?')[0]!
    asked.push(path)
    if (path.endsWith('.yml')) {
      const digest = served.digest ?? sha512(served.bytes)
      res.end([
        `version: ${served.version}`,
        'files:',
        `  - url: ${name}`,
        `    sha512: ${digest}`,
        `    size: ${String(served.bytes.length)}`,
        `path: ${name}`,
        `sha512: ${digest}`,
        "releaseDate: '2026-12-13T00:00:00.000Z'",
        ''
      ].join('\n'))
    } else if (path === `/${name}`) {
      res.writeHead(200, { 'Content-Length': String(served.bytes.length) })
      res.end(served.bytes)
    } else if (path === `/${name}.sig` && served.signature !== undefined) {
      res.end(served.signature)
    } else {
      res.writeHead(404)
      res.end()
    }
  })
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done))
  cleanup.push(() => new Promise<void>((done) => server.close(() => done())))
  const base = `http://127.0.0.1:${String((server.address() as AddressInfo).port)}/`
  await writeFile(join(folder, 'app-update.yml'), `provider: generic\nurl: ${base}\nupdaterCacheDirName: locust-test-updater\n`)
  const quitHandlers: ((exitCode: number) => void)[] = []
  let quits = 0
  const app: App = {
    version: '0.883.1',
    name: 'Locust',
    isPackaged: true,
    appUpdateConfigPath: join(folder, 'app-update.yml'),
    userDataPath: folder,
    baseCachePath: join(folder, 'cache'),
    whenReady: () => Promise.resolve(),
    relaunch: () => undefined,
    quit: () => { quits += 1 },
    onQuit: (handler) => { quitHandlers.push(handler) }
  }
  if (system.system === 'Linux') vi.stubEnv('APPIMAGE', join(folder, 'Locust.AppImage'))
  const installs: string[] = []
  // Node's fetch stands in for the app's reader, Electron's own network (index.ts): Electron is not here in a test.
  const updater = system.updater({ updateKey: publicHalf(KEY), fetchSignature: signatureReader(fetch), ...own }, app, installs)
  Object.assign(updater, { httpExecutor: new NodeHttp() })
  updater.logger = null
  updater.disableDifferentialDownload = true
  const downloaded: string[] = []
  const errors: unknown[] = []
  updater.on('update-downloaded', (event) => { downloaded.push(event.downloadedFile) })
  updater.on('error', (error) => { errors.push(error) })
  const settled = (): boolean => downloaded.length > 0 || errors.length > 0
  return {
    updater,
    folder,
    asked,
    downloaded,
    errors,
    installs,
    quits: () => quits,
    pending: join(folder, 'cache', 'locust-test-updater', 'pending', name),
    /** One check, its download, and Locust's own look at what came down. */
    async check(): Promise<void> {
      const result = await updater.checkForUpdates()
      await result?.downloadPromise?.catch(() => undefined)
      // A slow CI runner hashes and reads the signature well past vi.waitFor's one second.
      await vi.waitFor(() => expect(settled()).toBe(true), { timeout: 10_000, interval: 20 })
    },
    /** What an ordinary quit does once an update has come down: electron-updater's own quit handler. */
    quit(): void {
      for (const handler of quitHandlers) handler(0)
    }
  }
}

const signed = (system: System, bytes: Buffer = NEW_LOCUST, key = KEY, version = VERSION, name = system.name(version)): string =>
  signatureFile(key, version, name, sha256(bytes))

for (const system of SYSTEMS) {
  describe(`a ${system.system} update is Locust's own, or it is not installed`, () => {
    it('installs an update signed with Locust\'s own key, read from beside the file', async () => {
      const copy = await setup(system, { version: VERSION, bytes: NEW_LOCUST, signature: signed(system) })
      await copy.check()
      expect(copy.errors).toEqual([])
      expect(copy.downloaded).toEqual([copy.pending])
      expect(copy.asked).toContain(`/${system.name(VERSION)}.sig`)
      copy.quit()
      expect(copy.installs).toEqual([copy.pending])
    })

    it('refuses an update with no signature beside it, keeps nothing and installs nothing', async () => {
      const copy = await setup(system, { version: VERSION, bytes: NEW_LOCUST, signature: undefined })
      await copy.check()
      expect(copy.downloaded).toEqual([])
      expect(copy.errors).toHaveLength(1)
      expect(copy.errors[0]).toBeInstanceOf(NotLocustsOwn)
      expect(existsSync(copy.pending)).toBe(false)
      copy.quit()
      expect(copy.updater.install(true, false)).toBe(false)
      expect(copy.installs).toEqual([])
    })

    it('refuses a file changed after it was signed, though the feed states the changed file\'s own digest', async () => {
      const changed = Buffer.from('not the Locust that was signed')
      const copy = await setup(system, { version: VERSION, bytes: changed, signature: signed(system) })
      await copy.check()
      expect(copy.downloaded).toEqual([])
      expect(copy.errors[0]).toBeInstanceOf(NotLocustsOwn)
      copy.quit()
      expect(copy.installs).toEqual([])
    })

    it('refuses a signature made with another key, or for another version or file, or one that is not a signature', async () => {
      for (const signature of [
        signed(system, NEW_LOCUST, OTHER_KEY),
        signed(system, NEW_LOCUST, KEY, '0.883.0', system.name(VERSION)),
        signed(system, NEW_LOCUST, KEY, VERSION, 'Locust-0.884.0-mac-arm64.dmg'),
        `${signUpdate(KEY, VERSION, system.name(VERSION), '1'.repeat(64))}\n`,
        'ed25519:not a signature\n'
      ]) {
        const copy = await setup(system, { version: VERSION, bytes: NEW_LOCUST, signature })
        await copy.check()
        expect(copy.downloaded, signature).toEqual([])
        expect(copy.errors[0], signature).toBeInstanceOf(NotLocustsOwn)
        copy.quit()
        expect(copy.installs, signature).toEqual([])
      }
    })

    it('checks a download kept from an earlier run before it offers or installs it', async () => {
      const served: Served = { version: VERSION, bytes: NEW_LOCUST, signature: signed(system) }
      const first = await setup(system, served)
      await first.check()
      expect(first.downloaded).toEqual([first.pending])
      // The next run finds the same file in electron-updater's cache, and its signature is gone from beside it.
      served.signature = undefined
      const next = await setup(system, served, {}, first.folder)
      await next.check()
      expect(next.asked.filter((path) => path === `/${system.name(VERSION)}`)).toEqual([])
      expect(next.downloaded).toEqual([])
      expect(next.errors[0]).toBeInstanceOf(NotLocustsOwn)
      next.quit()
      expect(next.installs).toEqual([])
      // Signed again, a run after that finds nothing kept, downloads it once more and installs it.
      served.signature = signed(system)
      const last = await setup(system, served, {}, first.folder)
      await last.check()
      expect(last.downloaded).toEqual([last.pending])
      last.quit()
      expect(last.installs).toEqual([last.pending])
    })

    it('installs only the bytes it checked: a file changed on disk afterwards is refused', async () => {
      const copy = await setup(system, { version: VERSION, bytes: NEW_LOCUST, signature: signed(system) })
      await copy.check()
      expect(copy.downloaded).toEqual([copy.pending])
      await writeFile(copy.pending, 'put there after the check')
      copy.quit()
      expect(copy.installs).toEqual([])
      expect(copy.errors.some((error) => error instanceof NotLocustsOwn)).toBe(true)
    })

    it('a refused Restart and install still quits, so the app is never left half shut down', async () => {
      const copy = await setup(system, { version: VERSION, bytes: NEW_LOCUST, signature: undefined })
      await copy.check()
      copy.updater.quitAndInstall(true, true)
      expect(copy.installs).toEqual([])
      expect(copy.quits()).toBe(1)
    })

    it('a signature it could not read is no refusal: the download stays, and the next look checks it again', async () => {
      let reachable = false
      const fetchSignature = async (url: string): Promise<string | undefined> => {
        if (!reachable) throw new Error('offline')
        const answer = await fetch(url)
        return answer.status === 404 ? undefined : answer.text()
      }
      const copy = await setup(system, { version: VERSION, bytes: NEW_LOCUST, signature: signed(system) }, { fetchSignature })
      await copy.check()
      expect(copy.downloaded).toEqual([])
      expect(copy.errors).toHaveLength(1)
      expect(copy.errors[0]).not.toBeInstanceOf(NotLocustsOwn)
      expect(existsSync(copy.pending)).toBe(true)
      reachable = true
      copy.errors.length = 0
      await copy.check()
      expect(copy.downloaded).toEqual([copy.pending])
      expect(copy.asked.filter((path) => path === `/${system.name(VERSION)}`)).toHaveLength(1)
      copy.quit()
      expect(copy.installs).toEqual([copy.pending])
    })
  })
}

describe('what the window says', () => {
  const fake = () => {
    const listeners = new Map<string, ((payload?: unknown) => void)[]>()
    const updater: UpdaterLike = {
      autoDownload: false,
      allowPrerelease: false,
      autoInstallOnAppQuit: false,
      checkForUpdates: async () => ({ updateInfo: { version: VERSION }, isUpdateAvailable: true }),
      downloadUpdate: async () => undefined,
      quitAndInstall: () => undefined,
      on(event, listener) {
        listeners.set(event, [...(listeners.get(event) ?? []), listener])
        return updater
      }
    }
    const emit = (event: string, payload?: unknown): void => {
      for (const listener of listeners.get(event) ?? []) listener(payload)
    }
    const service = createUpdateService({ updater, currentVersion: '0.883.1', supported: true, liveMissionCount: () => 0, requestQuit: () => undefined })
    return { service, emit }
  }

  it("says an update was refused for not being Locust's own, in one fixed sentence of its own", async () => {
    const { service, emit } = fake()
    await service.check()
    emit('error', new NotLocustsOwn('a message from somewhere, https://example.test/path'))
    expect(service.state()).toMatchObject({ phase: 'failed', message: NOT_LOCUSTS_OWN })
    expect(NOT_LOCUSTS_OWN).toBe("The update is not signed with Locust's own key, so it was not installed.")
  })

  it('offers no Restart and install once the waiting download is refused', async () => {
    const { service, emit } = fake()
    await service.check()
    emit('update-downloaded', { version: VERSION })
    expect(service.state().phase).toBe('ready')
    emit('error', new NotLocustsOwn())
    expect(service.state()).toMatchObject({ phase: 'failed', message: NOT_LOCUSTS_OWN })
    expect(service.install()).toMatchObject({ ok: false, error: { code: 'UPDATE_NOT_READY' } })
  })

  it('any other failure still says only which step failed', async () => {
    const { service, emit } = fake()
    await service.check()
    emit('error', new Error('net::ERR_CONNECTION_RESET at https://dl.locust.lol/'))
    expect(service.state()).toMatchObject({ phase: 'failed', message: 'The update could not be downloaded. Locust will try again at its next check.' })
  })
})

describe('the release step signs what the app checks', () => {
  const publish = readFileSync(join(__dirname, '../../../../_tools/publish-downloads.mjs'), 'utf8')

  it('a signature file holds what the app reads: one signature, made over the version, the name and the SHA-256', () => {
    const text = signatureFile(KEY, VERSION, 'Locust-0.884.0-setup.exe', sha256(NEW_LOCUST))
    expect(text).toBe(`${signUpdate(KEY, VERSION, 'Locust-0.884.0-setup.exe', sha256(NEW_LOCUST))}\n`)
  })

  it('makes each signature from the key the app trusts and the SHA-256 of the file it goes beside', () => {
    const signing = publish.slice(publish.indexOf('function signatureOf('), publish.indexOf('async function fetchText('))
    expect(signing).toContain("signatureFile(key, version, name, createHash('sha256').update(readFileSync(file)).digest('hex'))")
    expect(signing).toContain('`${name}.sig`')
    expect(publish).toContain("'.sig': 'text/plain; charset=utf-8'")
  })

  it('signs the Windows installer before anything goes up, and puts its signature up before the feed', () => {
    // Sliced at phrases with no brace in them: tests-assert-something finds this body by counting braces.
    const windows = publish.slice(publish.indexOf('else if (!promote)'), publish.indexOf('const feed = await fetchText('))
    expect(windows).toContain('signatureOf(updateSigningKey(), installer, join(RELEASE, installer))')
    const first = Math.min(...['await upload(`${installer}.blockmap`', 'await upload(installer,'].map((step) => windows.indexOf(step)))
    expect(windows.indexOf('signatureOf(')).toBeLessThan(first)
    expect(windows.indexOf('await upload(`${installer}.sig`')).toBeGreaterThan(windows.indexOf('await upload(installer,'))
    expect(windows.indexOf('await upload(`${installer}.sig`')).toBeLessThan(windows.indexOf("await upload(`Locust-${version}.yml`"))
    expect(windows.indexOf('await upload(`${installer}.sig`')).toBeLessThan(windows.indexOf("await upload('beta.yml'"))
  })

  it('signs the Linux AppImage before anything goes up, and puts its signature up before the feed', () => {
    const linux = publish.slice(publish.indexOf('else if (linuxDir !== undefined)'), publish.indexOf('else if (!promote)'))
    expect(linux).toContain('signatureOf(updateSigningKey(), appImage, join(linuxDir, appImage))')
    expect(linux).toContain('const appImage = expected[0]')
    expect(linux).toContain('`Locust-${version}-x86_64.AppImage`')
    expect(linux.indexOf('signatureOf(')).toBeLessThan(linux.indexOf('await upload(name, file)'))
    expect(linux.indexOf('await upload(`${appImage}.sig`')).toBeLessThan(linux.indexOf("await upload(`Locust-${version}-linux.yml`"))
    expect(linux.indexOf('await upload(`${appImage}.sig`')).toBeLessThan(linux.indexOf("await upload('beta-linux.yml'"))
  })
})

describe('reading the signature beside an update', () => {
  const answering = (answer: () => Response) => {
    const asked: { url: string; signal: AbortSignal }[] = []
    const read = signatureReader(async (url, init) => {
      asked.push({ url, signal: init.signal })
      return answer()
    })
    return { read, asked }
  }

  it('reads the text there, with a time limit on the request', async () => {
    const { read, asked } = answering(() => new Response('ed25519:a signature\n'))
    await expect(read('https://dl.locust.lol/Locust-0.884.0-setup.exe.sig')).resolves.toBe('ed25519:a signature\n')
    expect(asked.map((one) => one.url)).toEqual(['https://dl.locust.lol/Locust-0.884.0-setup.exe.sig'])
    expect(asked[0]?.signal).toBeInstanceOf(AbortSignal)
  })

  it('says there is none for a 404 or a 410: a refusal', async () => {
    for (const status of [404, 410]) {
      await expect(answering(() => new Response('gone', { status })).read('https://dl.locust.lol/x.sig'), String(status)).resolves.toBeUndefined()
    }
  })

  it('could not tell from any other answer or a failed request: the download is kept for the next check', async () => {
    await expect(answering(() => new Response('busy', { status: 503 })).read('https://dl.locust.lol/x.sig')).rejects.toThrow(/503/)
    await expect(answering(() => { throw new TypeError('proxy refused') }).read('https://dl.locust.lol/x.sig')).rejects.toThrow(/proxy refused/)
  })

  it('reads no more than a kilobyte, and more than that is no signature', async () => {
    await expect(answering(() => new Response('a'.repeat(2048))).read('https://dl.locust.lol/x.sig')).resolves.toBe('')
  })
})

describe('the app updates through these on Windows and on an AppImage', () => {
  const wiring = readFileSync(join(__dirname, 'index.ts'), 'utf8')

  it('a Windows copy and an AppImage copy each download and install through the updater that checks the signature', () => {
    const choice = wiring.slice(wiring.indexOf('const feedUpdater = '), wiring.indexOf('const updates = createUpdateService('))
    expect(choice).toContain("process.platform === 'win32'")
    expect(choice).toContain('new OwnKeyNsisUpdater({ fetchSignature: updaterSignature })')
    expect(choice).toContain('fetchSignature: updaterSignature, ')
    expect(choice).toContain("linuxInstall === 'appimage'")
    expect(choice).toContain('new OwnKeyAppImageUpdater(')
    // The Linux CI's own key is taken only with its feed on this machine (linux-install.ts).
    expect(choice).toContain('linuxUpdateTest?.key')
    expect(wiring).toContain('? feedUpdater\n')
    expect(wiring).not.toContain('const { autoUpdater } = electronUpdater')
  })

  it("reads each signature through electron-updater's own session, where the download itself came from", () => {
    // Chromium's network, with the proxy the system sets, as the download had: Node's fetch has neither.
    const reader = wiring.slice(wiring.indexOf('const updaterSignature = '), wiring.indexOf('const feedUpdater = '))
    expect(reader).toContain(`signatureReader((url, init) => session.fromPartition('${NET_SESSION_NAME}', { cache: false }).fetch(url, init))`)
  })
})
