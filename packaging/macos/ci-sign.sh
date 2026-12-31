#!/usr/bin/env bash
# On a GitHub runner: check the Apple secrets, then make the disk image from the
# app already built. sign.sh keeps the certificate in a keychain that is gone
# afterwards.
#   packaging/macos/ci-sign.sh          signed and notarised if the secrets are set
#   packaging/macos/ci-sign.sh --check  only check that none is missing
# Secrets: APPLE_CERT_P12_BASE64, APPLE_CERT_PASSWORD, APPLE_SIGN_APP_IDENTITY,
# APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD. With REQUIRE_SIGNED=1 all of
# them have to be there. Without any, an unsigned image is made to try.
set -euo pipefail
cd "$(dirname "$0")/../.."

fail() {
    echo "::error::$1"
    exit 1
}

names=(APPLE_CERT_P12_BASE64 APPLE_CERT_PASSWORD APPLE_SIGN_APP_IDENTITY
    APPLE_ID APPLE_TEAM_ID APPLE_APP_PASSWORD)
set_count=0
missing=()
for name in "${names[@]}"; do
    if [[ -n ${!name:-} ]]; then
        set_count=$((set_count + 1))
    else
        missing+=("$name")
    fi
done

if [[ $set_count -eq 0 ]]; then
    [[ -z ${REQUIRE_SIGNED:-} ]] || fail "A Mac release needs the six Apple secrets."
    echo "::warning::No Apple secrets are set. Making an unsigned image to try."
    [[ ${1:-} != --check ]] || exit 0
    exec packaging/macos/dmg.sh
fi
[[ ${#missing[@]} -eq 0 ]] || fail "Missing secrets: ${missing[*]}"
[[ ${1:-} != --check ]] || exit 0

umask 077
tmp=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/snipbara-ci.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
printf '%s' "$APPLE_CERT_P12_BASE64" | base64 -D >"$tmp/certificate.p12"
printf '%s' "$APPLE_CERT_PASSWORD" >"$tmp/p12-password.txt"
unset APPLE_CERT_P12_BASE64 APPLE_CERT_PASSWORD
umask 022
REQUIRE_SIGNED=1 packaging/macos/sign.sh "$tmp" packaging/macos/dmg.sh
