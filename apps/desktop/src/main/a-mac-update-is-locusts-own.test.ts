import { createPublicKey, generateKeyPairSync } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

import { publicHalf, signUpdate, updateManifest as releaseStepManifest } from '../../../../_tools/update-signature.mjs'
import { newerMacRelease } from './mac-release.js'
import { UPDATE_SIGNING_KEY, updateManifest, updateSignatureHolds } from './update-signature.js'

/*
 * A MAC UPDATE IS LOCUST'S OWN, OR IT IS NOT INSTALLED (13 Dec 2026; the code review's S3, Colin: "our own key").
 * The release step signs every Mac image with a key kept on the Mac that publishes Locust, and the app checks the
 * signature with the public half before it downloads anything. The updater's side is in a-mac-updates-itself.test.ts.
 */
const newKey = (): string => generateKeyPairSync('ed25519').privateKey.export({ format: 'pem', type: 'pkcs8' }).toString()
const sha = 'ab'.repeat(32)
const NAME = 'Locust-0.884.0-mac-arm64.dmg'

describe("a Mac update is Locust's own", () => {
  it('the release step signs exactly what the app checks', () => {
    const key = newKey()
    expect(releaseStepManifest('0.884.0', NAME, sha)).toBe(updateManifest('0.884.0', NAME, sha))
    const signature = signUpdate(key, '0.884.0', NAME, sha)
    expect(signature).toMatch(/^ed25519:[A-Za-z0-9+/]{86}==$/)
    expect(updateSignatureHolds(updateManifest('0.884.0', NAME, sha), signature, publicHalf(key))).toBe(true)
    expect(updateSignatureHolds(updateManifest('0.884.0', NAME, sha), signature, publicHalf(newKey()))).toBe(false)
    expect(updateSignatureHolds(updateManifest('0.884.0', NAME, sha), undefined, publicHalf(key))).toBe(false)
  })

  it('trusts one Ed25519 public key, built into the app', () => {
    expect(createPublicKey({ key: Buffer.from(UPDATE_SIGNING_KEY, 'base64'), format: 'der', type: 'spki' }).asymmetricKeyType).toBe('ed25519')
    // With no key given, the built-in one decides: a key made anywhere else signs nothing it accepts.
    expect(updateSignatureHolds(updateManifest('0.884.0', NAME, sha), signUpdate(newKey(), '0.884.0', NAME, sha))).toBe(false)
  })

  it('a release names its image and carries its signature to the updater', () => {
    const signature = signUpdate(newKey(), '0.884.0', NAME, sha)
    const image = { name: NAME, browser_download_url: `https://dl.locust.lol/${NAME}`, digest: `sha256:${sha}`, locust_signature: signature }
    expect(newerMacRelease([{ tag_name: '0.884.0', assets: [image] }], '0.883.1', 'arm64')).toMatchObject({ name: NAME, sha256: sha, signature })
    expect(newerMacRelease([{ tag_name: '0.884.0', assets: [{ ...image, locust_signature: 42 }] }], '0.883.1', 'arm64')?.signature).toBeUndefined()
  })

  it('the release step signs each Mac image before any goes up, and only with the key the app trusts', () => {
    const publish = readFileSync(join(__dirname, '../../../../_tools/publish-downloads.mjs'), 'utf8')
    const mac = publish.slice(publish.indexOf('if (macDir !== undefined)'), publish.indexOf('} else if (linuxDir !== undefined)'))
    expect(mac).toContain('signUpdate(key, version, name, sha256)')
    expect(mac.indexOf('signUpdate(')).toBeLessThan(mac.indexOf('await upload(name, file)'))
    expect(mac).toContain('locust_signature: signature')
    const keyCheck = publish.slice(publish.indexOf('function updateSigningKey()'), publish.indexOf('if (macDir !== undefined)'))
    expect(keyCheck).toContain('publicHalf(pem) !== trusted')
    // It reads the trusted key from the app's own source, so the two can never differ.
    const trusted = /UPDATE_SIGNING_KEY = '([A-Za-z0-9+/=]+)'/.exec(readFileSync(join(__dirname, 'update-signature.ts'), 'utf8'))?.[1]
    expect(trusted).toBe(UPDATE_SIGNING_KEY)
    expect(keyCheck).toContain("/UPDATE_SIGNING_KEY = '([A-Za-z0-9+/=]+)'/")
  })
})
