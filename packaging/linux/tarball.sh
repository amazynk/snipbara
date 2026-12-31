#!/usr/bin/env bash
# Builds dist/snipbara-<version>-linux-<arch>.tar.gz: bin/ and share/, to run
# where it is or to copy into ~/.local.
#   packaging/linux/tarball.sh
set -euo pipefail
# shellcheck source=common.sh
source "$(dirname "$0")/common.sh"
build_release
name=snipbara-$version-linux-$arch
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
install -Dm755 "$bin" "$work/$name/bin/snipbara"
share "$work/$name/share"
install -m644 packaging/linux/INSTALL.txt "$work/$name/INSTALL.txt"
mkdir -p dist
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH:-0}" \
    -C "$work" -czf "dist/$name.tar.gz" "$name"
echo "dist/$name.tar.gz"
