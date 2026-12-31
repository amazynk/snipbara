#!/usr/bin/env bash
# Builds dist/Snipbara-<version>-<arch>.AppImage. Needs appimagetool on PATH and
# patchelf.
#   packaging/linux/appimage.sh
set -euo pipefail
# shellcheck source=common.sh
source "$(dirname "$0")/common.sh"
build_release
command -v appimagetool >/dev/null || fail "appimagetool is not on PATH."
command -v patchelf >/dev/null || fail "patchelf is missing."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app=$work/Snipbara.AppDir
install -Dm755 "$bin" "$app/usr/bin/snipbara"
share "$app/usr/share"

# Only libopus comes along, since not every system has it. PipeWire, Vulkan and
# the window system have to be the ones of the desktop.
opus=$(ldd "$bin" | awk '$1 == "libopus.so.0" { print $3 }')
[[ -f $opus ]] || fail "libopus.so.0 was not found."
install -Dm644 "$opus" "$app/usr/lib/libopus.so.0"
# Not LD_LIBRARY_PATH: every program that Snipbara starts would inherit it.
patchelf --set-rpath "\$ORIGIN/../lib" "$app/usr/bin/snipbara"

ln -s "usr/share/applications/$id.desktop" "$app/$id.desktop"
ln -s "usr/share/icons/hicolor/256x256/apps/$id.png" "$app/$id.png"
ln -s "$id.png" "$app/.DirIcon"
ln -s usr/bin/snipbara "$app/AppRun"
mkdir -p dist
out=dist/Snipbara-$version-$arch.AppImage
ARCH=$arch appimagetool --no-appstream "$app" "$out"
chmod +x "$out"
echo "$out"
