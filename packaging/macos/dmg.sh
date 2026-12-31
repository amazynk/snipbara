#!/usr/bin/env bash
# Builds dist/Snipbara-<version>-arm64.dmg with the app and an Applications
# link. It builds dist/Snipbara.app first. With the
# credentials below it signs the app and the image, has Apple notarise both and
# staples the tickets, so Gatekeeper opens the download without a warning.
#   packaging/macos/dmg.sh
# SNIPBARA_DIST is the folder for both, dist/ if not set.
#
# Signing. Without an identity the app stays as build.sh left it, ad hoc signed:
# fine for trying the image on this Mac, not for a download.
#   APPLE_SIGN_APP_IDENTITY  a "Developer ID Application: Name (TEAMID)" identity
#                            (APPLE_SIGNING_IDENTITY, SIGN_IDENTITY and
#                            SNIPBARA_SIGN_IDENTITY are read too)
#   SNIPBARA_SIGN_KEYCHAIN   the keychain it is in, if macOS doesn't search it
# Notarisation, with one of:
#   APPLE_API_KEY_ID, APPLE_API_ISSUER and APPLE_API_KEY_PATH (an AuthKey_XXXX.p8
#     file) or APPLE_API_KEY_P8_BASE64 (the same file, base64-encoded)
#   APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD (an app-specific password)
#   NOTARY_PROFILE (saved with `xcrun notarytool store-credentials`)
# REQUIRE_SIGNED=1 fails instead of leaving something unsigned or not notarised.
set -euo pipefail
cd "$(dirname "$0")/../.."

fail() {
    echo "dmg.sh: $1" >&2
    exit 1
}

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
identity=${SNIPBARA_SIGN_IDENTITY:-${APPLE_SIGN_APP_IDENTITY:-${APPLE_SIGNING_IDENTITY:-${SIGN_IDENTITY:-}}}}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

notary=()
if [[ -n ${APPLE_API_KEY_ID:-}${APPLE_API_ISSUER:-}${APPLE_API_KEY_PATH:-}${APPLE_API_KEY_P8_BASE64:-} ]]; then
    key=${APPLE_API_KEY_PATH:-}
    if [[ -z $key && -n ${APPLE_API_KEY_P8_BASE64:-} ]]; then
        key=$work/AuthKey.p8
        (umask 077 && printf '%s' "$APPLE_API_KEY_P8_BASE64" | base64 -D >"$key")
    fi
    [[ -n $key && -n ${APPLE_API_KEY_ID:-} && -n ${APPLE_API_ISSUER:-} ]] ||
        fail "An API key needs APPLE_API_KEY_ID, APPLE_API_ISSUER and the key itself."
    notary=(--key "$key" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER")
elif [[ -n ${APPLE_ID:-}${APPLE_TEAM_ID:-}${APPLE_APP_PASSWORD:-} ]]; then
    [[ -n ${APPLE_ID:-} && -n ${APPLE_TEAM_ID:-} && -n ${APPLE_APP_PASSWORD:-} ]] ||
        fail "An Apple ID needs APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD."
    notary=(--apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD")
elif [[ -n ${NOTARY_PROFILE:-} ]]; then
    notary=(--keychain-profile "$NOTARY_PROFILE")
fi
if [[ -n ${REQUIRE_SIGNED:-} ]]; then
    [[ -n $identity ]] || fail "REQUIRE_SIGNED is set, but there is no signing identity."
    [[ ${#notary[@]} -gt 0 ]] || fail "REQUIRE_SIGNED is set, but there are no notarisation credentials."
fi
[[ -n $identity || ${#notary[@]} -eq 0 ]] || fail "Notarisation needs a signing identity."

# Send one file to Apple and wait. Apple's log says why a file was refused.
notarize() {
    local result=$work/notary.plist status id
    xcrun notarytool submit "$1" "${notary[@]}" --wait --timeout 1h --output-format plist >"$result" ||
        { cat "$result" >&2; fail "Could not send $1 to Apple."; }
    status=$(/usr/libexec/PlistBuddy -c 'Print :status' "$result" 2>/dev/null || true)
    if [[ $status != Accepted ]]; then
        id=$(/usr/libexec/PlistBuddy -c 'Print :id' "$result" 2>/dev/null || true)
        [[ -z $id ]] || xcrun notarytool log "$id" "${notary[@]}" >&2 || true
        fail "Apple did not accept $1 (status: ${status:-unknown})."
    fi
}

export SNIPBARA_SIGN_IDENTITY=$identity
dist=${SNIPBARA_DIST:-dist}
app=$dist/Snipbara.app
# Always build. An app that was still there from the night before went out under
# the new name once, and nobody could tell. Without changes this takes a second.
# The build runs every dependency's build script. None of them gets a secret.
env -u APPLE_ID -u APPLE_APP_PASSWORD -u APPLE_API_KEY_P8_BASE64 -u APPLE_CERT_P12_BASE64 \
    -u APPLE_CERT_PASSWORD packaging/macos/build.sh
codesign --verify --strict "$app"
lipo "$app/Contents/MacOS/Snipbara" -verify_arch arm64
# A leftover app from before would go out under the new name.
inside=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
[[ $inside == "${version%%-*}" ]] || fail "$app is version $inside, Cargo.toml says $version."

if [[ ${#notary[@]} -gt 0 ]]; then
    # The app first, so its ticket stays with it once it is out of the image.
    ditto -c -k --keepParent "$app" "$work/Snipbara.zip"
    notarize "$work/Snipbara.zip"
    xcrun stapler staple "$app"
    xcrun stapler validate "$app"
fi

stage=$work/image
mkdir "$stage"
ditto "$app" "$stage/Snipbara.app"
ln -s /Applications "$stage/Applications"
out=$dist/Snipbara-$version-arm64.dmg
rm -f "$out"
hdiutil create -volname Snipbara -srcfolder "$stage" -fs HFS+ -format UDZO "$out"

if [[ -n $identity ]]; then
    codesign --force --timestamp \
        ${SNIPBARA_SIGN_KEYCHAIN:+--keychain "$SNIPBARA_SIGN_KEYCHAIN"} \
        --sign "$identity" "$out"
fi
if [[ ${#notary[@]} -gt 0 ]]; then
    notarize "$out"
    xcrun stapler staple "$out"
    xcrun stapler validate "$out"
    codesign --verify --strict "$out"
    spctl --assess --type open --context context:primary-signature --verbose=2 "$out"
    echo "dmg.sh: signed, notarised and stapled" >&2
elif [[ -n $identity ]]; then
    echo "dmg.sh: signed but not notarised, so Gatekeeper still warns" >&2
else
    echo "dmg.sh: not signed, only for trying on this Mac" >&2
fi
echo "$out"
