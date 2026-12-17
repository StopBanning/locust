**Bottom line:** Antigravity's ~2.3 s overhead comes from **forced thinking tokens + a 10k–30k-token prompt + per-turn bookkeeping (`checkpoint`/title)**, and you can strip most of it with a custom agent (`excludeDefaultComponents: true`)—or use **`gemini --acp`** with `GEMINI_SYSTEM_MD`.

---

### 1. Where Antigravity's ~2.3 s goes

#### Where the time goes
* **Huge prompt every turn (Sure):** In [wire.log](file:///Users/person/voice-drive/run/wire.log#L8), turn 1 sent **10,394 `inputTokens`** before any tool output, versus ~300–500 tokens on the lean route (`--tools ""`).
* **Forced thinking (Sure):** `agy models` exposes only thinking variants for `gemini-4-hydrogen`/`neon` (`low`/`medium`/`high`)—there is **no `none` tier**. By contrast, `claude -p` in [bench_live.py](file:///Users/person/voice-drive/bench_live.py#L171-L174) runs without extended thinking.

#### What you CAN turn off
* **Replace the default system prompt (Sure that the mechanism exists; Guess on whether `call_mcp_tool` survives `tools: []`):**
  Put `.agents/agents/voice-drive.md` inside the scratch `cwd`:
  ```markdown
  ---
  name: voice-drive
  excludeDefaultComponents: true
  tools: []
  ---
  ```
  Then launch:
  ```bash
  agy acp \
    --agent voice-drive \
    --disable-telemetry
  ```
  *Caveat (unverified):* test whether MCP servers survive `tools: []`.
  *(Note: ACP's `initialize` advertises `systemPrompt.append: true`—append only.)*

---

### 2. The Gemini CLI route

#### Exact scratch `$SCRATCH/.gemini/settings.json`
```json
{
  "tools": { "core": [] },
  "model": { "skipNextSpeakerCheck": true },
  "modelConfigs": {
    "customAliases": {
      "vd-fast": { "extends": "chat-base", "modelConfig": { "model": "gemini-3-flash-preview" } }
    }
  }
}
```
*(Swap `"model"` to `"gemini-3.5-flash"` / `"gemini-3.5-flash-lite"` depending on the account, or `"gemini-2.5-flash"` with `"thinkingBudget": 0`.)*

### 3. Tool & prompt changes

1. **Fix three contradictions in [vd.swift](file:///Users/person/voice-drive/vd.swift) that fight [prompt.txt](file:///Users/person/voice-drive/prompt.txt) (Sure):**
   * `look` description ([vd.swift](file:///Users/person/voice-drive/vd.swift#L541)): says `"Call it first."`
   * `look` output ([vd.swift](file:///Users/person/voice-drive/vd.swift#L276)): says `"Switch with use_app."`
   Gemini models follow tool descriptions very literally; rewriting these to match [prompt.txt](file:///Users/person/voice-drive/prompt.txt#L1) avoids extra `look`/`use_app` turns.
2. **Allow `{"app": "Name"}` as a step inside `steps` in `do` (Sure):**
   Two-app requests like ask #3 (`"500 times 632 and then go to Wikipedia"`) cost **2 `do` calls / 3 model turns** (`7.8 s` on Hydrogen, `20.1 s` on Neon).
3. **Honest scores in the hand-over:**
   1. [proof.md](file:///Users/person/skills/style-anything/references/proof.md#L293-L298) (`skills/style-anything/references/proof.md:293-298`)

#### Existing Systems That Would Now Fall Short

*(No existing system was modified; audited against the new rules across `systems/` and `proof/`.)*

| System | New rules where it falls short | What is missing |
|---|---|---|
| `classic-hotel-pixel` | Lessons 2, 3, 4, 5, 7 | Has Law 11 + `## People` recipe, but no structural face/figure or lettering/sign check in `checks.js` |
| `eighties-ident-logo` | Lessons 3, 4, 5, 7 | `sources.md` omits how the originals were produced (optical backlit film vs. early CGI) |
| `one-bit-dither` | Lessons 2, 3, 4 | Strongest fit (Law 11, 3D head recipe, structural `checkHeadLandmarks`, `#` dither) |
| `year-story` | Lessons 5, 7 | Meets Lessons 3–4 (records WebGL/CSS/OFL construction in `sources.md`) |
