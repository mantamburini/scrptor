# Manual

- [Opening and saving](#opening-and-saving)
- [Templates](#templates)
- [Writing](#writing)
- [Selecting](#selecting)
- [Moving paragraphs](#moving-paragraphs)
- [Headings and paragraph styles](#headings-and-paragraph-styles)
- [Document settings](#document-settings)
- [PDF and printing](#pdf-and-printing)
- [Find and replace](#find-and-replace)
- [Lists](#lists)
- [Character formats](#character-formats)
- [Alignment](#alignment)
- [Columns](#columns)
- [Copying and pasting](#copying-and-pasting)
- [Right button](#right-button)
- [Tables](#tables)
- [Images](#images)
- [Notes, page breaks, contents](#notes-page-breaks-contents)
- [References, citations, formulas](#references-citations-formulas)
- [Links](#links)
- [Packages](#packages)
- [Code](#code)
- [Typst code](#typst-code)
- [Spelling](#spelling)
- [Outline, page and words](#outline-page-and-words)
- [Documents in more files](#documents-in-more-files)
- [Language](#language)
- [Shortcuts](#shortcuts)

## Opening and saving

The commands are in the **File** menu and in the toolbar. A file can also be opened from the terminal: `scrptor document.typ`.

The title shows the name of the file and, below it, its folder. A dot before the name means there are unsaved changes. When the window is closed, the editor asks whether to save them. If another program has changed the file in the meantime, it warns before overwriting it.

Every few seconds the changes that are not saved are copied to a private folder (`~/.local/share/scrptor/recovery`). If the program or the computer stops unexpectedly, the next start offers to recover them. The copy never touches the original file, and it is deleted when the document is saved or closed.

## Templates

**File > New from Template** (Ctrl+Shift+T) opens a new document that is already set up: a letter, a report or an article, in the language of the system (Italian and English for now). The window shows the first page of each: a click takes it. The text in it is only an example to write over.

**Typst Universe** in the same list opens the [templates made by others](https://typst.app/universe): theses, articles, curricula, presentations. Search by name or by subject, or choose a category; the arrows and the mouse go from one to the other, and on the right there are the picture of the first page, the author, the licence and the instructions, in the language of who wrote them. **Create Document** makes a new folder with the template in the folder written next to it, the one of the open document or Documents; **Change Folder…** chooses another. The new document opens in its own window.

## Writing

Click on the page and write. The special characters of Typst (`#`, `*`, `$`...) appear as they are: the editor takes care of writing them correctly in the file.

- **Enter:** new paragraph, aligned like the one before; in a list, new item. On an empty item it goes up one level, and from the first one it ends the list. On an empty line it adds another one, which Backspace takes away. In the middle of a heading it makes two headings; at the start it moves the heading down and leaves an empty line above, of the same style: until something is written in it or it is made Normal, Typst counts it as a heading, with its number and its place in the table of contents.
- **Tab:** a space of 1.25 cm, the distance between the tab stops of Word; **Shift+Tab** or Backspace right after it take it away. With more paragraphs selected it goes at the start of each. In lists and tables Tab has [another](#lists) [use](#tables).
- **Shift+Enter:** line break in the same paragraph, title or list item.
The signs of Typst work while typing, and only those: the ones of Markdown (`#`, `>`, `**`, `[words](address)`...) stay as they are typed. If a sign was wanted as it is, one Undo brings it back.

- **At the start of a paragraph, with a space after them:** `-` starts a list, `+` or `1.` a numbered list, `=`, `==` and `===` a heading of that level.
- **`*bold*`** and **`_italic_`**: the words take the format when the second sign is typed.
- **`` `code` ``:** code among the words. **Three backticks and Enter:** a [block of code](#code), also with the name of a language after them.
- **`$x^2$`:** a formula, when the second sign is typed; `$ x^2 $`, with the spaces and alone in its paragraph, is a formula on a line of its own. Prices such as $5 stay as they are.

Other keys:

- **Backspace at the start of a heading or item:** turns it into normal text. If there is an empty line above, that goes away first.

What is inserted on an empty line, such as a table of contents, a table or an image, takes its place, also if the line has the style of a heading.

In the file an empty line is a `~` alone in its paragraph and a tab is `#h(1.25cm)`. Typst has no double spaces: pressing Space more than once has no effect.

### When something does not work

If Typst refuses a piece of code, the page shows **⚠** in its place and the status bar says why. Everything else can still be read and edited. A double click on the sign opens the code to correct it; Undo goes back to before the error. The PDF can only be made when no sign is left.

## Selecting

With the mouse, by dragging, with a double click on the word or a triple click on the paragraph; if the button stays down after a double or a triple click, the selection goes on word by word or paragraph by paragraph, and near the edges of the window the page scrolls; from the keyboard, with Shift and the arrows. Delete and Backspace remove the selection, new text replaces it.

The selected text can be **carried** elsewhere: drag it, and the caret shows where it goes; with **Ctrl** held when the button is released, a copy goes there. The **middle button** pastes what is selected, here or in another program. **Ctrl** with the wheel changes the zoom; the number at the bottom right opens a list of sizes, with **Page Width**, which is also in the **View** menu.

If the selection spans more cells of a table, the text is deleted and the cells stay; an alignment, a heading, a list or a quote is given to the words of each cell. Rules such as `#set` inside the selection are not deleted.

## Moving paragraphs

**Edit > Paragraph** works on the paragraph with the caret, or on all the selected ones, without selecting the text:

- **Move Up** and **Move Down** (Alt+Up, Alt+Down) take it over the one next to it. An item of a list moves with the ones inside of it, among those of the same level. From inside a table, a figure or a quote, all of it moves.
- **Duplicate** (Ctrl+Shift+D) writes it again below.
- **Delete** (Ctrl+Shift+Backspace) takes it away.

## Headings and paragraph styles

The list in the toolbar shows the style of the paragraph with the caret: **Normal**, **Heading 1**, **Heading 2**, **Heading 3**. Choosing another one changes the paragraph, or all the selected ones. The same styles are in **Format > Style** and in the right button menu.

The look of the headings depends on the document: the editor only writes the level (`=`, `==`, `===`). An item of a nested list cannot become a heading.

## Document settings

**File > Document Settings**, or the last button of the toolbar, opens a window with the settings of the whole document, in four pages:

- **Page**: paper, landscape, number of columns, and the margins in centimetres, one for each side;
- **Text**: font, size, language, justified text, space between lines and between paragraphs, indentation of the first line;
- **Headings**: numbers, font, colour; for the lists, the kind of numbers (1., a), I.…) and the signs of the others, level by level;
- **Header**, with the footer and the page numbers: how pages are numbered and where, a line of text at the top and one at the bottom. A footer takes the place of the numbers at the bottom, a header of those at the top: this is how Typst works.

Every change is seen on the page at once. After closing the window, a single Undo cancels all of them.

The language is the one of the document, not of the program: Typst uses it for hyphenation, quotes and automatic titles such as "Table of contents".

*Set by the code of the document* means that the value is written in a way the window cannot show. It stays as it is until another one is chosen.

## PDF and printing

**File > Export as PDF** proposes the name and the folder of the document. **File > Print** opens the print window of the system. Both use the document as it is on the page, even if it is not saved.

## Find and replace

**Edit > Find** opens a bar above the page. The text is looked for while it is typed, starting from the caret; **Enter** goes to the next match and the bar shows which one it is and how many there are. **Aa** tells capitals from small letters, **“ab”** only finds whole words. **Esc** closes the bar and leaves the last match selected.

It finds the text as it is seen on the page: a word half in bold is found, and so is what is shown as [code](#code); the commands of Typst are not. Straight and curly quotes are the same.

**Find Next** (Ctrl+G) and **Find Previous** (Ctrl+Shift+G) also work with the bar closed.

**Edit > Replace** adds the new text. **Replace** changes the selected match and goes to the next one; **Replace All** changes all of them, and a single Undo brings them back. The new text takes the format of the first letter of the old one.

## Lists

The two list buttons, or **Format > Lists > Bulleted List** and **Numbered List**, turn the selected paragraphs into a list. Pressing the button again turns them back into paragraphs; pressing the other one changes the kind of list.

- **Enter** adds an item; on an empty one it goes up one level, or ends the list. After a description (`/ Term: words`) it starts a paragraph.
- **Tab** moves the item, with everything nested in it, one level deeper; **Shift+Tab** moves it back. In **Format > Lists** they are **Move to a Deeper Level** and **Move Back a Level**.
- **Number From…** in the same menu makes a numbered list start from another number, for example to go on with the one above after some text.

Typst only allows an item to go deeper if there is another item above it at the same level.

## Character formats

Bold, italic, underline and strikethrough are in the toolbar; superscript, subscript, **Highlight** (Ctrl+Shift+H) and **Small Capitals** in **Format > More Formats**. They can be combined.

What is typed right after formatted words has their format. **End** and **Ctrl+End** take the caret out of it, and so does the same command given again, such as Ctrl+I. If the whole paragraph has the format, it goes on also after End.

They act on the selection. Without a selection they act on the word with the caret or, outside of a word, on what is typed next.

The number in the toolbar is the **size** of the characters: write another one and press Enter, or choose it from the arrow next to it. It is also in **Format > Size** and in the menu of the right button.

**Format > Font and Colour** (Ctrl+D) gives another font, size or colour in a single window. To change the whole document use the [document settings](#document-settings) instead.

**Format > More Formats > Change Case** (Shift+F3) goes from small letters to a capital for each word, then to all capitals, then back.

**Copy Format** (Ctrl+Alt+Shift+C) takes the format of the word with the caret, or of the start of the selection: bold and the like, font, size, colour. **Paste Format** (Ctrl+Alt+Shift+V) gives it to other words, in place of theirs, as many times as needed.

**Format > Clear Formatting** removes all of them from the selection or from the word.

## Alignment

The four buttons in the bar, or **Format > Alignment > Align Left** (Ctrl+L), **Centre** (Ctrl+E), **Align Right** (Ctrl+R) and **Justify** (Ctrl+J), align the paragraph, or the selected ones, to the left, centre, right or on both sides. New paragraphs keep the alignment until another one is chosen. To justify the whole document use **File > Document Settings**: then **Align Left** is for the paragraphs that must not be. Headings are not justified one by one.

### Position on the page

**Format > Alignment** also puts the paragraph, or the selected ones, at the **Top of the Page**, in the **Middle of the Page** or at the **Bottom of the Page**: of what is left of it, if there is something above. The button with lines between two edges, next to those of the alignment, does the same. It goes together with the alignment. For a cover: write the title and the author, put the title in the middle and the author at the bottom, centre them, and add a page break after them. What comes later on the same page follows the last one that was moved. Tables, quotes and boxes have no position of their own.

## Columns

- **For the document:** **File > Document Setup**, under Page. Page breaks and notes work as usual.
- **For some paragraphs:** select them and choose **Two**, **Three** or **Four** in **Format > Columns**; **One** brings them back to the width of the page.
- **Column Break** goes on in the next column. Typst fills the first column to the end of the page before it starts the second: in a short text put a break where the second has to start, and what comes after follows right under the columns.

## Copying and pasting

What is copied here is pasted in another program with its formats: headings, bold and the like, lists, links, tables, quotes. In the same way, what comes from a browser, from Word or from LibreOffice keeps them, written as Typst. Fonts, sizes, colours and images of the other program are left out: the text takes the look of the document. A table arrives in a figure, with its merged cells divided.

**Edit > Paste Without Format** (Ctrl+Shift+V) takes only the words, also of what was copied here. When the other program gives only plain text it is the same: every line is a paragraph, the lines that start with `•` are a list and the cells of a spreadsheet are a table.

Inside bold, a link or a cell, where several paragraphs or a table have no place, what is pasted arrives without format.

## Right button

It opens a menu, also with the **Menu** key or **Shift+F10**, with Cut, Copy, Paste, Paste Without Format, Bold, Italic, Style, Size, Font and Colour, Link and Select All. On a link, in a table or on a figure it also has their commands. If the click is on the selection, the commands apply to it; otherwise the caret moves to the point clicked.

## Tables

The **button of the tables** in the toolbar opens some squares: the pointer, or the arrow keys, choose columns and rows, a click or Enter inserts the table, with a **header row** if it is asked for. **Insert > Table** (Ctrl+Alt+T), or **More Options** under the squares, asks for the number of rows and columns. The table is as wide as the text and the columns are all the same. It is put **in a figure**, unless the switch is turned off: a figure has a number and a caption, can be referred to and is in the [list of tables](#notes-page-breaks-contents). A header row is repeated at the top of every page the table goes to.

- **Tab** and **Shift+Tab** move between the cells; Tab in the last one adds a row. The left and right arrows go from cell to cell and out of the table.
- To write under a table that ends the document, click under it or press **Ctrl+End**. The text is a paragraph of its own: its style does not change the table.
- The **Table** menu, also under the right button, works on the row and the column of the caret: **Insert Row Above**, **Insert Row Below**, **Insert Column to the Left**, **Insert Column to the Right**, **Delete Row**, **Delete Column**, **Delete Table**.
- A selection that starts out of a table and ends inside has the whole table. One that goes from a cell to another is a **rectangle** of whole cells. Formats, alignment, Delete and what is typed work on all of them; cut and copied, they are pasted cell by cell from the one with the caret on. The cells of a spreadsheet or of a web page do the same, and rows and columns are added if there is no room. Out of a table they make a new one.
- **Merge Cells** makes one cell of the selected ones, with the words of all of them; **Split Cell** divides it again. The cells of the header are merged only among themselves.
- **Column Width…** gives the column, or the selected ones, a share of the space left, the width of its words or a fixed one. **Align Column** puts its words to the **Left**, at the **Centre** or to the **Right**: useful for numbers.
- With the **mouse**, the line at the right of a column is dragged to make the column wider or narrower; a double click on it makes the column as wide as its words. The table must have its vertical lines.
- **First Row as Header** makes the first row a header (`table.header`), which Typst repeats at the top of every page, or makes it a row like the others again. The window that creates a table has the same choice, **Header row**.
- **Lines** draws **All** of them, **Only Between Rows**, as in many books, or **None**. **Cell Colour** colours the selected cells, or the one with the caret: **Grey**, **Yellow**, **Green**, **Blue** and **Red** are light ones, **Other…** is any colour, and **None** takes it away.
- A cell holds any text: formats, lists, more paragraphs, images.

### Figures

**Format > Figure**, also in the **Table** menu and under the right button, works on the table with the caret and on the image just clicked.

- **Caption** moves to the caption, to write it on the page; if there is none it is added, and a table or an image that was not in a figure is put in one. **Enter** at the end of the caption goes on under the figure.
- **Position on the Page** is where the figure goes: **Here in the Text**, where it is written; **Top of the Page** or **Bottom of the Page**; **Automatic, Top or Bottom**, whichever is closer. Outside of the text a figure must fit in one page.
- **Take Out of the Figure** leaves the table or the image alone, without caption, number and label.

Typst does not divide a figure between two pages. With the first table in a figure the editor adds a rule at the top of the document that lets tables go on: `#show figure.where(kind: table): set block(breakable: true)`.

The menu works in the same way on tables written by hand, also with lines, merged cells or as a `#grid`: a merged cell gets larger or smaller with the rows and columns it goes over, and the widths and alignments of the columns follow. The row where a cell merged over more rows starts cannot be deleted. The code panel is needed for the tables filled by code or with cells in a place of their own (`x:`, `y:`).

## Images

**Insert > Image** (Ctrl+Alt+I) asks for a file, a caption and a width. An image can also be dropped on the page from the file manager, or pasted from the clipboard, for example a screenshot.

Typst only reads images in the folder of the document: those that are elsewhere are copied to an `images` folder next to it, and the document must have been saved once. Existing files are never overwritten.

A click selects an image, which gets a blue frame: Delete takes it away with its caption, cut and paste move it. The four small squares at its corners change its **width** when they are dragged; a **double click** asks for it as a number. The caption is edited on the page like any other text; the number is added by Typst.

## Notes, page breaks, contents

All in the **Insert** menu.

- **Footnote** (Ctrl+Alt+F) adds the number at the caret and moves to the bottom of the page, where the note is written. **Esc**, the same command or the right arrow at the end of the note goes back to the text. An empty note is removed.
- **Horizontal Line** draws a line as wide as the text.
- **Special Characters** (Ctrl+Alt+S) opens a window with the signs that are not on the keyboard: a click writes one. **Non-Breaking Space** (Ctrl+Shift+Space) keeps two words on the same line, as in 10 km.
- **Page Break** (Ctrl+Enter) starts a new page. In a table, a quote or another block, which Typst does not divide by hand, it goes after it; in columns it is not possible. At the start of a heading or of a list it goes before it: Ctrl+Enter on the title of the first page leaves an empty page for the cover.
- **Table of Contents** adds the list of the headings, always up to date. A click on an entry goes to its heading, which is changed there.
- **List of Tables** and **List of Figures** do the same for tables and images in a [figure](#figures) with a caption. Their title is in the language of the document, if the editor has it, otherwise in English.

**Format > Block Quote** (Ctrl+Shift+Q) turns the selected paragraphs into a quote and back; who said it, if the file has it, goes in a paragraph under the words. Enter on an empty paragraph at the end of the quote goes on after it.

To delete a note, a formula or anything made by code, press Backspace or Delete next to it: the first time it is selected, the second it is deleted. A page break goes away at once.

## References, citations, formulas

- **Insert > Cross-Reference** (Ctrl+Alt+R) lists headings, figures and tables: type part of the text and press Enter. Figures and tables are referred to by number, always up to date. Headings too, if they are numbered; otherwise by a link with their text, which does not follow later changes of the heading.
- **Insert > Citation** (Ctrl+Alt+C) lists the entries of the bibliography by title, author, year and key. The first time it asks for the file, BibLaTeX (`.bib`) or Hayagriva (`.yml`), and adds the bibliography at the end of the document.
- **Insert > Formula** (Ctrl+Alt+M), or **Formula on Its Own Line**, adds a formula and opens it in the code panel: the page shows it while it is written. The buttons above the code add fractions, roots, sums, Greek letters and more. Formulas follow the [syntax of Typst](https://typst.app/docs/reference/math/). **Enter** or **Esc** goes back to the text, right after the formula, and **Shift+Enter** starts a new line in the code; a double click on a formula opens it again.

## Links

**Insert > Link** (Ctrl+K) makes a link of the selected text; without a selection it asks for the text too. On an existing link it changes the address or removes the link and leaves the text. `https://` and `mailto:` are added if missing. An address written in the text is a link by itself; when a note or a format follows it with no space, the file has it as `#link("address")`.

**Insert > Remove Link** leaves only the text.

**Ctrl+click**, or **Insert > Open Link**, opens the link. Typst does not colour links: they look like the text around them.

What is typed right after inserting a link is not part of it.

## Packages

**Insert > Package from Typst Universe** searches the [packages](https://typst.app/universe) that add something to Typst: diagrams, coloured boxes, icons, glossaries. The window is the same as the one of the [templates](#templates).

- **Add to Document**, or Enter, writes at the start of the document the line that imports the package, as its author does it. What it offers is then written as [code](#typst-code).
- **Insert This Example**, under an example in the instructions, adds it at the caret too: it is the quickest way to start. A double click on it opens its code. One Undo takes away everything.

The list is downloaded the first time and then once a day; the instructions come from GitHub, where the packages are published. A package is downloaded when it is added, and then it works without the internet.

## Code

Code to be read, in any programming language, is shown with letters of the same width and written on the page as it is: every space counts and no sign is special. Formats have no effect in it.

- **Format > More Formats > Code** (Ctrl+Shift+C) makes code of the selected words, and words again of code. Without a selection what is typed next is code, until the same keys, or End.
- **Insert > Code Block** (Ctrl+Alt+K) adds lines of code, or takes the selected paragraphs. **Enter** starts a new line as far in as the one before; after two empty lines at the end it goes back to the text, as the arrow down does. **Tab** and **Shift+Tab** move the line, or all the selected ones, by two spaces.
- With the name of a language the words have their colours: write it after the three backticks that start a block, or add it in the code panel (Ctrl+Shift+K).

## Typst code

The text *inside* a function, for example in a column or in a table cell, is edited on the page as usual. Formulas, tables, functions and rules written in Typst are shown on the page as they will be printed. A click on them selects them, to delete or move them, and shows their code in the bar at the bottom; a **double click** opens it in the code panel, on the right.

The code has **colours**, and the paragraph being edited has a **grey background**. While you write or move on the page the panel follows the caret, so that its code is always in view; if the caret leaves the piece of code shown, the panel goes on with the whole document.

- The page changes while the code is written. If the code is wrong or not finished, the panel says why and the document stays as it was: incomplete code is not kept when the panel is closed.
- The arrow at the top shows the code around the current one, up to the whole document.
- **Ctrl+Shift+K**, or **View > Edit Code**, opens the panel on the code around the caret; where there is none, on the whole document. The same keys close it.
- **Undo** in the panel takes back the last change of the document, wherever it was made.
- The panel can stay open while writing on the page: it is always up to date, and follows the caret.
- **Esc** closes the panel and goes back to the page.

## Spelling

Wrong words are underlined in red; the addresses of web pages and of mail are left out, and so are the words in another alphabet. The **right button** on one of them proposes others to put in its place, or adds the word to the dictionary with **Add to Dictionary**: added words are kept in `~/.local/share/scrptor/words.txt`, one for each line. **View > Check Spelling** (F7) turns the check off and on.

The language is the one in the [document settings](#document-settings). The dictionaries are those of Hunspell: on Arch Linux `sudo pacman -S hunspell-it hunspell-en_us`; the ones that come with Flatpak are used too. Otherwise copy the `.aff` and `.dic` files to `~/.local/share/scrptor/dictionaries`.

Code, formulas, abbreviations in capitals and words with digits are not checked.

## Outline, page and words

**View > Document Outline** (F9), or its button in the bar, opens a panel with the headings: a click leads to one, and the current one is marked.

A heading **dragged** to another place of the panel takes there its whole **section**: the text under it and the smaller headings. The right button on a heading has the same commands as **Edit > Section**, which work on the section with the caret: **Move Up** and **Move Down** (Alt+Page Up and Page Down) exchange it with the one beside it in the same chapter, **One Level Deeper** and **One Level Back** (Alt+Shift+Right and Left) change its headings and those inside of it.

**View > Full Screen** (F11) leaves only the page: the bars come back when the pointer goes to the top, and Esc or F11 end it. **View > Typewriter Scrolling** keeps the line that is being written in the middle of the window.

At the bottom right there are the page and the number of words, of the document or of the selection. Code and formulas do not count.

## Documents in more files

The text of a file added with `#include` is shown on the page, but is changed in its own window: a **double click** on it opens the file. Once that is saved, going back to the first window shows the changes.

## Language

The interface follows the language of the system: English or, for now, Italian. New documents are set to the language of the system too, which matters for hyphenation and quotation marks.

## Shortcuts

| Keys | Effect |
| --- | --- |
| Ctrl+N, Ctrl+O | new, open |
| Ctrl+S, Ctrl+Shift+S | save, save as |
| Ctrl+W | close |
| Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y | undo, redo |
| Ctrl+X, Ctrl+C, Ctrl+V | cut, copy, paste |
| Ctrl+Shift+V | paste without format |
| Home, End | start and end of the line, or of the line in a cell or a column |
| Ctrl+A | select all |
| Alt+Up, Alt+Down | move the paragraph up or down |
| Ctrl+Shift+D | duplicate the paragraph |
| Ctrl+Shift+Backspace | delete the paragraph |
| Ctrl+B, Ctrl+I, Ctrl+U | bold, italic, underline |
| Ctrl+., Ctrl+, | superscript, subscript |
| Ctrl+Alt+Shift+C, Ctrl+Alt+Shift+V | copy the format, give it to other words |
| Ctrl+\\ | clear formatting |
| Ctrl+Alt+1, 2, 3 | heading 1, 2, 3 |
| Ctrl+F, Ctrl+H | find, replace |
| Ctrl+G, Ctrl+Shift+G | next match, previous match |
| Ctrl+Alt+T | table |
| Tab, Shift+Tab in a table | next cell, previous cell |
| Ctrl+Alt+I | image |
| Ctrl+Alt+F | footnote, and back to the text |
| Ctrl+Enter | page break |
| Ctrl+Shift+Q | block quote |
| Ctrl+Alt+R | cross-reference |
| Ctrl+Alt+C | citation |
| Ctrl+Alt+M | formula |
| Ctrl+Shift+H | highlight |
| Shift+F3 | small letters, a capital for each word, all capitals |
| Ctrl+Shift+Space | non-breaking space |
| Ctrl+Alt+S | special characters |
| Ctrl+Shift+C, Ctrl+Alt+K | code, block of code |
| Ctrl+Shift+T | new from template |
| F7 | check spelling |
| F9 | document outline |
| Alt+Page Up, Page Down | section up, down |
| Alt+Shift+Right, Left | section one level deeper, back |
| F11 | full screen |
| Ctrl+D | font, size and colour |
| Ctrl+L, Ctrl+E, Ctrl+R, Ctrl+J | align left, centre, right, justify |
| Menu, Shift+F10 | menu of the right button |
| Ctrl+K | link |
| Ctrl+Shift+K | code panel |
| Ctrl+Shift+E, Ctrl+P | export as PDF, print |
| Ctrl+Shift+P | document settings |
| Ctrl+Alt+0 | normal text |
| Ctrl+Shift+L, Ctrl+Shift+N | bulleted list, numbered list |
| Tab, Shift+Tab in the text | add a tab, take it away |
| Tab, Shift+Tab in a list | list item one level deeper, one level back |
| Ctrl+Left, Ctrl+Right | previous or next word |
| Ctrl+Up, Ctrl+Down | start of the paragraph, next paragraph |
| Ctrl+Backspace, Ctrl+Delete | delete the word before or after |
| Page Up, Page Down | as much as is seen in the window |
| Ctrl+Home, Ctrl+End | start or end of the document |
| Ctrl++, Ctrl+-, Ctrl+0 | zoom in, zoom out, actual size (also at the bottom right) |
