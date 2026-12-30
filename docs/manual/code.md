# Code

Two things with a similar name: code to be read, such as an example in Python, and the code of Typst that makes the document.

## Code to be read

Code to be read, in any programming language, is shown with letters of the same width and written on the page as it is: every space counts and no sign is special. Formats have no effect in it.

- **Format > More Formats > Code** (Ctrl+Shift+C) makes code of the selected words, and words again of code. Without a selection what is typed next is code, until the same keys, or End.
- **Insert > Code Block** (Ctrl+Alt+K) adds lines of code, or takes the selected paragraphs. **Enter** starts a new line as far in as the one before; after two empty lines at the end it goes back to the text, as the arrow down does. **Tab** and **Shift+Tab** move the line, or all the selected ones, by two spaces.
- With the name of a language the words have their colours: write it after the three backticks that start a block, or add it in the code panel (Ctrl+Shift+K).

## Typst code

![The code panel follows the paragraph with the caret](../images/code.png)

The text *inside* a function, for example in a column or in a table cell, is edited on the page as usual. Formulas, tables, functions and rules written in Typst are shown on the page as they will be printed. A click on them selects them, to delete or move them, and shows their code in the bar at the bottom; a **double click** opens it in the code panel, on the right.

The code has **colours**, and the paragraph being edited has a **grey background**. While you write or move on the page the panel follows the caret, so that its code is always in view; if the caret leaves the piece of code shown, the panel goes on with the whole document.

- The page changes while the code is written. If the code is wrong or not finished, the panel says why and the document stays as it was: incomplete code is not kept when the panel is closed. Until it is right there is a dot before the name of the file, saving says that this code is not saved, and closing the window asks first; moving on the page leaves it in the panel.
- The arrow at the top shows the code around the current one, up to the whole document.
- **Ctrl+Shift+K**, or **View > Edit Code**, opens the panel on the code around the caret; where there is none, on the whole document. Pressed in the panel, the same keys close it; on the page, they go to the panel.
- **Undo** in the panel takes back the last change of the document, wherever it was made.
- The panel can stay open while writing on the page: it is always up to date, and follows the caret.
- **Esc** closes the panel and goes back to the page.

[Back to the manual](index.md)
