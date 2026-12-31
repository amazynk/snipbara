# Snipbara

Snipbara is a free, open-source screen recorder for Windows, Linux and macOS.
Optimize for a quick task like selecting an area, recording a bug, trimming the ends and pasting the clip into a chat.
Use [docs/guide.md](docs/guide.md) for current controls, the [engine guide](crates/snipbara-engine/README.md) for media contracts, [docs/roadmap.md](docs/roadmap.md) for goals, [docs/architecture.md](docs/architecture.md) for design decisions, [design/README.md](design/README.md) for the approved look, [docs/measurements.md](docs/measurements.md) for measurements and [HACKING.md](HACKING.md) for building. Keep these distinctions when updating docs.

## Editing and responsiveness

- Put crop handles on the image and trim handles on the timeline. Show the result during the drag. Keep simple edits reversible and usable from the keyboard.
- Keep input responsive while seeking, encoding or saving. Coalesce obsolete preview requests so a fast scrub shows the latest position.
- Redraw on changes and active playback. Avoid continuous rendering when idle and unnecessary frame copies between CPU and GPU.
- Keep recognition opt-in. Never enqueue OCR, face detection or speech recognition from capture callbacks, the recording clock, playback, scrubbing or drawing. Use cancellable workers, bounded batches and a separate reader. Closing a tool must release its results without waiting for a native request.

## Text, privacy and review

- Start in `src/app/tools.rs` for what the search and cover tools do, `src/ui/tools.rs` for controls and `src/analysis/` for scanning and selection. Keep AppKit, Vision and Speech calls in `src/macos/`, everything that listens behind `Listener` in `src/speech.rs`, because Linux and Windows only have Whisper, and what Linux reads with in `src/linux/reading.rs` and the engine's `letters`. Use on-device recognition only.
- Scan the rendered crop with existing masks applied. Keep boxes in source pixels and timestamps in source ticks. Use `Edit::kept` for recording searches and `Edit::position` for displayed times. Respect mute and zero volume. Apply confirmed privacy boxes as a single undo step.
- Keep temporary search results separate from saved review marks. The desktop serializes mark writes in `src/feedback/session.rs`. The engine owns mark storage, note visibility and review export in `crates/snipbara-engine/src/review/`. Derive close-ups from the masked output. Never log recognized text or private media.

## Stack

- Use the nightly pinned in `rust-toolchain.toml` and Rust 2024. docs/architecture.md says why it is one and how to move on. Build the custom UI with `winit` and `wgpu`. On the Mac they draw the main window with the editor. The bar, the selection, cards and pins are AppKit panels, so they work without activating Snipbara. No Slint or webview.
- What the bar, the cards and the choice on the screen offer and say belongs in `src/bar.rs`, and their colors in `src/shade.rs`. Both are the same on every system, and so are the words of the settings in `src/prefs.rs`. All they know of AppKit are the types `Picture` and `Spot`. Anything new that is written into `src/macos/` first is missing on Linux and Windows without anybody noticing.
- Let text make its box. Use `src/macos/text.rs` in panels and `Canvas::text`, `center`, `right` or `cut` in the window. Widths counted by hand broke with the next change of words or text size. After changing either, run a debug build and look for "too long for its box".
- Keep capture, recording, decoding and export in `crates/snipbara-engine`. Keep that crate buildable without a window, renderer or desktop event loop. The desktop code in `src/` owns gestures, menus, hotkeys, clipboard and dialogs.
- Track the difference between logical window coordinates and captured pixels. Check selections on displays with different scale factors when changing that mapping.
- Own the capture sessions, frame clock, edits and export decisions in Rust. Use OS bindings at the platform boundary. On macOS target Apple Silicon from M1 onward.
- Keep video independent of external programs. Use AVFoundation on macOS, Media Foundation on Windows and upstream OpenH264 on Linux. Avoid third-party recording or editing engines. Explain the need and FOSS compatibility of any new dependency.
- The approved icon set is in `packaging/icons/`. Use the supplied platform assets.

## Bugs and types

- When you fix a bug, look for the design that allowed it, and change that so the compiler or Clippy refuses the same mistake wherever possible. Patches for single cases let the same kind of bug come back somewhere else. [docs/architecture.md](docs/architecture.md#what-the-compiler-checks) lists what is checked this way and what types can't see. Prove a new guard once with code that breaks it.
- Keep what belongs to one activity inside its variant of `Now` in `src/app/state.rs`. A loose field on `App` outlives the capture it was for.
- Match commands, presses and states by name, without `_`. A forgotten one is a button that does nothing. A command that no longer exists turns into a name that matches everything, and only a warning says so.

## Verification

- Give every real bug a small regression test that fails without its fix. Several came back or were fixed twice. Avoid routine coverage and broad suites. Keep the run under 20 seconds, or nobody runs it between two changes. Parts that need AppKit use `on_main` in `src/macos/testing.rs`. Say so when something can only be tried on the screen.
- Run `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings` and `cargo build --locked --release -p snipbara-engine`. Run the same Clippy command with `--target x86_64-pc-windows-msvc`, on a Mac too. Shared code that only compiles on one platform went unnoticed until someone tried. Run `cargo run --locked -- --demo` to exercise the app. On macOS, `packaging/macos/build.sh` builds a local copy under `dist/` with an ad hoc signature. For a copy that someone keeps using, run `packaging/macos/sign.sh FOLDER` instead, so macOS keeps its permissions. [packaging/README.md](packaging/README.md) describes signing and releases. Never print or commit the signing files.
- After every change to how scrolling captures are matched, run `cargo test --locked -p snipbara-engine --lib`. A fix for one page broke another one more than once. When a real page fails, draw what is special about it in `capture/scrolling/tests.rs` first. Keep the run under 20 seconds, or nobody runs it between two changes.
- For capture changes, use synthetic content. Check permission denial, cancellation and the actual saved frames. Never commit private recordings.
- For editor changes, compare the exported result with the preview. For speed claims, measure a release build and report the hardware and before/after timings.
- For recognition changes, use synthetic text across a scroll boundary and a cut. Check cancellation, masked pixels and muted tracks. Distinguish cold from warm runs, offscreen CPU work from displayed frames, and simulated speech timings from actual transcription. Remove generated fixtures and recordings after verification.
- Keep replies short. Say what changed, what you checked and which platforms remain unverified.
