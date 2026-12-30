# Instructions for coding agents

Scrptor is a native Rust editor (GTK 4, libadwaita) that shows the page typeset by Typst and writes a plain `.typ` file. Read [docs/roadmap.md](docs/roadmap.md) first (Status and the end of the Log), then [docs/architecture.md](docs/architecture.md).

## Principles

- The text of the `.typ` file is the only state. Every command is a small `Edit` that goes through `commit` in `src/model.rs`, so that it can be undone and is refused if it breaks the syntax.
- Code that the editor does not know stays as it is, byte by byte.
- The editor writes the Typst that a person would write.
- No web app, no embedded web page, no intermediate file format.

## The repository will be public

There is no remote now. The one on Codeberg was deleted on 30 December 2026: its Terms of Use, § 2 (1) 7, do not admit projects written mostly by generative AI. Where to publish is still to be decided.

- Everything is in English: code, comments, commits, documentation. Only `i18n/it.ftl` is not.
- No personal data and no names of people in the files, roadmap included: impersonal wording. Tests and examples use invented texts.
- Commit locally. No remote is added and nothing is pushed unless explicitly asked.

## Every change

1. A test: `tests/model.rs` for commands on the text (`|` is the caret, `[[`..`]]` the selection), `tests/layout.rs` for the page, `tests/editing.rs` for what a writer expects from any sequence of commands (a new command goes in its list), `tests/gui/drive.py` for the real program.
2. Labels in both `i18n/en.ftl` and `i18n/it.ftl`, never in the code. A new file of the interface must be listed in `src/bin/scrptor/i18n.rs`, where a test looks for missing and unused labels.
3. Documentation in the same commit: [docs/manual](docs/manual/index.md), [docs/limitations.md](docs/limitations.md) and a line in the Log of the roadmap. A test checks that every command of the menus is in the manual.
4. If the window looks different, the pictures of README and manual: see [docs/development.md](docs/development.md#pictures).

## Checks

```bash
cargo fmt --check
cargo clippy --all-targets        # no warnings
cargo test
EDITING_SECONDS=30 EDITING_SEED=7 cargo test --test editing   # after changes to src/model.rs
cargo build && tests/gui/run.sh OUTPUT_FOLDER [TEST...]
RANDOM_SECONDS=300 RANDOM_SEED=7 tests/gui/run.sh OUTPUT_FOLDER at_random   # now and then: keys and clicks at random
markdownlint-cli2
```

- The graphical tests use the development build in a hidden session and never touch the desktop of the user. They depend on timing: three groups at a time are fine, but compiling meanwhile makes them fail.
- Look at the pictures they leave in the output folder: a test can pass on a page that looks wrong.
- `cargo build --release` updates the program used for real writing.

## Disk

Typst is large: each build with other options or in another folder leaves its own copy, and `target/debug` can grow to 40 GB without a word.

- Before long work, and before copying a build, look: `du -sh target` and `df -h .`. Over 15 GB, `cargo clean --profile dev`; it takes about ten minutes to build again. `target/release` stays: it is small.
- A second copy of the project (for another agent, or to try an older version) goes in `~/.cache`, never in `/tmp`, which is in memory on many systems. On btrfs `cp -a --reflink=always` takes no space at the start.
- Copies build with `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=line-tables-only`, and are deleted when their work is merged: `cargo clean` first, then the folder.
- At the end of the work: no copies left, nothing large in the temporary folders, and the free space is said in the report.

## Markdown

One line per paragraph and per list item, never wrapped. The rules are in `.markdownlint.jsonc`.
