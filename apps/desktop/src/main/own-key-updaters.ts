import { createHash } from 'node:crypto'
import { closeSync, openSync, readSync } from 'node:fs'
import { open, unlink } from 'node:fs/promises'
import { basename } from 'node:path'

import electronUpdater, { type ResolvedUpdateFileInfo, type UpdateDownloadedEvent } from 'electron-updater'

import { NotLocustsOwn, UPDATE_SIGNING_KEY, updateManifest, updateSignatureHolds } from './update-signature.js'

/*
 * A WINDOWS OR LINUX UPDATE IS LOCUST'S OWN, OR IT IS NOT INSTALLED (13 Dec 2026; the code review's S3, Colin:
 * "our own key"). The Mac's side is mac-self-update.ts.
 *
 * electron-updater checks a download against the sha512 the feed states, and the feed comes from the same place
 * as the download: whoever could change one could change both. So each Windows installer and Linux AppImage is
 * signed as it is published (_tools/publish-downloads.mjs), and its signature is put up beside it as `<file>.sig`.
 * These are electron-updater's own updaters with two changes:
 *
 * - A download is offered (`update-downloaded`, which is when Settings shows Restart and install) only once the
 *   signature beside it holds for its version, its file name and its SHA-256. One that is missing or wrong is
 *   deleted and refused with `NotLocustsOwn`. A signature that could not be read (offline, a server error) is no
 *   refusal: the download stays, and the next check looks again.
 * - `install()`, the one call both Restart and install and the install at quit go through, runs only the bytes
 *   whose signature held. A file changed on disk after the check is refused there.
 */

const { AppImageUpdater, NsisUpdater } = electronUpdater

type AppAdapter = ConstructorParameters<typeof NsisUpdater>[1]

export interface OwnKeyOptions {
  /** The public key a signature must be made with: Locust's own (update-signature.ts) unless a test gives one. */
  readonly updateKey?: string
  /**
   * The text of the `.sig` at `url`, or undefined when there is none there. Throws when it could not tell.
   * The app's reads through electron-updater's own session (index.ts, `signatureReader`).
   */
  readonly fetchSignature: (url: string) => Promise<string | undefined>
}

/** A request with the WHATWG fetch's shape: Electron's `session.fetch` in the app, Node's own in a test. */
export type SignatureFetch = (url: string, init: { readonly signal: AbortSignal }) => Promise<Response>

/** How long a signature may take to come: it is under a hundred bytes. */
const SIGNATURE_WAIT_MS = 15_000
/** More than this is not a signature, so no more of it is read. */
const SIGNATURE_MOST_BYTES = 1024

/**
 * Reads a signature through `request`. The app gives it electron-updater's own session (index.ts), so the
 * signature comes over the same network as the download, with the proxy the system sets: Node's fetch has no
 * such proxy, and a copy behind one downloaded every update and could never read its signature.
 */
export function signatureReader(request: SignatureFetch): (url: string) => Promise<string | undefined> {
  return async (url) => {
    const answer = await request(url, { signal: AbortSignal.timeout(SIGNATURE_WAIT_MS) })
    // None there: an update published without one, or one taken away.
    if (answer.status === 404 || answer.status === 410) return undefined
    if (!answer.ok) throw new Error(`the signature beside the update answered HTTP ${String(answer.status)}`)
    const reader = answer.body?.getReader()
    const chunks: Uint8Array[] = []
    let size = 0
    for (let part = await reader?.read(); part !== undefined && !part.done; part = await reader?.read()) {
      size += part.value.byteLength
      if (size > SIGNATURE_MOST_BYTES) {
        await reader?.cancel()
        return ''
      }
      chunks.push(part.value)
    }
    return Buffer.concat(chunks).toString('utf8')
  }
}

/** Closed before it answers, so a refused download can be deleted at once on Windows too. */
async function sha256Of(path: string): Promise<string> {
  const hash = createHash('sha256')
  const file = await open(path, 'r')
  try {
    const chunk = Buffer.allocUnsafe(1024 * 1024)
    for (;;) {
      const { bytesRead } = await file.read(chunk, 0, chunk.length, null)
      if (bytesRead === 0) break
      hash.update(chunk.subarray(0, bytesRead))
    }
  } finally {
    await file.close()
  }
  return hash.digest('hex')
}

/** The same, at once: `install()` must answer before the app quits. Undefined when the file cannot be read. */
function sha256Now(path: string): string | undefined {
  let handle: number | undefined
  try {
    handle = openSync(path, 'r')
    const hash = createHash('sha256')
    const chunk = Buffer.allocUnsafe(1024 * 1024)
    for (let read = readSync(handle, chunk); read > 0; read = readSync(handle, chunk)) hash.update(chunk.subarray(0, read))
    return hash.digest('hex')
  } catch {
    return undefined
  } finally {
    if (handle !== undefined) closeSync(handle)
  }
}

/** What both updaters share: the look at each download, and which bytes were found to be Locust's own. */
class OwnKey {
  /** The SHA-256 of each download whose signature held, with the text that was signed. */
  private readonly held = new Map<string, string>()

  constructor(private readonly options: OwnKeyOptions) {}

  /**
   * Offers `event` through `offer` if its signature holds; otherwise deletes the download and refuses it through
   * `fail`. `files` are the update's files with where each was downloaded from.
   */
  async offer(event: UpdateDownloadedEvent, files: () => readonly ResolvedUpdateFileInfo[], offer: () => void, fail: (error: Error) => void): Promise<void> {
    let own: boolean
    try {
      own = await this.holds(event, files())
    } catch (error) {
      fail(new Error(`Locust could not check the update's signature: ${error instanceof Error ? error.message : String(error)}`))
      return
    }
    if (own) {
      offer()
      return
    }
    await unlink(event.downloadedFile).catch(() => undefined)
    fail(new NotLocustsOwn())
  }

  /** Whether the file at `path` is, byte for byte, a download whose signature held. */
  installs(path: string): boolean {
    const sha256 = sha256Now(path)
    return sha256 !== undefined && this.held.has(sha256)
  }

  private async holds(event: UpdateDownloadedEvent, files: readonly ResolvedUpdateFileInfo[]): Promise<boolean> {
    // The name the release step signed: the file's own on dl.locust.lol, which electron-updater keeps it under.
    const name = basename(event.downloadedFile)
    const sha256 = await sha256Of(event.downloadedFile)
    const manifest = updateManifest(event.version, name, sha256)
    // A download already checked in this run, found again in electron-updater's folder by a later check.
    if (this.held.get(sha256) === manifest) return true
    const from = files.find((file) => basename(decodeURIComponent(file.url.pathname)) === name)
    if (from === undefined) return false
    const at = new URL(from.url.href)
    at.pathname = `${at.pathname}.sig`
    const signature = await this.options.fetchSignature(at.href)
    if (!updateSignatureHolds(manifest, signature?.trim(), this.options.updateKey ?? UPDATE_SIGNING_KEY)) return false
    this.held.set(sha256, manifest)
    return true
  }
}

/** Windows: electron-updater's NSIS updater, installing only what Locust signed. */
export class OwnKeyNsisUpdater extends NsisUpdater {
  private readonly ownKey: OwnKey

  constructor(own: OwnKeyOptions, app?: AppAdapter) {
    super(null, app)
    this.ownKey = new OwnKey(own)
  }

  protected override dispatchUpdateDownloaded(event: UpdateDownloadedEvent): void {
    void this.ownKey.offer(event, () => this.updateInfoAndProvider?.provider.resolveFiles(event) ?? [], () => { super.dispatchUpdateDownloaded(event) }, (error) => { this.dispatchError(error) })
  }

  override install(isSilent?: boolean, isForceRunAfter?: boolean): boolean {
    const path = this.installerPath
    if (path !== null && !this.ownKey.installs(path)) {
      this.dispatchError(new NotLocustsOwn())
      return false
    }
    return super.install(isSilent, isForceRunAfter)
  }

  /**
   * electron-updater quits only when the installer started. Locust calls this once it has already shut down for
   * the install (index.ts, `quitFinaliser`), so a refused install still quits, on the version already here,
   * rather than leave a window whose missions and servers are stopped.
   */
  override quitAndInstall(isSilent?: boolean, isForceRunAfter?: boolean): void {
    super.quitAndInstall(isSilent, isForceRunAfter)
    if (!this.quitAndInstallCalled) this.app.quit()
  }
}

/** Linux, a copy run as an AppImage: electron-updater's AppImage updater, installing only what Locust signed. */
export class OwnKeyAppImageUpdater extends AppImageUpdater {
  private readonly ownKey: OwnKey

  constructor(own: OwnKeyOptions, app?: AppAdapter) {
    super(null, app)
    this.ownKey = new OwnKey(own)
  }

  protected override dispatchUpdateDownloaded(event: UpdateDownloadedEvent): void {
    void this.ownKey.offer(event, () => this.updateInfoAndProvider?.provider.resolveFiles(event) ?? [], () => { super.dispatchUpdateDownloaded(event) }, (error) => { this.dispatchError(error) })
  }

  override install(isSilent?: boolean, isForceRunAfter?: boolean): boolean {
    const path = this.installerPath
    if (path !== null && !this.ownKey.installs(path)) {
      this.dispatchError(new NotLocustsOwn())
      return false
    }
    return super.install(isSilent, isForceRunAfter)
  }

  /** As the Windows one's: a refused install still quits. */
  override quitAndInstall(isSilent?: boolean, isForceRunAfter?: boolean): void {
    super.quitAndInstall(isSilent, isForceRunAfter)
    if (!this.quitAndInstallCalled) this.app.quit()
  }
}
