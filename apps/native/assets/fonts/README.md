# Fonts

The faces Electron's renderer uses (`renderer/src/tokens.css`), as TrueType, because Rune's text stack reads `.ttf`
and not the `.woff2` copies Electron ships. Compiled into the binary by `src/look/mod.rs` (`FONTS`), never fetched at
run time.

| File | Role | Source | SHA-256 |
| --- | --- | --- | --- |
| `Figtree-Variable.ttf` | The app's own voice: chrome, labels, controls | github.com/erikdkennedy/figtree at `032dfa7` (the commit Electron's woff2 came from), `fonts/variable/Figtree[wght].ttf` | `c8d9e77bb970c18f7b55fd2d8c91f86c9e9cc42696da9c3e7bc4fffba1d3ef5a` |
| `Figtree-Italic-Variable.ttf` | Its italic (two chrome states are set in italic) | the same commit, `fonts/variable/Figtree-Italic[wght].ttf` | `e9b7ab9c7c7eaed0ef891d163a7b4a055813cd2e8507fa727f2989f93acdca53` |
| `GeistMono-Variable.ttf` | The machine: paths, ids, commands | github.com/vercel/geist-font at `ef2597c`, `fonts/GeistMono/variable/GeistMono[wght].ttf` | `87c2aff9723544a9adaea19d92e42a33705c9723624801b6e0224c2206a6af0d` |
| `PaperMono-Variable.ttf` | The optional code font (Settings, Appearance, Code font; read at start) | github.com/paper-design/paper-mono at `74fc5537`, the variable font | `43369c40e211aab9dda29464b0d715c9f20d90118626a56659607108c9c03dfe` |
| `Geist-Regular.ttf` | Behind Figtree, for what Figtree does not draw | Electron's own `Geist-Regular.woff2` (`apps/desktop/src/renderer/src/assets/fonts`), unpacked | `f661473ba246cd0c4959cd01712825c25dc902d9e9aaeb28b3d74e74da098ae8` |
| `Geist-Medium.ttf` | The same, at 500 | Electron's own `Geist-Medium.woff2`, unpacked | `1c955cff59b06ef03275115ff8a2ff2017fdf86ac478f0c738eb335867d27f79` |

All are under the SIL Open Font License 1.1; the licences sit beside the files (`GEIST-LICENSE.txt` for Geist and Geist Mono, `PAPER-MONO-OFL.txt` for Paper Mono). Figtree and Geist Mono fetched 11 Nov 2026, Paper Mono 14 Nov 2026.

The two Geist files were not fetched: 21 Dec 2026, macOS's CoreText read each `.woff2` and its tables were written out
as TrueType, unchanged but for the file's checksums. All 975 glyphs have the same outline and width as in the `.woff2`.

Not here yet: Anthropic Sans, which Electron uses for a teammate's reply. Electron vendors it from a third party's MIT
repackage, so its licence is checked before it goes into a binary that ships. Replies use Figtree until then.
