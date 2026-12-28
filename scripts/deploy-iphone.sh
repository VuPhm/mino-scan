#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROJECT="$ROOT_DIR/apps/ios/MinoScan.xcodeproj"
DERIVED_DATA="$ROOT_DIR/apps/ios/.derivedData"
DEVICE_ID="${MINOSCAN_DEVICE_ID:-DB15ABDE-E106-4434-BD83-BE6184AAF821}"
TEAM_ID="${MINOSCAN_TEAM_ID:-K85J2FN6ZT}"
PRIMARY_BUNDLE_ID="${MINOSCAN_BUNDLE_ID:-com.minoscan.app}"
FALLBACK_BUNDLE_ID="vn.vuphm.minoscan"

mkdir -p "$DERIVED_DATA/sym" "$DERIVED_DATA/obj"

build_signed() {
  local bundle_id="$1"
  echo "==> Building Release signed arm64 for bundle ID: $bundle_id (team $TEAM_ID)..."
  xcodebuild \
    -project "$PROJECT" \
    -target MinoScan \
    -configuration Release \
    -sdk iphoneos \
    -allowProvisioningUpdates \
    -allowProvisioningDeviceRegistration \
    DEVELOPMENT_TEAM="$TEAM_ID" \
    PRODUCT_BUNDLE_IDENTIFIER="$bundle_id" \
    SYMROOT="$DERIVED_DATA/sym" \
    OBJROOT="$DERIVED_DATA/obj" \
    build
}

USED_BUNDLE_ID="$PRIMARY_BUNDLE_ID"
if ! build_signed "$PRIMARY_BUNDLE_ID"; then
  if [ "$PRIMARY_BUNDLE_ID" != "$FALLBACK_BUNDLE_ID" ]; then
    echo "==> Retrying with personal namespace bundle ID: $FALLBACK_BUNDLE_ID..."
    USED_BUNDLE_ID="$FALLBACK_BUNDLE_ID"
    build_signed "$FALLBACK_BUNDLE_ID"
  else
    exit 1
  fi
fi

APP_PATH="$DERIVED_DATA/sym/Release-iphoneos/MinoScan.app"
echo "==> Verifying signed bundle at $APP_PATH..."
codesign --verify --strict "$APP_PATH"
plutil -lint "$APP_PATH/Info.plist"
xcrun lipo "$APP_PATH/MinoScan" -verify_arch arm64

echo "==> Installing onto iPhone ($DEVICE_ID)..."
xcrun devicectl device install app --device "$DEVICE_ID" "$APP_PATH"

echo "==> Verifying installed apps on iPhone..."
xcrun devicectl device info apps --device "$DEVICE_ID"

echo "==> Best-effort launch (may be skipped if iPhone screen is locked)..."
xcrun devicectl device process launch --device "$DEVICE_ID" --terminate-existing "$USED_BUNDLE_ID" || \
  echo "    (Notice: app installed cleanly; unlock iPhone and tap MinoScan to open.)"

echo "==> Done! Installed $USED_BUNDLE_ID"
