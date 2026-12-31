# Roadmap

Goal: a native application that looks familiar to Word users, where you write on the typeset page and the result is a `.typ` file.

- [How it works](#how-it-works)
- [Principles](#principles)
- [Status](#status)
- [Version 0.2.0](#version-020)
- [Phase 0: prototype](#phase-0-prototype)
- [Phase 1: real writing](#phase-1-real-writing)
- [Phase 2: content](#phase-2-content)
- [Phase 3: look of the document](#phase-3-look-of-the-document)
- [Phase 4: long documents](#phase-4-long-documents)
- [Phase 5: publication](#phase-5-publication)
- [Phase 6: other systems](#phase-6-other-systems)
- [After 1.0](#after-10)
- [Open decisions](#open-decisions)
- [Log](#log)

## How it works

1. **One item at a time**, in this order.
2. Every session starts by reading [Status](#status) and the last entry of the [Log](#log).
3. An item is finished when its "Done when" is true, the tests pass (`cargo test` and `tests/gui/run.sh`) and everything in `docs/`, starting with the [manual](manual/index.md), is updated in the same commit.
4. At the end of an item: tick the box, update the Status, add a line to the Log.
5. Numbers do not change: a new item takes the first free number of its phase, an abandoned one stays with the reason.
6. Every finished item ends with a local commit. Publishing is decided separately.

## Principles

- Native application in Rust with GTK 4 and libadwaita. No web app, no embedded web page.
- `.typ` is the only format: no intermediate or proprietary file.
- Code that the editor cannot interpret is not touched: it stays identical in the file and is shown typeset.
- The page on the screen is the one of the Typst compiler, not an imitation.
- The editor writes readable Typst, as a person would.
- Everything in the repository is in English. Labels are in `i18n/`, outside the code.
- Tests, examples and documentation only use invented texts: the repository is meant to be public.

## Status

- **Version:** 0.2.0, of 31 December 2026, on [GitHub](https://github.com/mantamburini/scrptor)
- **Now:** what people report, then what is still open in [version 0.2.0](#version-020)
- **Next item:** the points open in 1.1, then 5.4, the packages

## Version 0.2.0

Books and theses: a project made of more files, written as one document. What is open goes to the next version.

- [x] 1.1: the defects of recovery and saving, and those of writing found in long trials
- [x] 4.3: text of included files edited on the page
- [x] 4.6: books with a main file, chapters and bibliography; a folder beside the page
- [x] 5.3: use from the keyboard alone and with a screen reader, tried in the tests but not yet with Orca
- [ ] 5.4: AUR package, then a `.flatpak` file on the page of the releases
- [ ] 1.11: what is left of editing like in other editors
- [ ] a trial with a real printer, and with text pasted from Word and LibreOffice by hand

## Phase 0: prototype

- [x] **0.1 Prototype.** A4 page, click, caret, typing, deleting, selection, undo, bold, italic, open and save. Details in [Architecture](architecture.md) and [Limitations and measurements](limitations.md).

## Phase 1: real writing

Leads to version 0.1: a simple text can be written from start to end without opening the code.

- [ ] **1.1 Trials and fixes.** The prototype is used on a real text; caret and selection defects are fixed. Tried also at double density and at 125%. *Done when:* the reported defects are fixed, each with a test where possible.

  Known and still open:

  - A note pasted in a text across the page is accepted, and Typst loses its words; one inserted from the menu is refused.
  - A click under a text in columns that ends the document goes out of the columns: it should stay inside.
  - An empty `.typ` file opened by the Italian program is checked as English: it should be treated as a new document.
  - Pasted plain lines that begin with `-` or `1)` stay text: two or more in a row should become a list.
  - Three clicks and Cut on an item leave an empty item.
  - "The table" before a reference gives "the table Table 1": the list of references should show what is going to be read.
  - Undo and Redo are never grey.
  - Cut and paste of a selection that ends at a table of contents joins two paragraphs; Heading 1 on an empty second line of an item goes wrong; Undo after two deletions in a cell is not exact (random tests, seeds 1503, 1406, 1407).
- [x] **1.2 Cut, copy, paste.** Plain text to and from other programs; formatting is kept inside the editor. *Done when:* pasting a text with `#`, `*` or more paragraphs shows it as it was.
- [x] **1.3 Paragraph styles.** A list as in Word: Normal, Heading 1, 2, 3. *Done when:* the style of one or more paragraphs can be changed and the list follows the caret.
- [x] **1.4 Lists.** Buttons for bulleted and numbered lists; Tab and Shift+Tab change the level. *Done when:* a list can be created, nested and removed without typing symbols.
- [x] **1.5 More character formats.** Underline, strikethrough, superscript, subscript, clear formatting. *Done when:* they can be combined with each other and with bold and italic.
- [x] **1.6 PDF export and printing.** *Done when:* the PDF has the same pages seen in the editor.
- [x] **1.7 Find and replace.** *Done when:* it searches the visible text and a replacement is undone in one step.
- [x] **1.8 Safety copy.** Automatic copy that can be recovered after a crash. *Done when:* the work is recovered after killing the program.
- [x] **1.9 Menus and right button.** Menu bar, separate toolbar and right button menu. *Done when:* every existing command is in a menu.
- [x] **1.10 English project, external labels.** Code, tests and documentation in English; labels in `i18n/`, with the Italian translation. *Done when:* a new language needs one new file and one line of code.

- [ ] **1.11 Editing like in other editors.** What a writer finds in Word, MarkText or TyX and misses here: whole paragraphs moved, duplicated and deleted; formatted text pasted from other programs; raw text written on the page; titles, quotes and code started by typing; highlighting, change of case, special characters. *Done when:* each of them has a command, a test and a place in the manual.
  - An option for columns of the same height, for the last page of a document and for paragraphs in columns. Typst 0.15 fills the first to the end of the page before it starts the next and plans to change it; until then the editor can find the place of the column break and move it when the text changes.
  - A window for the look of a table, for the selected cells or for all of it: which borders, one side at a time, with width, colour and dashes; colour of the cells and of alternate rows; space inside the cells and between them; vertical alignment; height of the rows; width and place of the table; header repeated on each page. With a preview. The Table menu keeps the quick commands.
- [x] **1.12 Code that follows the page.** The panel with the code of the document has colours for the syntax, gives a grey background to the paragraph or block being edited, and scrolls to keep it in view while the caret moves on the page. *Done when:* wherever the caret goes, with keys or mouse, its code is seen and marked in the panel, in light and dark theme, and writing in a long document is not slower.

## Phase 2: content

Mostly in version 0.1.0: complete reports and articles.

- [x] **2.1 Code panel.** The code clicked is edited in a side panel, with errors reported. *Done when:* a formula or a function can be corrected without leaving the editor.
- [x] **2.2 Links.** Insert, edit, remove, open.
- [x] **2.3 Footnotes.** *Done when:* a note can be inserted, written at the bottom of the page, and the caret goes back to where it was.
- [x] **2.4 Images.** From file, clipboard or drag and drop, with width and caption. *Done when:* the path written in the `.typ` is relative to the document.
- [x] **2.5 Simple tables.** Create, write in the cells, move with Tab, add and remove rows and columns. *Done when:* it works on the tables created by the editor and leaves alone those it does not understand.
- [x] **2.6 Table of contents, page break, block quote.**
- [x] **2.7 Cross-references.** Chosen from a list of headings, figures and tables.
- [x] **2.8 Bibliography.** Citations chosen from a BibLaTeX or Hayagriva file.
- [x] **2.9 Formulas.** Insertion and editing with preview; a complete visual editor is out of 1.0.
- [x] **2.10 Packages from Typst Universe.** A window to search the packages of [Typst Universe](https://typst.app/universe), read what they do and add one to the document: the `#import` line and an example to start from. *Done when:* a package can be found, added and used without leaving the editor.

## Phase 3: look of the document

Mostly in version 0.1.0: the document can be set up without knowing Typst.

- [x] **3.1 Page setup.** Size, orientation, margins. *Done when:* it changes the existing `#set` rules without duplicating them.
- [x] **3.2 Font and paragraph.** Family, size, colour, alignment, line and paragraph spacing: for the whole document or for the selection.
- [x] **3.3 Header, footer, page numbers.**
- [x] **3.4 Document styles.** Look of headings and text, written as readable `#set` and `#show` rules.
- [x] **3.5 Templates.** New document from a letter, report, article or a Typst Universe package.
- [x] **3.6 Final toolbar.** Menus and buttons rearranged now that the functions exist, with dark theme and shortcuts. *Done when:* a Word user finds the commands without instructions.

## Phase 4: long documents

Mostly in version 0.1.0: writing a book is as smooth as writing a letter.

- [x] **4.1 Speed.** Today about 100 ms for each key on 92 pages. To be studied: show the current page at once and complete the rest later. *Done when:* a key shows up within 30 ms on 300 pages, or it is documented why that is not possible.
- [x] **4.2 Document outline.** Side panel with the headings, to move around.
- [x] **4.3 Documents in more files.** Editing on the page also the text of files included with `#include`.
- [x] **4.4 Spell checking.** Italian and other languages, following the language set in the document.
- [x] **4.5 Word count and current page** in the status bar.
- [ ] **4.6 Projects of more files.** A book has a main file, with the rules, the cover, the table of contents and the bibliography, and a file for each chapter. A chapter opened alone today loses the look, the numbers and the citations that come from the main file. *Done when*, on an invented book with a main file, a cover, six chapters and three bibliographies:
  - The folder is the project, as in VS Code: Open Folder, a tree of its files above the outline in the side panel, new file and folder, rename, trash, Go to File (Ctrl+Alt+O, because Ctrl+P prints), changes of other programs seen at once, last file and place remembered. Done on 31 December 2026; still to do: tabs, find in all the files of the folder, chapters dragged from the tree to the outline.

  - opening a chapter, the program finds the main file, or asks for it once and remembers it, and shows the chapter as it is in the book;
  - a side panel lists the files of the project, in the order of the book, with their headings; a click goes there, and a chapter can be added, renamed and moved, which changes the `#include` lines;
  - every change is written in the file it belongs to, Save saves all those changed, and Undo and the safety copy work across them;
  - find and replace, spelling, word count, cross-references and citations work on the whole project or on one chapter;
  - the PDF is always of the whole book, or of one chapter if asked;
  - writing in a chapter of a long book is not slower than in a document of the same length.

  The trial of the window on a whole invented book, with three bibliographies, is in the graphical tests `whole_book`, `book_with_faults` and `copy_of_a_book`.
- [ ] **4.7 Managing the bibliography.** Today an entry of a BibLaTeX or Hayagriva file is chosen and cited; the file itself is written elsewhere. To be added, from the Document menu:
  - a window with all the entries of the document or of the book: search, order, those cited and those never cited, citations without an entry;
  - new entry, edit, duplicate, delete, with a form for each kind (book, article, chapter, thesis, web page) that shows what is missing; the key is proposed, and when it changes the citations change too;
  - entries pasted as BibTeX, or found from a DOI or an ISBN, only when asked, because the number goes to an outside service;
  - the style of the citations and of the list, among those of Typst or from a CSL file, with a preview; title of the list; more than one bibliography in a book;
  - for each citation the page or chapter, and its form: in brackets, in the sentence, only the year, in a note.

  What the program does not know in the file stays as it is, comments and fields included, so that it can also be used with Zotero or JabRef. *Done when:* a chapter with thirty citations is written without opening the file elsewhere.

## Phase 5: publication

Leads to version 1.0. Items 5.1 and 5.2 can be moved forward to publish earlier.

- [x] **5.1 Name, icon and licence.** Name: Scrptor. Licence: GPL-3.0-only. Icon: `data/icons/scalable/apps/io.github.mantamburini.Scrptor.svg`.
- [x] **5.2 Public repository.** On [GitHub](https://github.com/mantamburini/scrptor) from version 0.2.0, with a contribution guide and a form to report problems, and no personal data. Nothing goes to Codeberg, which does not admit projects written mostly by AI. The tests are run before each commit; running them on GitHub is still to be set up.
- [ ] **5.3 Accessibility and more languages.** Screen readers, use from the keyboard alone, translations by others.
- [ ] **5.4 Packages.** After version 0.2.0: the AUR, when the sum of the tag can be written, and a `.flatpak` file on the page of the releases. The recipes are in `packaging/`; no Flatpak has been built yet. Not Flathub: see [Packaging](packaging.md#flathub).
- [x] **5.5 Manual review.** The manual grows with the program; here it is read again from start to end, with pictures.
- [ ] **5.6 Version 1.0.** *Done when:* a real long document has been written entirely with the editor.

## Phase 6: other systems

After 1.0, when the program is stable on Linux. Leads to version 1.1. Both need a computer, or a virtual machine, with that system to try the program on.

- [ ] **6.1 Windows version.** Build with GTK and libadwaita included, fonts and spelling dictionaries of the system or shipped with the program, folders for settings and safety copies, printing, `.typ` files opened with a double click, installer. *Done when:* on a Windows without anything else installed, a document is written, saved, exported as PDF and printed, and all the tests pass.
- [ ] **6.2 macOS version.** The same as an application bundle, for Apple processors first; shortcuts with Cmd in place of Ctrl, menus in the system bar. *Done when:* the same as 6.1, on macOS.

## After 1.0

Ideas, not promises: revisions and comments, complex tables, visual formula editor, import from Word and Markdown.

## Open decisions

| Decision | Needed for | Notes |
| --- | --- | --- |
| Signing the Windows and macOS versions | 6.1, 6.2 | without a signature the system warns, or blocks, whoever opens the program; certificates and the Apple developer account are paid |

## Log

| Date | Item | Outcome |
| --- | --- | --- |
| 2026-12-29 | 0.1 | Working prototype. Layout: 13 ms on 11 pages, 102 ms on 92. |
| 2026-12-29 | 1.1 | From a trial: Delete and Backspace did nothing on a selection in text inside a function. Fixed, together with the initial caret in documents of that kind. |
| 2026-12-29 | 1.2, 1.3, 1.9 | Cut, copy, paste; Normal and Heading 1-3; menu bar and right button. |
| 2026-12-29 | 1.10 | Project converted to English; labels moved to `i18n/`, in English and Italian. |
| 2026-12-29 | 5.1 | Name and licence chosen; program, folder and repository renamed. |
| 2026-12-29 | 1.4 | Bulleted and numbered lists from toolbar, menu and keyboard; Tab and Shift+Tab change the level. |
| 2026-12-29 | 1.5 | Underline, strikethrough, superscript, subscript, clear formatting. Fixed bold and italic nested in each other, which broke when one was removed. |
| 2026-12-29 | 3.1 | Moved ahead of the rest: document settings window with paper, orientation, margins, page numbers, font, size, language, justified text and line spacing. |
| 2026-12-29 | 1.6 | PDF export and print window. The print window opens; sending a document to a real printer is still to be tried. |
| 2026-12-29 | 1.7 | Find and replace on the visible text, replace all in one undo step. Fixed a crash when turning into a list an empty item with another one nested in it. |
| 2026-12-29 | 1.8 | Safety copy every 5 seconds, offered at the next start after a crash. |
| 2026-12-29 | 2.1 | Code panel with live page, errors and the code around. Fixed: with the keyboard in the search field, clipboard and undo commands acted on the page. |
| 2026-12-29 | 2.2 | Links: insert, change, remove, open. |
| 2026-12-29 | 2.3, 2.6 | Footnotes, page break, table of contents, block quote. Code next to the caret can be deleted with two keys. Fixed: a word typed before a space lost its own space. |
| 2026-12-29 | 2.4 | Images from file, clipboard and drag and drop, with caption and width. |
| 2026-12-29 | 2.5 | Simple tables: insert, move with Tab, add and delete rows and columns. Empty cells can be clicked. |
| 2026-12-29 | 2.7, 2.8, 2.9 | Cross-references, citations from BibLaTeX and Hayagriva files, formulas with a palette and the page as preview. Phase 2 is complete. |
| 2026-12-29 | 3.2, 3.3, 3.4 | Font, size, colour and alignment of selected text; header, footer, position of page numbers, space between paragraphs, indentation and look of headings in the document settings. |
| 2026-12-29 | 3.5 | Templates: letter, report and article in English and Italian, and any template of Typst Universe. |
| 2026-12-29 | 3.6, 4.2, 4.5 | Buttons for link, image, table and outline; dark theme tried; panel with the headings; page and words in the status bar. Phase 3 is complete. |
| 2026-12-29 | 4.4 | Spell checking with Hunspell dictionaries, tried with the Italian one: suggestions with the right button, own words, F7 to turn it off. |
| 2026-12-29 | 4.1 | Quick preview of the paragraph being written: 13 ms on 292 pages, where the complete layout takes 306. Outside plain paragraphs the time is still the one of the complete layout. |
| 2026-12-29 | 4.3, 5.1, 5.2 | Included files open with a double click; icon, menu entry and installation for the user; contribution guide. |
| 2026-12-29 | 1.1 | From the first trials: alignment kept in new paragraphs, Tab in the text, empty lines, headings not applied to the table of contents, page still usable when Typst reports an error. |
| 2026-12-29 | 1.1 | Size of the characters in the toolbar, in the Format menu and in the one of the right button; it also works on what is typed next. |
| 2026-12-29 | 1.1 | Enter at the start of a heading moves it down and leaves an empty heading above. |
| 2026-12-29 | 5.5 | Every command of the menus is in the manual, checked by a test; the picture of the README is made by the graphical tests. |
| 2026-12-29 | 1.1, 5.1 | Text under a table or a figure is a paragraph of its own, and its style does not change the table; arrows and clicks lead out of a table that ends the document; the code panel stays up to date while writing. Icon approved. |
| 2026-12-29 | 1.1 | What is inserted on an empty line takes its place; no more `~` left at the end of written lines, and those already there go away with the style; View menu after Edit. |
| 2026-12-29 | 1.1, 2.4, 2.5, 2.6 | Tables are inserted in a figure; caption, position on the page and removal of the figure from the menus, for tables and images; list of tables and list of figures. Long tables in figures go on to the next page. |
| 2026-12-29 | 1.1, 5.2 | `tests/editing.rs` tries random sequences of commands and checks what a writer expects of each. It found, now fixed: a table of contents in a note of a title made Typst go on forever; page breaks and contents put inside notes, lists and formats; the arrows stopped at quotes and captions; Backspace did not join aligned paragraphs; a selection aligned in different ways could not be aligned again; hidden spaces that needed an extra key; unused formats left in the file; letters written after a line break lost. |
| 2026-12-29 | 1.1, 5.2 | More commands tried at random: cut and paste keep the paragraphs and the page breaks; Select All takes whole headings and tables; what replaces a selection keeps its format; Enter on a selection is undone in one step; an address that loses its first letters, or is written next to code, no longer hides text; the signs of Typst are words also in lists and in bold. |
| 2026-12-29 | 2.4, 5.2 | SVG images made of nested clips and masks (coats of arms, for example) are drawn whole: Typst 0.15 loses their foreground on the screen, not in the PDF. Corrected copy of the drawing library in `vendor/resvg`. |
| 2026-12-29 | 1.9 | Look of the window: menus in the title bar, folder under the file name, zoom at the bottom right, names of the styles in the list with their look, softer edges of the page. |
| 2026-12-29 | 2.10, 3.5 | Typst Universe in a window: search, categories, picture and instructions of each template and package; a template is created with one button, a package is added with its import line or with one of its examples. |
| 2026-12-29 | 1.1, 5.2 | Backspace takes a page break away at once; Enter goes on in the link window and ends a formula; Tab goes from Find to Replace; Enter pressed right after typing chooses what was typed; tables are copied to other programs as cells; whole paragraphs stay apart when pasted next to an aligned one. |
| 2026-12-29 | 1.1, 5.2 | The random tests also start from a real document (`EDITING_FILE`). Found and fixed: the arrows needed an extra key where a line is broken, and Home and End could end up on another line; files with Windows ends of line are read and written back as they were; the semicolon after a command is part of it, not a word; cutting and pasting up to the end of a line of the file no longer divides the paragraph, and whole paragraphs pasted next to a link are not part of it. |
| 2026-12-30 | 1.1, 5.2 | Random sequences on real documents. Fixed: the text joined to a comment vanished; titles and lists put on one line the code and the lists inside of a paragraph; Enter did nothing in descriptions; what replaced the whole text went before the rules; letters written after a variable changed its name; square brackets in the text could not be deleted; the arrows went into headers and into the sign of the lists; notes and page breaks where Typst refuses them. |
| 2026-12-30 | 1.1, 5.3 | Habits of who comes from Word: Ctrl+Backspace and Ctrl+Delete take a word, Ctrl+Up and Ctrl+Down go from paragraph to paragraph, Ctrl+Y does again, a triple click selects the paragraph, `-` or `1.` and a space start a list. Brackets and letters typed in the middle of an address no longer get lost; paragraphs are pasted inside an aligned one with their formats. |
| 2026-12-30 | 1.9, 5.2 | A click on an image, a formula or another object selects it, to delete it or move it; Undo in the code panel is the one of the document, and Ctrl+Shift+K closes it; what replaces a selection is undone at once; what follows a figure stays under it when the text in between is cut; Page Up and Page Down go by as much as the window shows. |
| 2026-12-30 | 1.9, 5.2 | No letter is left selected by a command on paragraphs, which the next key would have deleted; the rules and definitions that a deletion leaves stay on lines of their own; the random test reads real documents as one long page, without false alarms. |
| 2026-12-30 | 1.9 | Enter inside a term divides it in two; text with only one bracket of a pair is copied with its format and its line breaks. |
| 2026-12-30 | 1.9, 5.2 | The arrows go out of a note and enter the text given to the functions of the writer; a note or a format right after a web address is not swallowed by it, and an address can be divided; what is typed after a rule with no end of line starts a paragraph; `#text(20pt)` gives its size and takes another; alignment leaves definitions out; Enter in bold text after a slash. |
| 2026-12-30 | 1.9, 3.1 | With a table of contents the caret is in the heading, not in its entry, and a click on an entry goes to the heading; Enter inside a heading makes two; the label of a heading stays at its end whatever is written; a reference is written `@name`, and becomes `#ref(<name>)` when letters follow it, instead of a visible semicolon; the new rows of a table have the indent of the others. |
| 2026-12-30 | 1.9, 2.4 | What is selected with a click has a frame; a formula can be clicked anywhere; Delete on an empty first line takes only the line away. |
| 2026-12-30 | 1.9 | A document looks the same as in Typst when it is opened: the caret starts in the first words, not on a line of its own before the rules and the spaces of a block. |
| 2026-12-30 | 1.5, 2.2 | Cells copied from a spreadsheet are pasted as a table, the lists of other programs as lists; in a table Home and End stop at the edge of the cell. |
| 2026-12-30 | 1.9 | The arrows, also by words, do not stop between a rule or a definition and the comment on its line; the left arrow goes over a note with more paragraphs. |
| 2026-12-30 | 1.9 | A page break in a block made by a function of the document goes after it; in columns, where Typst has none, the status bar says so. |
| 2026-12-30 | 1.9 | If Typst stops for a mistake of its own, the page stays as it was and the status bar says so: before, the page was not updated any more. |
| 2026-12-30 | 2.3 | Settings, captions and widths added to a call written on more lines get a line of their own, and comments stay where they are; margins in brackets are read. |
| 2026-12-30 | 1.9, 2.6 | A heading or a figure and its label are one thing: aligned, moved and deleted together; a copy has no label of its own, so references stay right. Brackets can be typed in an address; commands next to an address are not taken in by it. The random tests also use formulas, references, fonts, pasted cells and corrections. |
| 2026-12-30 | 1.9 | Enter before a sign such as `=` or `-` in a coloured text or in a list does not start a heading or a deeper list; a heading joined to the paragraph below keeps its label. |
| 2026-12-30 | 1.9 | A table cut from a box can be pasted back in it: before, only its words came back. |
| 2026-12-30 | 1.9 | Enter in the middle of coloured words makes another item or another heading, not a paragraph; a sign such as `/` or `-` copied from the middle of a line stays a sign; what is cut from columns or from a box is pasted back whole, without the page breaks that cannot be there. The check of the spelling leaves out the addresses of pages and of mail. |
| 2026-12-30 | 1.9 | What is written or pasted at the end of a document that ends with a comment is not lost in the comment; comments that are cut are pasted back as comments. Terms are cut and copied with their descriptions. A quote that becomes normal text keeps who said it, in a paragraph of its own. |
| 2026-12-30 | 1.9 | Items with coloured words are items for every command: Enter at their end makes the next one, Tab moves them, the buttons of the lists show them. Delete at the end of a line brings up the words of the heading or of the item below, without its sign. Two crashes in the correction of a selection and in pasting over a link. |
| 2026-12-30 | 1.9 | Lists and headings are turned on and off also right after the bracket of a cell or of an aligned text; an alignment that is there already does not divide the paragraphs that share it; Delete at the end of a quote brings in the paragraph below. |
| 2026-12-30 | 1.9 | A crash in cutting from a link to the label of a heading; the caret stays on the page when it leaves a format that was not used; a size chosen after a line break in a heading, bold letters pasted before a bracket. |
| 2026-12-30 | 2.2 | Rows and columns are added and deleted also in tables with lines, merged cells, footers or a single column, and in grids; the alignments of the columns follow. Before, only the simplest tables could change shape. |
| 2026-12-30 | 2.2 | With more cells selected, alignments, headings, lists and quotes are for the words of each cell, not for the whole table; a list of aligned paragraphs keeps their alignment. |
| 2026-12-30 | 2.2, 2.4 | Delete at the end of a caption does not select the figure, and what is under an aligned image does not go next to it; the caption of a figure with its content in square brackets is found; an argument that goes away from a list with lines leaves the bracket on its own line. |
| 2026-12-30 | 1.9 | `-?` is seen as it is typed: for Typst it is a hidden hyphen. Two hundred short texts typed and pasted in ten places give the page that was typed. |
| 2026-12-30 | 1.4, 1.9 | Pages with more columns: Up, Down, Home, End and the mouse stay in the column, and from its end the arrows go to the next one. After the first letter of a line that starts in the middle of a divided word the caret is on that line. |
| 2026-12-30 | 1.9 | A sign that is text at the start of a line, such as `-` or `/` before a letter, stays text when Enter leaves it alone; Delete works before a space left at the start of the text of a command. |
| 2026-12-30 | 1.9 | Enter on an empty nested item goes up one level; an item that changes level takes the sign of the items it goes with. |
| 2026-12-30 | 1.4 | A click at the start of a line that begins with a formatted word shows the caret there, not at the end of the line above; notes that go on in the next column. A click on one letter in three of all the pages of thirty real documents goes to that letter. |
| 2026-12-30 | 2.2 | A term cut in the middle of its description leaves no colon behind, and pasting it back gives the page that was there. |
| 2026-12-30 | 1.9 | Delete on an empty paragraph at the start of the text of a command brings up the one below. |
| 2026-12-30 | 1.9 | The spelling check leaves out the words in another alphabet, such as Greek in an Italian text. |
| 2026-12-30 | 1.9 | A word with `_` or `*` in it, such as the name of a file, can be divided and shortened: the sign stays a letter. Before, a space next to it was refused. |
| 2026-12-30 | 1.9 | An address with brackets in it can be changed in any place: if one of the brackets goes away it becomes text. Sixteen signs and Backspace tried in every place of thirteen lines full of signs: the page always shows what was typed. |
| 2026-12-30 | 1.9 | Bold words can start with a slash, such as a path: together with the sign of the bold it would be the end of a comment. |
| 2026-12-30 | 1.9 | A format on a part of an address is for the whole address; one that starts with a hyphen, a slash or a number with a full stop does not make a list inside it. Fourteen commands tried on every selection of fifteen lines full of signs: the words on the page never change. |
| 2026-12-30 | 1.9 | A hyphen, an equals sign or a number with a full stop in the middle of a line stays text when the words before it are deleted. |
| 2026-12-30 | 1.9 | What puts the text right after a change works on the text as it is at that moment, not as it was before other corrections: a deletion next to a bold word that starts with a sign made the program stop. |
| 2026-12-30 | 1.9 | Shift+Enter in a title, in an item or in a term keeps what follows in it: before, the second line became normal text. A link on words of more items or cells makes one in each. |
| 2026-12-30 | 1.9 | A slash written right before a hidden comment does not make its words appear on the page. |
| 2026-12-30 | 1.9 | End takes the caret out of a format that ends with the line: a question mark typed after words just made italic is not italic. The format of a whole paragraph goes on. |
| 2026-12-30 | 3.2 | Justify, next to the other alignments in the bar and in the menu, for single paragraphs and items of lists. |
| 2026-12-30 | 1.11 | Paragraphs, items, tables and quotes are moved up and down, duplicated and deleted with a key. Bold and the other formats work in the description of a term. |
| 2026-12-30 | 1.11 | Text is pasted from browsers and word processors with its headings, lists, links, tables and formats, and copied to them in the same way. Paste Without Format takes only the words. |
| 2026-12-30 | 1.11 | Raw text is written on the page: code among the words and blocks of code, with their own rules for Enter, Tab and signs. Headings, quotes and code start by typing `#`, `>` and backticks. |
| 2026-12-30 | 1.11 | Highlight and small capitals; Change Case with Shift+F3; special characters in a window; non-breaking space; a line across the page, also with three hyphens and Enter. |
| 2026-12-30 | 1.11 | Find and Replace work in the code shown on the page, and find accented letters however they are written in the file. |
| 2026-12-30 | 1.11 | Aligned and justified paragraphs, also in lists, keep their alignment when they are cut and pasted in one another. |
| 2026-12-30 | 1.11 | Cells of a table are merged and divided from the menu; columns get a width and an alignment. |
| 2026-12-30 | 1.11 | Words pasted across the edge of a format keep their own and join those around: italics in italics are no longer straight, bold no longer goes on to the words pasted after it. |
| 2026-12-30 | 1.11 | Cells of a table are selected as a rectangle: formatted, emptied, copied and pasted one by one, also from a spreadsheet. |
| 2026-12-30 | 1.1 | After a command of the menu bar the keyboard goes back to the page: what was typed next was lost. |
| 2026-12-30 | 1.1 | The lists of styles and sizes give the keyboard back to the page when they are closed without a choice. A graphical test types after every kind of command. |
| 2026-12-30 | 1.11 | Mouse: the selected text is dragged to another place, or copied with Ctrl; double and triple clicks go on by words and paragraphs; the page scrolls at the edges; the middle button pastes the selection; Ctrl and the wheel zoom, and the zoom keeps the place. |
| 2026-12-30 | 1.1 | An empty aligned line deleted with Delete or Backspace goes away alone: the heading or the list under it is no longer centred, without its sign. |
| 2026-12-30 | 1.11 | Formats are given by typing signs around the words: `*bold*`, `_italic_`, `~~strikethrough~~`, `==highlight==`. |
| 2026-12-30 | 1.11 | Copy Format and Paste Format. The width of an image is changed by dragging its corners. |
| 2026-12-30 | 1.1 | A selection that starts out of a table and ends inside, or in the caption, has the whole of it. |
| 2026-12-30 | 1.1 | Signs are escaped only where they need it: `1.5` and `a_b` are written as they are. Deleting the 5 of `1.5` no longer makes a list. |
| 2026-12-30 | 1.1 | A line typed in place of the one after a comment no longer ends in the comment. |
| 2026-12-30 | 1.11 | Numbered lists start from any number. Full screen, and the line that is written kept in the middle of the window. |
| 2026-12-30 | 1.11 | The borders of the columns are dragged with the mouse; a double click fits a column to its words. |
| 2026-12-30 | 1.1 | Pages made by `#page` and the rules of a page do not end in headings, lists and quotes. |
| 2026-12-30 | 1.1 | Tried on more real documents: functions of the writer with a page break inside do not go in lists and quotes, no labels in a `#let`, no caret in the cells made by code. |
| 2026-12-30 | 1.1 | A heading, a quote or an alignment on a paragraph no longer takes in the indented list under it. |
| 2026-12-30 | 1.11 | Tables pasted from other programs keep their merged cells. |
| 2026-12-30 | 1.11 | Formulas, links and tables start from the signs typed on the page. |
| 2026-12-30 | 1.11 | The lines of a table and the colour of its cells are chosen from the menu. |
| 2026-12-30 | 1.11 | Whole sections are moved and change level, from the menu or by dragging their heading in the outline. |
| 2026-12-30 | 1.11 | Document Setup has the kind of numbers and the signs of the lists. |
| 2026-12-30 | 1.11 | Empty cells are seen in a selection. |
| 2026-12-30 | 1.1 | A `$` typed in a block of code no longer closes the program. |
| 2026-12-30 | 1.11 | The first row of a table is made a header, or a normal row again, from the menu. |
| 2026-12-30 | 1.12 | The code panel has colours, a grey background under the paragraph being edited, and follows the caret of the page. Still to do: measure it on a long document. |
| 2026-12-30 | 1.11 | Decision: only the signs of Typst do something while typing. Those of Markdown, added earlier the same day (`#`, `>`, `---`, `**`, `~~`, `==words==`, links and tables), are letters again. |
| 2026-12-30 | 1.1 | Page Break at the start of a heading or of a list goes before it, and in the middle of a heading it divides it. |
| 2026-12-30 | 1.11 | Columns for the document (Document Setup) and for paragraphs (Format > Columns), with a break between them. Format > Alignment also puts paragraphs in the middle or at the bottom of the page, for covers. |
| 2026-12-30 | 3.6 | Shorter Format menu, with submenus for formats, alignment, lists and columns. A test checks that the letters of the menus are different in every language. |
| 2026-12-30 | 1.1 | Merging cells no longer closes the program when the selection ends in a table inside a cell. An empty page made by Page Break has a line to write on. |
| 2026-12-30 | 3.6 | Look of the window: icons of its own, closer buttons in the toolbar with notes, formulas and the position on the page, panels and settings always in sight at its end, bars divided from the page by a line, side panels with their own colour, settings in four pages. A graphical test takes the pictures of the dark theme. |
| 2026-12-30 | 3.6 | Tables are inserted from squares under their button. Templates are chosen from pictures of their first page. The lists of fonts show their letters; the outline tells the levels apart. The pictures of the graphical tests have the open menus too. |
| 2026-12-30 | 1.12 | Measured on a document of 1600 sections: the code panel takes 2 thousandths of a second for each key, but the editor took almost 5 seconds, because it looked for the start of each paragraph from the top of the file. Now it is 50 thousandths, and a test keeps watch. |
| 2026-12-30 | 3.6 | The menu of the right button has only what applies where it is opened. Selection and frames on the page have the accent colour of the system. Carrying all the text out of its format no longer stops the program. |
| 2026-12-30 | 3.6 | The zoom at the bottom is a menu, with the width of the page. What the editor refuses to do is said with a coloured background. |
| 2026-12-30 | 1.11 | A dash at the start of a line, `---` or `--`, is saved as it is written and shown as a dash. The panel of a formula says so; a search with no results is red; the zoom does not move the top of the document. |
| 2026-12-30 | 1.11 | Ctrl+Home, the left arrow and the up arrow reach the place above a table of contents, a table or an image that starts the document. With the caret on the first lines the window shows the top of the page. |
| 2026-12-30 | 5.5 | Documentation rebuilt: a README with a tour, the manual in pages with pictures, a first document step by step, questions, development, and how the program was made: all by an AI. The pictures come from a graphical test. |
| 2026-12-30 | 1.11 | The caret cannot go above the rules that start the document: Typst made an empty page of it. |
| 2026-12-30 | 2.2 | The window of a new link shows the selected words, ready to be changed. The file type installed is the standard one, `text/vnd.typst`. |
| 2026-12-30 | 1.11 | A graphical test writes the document of Getting started from start to end. The place left to write under a table of contents or a page break goes away if nothing is written: the code has one empty line between the blocks. |
| 2026-12-30 | 1.11 | Backspace and Delete between two paragraphs join them also when the first ends with a note, a formula, a reference or words of code: before, that was selected, and a second key deleted it. |
| 2026-12-30 | 5.2 | Help menu with manual, shortcuts and version. Version 0.1.0, with a [changelog](../CHANGELOG.md). |
| 2026-12-30 | 1.11 | Lines pasted in an item of a list become items. |
| 2026-12-30 | 1.11 | Bold and the like, turned off in the middle of their text or inside another format, stop there. Backspace in an empty footnote takes it away. What is written after a pasted link, or after End, is not part of the link. |
| 2026-12-30 | 1.11 | The arrows go in and out of a quote or of columns inside a cell: before, the caret could not leave to the left, and to the right it jumped out of the table. |
| 2026-12-30 | 1.9 | File > Open Recent, and the window opens with the size of the last time. |
| 2026-12-30 | 1.1 | Pages are drawn on whole pixels, also at densities between two integers: from the second page on the letters were a little blurred. Tried at double density and at 125%. |
| 2026-12-30 | 3.6 | In a narrow window the buttons that do not fit go on a second row: before, they were hidden. |
| 2026-12-30 | 2.2 | A link on words that are bold only in part is one link: before, it was two side by side. |
| 2026-12-30 | 1.2 | Pasting from web pages: blocks of code keep their language, lists of definitions become terms, numbered lists of Word that went through a browser keep their numbers. |
| 2026-12-30 | 4.1 | Long documents are quick again: since the columns of a page are recognised, the map between page and text looked at each letter of the page for each letter. On 135 pages a key took 770 ms, now 190. A test watches it, and the measurements are new. |
| 2026-12-30 | 4.2 | The empty outline says what it is for also after the last heading is deleted. |
| 2026-12-30 | 2.1 | The program closed when the text changed while something that does not work was in the code panel: the panel now looks for its code before writing it. |
| 2026-12-30 | 1.1, 3.1 | Undoing with the settings open, further back than when they were opened, could leave a wrong text or close the program. |
| 2026-12-30 | 1.1 | Keys, clicks and buttons at random in the real program (`at_random`), where the last two defects were found. Then 15,000 actions without a crash. |
| 2026-12-30 | 1.1 | Page Down could go around in circles, and the program stopped answering, where a list of contents was below its headings on the same page. The random tests now follow the arrows to the end. |
| 2026-12-30 | 3.6 | A size typed in the toolbar and not confirmed goes away when the box is left. |
| 2026-12-30 | 2.8 | Before a citation in a document never saved, the request to save it speaks of the bibliography: before, it spoke of images. |
| 2026-12-30 | 2.1 | The mouse selects over words made by code: with paragraphs of `#lorem`, dragging stopped at the first one. |
| 2026-12-30 | 1.8 | When the safety copy cannot be written, as with a full disk, the bar at the bottom says so: before, only the log did. |
| 2026-12-30 | 3.3 | The position of the page numbers said "Bottom of the Page" for "Bottom centre": two labels had the same name. A test now finds them. |
| 2026-12-30 | 2.2 | A link that is not a web page or a mail address, such as a file, is shown and asked about before it is opened. |
| 2026-12-30 | 5.2 | Documentation read again against the program, and history, licences and metadata checked before publication: a dozen sentences corrected. |
| 2026-12-30 | 1.1 | From a trial of long sequences: some words copied from an aligned paragraph took the alignment along and divided the line they were pasted in; a quote on more cells did not go away; Ctrl+Home skipped an empty heading; Enter at the start of an indented block did nothing. |
| 2026-12-30 | 1.1 | Files with an error in them, such as a string or a bracket that is not closed, could close the program when something was typed. A space typed over selected words did nothing. |
| 2026-12-30 | 5.2 | Version 0.1.0 published. Templates under CC0. Program of version 0.2.0, with projects of more files. |
| 2026-12-30 | 5.4 | Description for the software centres, package for the AUR and Flatpak manifest, not published. The rules of Flathub refuse manifests written with an AI: see [Packaging](packaging.md). |
| 2026-12-30 | 4.3, 4.6 | Engine for projects of more files, not in the window yet: a chapter is laid out inside its book, with the text of the other open files from memory; a click or an arrow finds the file it gets to; `src/project.rs` has the tree of the chapters, their headings, search, references and bibliographies, and the changes to add, move and take away one. The PDF of one chapter has the numbers of the book. |
| 2026-12-30 | 2.1 | Code that does not work in an included file is a sign in its own place, with the name of the file in the message: before, the whole file disappeared from the page. |
| 2026-12-30 | 1.1 | What ties a text to its file (path, version, shape, safety copy) is in one place, ready for projects of more files. |
| 2026-12-30 | 1.1 | Saving on a full disk left a file cut in the middle in place of the good one, also through a link. The file is now written whole or not at all; links, second names, owner and permissions stay. |
| 2026-12-30 | 1.8 | The safety copy remembers the version of the file it comes from: after a crash, a file changed meanwhile by another program is always recognised, and saving asks. |
| 2026-12-30 | 1.8 | What is recovered after a crash keeps its safety copy until a newer one is written: with a full disk or a folder that cannot be written, nothing is lost. |
| 2026-12-30 | 1.8 | A file whose name is not in UTF-8 is recovered with its name after a crash: before, it became a document without a file. |
| 2026-12-30 | 2.1 | Code with an error in the panel: Save says that it is not in the document, there is a dot in the title, and closing the window asks. What was written there just before closing was lost without asking. |
| 2026-12-30 | 1.1 | Coming back to the window, a bar says if another program changed the file, and offers to load it again if there is nothing to save. A file deleted or renamed while it is open counts as not saved: closing asks. A file only touched, with the same content, gives no warning. |
| 2026-12-30 | 1.1 | A file already open in the same run brings its window forward instead of a second one, also through a link; what is recovered after a crash goes in the window just opened on that file. |
| 2026-12-30 | 1.8 | The safety copy is made also when the window is left, for example to end the session. |
| 2026-12-30 | 4.3, 4.6 | The text of an included file is written on the page of its book: a click, the arrows, the search and Undo go from one file to the other. Save writes all those changed; closing, the safety copy, the recovery and the changes of other programs are for each file. A chapter opens in its book, or alone if asked. Settings are written in the main file; the PDF can be of the active file only. |
| 2026-12-30 | 4.6 | For a book the outline is the panel of its files with their headings: a click goes there, and a chapter can be added, moved, renamed and taken away, also from the keyboard, with Undo. Words are counted in the file and in the book. |
| 2026-12-30 | 3.2 | Font, size and colour given one after the other are in one command, and Clear Formatting leaves the plain text: before, the second went inside the first, and on more paragraphs the last kept its size. With part of some coloured words, the others keep the colour. |
| 2026-12-30 | 3.2 | Align Left works in a quote, in columns or in a table inside a centred block, and in the tables of figures, that Typst centres: before, it did nothing, and the bar said that they were on the left. |
| 2026-12-30 | 1.4 | A paragraph made an item goes right under the other items: pressed twice, the button of the lists gives back the same text. |
| 2026-12-30 | 2.5 | A table inserted before other text no longer leaves two empty lines in the code. |
| 2026-12-30 | 1.11 | Enter and then Backspace in bold words give back the same code: when two paragraphs join, two texts with the same format become one. |
| 2026-12-30 | 2.9 | Justify, with a formula on a line of its own in the selection, made it disappear from the page: Typst does not take one in a justified paragraph. |
| 2026-12-30 | 1.2 | What is cut and pasted in the same place comes back exactly as it was. |
| 2026-12-30 | 1.2 | After a table is pasted the caret is in the paragraph that follows, and a link or a note does not go on the line of the table. Paragraphs pasted in the middle of coloured or bold words keep their formats: before, they became plain text. A double click on a reference selects all of it. |
| 2026-12-30 | 1.11 | Enter at the end of a heading, after choosing more formats for what comes next, no longer divides the heading from its label. Words cannot be dragged between the cells of a table, where they were lost. |
| 2026-12-30 | 1.11 | In the model, not in the menus yet: paragraphs, items of a list and rows of a table in alphabetical order or from the last (`sort`), and more paragraphs made one, as for a text copied from a PDF (`join_paragraphs`). |
| 2026-12-30 | 2.5 | Taking the colour off the cells no longer closes the program when the selection ends in a table inside a cell. |
| 2026-12-30 | 1.11 | The arrows stop between a note, a reference or a formula at the end of a paragraph and the end of it, where a full stop or other words can be written: before, only the End key got there. |
| 2026-12-30 | 1.11 | Backspace at the start of a description and Delete at the end of its term go from one to the other: before, they took away a space of the code that is not seen on the page. |
| 2026-12-30 | 5.3 | Everything is reached from the keyboard: the menu under the right button keeps the selection, an image selected with the arrows takes another width, F6 and the arrows go through the outline, Alt+C and Alt+W choose how to search, F10 opens the menus in full screen too, Esc goes back to the page. |
| 2026-12-30 | 5.3 | More contrast when the system asks for it; darker colours in the code panel; the caret does not blink if the system says so. |
| 2026-12-30 | 5.3 | The page is a text field for screen readers: words, lines, caret, selection, changes. Tried in the tests through the bus of the screen readers, not yet with Orca. |
| 2026-12-30 | 5.3 | Names for what had none, and the messages at the bottom are said by screen readers. |
| 2026-12-30 | 5.3 | F10 opens the menus in full screen: with the bars out of sight nothing was seen. |
| 2026-12-30 | 4.3, 4.6 | References, citations and the language of the spelling go through the files of a book. |
| 2026-12-30 | 1.11 | Edit > Paragraph has Join Paragraphs, for text copied from a PDF, and Sort for paragraphs, lists and the rows of a table. |
| 2026-12-30 | 5.2 | Repository taken away from Codeberg, which does not admit projects written mostly by AI. |
| 2026-12-30 | 1.11 | Across the Page in Format > Columns: paragraphs over the columns of the document, as the title of an article. |
| 2026-12-30 | 3.1 | Hyphenation in the Document Settings: in justified text only, always or never. |
| 2026-12-30 | 1.4 | The right button between two selected lines, or beside them, keeps the selection: before, the caret went there and the commands of the menu had no text. |
| 2026-12-30 | 4.6 | The panel of a book scrolls to the file being written, when it opens and when that changes. |
| 2026-12-30 | 4.6 | Wrong words are underlined in all the files of a book on the pages in sight. They are looked for once for each text, and placed only on those pages: under 1 ms at every layout, on 29 pages. |
| 2026-12-30 | 3.5, 4.6 | Template for a book: main file, two chapters and a bibliography, written in a new folder that the user names. |
| 2026-12-30 | 3.6 | The arrows move in the window of the templates: they did nothing, and Enter always gave the letter. |
| 2026-12-30 | 4.4 | A letter written right after `@name.` does not become part of the name any more. |
| 2026-12-30 | 4.6 | Trial of an invented book of 44 pages. Ctrl+Home and Ctrl+End right after typing go to the edge of the book, not of the file. Save As of the main file in another folder is a copy: the book went there without its chapters. |
| 2026-12-30 | 1.11 | The menus in the order a writer expects: a new menu Document with settings, chapters and spelling; the lists in a submenu of Insert; figures and links in Format. Commands of tables, figures, links and chapters are grey where they can do nothing. |
| 2026-12-30 | 5.3 | In a window too narrow for the bar of the menus, they are in one button and the buttons of the window stay in sight: in Italian the last menu was cut under about 700 pixels. The search bar no longer holds the window wide. |
| 2026-12-31 | 4.6 | Folders: File > Open Folder, or a folder from the terminal, shows its files as a tree over the outline and comes back as it was left. A click opens a text in its book; the changes of other programs appear by themselves. |
| 2026-12-31 | 4.6 | In the tree: new files and folders, another name written in its place, also in the `#include` of a book that is not open, and the trash of the system, after a question. |
| 2026-12-31 | 4.6 | File > Go to File finds a file of the folder by some letters; Enter at once goes back to the one before. The key is Ctrl+Alt+O, because Ctrl+P prints. |
| 2026-12-31 | 2.4, 4.6 | An image that is in the folder of the book already is not copied again when it is inserted in a chapter. |
| 2026-12-30 | 1.4 | After a space at the end of an item Enter gives the next one, Tab moves it in and the button of the list stays on: before, that space was out of the list, and Enter ended it. Tab before a table starts a paragraph, as a letter does. A hard space alone in a caption is deleted like a letter. |
| 2026-12-30 | 1.11 | An empty item left above is reached by the arrows and by a click: before, they jumped over it. |
| 2026-12-30 | 1.11 | What is typed right after the title across the page, or after columns, is a paragraph of its own, not a line stuck to their code. |
| 2026-12-30 | 1.11 | Bold, italic, size, colour and font go on in the next paragraph after Enter, as in word processors, also if they were chosen and nothing was typed yet; after a heading there is normal text. Before, they ended there, and a format not used left its signs in the file. |
| 2026-12-30 | 1.11 | A word written right before or after a bold one no longer leaves `#strong[…]` in the file: when a space comes between them the stars are back. |
| 2026-12-30 | 1.11 | After Undo of Ctrl+Backspace, Ctrl+Delete and Delete the caret is where it was and nothing is selected: before, the next letter took the place of the word that had just come back. |
| 2026-12-30 | 1.11 | Shift+Enter and then Backspace give back the same words: before, a space was left between them. Delete at the end of a broken line joins the next one at once. |
| 2026-12-30 | 1.11 | Enter on an empty line goes on in the columns also when the paragraph of the title is centred, as the authors are, and after a quote with justified lines. |
| 2026-12-30 | 1.11 | Backspace on an inner item leaves no blanks in the code. |
| 2026-12-30 | 3.2 | Size, colour, font and Clear Formatting given at the end of a word are for what is typed next, as bold already was: before, they changed the word just written. |
| 2026-12-30 | 1.11 | Backspace at the start of the paragraph under a quote joins it to the quote, as Delete does from its end; under a title across the page, or under columns, it goes to the end of their text. Before, the whole block was selected, and Backspace pressed again took it away. |
| 2026-12-30 | 1.11 | Letters deleted one after the other with Backspace or Delete come back with one Undo, a word at a time, as typed ones go: before, one Undo for each letter. |
| 2026-12-30 | 1.4 | With more paragraphs selected the bar, Tab and the quote look at them, not at the line where the selection stops: before, Tab put a space in the selected items and the quote was put in another. |
| 2026-12-30 | 1.4 | Items made titles have an empty line between them in the code. |
| 2026-12-30 | 1.11 | Bold turned on right before bold words joins them, and turned off at their start leaves what is typed before them: no `**` next to other signs in the code. An address is one word for size and colour, also at its slashes. |
| 2026-12-30 | 1.9 | The panel of a new formula shows its code at once: before, it was blank until something was typed. |
| 2026-12-30 | 3.2 | Clear Formatting on a part of a word with more formats keeps it selected: before, the caret went in the code and nothing more could be written. |
| 2026-12-30 | 1.11 | Enter or Shift+Enter between two words and then Backspace give them back with their space: before, the two words were glued. |
| 2026-12-30 | 3.2 | The size of the document chosen after words with a size and a colour ends the size and keeps the colour: before, it did nothing. An empty line with more formats leaves no empty command in the code. |
| 2026-12-31 | 1.11 | The caret between a space and the number of a note is in the line: before, it was drawn at the bottom of the page, in the note. |
| 2026-12-31 | 1.11 | Ctrl+Left, Ctrl+Backspace and the like stop at the words of a link and of coloured text: before, the letters of the command counted as a word, and the word before was deleted too. |
| 2026-12-30 | 1.11 | Delete at the end of a paragraph over a quote takes in its first paragraph, and at the end of the title across the page or of columns goes to the text that follows: before, the whole block was selected, and Delete pressed again took it away. |
| 2026-12-30 | 1.11 | Enter and then Backspace give the space back also in words with a size or a colour. |
| 2026-12-30 | 3.1 | In a title placed with top + center, as the pages of Typst write it, the toolbar shows Centre: before, it showed Left, and Left did nothing. |
| 2026-12-30 | 1.11 | Backspace and Delete take away a column break at once, like a page break: before, the first one selected it, with nothing to be seen on the page. Delete at the end of the last quote or of the columns does nothing: before, it selected them, and the next one took everything away. |
| 2026-12-31 | 3.2 | A format given to words with a note, a reference, a formula, a link or code among them is one command, `*See @tab and*`, and they take it too: before, it was cut around each of them and they stayed as they were. Tables, captions and quotes selected from outside, as with Select All, take the format in their words. |
| 2026-12-31 | 3.2 | A size, a font or a colour changed or taken away after bold or italic no longer leaves a second one inside of the first, and on a part of the words the rest keeps its own. More of the same format joins the words beside that have it. Taking off underline around italic words could give both to single letters. |
| 2026-12-31 | 3.2 | A size chosen at the start of a word is for what is typed next, as bold is; chosen after words with another, or taken away there, those end. The box of the size is empty when the selected words have more than one, and with a space selected first it says the size of the words, not of the document. |
| 2026-12-31 | 1.4 | A numbered list divided by a paragraph, a heading, a bullet or a centred item goes on from where it was, and is one again when what divided it goes away: before, the rest started from 1. In the files where each item has its number, as those converted from Markdown, the numbers stay in order after Enter and after items are moved, copied, deleted or put inside others: before, one was seen twice. |
| 2026-12-31 | 2.5 | With more cells selected, rows and columns are added or deleted as many as they are, as in word processors: before, only the one of the caret. A row with a tall merged cell can be deleted: the cell goes on in the row below. No blank line is left in the code after the last row. |
| 2026-12-31 | 1.4, 3.1 | Styles and lists given to all the text of a document in columns, or to a quote, go to its paragraphs: before, the columns themselves became a title or an item, and the paragraphs of a quote were refused. |
| 2026-12-31 | 1.4 | With paragraphs of more styles, alignments or lists selected, the bar shows none, as in word processors: before, it said the one of the first. |
| 2026-12-31 | 1.4 | The list of the styles says "Heading 4" in a deeper heading and is blank with more styles selected: before, it went on showing the last one. |
| 2026-12-31 | 2.7 | A reference with a short name, such as `@fig`, that has lost what it refers to leaves a sign on the page, as longer ones did: before, nothing was there to be found. |
| 2026-12-31 | 3.2, 2.2 | Superscript takes the place of subscript, and the other way round. Remove Link takes away all the links in the selection. |
| 2026-12-31 | 1.4, 3.1 | With only the caret beside columns or a quote, as after Ctrl+End, a style or a list goes to the paragraph next to it, not to all of them. |
| 2026-12-31 | 4.1 | The quick preview is also for headings, lists, tables, notes, paragraphs with notes, references and citations, across pages and columns, and for Enter and Backspace that make or take away paragraphs. It checks the pixels, not only the letters: with columns it wiped the one beside. The foot of the page and the notes no longer jump when a line is added. |
| 2026-12-31 | 4.1 | Where there is no preview, the caret stays with the last letter seen while one writes fast: it waited for a pause. |
| 2026-12-31 | 1.7 | Replace All of hundreds of words is one change and not one for each: on 75 pages the window was stopped for minutes. |
| 2026-12-30 | 1.2 | Notes copied from Word and LibreOffice are notes: before, their numbers became plain words, with a line and the notes under the text. The notes copied here go out in the same way: before, they were lost. The comments of Word stay out, the words marked in yellow stay marked. |
| 2026-12-30 | 1.2 | `1.50` pasted at the start of a cell or of a paragraph is written as it is, without a sign before the point. |
| 2026-12-31 | 1.4 | A right click with the menu already open opens it at the new place: before, it only closed it. |
| 2026-12-31 | 1.4, 2.9 | On pages with columns a click beside a title goes to the title, and one between the columns or in the margin to the closest column: before, a selection that went a little out of its column jumped up to the title. |
| 2026-12-31 | 1.4 | The first word of an item or of a heading, carried elsewhere with the mouse, leaves the item or the heading as it is; the first word of a paragraph no longer takes the first letter of the next one with it. |
| 2026-12-31 | 4.6 | The selected text is dragged from a file of a book to another, and one Undo brings it back. A selection that goes on the text of another file has all of its own up to the edge: before, it stopped in the middle of the last line. |
| 2026-12-31 | 1.2 | Whole paragraphs copied from another program and pasted before other words stay paragraphs: before, the last one was joined to the words that followed. |
| 2026-12-31 | 1.4, 2.8 | A figure or a table dragged or pasted in the middle of a line goes between two paragraphs, the closest place to the pointer, and leaves no empty lines where it was: before, it was written in the line and broke the list it fell in. |
| 2026-12-31 | 1.2 | What is copied takes to other programs alignment, sizes, colours and fonts too, and the title over the columns, that was lost. |
| 2026-12-31 | 1.2 | What is typed over the first of some bold, coloured or larger words has their format: before, it was plain. |
| 2026-12-31 | 1.2, 2.8 | An image copied in a browser is pasted: before, nothing happened, because it comes with the HTML that shows it. |
| 2026-12-31 | 1.11 | The first letters of some code in a line are selected and replaced alone: before, all the code went away. |
| 2026-12-31 | 1.4 | Three clicks in a block of code select the line. |
| 2026-12-31 | 1.4 | A click in the left margin selects the line beside, or the row of a table; dragging there goes on line by line, two clicks take the paragraph, three all the text. The pointer is an arrow there. Before, the caret only went to the start of the line. |
| 2026-12-31 | 1.4 | Deleting from a quote, or from columns, into the text under it leaves no empty quote: whole paragraphs go away, and from the middle of one the words join it. |
| 2026-12-31 | 1.4 | Backspace at the start of an inner item takes it up one level, and out of the list from the first one. Enter on an empty item with others inside ends the list, and those stay items: before, it left one empty item after another. |
| 2026-12-31 | 1.4, 2.5 | A table inserted in a list has one blank line under it in the file, not two. |
| 2026-12-31 | 1.4 | Enter in the words of a command written on lines of their own, such as `#place` or `#align`, keeps the spaces before the new paragraph in the file. In a `#block` it no longer divides the box in two. |
| 2026-12-31 | 1.4 | Right at the end of columns that end the document leaves the caret where it is: before, it went out of them in the file, with nothing to see on the page. |
| 2026-12-31 | 1.1 | A document of 144 pages with notes, tables and references takes 0.9 GB while one writes, and 0.6 in a pause: it was 3. Typst kept the results of its last ten layouts; the speed of a key is the same. |
| 2026-12-31 | 1.4 | With lines justified in all the text or in more paragraphs, a list, a table or a box among them, Align Left and Justify work again: before, nothing happened, because the selection had more than one alignment. |
| 2026-12-31 | 2.7 | After a reference to a title in bold that had no name yet, the caret is right after it: it was some letters further. |
| 2026-12-31 | 2.7 | The name of a place, such as `<intro>`, stays with its words with Enter or a table put before it, with another alignment, and when a paragraph with a link after the name becomes a title: before, the references to it were lost. |
| 2026-12-31 | 1.4 | After Shift+Enter at the end of a term, Right goes to the next letter at once: before, the first time nothing moved. |
| 2026-12-31 | 1.4 | The arrows go past the name of a place at the end of a paragraph, that is not on the page: before, twice nothing moved. |
| 2026-12-31 | 1.1 | The errors of Typst are said in plain words, in the language of the program, in the status bar, in the code panel and when a PDF or a download fails: before, they were in English and with the whole path of a missing file. Those that are not known stay as Typst says them. Errors of the system no longer end with their number, and the file that cannot be opened has its name. |
| 2026-12-31 | 2.5, 2.7, 2.8 | Escape closes the windows of references and citations also from their search field. The window of a new table starts on the number of columns, and Enter in the caption inserts it. |
| 2026-12-31 | 1.10 | In Italian, sizes and papers have a comma as in the rest of the program; labels that were cut or said in two ways are put right. |
| 2026-12-31 | 1.9 | In a window as narrow as half a screen the messages take the place of the counts, and the whole text is under the pointer; the buttons to find and replace are in sight, and the templates go one under the other with the button that closes them: before, these were cut. |
| 2026-12-31 | 3.1 | A title across the page is centred, or put at the right, on the page and not only in the toolbar, also when it was centred before going across: Typst makes it as wide as its words, so the alignment is in the command that places it. |
| 2026-12-31 | 3.1 | Across the Page on a paragraph of some columns takes only that one out of them: before, all the others went back in one column. |
| 2026-12-31 | 5.1, 5.2 | Version 0.2.0. The addresses are those of GitHub and the identifier is `io.github.mantamburini.Scrptor`: `data/install.sh` takes the old menu entry away; settings and safety copies are in a folder with the name of the program and stay there. |
| 2026-12-31 | 5.5 | All the documentation compared with the program: README shorter, pictures made again, one of a folder, changelog by what a person can do. |
| 2026-12-31 | 2.6 | A note asked with a selection that ends in a title over the columns is refused with its message, as with the caret there: before, it was written and not seen on the page. |
| 2026-12-31 | 1.4 | Typing over the only word of a line that starts with a hard space no longer closes the program at the end of the text. |
| 2026-12-31 | 1.4 | The arrows go past a heading with a link or a reference in it in a document with a table of contents: before, Down stopped there for ever, a letter further at each key. |
| 2026-12-31 | 1.6 | Bold on words that have some bold ones among them, right after others written in bold: all of it is bold. Before, the ones that were bold already lost it. |
| 2026-12-31 | 1.6 | Justify leaves alone a paragraph with a box of the document among its words: before, the box went out of the page, because Typst does not take one there. |
| 2026-12-31 | 1.4 | What is typed above the words of a paragraph that starts with a comment goes after the comment: before, an address typed there put the comment on the page. |
| 2026-12-31 | 1.4 | Right and Left between a table, or a formula on its line, and the words after it move at the first press: before, two were needed. |
| 2026-12-31 | 2.7 | A double click, and the format brush, take a reference as one word: before, only its name without the sign, and Left stopped inside of it. |
| 2026-12-31 | 1.4, 3.1 | A deletion from the middle of a paragraph into a quote, columns or a title across the page under it joins what is left to the first words; the other paragraphs stay where they are. Before, the rest of the title was left alone at the top of the page. |
| 2026-12-31 | 2.7 | When all the words of an item, a paragraph or a title with a name are deleted and the caret goes away, its place stays, with a hard space: before, Typst did not find the name of the references, and the page was not made again. |
| 2026-12-31 | 1.4 | Delete always does something: after a caption, at the end of a box and before a comment the caret goes to the words that follow, or the table that follows is selected, and a second press deletes there. Right under a figure or a table, where the caret is seen before the next words, their first letter goes away. Bold words at the end of a quote are joined by the paragraph under it. After the last figure of the text it does nothing: before, it selected the figure. |
| 2026-12-31 | 1.4 | Right under a table, a figure or a line, Right goes past the first letter of the next words at once: the caret was seen there already. |
| 2026-12-31 | 2.7 | A citation is written `@key`, as a person does and as references to figures already were; `#cite(<key>)` stays where a letter follows or a place has the same name. |
| 2026-12-31 | 2.3 | Move Up and Move Down take the table also from an empty cell: before, nothing happened and nothing was said. |
| 2026-12-31 | 2.2 | A paragraph moved up or down through a list leaves its items as close as they were: before, each step left an empty line between two of them, and the whole list became wider. |
| 2026-12-31 | 1.4, 3.1 | Ctrl+End in a document that ends with columns goes to the end of their text: before, it went under them, and an article went on in one column. A click under them still writes there. |
| 2026-12-31 | 1.11 | A word dragged right after a full stop or a comma has a space before it, as between two words. |
| 2026-12-31 | 1.9, 2.3 | With more cells selected the toolbar shows their alignment: before, always the one of the document, also for cells in the centre. |
| 2026-12-31 | 4.1, 4.6 | The first letter after a pause or a move in a long document waited for the complete layout, 0.5 s on 250 pages: a text laid out again without changes made Typst forget the pieces of the pages, and turned the previews off. In a book the same happened at the first letter in each chapter: the previews follow the caret there. |
| 2026-12-31 | 4.1 | After Ctrl+End the pages on screen are drawn before those beside them, and during a layout by the thread of the previews: no third thread is needed. |
| 2026-12-31 | 2.5 | The border of a column carried with the mouse stops at the longest word of the column that gets narrower. |
| 2026-12-31 | 4.6 | A file that was open before and gets another name in the panel stays selected, and its caret and its place in Go to File are kept: before, an error that nobody saw stopped the command halfway. The files that name an image with quotes in its name are listed too. |
| 2026-12-31 | 4.6 | With a folder open, a file taken away by another program is noticed at once: before, going to another file lost its text without a question. Saving makes its folder again too. |
