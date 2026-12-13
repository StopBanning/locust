import { startedIssue, type StartedIssue } from './github-issue.js'

/** Person-written follow-ups, beside the profile's conversation ledger. */
export interface SavedQueuedMessage {
  readonly id: string
  readonly key: string
  readonly text: string
  readonly attachments?: readonly string[]
  /** The issue the message was filled from, kept so a restart still says Fixes #n. */
  readonly issue?: StartedIssue
}

export const QUEUED_MESSAGES_READ_CHANNEL = 'queued-messages:read'
export const QUEUED_MESSAGES_WRITE_CHANNEL = 'queued-messages:write'
/** A person's message, given to the running turn without stopping it (main/mid-turn.ts). */
export const MISSION_STEER_CHANNEL = 'mission:steer'
/** Whether a mission's running turn takes a message at its next step, only after it ends, or not at all. */
export const MISSION_STEER_KIND_CHANNEL = 'mission:steer-kind'
/** What apps queued behind working turns (main/app-message-queue.ts), and taking one out. */
export const APP_QUEUE_READ_CHANNEL = 'app-queue:read'
export const APP_QUEUE_REMOVE_CHANNEL = 'app-queue:remove'
/**
 * `refused`: nothing was handed over, so the window queues it as before. `unconfirmed`: handed to the running turn,
 * which did not say in time whether it took it; it may still take it, so it is never queued as well (review 13 Dec
 * 2026, E1), and the thread says so where it was given.
 */
export type MissionSteerResponse = 'steered' | 'already' | 'unconfirmed' | 'refused'
export type MissionSteerKind = 'next-step' | 'after-turn' | null
export type QueuedMessagesResponse =
  | { readonly ok: true; readonly rows: readonly SavedQueuedMessage[] }
  | { readonly ok: false; readonly message: string }

/** Strict, bounded profile/IPC input; never silently truncate someone's words. */
export function savedQueuedMessages(value: unknown): readonly SavedQueuedMessage[] {
  if (!Array.isArray(value) || value.length > 256) throw new Error('Invalid queue')
  return value.map((entry: unknown) => {
    if (typeof entry !== 'object' || entry === null) throw new Error('Invalid queue row')
    const row = entry as Record<string, unknown>
    if (typeof row.id !== 'string' || row.id.length === 0 || row.id.length > 256
      || typeof row.key !== 'string' || !/^[A-Za-z0-9_:-]{1,128}$/.test(row.key)
      || typeof row.text !== 'string' || row.text.trim().length === 0 || row.text.length > 8_000) {
      throw new Error('Invalid queue row')
    }
    if (row.attachments !== undefined && (!Array.isArray(row.attachments) || row.attachments.length > 32
      || !row.attachments.every((path: unknown) => typeof path === 'string' && path.length > 0 && path.length <= 4096))) {
      throw new Error('Invalid queue attachments')
    }
    const issue = startedIssue(row.issue)
    return {
      id: row.id, key: row.key, text: row.text,
      ...(row.attachments === undefined ? {} : { attachments: row.attachments as readonly string[] }),
      ...(issue === undefined ? {} : { issue })
    }
  })
}
