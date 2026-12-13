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
 * row (`pending:N`, App.tsx) until it takes an id or, refused, until the window puts back what that row replaced. So
 * a starting row counts as the conversation it replaced on screen, and the box on it is still that conversation's.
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
  /** The files and the reason of a send from here that did not start while the box was elsewhere. */
  readonly back?: { readonly files: readonly string[]; readonly why?: string }
}

export interface BoxDrafts {
  /** The conversation the box writes in now. */
  readonly showing: () => string | undefined
  /** The conversation a send from the box belongs to: on a starting row, the conversation that row replaced. */
  readonly sendingFrom: () => string | undefined
  /**
   * The box moved to another conversation. What it held stays with the one it left (an empty box forgets that
   * one's draft). The answer is what the box holds now, or undefined to leave the box as it is.
   */
  readonly move: (to: string | undefined, holding: string) => Arrival | undefined
  /**
   * A send that did not start. Its words go into the box on screen ('box') only while the box is still on the
   * conversation they were typed in; otherwise they wait for that conversation, after anything typed there since
   * ('kept').
   */
  readonly handBack: (sentFrom: string | undefined, back: HandedBack) => 'box' | 'kept'
}

/** How many starting rows are remembered: each is on screen only until its run takes an id. */
const STARTING_ROWS_KEPT = 100

const isStartingRow = (key: string): boolean => key.startsWith('pending')

export function createBoxDrafts(first: string | undefined): BoxDrafts {
  const drafts = new Map<string, string>()
  /** A starting row, and the conversation it replaced on screen. */
  const replaced = new Map<string, string>()
  /** The files and reasons of sends that did not start, waiting for their own conversation. */
  const waiting = new Map<string, { readonly files: readonly string[]; readonly why?: string }>()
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
    sendingFrom: () => conversationOf(showing),
    move: (to, holding) => {
      const before = showing
      if (before === to) return undefined
      if (before !== undefined) {
        if (holding.trim().length > 0) drafts.set(before, holding)
        else drafts.delete(before)
      }
      // Said once, when the row first takes the screen: a row opened again from the list replaces nothing.
      if (before !== undefined && to !== undefined && isStartingRow(to) && !replaced.has(to)) {
        replaced.set(to, before)
        if (replaced.size > STARTING_ROWS_KEPT) replaced.delete(replaced.keys().next().value as string)
      }
      showing = to
      // A new conversation's first run takes its id as it starts: still the same conversation, and what was typed
      // while it started stays in the box. An empty box has nothing to keep, so it shows what waits where it went:
      // leaving a starting row for another conversation used to show that one's draft empty, then forget it.
      if (before !== undefined && isStartingRow(before) && holding.trim().length > 0) return undefined
      if (to === undefined) return { words: '' }
      const back = waiting.get(to)
      waiting.delete(to)
      return { words: drafts.get(to) ?? '', ...(back === undefined ? {} : { back }) }
    },
    handBack: (sentFrom, back) => {
      // With no conversation to keep them for, the box is the only place left.
      if (sentFrom === undefined || conversationOf(showing) === sentFrom) return 'box'
      if (back.words.length > 0) {
        const since = drafts.get(sentFrom)
        drafts.set(sentFrom, since === undefined || since.trim().length === 0 ? back.words : `${back.words}\n\n${since}`)
      }
      const already = waiting.get(sentFrom)
      const files = [...new Set([...(already?.files ?? []), ...back.files])]
      const why = back.why ?? already?.why
      waiting.set(sentFrom, { files, ...(why === undefined ? {} : { why }) })
      return 'kept'
    }
  }
}
