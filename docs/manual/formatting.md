# Look of the text and of the page

Styles, characters, lists and alignment, for some paragraphs or for the whole document.

- [Headings and paragraph styles](#headings-and-paragraph-styles)
- [Character formats](#character-formats)
- [Lists](#lists)
- [Alignment](#alignment)
- [Columns](#columns)
- [Document settings](#document-settings)

## Headings and paragraph styles

The list in the toolbar shows the style of the paragraph with the caret: **Normal**, **Heading 1**, **Heading 2**, **Heading 3**. Choosing another one changes the paragraph, or all the selected ones. The same styles are in **Format > Style** and in the right button menu. With paragraphs of more styles selected the list is blank, as the box of the size is with words of more sizes.

The look of the headings depends on the document: the editor only writes the level (`=`, `==`, `===`). An item of a nested list cannot become a heading.

## Character formats

Bold, italic, underline and strikethrough are in the toolbar; superscript, subscript, **Highlight** (Ctrl+Shift+H) and **Small Capitals** in **Format > More Formats**. They can be combined.

What is typed right after formatted words has their format, also in the next paragraph after Enter; after a heading there is normal text. **End** and **Ctrl+End** take the caret out of it, and so does the same command given again, such as Ctrl+I. If the whole paragraph has the format, it goes on also after End.

They act on the selection, with the references, formulas and links in it and the words of its tables and captions; the text of a note keeps its own look. Without a selection they act on the word the caret is in the middle of or, at its end and elsewhere, on what is typed next.

The number in the toolbar is the **size** of the characters: write another one and press Enter, or choose it from the arrow next to it. It is also in **Format > Size** and in the menu of the right button.

**Format > Font and Colour** (Ctrl+D) gives another font, size or colour in a single window. To change the whole document use the [document settings](#document-settings) instead.

**Format > More Formats > Change Case** (Shift+F3) goes from small letters to a capital for each word, then to all capitals, then back.

**Copy Format** (Ctrl+Alt+Shift+C) takes the format of the word with the caret, or of the start of the selection: bold and the like, font, size, colour. **Paste Format** (Ctrl+Alt+Shift+V) gives it to other words, in place of theirs, as many times as needed.

**Format > Clear Formatting** removes all of them, with font, size and colour, from the selection or from the word the caret is in; the words around keep theirs. At the end of a word what is typed next is normal text.

## Lists

The two list buttons, or **Format > Lists > Bulleted List** and **Numbered List**, turn the selected paragraphs into a list. Pressing the button again turns them back into paragraphs; pressing the other one changes the kind of list.

- **Enter** adds an item; on an empty one it goes up one level, or ends the list. After a description (`/ Term: words`) it starts a paragraph.
- **Tab** moves the item, with everything nested in it, one level deeper; **Shift+Tab** moves it back. In **Format > Lists** they are **Move to a Deeper Level** and **Move Back a Level**.
- **Number From…** in the same menu makes a numbered list start from another number, for example to go on with the one above after some text. A list that is divided, by a paragraph or by an item without a number, goes on from where it was: **Number From…** starts it again from 1.

Typst only allows an item to go deeper if there is another item above it at the same level.

## Alignment

The four buttons in the bar, or **Format > Alignment > Align Left** (Ctrl+L), **Centre** (Ctrl+E), **Align Right** (Ctrl+R) and **Justify** (Ctrl+J), align the paragraph, or the selected ones, to the left, centre, right or on both sides. New paragraphs keep the alignment until another one is chosen. To justify the whole document use **Document > Document Settings**: then **Align Left** is for the paragraphs that must not be. Headings are not justified one by one.

### Position on the page

**Format > Alignment** also puts the paragraph, or the selected ones, at the **Top of the Page**, in the **Middle of the Page** or at the **Bottom of the Page**: of what is left of it, if there is something above. The button with lines between two edges, next to those of the alignment, does the same. It goes together with the alignment. For a cover: write the title and the author, put the title in the middle and the author at the bottom, centre them, and add a page break after them. What comes later on the same page follows the last one that was moved. Lists, tables, quotes and boxes have no position of their own.

## Columns

- **For the document:** **Document > Document Settings**, under Page. Page breaks and notes work as usual.
- **For some paragraphs:** select them and choose **Two**, **Three** or **Four** in **Format > Columns**; **One** brings them back to the width of the page. When the document ends with them, **Ctrl+End** goes to the end of the last column and what is typed goes on there; to write under the columns, click under them.
- **A title over the columns:** in a document of two or more columns, **Across the Page** gives the selected paragraphs the whole width, as the title and the authors of an article. Typst puts them at the top of the page they are on. From paragraphs that are in columns of their own it takes them out, before the columns. They can be centred or put at the right all together. **One** takes them back in the columns; Enter on an empty line at their end goes on in the columns.
- **Column Break**, also in the **Insert** menu, goes on in the next column. Typst fills the first column to the end of the page before it starts the second: in a short text put a break where the second has to start, and what comes after follows right under the columns.

## Document settings

![The window with the settings of the document](../images/settings.png)

**Document > Document Settings**, or the last button of the toolbar, opens a window with the settings of the whole document, in four pages:

- **Page**: paper, landscape, number of columns, and the margins in centimetres, one for each side;
- **Text**: font, size, language, justified text, hyphenation (in justified text only, always or never), space between lines and between paragraphs, indentation of the first line;
- **Headings**: numbers, font, colour; for the lists, the kind of numbers (1., a), I.…) and the signs of the others, level by level;
- **Header**, with the footer and the page numbers: how pages are numbered and where, a line of text at the top and one at the bottom. A footer takes the place of the numbers at the bottom, a header of those at the top: this is how Typst works.

Every change is seen on the page at once. After closing the window, a single Undo cancels all of them.

The language is the one of the document, not of the program: Typst uses it for hyphenation, quotes and automatic titles such as "Table of contents".

*Set by the code of the document* means that the value is written in a way the window cannot show. It stays as it is until another one is chosen.

[Back to the manual](index.md)
