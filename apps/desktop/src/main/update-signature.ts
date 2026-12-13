import { createPublicKey, verify } from 'node:crypto'

/**
 * AN UPDATE IS LOCUST'S OWN, OR IT IS NOT INSTALLED (13 Dec 2026; the code review's S3, Colin: "our own key").
 *
 * What a copy checks its download against comes from the same place as the download itself: dl.locust.lol's
 * mac-releases.json on a Mac (mac-release.ts), and the feed's sha512 on Windows and Linux (electron-updater).
 * Whoever could change that one bucket could change both, and every copy would install what they put there. So
 * each Mac disk image, Windows installer and Linux AppImage is also signed as it is published, with a key that
 * never leaves the Mac that publishes Locust (_tools/update-signature.mjs, publish-downloads.mjs). A copy checks
 * the signature with the public half below, and installs nothing without one: a Mac before it downloads
 * (mac-self-update.ts), Windows and Linux once the download is down and again before it runs
 * (own-key-updaters.ts, which reads each signature from `<file>.sig` beside the file).
 *
 * What is signed is one short text naming the version, the file's name and its SHA-256, so a signature cannot be
 * carried over to another version, chip or file.
 */

/** The public half of Locust's update-signing key: an Ed25519 key, as DER (SubjectPublicKeyInfo) in base64. */
export const UPDATE_SIGNING_KEY = 'MCowBQYDK2VwAyEAHWP02p/u5jHfO5MeVc4lByOacJNcNQA4HbaYkY/jHCE='

/** The text an update's signature is made over, word for word what _tools/update-signature.mjs signs. */
export function updateManifest(version: string, name: string, sha256: string): string {
  return `locust-update-v1\n${version}\n${name}\n${sha256}\n`
}

/** Whether `signature` (`ed25519:` and its 64 bytes in base64) was made over `manifest` with the key `publicKey`. */
export function updateSignatureHolds(manifest: string, signature: string | undefined, publicKey: string = UPDATE_SIGNING_KEY): boolean {
  const match = signature === undefined ? null : /^ed25519:([A-Za-z0-9+/]{86}==)$/.exec(signature)
  if (match === null) return false
  try {
    const key = createPublicKey({ key: Buffer.from(publicKey, 'base64'), format: 'der', type: 'spki' })
    return key.asymmetricKeyType === 'ed25519' && verify(null, Buffer.from(manifest, 'utf8'), key, Buffer.from(match[1]!, 'base64'))
  } catch {
    return false
  }
}

/** What Settings says when an update is refused for not being signed with Locust's own key. Fixed words only. */
export const NOT_LOCUSTS_OWN = "The update is not signed with Locust's own key, so it was not installed."

/** An update refused for its signature: missing, wrong, or made with another key. The window shows NOT_LOCUSTS_OWN. */
export class NotLocustsOwn extends Error {
  constructor(message: string = NOT_LOCUSTS_OWN) {
    super(message)
    this.name = 'NotLocustsOwn'
  }
}
