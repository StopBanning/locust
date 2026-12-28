import assert from 'node:assert/strict'
import { test } from 'node:test'
import { parsePseudoContent, placePseudoText } from './electron-refs.mjs'

test('reads one visible CSS string, including CSS escapes', () => {
  assert.equal(parsePseudoContent('"›"'), '›')
  assert.equal(parsePseudoContent(String.raw`"\203a "`), '›')
  assert.equal(parsePseudoContent(String.raw`'a\'b'`), "a'b")
  for (const value of ['none', 'normal', '""', '" "', '"\u200b"', 'counter(row)', 'attr(title)',
    'url("image.png")', '"one" "two"', '"›" / "next"']) {
    assert.equal(parsePseudoContent(value), undefined, value)
  }
})

const box = { left: 20, top: 10, right: 120, bottom: 30 }

test('uses the positioned host padding box when both axes have an inset', () => {
  const input = { kind: 'absolute', box, width: 10, height: 12 }
  assert.deepEqual(placePseudoText({ ...input, sides: { left: 2, top: 3 } }),
    { x: 22, y: 13, width: 10, height: 12 })
  assert.deepEqual(placePseudoText({ ...input, sides: { right: 4, bottom: 2 } }),
    { x: 106, y: 16, width: 10, height: 12 })
  assert.equal(placePseudoText({ ...input, sides: { left: 2 } }), undefined)
})

test('places the 10px Settings chevron beside its label and rotates its box', () => {
  const input = { kind: 'flex', box, width: 10, height: 12, neighbor: { left: 36, right: 96 }, gap: 6 }
  assert.deepEqual(placePseudoText({ ...input, before: true }),
    { x: 20, y: 14, width: 10, height: 12 })
  assert.deepEqual(placePseudoText({ ...input, before: false }),
    { x: 102, y: 14, width: 10, height: 12 })
  assert.deepEqual(placePseudoText({ ...input, before: true, matrix: [0, 1, -1, 0, 0, 0], origin: [5, 6] }),
    { x: 19, y: 15, width: 12, height: 10 })
  assert.equal(placePseudoText({ ...input, before: true, gap: 20 }), undefined)
  assert.equal(placePseudoText({ ...input, before: true, width: NaN }), undefined)
  assert.equal(placePseudoText({ ...input, before: true, neighbor: undefined }), undefined)
})
