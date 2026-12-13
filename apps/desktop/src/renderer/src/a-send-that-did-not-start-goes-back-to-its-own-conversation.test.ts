import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { createBoxDrafts, withWordsBack } from './boxDrafts.js'

/*
 * A SEND THAT DID NOT START GOES BACK TO ITS OWN CONVERSATION (review 13 Dec 2026, W4). The box clears on Send and
 * gets the words back when the host says nothing started. A person who opened another conversation while the send
 * was starting got them in THAT conversation's box, with the files and the reason, over what it held. Now they go
 * back to the conversation they were typed in, and come back into the box when that conversation is on screen again.
 *
 * Each case follows the keys the window really gives the box (App.tsx, composerDraftKey): a reply stays under its
 * conversation while it starts; a new conversation, or a message to another teammate, shows its own starting row
 * (`pending:N`) until it takes an id -- or, refused, until the window puts back what that row replaced.
 */
const composer = readFileSync(new URL('./components/Composer.tsx', import.meta.url), 'utf8')
const WHY = 'Not sent: the monthly limit is reached. Your message is back in the box.'
const words = 'fix the login page'

describe('a send that did not start', () => {
  it('goes back to the conversation it was typed in, never into the box of the one on screen', () => {
    const drafts = createBoxDrafts('c_b')
    drafts.move('c_a', 'a thought for B')
    const send = drafts.send()
    // A reply stays under its conversation while it starts. The person opens B before the host answers.
    expect(drafts.move('c_b', '')).toEqual({ words: 'a thought for B' })
    expect(drafts.handBack(send, { words, files: ['notes.md'], why: WHY })).toBe('kept')
    // Back in A: its words, its file and the reason.
    expect(drafts.move('c_a', 'a thought for B')).toEqual({ words, back: { files: ['notes.md'], why: WHY } })
    // And B kept its own.
    expect(drafts.move('c_b', words)).toEqual({ words: 'a thought for B' })
  })

  it('from a new conversation, waits in the new conversation box when another one was opened meanwhile', () => {
    const drafts = createBoxDrafts('c_b')
    drafts.move('new', 'a thought for B')
    const send = drafts.send()
    // Its starting row takes the screen, then the person opens B, whose own words are there.
    drafts.move('pending:1', '')
    expect(drafts.move('c_b', '')).toEqual({ words: 'a thought for B' })
    expect(drafts.handBack(send, { words, files: [], why: WHY })).toBe('kept')
    expect(drafts.move('new', 'a thought for B')).toEqual({ words, back: { files: [], why: WHY } })
  })

  it('comes back into the box while the box is still on its conversation, a new one included', () => {
    // Refused while a new conversation's own starting row is on screen: the box is still that conversation's.
    const fresh = createBoxDrafts('new')
    const fromNew = fresh.send()
    fresh.move('pending:1', '')
    expect(fresh.handBack(fromNew, { words, files: [], why: WHY })).toBe('box')
    // The window then puts the new conversation back, and the box is left as it is.
    expect(fresh.move('new', words)).toBeUndefined()
    // The same, when the window had put it back before the answer was read.
    const later = createBoxDrafts('new')
    const fromLater = later.send()
    later.move('pending:1', '')
    later.move('new', '')
    expect(later.handBack(fromLater, { words, files: [] })).toBe('box')
    // A reply refused on its own conversation.
    const reply = createBoxDrafts('c_a')
    expect(reply.handBack(reply.send(), { words, files: [] })).toBe('box')
    // A message to another teammate from A starts a row of its own, which stands for A until it takes an id.
    const other = createBoxDrafts('c_a')
    const fromA = other.send()
    other.move('pending:2', '')
    expect(other.handBack(fromA, { words, files: [] })).toBe('box')
    expect(other.move('c_a', words)).toBeUndefined()
  })

  it('never writes over what was typed in its conversation since', () => {
    const drafts = createBoxDrafts('c_a')
    const send = drafts.send()
    drafts.move('c_b', '')
    drafts.move('c_a', '')
    drafts.move('c_b', 'and the signup page')
    expect(drafts.handBack(send, { words, files: [] })).toBe('kept')
    expect(drafts.move('c_a', '')?.words).toBe(words + '\n\nand the signup page')
    // Back in the box on screen, the same: the words first, then what was typed while it started.
    expect(withWordsBack(words, 'and the signup page')).toBe(words + '\n\nand the signup page')
    expect(withWordsBack(words, '  ')).toBe(words)
    // A send of notes alone has no words of its own to give back: what was typed since stays as it is.
    expect(withWordsBack('', 'and the signup page')).toBe('and the signup page')
  })

  it('is not taken for the box of another conversation that is starting, and is there when A is again', () => {
    const drafts = createBoxDrafts('c_a')
    const fromA = drafts.send()
    // The person opens a new conversation and sends there before A's answer comes.
    drafts.move('new', '')
    drafts.send()
    drafts.move('pending:2', '')
    expect(drafts.handBack(fromA, { words, files: [], why: WHY })).toBe('kept')
    // Straight from that starting row back to A: A's words are there, not an empty box that then forgets them.
    expect(drafts.move('c_a', '')).toEqual({ words, back: { files: [], why: WHY } })
  })

  it('is not taken for the box of a later send from the same place', () => {
    const drafts = createBoxDrafts('new')
    const first = drafts.send()
    drafts.move('pending:1', '')
    // A second new conversation, opened and sent while the first is still starting.
    drafts.move('new', '')
    const second = drafts.send()
    drafts.move('pending:2', '')
    expect(drafts.handBack(first, { words, files: [], why: WHY })).toBe('kept')
    // The second, refused on its own row, comes back into the box.
    expect(drafts.handBack(second, { words: 'the second', files: [] })).toBe('box')
    // When the window puts the new conversation back, the first is there too, before the second.
    expect(drafts.move('new', 'the second')).toEqual({ words: words + '\n\nthe second', back: { files: [], why: WHY } })
  })

  it('gives its files and reason back once, and only to its own conversation', () => {
    const drafts = createBoxDrafts('c_a')
    const send = drafts.send()
    drafts.move('c_b', '')
    expect(drafts.handBack(send, { words, files: ['notes.md'], why: WHY })).toBe('kept')
    expect(drafts.move('c_c', '')).toEqual({ words: '' })
    expect(drafts.move('c_a', '')?.back).toEqual({ files: ['notes.md'], why: WHY })
    expect(drafts.move('c_b', words)?.back).toBeUndefined()
    expect(drafts.move('c_a', '')).toEqual({ words })
  })

  it('counts a starting row as the conversation it replaced, however often the box comes back to it', () => {
    const drafts = createBoxDrafts('new')
    drafts.move('pending:1', '')
    // A send from that row (its run failed on screen), then the first row opened again from the list, and back.
    drafts.move('pending:2', '')
    drafts.move('pending:1', '')
    expect(drafts.send().conversation).toBe('new')
    drafts.move('pending:2', '')
    expect(drafts.send().conversation).toBe('new')
  })

  it('leaves each conversation its own unsent words, as before', () => {
    const drafts = createBoxDrafts('c_a')
    expect(drafts.move('c_b', 'for A')).toEqual({ words: '' })
    expect(drafts.move('c_a', 'for B')).toEqual({ words: 'for A' })
    // A box emptied before leaving forgets that conversation's draft.
    expect(drafts.move('c_b', '  ')).toEqual({ words: 'for B' })
    expect(drafts.move('c_a', '')).toEqual({ words: '' })
    // A new conversation's first run takes its id as it starts: what was typed meanwhile is left in the box.
    const fresh = createBoxDrafts('new')
    fresh.move('pending:1', '')
    expect(fresh.move('m_1', 'typed while it started')).toBeUndefined()
    expect(fresh.showing()).toBe('m_1')
    // With nothing typed, its new id has nothing kept either: the box stays empty.
    const quiet = createBoxDrafts('new')
    quiet.move('pending:3', '')
    expect(quiet.move('m_3', '')).toEqual({ words: '' })
  })
})

describe('the chat box', () => {
  it('asks where a refused send belongs before it puts the words back in the box', () => {
    const send = composer.indexOf('void onStart(withAttachments(prompt, files)')
    expect(send).toBeGreaterThan(0)
    // The send is told to the drafts before the host is asked.
    expect(composer.lastIndexOf('const sentFrom = drafts.send()', send)).toBeGreaterThan(0)
    const at = composer.indexOf('if (started !== true)', send)
    expect(at).toBeGreaterThan(send)
    const branch = composer.slice(at, composer.indexOf('return', at))
    const asked = branch.indexOf('drafts.handBack(sentFrom, ')
    expect(asked).toBeGreaterThan(0)
    const inBox = branch.indexOf("=== 'box')", asked)
    expect(inBox).toBeGreaterThan(asked)
    // Into the box on screen, after anything typed there while it started.
    expect(branch.indexOf('setValue(withWordsBack(typed, valueNow.current))')).toBeGreaterThan(inBox)
    expect(branch).not.toContain('setValue(typed)')
    expect(branch.indexOf('setAttached(sending)')).toBeGreaterThan(inBox)
    // Kept for its own conversation, it is still said where the person is now.
    expect(branch).toContain('Your last message was not sent. It is back in the box of the conversation you wrote it in.')
  })

  it('moves the box between conversations through the drafts, giving back what waited there', () => {
    expect(composer).toContain('const arrival = drafts.move(draftKey, valueNow.current, attachedNow.current)')
    // The files and why of a send that waited there come back with its words.
    expect(composer).toContain('...(arrival.back?.files ?? [])')
    expect(composer).toContain('if (arrival.back?.why !== undefined) setNote(arrival.back.why)')
    expect(composer).not.toContain('drafts.current')
  })
})
