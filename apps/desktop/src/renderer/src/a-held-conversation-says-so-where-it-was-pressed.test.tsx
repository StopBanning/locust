import { readFileSync } from 'node:fs'

import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { DecisionCard } from './components/DecisionCard.js'

/*
 * ONE LOCUST AT A TIME ON A CONVERSATION (2 Dec 2026, main/session-lock.ts). The Rust app and this one each answered
 * the same decision two minutes apart and both resumed one Claude Code session. Now the second start is refused with
 * SESSION_HELD: nothing started and nothing is queued. The refusal is said where the person pressed -- the composer
 * gets its words back with the line, a decision card keeps its options and says why on the card.
 */
const app = readFileSync(new URL('./App.tsx', import.meta.url), 'utf8')
const thread = readFileSync(new URL('./components/Thread.tsx', import.meta.url), 'utf8')

const card = (refusal?: string): string =>
  renderToStaticMarkup(
    <DecisionCard
      request={{ question: 'Which file is right?', options: [{ label: 'Keep notes.md', note: undefined }, { label: 'Keep NOTES.txt', note: undefined }] }}
      teammateName="Wren"
      standing="stopped here · nothing changed"
      onChoose={() => undefined}
      busy={false}
      {...(refusal === undefined ? {} : { refusal })}
    />
  )

describe('a conversation the other Locust app is running', () => {
  it('says on the decision card why the choice was not sent, and keeps every option pressable', () => {
    const line = 'Not sent: the Rust app is running this conversation right now. Choose again once it finishes there.'
    const html = card(line)
    expect(html).toContain('role="alert"')
    expect(html).toContain(line)
    expect(html).not.toContain('disabled')
    expect(html.match(/class="lc-decision__option"/g)).toHaveLength(2)
    expect(card()).not.toContain('role="alert"')
  })

  it('gives the composer its words back and queues nothing', () => {
    const at = app.indexOf("if (response.error.code === 'SESSION_HELD') {")
    expect(at).toBeGreaterThan(0)
    const branch = app.slice(at, app.indexOf('return false', at))
    expect(branch).toContain('next.delete(key)')
    expect(branch).toContain('setShownKey((current) => (current === key ? previousKey : current))')
    expect(branch).toContain('startRefusal.current = `Not sent: ${response.error.message} Your message is back in the box.`')
    expect(branch).toContain('cardRefusal.current = `Not sent: ${response.error.message} Choose again once it finishes there.`')
    expect(branch).not.toMatch(/queue|setQueued|inFront/i)
    // Before the busy branch's queue could ever see it: SESSION_HELD is its own code, never RUN_ALREADY_ACTIVE.
    expect(app.indexOf("if (response.error.code === 'RUN_ALREADY_ACTIVE') {")).toBeLessThan(at)
  })

  it('a decision press clears the last refusal before it starts, and shows a new one on its own card only', () => {
    const at = app.indexOf('void startMission(decisionReply(option))')
    expect(at).toBeGreaterThan(0)
    const press = app.slice(app.lastIndexOf('(option) => {', at), at + 600)
    const start = press.indexOf('void startMission(decisionReply(option))')
    for (const reset of ['setAnswerRefusal(undefined)', 'cardRefusal.current = undefined']) {
      expect(press.indexOf(reset)).toBeGreaterThan(-1)
      expect(press.indexOf(reset)).toBeLessThan(start)
    }
    expect(press).toContain('if (!sent && missionId !== undefined && refusal !== undefined) setAnswerRefusal({ missionId, message: refusal })')
    expect(app).toContain('{...(answerRefusal !== undefined && answerRefusal.missionId === liveRun.restoredMission?.missionId ? { answerRefusal: answerRefusal.message } : {})}')
    expect(thread).toContain('...(answerRefusal === undefined ? {} : { refusal: answerRefusal })')
    expect(thread).toContain('{...(decision.refusal === undefined ? {} : { refusal: decision.refusal })}')
  })
})
