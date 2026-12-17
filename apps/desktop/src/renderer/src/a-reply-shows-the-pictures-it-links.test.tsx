import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { localImagePath } from '../../shared/local-image-link.js'
import type { WorkspaceImageResponse } from '../../shared/ipc.js'
import { readReplyPictures, replyPictureLinks } from './replyPictures.js'
import type { ReplyPictureAnswer, ReplyPictureLink } from './replyPictures.js'
import { ThreadImagesContext } from './threadImages.js'
import { AgentText } from './components/ThreadItems.js'

// SSR runs no effects, so the host's answers are supplied at the hook: what each test says the host answered.
const host = vi.hoisted(() => ({ calls: [] as (readonly ReplyPictureLink[])[], answer: (_link: ReplyPictureLink): ReplyPictureAnswer | undefined => undefined }))
vi.mock('./components/ReplyPictures.js', async (original) => ({
  ...(await original<typeof import('./components/ReplyPictures.js')>()),
  useReplyPictures: (links: readonly ReplyPictureLink[]) => {
    host.calls.push(links)
    return new Map(links.flatMap((link) => { const said = host.answer(link); return said === undefined ? [] : [[link.href, said] as const] }))
  }
}))

const attached = vi.hoisted(() => ({ paths: [] as string[] }))
vi.mock('./components/AttachedImage.js', () => ({ AttachedImage: ({ path }: { path: string }) => { attached.paths.push(path); return null } }))

afterEach(() => { attached.paths = []; host.calls = []; host.answer = () => undefined; vi.unstubAllGlobals() })

const PNG = 'file:///Users/locust/work/locust-wt/style-anything-logos/experiments/retro-logos/rounds/lineup-2.png'
const draw = (text: string, streaming = false, onOpenFile: ((path: string) => void) | undefined = vi.fn()) =>
  renderToStaticMarkup(<ThreadImagesContext.Provider value={{ folder: '/Users/locust/work/locust-wt/style-anything-logos', onOpenFile }}><AgentText text={text} streaming={streaming} pictures /></ThreadImagesContext.Provider>)
const shown = (link: ReplyPictureLink): ReplyPictureAnswer => ({ state: 'shown', dataUrl: 'data:image/png;base64,cGljdHVyZQ==', absolute: link.path })

describe('a reply shows the pictures it links', () => {
  it('turns a link into the path of a local picture, and nothing else', () => {
    expect(localImagePath(PNG)).toBe('/Users/locust/work/locust-wt/style-anything-logos/experiments/retro-logos/rounds/lineup-2.png')
    expect(localImagePath('file://localhost/tmp/My%20Shot.PNG')).toBe('/tmp/My Shot.PNG')
    expect(localImagePath('file:///C:/work/shot.jpg')).toBe('C:/work/shot.jpg')
    expect(localImagePath('rounds/round-4.png')).toBe('rounds/round-4.png')
    expect(localImagePath('/abs/round-5.webp')).toBe('/abs/round-5.webp')
    expect(localImagePath('C:\\work\\shot.gif')).toBe('C:\\work\\shot.gif')
    for (const refused of ['https://example.com/a.png', 'http://localhost/a.png', 'file://server/share/a.png', '//server/share/a.png', '\\\\server\\share\\a.png', 'data:image/png;base64,AAAA', 'javascript:alert(1)//.png', 'file:///tmp/a.svg', 'file:///tmp/notes.md', 'file:///tmp/%E0%A4%A.png', 'chart.png?x=1']) {
      expect(localImagePath(refused), refused).toBeUndefined()
    }
  })

  it('finds each linked local picture once, in order, and never one in code or an image span', () => {
    const text = [
      `Lineup: [lineup-2.png](${PNG})`,
      '- **Round:** [round 4](rounds/round-4.png) and again [same](rounds/round-4.png)',
      '`[in code](rounds/code.png)` and ![inline](rounds/inline.png) and [notes](notes.md) and [web](https://example.com/w.png)',
      '```',
      '[fenced](rounds/fenced.png)',
      '```',
      '> quoted [round 5](rounds/round-5.png)'
    ].join('\n')
    expect(replyPictureLinks(text).map((link) => [link.caption, link.path])).toEqual([
      ['lineup-2.png', '/Users/locust/work/locust-wt/style-anything-logos/experiments/retro-logos/rounds/lineup-2.png'],
      ['round 4', 'rounds/round-4.png'],
      ['round 5', 'rounds/round-5.png']
    ])
  })

  it('draws a file-URL picture inside the folder as a thumbnail, keeping the link and using its words as the caption', () => {
    host.answer = shown
    const opened = vi.fn()
    const html = draw(`Lineup: [lineup-2.png](${PNG})`, false, opened)
    expect(html).toContain('lc-replypictures')
    expect(html).toContain('src="data:image/png;base64,cGljdHVyZQ=="')
    expect(html).toContain('lc-replypicture__caption" title="lineup-2.png">lineup-2.png</figcaption>')
    expect(html).toContain('aria-label="Open lineup-2.png"')
    // The words stay where they were written.
    expect(html).toMatch(/Lineup: <\/span><span class="lc-linklabel" title="file:\/\/\/[^"]+lineup-2\.png" data-path="[^"]+" data-picture="shown">lineup-2\.png<\/span>/)
  })

  it('keeps only the link for a picture outside the folders, and says why on hover', () => {
    host.answer = () => ({ state: 'refused', message: 'Outside the workspace.' })
    const html = draw('See [secret](file:///etc/secret.png).')
    expect(html).not.toContain('<img')
    expect(html).not.toContain('lc-replypictures')
    expect(html).toContain('title="file:///etc/secret.png\n\nPicture not shown: Outside the workspace."')
  })

  it('keeps the link with the reason for a missing file', () => {
    host.answer = () => ({ state: 'refused', message: 'No such file.' })
    const html = draw('[gone.png](rounds/gone.png)')
    expect(html).not.toContain('<img')
    expect(html).toContain('Picture not shown: No such file.')
  })

  it('leaves a link that is not a local picture exactly as it was', () => {
    host.answer = shown
    const html = draw('Read [the notes](docs/notes.md).')
    expect(html).toContain('<span class="lc-linklabel" title="docs/notes.md" data-path="docs/notes.md">the notes</span>')
    expect(html).not.toContain('lc-replypictures')
    expect(host.calls.flat()).toEqual([])
  })

  it('asks for nothing while the reply is still arriving, and draws the strip once it is final', () => {
    host.answer = shown
    const text = `Lineup: [lineup-2.png](${PNG})\n\nMore words still coming`
    const live = draw(text, true)
    expect(live).not.toContain('lc-replypictures')
    expect(host.calls.flat()).toEqual([])
    expect(draw(text, false)).toContain('lc-replypictures')
  })

  it('only a teammate reply has a strip: the same words elsewhere ask for nothing', () => {
    host.answer = shown
    const html = renderToStaticMarkup(<AgentText text={`[lineup-2.png](${PNG})`} streaming={false} />)
    expect(html).not.toContain('lc-replypictures')
    expect(host.calls.flat()).toEqual([])
  })

  it('reads through the host reader only, never the network, and drops a late answer', async () => {
    const fetch = vi.fn()
    vi.stubGlobal('fetch', fetch)
    const read = vi.fn(async (path: string): Promise<WorkspaceImageResponse> => (path.includes('gone') ? { ok: false, message: 'No such file.' } : { ok: true, path: `/abs/${path}`, dataUrl: 'data:image/png;base64,eA==' }))
    const answers: [string, ReplyPictureAnswer][] = []
    const links = replyPictureLinks(`[a](rounds/a.png) [gone](rounds/gone.png) [web](https://example.com/w.png) ${'![x](https://example.com/x.png)'}`)
    readReplyPictures(links, '/folder', read, (href, said) => answers.push([href, said]))
    await vi.waitFor(() => expect(answers).toHaveLength(2))
    expect(read.mock.calls).toEqual([['rounds/a.png', '/folder'], ['rounds/gone.png', '/folder']])
    expect(answers).toEqual([
      ['rounds/a.png', { state: 'shown', dataUrl: 'data:image/png;base64,eA==', absolute: '/abs/rounds/a.png' }],
      ['rounds/gone.png', { state: 'refused', message: 'No such file.' }]
    ])
    // A link handed in that is not a local picture never reaches the host, whatever path it carries.
    readReplyPictures([{ href: 'https://example.com/w.png', path: 'w.png', caption: 'w' }], '/folder', read, () => undefined)
    expect(read).toHaveBeenCalledTimes(2)
    const late: unknown[] = []
    readReplyPictures(links.slice(0, 1), '/folder', read, (...said) => late.push(said))()
    await Promise.resolve(); await Promise.resolve()
    expect(late).toEqual([])
    expect(fetch).not.toHaveBeenCalled()
  })

  it('draws a file-URL image span by its path, so the host is never handed a URL', () => {
    renderToStaticMarkup(<AgentText text={`![lineup](${PNG})`} streaming={false} />)
    expect(attached.paths).toEqual(['/Users/locust/work/locust-wt/style-anything-logos/experiments/retro-logos/rounds/lineup-2.png'])
  })
})
