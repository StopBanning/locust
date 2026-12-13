import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { createBoxDrafts } from './boxDrafts.js'

/*
 * AN ISSUE OR A COMMAND FILLS THE BOX IT WAS ASKED FROM (follow-up to W4, 13 Dec 2026). Choosing a GitHub issue, or
 * one of the person's own commands, fills the chat box once the host answers -- reading the issue and its pictures,
 * or expanding the command, takes a moment. Opened another conversation meanwhile, the person found the text in THAT
 * conversation's box, over what it held. Now it goes to the conversation it was asked from, as a refused send's words
 * do (#209), and is in the box when that conversation is on screen again.
 */
const app = readFileSync(new URL('./App.tsx', import.meta.url), 'utf8')
const composer = readFileSync(new URL('./components/Composer.tsx', import.meta.url), 'utf8')
const brief = 'Fix the login page (GitHub issue #12)'
const ISSUE_FILL = 'setHandBack({ text: opened.brief, attachments: paths, for: key })'
const COMMAND_FILL = 'setHandBack({ text: answer.text, attachments: [], for: key })'
const ASK_KEEPS_KEY = 'setCommandAsk({ name, source, args, lines: answer.ask, key })'

describe('text filled in once an answer comes', () => {
  it('goes into the box while it is still on the conversation it was asked from', () => {
    const drafts = createBoxDrafts('c_a')
    expect(drafts.fill('c_a', brief, ['shot.png'])).toBe('box')
    // Nothing was kept aside: the box itself took it.
    expect(drafts.move('c_b', brief)).toEqual({ words: '' })
    expect(drafts.move('c_a', '')).toEqual({ words: brief })
  })

  it('waits in the conversation it was asked from when another one is on screen, with its files', () => {
    const drafts = createBoxDrafts('c_b')
    drafts.move('c_a', 'a thought for B')
    // Chosen in A; the person opens B before the issue has been read.
    expect(drafts.move('c_b', '')).toEqual({ words: 'a thought for B' })
    expect(drafts.fill('c_a', brief, ['shot.png'])).toBe('kept')
    // B's box is as it was; A has the text and its picture.
    expect(drafts.move('c_a', 'a thought for B')).toEqual({ words: brief, back: { files: ['shot.png'] } })
    expect(drafts.move('c_b', brief)).toEqual({ words: 'a thought for B' })
    // Given back once: after that it is A's draft like any other.
    expect(drafts.move('c_a', '')).toEqual({ words: brief })
  })

  it('goes into the box when it was asked from a starting row, which is gone once its run takes an id', () => {
    const drafts = createBoxDrafts('pending:1')
    drafts.move('c_new', '')
    expect(drafts.fill('pending:1', brief, [])).toBe('box')
  })

  it('takes the place of what was in that box, as it does in the box on screen', () => {
    const drafts = createBoxDrafts('c_a')
    drafts.move('c_b', 'half a sentence')
    expect(drafts.fill('c_a', brief, [])).toBe('kept')
    expect(drafts.move('c_a', '')).toEqual({ words: brief, back: { files: [] } })
  })
})

describe('the window', () => {
  it('fills an issue into the box of the conversation it was chosen in', () => {
    const at = app.indexOf('const chooseIssue = (number: number): void =>')
    expect(at).toBeGreaterThan(0)
    const choose = app.slice(at, at + 1500)
    const key = choose.indexOf('const key = draftKeyRef.current')
    expect(key).toBeGreaterThan(0)
    // Taken before the host is asked, so a switch meanwhile does not change it.
    expect(key).toBeLessThan(choose.indexOf('githubIssues?.open(number)'))
    expect(choose).toContain(ISSUE_FILL)
  })

  it('fills a command into the box of the conversation it was chosen in, a yes asked on the way included', () => {
    const choose = app.slice(app.indexOf('const chooseOwnCommand = '), app.indexOf('const allowCommandAsk = '))
    expect(choose.indexOf('const key = draftKeyRef.current')).toBeGreaterThan(0)
    expect(choose.indexOf('const key = draftKeyRef.current')).toBeLessThan(choose.indexOf('bridge.expand('))
    expect(choose).toContain(ASK_KEEPS_KEY)
    expect(choose).toContain('applyOwnCommand(answer, key)')
    const allow = app.slice(app.indexOf('const allowCommandAsk = '), app.indexOf('const runOwnCommand = '))
    expect(allow).toContain('applyOwnCommand(answer, pending.key)')
    const apply = app.slice(app.indexOf('const applyOwnCommand = '), app.indexOf('const chooseOwnCommand = '))
    expect(apply).toContain(COMMAND_FILL)
  })

  it('has the box ask the drafts where filled text goes before it puts it in', () => {
    const at = composer.indexOf('if (handBack === undefined) return')
    expect(at).toBeGreaterThan(0)
    const effect = composer.slice(at, composer.indexOf('[handBack', at))
    const asked = effect.indexOf("drafts.fill(handBack.for, handBack.text, handBack.attachments) === 'kept'")
    expect(asked).toBeGreaterThan(0)
    expect(effect.indexOf('setValue(handBack.text)')).toBeGreaterThan(asked)
    expect(effect).toContain('The issue or command you chose is in the box of the conversation you chose it in.')
  })
})
