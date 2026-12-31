#!/bin/sh
# Build dist/Snipbara.app and sign it with a Developer ID certificate, so macOS
# keeps its permissions from one build to the next. It isn't notarized.
#   packaging/macos/sign.sh FOLDER [COMMAND]
# COMMAND runs instead of the build, with the identity in SNIPBARA_SIGN_IDENTITY.
# packaging/macos/dmg.sh is one.
# FOLDER has one .p12 with the certificate and its key, the password for it in
# p12-password.txt and, if the .p12 lacks it, Apple's DeveloperIDG2CA.cer.
# Keep it outside Git. The key is only ever in a temporary keychain. On your
# Mac, the list of keychains that macOS searches stays as it is.
set -eu
fail() {
    echo "sign.sh: $1" >&2
    exit 1
}
from=${1:-}
command=${2:-packaging/macos/build.sh}
[ -d "$from" ] || fail "Pass the folder with the signing files."
from=$(cd "$from" && pwd)
cd "$(dirname "$0")/../.."
set -- "$from"/*.p12
if [ $# -ne 1 ] || [ ! -f "$1" ]; then
    fail "Expected one .p12 in that folder."
fi
[ -f "$from/p12-password.txt" ] || fail "p12-password.txt is missing."

old=$(umask)
umask 077
tmp=$(mktemp -d "${TMPDIR:-/tmp}/snipbara-sign.XXXXXXXX")
keychain=$tmp/signing.keychain-db
cleanup() {
    security delete-keychain "$keychain" >/dev/null 2>&1 || true
    rm -rf "$tmp"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
secret=$(openssl rand -hex 32)
security create-keychain -p "$secret" "$keychain"
# Apple may take an hour before the disk image can be signed.
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$secret" "$keychain"
security import "$1" -k "$keychain" -P "$(cat "$from/p12-password.txt")" \
    -T /usr/bin/codesign >/dev/null
if [ -f "$from/DeveloperIDG2CA.cer" ]; then
    # It may be in the .p12 already.
    security import "$from/DeveloperIDG2CA.cer" -k "$keychain" >/dev/null 2>&1 || true
fi
security set-key-partition-list -S apple-tool:,apple: -s -k "$secret" "$keychain" >/dev/null
umask "$old"
# The Macs at GitHub only sign with a keychain that is on that list. They are
# gone afterwards.
if [ -n "${GITHUB_ACTIONS:-}" ]; then
    security list-keychains -d user -s "$keychain" "$HOME/Library/Keychains/login.keychain-db"
fi
identity=$(security find-identity -p codesigning "$keychain" |
    sed -n 's/^ *1) \([0-9A-F]\{40\}\) "Developer ID Application: .*/\1/p' | head -1)
[ -n "$identity" ] || fail "No Developer ID Application certificate in the .p12."
SNIPBARA_SIGN_IDENTITY=$identity SNIPBARA_SIGN_KEYCHAIN=$keychain "$command"
