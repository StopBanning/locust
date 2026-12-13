// An update is Locust's own (13 Dec 2026, the code review's S3): the release step's half. Every Mac disk image,
// Windows installer and Linux AppImage is signed as it is published (publish-downloads.mjs) with the Ed25519 key
// kept on the Mac that publishes Locust, and each copy checks that signature with the public half before it
// installs an update (apps/desktop/src/main/update-signature.ts). The key never leaves that Mac: never commit,
// upload or print it.

import { createPrivateKey, createPublicKey, sign } from 'node:crypto'
import { homedir } from 'node:os'
import { join } from 'node:path'

/** Where the private key is kept, on the Mac that publishes Locust only. */
export const UPDATE_SIGNING_KEY_FILE = process.env.LOCUST_UPDATE_SIGNING_KEY ?? join(homedir(), '.config', 'locust-release', 'update-signing-ed25519.pem')

/** The text an update's signature is made over: the app's `updateManifest`, word for word. */
export function updateManifest(version, name, sha256) {
  return `locust-update-v1\n${version}\n${name}\n${sha256}\n`
}

function ed25519(keyPem) {
  const key = createPrivateKey(keyPem)
  if (key.asymmetricKeyType !== 'ed25519') throw new Error('the update-signing key is not an Ed25519 key')
  return key
}

/** `ed25519:` and the signature in base64, made with the private key `keyPem` (PKCS#8 PEM). */
export function signUpdate(keyPem, version, name, sha256) {
  return `ed25519:${sign(null, Buffer.from(updateManifest(version, name, sha256), 'utf8'), ed25519(keyPem)).toString('base64')}`
}

/** What goes up as `<file>.sig` beside a Windows installer or Linux AppImage: its signature, on one line. */
export function signatureFile(keyPem, version, name, sha256) {
  return `${signUpdate(keyPem, version, name, sha256)}\n`
}

/** The public half of `keyPem` as the app holds it (`UPDATE_SIGNING_KEY`): DER, SubjectPublicKeyInfo, in base64. */
export function publicHalf(keyPem) {
  return createPublicKey(ed25519(keyPem)).export({ format: 'der', type: 'spki' }).toString('base64')
}
