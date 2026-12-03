// The real comparator and ratchet on small made-up trees; no display, Electron or local clock.
import assert from 'node:assert/strict'
import { compare, compareScene } from '../scripts/parity-compare.mjs'
import { ratchet } from '../scripts/parity-ratchet.mjs'

const text = ['Heading', 'Reply text size', 'Code font', 'Terminal faces', 'Plush', 'Sidebar']
const compareOffsets = (ys, xs = [], words = text) => {
  const electron = ys.map((_, i) => ({
    side: 'electron', kind: 'text', region: 'content', text: words[i],
    rect: [300, 150 + i * 30, 120, 20], align: 'left', color: '#ccccccff', ground: '#111111ff'
  }))
  const rust = electron.map((e, i) => ({
    ...e, side: 'rust', rect: [e.rect[0] + (xs[i] ?? 0), e.rect[1] + ys[i], ...e.rect.slice(2)]
  }))
  // Tree insertion order is not reading order.
  return compare(rust, electron.reverse(), 'settings')
}
const rows = (items) => items.map(({ kind, subject, measure }) => [kind, subject, measure])

const cases = {
  a_sustained_step_is_one_item_and_only_its_suffix_is_corrected () {
    assert.deepEqual(rows(compareOffsets([0, 0, 2.5, 2.5, 2.5, 2.5])), [
      ['stepped', 'region:content from Code font', [0, 2.5]]
    ])
    // A step can sit below a whole-region shift. The extra horizontal movement still belongs to that element.
    assert.deepEqual(rows(compareOffsets([8, 8, 10.5, 10.5, 10.5, 10.5], [0, 0, 0, 6])), [
      ['shifted', 'region:content', [0, 8]],
      ['stepped', 'region:content from Code font', [0, 2.5]],
      ['moved', 'Terminal faces', [6, 0]]
    ])
    // A small within-tolerance prefix drift isn't a region shift. An independently moved preceding row
    // (like Settings' How it works link) stays a separate movement rather than naming the common step.
    const appearance = ['Appearance', 'Reply text size', 'How it works', 'Code font', 'Terminal faces', 'Sidebar', 'Send button']
    assert.deepEqual(rows(compareOffsets([0.6, 0.61, 3.06, 2.5, 2.54, 2.54, 0.58], [0, 0, 16], appearance)), [
      ['stepped', 'region:content from Code font', [0, 2.52]],
      ['moved', 'How it works', [16, 3.06]]
    ])
    // Three later elements are enough, even when just one clean element precedes the step.
    assert.deepEqual(rows(compareOffsets([0, 2.5, 2.5, 2.5])), [
      ['stepped', 'region:content from Reply text size', [0, 2.5]]
    ])
  },
  a_single_moved_element_is_not_a_step () {
    assert.deepEqual(rows(compareOffsets([0, 0, 0, 6, 0, 0])), [['moved', 'Terminal faces', [0, 6]]])
    assert.deepEqual(rows(compareOffsets([6, 0, 0, 0, 0, 0])), [['moved', 'Heading', [0, 6]]])
    for (const offsets of [[0, 0, 0, 0, 2.5, 2.5], [0, 0, 0, 3, 4, 1], [0, 0, 2.5, 2.5, 2.5, 9]]) {
      assert.equal(compareOffsets(offsets).some((item) => item.kind === 'stepped'), false)
    }
  },
  a_control_row_is_not_a_step_down_the_reading_flow () {
    const electron = [
      { text: 'Upper', rect: [200, 150, 50, 20] },
      { text: 'One', rect: [200, 180, 50, 20] },
      { text: 'Two', rect: [300, 180, 50, 20] },
      { text: 'Three', rect: [400, 180, 50, 20] }
    ].map(e => ({ ...e, side: 'electron', kind: 'text', region: 'composer', align: 'left', color: '#ccccccff', ground: '#111111ff' }))
    const rust = electron.map((e, i) => ({ ...e, side: 'rust', rect: [e.rect[0] + (i ? 3 : 0), ...e.rect.slice(1)] }))
    const items = compare(rust, electron, 'controls')
    assert.equal(items.some(m => m.kind === 'stepped'), false)
    assert.ok(items.some(m => m.kind === 'shifted' || m.kind === 'moved'), 'the offset must still be reported')
  },
  fixed_word_holders_keep_their_geometry_when_the_fixture_words_change () {
    const foot = 'lc-sidebar > lc-sidebar__footer > lc-connected.lc-connected--beside'
    const composer = 'lc-composer > lc-composer__under > lc-control__anchor > lc-control.lc-control--boxed'
    const ink = '#ccccccff'
    const dom = { elements: [
      { kind: 'text', where: foot, text: '3 agents ready', rect: [170, 750, 80, 15], color: ink },
      { kind: 'text', where: composer, text: 'Edit', rect: [392, 735, 25, 15], color: ink, align: 'center' }
    ] }
    const makeTree = (ready, mode, width) => ({ elements: [
      { key: 'sidebar-ready-words', path: 'app/sidebar/sidebar-footer/sidebar-ready-words', text: ready, rect: [179, 750, 80, 15], color: ink, opacity: 1 },
      { path: 'app/composer-column/mode-chip/#0', text: mode, rect: [395, 735, width, 15], color: '#ffffffff', opacity: 1 }
    ] })
    const older = compareScene(makeTree('0 agents ready', 'Ask', 22), dom, 'rich')
    const newer = compareScene(makeTree('3 agents ready', 'Edit', 24), dom, 'rich')
    assert.deepEqual(older.filter(m => m.kind === 'words').map(m => m.subject).sort(), ['3 agents ready', 'Edit'])
    assert.deepEqual(rows(newer), [
      ['moved', '3 agents ready', [9, 0]],
      ['moved', 'Edit', [3, 0]],
      ['text-colour', 'Edit', ['#ffffffff']]
    ])
    const outcome = ratchet({ rich: older }, { rich: newer }, [])
    assert.deepEqual(outcome.failures, [])
    assert.equal(outcome.gone.length, 2, 'only the fixture words disappear')
  },
  a_step_that_grows_or_flips_is_worse_in_the_ratchet () {
    const results = (n) => ({ settings: compareOffsets([0, 0, n, n, n, n]) })
    const base = results(2.5)
    assert.equal(ratchet(base, results(2.25), []).failures.length, 0, 'a smaller step is better')
    assert.equal(ratchet(base, results(2.75), []).failures.length, 1, 'a growing step is worse even inside the box tolerance')
    assert.equal(ratchet(base, results(-2.25), []).failures.length, 1, 'a step on the opposite side is worse')
    const fixed = ratchet(base, results(0), [])
    assert.equal(fixed.failures.length, 0)
    assert.equal(fixed.gone.length, 1)
  }
}

const names = process.argv.length === 2 ? Object.keys(cases) : process.argv.slice(2)
for (const name of names) {
  cases[name]()
  console.log('passed: ' + name)
}
