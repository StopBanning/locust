// Node >= 24, with the exact Electron dependencies restored by restore_referee.py.
// No tokenizer is implemented here: colourCode is the pinned Electron function.
import { readFile, writeFile, readdir } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { execFileSync } from 'node:child_process'
const here = fileURLToPath(new URL('.', import.meta.url))
const folder = resolve(process.argv[2] ?? '')
const referee = join(folder, 'codeColors.ts')
const source = await readFile(referee, 'utf8')
const { grammarFor, colourCode } = await import(pathToFileURL(referee))
const languageNames = [...source.matchAll(/^  (\w+): \(\) => import\('shiki\/langs\//gm)].map(m => m[1])
const aliasesText = source.match(/const ALIASES:[\s\S]+?= \{([\s\S]+?)\n\}/)?.[1]
if (!aliasesText) throw new Error('Could not locate pinned alias table')
const aliases = [...aliasesText.matchAll(/^  (?:'([^']+)'|(\w+)): '([^']+)'/gm)].map(m => [m[1] ?? m[2], m[3]])
const files = (await readdir(join(here, 'samples'))).sort()
if (languageNames.length !== 31 || files.length !== languageNames.length || aliases.length !== 35) {
    throw new Error(`Unexpected corpus/table sizes: ${languageNames.length} languages, ${files.length} samples, ${aliases.length} aliases`)
}
async function paint(text, language) {
    const lines = await colourCode(text, language)
    // An undefined result is a failed oracle here, not permission to count
    // everything as plain text. Even unsupported constructs retain every byte.
    if (!lines || lines.map(line => line.map(t => t.content).join('')).join('\n') !== text) {
        throw new Error(`Missing/truncated oracle: ${language}`)
    }
    return lines
}
const languages = []
for (const language of languageNames) {
    // Code fences normally omit the terminal newline.
    const text = (await readFile(join(here, 'samples', language + '.txt'), 'utf8')).trimEnd()
    const names = aliases.filter(([, grammar]) => grammar === language).map(([alias]) => alias)
    const lines = await paint(text, language)
    for (const alias of names) {
        if (grammarFor(alias) !== language || JSON.stringify(await paint(text, alias)) !== JSON.stringify(lines)) {
            throw new Error(`Unexpected alias answer: ${alias}`)
        }
    }
    languages.push({ language, aliases: names, lines })
    console.error(`Oracle: ${language} plus ${names.length} aliases`)
}
const commit = '3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f'
const pinned = name => execFileSync('git', ['show', commit + ':apps/desktop/src/renderer/src/' + name], { cwd: here, encoding: 'utf8' })
const paletteSource = pinned('tokens.css')
const themeMap = {}
for (const [, variable, token] of pinned('shell.css').matchAll(/^  (--shiki-(?:foreground|token-[a-z-]+)): var\((--lc-[a-z-]+)\);$/gm)) {
    const values = [...paletteSource.matchAll(new RegExp('^  ' + token + ': (#[a-fA-F0-9]{6});$', 'gm'))].map(m => m[1])
    if (values.length !== 2) throw new Error('Unresolved theme token ' + token)
    themeMap[variable] = { token, dark: values[0], light: values[1] }
}
if (Object.keys(themeMap).length !== 13) throw new Error('Incomplete Electron palette')
await writeFile(join(here, 'oracle.json'), JSON.stringify({ commit, shiki: '4.4.3', themeMap, languages }) + '\n')
// Full prefix witnesses, including incomplete strings/comments and nested
// interpolation. Count Unicode scalar values rather than encoding bytes.
const streaming = []
for (const language of ['typescript', 'python', 'shellscript']) {
    const chars = Array.from((await readFile(join(here, 'samples', language + '.txt'), 'utf8')).trimEnd())
    const prefixes = []
    for (let count = 10; count < chars.length; count += 10) {
        prefixes.push({ count, lines: await paint(chars.slice(0, count).join(''), language) })
    }
    prefixes.push({ count: chars.length, lines: await paint(chars.join(''), language) })
    streaming.push({ language, prefixes })
}
await writeFile(join(here, 'streaming.json'), JSON.stringify({ commit, shiki: '4.4.3', streaming }) + '\n')
