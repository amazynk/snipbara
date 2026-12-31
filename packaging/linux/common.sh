# What the Linux packages share: the version, a release build and the files
# that go to share/. Sourced by the other scripts, not run.
# shellcheck shell=bash
# shellcheck disable=SC2034 # The scripts that source this use the variables.
cd "$(dirname "${BASH_SOURCE[0]}")/../.." || exit 1
id=com.amazynk.snipbara
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
arch=$(uname -m)
bin=${CARGO_TARGET_DIR:-target}/release/snipbara

fail() {
    echo "${0##*/}: $1" >&2
    exit 1
}

# NO_BUILD=1 packs the binary that is there.
build_release() {
    [[ -n ${NO_BUILD:-} ]] || cargo build --release --locked
    [[ -x $bin ]] || fail "$bin is not there."
}

# The menu entry, taken from the one Snipbara writes for itself in
# src/linux/entry.rs, so the two can't drift apart. The package's has the
# program on PATH, and lacks the mark that lets Snipbara rewrite it.
desktop_entry() {
    local text
    text=$(awk '/^fn text\(/ { inside = 1 }
        inside && /"\[Desktop Entry\]$/ { on = 1; sub(/^ *"/, "") }
        on && /^"$/ { exit }
        on' src/linux/entry.rs |
        sed -e '/^{OURS}$/d' -e "s/{ID}/$id/g" -e 's/{program}/snipbara/g')
    [[ $text == "[Desktop Entry]"*"Actions="* && $text != *[{}]* ]] ||
        fail "Could not read the menu entry out of src/linux/entry.rs."
    printf '%s\n' "$text"
}

# share DIR: everything that goes to share/.
share() {
    local size date
    mkdir -p "$1/applications" "$1/metainfo"
    desktop_entry >"$1/applications/$id.desktop"
    chmod 644 "$1/applications/$id.desktop"
    date=$(date -u -d "@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%F)
    sed -e "s/@VERSION@/${version/-/\~}/" -e "s/@DATE@/$date/" \
        "packaging/linux/$id.metainfo.xml" >"$1/metainfo/$id.metainfo.xml"
    chmod 644 "$1/metainfo/$id.metainfo.xml"
    for size in 16 20 24 32 40 48 64 96 128 256 512; do
        install -Dm644 "packaging/icons/linux/snipbara-$size.png" \
            "$1/icons/hicolor/${size}x$size/apps/$id.png"
    done
    install -Dm644 packaging/icons/linux/snipbara.svg "$1/icons/hicolor/scalable/apps/$id.svg"
    install -Dm644 LICENSE "$1/doc/snipbara/copyright"
    install -Dm644 THIRD-PARTY-LICENSES.md "$1/doc/snipbara/THIRD-PARTY-LICENSES.md"
}

# Fixed owner, order and permissions, so the same files give the same package.
umask 022
