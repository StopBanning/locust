import { createContext } from 'react'

import { localImagePath } from '../../shared/local-image-link.js'
import type { WorkspaceImageResponse } from '../../shared/ipc.js'
import { parseAgentText, splitInlineCode } from './agentText.js'
import type { AgentBlock } from './agentText.js'

/**
 * THE PICTURES A FINISHED REPLY LINKS TO, DRAWN UNDER IT (1 Dec 2026).
 *
 * A teammate that made a picture often reports it as a plain link to the
 * file -- Antigravity always does -- and the thread drew the file's name and
 * nothing else. Now the link stays where it was written, and the picture it
 * names is drawn in a strip under the reply, captioned with the link's words.
 *
 * Only a LINK, not `![]()` image syntax: an image span is already drawn as a
 * picture where it stands (ThreadImage), and drawing it twice would be noise.
 *
 * Only once the reply is FINAL. A strip that grows while the words are still
 * arriving moves everything under it; handed files wait for the same reason.
 */

/** One local picture a reply links to: the path the link names, and the link's words. */
export interface ReplyPictureLink {
  readonly href: string
  readonly path: string
  readonly caption: string
}

/** More than this many and the rest stay links: a reply listing a folder of renders is not a gallery. */
export const MAX_REPLY_PICTURES = 12

/** The local pictures a reply's links name, in the order written, each path once. Code is never read. */
export function replyPictureLinks(text: string): readonly ReplyPictureLink[] {
  const found: ReplyPictureLink[] = []
  const seen = new Set<string>()
  const fromProse = (prose: string, depth = 0): void => {
    for (const span of splitInlineCode(prose)) {
      if (found.length >= MAX_REPLY_PICTURES) return
      if (span.kind === 'link') {
        const path = localImagePath(span.href)
        if (path === undefined || seen.has(path)) continue
        seen.add(path)
        found.push({ href: span.href, path, caption: span.text.trim().length > 0 ? span.text : path })
      } else if ((span.kind === 'strong' || span.kind === 'em') && depth < 4) {
        fromProse(span.text, depth + 1)
      }
    }
  }
  const fromBlocks = (blocks: readonly AgentBlock[], depth = 0): void => {
    for (const block of blocks) {
      if (block.kind === 'text' || block.kind === 'heading') fromProse(block.text)
      else if (block.kind === 'list') for (const item of block.items) [item.text, ...(item.paragraphs ?? [])].forEach((line) => fromProse(line))
      else if (block.kind === 'table') for (const row of [block.header, ...block.rows]) row.forEach((cell) => fromProse(cell))
      else if (block.kind === 'quote' && depth < 4) fromBlocks(parseAgentText(block.text), depth + 1)
    }
  }
  fromBlocks(parseAgentText(text))
  return found
}

/** What the host said about one linked picture. */
export type ReplyPictureAnswer =
  | { readonly state: 'shown'; readonly dataUrl: string; readonly absolute: string }
  | { readonly state: 'refused'; readonly message: string }

/**
 * Ask the host for each picture once, through the same reader an attached
 * picture uses. A late answer after `cancel` is dropped, so a closed thread
 * keeps nothing. A host that never answers leaves the link as it was.
 */
export function readReplyPictures(
  links: readonly ReplyPictureLink[],
  folder: string | undefined,
  read: ((path: string, folder?: string) => Promise<WorkspaceImageResponse>) | undefined,
  answer: (href: string, said: ReplyPictureAnswer) => void
): () => void {
  let live = true
  if (read !== undefined) {
    for (const link of links) {
      // Belt and braces: a link that is not a local picture never reaches the host.
      if (localImagePath(link.href) !== link.path) continue
      void read(link.path, folder)
        .then((said) => {
          if (!live) return
          answer(link.href, said.ok ? { state: 'shown', dataUrl: said.dataUrl, absolute: said.path } : { state: 'refused', message: said.message })
        })
        .catch(() => undefined)
    }
  }
  return () => {
    live = false
  }
}

/** The host's answers for the reply being drawn, so its links can say why a picture is not shown. */
export const ReplyPicturesContext = createContext<ReadonlyMap<string, ReplyPictureAnswer> | undefined>(undefined)

/** A linked picture's hover: where it points, and why it is not drawn when the host said no. */
export function pictureLinkTitle(href: string, said: ReplyPictureAnswer | undefined): string {
  if (said?.state === 'refused') return `${href}\n\nPicture not shown: ${said.message}`
  return href
}
