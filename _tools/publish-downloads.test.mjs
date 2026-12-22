import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'
import { publishDownloads } from './publish-downloads.mjs'

// Runs in the release gate (Vitest) and as a dependency-free offline witness.
const { test } = await import(process.env.VITEST ? 'vitest' : 'node:test')
const macToolsStandIn = process.platform === 'win32' ? test.skip : test

const version = '1.2.3'
const name = (arch) => `Locust-${version}-mac-${arch}.dmg`
const images = [name('arm64'), name('x64')]
const manifest = `Locust-${version}-mac.json`
const contents = ['a small arm64 image\n', 'a small x64 image\n']
const hash = (bytes) => createHash('sha256').update(bytes).digest('hex')

function folder(t) {
  const path = mkdtempSync(join(tmpdir(), 'locust-release-fixture-'))
  const clean = () => rmSync(path, { recursive: true, force: true })
  if (t.after) t.after(clean)
  else t.onTestFinished(clean)
  return path
}

function stamp(dir, image, change = {}) {
  const path = join(dir, image)
  writeFileSync(`${path}.locust-app.json`, JSON.stringify({
    locust_app: 'rust', name: image, sha256: hash(readFileSync(path)), ...change,
  }))
}

function recorder(dir, onUpload = () => {}) {
  const steps = []
  const uploads = new Map()
  const signs = []
  return {
    steps, uploads, signs,
    run: () => publishDownloads([version, '--mac', dir], {
      signingKey() {
        steps.push('load signing service')
        return null // The fixture never opens, creates, or uses a signing key.
      },
      signUpdate(key, ...fields) {
        assert.equal(key, null)
        steps.push(`sign ${fields[1]}`)
        signs.push(fields)
        return 'fixture-signature'
      },
      upload(key, file) {
        steps.push(`upload ${key}`)
        uploads.set(key, readFileSync(file))
        onUpload(key, file)
      },
    }),
  }
}

function fixture(t, onUpload) {
  const dir = folder(t)
  // Deliberately prepare x64 first; sorted upload order is part of the old format.
  for (const i of [1, 0]) writeFileSync(join(dir, images[i]), contents[i])
  return { dir, ...recorder(dir, onUpload) }
}

function expectBothSignedBeforeAnyUpload(f) {
  assert.deepEqual(f.signs, images.map((image, i) => [version, image, hash(contents[i])]))
  assert.deepEqual(f.steps, [
    'load signing service', ...images.map((image) => `sign ${image}`),
    ...images.map((image) => `upload ${image}`), `upload ${manifest}`,
  ])
}

test('unmarked Electron images retain the exact existing artifact list', async (t) => {
  const f = fixture(t)
  await f.run()
  expectBothSignedBeforeAnyUpload(f)
  // Old publisher layout, including property order, indentation and trailing newline.
  const expected = `{
  "tag_name": "${version}",
  "draft": false,
  "prerelease": false,
  "assets": [
    {
      "name": "${images[0]}",
      "browser_download_url": "https://dl.locust.lol/${images[0]}",
      "size": ${Buffer.byteLength(contents[0])},
      "digest": "sha256:${hash(contents[0])}",
      "locust_signature": "fixture-signature"
    },
    {
      "name": "${images[1]}",
      "browser_download_url": "https://dl.locust.lol/${images[1]}",
      "size": ${Buffer.byteLength(contents[1])},
      "digest": "sha256:${hash(contents[1])}",
      "locust_signature": "fixture-signature"
    }
  ]
}
`
  assert.equal(f.uploads.get(manifest).toString(), expected)
})

test('matching receipts label both Rust images and leave the signed fields unchanged', async (t) => {
  const f = fixture(t)
  for (const image of images) stamp(f.dir, image)
  await f.run()
  expectBothSignedBeforeAnyUpload(f)
  assert.deepEqual(JSON.parse(f.uploads.get(manifest)).assets, images.map((image, i) => ({
    name: image, browser_download_url: `https://dl.locust.lol/${image}`, size: contents[i].length,
    digest: `sha256:${hash(contents[i])}`, locust_signature: 'fixture-signature', locust_app: 'rust',
  })))
})

test('uploads and signs the checked copies even if a build replaces the source paths', async (t) => {
  const f = fixture(t, (key) => {
    if (key === images[0]) writeFileSync(join(f.dir, images[1]), 'different bytes')
  })
  for (const image of images) stamp(f.dir, image)
  await f.run()
  expectBothSignedBeforeAnyUpload(f)
  assert.deepEqual(images.map((image) => f.uploads.get(image).toString()), contents)
})

for (const image of images) {
  test(`refuses a mixed family before any signing or upload (${image})`, async (t) => {
    const f = fixture(t)
    stamp(f.dir, image)
    await assert.rejects(f.run(), /do not both hold the same app/)
    assert.deepEqual(f.steps, [])
  })
}

test('refuses a changed second image before signing or uploading the first', async (t) => {
  const f = fixture(t)
  for (const image of images) stamp(f.dir, image)
  writeFileSync(join(f.dir, images[1]), 'different bytes')
  await assert.rejects(f.run(), /does not match the image/)
  assert.deepEqual(f.steps, [])
})

test('existing but unreadable or wrong evidence is not silently treated as Electron', async (t) => {
  for (const fill of [
    (dir, image) => writeFileSync(join(dir, `${image}.locust-app.json`), '{'),
    ...(process.platform === 'win32' ? [] : [(dir, image) => symlinkSync('missing-receipt', join(dir, `${image}.locust-app.json`))]),
    (dir, image) => stamp(dir, image, { locust_app: 'other' }),
    (dir, image) => stamp(dir, image, { name: images[0] }),
  ]) {
    const f = fixture(t)
    stamp(f.dir, images[0])
    fill(f.dir, images[1])
    await assert.rejects(f.run(), /app receipt/)
    assert.deepEqual(f.steps, [])
  }
})

function fakeBundler(t) {
  const root = folder(t)
  const native = join(root, 'apps', 'native')
  const scripts = join(native, 'scripts')
  const bin = join(root, 'bin')
  const out = join(root, 'out')
  for (const path of [scripts, bin, join(root, 'toolchain', 'share', 'doc', 'rust')]) mkdirSync(path, { recursive: true })
  writeFileSync(join(native, 'Cargo.toml'), `[package]\nversion = "${version}"\n`)
  writeFileSync(join(root, 'THIRD_PARTY_NOTICES.md'), 'Fixture notices\n')
  writeFileSync(join(root, 'CHANGELOG.md'), 'Fixture changelog\n')
  writeFileSync(join(root, 'toolchain', 'share', 'doc', 'rust', 'COPYRIGHT-library.html'), 'Fixture standard library notices\n')
  copyFileSync(new URL('../apps/native/scripts/bundle-mac.sh', import.meta.url), join(scripts, 'bundle-mac.sh'))
  writeFileSync(join(scripts, 'rust-notices.py'), 'import sys\nif sys.argv[1] == "--app":\n    open(sys.argv[2], "w").write("Fixture Rust notices\\n")\n')
  // Bundle contents are checked separately; this fixture exercises the publisher.
  writeFileSync(join(scripts, 'check-mac-bundle.py'), '')
  const stub = (command, body) => writeFileSync(join(bin, command), `#!/bin/sh\nset -e\n${body}\n`, { mode: 0o755 })
  stub('rustc', 'printf "%s\\n" "$FIXTURE/toolchain"')
  stub('cargo', 'mkdir -p "$CARGO_TARGET_DIR/product"; printf image > "$CARGO_TARGET_DIR/product/locust-native"; chmod +x "$CARGO_TARGET_DIR/product/locust-native"')
  stub('uname', 'printf "%s\\n" "$ARCH"')
  for (const command of ['strip', 'codesign', 'sips']) stub(command, ':')
  stub('iconutil', 'for last do :; done; printf icon > "$last"')
  stub('ditto', 'cp -R "$1" "$2"')
  stub('hdiutil', '[ "${FAIL_PACK:-}" != 1 ] || exit 1; for last do :; done; printf "image from %s\\n" "$ARCH" > "$last"')
  return {
    out,
    run(arch, fail = false) {
      return spawnSync('sh', [join(scripts, 'bundle-mac.sh'), '--release', '--out', out], {
        env: { ...process.env, PATH: `${bin}${delimiter}${process.env.PATH}`, FIXTURE: root,
          CARGO_TARGET_DIR: join(root, 'target'), ARCH: arch, FAIL_PACK: fail ? '1' : '' },
        encoding: 'utf8',
      })
    },
  }
}

macToolsStandIn('the real bundle command hands both finished image receipts to the publisher', async (t) => {
  const f = fakeBundler(t)
  for (const arch of ['arm64', 'x86_64']) {
    const packed = f.run(arch)
    assert.equal(packed.status, 0, packed.stderr)
  }
  const publish = recorder(f.out)
  await publish.run()
  assert.deepEqual(JSON.parse(publish.uploads.get(manifest)).assets.map((asset) => asset.locust_app), ['rust', 'rust'])
})

macToolsStandIn('an unsuccessful pack cannot leave a release receipt for an image it did not make', (t) => {
  const f = fakeBundler(t)
  const packed = f.run('arm64', true)
  assert.equal(packed.status, 1)
  assert.match(packed.stderr, /disk image could not be made/)
  assert.deepEqual(readdirSync(f.out), ['Locust.app'])
})
