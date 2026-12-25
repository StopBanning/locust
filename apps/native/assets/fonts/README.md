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
| `Geist-Variable.ttf` | A reply font to pick | github.com/vercel/geist-font at `d07fbc1`, `Geist[wght].ttf` | `73894e0448cae90a92b6c2f8732b7bb9acb7b94c418bff559dad4a18e1de9659` |
| `Geist-Italic-Variable.ttf` | Its italic | github.com/vercel/geist-font at `d07fbc1` | `a464348abe41a6392f18d04c0ac2ad3c26619357ff5fdd76aff3059116f45e62` |
| `Inter-Variable.ttf` | A reply font to pick | github.com/google/fonts at `0971bed`, trimmed: see below | `3984cb6f2f5095adc4e77c72afc72659d9b9fc6bccae2690a717ddeb14b59254` |
| `Inter-Italic-Variable.ttf` | Its italic | the same, trimmed | `c2c2988ad1e17c9882c3e4042366f6988d35317d5230362fa5519c18bf06eb06` |
| `AtkinsonHyperlegibleNext-Variable.ttf` | A reply font to pick | github.com/google/fonts at `0971bed` | `5a455d1cfa099b601ab70751bb9673e8fe1854dc4500c80e1a220d0d75e31745` |
| `AtkinsonHyperlegibleNext-Italic-Variable.ttf` | Its italic | github.com/google/fonts at `0971bed` | `ce9cffed32742ad2d9238c561a93220385e5934cdc02b8eb4097a50efa957dc6` |
| `AtkinsonHyperlegibleMono-Variable.ttf` | A code font to pick | github.com/google/fonts at `0971bed` | `5ce8b1698d1ded7dff2178c1a3ad159470085a58ea239e8b2cb88f4fb4a6f646` |
| `JetBrainsMono-Variable.ttf` | A code font to pick | github.com/google/fonts at `0971bed` | `48715a42ec242c21e9f02692891e147d022299a52e48d5e413e1a942193ffeda` |

All are under the SIL Open Font License 1.1; the licences sit beside the files (`GEIST-LICENSE.txt` for Geist and Geist Mono, `PAPER-MONO-OFL.txt` for Paper Mono). Figtree and Geist Mono fetched 11 Nov 2026, Paper Mono 14 Nov 2026.

The two Geist files were not fetched: 21 Dec 2026, macOS's CoreText read each `.woff2` and its tables were written out
as TrueType, unchanged but for the file's checksums. All 975 glyphs have the same outline and width as in the `.woff2`.

Not here: Anthropic Sans, which Electron uses for a teammate's reply. Electron vendors it from a third party's MIT
repackage, so its licence is checked before it goes into a binary that ships. Replies are in Figtree by choice (Colin, 11 Dec 2026).

The reply and code fonts to pick were fetched 11 Dec 2026; their licences are `INTER-OFL.txt`, `ATKINSON-NEXT-OFL.txt`,
`ATKINSON-MONO-OFL.txt`, `JETBRAINS-MONO-OFL.txt` and, for Geist, `GEIST-LICENSE.txt`. None reserves its name. Inter was
trimmed 25 Dec 2026 with fonttools: its optical size is set at 14 and it keeps Latin letters, punctuation, arrows and
maths signs, so 877 KB became 291 KB.
