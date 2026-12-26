# Code-ink referee fixtures

The original examples under `samples/` each have 30–60 lines. They cover all
31 grammars in the pinned Electron `codeColors.ts` (3f8b2e0b2, lines 25–57).
There are no borrowed project snippets. The same sample is run against every
alias of its grammar (35 aliases, lines 60–96); the alias output must be exactly
the canonical output. No language outside that table is being scored.

The referee calls Electron's own exported `colourCode` with its actual
JavaScript regex engine and CSS-variables theme (codeColors.ts:135–145,
160–177). A missing answer, absent characters, or any alias difference is a
generation error; there is no fallback tokenizer. Each raw line's token
content and optional color are saved. The Electron palette resolves the actual
variables from shell.css:1547–1561 and tokens.css (dark:255–409,
light:842–880); equal ink colors need not have equal semantic token names.

From this directory in a checkout that has the pinned git object available:

```sh
referee=$(mktemp -d)
python3 restore_referee.py "$referee"
node --experimental-strip-types generate.mjs "$referee"
```

The first command's dependencies are Python 3 + PyYAML and curl, used only to
restore the public, integrity-checked pnpm lockfile packages in the throwaway
directory. It downloads exact tarballs and verifies their lockfile SHA-512
integrities; it does not install the desktop app, run npm scripts, or access
an account. The second command needs Node 24, executes the exact pinned
Electron TypeScript module unmodified, and requires no network. Neither the
dependencies nor the temporary checkout are shipped or used by Native.

`oracle.json`: 31 canonical samples, 35 checked aliases, raw token spans and the
two palettes. The source's terminal whitespace is trimmed, as a fence's final
newline is not part of the drawn code; interior whitespace is preserved.

`streaming.json`: the same TypeScript, Python, and shell samples every tenth
Unicode scalar value and at completion. Each prefix contains all the original
characters and the actual referee answer even if it ends partway through a
string, comment or expression. These are diagnostic oracle data; the Native
streaming path is tested separately so an asynchronous paint cannot be
mistaken for a lexical match.
