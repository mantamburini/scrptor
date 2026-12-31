# Architecture

How a page made by a compiler becomes something to write on. The short version: the text of the `.typ` file is the only state, the page is computed again from it after each key, and a map goes from one to the other.

## The path of a key

1. `model.rs` turns the key into a change to the Typst text. Special characters are escaped: `#` becomes `\#`.
2. If the change introduces a syntax error that was not there before, it is undone.
3. A separate thread (`worker.rs`) lays out the new text with Typst and draws only the visible pages that changed, first those on screen and then the ones beside them. If more keys arrive together, only the last version is laid out. For documents that take longer than 40 ms, another thread (`quick.rs`) lays out only what is being written and draws it over the last page. While a layout is running, the same thread draws the pages that come into view. After each layout only the results of Typst that it used are kept (`CACHE_AGE` in `engine.rs`): on 144 pages each layout more would be over 200 MB. After two seconds without work the free memory goes back to the system.
4. `map.rs` reads from the page the position of every glyph of the file being written and the place in the text it comes from. It works both ways: from a click to the text and from the text to the caret. The columns of a page are not written in it: they are found from the order of the text, where it goes back up and to the right without a cell of a table or a note in between.

Which file does what is in [Development](development.md#where-things-are).

## The preview of what is being written

`quick.rs` takes the whole paragraphs touched by the changes since the last complete layout and lays them out alone, after the rules that come before them. What it cannot know alone is told to it (`known_words.rs`): the counters of notes, headings, figures and equations go on from those before, and a rule writes for each reference and citation the words it has on the page.

It is given only if it is right: the same work is first done on the paragraphs as they were, and the letters must be where they are on the page and the pixels must be the same, which also covers what has no place in the text, such as the number of a heading. `pieces.rs` finds in which pages and columns the lines are; `sheet.rs` puts the new drawing in the page and moves what is below, up to the notes, or the notes above when one is written. This check is done once for each complete layout, not at every key.

## The placeholder

In an empty paragraph, or after a trailing space, Typst draws nothing: the caret would have no position. In these cases a non-breaking space is added **only to the copy of the text sent to the compiler**. It is never in the document or in the saved file. The same is done for the empty cells of simple tables, so that they can be clicked.

## Code that does not work

When Typst reports an error, `Engine::layout_anyway` finds the expression it comes from, puts `#("⚠")` in its place in the copy sent to the compiler and tries again, up to eight times. The sign is padded to the same length, so offsets on the page and in the document stay the same. The PDF is made from the real text and reports the error.

The sign goes in the file the error is in, whichever it is: the innermost one that is part of the text. For what goes wrong inside a function of an imported file, that is where the function is called. The message starts with the name of the file if it is not the one being written.

## Projects of more files

A `Document` is the text of one file. A project has a main file, which is always the one laid out, and an *active* file, where the caret is. A document alone is a project whose main file is the active one: there is no other path in the code.

- **Texts** (`world.rs`). The files open in the editor are given to Typst from memory, the others are read from disk before each layout, so what another program writes there is seen. The ends of line of Windows are made plain in both, or the same letter would have two places. The files a layout was made from are kept with it: the letters on the page can be traced only with exactly those.
- **Maps** (`map.rs`, `Layout` in `engine.rs`). A `PageMap` is about one file: its letters are cells with offsets in its text, the letters and the images of the others are only areas with the name of their file. `Layout::for_file` gives the same pages with the map of another file: nothing is laid out again, and each map is made once. Only the active file has stand-ins; when another one becomes active, the text of the first stays in memory without them.
- **From one file to another.** `Layout::hit` says what is at a point and in which file. If the point is on nothing, the closest text decides, of whatever file. `Layout::step` moves the caret by a line: if between the line it is on and the next of the same file there is a line of another file, it goes there. With an `x` far to the left or to the right it gives the start or the end of that line, for the arrows at the end of a chapter.
- **Structure** (`project.rs`). `find_mains` looks for the main file in the folder of a file and in three above it: not below, because Typst lets a file include only what is under the folder of the main one. `Project` is the tree of the `#include` lines, with headings, places to refer to, bibliographies, words and search; `read_again` works only on the files that changed. Adding, moving and taking away a chapter are a `Change` to the text of the file that includes it, which its document does and undoes like any other.
- **Previews** (`quick.rs`). The paragraph is laid out in its own file, with the rules of that file, included by a main file with only the rules before the `#include`. If the `#include` is inside something else, or the file is included twice, the rules are not known for sure and there is no preview. When the caret goes to another file of the same pages, the previews go on from there without a new layout (`turn_to`).
- **In the window** (`window/project.rs`). The active file is the document of the editor; those opened before wait beside it, each with its `Document`, so with its own undo and caret, and its `OnDisk`. Going to another file exchanges them and takes the map of that file: if nothing else changed, nothing is laid out. Each document only knows its own changes: a list of runs says in which file things were done, and where each run started, for Undo to follow the order.
- **The folder** (`src/folder.rs`, `file_tree.rs`, `window/folder.rs`). The tree is one flat list of the rows that are seen: reading again changes only the rows that are different, so that the place, the selection and the keyboard stay. Folders are read, and watched, only while they are open. What the tree is asked to do goes to the window as a request, because names and trash concern the open book too. How a folder was left is in `folders.txt`, among the data of the program.
- **PDF of a chapter.** The whole project is laid out and only the pages of the chapter are written, so numbers, citations and references are those of the book.

## Empty lines, tabs, alignment

Typst has no empty paragraphs: an empty line is a paragraph with only `~`, which the first letter typed replaces. A tab is `#h(1.25cm)`, deleted like a character. A new paragraph stays inside the same `#align(…)[…]`; giving another alignment to one of its paragraphs splits the command. Typst justifies lines in the paragraph, not in the alignment, and takes only one in a command: each paragraph has its own `#par(justify: true)[…]`, inside the item if it is in a list, and Enter writes another one. In a document that is all justified it is the left that is written, as `#par(justify: false)[…]`.

## Tables and figures in a paragraph

In Typst text right after `#table(…)` is in the same paragraph, and a heading would take the table in. When text is typed there the editor starts a new paragraph, and the commands on paragraphs first part what an older file has together (`on_paragraphs`).

## Bold inside words

In Typst `*` and `_` are not delimiters between two letters. When needed, the editor uses the long form: `br#strong[ea]d`. Underline and the other formats only exist as functions; if what follows could be read as more arguments, it is escaped: `#underline[word]\(s)`.

## Text inside functions

Text can be inside functions the editor does not know: `#columns(2)[...]`, cells, templates. Deleting, copying, formatting and headings go into the content between square brackets and leave the code around it untouched.

## Document settings

The settings are the `#set` rules for page, text, paragraphs, headings and lists, and the `#show heading` rules, before the first text of the document. A change replaces only the value in the rule that already has it; otherwise it adds an argument to the last rule of that kind, or a new rule after the other statements at the top. Conditional rules and values that are not plain (variables, functions) are not read.

## PDF

The PDF is made by the same thread and the same Typst that lay out the page, from the text without the placeholder. Printing sends that PDF to the print window of the system.

## SVG images

Typst draws them on the page with [resvg](https://github.com/linebender/resvg), in the PDF with other code. The version it uses loses what is inside three nested clips or masks when the contents are much larger than the image, as in the drawings of heraldry programs. `vendor/resvg` is a copy of that version with the correction that newer ones already have; its `README.md` says when to delete it.

## Safety copies

Every window has a slot in the recovery folder: the text, the path of its file, the version of that file it comes from (time and length) and a lock held as long as the program lives. At the start, a copy whose lock is free was left by a crash. If the file on disk has another version, saving asks before overwriting it; copies made by version 0.1 do not have it, and the times are compared. A recovered document goes on with the same slot: the old copy stays until a newer one, or the file itself, is written.

## Screen readers

The page is a picture for GTK, so the widget says by itself what is in it, as a text field (`AccessibleText`, in `src/bin/scrptor/page_view/spoken.rs`). `src/reading.rs` has the words of the document letter by letter, with the place of each in the Typst text: screen readers count letters, the document bytes. The lines are those of the page, from `map.rs`. After each layout the words are compared with those of before, and only the difference is told. Nothing of this is computed until a screen reader asks for something the first time.

## Clipboard

Other programs get formatted text (HTML) and plain text. The editor also remembers the Typst version of the last copy, and uses it if the clipboard still holds the same text.
