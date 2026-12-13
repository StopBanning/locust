/**
 * WHAT THE CHAT BOX HOLDS FOR EACH CONVERSATION (0.551). There is one box, and the conversation on screen decides
 * what it shows: a message typed and not sent stays with its conversation, as Claude Code's does.
 *
 * A SEND THAT DID NOT START GOES BACK TO ITS OWN CONVERSATION (review 13 Dec 2026, W4). The box clears on Send and
 * gets the words back when the host says nothing started. The answer can come after the person has opened another
 * conversation, and the words, files and reason then went into THAT conversation's box. Now they wait for the
 * conversation they were typed in, and come back when it is on screen again.
 *
 * A send can move the box by itself: a new conversation, or a message to another teammate, shows its own starting
 * row (`pending:N`, App.tsx) until it takes an id or, refused, until the window puts back what that row replaced. The
 * box on THAT row is still the send's conversation -- on another send's row it is not, even one that started from
 * the same place.
 *
 * Kept out of Composer.tsx so the order things happen in -- a send, a switch, the host's answer -- can be tested
 * without a window.
 */

/** What a send that did not start gives back: its words, its files, and why, when the host said. */
export interface HandedBack {
  readonly words: string
  readonly files: readonly string[]
  readonly why?: string
}

/** What the box holds on arriving at a conversation. */
export interface Arrival {
  readonly words: string
  /** The files attached in the box there when it was left, when there were any. */
  readonly files?: readonly string[]
  /** The files and the reason of a send from here that did not start while the box was elsewhere. */
  readonly back?: { readonly files: readonly string[]; readonly why?: string }
}

/** A send from the box, as the drafts know it. */
export interface Send {
  /** The conversation it was typed in: on a starting row, the conversation that row replaced. */
  readonly conversation: string | undefined
}

export interface BoxDrafts {
  /** The conversation the box writes in now. */
  readonly showing: () => string | undefined
  /** A send from the box begins, before the host is asked. */
  readonly send: () => Send
  /**
   * The box moved to another conversation. What it held stays with the one it left (an empty box forgets that
   * one's draft). The answer is what the box holds now, or undefined to leave the box as it is.
   */
  readonly move: (to: string | undefined, holding: string, attached?: readonly string[]) => Arrival | undefined
  /**
   * A send that did not start. Its words go into the box on screen ('box') only while the box is still on the
   * conversation they were typed in; otherwise they wait for that conversation, before anything typed there since
   * ('kept').
   */
  readonly handBack: (send: Send, back: HandedBack) => 'box' | 'kept'
  /**
   * Text filled in once an answer came -- an issue's brief, a command's prompt -- for the conversation it was asked
   * from. Into the box on screen ('box') while it is that conversation's; otherwise it takes the place of that
   * conversation's draft, as it would in the box, and comes back with its files when it is on screen again ('kept').
   */
  readonly fill: (conversation: string, words: string, files: readonly string[]) => 'box' | 'kept'
}

/** Words given back, then whatever was typed since: neither is ever written over. */
export function withWordsBack(words: string, since: string): string {
  if (since.trim().length === 0) return words
  if (words.length === 0) return since
  return `${words}\n\n${since}`
}

/** How many starting rows are remembered: each is on screen only until its run takes an id. */
const STARTING_ROWS_KEPT = 100

const isStartingRow = (key: string): boolean => key.startsWith('pending')

export function createBoxDrafts(first: string | undefined): BoxDrafts {
  const drafts = new Map<string, string>()
  /** The files attached in each conversation's box, kept with its words. */
  const attachedIn = new Map<string, readonly string[]>()
  /** A starting row, and the conversation it replaced on screen. */
  const replaced = new Map<string, string>()
  /** The files and reasons of sends that did not start, waiting for their own conversation. */
  const waiting = new Map<string, { readonly files: readonly string[]; readonly why?: string }>()
  /** Each send: where the box was when it was sent, and the starting row it then showed, if it showed one. */
  const sends = new WeakMap<Send, { readonly at: string | undefined; row?: string }>()
  /** The latest send, until the box next moves: a move straight from where it was sent to a new row is its own. */
  let opening: Send | undefined
  let showing = first

  const conversationOf = (key: string | undefined): string | undefined => {
    let at = key
    for (let hops = 0; at !== undefined && hops < STARTING_ROWS_KEPT; hops++) {
      const before = replaced.get(at)
      if (before === undefined) break
      at = before
    }
    return at
  }

  return {
    showing: () => showing,
    send: () => {
      const made: Send = { conversation: conversationOf(showing) }
      sends.set(made, { at: showing })
      opening = made
      return made
    },
    move: (to, holding, attached = []) => {
      const before = showing
      if (before === to) return undefined
      if (before !== undefined) {
        if (holding.trim().length > 0) drafts.set(before, holding)
        else drafts.delete(before)
        if (attached.length > 0) attachedIn.set(before, attached)
        else attachedIn.delete(before)
      }
      const sent = opening === undefined ? undefined : sends.get(opening)
      if (sent !== undefined && sent.at === before && to !== undefined && isStartingRow(to) && !replaced.has(to)) sent.row = to
      opening = undefined
      // Said once, when the row first takes the screen: a row opened again from the list replaces nothing.
      if (before !== undefined && to !== undefined && isStartingRow(to) && !replaced.has(to)) {
        replaced.set(to, before)
        if (replaced.size > STARTING_ROWS_KEPT) replaced.delete(replaced.keys().next().value as string)
      }
      showing = to
      if (to === undefined) return { words: '' }
      const back = waiting.get(to)
      waiting.delete(to)
      // A new conversation's first run takes its id as it starts: still the same conversation, and what was typed
      // while it started stays in the box -- after a send of this conversation's that came back meanwhile. An empty
      // box has nothing to keep, so it shows what waits where it went: leaving a starting row for another
      // conversation used to show that one's draft empty, then forget it.
      const files = attachedIn.get(to) ?? []
      if (before !== undefined && isStartingRow(before) && (holding.trim().length > 0 || attached.length > 0)) {
        if (back === undefined) return undefined
        const held = [...new Set([...files, ...attached])]
        return { words: withWordsBack(drafts.get(to) ?? '', holding), ...(held.length === 0 ? {} : { files: held }), back }
      }
      return { words: drafts.get(to) ?? '', ...(files.length === 0 ? {} : { files }), ...(back === undefined ? {} : { back }) }
    },
    handBack: (send, back) => {
      const sentFrom = send.conversation
      const sent = sends.get(send)
      // Still where it was typed: its conversation, the place it was sent from, or the starting row it showed.
      const here = showing === sentFrom || (sent !== undefined && (showing === sent.at || (sent.row !== undefined && showing === sent.row)))
      // With no conversation to keep them for, the box is the only place left.
      if (sentFrom === undefined || here) return 'box'
      if (back.words.length > 0) drafts.set(sentFrom, withWordsBack(back.words, drafts.get(sentFrom) ?? ''))
      const already = waiting.get(sentFrom)
      const files = [...new Set([...(already?.files ?? []), ...back.files])]
      const why = back.why ?? already?.why
      waiting.set(sentFrom, { files, ...(why === undefined ? {} : { why }) })
      return 'kept'
    },
    fill: (conversation, words, files) => {
      // A starting row is gone once its run takes an id, so text kept for it would never come back: the box it is.
      if (isStartingRow(conversation) || showing === conversation || conversationOf(showing) === conversation) return 'box'
      // In place of what was there, files and all, as the box on screen would take it.
      if (words.trim().length > 0) drafts.set(conversation, words)
      else drafts.delete(conversation)
      attachedIn.delete(conversation)
      const why = waiting.get(conversation)?.why
      waiting.set(conversation, { files, ...(why === undefined ? {} : { why }) })
      return 'kept'
    }
  }
}
