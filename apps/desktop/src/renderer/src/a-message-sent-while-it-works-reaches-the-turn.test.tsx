// Colin: "the only option when I send a message while they're working is stop and send now. And that's not usually how it works."
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { NormalizedRuntimeEvent } from '@teammate/runtime-adapters'
import { Composer } from './components/Composer.js'
import type { ComposerProps } from './components/Composer.js'
import { buildThread } from './missionView.js'

/**
 * A MESSAGE SENT WHILE A TEAMMATE WORKS (main/mid-turn.ts), in the window.
 *
 * Where the run on screen takes a message at its next step (Codex app-server, Claude Code), the queued card's main
 * action gives it there without stopping the run -- "Send now" -- and Stop and send now stays beside it. Where it
 * cannot, the card is as it was. An app's queued message shows under the box as from the app. A message given
 * mid-turn shows in the thread as the person's own words, marked as sent while it worked.
 */
const props: ComposerProps = {
  runtimes: [], limitedRuntimes: new Map(), discoveryPhase: 'ready', running: true, cancelling: false,
  activeRoute: undefined, error: undefined, mode: 'accept-edits', onModeChange: () => undefined,
  route: { runtime: 'claude', model: 'opus' }, onRouteChange: () => undefined,
  models: [], resolvedModels: new Map(), recentRoutes: [], platform: 'darwin', effort: undefined,
  onEffortChange: () => undefined, onStart: async () => true,
  onCancel: () => undefined, onOpenRoutePicker: () => undefined, onHandOff: () => undefined, handingOff: false,
  workspaceName: 'Scratch', workspacePath: '/scratch', onChooseFolder: () => undefined,
  teammateName: 'Ash', busyWith: 'Ash', queued: 'Also update the docs.', queuedNote: undefined,
  onQueue: () => undefined, onUnqueue: () => undefined, onSendQueued: () => undefined,
  onSendQueuedNow: () => undefined, continuationNote: undefined, queuedElsewhere: false
}

describe('a message sent while it works', () => {
  it('offers Send now, without stopping, where the run takes it, and keeps Stop and send now', () => {
    const html = renderToStaticMarkup(<Composer {...props} onSteerQueuedNow={() => undefined} />)
    expect(html).toContain('>Send now</button>')
    expect(html).toContain('without stopping')
    expect(html).toContain('Stop and send now')
    expect(html.indexOf('>Send now</button>')).toBeLessThan(html.indexOf('Stop and send now'))
  })

  it('keeps the card as it was where the run cannot take one', () => {
    const html = renderToStaticMarkup(<Composer {...props} />)
    expect(html).not.toContain('>Send now</button>')
    expect(html).toContain('Stop and send now')
    expect(html).toContain('Sends when Ash finishes')
  })

  it('shows an app’s queued message as from the app, with its hold reason', () => {
    const html = renderToStaticMarkup(<Composer {...props} queued={undefined} onDiscardAppQueued={() => undefined} appQueued={[
      { id: 'r1', conversationId: 'mission_a', text: 'Then run the tests.', messageId: 'm1', queuedAt: '2026-12-01T00:00:00.000Z' },
      { id: 'r2', conversationId: 'mission_a', text: 'And the docs.', messageId: 'm2', queuedAt: '2026-12-01T00:00:01.000Z', held: 'held — the turn before it failed' }
    ]} />)
    expect(html).toContain('Then run the tests.')
    expect(html).toContain('From an app · Sends when Ash finishes')
    expect(html).toContain('From an app · Held — the turn before it failed')
    expect(html).toContain('Discard the app')
  })

  it('shows the words given mid-turn in the thread as the person’s, where they were given', () => {
    const base = { runId: 'run_1', missionId: 'mission_1', occurredAt: '2026-12-01T00:00:00.000Z', sourceAdapter: 'claude' }
    const events = [
      { ...base, id: 'e1', sequence: 1, type: 'run.started', payload: { runtimeThreadId: 's1', evidence: { redacted: true } } },
      { ...base, id: 'e2', sequence: 2, type: 'adapter.diagnostic', payload: { level: 'info', code: 'host.steered', message: 'You sent this while it was working; it was given to the running turn without stopping it: "Stop at 100."', terminal: false, evidence: { redacted: true }, said: 'Stop at 100.', from: 'person', messageId: 'm1' } }
    ] as unknown as NormalizedRuntimeEvent[]
    const items = buildThread(events, { running: true })
    expect(items.find((item) => item.type === 'said-mid-turn')).toMatchObject({ text: 'Stop at 100.', from: 'person' })
    expect(items.some((item) => item.type === 'diagnostic')).toBe(false)
  })

  /*
   * REVIEW 13 DEC 2026, E1. Words handed to the turn that did not say in time whether it took them were not queued as
   * well, so they must not read as taken either: a note where they were given, as the Rust app shows it.
   */
  it('shows words the turn did not answer on as a note where they were given, never as words it took', () => {
    const base = { runId: 'run_1', missionId: 'mission_1', occurredAt: '2026-12-13T00:00:00.000Z', sourceAdapter: 'codex' }
    const said = 'You sent this while it was working; it was handed to the running turn, which did not say in time whether it took it, so it was not queued as well. Check the reply before sending it again: "Stop at 100."'
    const events = [
      { ...base, id: 'e1', sequence: 1, type: 'run.started', payload: { runtimeThreadId: 's1', evidence: { redacted: true } } },
      { ...base, id: 'e2', sequence: 2, type: 'adapter.diagnostic', payload: { level: 'info', code: 'host.steer_unconfirmed', message: said, terminal: false, evidence: { redacted: true }, said: 'Stop at 100.', from: 'person', messageId: 'm1' } }
    ] as unknown as NormalizedRuntimeEvent[]
    const items = buildThread(events, { running: true })
    expect(items.some((item) => item.type === 'said-mid-turn')).toBe(false)
    expect(items.find((item) => item.type === 'diagnostic')).toMatchObject({ key: 'e2', level: 'info', message: said })
  })
})
