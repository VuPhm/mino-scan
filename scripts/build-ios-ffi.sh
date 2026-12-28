#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
export IPHONEOS_DEPLOYMENT_TARGET=17.0
export MACOSX_DEPLOYMENT_TARGET=14.0

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CRATES_DIR="$ROOT_DIR/crates"
PKG_DIR="$ROOT_DIR/apps/ios/Packages/MinoCoreKit"
ARTIFACTS_DIR="$PKG_DIR/Artifacts"
GENERATED_DIR="$PKG_DIR/Sources/MinoCoreKit/Generated"
STAGING_DIR="$CRATES_DIR/target/uniffi-ios-staging"

echo "==> Building ffi-mobile for macOS & iOS targets..."
cd "$CRATES_DIR"

cargo build --release -p ffi-mobile --target x86_64-apple-darwin
cargo build --release -p ffi-mobile --target aarch64-apple-ios
cargo build --release -p ffi-mobile --target aarch64-apple-ios-sim
cargo build --release -p ffi-mobile --target x86_64-apple-ios

echo "==> Generating Swift bindings via uniffi-bindgen..."
rm -rf "$STAGING_DIR"
mkdir -p "$STAGING_DIR/swift" "$STAGING_DIR/headers" "$STAGING_DIR/sim" "$GENERATED_DIR" "$ARTIFACTS_DIR"

cargo run --release -p ffi-mobile --bin uniffi-bindgen -- generate \
  --library "target/x86_64-apple-darwin/release/libffi_mobile.dylib" \
  --language swift \
  --out-dir "$STAGING_DIR/swift"

cp "$STAGING_DIR/swift/ffi_mobileFFI.h" "$STAGING_DIR/headers/ffi_mobileFFI.h"
cp "$STAGING_DIR/swift/ffi_mobileFFI.modulemap" "$STAGING_DIR/headers/module.modulemap"
cp "$STAGING_DIR/swift/ffi_mobile.swift" "$GENERATED_DIR/ffi_mobile.swift"

echo "==> Creating fat simulator static library..."
lipo -create \
  "target/aarch64-apple-ios-sim/release/libffi_mobile.a" \
  "target/x86_64-apple-ios/release/libffi_mobile.a" \
  -output "$STAGING_DIR/sim/libffi_mobile.a"

echo "==> Packaging MinoCoreFFI.xcframework..."
rm -rf "$ARTIFACTS_DIR/MinoCoreFFI.xcframework"
xcodebuild -create-xcframework \
  -library "target/aarch64-apple-ios/release/libffi_mobile.a" \
  -headers "$STAGING_DIR/headers" \
  -library "$STAGING_DIR/sim/libffi_mobile.a" \
  -headers "$STAGING_DIR/headers" \
  -library "target/x86_64-apple-darwin/release/libffi_mobile.a" \
  -headers "$STAGING_DIR/headers" \
  -output "$ARTIFACTS_DIR/MinoCoreFFI.xcframework"

echo "==> Done! Generated:"
echo "    - $GENERATED_DIR/ffi_mobile.swift"
echo "    - $ARTIFACTS_DIR/MinoCoreFFI.xcframework"
