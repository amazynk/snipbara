# Contributing

Thanks for helping. Bug reports, ideas and pull requests are welcome. Chat is on
[Discord](https://amazynk.com/discord/?source=snipbara), bugs go to
[issues](https://github.com/amazynk/snipbara/issues), and security problems go privately, as
[SECURITY.md](SECURITY.md) describes. For anything large, start with an issue or a message on
Discord so we can agree on the approach first. Everyone taking part is expected to follow the
[code of conduct](CODE_OF_CONDUCT.md).

## Reporting a problem

Say which version of Snipbara, which system and, on Linux, which desktop you use, what you did,
what you expected and what happened. The log helps a lot, see
[when something goes wrong](docs/guide.md#when-something-goes-wrong). It has no pictures or
recognized text, but an error can name a file, so read it before you attach it.

Never attach a private recording or screenshot. Show the problem with the sample clip or a page
you made up.

## What Snipbara is for

A quick task like selecting an area, recording a bug, trimming the ends and pasting the clip
into a chat. A new tool must not add a step to that. Captures stay on the computer unless the
person sends them somewhere, and recognition runs on the computer. The
[roadmap](docs/roadmap.md) says what comes next and what is not planned.

## Ground rules

- **Small, focused changes.** A bug fix comes with a test that fails without it.
- **Fix the design.** Look for what allowed the bug, and change it so the compiler or Clippy
  refuses the same mistake where possible.
  [What the compiler checks](docs/architecture.md#what-the-compiler-checks) lists what is
  checked this way.
- **No external recording or editing programs.** Explain the need and the license of any new
  dependency.
- **Show what you tried.** Run the app after a change to the interface, and say which systems
  you couldn't check.
- [AGENTS.md](AGENTS.md) has the rest of the rules and their reasons.

## Before you open a pull request

[HACKING.md](HACKING.md) covers building, where things are and the tests.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked --workspace
```

## License

Contributions to Snipbara are licensed under the MIT License, matching [LICENSE](LICENSE).
