/**
 * The word a file row's status shows for the tool that touched it.
 *
 * The runtime's own tool name, which is a word for most of them (`read`,
 * `edit`) -- but Codex reports every change as a record TYPE, `file_change`,
 * and a row reading "src/signup.ts  file_change" was an internal name on the
 * screen (first-impressions drive, 0.349). That one becomes a word.
 */
/*
 * The word beside a row, in Claude Code's own tool words (0.545). Cursor's
 * 0.544 pass: the same read said `Read` on Claude, `read` on Cursor and
 * `view_file` on Antigravity. Every runtime's read, search, listing and fetch
 * now says what Claude Code's would; a word with no counterpart stays its own.
 */
const CLAUDE_TOOL_WORDS: readonly (readonly [RegExp, string])[] = [
  [/^(read|read_?file|readfile|view|view_?file|view_?file_?outline|view_?code_?item|open_?file|readtoolcall)$/i, 'Read'],
  // Antigravity's older and 1.5.32 tool names.
  [/^(write_file|write_?to_?file)$/i, 'Write'],
  [/^(edit_file|replace_file_content|multi_replace_file_content)$/i, 'Edit'],
  [/^(grep|grep_?search|ripgrep|codebase_?search|semsearch)$/i, 'Grep'],
  [/^(glob|find_?by_?name|file_?search|list_?dir|list_?directory|listdir|ls)$/i, 'Glob'],
  [/^(web_?search|search_?web|websearch)$/i, 'WebSearch'],
  [/^(fetch|web_?fetch|read_?url(_?content)?|url_?content)$/i, 'WebFetch'],
  // Codex's image tool (0.610): "imageGeneration" on a row read as a program's name.
  [/^(image_?generation|image_?gen|generate_?image)$/i, 'Image']
]

export function fileToolWord(tool: string): string {
  if (tool === 'file_change') return 'changed'
  return CLAUDE_TOOL_WORDS.find(([pattern]) => pattern.test(tool))?.[1] ?? tool.replace(/([a-z0-9])([A-Z])/g, '$1 $2').replace(/[_-]+/g, ' ')
}
