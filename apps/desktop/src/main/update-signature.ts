import { createPublicKey, verify } from 'node:crypto'

/**
 * A MAC UPDATE IS LOCUST'S OWN, OR IT IS NOT INSTALLED (13 Dec 2026; the code review's S3, Colin: "our own key").
 *
 * The size and SHA-256 a Mac copy checks its download against come from the same place as the download itself:
 * dl.locust.lol's mac-releases.json (mac-release.ts). Whoever could change that one bucket could change both, and
 * every Mac copy would install what they put there. So each disk image is also signed as it is published, with a
 * key that never leaves the Mac that publishes Locust (_tools/update-signature.mjs, publish-downloads.mjs --mac).
 * A copy checks the signature with the public half below before it downloads anything, and installs nothing
 * without one (mac-self-update.ts).
 *
 * What is signed is one short text naming the version, the image's file name and its SHA-256, so a signature
 * cannot be carried over to another version, chip or file.
 */

/** The public half of Locust's update-signing key: an Ed25519 key, as DER (SubjectPublicKeyInfo) in base64. */
export const UPDATE_SIGNING_KEY = 'MCowBQYDK2VwAyEAHWP02p/u5jHfO5MeVc4lByOacJNcNQA4HbaYkY/jHCE='

/** The text a Mac image's signature is made over, word for word what _tools/update-signature.mjs signs. */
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
