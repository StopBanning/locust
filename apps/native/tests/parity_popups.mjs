import assert from 'node:assert/strict'
import test from 'node:test'
import { compareScene } from '../scripts/parity-compare.mjs'

const refPanel = 'lc-composer > lc-composer__context > lc-menu.lc-menu--right'
const host = 'window/composer-column'
const refHost = 'lc-composer > lc-composer__group'

function dumps ({ popup = true, anchored = true, delta = [0, 0] } = {}) {
  const native = { viewport: [800, 600], elements: [] }
  const electron = { elements: [] }
  const add = (text, [x, y], [dx, dy], where, path) => {
    const paint = { text, color: '#ffffff', ground: '#000000' }
    native.elements.push({ ...paint, path, role: 'text', opacity: 1, rect: [x + dx, y + dy, 70, 14] })
    electron.elements.push({ ...paint, where, kind: 'text', rect: [x, y, 70, 14] })
  }
  for (let n = 0; n < 6; n++) add('Control ' + n, [60 + n * 90, 540], [1, -1], refHost, host + '/control-' + n)
  if (popup) {
    const nativePanel = (anchored ? host : 'window/overlay') + '/context-ring-menu'
    for (let n = 0; n < 10; n++) add('Reading ' + n, [500, 150 + n * 35], delta, refPanel + ' > lc-menu__item', nativePanel + '/reading-' + n)
  }
  return compareScene(native, electron, 'context-menu')
}

test('a_popup_inside_the_composer_does_not_change_its_median', () => {
  const closed = dumps({ popup: false })
  assert.deepEqual(closed.shifts.composer, { dx: 1, dy: -1, matched: 6 })
  for (const anchored of [false, true]) {
    const open = dumps({ anchored, delta: [45, -60] })
    assert.deepEqual(open.shifts.composer, closed.shifts.composer)
    assert.deepEqual(open.shifts['context-popup'], { dx: 45, dy: -60, matched: 10 })
    assert.equal(open.filter((m) => m.region === 'composer').length, 0)
  }
})

test('a_popup_moved_as_a_whole_is_one_shift_in_its_own_region', () => {
  assert.equal(dumps().length, 0)
  const rows = dumps({ delta: [45, -60] })
  assert.deepEqual(rows.map(({ kind, region, subject, measure }) => ({ kind, region, subject, measure })), [
    { kind: 'shifted', region: 'context-popup', subject: 'region:context-popup', measure: [45, -60] }
  ])
})

test('a_text_boxs_spoken_name_is_not_a_difference_and_a_buttons_still_is', () => {
  const named = (role) => {
    const at = { path: host + '/named', opacity: 1, rect: [60, 540, 70, 14], fill: '#00000000', ground: '#000000' }
    return compareScene({ viewport: [800, 600], elements: [{ ...at, role, label: 'Message', text: '' }] }, { elements: [] }, 'thread-end')
      .map(({ kind, subject }) => ({ kind, subject }))
  }
  assert.deepEqual(named('textbox'), [])
  assert.deepEqual(named('searchbox'), [])
  assert.deepEqual(named('button'), [{ kind: 'extra', subject: 'label:Message' }])
})
