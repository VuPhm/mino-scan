#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CRATES_DIR="${ROOT_DIR}/crates"
OUT_DIR="${ROOT_DIR}/apps/web/src/wasm-pkg"
WASM_PATH="${CRATES_DIR}/target/wasm32-unknown-unknown/release/wasm_web.wasm"

if ! command -v wasm-bindgen >/dev/null 2>&1; then
  echo "Error: wasm-bindgen CLI not found. Install with: cargo install wasm-bindgen-cli --locked" >&2
  exit 1
fi

echo "==> Building wasm-web (wasm32-unknown-unknown, release)..."
cargo build \
  --manifest-path "${CRATES_DIR}/Cargo.toml" \
  --package wasm-web \
  --target wasm32-unknown-unknown \
  --release

echo "==> Generating JS/TS bindings into ${OUT_DIR}..."
rm -rf "${OUT_DIR}"
mkdir -p "${OUT_DIR}"
wasm-bindgen \
  --target web \
  --out-dir "${OUT_DIR}" \
  --out-name wasm_web \
  "${WASM_PATH}"

if command -v wasm-opt >/dev/null 2>&1; then
  echo "==> Optimizing Wasm bundle with wasm-opt -Os..."
  wasm-opt -Os -o "${OUT_DIR}/wasm_web_bg.wasm" "${OUT_DIR}/wasm_web_bg.wasm"
fi

echo "==> Done! Generated files:"
ls -lh "${OUT_DIR}"
