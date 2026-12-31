@AGENTS.md

## Before you change something

For recognition, check [text and private details](docs/guide.md#text-and-private-details) in the guide and the [open checks](docs/roadmap.md#open-checks). For recording performance, start with the [Mac measurements](docs/measurements.md#macos-engine-checks). Keep the shared project rules in `AGENTS.md`.

## Working here with Claude Code

- Say in a sentence or two what you plan before you start. Give a short update when you begin a major part, change the plan or start something slow, so a quiet terminal doesn't leave anyone guessing.
- Do what was asked. List other work worth doing at the end and leave it alone.
- Run the tests for what you changed once, and all the checks in `AGENTS.md` once at the end. Beyond those, don't benchmark or repeat checks that passed unless asked. Check as much as it takes when a mistake could lose a recording, uncover something redacted or break saved files.
- Run independent checks at the same time. Cargo locks its build folder, so give Clippy its own with `CARGO_TARGET_DIR=target/lint` and it can run beside the tests.
- Running the app shows more than passing tests. After a change to the interface, look at the real thing, fix what looks worst and stop after two rounds. Leave the judgement of motion and feel to a person, and say what you couldn't look at.
- If a check still fails after three attempts at a fix, stop and explain what you know.
- When a picture shows changes, everything it doesn't mark stays as it is. When several sources describe the same thing, say where they disagree.
- Use subagents for independent work, with separate files for each. Put the rules they need in their task. Check what they report against the code, and treat their objections and warnings as things to verify, not as orders.
- A claim about how the code behaves needs a file and a line.
- Keep this file and `AGENTS.md` to what the code can't show, with the reason for each rule. Take a rule out once it no longer prevents mistakes. One that must never be broken belongs in a hook or a deny rule as well.
