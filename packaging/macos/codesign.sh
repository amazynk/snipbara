#!/bin/sh
# Sign Snipbara.app, with a Developer ID if there is one. build.sh and dmg.sh
# both sign through here, so the two can't differ.
#   packaging/macos/codesign.sh APP
# SNIPBARA_SIGN_IDENTITY is the identity, SNIPBARA_SIGN_KEYCHAIN the keychain
# it is in, if not one macOS searches anyway.
set -eu
app=${1:?usage: codesign.sh APP}
here=$(cd "$(dirname "$0")" && pwd)
if [ -n "${SNIPBARA_SIGN_IDENTITY:-}" ]; then
    # Notarization needs the hardened runtime and a secure timestamp. The
    # runtime blocks the camera and microphone without the entitlements.
    codesign --force --timestamp --options runtime \
        --entitlements "$here/Snipbara.entitlements" \
        ${SNIPBARA_SIGN_KEYCHAIN:+--keychain "$SNIPBARA_SIGN_KEYCHAIN"} \
        --sign "$SNIPBARA_SIGN_IDENTITY" "$app"
else
    # macOS forgets the permissions of an ad hoc signed app with every build.
    codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"
