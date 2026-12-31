# Writing

What the keys do on the page, how to select, move, copy, find and correct.

- [On the page](#on-the-page)
- [Selecting](#selecting)
- [Moving paragraphs](#moving-paragraphs)
- [Copying and pasting](#copying-and-pasting)
- [Find and replace](#find-and-replace)
- [Spelling](#spelling)
- [Right button](#right-button)

## On the page

Click on the page and write. The special characters of Typst (`#`, `*`, `$`...) appear as they are: the editor takes care of writing them correctly in the file.

- **Enter:** new paragraph, aligned like the one before; in a list, new item. On an empty item it goes up one level, and from the first one it ends the list. On an empty line it adds another one, which Backspace takes away. In the middle of a heading it makes two headings; at the start it moves the heading down and leaves an empty line above, of the same style: until something is written in it or it is made Normal, Typst counts it as a heading, with its number and its place in the table of contents.
- **Tab:** a space of 1.25 cm, the distance between the tab stops of Word; **Shift+Tab** or Backspace right after it take it away. With more paragraphs selected it goes at the start of each. In lists and tables Tab has [another](formatting.md#lists) [use](tables-and-images.md#tables).
- **Shift+Enter:** line break in the same paragraph, title or list item.

### Signs of Typst

The signs of Typst work while typing, and only those: the ones of Markdown (`#`, `>`, `**`, `[words](address)`...) stay as they are typed. If a sign was wanted as it is, one Undo brings it back.

- **At the start of a paragraph, with a space after them:** `-` starts a list, `+` or `1.` a numbered list, `=`, `==` and `===` a heading of that level.
- **`*bold*`** and **`_italic_`**: the words take the format when the second sign is typed.
- **`` `code` ``:** code among the words. **Three backticks and Enter:** a [block of code](code.md#code-to-be-read), also with the name of a language after them.
- **`$x^2$`:** a formula, when the second sign is typed; `$ x^2 $`, with the spaces and alone in its paragraph, is a formula on a line of its own. Prices such as $5 stay as they are.

### Headings and empty lines

- **Backspace at the start of a heading or item:** turns it into normal text; an item inside another goes up one level first. If there is an empty line above, that goes away first.

What is inserted on an empty line, such as a table of contents, a table or an image, takes its place, also if the line has the style of a heading.

In the file an empty line is a `~` alone in its paragraph and a tab is `#h(1.25cm)`. Typst has no double spaces: pressing Space more than once has no effect.

### When something does not work

If Typst refuses a piece of code, the page shows **⚠** in its place and the status bar says why, in plain words: a file that is missing, a reference to something that was deleted. What Scrptor does not know how to explain is shown as Typst says it, in English. Everything else can still be read and edited. A double click on the sign opens the code to correct it; Undo goes back to before the error. The PDF can only be made when no sign is left.

## Selecting

With the mouse, by dragging, with a double click on the word or a triple click on the paragraph; if the button stays down after a double or a triple click, the selection goes on word by word or paragraph by paragraph, and near the edges of the window the page scrolls; from the keyboard, with Shift and the arrows. Delete and Backspace remove the selection, new text replaces it.

In the **left margin**, where the pointer is an arrow, a click selects the line beside it, or the row of a table; dragging there selects more lines, two clicks the paragraph and three all the text.

What is made by code, such as the words of `#lorem(100)` or a formula, is selected as a whole: a selection that starts from it or gets to it has all of it, and can go on over the paragraphs around.

The selected text can be **carried** elsewhere: drag it, and the caret shows where it goes; with **Ctrl** held when the button is released, a copy goes there. The **middle button** pastes what is selected, here or in another program.

If the selection spans more cells of a table, the text is deleted and the cells stay; an alignment, a heading, a list or a quote is given to the words of each cell. Rules such as `#set` inside the selection are not deleted.

## Moving paragraphs

**Edit > Paragraph** works on the paragraph with the caret, or on all the selected ones, without selecting the text:

- **Move Up** and **Move Down** (Alt+Up, Alt+Down) take it over the one next to it. An item of a list moves with the ones inside of it, among those of the same level. From inside a table, a figure or a quote, all of it moves.
- **Duplicate** (Ctrl+Shift+D) writes it again below.
- **Join Paragraphs** makes one of the selected ones, and of their lines: a text copied from a PDF often has one for each line. Words divided at the end of a line are whole again.
- **Sort A to Z** and **Sort Z to A** put in order the selected paragraphs or items, the list the caret is in, or the rows of its table by the column of the caret; the first row stays if it is a header.
- **Delete** (Ctrl+Shift+Backspace) takes it away.

## Copying and pasting

What is copied here is pasted in another program with its formats: headings, bold and the like, lists, links, tables, quotes, notes, alignment, sizes, colours. In the same way, what comes from a browser, from Word or from LibreOffice keeps them, written as Typst; its notes are notes here too, and the comments of Word stay out. Fonts, sizes, colours (but not the yellow of marked words) and images of the other program are left out: the text takes the look of the document. A table arrives in a figure, also with merged cells; a block of code keeps its language when the page says it.

**Edit > Paste Without Format** (Ctrl+Shift+V) takes only the words, also of what was copied here. When the other program gives only plain text it is the same: every line is a paragraph, or an item if the caret is in a list; the lines that start with `•` are a list and the cells of a spreadsheet are a table.

Inside bold, a link or a cell, where several paragraphs or a table have no place, what is pasted arrives without format.

## Find and replace

**Edit > Find** opens a bar above the page. The text is looked for while it is typed, starting from the caret; **Enter** goes to the next match and the bar shows which one it is and how many there are. **Aa** tells capitals from small letters, **“ab”** only finds whole words. **Esc** closes the bar and leaves the last match selected.

It finds the text as it is seen on the page: a word half in bold is found, and so is what is shown as [code](code.md#code-to-be-read); the commands of Typst are not. Straight and curly quotes are the same.

**Find Next** (Ctrl+G) and **Find Previous** (Ctrl+Shift+G) also work with the bar closed.

From the keyboard, Alt+C and Alt+W turn on **Match case** and **Whole words only**.

**Edit > Replace** adds the new text. **Replace** changes the selected match and goes to the next one; **Replace All** changes all of them, and a single Undo brings them back. The new text takes the format of the first letter of the old one.

## Spelling

Wrong words are underlined in red; the addresses of web pages and of mail are left out, and so are the words in another alphabet. The **right button** on one of them proposes others to put in its place, or adds the word to the dictionary with **Add to Dictionary**: added words are kept in `~/.local/share/scrptor/words.txt`, one for each line. **Document > Check Spelling** (F7) turns the check off and on.

The language is the one in the [document settings](formatting.md#document-settings). The dictionaries are those of Hunspell: on Arch Linux `sudo pacman -S hunspell-it hunspell-en_us`; the ones that come with Flatpak are used too. Otherwise copy the `.aff` and `.dic` files to `~/.local/share/scrptor/dictionaries`.

Code, formulas, abbreviations in capitals and words with digits are not checked.

## Right button

It opens a menu, also with the **Menu** key or **Shift+F10**, with Cut, Copy, Paste, Paste Without Format, Bold, Italic, Style, Size, Font and Colour, Link, Select All and Edit Code. In a table, on a figure or on a link their commands come right after Paste. If the click is on the selection, the commands apply to it; otherwise the caret moves to the point clicked.

[Back to the manual](index.md)
