# Changelog

## 0.2.1 (31 December 2026)

Repairs. The first is the reason of this version:

- **A text could be lost.** With a folder open, if another program deleted the file in the window when there was nothing left to save, going to another file took the text away without a question. Now the window says so at once, asks before leaving it, and saving writes the file again, also when its folder went away.
- The down arrow no longer stops for ever at a heading with a link in it, when there is a table of contents.
- Bold on words that are bold in part no longer takes it away from some of them.
- Justify no longer hides a box that is among the words of a paragraph.
- An address typed in front of a hidden comment no longer puts the comment on the page.
- Right after a table or a formula on its line moves at the first press.
- A reference is selected and formatted as one word.
- Deleting from a paragraph into a quote or a title across the page joins the words that are left.
- Emptying an item or a title that others refer to no longer stops the page.
- Delete under a figure takes away the first letter that follows; at the end of a caption or of a box it goes on to what follows, and only a second press deletes. Before, nothing happened.
- A citation is written `@key` in the file, as one does by hand.
- Alt+Up and Alt+Down move a table also when the caret is in an empty cell.
- A paragraph moved through a list with Alt+Up and Alt+Down no longer leaves the items far from each other.
- Ctrl+End in an article in columns goes to the end of its text, and what is typed stays in the columns.
- A word dragged after a full stop or a comma has its space.
- With more cells selected the toolbar shows their alignment.
- **Long documents and books.** The first letter after going to another place or to another chapter is seen at once: it took up to half a second. A page far away, as after Ctrl+End, is no longer white while the document is laid out again.
- **Tables.** The border of a column stops at the longest word of the column that gets narrower: words no longer stick out of it.
- **Folders.** A file that was open before keeps its place in the panel, and its caret, when it gets another name.

## 0.2.0 (31 December 2026)

Books in more files, folders, and a long review of what happens at every key.

What is new:

- **Books.** A document with a file for each chapter is written on the pages of the whole book. Save, Undo, search, spelling, references, citations and recovery go through all its files; the panel shows them with their headings, and chapters can be added, moved, renamed and taken away. A PDF can be of the book or of one file. There is a template to start from.
- **Folders.** File > Open Folder shows the files of a folder beside the page: new files, other names, the trash. Go to File finds one by a few letters. The folder comes back as it was left.
- **The menus** are in the order a writer expects, with a new one, Document. Commands that can do nothing where the caret is are grey. In a narrow window they are in one button.
- **Across the Page:** the title of an article over the columns of the document.
- **Paragraphs** are put in alphabetical order, or joined when a text copied from a PDF has one for each line.
- **The left margin:** a click selects the line, two the paragraph, three all the text.
- **Hyphenation** in the Document Settings.
- **Keyboard and screen readers:** everything is reached without a mouse, and the page is read as a text field. More contrast when the system asks for it.
- **Notes copied from Word and LibreOffice** stay notes, and those copied here go out as notes. Images copied in a browser are pasted.
- **Files changed by other programs:** a bar says so, and offers to load them again.

What was repaired:

- **Files.** On a full disk, saving left a file cut in the middle: now it is written whole or not at all. After a crash the recovered text keeps its safety copy until it is saved, and a file changed meanwhile is recognised.
- **Long documents.** Writing in lists, tables, notes and headings is as quick as in plain paragraphs. The memory for 144 pages goes from 3 GB to less than one. Replace All of hundreds of words no longer stops the window.
- **Formats.** They go on after Enter, end where they are taken away, and take in the notes, references and formulas among the words. The code they leave in the file is clean.
- **Enter, Backspace and Delete** at the edges of lists, quotes, columns, tables and headings do what other word processors do, without empty items or lost text.
- **Lists.** A numbered list divided by a paragraph goes on from where it was.
- **Tables.** Rows and columns are added and deleted as many as are selected; a row with a tall merged cell can be deleted.
- **Mouse.** Text can be carried between files, figures land between paragraphs, and clicks beside a title or between columns go where they should.
- **Labels** stay with their words when an alignment, a heading or a table comes near them, and references go on working.
- **Messages.** The common errors of Typst are said in plain words, in English and Italian. Escape closes every window, and in a narrow one nothing important is cut.
- Several ways to close the program by typing: in a file with an error in it, and over the only word of a line that begins with a hard space.

The identifier of the program is now `io.github.mantamburini.Scrptor`: `data/install.sh` takes the old menu entry away, and settings and safety copies stay where they are.

## 0.1.0 (30 December 2026)

First version. On Linux, in English and Italian.

- Writing on the page typeset by Typst, saved as a plain `.typ` file. Code that the editor does not know stays as it is.
- Headings, characters, fonts, colours, lists, quotes, alignment, columns, position on the page.
- Tables with merged cells, images, captions, footnotes, formulas, code, links.
- Table of contents, lists of figures and tables, cross-references, bibliography, outline.
- Document settings, templates, packages of Typst Universe.
- Find and replace, spelling, PDF, printing, copy and paste with formats, recent files, recovery after a crash.

What is known not to work is in [Limitations](docs/limitations.md).
