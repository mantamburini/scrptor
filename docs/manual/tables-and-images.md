# Tables and images

Tables and images, in a figure with number and caption or alone.

## Tables

![The squares under the button of the tables](../images/table.png)

The **button of the tables** in the toolbar opens some squares: the pointer, or the arrow keys, choose columns and rows, a click or Enter inserts the table, with a **header row** if it is asked for. **Insert > Table** (Ctrl+Alt+T), or **More Options** under the squares, asks for the number of rows and columns. The table is as wide as the text and the columns are all the same. It is put **in a figure**, unless the switch is turned off: a figure has a number and a caption, can be referred to and is in the [list of tables](inserting.md#notes-page-breaks-contents). A header row is repeated at the top of every page the table goes to.

- **Tab** and **Shift+Tab** move between the cells; Tab in the last one adds a row. The left and right arrows go from cell to cell and out of the table.
- To write above a table that starts the document, press **Ctrl+Home**: what is typed is a paragraph of its own. It is the same with a table of contents or an image.
- To write under a table that ends the document, click under it or press **Ctrl+End**. The text is a paragraph of its own: its style does not change the table.
- The **Table** menu, also under the right button, works on the row and the column of the caret: **Insert Row Above**, **Insert Row Below**, **Insert Column to the Left**, **Insert Column to the Right**, **Delete Row**, **Delete Column**, **Delete Table**. With more cells selected, as many rows or columns are added or deleted.
- A selection that starts out of a table and ends inside has the whole table. One that goes from a cell to another is a **rectangle** of whole cells. Formats, alignment, Delete and what is typed work on all of them; cut and copied, they are pasted cell by cell from the one with the caret on. The cells of a spreadsheet or of a web page do the same, and rows and columns are added if there is no room. Out of a table they make a new one.
- **Merge Cells** makes one cell of the selected ones, with the words of all of them; **Split Cell** divides it again. The cells of the header are merged only among themselves.
- **Column Width…** gives the column, or the selected ones, a share of the space left, the width of its words or a fixed one. **Align Column** puts its words to the **Left**, at the **Centre** or to the **Right**: useful for numbers.
- With the **mouse**, the line at the right of a column is dragged to make the column wider or narrower; it stops when the column that gets narrower is as wide as its longest word; a double click on it makes the column as wide as its words. The table must have its vertical lines.
- **First Row as Header** makes the first row a header (`table.header`), which Typst repeats at the top of every page, or makes it a row like the others again. The window that creates a table has the same choice, **Header row**.
- **Lines** draws **All** of them, **Only Between Rows**, as in many books, or **None**. **Cell Colour** colours the selected cells, or the one with the caret: **Grey**, **Yellow**, **Green**, **Blue** and **Red** are light ones, **Other…** is any colour, and **None** takes it away.
- A cell holds any text: formats, lists, more paragraphs, images.

### Figures

**Format > Figure**, also under the right button, works on the table with the caret and on the image just clicked.

- **Caption** moves to the caption, to write it on the page; if there is none it is added, and a table or an image that was not in a figure is put in one. **Enter** at the end of the caption goes on under the figure.
- **Position on the Page** is where the figure goes: **Here in the Text**, where it is written; **Top of the Page** or **Bottom of the Page**; **Automatic, Top or Bottom**, whichever is closer. Outside of the text a figure must fit in one page.
- **Take Out of the Figure** leaves the table or the image alone, without caption, number and label.

Typst does not divide a figure between two pages. With the first table in a figure the editor adds a rule at the top of the document that lets tables go on: `#show figure.where(kind: table): set block(breakable: true)`.

The menu works in the same way on tables written by hand, also with lines, merged cells or as a `#grid`: a merged cell gets larger or smaller with the rows and columns it goes over, and the widths and alignments of the columns follow. When the row where a tall cell starts is deleted, the cell goes on in the row below. The code panel is needed for the tables filled by code or with cells in a place of their own (`x:`, `y:`).

## Images

**Insert > Image** (Ctrl+Alt+I) asks for a file, a caption and a width. An image can also be dropped on the page from the file manager, or pasted from the clipboard, for example a screenshot.

Typst only reads images in the folder of the document: those that are elsewhere are copied to an `images` folder next to it, and the document must have been saved once. In a book those in the folder of the main file are used where they are, also from a chapter. Existing files are never overwritten.

A click selects an image, which gets a blue frame: Delete takes it away with its caption, cut and paste move it. The four small squares at its corners change its **width** when they are dragged; a **double click** asks for it as a number, as **Insert > Image** does for an image that is selected, also with Shift and the arrows. The caption is edited on the page like any other text; the number is added by Typst.

[Back to the manual](index.md)
