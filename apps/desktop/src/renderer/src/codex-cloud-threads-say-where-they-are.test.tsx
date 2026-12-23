import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { CloudTasks } from './components/CloudTasks.js'

/**
 * CODEX CLOUD THREADS. From Codex 0.175.0 a cloud task is a thread the
 * installed CLI can start and follow but not fetch from. The panel says it is
 * working only while this Locust follows it, never offers a change it cannot
 * bring home, and keeps the older task's rows as they were.
 */
const THREAD = '12345678-1234-4321-8123-123456789abc'
const row = (over: Record<string, unknown>) => ({
  taskId: THREAD, url: `https://chatgpt.com/local/${THREAD}`, runtime: 'codex', repo: 'acme/widgets', branch: undefined,
  prompt: 'Fix the cart', folder: '/w', createdAt: new Date().toISOString(),
  status: { state: 'pending', title: undefined, added: undefined, removed: undefined, files: undefined }, ...over
})
const drawn = (task: Record<string, unknown>, legacyCloud: boolean): string => {
  const props = {
    tasks: [task], notes: [], problem: undefined, applying: undefined, folders: [],
    where: { repo: 'acme/widgets', branch: 'main', dirty: false, codexReady: true, legacyCloud },
    onShowChange: async () => undefined, onApply: () => undefined, onOpen: () => undefined, onClose: () => undefined,
    onOpenFolder: () => undefined, onChooseFolder: () => undefined
  } as unknown as Parameters<typeof CloudTasks>[0]
  return renderToStaticMarkup(<CloudTasks {...props} />)
}

describe('a Codex Cloud thread in the panel', () => {
  it('is working while this Locust follows it, and may still be running once nobody does', () => {
    expect(drawn(row({ following: true }), false)).toContain('Working in the cloud')
    const left = drawn(row({ following: false }), false)
    expect(left).toContain('The Cloud task may still be running.')
    expect(left).not.toContain('Working in the cloud')
    expect(left).not.toContain('lc-cloudtask__dot')
  })

  it('that finished offers Codex, not a change Locust cannot fetch', () => {
    const html = drawn(row({ following: false, status: { state: 'ready' } }), false)
    expect(html).toContain('Cloud turn completed')
    expect(html).toContain('Open in Codex')
    expect(html).toContain('Open the Cloud thread in Codex to review its changes')
    expect(html).not.toContain('Show the change')
    expect(html).not.toContain('Apply to this folder')
  })

  it('says what is known of an ending nobody saw', () => {
    const message = 'The Cloud task may still be running. Reopen the conversation in Codex to reconnect.'
    expect(drawn(row({ following: false, message, status: { state: 'unknown' } }), false)).toContain(message)
  })
})

describe('a task an older Codex started', () => {
  const task = row({ taskId: 'task_e_1', url: 'https://chatgpt.com/codex/tasks/task_e_1', status: { state: 'ready', added: 2, removed: 1, files: 1 } })
  it('still shows and applies its change while that Codex is installed', () => {
    const html = drawn(task, true)
    expect(html).toContain('Show the change')
    expect(html).toContain('Apply to this folder')
  })
  it('sends the person to Codex once the installed one can no longer fetch it', () => {
    const html = drawn(task, false)
    expect(html).not.toContain('Apply to this folder')
    expect(html).toContain('Open the task in Codex to review its changes')
  })
})
