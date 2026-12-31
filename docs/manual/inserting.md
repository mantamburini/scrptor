# Notes, contents, references, formulas

What is in the **Insert** menu, apart from tables and images.

- [Notes, page breaks, contents](#notes-page-breaks-contents)
- [References, citations, formulas](#references-citations-formulas)
- [Links](#links)
- [Packages](#packages)

## Notes, page breaks, contents

All in the **Insert** menu.

- **Footnote** (Ctrl+Alt+F) adds the number at the caret and moves to the bottom of the page, where the note is written. **Esc**, the same command or the right arrow at the end of the note goes back to the text. An empty note is removed.
- **Horizontal Line** draws a line as wide as the text.
- **Special Characters** (Ctrl+Alt+S) opens a window with the signs that are not on the keyboard: a click writes one. **Non-Breaking Space** (Ctrl+Shift+Space) keeps two words on the same line, as in 10 km.
- **Page Break** (Ctrl+Enter) starts a new page. In a table, a quote or another block, which Typst does not divide by hand, it goes after it; in columns it is not possible. At the start of a heading or of a list it goes before it: Ctrl+Enter on the title of the first page leaves an empty page for the cover.
- **Contents and Lists > Table of Contents** adds the list of the headings, always up to date. A click on an entry goes to its heading, which is changed there.
- **List of Tables** and **List of Figures**, in the same place, do the same for tables and images in a [figure](tables-and-images.md#figures) with a caption. Their title is in the language of the document, if the editor has it, otherwise in English.

**Format > Block Quote** (Ctrl+Shift+Q) turns the selected paragraphs into a quote and back; who said it, if the file has it, goes in a paragraph under the words. Enter on an empty paragraph at the end of the quote goes on after it.

To delete a note, a formula or anything made by code, press Backspace or Delete next to it: the first time it is selected, the second it is deleted. A page or column break goes away at once. Nothing joins a caption or a box: Delete at the end of its words takes the caret to the words that follow, and only a second press deletes them.

## References, citations, formulas

- **Insert > Cross-Reference** (Ctrl+Alt+R) lists headings, figures and tables: type part of the text and press Enter. Figures and tables are referred to by number, always up to date. Headings too, if they are numbered; otherwise by a link with their text, which does not follow later changes of the heading.
- **Insert > Citation** (Ctrl+Alt+C) lists the entries of the bibliography by title, author, year and key. The first time it asks for the file, BibLaTeX (`.bib`) or Hayagriva (`.yml`), and adds the bibliography at the end of the document. The file is kept next to the document, which must have been saved once: if it was not, the program asks to do it.
- **Insert > Formula** (Ctrl+Alt+M), or **Formula on Its Own Line**, adds a formula and opens it in the code panel: the page shows it while it is written. The buttons above the code add fractions, roots, sums, Greek letters and more. Formulas follow the [syntax of Typst](https://typst.app/docs/reference/math/). **Enter** or **Esc** goes back to the text, right after the formula, and **Shift+Enter** starts a new line in the code; a double click on a formula opens it again.

![A formula and the panel where it is written](../images/formula.png)

## Links

**Insert > Link** (Ctrl+K) makes a link of the selected text: the window shows it, and only the address is missing. Without a selection it asks for the text too. The text can be changed there. On an existing link it changes the address or removes the link and leaves the text. `https://` and `mailto:` are added if missing. An address written in the text is a link by itself; when a note or a format follows it with no space, the file has it as `#link("address")`.

**Format > Link > Remove Link** leaves only the text, of all the links in the selection if there is one.

**Ctrl+click**, or **Format > Link > Open Link**, opens the link. Web pages and mail open at once; for any other address, such as a file, the program shows it and asks first, because the document can come from someone else. Typst does not colour links: they look like the text around them.

What is typed right after inserting a link is not part of it.

## Packages

**Insert > Package from Typst Universe** searches the [packages](https://typst.app/universe) that add something to Typst: diagrams, coloured boxes, icons, glossaries. The window is the same as the one of the [templates](files.md#templates).

- **Add to Document**, or Enter, writes at the start of the document the line that imports the package, as its author does it. What it offers is then written as [code](code.md#typst-code).
- **Insert This Example**, under an example in the instructions, adds it at the caret too: it is the quickest way to start. A double click on it opens its code. One Undo takes away everything.

The list is downloaded the first time and then once a day; the instructions come from GitHub, where the packages are published. A package is downloaded when it is added, and then it works without the internet.

[Back to the manual](index.md)
