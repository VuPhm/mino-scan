#!/usr/bin/env bash
set -euo pipefail

export PATH="/usr/local/bin:/opt/homebrew/bin:$PATH"
cd "$(dirname "$0")/.."

VITE_BASE_PATH=/mino-scan/ pnpm --dir apps/web build

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

dist=apps/web/dist
for file in index.html manifest.webmanifest sw.js; do
  [[ -f "$dist/$file" ]] || fail "Missing $dist/$file"
done

[[ -d "$dist/assets" && -n "$(find "$dist/assets" -type f -name '*.wasm' -print -quit)" ]] ||
  fail "Missing .wasm file under $dist/assets/"

if grep -Eq "(src|href)=[\"']/assets/" "$dist/index.html"; then
  fail "Found root-relative /assets/ in $dist/index.html"
fi
grep -Eq "(src|href)=[\"']/mino-scan/assets/" "$dist/index.html" ||
  fail "Missing /mino-scan/assets/ references in $dist/index.html"

echo "PASS: GitHub Pages build includes HTML, manifest, service worker, WASM and /mino-scan/assets/ URLs."
