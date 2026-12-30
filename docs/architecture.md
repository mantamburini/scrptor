# Architecture

## The path of a key

1. `model.rs` turns the key into a change to the Typst text. Special characters are escaped: `#` becomes `\#`.
2. If the change introduces a syntax error that was not there before, it is undone.
3. A separate thread (`worker.rs`) lays out the new text with Typst and draws only the visible pages that changed. If more keys arrive together, only the last version is laid out. For documents that take longer than 40 ms, another thread lays out only the paragraph being written (`quick.rs`) and draws it over the last page. It first does the same with the paragraph as it was: if the letters are not exactly where they are on the page, there is no preview.
4. `map.rs` reads from the page the position of every glyph and the place in the text it comes from. It works both ways: from a click to the text and from the text to the caret. The columns of a page are not written in it: they are found from the order of the text, where it goes back up and to the right without a cell of a table or a note in between.

| File | Purpose |
| --- | --- |
| `src/model.rs` | text, caret, selection, undo, clipboard, headings |
| `src/settings.rs` | settings of the document: reads and changes the `#set` rules |
| `src/images.rs` | copies images next to the document |
| `src/files.rs` | mark and ends of line of a file, to write it back as it was |
| `src/model/raw.rs` | code written on the page, which has rules of its own |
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
| `src/references.rs` | places to refer to, labels, bibliography |
| `src/templates.rs`, `templates/` | templates for new documents, one folder for each language |
| `src/universe.rs` | list of Typst Universe, search, instructions of the packages |
| `src/spelling.rs` | wrong words, suggestions, words of the user; the `spellbook` library reads Hunspell dictionaries |
| `src/quick.rs` | preview of the paragraph being written, for long documents |
| `data/` | icon, menu entry, file type, installation for the user |
| `src/recovery.rs` | safety copies of what is not saved |
| `src/search.rs` | finds text as it is seen on the page |
| `src/syntax.rs` | tells text, formatting and code apart |
| `src/map.rs` | map between page and text |
| `src/engine.rs`, `src/world.rs` | Typst compiler, fonts, files |
| `src/bin/scrptor/` | GTK interface |
| `data/style.css`, `data/icons/` | style and icons of the interface; `build.rs` puts them in the program |
| `src/bin/scrptor/code_colors.rs` | colours of the code panel, only for the lines that are seen |
| `i18n/` | labels, see [Translations](translations.md) |

## The placeholder

In an empty paragraph, or after a trailing space, Typst draws nothing: the caret would have no position. In these cases a non-breaking space is added **only to the copy of the text sent to the compiler**. It is never in the document or in the saved file. The same is done for the empty cells of simple tables, so that they can be clicked.

## Code that does not work

When Typst reports an error, `Engine::layout_anyway` finds the expression it comes from, puts `#("⚠")` in its place in the copy sent to the compiler and tries again, up to eight times. The sign is padded to the same length, so offsets on the page and in the document stay the same. The PDF is made from the real text and reports the error.

## Empty lines, tabs, alignment

Typst has no empty paragraphs: an empty line is a paragraph with only `~`, which the first letter typed replaces. A tab is `#h(1.25cm)`, deleted like a character. A new paragraph stays inside the same `#align(…)[…]`; giving another alignment to one of its paragraphs splits the command. Typst justifies lines in the paragraph, not in the alignment, and takes only one in a command: each paragraph has its own `#par(justify: true)[…]`, inside the item if it is in a list, and Enter writes another one. In a document that is all justified it is the left that is written, as `#par(justify: false)[…]`.

## Tables and figures in a paragraph

In Typst text right after `#table(…)` is in the same paragraph, and a heading would take the table in. When text is typed there the editor starts a new paragraph, and the commands on paragraphs first part what an older file has together (`on_paragraphs`).

## Bold inside words

In Typst `*` and `_` are not delimiters between two letters. When needed, the editor uses the long form: `br#strong[ea]d`. Underline and the other formats only exist as functions; if what follows could be read as more arguments, it is escaped: `#underline[word]\(s)`.

## Text inside functions

Text can be inside functions the editor does not know: `#columns(2)[...]`, cells, templates. Deleting, copying, formatting and headings go into the content between square brackets and leave the code around it untouched.

## Document settings

The settings are the `#set page`, `#set text` and `#set par` rules before the first text of the document. A change replaces only the value in the rule that already has it; otherwise it adds an argument to the last rule of that kind, or a new rule after the other statements at the top. Conditional rules and values that are not plain (variables, functions) are not read.

## PDF

The PDF is made by the same thread and the same Typst that lay out the page, from the text without the placeholder. Printing sends that PDF to the print window of the system.

## SVG images

Typst draws them on the page with [resvg](https://github.com/linebender/resvg), in the PDF with other code. The version it uses loses what is inside three nested clips or masks when the contents are much larger than the image, as in the drawings of heraldry programs. `vendor/resvg` is a copy of that version with the correction that newer ones already have; its `README.md` says when to delete it.

## Safety copies

Every window has a slot in the recovery folder: the text, the path of its file and a lock held as long as the program lives. At the start, a copy whose lock is free was left by a crash. If the file on disk is newer than the copy, saving asks before overwriting it.

## Clipboard

Other programs get plain text. The editor also remembers the Typst version of the last copy, and uses it if the clipboard still holds the same text.

## Tests

```bash
cargo test                               # model, map and labels
tests/gui/run.sh /tmp/editor-test        # the real program, in an invisible graphical session
cargo run --release --example latency    # timings on a document of about 90 pages
```

The graphical test needs `mutter`, PyGObject and a development build (`cargo build`). It does not touch the user's session. To run only some of the tests, add their names: `tests/gui/run.sh /tmp/editor-test basics`. The pictures of the window stay in the output folder; the one named `readme.png` is the picture of the README, made from `docs/images/window.typ`.
