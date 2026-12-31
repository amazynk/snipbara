# Packaging

Every package is built by `.github/workflows/release.yml`. The scripts here also
run by hand. They write to `dist/`.

## Cut a release

1. Set the version in `Cargo.toml` and `packaging/macos/Info.plist`. Raise
   `CFBundleVersion` too. Run `cargo check`, so `Cargo.lock` follows.
2. If dependencies changed, run `packaging/licenses/third-party.py`.
3. Run the **Release** workflow by hand once. It builds everything and makes no
   release, so a broken build doesn't cost a tag. Try the files.
4. Push the tag `vX.Y.Z`. The workflow opens a **draft** release with every file
   and `SHA256SUMS`.
5. Try the files, write the notes and publish the draft.

The website links to these names:

- `Snipbara-X.Y.Z-arm64.dmg`
- `Snipbara-X.Y.Z-x64-Setup.exe` and `Snipbara-X.Y.Z-x64.zip`
- `Snipbara-X.Y.Z-x86_64.AppImage` and `-aarch64.AppImage`
- `snipbara_X.Y.Z_amd64.deb` and `_arm64.deb`
- `snipbara-X.Y.Z-linux-x86_64.tar.gz` and `-aarch64.tar.gz`
- `SHA256SUMS`

## Mac

Apple silicon, macOS 13 or newer.

```sh
packaging/macos/build.sh    # dist/Snipbara.app, signed ad hoc
packaging/macos/dmg.sh      # the disk image, from that app or a new one
```

`dmg.sh` keeps an app that is already there, so remove an old one first. It
signs and notarises when it finds the credentials named at its top. `sign.sh`
takes a folder outside Git with the certificate and its password, as its first
lines say:

```sh
packaging/macos/sign.sh FOLDER packaging/macos/dmg.sh
```

The workflow needs six repository secrets: `APPLE_CERT_P12_BASE64`,
`APPLE_CERT_PASSWORD`, `APPLE_SIGN_APP_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID` and
`APPLE_APP_PASSWORD`. A tag fails without them. A run by hand without them makes
an unsigned image.

## Linux

Build on the oldest system the packages are for, since the binary needs that
glibc or a newer one. The workflow uses Debian 12 (glibc 2.36, PipeWire 0.3.65).

It needs a C and C++ compiler, pkg-config, Clang, the PipeWire, SPA and libopus
development files, and nasm on x86_64. Without nasm, OpenH264 is built without
its fast code and nothing says so.

```sh
packaging/linux/deb.sh        # needs dpkg-deb
packaging/linux/tarball.sh
packaging/linux/appimage.sh   # needs patchelf and appimagetool
```

`NO_BUILD=1` packs the binary that is there. The menu entry comes out of
`src/linux/entry.rs`, and the AppStream data is beside the scripts.

## Windows

```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
```

It needs the Visual Studio build tools, the Windows SDK and Inno Setup 6. It
compiles the icon, version and manifest into the program, which a plain
`cargo build` leaves out. Nothing is signed, so SmartScreen warns about the
installer.
