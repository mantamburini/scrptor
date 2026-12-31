# Development

What is needed to build the program, to try a change and to find the right file. The rules of every change are in [AGENTS.md](../AGENTS.md), how the program works in [Architecture](architecture.md).

## Building

The requirements are in the [README](../README.md#build-and-install).

```bash
cargo build                # development build: also takes pictures of the window for the tests
cargo build --release      # the one to write with
cargo run -- document.typ
```

`build.rs` puts icons and style of `data/` in the program with `glib-compile-resources`, which on Arch Linux is in `glib2`.

## Where things are

| File | Purpose |
| --- | --- |
| `src/model.rs` | text, caret, selection, undo, clipboard, headings |
| `src/settings.rs` | settings of the document: reads and changes the `#set` rules |
| `src/images.rs` | copies images next to the document |
| `src/model/raw.rs` | code written on the page, which has rules of its own |
| `src/model/arrange.rs` | paragraphs, items and rows of tables in order, paragraphs made one |
| `src/model/moving.rs` | paragraphs moved, duplicated and deleted |
| `src/model/sections.rs` | headings moved with all that is under them |
| `src/model/typed.rs` | formulas that start from the signs typed |
| `src/model/marks.rs` | words pasted across the edge of a format, formats typed as signs or copied |
| `src/model/letters.rs` | capitals, special characters, lines across the page |
| `src/model/lists.rs` | number that a list starts from |
| `src/model/cells.rs` | cells selected as a rectangle |
| `src/model/dragging.rs` | words selected and carried with the mouse |
| `src/html.rs` | formatted text of the clipboard, from HTML to Typst and back |
| `src/tables.rs` | rows and columns of tables and grids, with the place of every cell |
| `src/tables/shape.rs`, `src/tables/look.rs` | merged cells and widths; lines and colours |
| `src/project.rs` | projects of more files: main file, chapters, search and references in all of them |
| `src/references.rs` | places to refer to, labels, bibliography |
| `src/templates.rs`, `templates/` | templates for new documents, one folder for each language |
| `src/universe.rs` | list of Typst Universe, search, instructions of the packages |
| `src/spelling.rs` | wrong words, suggestions, words of the user; the `spellbook` library reads Hunspell dictionaries |
| `src/quick.rs`, `src/quick/` | preview of what is being written, for long documents |
| `data/` | icon, menu entry, file type, installation for the user |
| `src/files.rs` | reading and writing files: version, mark and ends of line, nothing lost if the disk is full |
| `src/folder.rs` | the folder that is open: what is shown of it, how files are found, how it was left |
| `src/recovery.rs` | safety copies of what is not saved |
| `src/remembered.rs` | last files opened, size of the window |
| `src/reading.rs` | words of the document for screen readers |
| `src/search.rs` | finds text as it is seen on the page |
| `src/syntax.rs` | tells text, formatting and code apart |
| `src/map.rs` | map between page and text |
| `src/engine.rs`, `src/world.rs` | Typst compiler, fonts, files |
| `src/bin/scrptor/` | GTK interface |
| `src/bin/scrptor/window/project.rs` | the files of a project in a window: which one is active, saving, undo and search in all |
| `src/bin/scrptor/window/folder.rs`, `src/bin/scrptor/file_tree.rs`, `src/bin/scrptor/go_to_file.rs` | the folder of a window, the tree of its files, Go to File |
| `src/bin/scrptor/menus.rs` | the menu bar and the menu of the right button |
| `src/bin/scrptor/on_disk.rs` | the file of a text: version, shape, safety copy, reading and writing |
| `data/style.css`, `data/icons/` | style and icons of the interface; `build.rs` puts them in the program |
| `src/bin/scrptor/code_colors.rs` | colours of the code panel, only for the lines that are seen |
| `i18n/` | labels, see [Translations](translations.md) |

## Tests

```bash
cargo test                               # commands, page, labels, manual
tests/gui/run.sh /tmp/editor-test        # the real program, in a hidden session
tests/gui/run.sh /tmp/editor-test basics # only some of the tests
```

| Test | What it checks |
| --- | --- |
| `tests/model.rs` | each command: the text before and after, with the caret as `\|` and the selection as `[[`..`]]` |
| `tests/layout.rs` | the page made by Typst, and the way from a click to the text and back |
| `tests/editing.rs` | random sequences of commands, against what a writer expects |
| `tests/formats.rs` | formats put on any selection and taken away again: page, state and code |
| `tests/project.rs`, `tests/folder.rs` | books in more files, folders |
| `tests/quick.rs` | the preview, which has to be like the page that follows |
| `tests/memory.rs` | how much Typst keeps of its layouts |
| `tests/settings.rs`, `tests/html.rs`, `tests/images.rs`, `tests/files.rs`, `tests/recovery.rs`, `tests/remembered.rs`, `tests/spelling.rs`, `tests/universe.rs` | one part each |
| `tests/reading.rs` | the words that a screen reader gets |
| `tests/gui/drive.py` | keys and mouse on the real window |
| `tests/gui/accessible.py` | the real window without a mouse, and through the bus of the screen readers; the second is skipped where at-spi2-core is missing |
| in `src/bin/scrptor/i18n.rs` | no label missing or unused, every command in the manual, different letters in each menu |

The graphical tests need `mutter`, PyGObject and a development build. They do not touch the session of the user. They depend on timing: do not compile meanwhile.

The random tests run longer, or from another start, with `EDITING_SECONDS=60 EDITING_SEED=7 cargo test --test editing`. What they find is written as the list of commands that leads there.

The same for the whole program, with keys, clicks and buttons at random, looking for what makes it close. It only runs by name:

```bash
RANDOM_SECONDS=300 RANDOM_SEED=7 tests/gui/run.sh /tmp/editor-test at_random
```

## Pictures

Those of README and manual are made by the program: the graphical test `documentation_pictures` opens the documents in `docs/images` and leaves `docs-*.png` in the output folder. When the window changes:

```bash
tests/gui/run.sh /tmp/editor-test documentation_pictures
for picture in /tmp/editor-test/docs-*.png; do cp "$picture" "docs/images/${picture##*/docs-}"; done
```

## Timings

`cargo run --release --example latency` measures each step on a document of about 90 pages. With `-- 1500 book` it compares one file of 270 pages with the same text in ten chapters. The results are in [Limitations and measurements](limitations.md#measurements). It is run again after changes to `src/map.rs`, `src/engine.rs` and `src/quick.rs`: a slower step is not seen on the short documents of the tests. `--example places` does the same for each kind of place, and `--example memory` says how much memory is held while one writes.
