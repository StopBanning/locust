# Paste and Match Style

Electron selects its Edit role in `apps/desktop/src/main/mac-menu.ts:31`. Add **Paste and Match Style** after Paste and before Delete, using AppKit’s `pasteAsPlainText:` selector and Option–Shift–Command–V. The nil-target item should validate only when the focused Rune field accepts insertion.

The responder hook in `vendor/rune/crates/rune/src/native_menu/standard_macos.rs:72–115` sends standard actions back through WinitView as key events. A plain-paste action needs its own route. The ordinary physical-key path queues the paste target in `vendor/rune/crates/rune/src/runtime/input/physical.rs:157`. The host’s fallback path in `vendor/rune/crates/rune/src/window/events.rs:415` calls the clipboard client directly. Both use the client’s `Purpose::paste` in `vendor/rune/crates/rune/src/clipboard.rs:204–219`, which asks the runtime which clipboard representations to read. A rich field can request HTML and RTF, and some handlers also accept images.

Capture the focused editable field when the action fires and request only `Forms::Text`. Use the existing paste reply path and its target guard so a reply cannot retarget to a field focused afterward. Route both menu clicks and the shortcut through the same plain request. Keep the ordinary Command–V path intact. This requires an AppKit responder route, a host call into the clipboard client, and a request bound to the focused field, so it exceeds an isolated runtime clipboard request.

Exercise menu order, selector, shortcut and enablement in AppKit. In a Rune fixture with text and formatted clipboard representations, check that regular Paste keeps formatting, Paste and Match Style inserts only text, and a focus change during the read cannot redirect the result.
