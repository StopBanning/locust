import { describe, expect, it } from 'vitest'

import { htmlProblem } from '../../../../_tools/fake-telegram.mjs'
import { exactWhole } from './approval-data.js'
import { chatMoreInLocust, wholeWithin } from './chat-apps.js'
import { DISCORD_MESSAGE_MAX, discordWhole } from './discord.js'
import { SLACK_CARD_MAX, slackWhole } from './slack.js'
import { TELEGRAM_MESSAGE_MAX, telegramWhole } from './telegram.js'

/**
 * A CARD SHOWS ALL IT ALLOWS (13 Dec 2026, the code review's S1; Colin: show it all). Allow once on a phone allows the
 * whole of a command, and the card used to show its first line, cut at 200 characters: a second line could be the one
 * that matters. Now the whole of it goes, folded where the app folds (Telegram's expandable quote, the phone's Show
 * all), and cut only where one message cannot hold it, saying how much more Locust has.
 */
const asked = (detail: string, summary = 'Run a command'): { summary: string; detail: string } => ({ summary, detail })
const script = (lines: number): string => Array.from({ length: lines }, (_, index) => `echo step ${String(index)}`).join('\n')

describe('the whole of what is asked', () => {
  it('keeps every line, the second one too', () => {
    expect(exactWhole(asked('cd ~/work &&\n  rm -rf notes'))).toBe('cd ~/work &&\n  rm -rf notes')
  })

  it('is nothing when the summary already says it', () => {
    expect(exactWhole(asked('npm test', 'Run npm test in tides'))).toBeUndefined()
    expect(exactWhole(asked('  \n \n'))).toBeUndefined()
  })

  it('drops blank lines before it and space after it, keeps indents, and reads Windows line ends', () => {
    expect(exactWhole(asked('\n  \nfor f in *; do\r\n  echo "$f"\r\ndone  \n'))).toBe('for f in *; do\n  echo "$f"\ndone')
  })

  it('takes out anything shaped like a key, on any line', () => {
    // A made-up key, put together here so no file holds one whole for a secret scanner to take for real.
    const key = ['sk', 'ant', 'api03', 'abcdefghijklmnopqrstuvwxyz0123456789ABCD'].join('-')
    const whole = exactWhole(asked(`export X=1\ncurl -H "Authorization: Bearer ${key}" https://example.com`))
    expect(whole).toContain('export X=1\ncurl')
    expect(whole).not.toContain('abcdefghijklmnopqrstuvwxyz0123456789ABCD')
  })
})

describe('fitting it in one message', () => {
  const wrap = (text: string): string => `[${text}]`
  const note = (more: number): string => `(+${String(more)})`

  it('goes whole when it fits', () => {
    expect(wholeWithin('a\nb', 100, wrap, note)).toBe('[a\nb]')
  })

  it('is cut between lines, never inside one that fits, and says how much more there is', () => {
    const cut = wholeWithin('one\ntwo\nthree\nfour', 16, wrap, note)
    expect(cut).toBe('[one\ntwo]\n(+11)')
    expect(cut.length).toBeLessThanOrEqual(16)
  })

  it('cuts inside a first line longer than the message, counting what is left', () => {
    const cut = wholeWithin('x'.repeat(50), 20, wrap, note)
    expect(cut).toBe(`[${'x'.repeat(12)}]\n(+38)`)
  })

  it('never splits a character Telegram or Discord would show as two', () => {
    expect(wholeWithin('😀'.repeat(30), 20, wrap, note)).toBe(`[${'😀'.repeat(6)}]\n(+24)`)
  })

  it('says it plainly', () => {
    expect(chatMoreInLocust(1)).toBe('…1 more character is in Locust on your computer.')
    expect(chatMoreInLocust(40)).toBe('…40 more characters are in Locust on your computer.')
  })
})

describe('each app shows it its own way', () => {
  it('Telegram: a short one as a block of code, a long one in a quote it folds, both HTML Telegram takes', () => {
    const short = telegramWhole('cd ~/work &&\n  rm -rf <notes>', 3_000)
    expect(short).toBe('<pre>cd ~/work &amp;&amp;\n  rm -rf &lt;notes&gt;</pre>')
    expect(htmlProblem(short)).toBeUndefined()
    const long = telegramWhole(script(20), 3_000)
    expect(long).toBe(`<blockquote expandable>${script(20)}</blockquote>`)
    expect(htmlProblem(long)).toBeUndefined()
  })

  it('Telegram: one longer than a message is cut, said, and still HTML Telegram takes', () => {
    for (const room of [200, 1_000, TELEGRAM_MESSAGE_MAX - 300]) {
      const cut = telegramWhole(script(900), room)
      expect(cut.length).toBeLessThanOrEqual(room)
      expect(cut).toMatch(/^<blockquote expandable>echo step 0\necho step 1\n[^]*<\/blockquote>\n<i>…\d+ more characters are in Locust on your computer\.<\/i>$/)
      expect(htmlProblem(cut)).toBeUndefined()
    }
  })

  it('Discord: a block of code, which a ``` in the command cannot close early', () => {
    expect(discordWhole('git log\nprintf "```"', 1_000)).toBe('```\ngit log\nprintf "`​``"\n```')
    const cut = discordWhole(script(900), DISCORD_MESSAGE_MAX - 200)
    expect(cut.length).toBeLessThanOrEqual(DISCORD_MESSAGE_MAX - 200)
    expect(cut).toMatch(/\n```\n\*…\d+ more characters are in Locust on your computer\.\*$/)
  })

  it('Slack: a block of code with Slack’s three marks escaped, within one section block', () => {
    expect(slackWhole('a < b && c > d', 1_000)).toBe('```\na &lt; b &amp;&amp; c &gt; d\n```')
    const cut = slackWhole(script(900), SLACK_CARD_MAX - 200)
    expect(cut.length).toBeLessThanOrEqual(SLACK_CARD_MAX - 200)
    expect(cut).toMatch(/\n```\n_…\d+ more characters are in Locust on your computer\._$/)
  })
})
