import { isImagePath } from './image-files.js'

/**
 * THE PICTURE A REPLY'S LINK POINTS AT, AS A PATH ON THIS COMPUTER (1 Dec 2026).
 *
 * Antigravity reports a render it made as a plain Markdown link to a file
 * URL -- `[lineup-2.png](file:///Users/.../rounds/lineup-2.png)` -- which its
 * own window draws as the picture. Locust drew the file name only, so Colin
 * had to open Finder to see the work: "Pretty sure anti-gravity is trying to
 * show images here?"
 *
 * This answers one question: is this link a local picture, and if so which
 * path does it name. It decides nothing about whether that path may be read:
 * the host does (workspace-image.ts), with the same folder rules and size cap
 * as an attached picture. What it refuses here never reaches the host at all:
 *
 *   - every web address. Local-first: a reply never makes this app fetch
 *     anything, and a picture on a server is the server's to show.
 *   - every scheme but `file:`, and a `file:` URL that names another machine
 *     (`file://server/share/x.png`). Looking at a share makes Windows sign in
 *     to that server, which is the same reason named-files.ts refuses them.
 *   - `\\server\share` and `//server/share` paths, for the same reason.
 *   - anything that is not a format this app paints (image-files.ts): SVG is
 *     a document that can carry script, so it stays a name.
 */
export function localImagePath(href: string): string | undefined {
  const trimmed = href.trim()
  if (trimmed.length === 0 || trimmed.length > 2048 || /[\u0000-\u001f\u007f]/.test(trimmed)) return undefined
  let path: string
  const scheme = /^([a-z][a-z\d+.-]*):/i.exec(trimmed)
  // A Windows drive (`C:/x.png`) looks like a one-letter scheme and is not one.
  if (scheme !== null && !/^[a-z]:[\\/]/i.test(trimmed)) {
    if (scheme[1]!.toLowerCase() !== 'file') return undefined
    // `file:///abs` or `file://localhost/abs`; any other host is another machine.
    const rest = /^file:\/\/(?:localhost)?(\/[^?#]*)$/i.exec(trimmed)
    if (rest === null) return undefined
    try {
      path = decodeURIComponent(rest[1]!)
    } catch {
      return undefined
    }
    // `file:///C:/x.png` names `C:/x.png`.
    if (/^\/[a-z]:[\\/]/i.test(path)) path = path.slice(1)
  } else {
    path = trimmed
  }
  if (/^[\\/]{2}/.test(path) || /[\u0000-\u001f\u007f]/.test(path)) return undefined
  return isImagePath(path) ? path : undefined
}
