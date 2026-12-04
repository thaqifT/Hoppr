#!/usr/bin/env bash
# Sign and notarise a built Hoppr DMG.
#
# Requires an Apple Developer ID Application certificate in the login keychain
# and three environment variables:
#
#   APPLE_ID        your Apple ID email
#   APPLE_PASSWORD  an app-specific password (appleid.apple.com, not your login)
#   APPLE_TEAM_ID   10-character team identifier
#
# Without those the build still runs — it is ad-hoc signed by the CI, which
# works for personal use via right-click → Open, and is documented as such.

set -euo pipefail

BUNDLE="apps/desktop/src-tauri/target/universal-apple-darwin/release/bundle"
APP="$BUNDLE/macos/Hoppr.app"
DMG=$(ls "$BUNDLE"/dmg/*.dmg | head -n 1)

: "${APPLE_ID:?APPLE_ID not set}"
: "${APPLE_PASSWORD:?APPLE_PASSWORD not set}"
: "${APPLE_TEAM_ID:?APPLE_TEAM_ID not set}"

IDENTITY=$(security find-identity -v -p codesigning | grep "Developer ID Application" | head -n 1 | sed -E 's/.*\) (.*)"$/\1/')

if [ -z "${IDENTITY:-}" ]; then
  echo "no Developer ID Application certificate in the keychain" >&2
  exit 1
fi

echo "signing as: $IDENTITY"

# Deep sign: frameworks and the binary inside out, hardened runtime on.
codesign --force --deep --options runtime --timestamp \
  --sign "$IDENTITY" "$APP"

codesign --verify --deep --strict --verbose=2 "$APP"

# Rebuild the DMG so it contains the signed app, not the ad-hoc one.
rm -f "$DMG"
hdiutil create -volname "Hoppr" -srcfolder "$APP" -ov -format UDZO "$DMG"

codesign --force --timestamp --sign "$IDENTITY" "$DMG"

xcrun notarytool submit "$DMG" \
  --apple-id "$APPLE_ID" \
  --password "$APPLE_PASSWORD" \
  --team-id "$APPLE_TEAM_ID" \
  --wait

xcrun stapler staple "$DMG"
xcrun stapler validate "$DMG"

shasum -a 256 "$DMG" > "${DMG}.sha256"
echo "done: $DMG"
