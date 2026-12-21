import { randomBytes } from 'node:crypto'
import { readFile, realpath, stat } from 'node:fs/promises'
import { basename, dirname, extname, isAbsolute, join, relative, resolve, sep } from 'node:path'

/**
 * A WEB PAGE A TEAMMATE MADE, SHOWN WORKING, INSIDE LOCUST (0.425).
 *
 * Colin, 2026-09-28, deciding fresh-eyes finding f045: "we don't want users to
 * have to leave our app to see their html only to ask themselves why they
 * even used us in the first place. Full functionality, sacrifice nothing."
 * (docs/DECISION-2026-09-28-PAGE-PREVIEW.md.)
 *
 * So a page is served to a frame in the viewer at its own address,
 * `locust-page://<token>/<path in the folder>`, from its own folder -- its
 * CSS, scripts and images load as they would from a web server -- and it runs
 * there. What keeps that safe is where it runs, not what it may do:
 *   - its own ORIGIN, never the app's, so it cannot reach the window it sits
 *     in, and the host answers IPC from the top frame only (fromOwnWindow);
 *   - no preload in a sub-frame, so no `window.desktop`;
 *   - files served from inside the folder it came from, checked on the REAL
 *     path, so a link or junction inside the folder cannot serve one outside;
 *   - that folder is the PAGE'S OWN, and nothing hidden or key-like in it is
 *     served at all (0.455, below);
 *   - the session still refuses every device permission.
 * A token is random per root and per launch: the address says nothing about
 * the disk, and one from last week opens nothing.
 */
export const PAGE_SCHEME = 'locust-page'
export const PAGE_EXTENSIONS: ReadonlySet<string> = new Set(['html', 'htm'])

/** The largest file the preview serves. A page's video can be large; nothing here should be 200MB. */
export const MAX_PAGE_FILE_BYTES = 64 * 1024 * 1024

const TYPES: Readonly<Record<string, string>> = {
  html: 'text/html; charset=utf-8', htm: 'text/html; charset=utf-8', css: 'text/css; charset=utf-8',
  js: 'text/javascript; charset=utf-8', mjs: 'text/javascript; charset=utf-8', json: 'application/json; charset=utf-8',
  svg: 'image/svg+xml', png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', webp: 'image/webp',
  avif: 'image/avif', ico: 'image/x-icon', woff: 'font/woff', woff2: 'font/woff2', ttf: 'font/ttf', otf: 'font/otf',
  mp4: 'video/mp4', webm: 'video/webm', mp3: 'audio/mpeg', wav: 'audio/wav', ogg: 'audio/ogg', txt: 'text/plain; charset=utf-8',
  md: 'text/plain; charset=utf-8', csv: 'text/plain; charset=utf-8', xml: 'application/xml', wasm: 'application/wasm', pdf: 'application/pdf'
}

/**
 * WHAT A PAGE MAY NEVER READ (0.455).
 *
 * A page runs by itself, and may load from the web as a browser page does --
 * so what it can READ is what it could send away. A stand-in QA session
 * (QA-2026-09-29, Q1) had a model write a landing page that fetched `/.env`,
 * `/.git/config` and `/secrets/token.txt` from its own origin and posted them
 * to a listener: the page was served from the WHOLE project, when it only
 * ever needed its own folder. A prompt injection in a README the model read
 * is all it would take, and in Auto nothing is asked.
 *
 * So a page is served from the folder it sits in (and what is under it),
 * never the project around it; and nothing hidden (any part of the path
 * starting with a dot: .env, .git, .ssh, .npmrc, .locust) and nothing
 * shaped like a key or a secrets store is served even there. What a page
 * links to -- its CSS, scripts, images, fonts, data -- is none of those.
 * The cost: a page that reaches UP a folder (`../css/site.css`) loses that
 * file in the preview; opened in a browser it still has it.
 */
const KEY_FILE = /\.(pem|key|p12|pfx|jks|keystore|kdbx|ppk|asc|gpg)$|^id_(rsa|dsa|ecdsa|ed25519)|^(credentials|secrets?|service-account[^/]*)\.(json|ya?ml|toml|txt)$/i
const SECRET_FOLDER = /^(secrets?|credentials|private|keys)$/i
export function neverServed(inside: string): boolean {
  const parts = inside.split(/[\\/]+/).filter((part) => part !== '')
  return parts.some((part, index) => part.startsWith('.') || (index < parts.length - 1 ? SECRET_FOLDER.test(part) : KEY_FILE.test(part)))
}

export function isPagePath(path: string): boolean {
  return PAGE_EXTENSIONS.has(extname(path).slice(1).toLowerCase())
}

/** Whether `inner` is `outer` or inside it, on a platform where case may not matter. */
function within(inner: string, outer: string, platform: NodeJS.Platform): boolean {
  const fold = (value: string): string => {
    const full = resolve(value).replace(/[\\/]+$/, '')
    return platform === 'win32' ? full.toLowerCase() : full
  }
  const a = fold(inner)
  const b = fold(outer)
  return a === b || a.startsWith(b + sep)
}

export interface PageServer {
  /** The address for a page inside one of the roots, or why it has none. */
  urlFor(path: string): Promise<{ readonly ok: true; readonly url: string } | { readonly ok: false; readonly message: string }>
  /** Answer one request made to the scheme. */
  handle(requestUrl: string): Promise<Response>
}

export function createPageServer(options: {
  /** The folders a page may be served from, read at every request. */
  readonly roots: () => Promise<readonly string[]>
  /**
   * The folder a RELATIVE path is read from (0.446): the one teammates work
   * in. A runtime may name the page it wrote relative to that folder --
   * OpenCode does, and a comparison column's page sits in its copy under
   * `.locust/compare/` -- and the main process's own working folder is
   * wherever Locust was launched from, so such a page read as "not there".
   */
  readonly base?: () => string | undefined
  readonly platform?: NodeJS.Platform
}): PageServer {
  const platform = options.platform ?? process.platform
  const tokens = new Map<string, string>()
  const tokenFor = (root: string): string => {
    for (const [token, held] of tokens) if (within(held, root, platform) && within(root, held, platform)) return token
    const token = randomBytes(12).toString('hex')
    tokens.set(token, root)
    return token
  }
  const realRoots = async (): Promise<readonly string[]> =>
    (await Promise.all((await options.roots()).map((root) => realpath(root).catch(() => undefined)))).filter((root): root is string => root !== undefined)
  return {
    async urlFor(path) {
      if (!isPagePath(path)) return { ok: false, message: 'Only a web page (.html) opens as a page.' }
      const from = options.base?.()
      const full = isAbsolute(path) || from === undefined ? resolve(path) : resolve(from, path)
      // A comparison column's copy is removed once one is kept, and the kept
      // one's page is then in the folder itself, at the same place (0.446) --
      // whether the copy was a worktree in the folder or, in a folder that is
      // not a git project, a plain copy under ~/.locust/compare (0.448).
      const kept = from === undefined ? undefined : /[\\/]\.locust[\\/]compare[\\/]cmp_[A-Za-z0-9]+-[abc][\\/](.+)$/.exec(full)
      const real = await realpath(full).catch(async () =>
        kept?.[1] !== undefined && from !== undefined ? realpath(join(from, kept[1])).catch(() => undefined) : undefined
      )
      if (real === undefined) return { ok: false, message: 'That page is not there. The teammate named it but did not write it.' }
      const project = (await realRoots()).find((candidate) => within(real, candidate, platform))
      if (project === undefined) return { ok: false, message: 'That page is outside the folder your teammates work in, so Locust will not open it.' }
      // The page's own folder, never the project around it (0.455).
      return { ok: true, url: `${PAGE_SCHEME}://${tokenFor(dirname(real))}/${encodeURIComponent(basename(real))}` }
    },
    async handle(requestUrl) {
      const refuse = (status: number, text: string): Response => new Response(text, { status, headers: { ...PAGE_LIMITS, 'content-type': 'text/plain; charset=utf-8' } })
      let url: URL
      try {
        url = new URL(requestUrl)
      } catch {
        return refuse(400, 'Not an address.')
      }
      const root = tokens.get(url.hostname)
      if (root === undefined) return refuse(404, 'Nothing is served here.')
      let inside: string
      try {
        inside = decodeURIComponent(url.pathname)
      } catch {
        return refuse(400, 'Not an address.')
      }
      const wanted = resolve(join(root, inside))
      if (!within(wanted, root, platform)) return refuse(403, 'Outside the page\'s folder.')
      if (neverServed(relative(root, wanted))) return refuse(403, 'Hidden files and keys are never served to a page.')
      let real = await realpath(wanted).catch(() => undefined)
      if (real === undefined || !within(real, root, platform)) return refuse(404, 'Not found.')
      let measured = await stat(real).catch(() => undefined)
      if (measured?.isDirectory() === true) {
        real = await realpath(join(real, 'index.html')).catch(() => undefined)
        if (real === undefined || !within(real, root, platform)) return refuse(404, 'Not found.')
        measured = await stat(real).catch(() => undefined)
      }
      if (measured === undefined || !measured.isFile()) return refuse(404, 'Not found.')
      // The file it RESOLVES to is judged too (QA-2026-09-29 round 2, R34):
      // `dotenv.txt -> .env` and `gitconfig.txt -> .git/config` were served,
      // the rule having seen only the innocent name asked for.
      if (neverServed(relative(root, real))) return refuse(403, 'Hidden files and keys are never served to a page.')
      if (measured.size > MAX_PAGE_FILE_BYTES) return refuse(413, 'Too large to serve here.')
      const body = await readFile(real)
      const type = TYPES[extname(real).slice(1).toLowerCase()] ?? 'application/octet-stream'
      return new Response(body, { status: 200, headers: { ...PAGE_LIMITS, 'content-type': type, 'cache-control': 'no-store', 'access-control-allow-origin': '*' } })
    }
  }
}

/**
 * WHERE A PAGE MAY REACH ON THE WEB (QA-2026-09-29 round 2, R34 b/c).
 *
 * A page at the project's root reads the project -- that is what a page that
 * charts `data.csv` is for -- and it could post what it read anywhere: the
 * QA stand-in's page read `config.json`, `prod.env`, `data/customers.csv` and
 * sent them to a listener. No list of file names can say which files are
 * secret. So the other half closes instead, the way Claude's own artifacts
 * work: a page may LOAD libraries, stylesheets and fonts from the common
 * public hosts, and reach nowhere else, so what it reads stays on this
 * machine. Colin, 2026-09-29: run with the suggestion.
 *
 * GET and HEAD only, over https: loading, never sending. Everything else a
 * page asks of the web -- fetch, a beacon, an image or a frame from another
 * site, a form post, a socket -- is refused by the packaged app's one filter.
 */
export const PAGE_LIBRARY_HOSTS: readonly string[] = [
  'cdnjs.cloudflare.com',
  'cdn.jsdelivr.net',
  'unpkg.com',
  'esm.sh',
  'cdn.tailwindcss.com',
  'code.jquery.com',
  'fonts.googleapis.com',
  'fonts.gstatic.com'
]

const LIBRARIES = PAGE_LIBRARY_HOSTS.map((host) => `https://${host}`)

/**
 * THE SAME LIMIT, ON THE PAGE ITSELF. The filter judges web requests; not all a page can send is one. So every answer
 * of the page server says where its page may reach, and Chromium holds the page to it, with the frames and workers it
 * makes. A page cannot take back what its own address was served with. Both are needed:
 *   - `connection-allowlist` holds a page and its frames, whatever they connect with;
 *   - `content-security-policy` holds its workers too, and keeps another site's page out of its frames. The rest of
 *     it is as open as a page is without one: inline script, eval, data: and blob: all still work.
 * Only previewed pages are served with these: Locust's own window, its calls and the browser's tabs are as they were.
 */
export const PAGE_LIMITS: Readonly<Record<string, string>> = {
  'connection-allowlist': `(response-origin ${LIBRARIES.map((host) => `"${host}/*"`).join(' ')})`,
  'content-security-policy': [
    `default-src 'self' 'unsafe-inline' 'unsafe-eval' data: blob: ${LIBRARIES.join(' ')}`,
    "frame-src 'self' data: blob:",
    "object-src 'self' data: blob:"
  ].join('; ')
}

export function pageMayReach(requestUrl: string, method: string): boolean {
  let url: URL
  try {
    url = new URL(requestUrl)
  } catch {
    return false
  }
  if (url.protocol !== 'https:' || url.username !== '' || url.password !== '' || url.port !== '') return false
  if (method !== 'GET' && method !== 'HEAD') return false
  return PAGE_LIBRARY_HOSTS.includes(url.hostname.toLowerCase())
}

/**
 * Whether a request comes from a page shown in the preview, or from inside
 * one -- a frame the page itself embedded (0.425). Packaged Locust refuses
 * every web request its own window makes; a page is allowed its own, as it
 * would have in a browser. The app's top frame is never a page.
 */
export function fromPagePreview(frame: { readonly url: string; readonly parent: unknown } | null | undefined): boolean {
  let current = frame as { readonly url: string; readonly parent: unknown } | null | undefined
  for (let depth = 0; current !== null && current !== undefined && depth < 16; depth += 1) {
    if (current.url.startsWith(`${PAGE_SCHEME}://`)) return true
    current = current.parent as { readonly url: string; readonly parent: unknown } | null
  }
  return false
}
