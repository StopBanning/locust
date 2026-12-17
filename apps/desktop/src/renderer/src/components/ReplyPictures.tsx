import { useContext, useEffect, useState } from 'react'
import type { ReactElement } from 'react'

import { ThreadImagesContext } from '../threadImages.js'
import { readReplyPictures } from '../replyPictures.js'
import type { ReplyPictureAnswer, ReplyPictureLink } from '../replyPictures.js'

/**
 * The host's answer for each local picture a finished reply links to.
 *
 * Asked once per reply and folder; the answers live as long as the reply is on
 * screen and no longer, as an attached picture's do (AttachedImage). An empty
 * list asks nothing, which is what a reply still streaming passes.
 */
export function useReplyPictures(links: readonly ReplyPictureLink[]): ReadonlyMap<string, ReplyPictureAnswer> {
  const { folder } = useContext(ThreadImagesContext)
  const key = `${folder ?? ''}\n${links.map((link) => link.href).join('\n')}`
  const [answers, setAnswers] = useState<{ readonly key: string; readonly map: ReadonlyMap<string, ReplyPictureAnswer> }>({ key: '', map: new Map() })
  useEffect(() => {
    if (links.length === 0) return undefined
    return readReplyPictures(links, folder, window.desktop?.readWorkspaceImage, (href, said) => {
      setAnswers((current) => {
        const map = new Map(current.key === key ? current.map : [])
        map.set(href, said)
        return { key, map }
      })
    })
    // `key` names everything the reads depend on.
  }, [key])
  return answers.key === key ? answers.map : EMPTY
}

const EMPTY: ReadonlyMap<string, ReplyPictureAnswer> = new Map()

/**
 * The strip itself: each picture the host drew, captioned with the link's
 * words, in the order the reply named them. A picture the host refused is not
 * here -- its link says why on hover instead.
 *
 * Pressing one opens it in the file viewer beside the conversation, as a
 * handed file does. Where there is no viewer it is only a picture: nothing
 * here opens a file with another program, and nothing here runs anything.
 */
export function ReplyPictureStrip({ links, answers }: {
  readonly links: readonly ReplyPictureLink[]
  readonly answers: ReadonlyMap<string, ReplyPictureAnswer>
}): ReactElement | null {
  const { onOpenFile } = useContext(ThreadImagesContext)
  const shown = links.flatMap((link) => {
    const said = answers.get(link.href)
    return said?.state === 'shown' ? [{ link, said }] : []
  })
  if (shown.length === 0) return null
  return (
    <div className="lc-replypictures">
      {shown.map(({ link, said }) => {
        const picture = <img className="lc-replypicture__img" src={said.dataUrl} alt={link.caption} loading="lazy" decoding="async" onError={(event) => { event.currentTarget.closest('.lc-replypicture')?.setAttribute('hidden', '') }} />
        return (
          <figure className="lc-replypicture" key={link.href}>
            {onOpenFile === undefined ? (
              <span className="lc-replypicture__frame" title={link.path}>{picture}</span>
            ) : (
              <button type="button" className="lc-replypicture__frame" title={`Open ${link.path}`} aria-label={`Open ${link.caption}`} onClick={() => onOpenFile(said.absolute)}>
                {picture}
              </button>
            )}
            <figcaption className="lc-replypicture__caption" title={link.caption}>{link.caption}</figcaption>
          </figure>
        )
      })}
    </div>
  )
}
