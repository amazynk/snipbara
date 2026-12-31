# Developing Snipbara

This is the guide to building Snipbara, finding your way around the code, testing it and making a
release. [CONTRIBUTING.md](CONTRIBUTING.md) has the ground rules for a change. The rules in
[AGENTS.md](AGENTS.md) hold for people too.

## Build

Install Rust via [rustup](https://rustup.rs). It fetches the
[nightly](https://doc.rust-lang.org/nightly/unstable-book/) that `rust-toolchain.toml` pins by
its date. The workspace uses the 2024 edition. Recording, playback and export run in process.
There is no FFmpeg dependency.

```sh
cargo build --locked --release -p snipbara-engine
cargo run --locked -- --demo
cargo build --locked --release
```

The first command builds the [engine](crates/snipbara-engine/README.md) by itself. The second
opens the desktop app with synthetic content. The last builds the release app.

| Platform | Capture and media | Requirements |
| --- | --- | --- |
| macOS 13+, M1 or newer | ScreenCaptureKit and AVFoundation | Xcode Command Line Tools. |
| Windows | Windows Graphics Capture, D3D11 and Media Foundation | MSVC toolchain, Windows SDK and the system H.264 and AAC components. |
| Linux | Wayland ScreenCast portal and PipeWire, or X11. Cisco OpenH264, libopus and a Rust MP4 writer. | C/C++ toolchain, pkg-config, Clang, PipeWire 0.3.50 or later, SPA and libopus development headers, and a Vulkan driver. Cargo builds OpenH264 from source. Wayland needs shared memory buffers. |

Reading text on Linux needs Tesseract at run time, see
[the guide](docs/guide.md#reading-text-on-linux). Nothing is built against it.

### A local Mac app

`packaging/macos/build.sh` builds an ad hoc signed `dist/Snipbara.app`. The first capture makes
macOS ask about screen recording. Turn on Snipbara in System Settings, then press **Reopen** on
the small panel below it. macOS sees every ad hoc build as a new app, so after a rebuild remove
the old entry with **−** first. With a Developer ID certificate, `packaging/macos/sign.sh FOLDER`
signs the build and the permissions stay. The script explains what goes in the folder. Keep it
outside Git.

Some things only work in the packaged app, such as speech recognition and the permission
prompts for the microphone.

## The demo

`cargo run --locked -- --demo` opens the editor's sample clip with synthetic content and
simulated audio. It needs no screen recording permission.
[The guide](docs/guide.md#try-it-with-the-sample-clip) walks through it.

To record a two-second synthetic clip with the engine alone, give it a new file name:

```sh
cargo run --locked --release -p snipbara-engine --example record -- sample.mp4
```

## Checks

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo build --locked --release -p snipbara-engine
```

Run the Windows one after every change, on a Mac too. It needs nothing but the Rust target,
which `rust-toolchain.toml` asks for. Shared code that only compiles on one platform goes
unnoticed until someone tries. Linux needs the PipeWire headers, so check it on Linux.

## Tests

```sh
cargo test --locked --workspace
```

- Every real bug gets a small test that fails without its fix. There are no broad suites, and
  the run should stay under 20 seconds.
- Parts that need AppKit use `on_main` in `src/macos/testing.rs`.
- After a change to how scrolling captures are matched, run
  `cargo test --locked -p snipbara-engine --lib`. It draws pages with the usual difficulties,
  scrolls over them and compares every picture. The pages are in
  `crates/snipbara-engine/src/capture/scrolling/tests.rs`.
- Use synthetic content for captures and recognition. Never commit private recordings.
- Some things can only be tried on a screen. Say so in your pull request.

A debug build reports text of ours that didn't fit its box, with the file and line. Look for
"too long for its box" after changing words or text sizes.

## Where things are

The desktop app is in `src/`. It depends on the engine in `crates/snipbara-engine`, which builds
without a window, renderer or event loop.
[How Snipbara is built](docs/architecture.md) explains the design.

| Where | What it holds |
| --- | --- |
| `src/app.rs`, `src/app/` | What the app is doing: `Now` in `state.rs`, gestures, the shelf of captures, recording |
| `src/bar.rs`, `src/shade.rs`, `src/prefs.rs` | What the bar and cards offer and say, their colors, and the words of the settings. Shared by every system |
| `src/ui.rs`, `src/ui/`, `src/draw.rs` | The drawn window and its controls |
| `src/editor.rs`, `src/editor/` | Marks, crop, timeline and the rest of the editor |
| `src/analysis/`, `src/secret.rs` | Reading text, and finding private details |
| `src/speech/` | Turning speech into text, with Whisper or what the system has |
| `src/feedback/` | Notes for a coding agent, as they are written |
| `src/macos/` | AppKit panels, menus, Vision and Speech |
| `src/linux/` | D-Bus, the tray, floating surfaces and Tesseract |
| `crates/snipbara-engine/src/capture/` | Screen capture and scrolling captures |
| `crates/snipbara-engine/src/media/` | Recording, playback, edits and export |
| `crates/snipbara-engine/src/markup/` | The one painter for the preview and the export |
| `crates/snipbara-engine/src/audio/` | Audio tracks, mixing and speed |
| `crates/snipbara-engine/src/review/` | Marks, notes and the review export |
| `design/` | A working model of the look in the browser |
| `packaging/` | Icons, the release scripts and the licence list |

The other documents are the [user guide](docs/guide.md), [measurements](docs/measurements.md),
[roadmap](docs/roadmap.md) and the [look](design/README.md).

## Releases

[packaging/README.md](packaging/README.md) describes how a release is made.

After a change to the dependencies, write the licence list again and commit it:

```sh
python3 packaging/licenses/third-party.py
```

It reads the local cargo registry and needs no network. Run `cargo fetch --locked` first if a
crate is missing there.
