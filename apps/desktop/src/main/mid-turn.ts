/*
 * A MESSAGE GIVEN MID-TURN (A2.10 for people and apps).
 *
 * A teammate's running turn can be handed another message without stopping it, the way Claude Code and Codex take
 * one typed while they work. Until now only a teammate's handoff used that (relay.ts `takeNowFor`); a person's own
 * message, and an app's through MCP, waited for the turn to end or stopped it.
 *
 * Which runs can take one, MEASURED, not assumed:
 * - Codex app-server: `turn/steer`, taken at the turn's next step (codex-app-server-run.ts).
 * - Claude Code: started with `--input-format stream-json` and its input left open while the turn runs; a user line
 *   written then is taken into the same turn (process-runner.ts, measured on 2.1.282).
 * - ACP agents (OpenCode 2, Kilo, Copilot, an agent of the person's own): ACP has no way to add to a running prompt.
 *   Their `steer` keeps the words and sends them as the NEXT prompt once this one ends (acp-run.ts) -- the queue's
 *   behaviour inside the runtime, not a message given mid-turn, so they are `after-turn` and stay on Locust's queue,
 *   which shows and records the row.
 * - Everything else (Cursor, Gemini, Antigravity, Copilot's print route, OpenCode's serve route): no way at all.
 *
 * A message given mid-turn is recorded in the run's own event stream as a host diagnostic, `host.steered`, the way
 * the host already records its own notes (`host.relay_ended`, `host.shared_workspace`): no new ledger record type, so
 * every reader of a ledger -- this app's older versions and the Rust app -- reads it as it reads those.
 *
 * A message handed to the turn that did not say in time whether it took it (Codex's `turn/steer` is a request, and the
 * server may still take it at the turn's next step) is neither: it is recorded as `host.steer_unconfirmed`, and never
 * queued as well, which would send it twice (review 13 Dec 2026, E1; the Rust app's `mid_turn::unconfirmed_payload`).
 */

import type { NormalizedRuntimeEvent } from '@teammate/runtime-adapters'

/** `next-step`: taken into the running turn. `after-turn`: kept by the runtime for its next prompt. */
export type SteerKind = 'next-step' | 'after-turn'

/** The diagnostic code a message given mid-turn is recorded under. */
export const STEERED_CODE = 'host.steered'
/** The diagnostic code a message an app queued behind a running turn is recorded under. */
export const QUEUED_CODE = 'host.queued_message'
/** The diagnostic code a message handed to the running turn, with no answer in time, is recorded under. */
export const UNCONFIRMED_CODE = 'host.steer_unconfirmed'

/** Who gave the message: the person in the window, or an app through MCP. */
export type MidTurnSender = { readonly kind: 'person' } | { readonly kind: 'app'; readonly name?: string }

/** The most of a message kept in its record; the runtime is given all of it. */
const RECORDED_TEXT_LIMIT = 8_000

export function senderLabel(from: MidTurnSender): string {
  if (from.kind === 'person') return 'You'
  return from.name !== undefined && from.name.trim().length > 0 ? from.name.trim() : 'An app'
}

/**
 * Renumbers a live run's events so the host can put its own records between the runtime's.
 *
 * The run's normalizer numbers what the runtime said, 1, 2, 3, and the ledger takes only a contiguous sequence. A
 * record the host adds mid-run takes the next number, and every later event of the runtime's moves up one. Both
 * happen in the same synchronous step that hands events to the run's batcher, so the order numbered is the order
 * written.
 */
export function createHostSequencer() {
  let offset = 0
  let last = 0
  return {
    /** The runtime's events, numbered after whatever the host has added. */
    shift<T extends { readonly sequence: number }>(events: readonly T[]): T[] {
      return events.map((event) => {
        const sequence = event.sequence + offset
        if (sequence > last) last = sequence
        return offset === 0 ? event : { ...event, sequence }
      })
    },
    /** The number for one record of the host's, at least one past `floor` (what is already durable). */
    next(floor: number): number {
      const sequence = Math.max(last, floor) + 1
      offset += sequence - last
      last = sequence
      return sequence
    }
  }
}

export interface MidTurnNoteInput {
  readonly runId: string
  readonly missionId: string
  readonly sourceAdapter: NormalizedRuntimeEvent['sourceAdapter']
  readonly sequence: number
  readonly at: string
  readonly text: string
  readonly from: MidTurnSender
  /** The sender's id for this message: a retry with the same id is the same message. */
  readonly messageId: string
}

function bounded(text: string): string {
  const trimmed = text.trim()
  return trimmed.length <= RECORDED_TEXT_LIMIT ? trimmed : `${trimmed.slice(0, RECORDED_TEXT_LIMIT)}…`
}

/** The record of a message given to the running turn. */
export function steeredNote(input: MidTurnNoteInput): NormalizedRuntimeEvent {
  const who = senderLabel(input.from)
  return {
    id: `${input.runId}:steered:${String(input.sequence)}`,
    runId: input.runId,
    missionId: input.missionId,
    sequence: input.sequence,
    type: 'adapter.diagnostic',
    occurredAt: input.at,
    sourceAdapter: input.sourceAdapter,
    payload: {
      level: 'info',
      code: STEERED_CODE,
      message: `${who} sent this while it was working; it was given to the running turn without stopping it: "${bounded(input.text)}"`,
      terminal: false,
      evidence: { redacted: true },
      said: bounded(input.text),
      from: input.from.kind,
      ...(input.from.kind === 'app' && input.from.name !== undefined ? { app: input.from.name } : {}),
      messageId: input.messageId
    }
  } as NormalizedRuntimeEvent
}

/**
 * The record of a message handed to the running turn, which did not say in time whether it took it (review 13 Dec
 * 2026, E1). It may yet be taken at the turn's next step, so it is never queued as well: the thread says so where it was
 * given, and a retry under its id is answered from it. The Rust app's `unconfirmed_payload`, in the same words.
 */
export function unconfirmedNote(input: MidTurnNoteInput): NormalizedRuntimeEvent {
  const who = senderLabel(input.from)
  return {
    id: `${input.runId}:steer-unconfirmed:${String(input.sequence)}`,
    runId: input.runId,
    missionId: input.missionId,
    sequence: input.sequence,
    type: 'adapter.diagnostic',
    occurredAt: input.at,
    sourceAdapter: input.sourceAdapter,
    payload: {
      level: 'info',
      code: UNCONFIRMED_CODE,
      message: `${who} sent this while it was working; it was handed to the running turn, which did not say in time whether it took it, so it was not queued as well. Check the reply before sending it again: "${bounded(input.text)}"`,
      terminal: false,
      evidence: { redacted: true },
      said: bounded(input.text),
      from: input.from.kind,
      ...(input.from.kind === 'app' && input.from.name !== undefined ? { app: input.from.name } : {}),
      messageId: input.messageId
    }
  } as NormalizedRuntimeEvent
}

/** The record of a message an app queued behind the running turn, to go as the next turn when it completes. */
export function queuedNote(input: MidTurnNoteInput & { readonly position: number }): NormalizedRuntimeEvent {
  const who = senderLabel(input.from)
  return {
    id: `${input.runId}:queued:${String(input.sequence)}`,
    runId: input.runId,
    missionId: input.missionId,
    sequence: input.sequence,
    type: 'adapter.diagnostic',
    occurredAt: input.at,
    sourceAdapter: input.sourceAdapter,
    payload: {
      level: 'info',
      code: QUEUED_CODE,
      message: `${who} sent this while it was working; it waits and goes as the next turn when this one finishes: "${bounded(input.text)}"`,
      terminal: false,
      evidence: { redacted: true },
      said: bounded(input.text),
      from: input.from.kind,
      ...(input.from.kind === 'app' && input.from.name !== undefined ? { app: input.from.name } : {}),
      messageId: input.messageId,
      position: input.position
    }
  } as NormalizedRuntimeEvent
}

function recordedBefore(events: readonly NormalizedRuntimeEvent[], code: string, messageId: string): boolean {
  return events.some((event) => event.type === 'adapter.diagnostic'
    && (event.payload as { readonly code?: unknown }).code === code
    && (event.payload as { readonly messageId?: unknown }).messageId === messageId)
}

/** Whether a run's record already holds a message given under this id: a retry is answered from it, never re-sent. */
export function steeredBefore(events: readonly NormalizedRuntimeEvent[], messageId: string): boolean {
  return recordedBefore(events, STEERED_CODE, messageId)
}

/** Whether a run's record holds a message under this id that the turn was handed and did not answer on in time. */
export function unconfirmedBefore(events: readonly NormalizedRuntimeEvent[], messageId: string): boolean {
  return recordedBefore(events, UNCONFIRMED_CODE, messageId)
}
