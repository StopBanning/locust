import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { expect, it } from 'vitest'

import { activityEntries, buildThread, foldedToolsNames, type ActivityDetail } from '../../../apps/desktop/src/renderer/src/missionView.js'
import { createAcpEventNormalizer } from '../src/acp-events.js'
import { createAgyEventNormalizer } from '../src/agy-events.js'
import { createAntigravityEventNormalizer } from '../src/antigravity-events.js'
import { createAppServerEventNormalizer } from '../src/app-server-events.js'
import type { AppServerNotification } from '../src/app-server.js'
import { createClaudeEventNormalizer } from '../src/claude-events.js'
import { createCopilotEventNormalizer } from '../src/copilot-events.js'
import { createCursorEventNormalizer } from '../src/cursor-events.js'
import { createMuseEventNormalizer } from '../src/muse-events.js'
import { createOpenCodeEventNormalizer } from '../src/opencode-events.js'
import type { NormalizedRuntimeEvent } from '../src/codex-events.js'

const root = fileURLToPath(new URL('./fixtures/', import.meta.url))
function files(folder: string): string[] {
  return readdirSync(join(root, folder), { withFileTypes: true }).flatMap(file => {
    const path = folder === '' ? file.name : `${folder}/${file.name}`
    return file.isDirectory() ? files(path) : [path]
  }).sort()
}

const context = { runId: 'fixture', missionId: 'fixture', now: () => new Date('2026-12-16T12:00:00Z') }
const adapters = {
  claude: createClaudeEventNormalizer,
  cursor: createCursorEventNormalizer,
  copilot: createCopilotEventNormalizer,
  opencode: createOpenCodeEventNormalizer,
  muse: createMuseEventNormalizer,
  antigravity: createAntigravityEventNormalizer,
} as const

type WireRow = {
  dir: string
  message?: { method?: string; params?: AppServerNotification["params"] }
}

function replay(path: string): NormalizedRuntimeEvent[] {
  const family = path.split('/')[0]!
  const lines = readFileSync(join(root, path), 'utf8').split(/\r?\n/).filter(line => line.trim().length > 0)
  if (family === 'codex') {
    // The fixture interleaves messages sent and received by the app server.
    // For tool rows, only inbound server notifications reach its event adapter.
    const adapter = createAppServerEventNormalizer(context)
    return lines.flatMap(raw => {
      const row = JSON.parse(raw) as WireRow
      return row.dir === 'in' && row.message?.method !== undefined
        ? adapter.accept({ method: row.message.method, params: row.message.params })
        : []
    })
  }
  if (family === 'acp') {
    const adapter = createAcpEventNormalizer({ ...context, runtime: path.includes('/copilot-') ? 'copilot' : 'opencode' })
    let prompted = false
    return lines.flatMap((raw, i) => {
      const row = JSON.parse(raw) as WireRow
      if (row.dir === 'out' && row.message?.method === 'session/prompt') prompted = true
      // Loaded ACP history before the prompt is not this run's work.
      return prompted && row.dir === 'in' && row.message?.method === 'session/update'
        ? adapter.accept({ raw: JSON.stringify(row.message), sequence: i + 1 })
        : []
    })
  }
  const make = family.startsWith('agy-') ? createAgyEventNormalizer : adapters[family as keyof typeof adapters]
  if (make === undefined) throw new Error(`Tool-row fixture needs a replay adapter: ${path}`)
  const adapter = make(context)
  return lines.flatMap((raw, i) => adapter.accept({ raw, sequence: i + 1 }))
}

function allDetails(details: readonly ActivityDetail[]): ActivityDetail[] {
  return details.flatMap(detail => [detail, ...allDetails(detail.children ?? [])])
}

const captures = files('')
const transcripts = captures.filter(path => path.endsWith('.jsonl'))

it('accounts for every runtime fixture, including non-transcript support files', () => {
  for (const path of captures) {
    if (path.endsWith('.jsonl')) continue
    // No tool event stream: stderr reports, docs, a Codex recording manifest,
    // Muse exec help, the Gemini eligibility notice, or the Apple model stub.
    expect(path).toMatch(/(?:\.txt$|\/README\.md$|^codex\/recording\.json$|^apple\/apple-model\.py$)/)
  }
  expect(transcripts).toContain('agy-2026-12-16/reads-three-files.jsonl')
})

it.each(transcripts)('projects tool rows with words, not bare identifiers: %s', path => {
  const events = replay(path)
  // This capture is a startup refusal, reported by finish rather than accept. It has no tool records.
  if (path !== 'agy-2026-10-02/unknown-model.jsonl') expect(events.length, path).toBeGreaterThan(0)
  const starts = events.filter(event => event.type === 'tool.started')
  const ids = new Set(starts.map(event => event.payload.name.trim().toLowerCase()))
  const activity = buildThread(events, { running: false }).filter(item => item.type === 'activity')
  const details = activity.flatMap(item => item.details)
  if (starts.length > 0) expect(details.length, path).toBeGreaterThan(0)

  for (const detail of allDetails(details)) {
    // Helper summaries, notes and file/plan structures have independent headings.
    if (detail.kind === 'helper' || detail.kind === 'note' || !detail.tool) continue
    expect(ids.has(detail.name.trim().toLowerCase()), `${path}: tool label "${detail.name}"`).toBe(false)
  }
  for (const row of activityEntries(details)) {
    if (row.kind !== 'tools') continue
    const label = foldedToolsNames(row.names)
    expect(label.trim(), path).not.toBe('')
    for (const name of row.names) expect(ids.has(name.trim().toLowerCase()), `${path}: folded label "${name}"`).toBe(false)
  }
})

it('binds all three captured agy 1.5.32 Path arguments before the row fallback', () => {
  const events = replay('agy-2026-12-16/reads-three-files.jsonl')
  expect(events.filter(event => event.type === 'tool.started').map(event => event.payload.command)).toEqual(
    ['a', 'b', 'c'].map(name => `/Users/person/agy-probe/${name}.txt`)
  )
})
