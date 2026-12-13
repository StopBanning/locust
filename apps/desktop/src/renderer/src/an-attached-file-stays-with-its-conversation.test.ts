import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { createBoxDrafts } from './boxDrafts.js'

/*
 * AN ATTACHED FILE STAYS WITH ITS CONVERSATION (follow-up to W4, 13 Dec 2026). Words typed and not sent have stayed
 * with their conversation since 0.551; the files attached beside them did not. A file attached in A rode along when
 * the person opened B, and went with B's next message -- a file nobody asked B for. Now the files stay with the
 * words, and come back when their conversation is on screen again.
 */
const composer = readFileSync(new URL('./components/Composer.tsx', import.meta.url), 'utf8')

describe('files attached in the box', () => {
  it('stay with the conversation they were attached in', () => {
    const drafts = createBoxDrafts('c_a')
    // Attached in A; the person opens B, which has nothing attached.
    expect(drafts.move('c_b', 'look at this', ['notes.md'])).toEqual({ words: '' })
    // Back in A: the words and the file.
    expect(drafts.move('c_a', '', [])).toEqual({ words: 'look at this', files: ['notes.md'] })
  })

  it('stay even with no words beside them', () => {
    const drafts = createBoxDrafts('c_a')
    drafts.move('c_b', '', ['shot.png'])
    expect(drafts.move('c_a', '', [])).toEqual({ words: '', files: ['shot.png'] })
  })

  it('are forgotten once taken off before leaving', () => {
    const drafts = createBoxDrafts('c_a')
    drafts.move('c_b', '', ['shot.png'])
    drafts.move('c_a', '', [])
    // Removed in A, then away again.
    drafts.move('c_b', '', [])
    expect(drafts.move('c_a', '', [])).toEqual({ words: '' })
  })

  it('stay in the box when a new conversation takes its id while starting', () => {
    const drafts = createBoxDrafts('new')
    drafts.move('pending:1', '', [])
    // Typed and attached while it starts: still the same conversation, so the box is left as it is.
    expect(drafts.move('c_new', 'and this', ['more.md'])).toBeUndefined()
  })

  it('come back beside the files of a send from there that did not start', () => {
    const drafts = createBoxDrafts('c_a')
    drafts.move('c_b', '', ['first.md'])
    drafts.move('c_a', '', [])
    const send = drafts.send()
    drafts.move('c_b', '', ['second.md'])
    expect(drafts.handBack(send, { words: 'the words', files: ['sent.md'] })).toBe('kept')
    expect(drafts.move('c_a', '', [])).toEqual({ words: 'the words', files: ['second.md'], back: { files: ['sent.md'] } })
  })
})

describe('an issue or command filled into another conversation', () => {
  it('takes the place of the files that were attached there, as of its words', () => {
    const drafts = createBoxDrafts('c_a')
    // Attached in A; the issue is chosen in A, then the person opens B before it has been read.
    drafts.move('c_b', 'old words', ['old.md'])
    expect(drafts.fill('c_a', 'Fix the login page', ['shot.png'])).toBe('kept')
    expect(drafts.move('c_a', '', [])).toEqual({ words: 'Fix the login page', back: { files: ['shot.png'] } })
  })
})

describe('the box', () => {
  it('tells the drafts what is attached as it moves, and shows what the conversation it arrives at had', () => {
    expect(composer).toContain('const arrival = drafts.move(draftKey, valueNow.current, attachedNow.current)')
    const at = composer.indexOf('const arrival = drafts.move(')
    const effect = composer.slice(at, composer.indexOf('}, [draftKey, drafts])', at))
    // Every arrival sets the files: a conversation with none shows none, rather than the last one's.
    expect(effect).toContain('setAttached([...new Set([...(arrival.files ?? []), ...(arrival.back?.files ?? [])])])')
    expect(effect).not.toContain('setAttached(arrival.back.files)')
  })
})
