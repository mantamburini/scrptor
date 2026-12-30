# Contributing

Reports, translations and code are welcome. The project is in English; the interface is translated.

## Reporting a problem

Say what you did, what you expected and what happened. A small `.typ` file that shows the problem helps more than anything else: write an invented one, without personal data.

## Before changing the code

- [docs/architecture.md](docs/architecture.md) explains how the program works and where things are.
- [AGENTS.md](AGENTS.md) has the working rules, also for coding agents.
- [docs/roadmap.md](docs/roadmap.md) lists what is planned. For something that is not there, open an issue first.
- The text of the `.typ` file is the only state: every command is a small change to it, and code that the editor does not know must stay as it is.

## Checks

```bash
cargo fmt --check
cargo clippy --all-targets
cargo test
cargo build && tests/gui/run.sh OUTPUT_FOLDER    # drives the real program in a hidden session
markdownlint-cli2
```

A change in behaviour comes with a test and with the [manual](docs/manual/index.md) updated. For labels and new languages see [docs/translations.md](docs/translations.md).

## Licence

Contributions are published under the licence of the project, GPL-3.0-only.
