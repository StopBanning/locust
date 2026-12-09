import { configDefaults, defineConfig } from 'vitest/config'

// The release gate runs `vitest run` from here (_tools/ship.mjs). Another Claude session's worktree copy under
// .claude/worktrees/ holds a whole second repository, mid-edit; its tests are not this release's, and on 30 Nov
// 2026 one of them failed the 0.883.0 gate. Everything else is found as before.
export default defineConfig({
  test: {
    exclude: [...configDefaults.exclude, '**/.claude/**']
  }
})
