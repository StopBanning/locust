import { randomUUID } from 'node:crypto'
import { mkdir, open, stat, unlink } from 'node:fs/promises'
import { join } from 'node:path'
import { replaceFile } from './replace-file.js'

/*
 * WHAT AN APP SENT WHILE A TURN WAS WORKING, WAITING FOR IT TO END (mid-turn.ts).
 *
 * An app's `send_message` to a busy conversation whose runtime cannot take a message mid-turn waits here, and goes as
 * the conversation's next turn when the turn it waited behind COMPLETES -- the window's own queue rule (steering.ts).
 *
 * Its own file, owned by the main process, not the window's `queued-messages.json`: the window holds its queue in
 * memory and writes the whole file on every change, and reads every row back as "saved before Locust closed", so a row
 * written there from here would be overwritten by the next keystroke's save, or held for a press after a restart. The
 * drain runs here, on the run's end, whether or not a window is looking at that conversation.
 *
 * A row leaves the file BEFORE its turn is started. A start that fails puts it back with the reason; a start whose
 * outcome is unknown puts it back held, never to be sent again on its own: an irreversible send is reconciled, not
 * retried.
 */

export interface AppQueuedMessage {
  readonly id: string
  /** The conversation id the app gave, as it gave it. */
  readonly conversationId: string
  readonly text: string
  /** The app's id for this message: the same id from the same conversation is the same message, queued once. */
  readonly messageId: string
  /** The app's name, when it gave one. */
  readonly from?: string
  readonly queuedAt: string
  /** Waits for a person's decision instead of going on its own, with the reason. */
  readonly held?: string
}

const MAX_BYTES = 1024 * 1024
const MAX_ROWS = 200

function rowOf(value: unknown): AppQueuedMessage | undefined {
  if (typeof value !== 'object' || value === null) return undefined
  const row = value as Record<string, unknown>
  const text = (key: string, max: number): string | undefined =>
    typeof row[key] === 'string' && (row[key] as string).length > 0 && (row[key] as string).length <= max ? row[key] as string : undefined
  const id = text('id', 200)
  const conversationId = text('conversationId', 200)
  const message = text('text', 8_000)
  const messageId = text('messageId', 200)
  const queuedAt = text('queuedAt', 64)
  if (id === undefined || conversationId === undefined || message === undefined || messageId === undefined || queuedAt === undefined) return undefined
  const from = text('from', 200)
  const held = text('held', 500)
  return { id, conversationId, text: message, messageId, queuedAt, ...(from === undefined ? {} : { from }), ...(held === undefined ? {} : { held }) }
}

/**
 * Where the queue's text lives. The file by default; a test passes one in memory, so what it checks is the queue's
 * rules and not how long the disk takes to sync (a loaded Mac took over five seconds for one test's eight writes).
 */
export interface AppQueueStorage {
  /** The saved text, or undefined when nothing was saved yet. */
  read(): Promise<string | undefined>
  /** Replace the saved text whole. */
  write(text: string): Promise<void>
}

function fileStorage(root: string): AppQueueStorage {
  const path = join(root, 'app-queued-messages.json')
  return {
    read: async () => {
      let file
      try { file = await open(path, 'r') } catch (error) {
        if ((error as NodeJS.ErrnoException).code === 'ENOENT') return undefined
        throw error
      }
      try {
        if ((await file.stat()).size > MAX_BYTES) throw new Error('App queue too large')
        return await file.readFile('utf8')
      } finally { await file.close() }
    },
    write: async (text) => {
      await mkdir(root, { recursive: true })
      const temporary = `${path}.${randomUUID()}.tmp`
      try {
        const file = await open(temporary, 'wx', 0o600)
        try { await file.writeFile(text, 'utf8'); await file.sync() } finally { await file.close() }
        await replaceFile(temporary, path)
        await stat(path)
      } finally { await unlink(temporary).catch(() => undefined) }
    }
  }
}

/** Atomic replacement, serialized; a damaged file is never overwritten. */
export function createAppMessageQueue(root: string, now: () => Date = () => new Date(), storage: AppQueueStorage = fileStorage(root)) {
  let tail: Promise<unknown> = Promise.resolve()
  const serial = <T>(work: () => Promise<T>): Promise<T> => {
    const next = tail.then(work)
    tail = next.catch(() => undefined)
    return next
  }
  const read = async (): Promise<AppQueuedMessage[]> => {
    const saved = await storage.read()
    if (saved === undefined) return []
    const value: unknown = JSON.parse(saved)
    if (typeof value !== 'object' || value === null || (value as Record<string, unknown>).schemaVersion !== 1) throw new Error('Invalid app queue file')
    const rows = (value as Record<string, unknown>).rows
    if (!Array.isArray(rows)) throw new Error('Invalid app queue file')
    return rows.flatMap((one) => { const row = rowOf(one); return row === undefined ? [] : [row] })
  }
  const write = async (rows: readonly AppQueuedMessage[]): Promise<void> => {
    const text = JSON.stringify({ schemaVersion: 1, rows })
    if (Buffer.byteLength(text) > MAX_BYTES) throw new Error('App queue too large')
    await storage.write(text)
  }
  const change = <T>(edit: (rows: AppQueuedMessage[]) => { readonly rows: AppQueuedMessage[]; readonly answer: T }): Promise<T> => serial(async () => {
    const before = await read() // An unreadable file throws here, and is kept.
    const { rows, answer } = edit(before)
    if (rows !== before) await write(rows)
    return answer
  })
  const position = (rows: readonly AppQueuedMessage[], row: AppQueuedMessage): number =>
    rows.filter((one) => one.conversationId === row.conversationId).indexOf(row) + 1
  return {
    list: () => serial(read),
    /**
     * Queue one, or find it: a message id already queued in that conversation is answered with its row and place,
     * and nothing is added.
     */
    add: (input: Pick<AppQueuedMessage, 'conversationId' | 'text' | 'messageId' | 'from'>) => change((rows) => {
      const existing = rows.find((row) => row.conversationId === input.conversationId && row.messageId === input.messageId)
      if (existing !== undefined) return { rows, answer: { row: existing, position: position(rows, existing), added: false } }
      if (rows.length >= MAX_ROWS) throw new Error('Too many messages are waiting already.')
      const row: AppQueuedMessage = { id: randomUUID(), queuedAt: now().toISOString(), ...input, ...(input.from === undefined ? {} : { from: input.from }) }
      const after = [...rows, row]
      return { rows: after, answer: { row, position: position(after, row), added: true } }
    }),
    /** Take a conversation's first row that is not held; it is gone from the file once this resolves. */
    take: (conversationId: string) => change((rows) => {
      const row = rows.find((one) => one.conversationId === conversationId && one.held === undefined)
      return row === undefined ? { rows, answer: undefined } : { rows: rows.filter((one) => one !== row), answer: row }
    }),
    /** Put a taken row back at the front of its conversation, waiting again, or held with a reason. */
    putBack: (row: AppQueuedMessage, held?: string) => change((rows) => {
      const { held: _was, ...rest } = row
      const back: AppQueuedMessage = held === undefined ? rest : { ...rest, held }
      return { rows: [back, ...rows.filter((one) => one.id !== row.id)], answer: undefined }
    }),
    /** Hold every waiting row of a conversation, with the reason. */
    holdAll: (conversationId: string, held: string) => change((rows) => {
      if (!rows.some((row) => row.conversationId === conversationId && row.held === undefined)) return { rows, answer: 0 }
      let count = 0
      const after = rows.map((row) => {
        if (row.conversationId !== conversationId || row.held !== undefined) return row
        count += 1
        return { ...row, held }
      })
      return { rows: after, answer: count }
    }),
    remove: (id: string) => change((rows) => rows.some((row) => row.id === id) ? { rows: rows.filter((row) => row.id !== id), answer: true } : { rows, answer: false }),
    flush: async () => { await tail }
  }
}

export type AppMessageQueue = ReturnType<typeof createAppMessageQueue>
