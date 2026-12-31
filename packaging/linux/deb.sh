#!/usr/bin/env bash
# Builds dist/snipbara_<version>_<amd64|arm64>.deb. Run it on the oldest system
# the package is for: the binary needs that glibc or a newer one.
#   packaging/linux/deb.sh
set -euo pipefail
# shellcheck source=common.sh
source "$(dirname "$0")/common.sh"
build_release
deb_arch=$(dpkg --print-architecture)
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
chmod 755 "$root"
install -Dm755 "$bin" "$root/usr/bin/snipbara"
share "$root/usr/share"
# Debian expects a changelog. The real notes are on the release page.
printf 'snipbara (%s) unstable; urgency=medium\n\n  * See https://github.com/amazynk/snipbara/releases\n\n -- Snipbara contributors <noreply@amazynk.com>  %s\n' \
    "${version/-/\~}" "$(date -u -R -d "@${SOURCE_DATE_EPOCH:-$(date +%s)}")" |
    gzip -9n >"$root/usr/share/doc/snipbara/changelog.gz"

# The newest glibc symbol in the binary is the oldest glibc it runs with.
glibc=$(readelf -W --version-info "$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -Vu | tail -n1)
[[ -n $glibc ]] || fail "Could not tell which glibc the binary needs."

# The first line is what the binary links. The second it loads by name, so no
# tool finds them: window system, keyboard, Vulkan and the file dialogs.
depends="libc6 (>= $glibc), libgcc-s1, libstdc++6, libopus0, libpipewire-0.3-0t64 (>= 0.3.50) | libpipewire-0.3-0 (>= 0.3.50)"
depends+=", libwayland-client0, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libvulkan1, libdbus-1-3"

mkdir "$root/DEBIAN"
cat >"$root/DEBIAN/control" <<CONTROL
Package: snipbara
Version: ${version/-/\~}
Architecture: $deb_arch
Maintainer: Snipbara contributors <noreply@amazynk.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $depends
Recommends: tesseract-ocr, mesa-vulkan-drivers | vulkan-icd, xdg-desktop-portal, pipewire
Section: video
Priority: optional
Homepage: https://amazynk.com/snipbara/
Description: Screen recorder and screenshot tool
 Select an area, record it, trim the ends and paste the clip into a chat.
 Recordings and pictures stay on this computer.
 .
 Install tesseract-ocr to copy and search text in pictures.
CONTROL

mkdir -p dist
out=dist/snipbara_${version}_$deb_arch.deb
dpkg-deb --root-owner-group --build "$root" "$out" >/dev/null
echo "$out"
