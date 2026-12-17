import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { createAgyEventNormalizer } from '../../../../../packages/runtime-adapters/src/agy-events.js'
import { activityEntries, activityTrace, buildThread } from './missionView.js'
import { fileToolWord } from './components/fileToolWord.js'

const records = readFileSync(new URL('../../../../../packages/runtime-adapters/test/fixtures/agy-2026-12-16/tools-1532.jsonl', import.meta.url), 'utf8').trimEnd().split('\n')

function replay(input: readonly string[] = records) {
  const normalizer = createAgyEventNormalizer({ runId: 'agy-tools', missionId: 'mission', sandbox: 'full-access', now: () => new Date('2026-12-16T00:00:00Z') })
  const events = input.flatMap((raw, index) => normalizer.accept({ sequence: index + 1, raw }))
  const details = buildThread(events, { running: false }).flatMap(item => item.type === 'activity' ? item.details : [])
  const entries = activityEntries(details, '/Users/person/agy-probe')
  return { events, details, entries }
}

describe('the rows from an Antigravity 1.5.32 run', () => {
  it('keeps the four commands in order with their output and exit code separate', () => {
    const { entries } = replay()
    const shells = entries.filter(entry => entry.kind === 'shell')
    expect(shells.map(entry => entry.command)).toEqual(['ls -la', 'grep -rn "beta" .', 'echo hi', 'curl -sS [https://example.com](https://example.com)'])
    expect(shells.map(entry => [entry.exitCode, entry.failed, entry.settled])).toEqual(Array.from({ length: 4 }, () => [0, false, true]))
    expect(shells[0]?.output?.startsWith('total 48\ndrwx')).toBe(true)
    expect(shells[1]?.output?.startsWith('./b.txt:1:beta\n./out.jsonl:11:')).toBe(true)
    expect(shells[2]?.output).toBe('hi\n')
    expect(shells[3]?.output?.startsWith('<!doctype html>')).toBe(true)
    for (const shell of shells) expect(shell.output).not.toMatch(/\r|Command exited with code|Command output:/)
  })

  it('says the same command failed when the echo receipt instead says exit 1', () => {
    const input = records.map((record, index) => index === 12 ? record.replace('Command exited with code 0.', 'Command exited with code 1.') : record)
    const { events, entries } = replay(input)
    expect(events.filter(event => event.type === 'tool.failed')).toHaveLength(1)
    expect(entries.find(entry => entry.kind === 'shell' && entry.command === 'echo hi')).toMatchObject({
      settled: true, failed: true, exitCode: 1, output: 'hi\n',
    })
  })

  it('does not treat a non-command body as a shell receipt', () => {
    const receipt = 'Command exited with code 1.\n\nCommand output:\nbody\r\n'
    const input = records.map((raw, index) => {
      if (index !== 10) return raw
      const record = JSON.parse(raw)
      record.step_update.tool_info.output = receipt
      return JSON.stringify(record)
    })
    const { events } = replay(input)
    const edit = events.find(event => event.type === 'tool.completed' && event.payload.name === 'edit_file')
    expect(edit?.payload).toMatchObject({ output: receipt })
    expect(edit && 'exitCode' in edit.payload).toBe(false)
  })

  it('keeps the two Path-only edits as named unreported changes, without a made-up diff', () => {
    const { events, details, entries } = replay()
    expect(entries.flatMap(entry => entry.kind === 'unreported' ? [[entry.name, fileToolWord(entry.tool ?? ''), entry.settled, entry.failed]] : [])).toEqual([
      ['d.txt', 'Write', true, false], ['a.txt', 'Edit', true, false],
    ])
    expect(entries.filter(entry => entry.kind === 'file')).toHaveLength(0)
    expect(events.filter(event => event.type === 'tool.completed' && /^(write|edit)_file$/.test(event.payload.name))
      .map(event => event.type === 'tool.completed' && [event.payload.command, event.payload.patch, event.payload.output])).toEqual([
      ['/Users/person/agy-probe/d.txt', undefined, undefined], ['/Users/person/agy-probe/a.txt', undefined, undefined],
    ])
    expect(activityTrace(details, events, 'completed', undefined, true, '/Users/person/agy-probe').find(segment => segment.key === 'files')?.text).toBe('2 files')
  })

  it('does not manufacture a changed file when the named edit was refused', () => {
    const input = records.map((record, index) => index === 10 ? record.replace('"DONE"', '"ERROR"') : record)
    const { events, details } = replay(input)
    expect(activityTrace(details, events, 'completed', undefined, true, '/Users/person/agy-probe').find(segment => segment.key === 'files')?.text).toBe('1 file')
  })
})
