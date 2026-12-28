#!/bin/bash
# Execute the original TypeScript at the pinned Electron referee, never the live UI.
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
root="$(git -C "$here" rev-parse --show-toplevel)"
ref=3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f
temp="$(mktemp -d)"
trap 'rm -rf "$temp"' EXIT
git -C "$root" archive "$ref" apps/desktop/src/renderer/src apps/desktop/src/shared packages/runtime-adapters/src packages/runtime-adapters/test/fixtures | tar -x -C "$temp"
LOCUST_REFEREE_ROOT="$temp" node --import "$here/scripts/electron-record/steps-loader.mjs" "$here/scripts/electron-record/steps.mjs" > "$here/parity/recorded/steps.jsonl"
