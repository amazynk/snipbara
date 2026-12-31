#!/bin/sh
# Rust's arm64 macOS target uses the M1 baseline, even on a newer build host.
set -eu
cd "$(dirname "$0")/../.."
export MACOSX_DEPLOYMENT_TARGET=13.0
target=aarch64-apple-darwin
cargo build --locked --release --target "$target"
# SNIPBARA_DIST puts it elsewhere, to leave a copy that is in use alone.
app="${SNIPBARA_DIST:-$PWD/dist}/Snipbara.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "${CARGO_TARGET_DIR:-target}/$target/release/snipbara" "$app/Contents/MacOS/Snipbara"
install -m 644 packaging/icons/Snipbara.icns "$app/Contents/Resources/Snipbara.icns"
install -m 644 packaging/licenses/lucide.txt "$app/Contents/Resources/lucide.txt"
# The licences ask to travel with every copy.
install -m 644 LICENSE THIRD-PARTY-LICENSES.md "$app/Contents/Resources/"
install -m 644 packaging/macos/Info.plist "$app/Contents/Info.plist"
lipo "$app/Contents/MacOS/Snipbara" -verify_arch arm64
plutil -lint "$app/Contents/Info.plist"
packaging/macos/codesign.sh "$app"
printf '%s\n' "$app"
