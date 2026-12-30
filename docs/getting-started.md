# Getting started

From nothing to a PDF with a cover, a table of contents and a table. It takes about ten minutes, and no knowledge of Typst.

## Install

Build the program as in the [README](../README.md#quick-start). `data/install.sh` adds it to the applications of the current user, with its icon and for `.typ` files; `data/install.sh --remove` takes it away. Without this step GNOME shows a generic icon in place of the one of the program, because it takes it from the applications installed.

For the spelling, install the Hunspell dictionary of your language: on Arch Linux `sudo pacman -S hunspell-en_us` or `hunspell-it`.

## The window

![The window with the outline open](images/window.png)

- At the top the **menus**, with every command, and the **toolbar**, with the most common ones.
- In the middle the **page**, as it will be printed. Click and write.
- On the left, if open, the **outline** (F9); on the right the **code panel** (Ctrl+Shift+K). Their buttons are at the end of the toolbar, before the one of the document settings.
- At the bottom the messages of the program, the page, the number of words and the zoom.

## A first document

1. **Write a heading.** Type `Introduction` and choose **Heading 1** in the list of the toolbar, or press Ctrl+Alt+1. Press Enter: the next paragraph is normal text.
2. **Write some text.** Select a word and press Ctrl+B for bold, Ctrl+I for italic.
3. **Make a list.** Press the button of the bulleted list and write the first item. Enter adds another; Enter on an empty item ends the list.
4. **Save** with Ctrl+S. From here on the editor can also put images next to the document.

## A table

![The squares to choose the size of the table](images/table.png)

1. Go to an empty line and press the button of the tables in the toolbar. Move over the squares and click when the size is right.
2. Write in the cells. **Tab** goes to the next one, and adds a row after the last.
3. **Format > Figure > Caption** adds the caption with the number of the table, and takes the caret there.
4. Click under the table to go on with the text.

The rest is in [Tables and images](manual/tables-and-images.md).

## The contents and the cover

![A cover, followed by the table of contents](images/cover.png)

1. Press **Ctrl+Home**, then Enter: there is an empty line at the top.
2. On that line, **Insert > Contents and Lists > Table of Contents**. It collects the headings by itself.
3. Press **Ctrl+Home** again and write the title. Select it with a triple click, give it a bigger **size** from the toolbar and centre it with Ctrl+E.
4. **Format > Alignment > Middle of the Page** puts it halfway down the page.
5. At the end of the title, **Ctrl+Enter** starts a new page: the contents go there.

## The look of the document

**Document > Document Settings** has paper, margins, font, language, numbers of the headings and of the pages. Each change is seen on the page at once, and a single Undo takes all of them back.

To start from something already set up, use **File > New from Template**.

## The PDF

**File > Export as PDF** (Ctrl+Shift+E). The pages are the ones on the screen.

## Where the document is

In the `.typ` file, and nowhere else. Open it with any text editor, or press Ctrl+Shift+K to see it beside the page:

![The code beside the page](images/code.png)

It can be compiled with `typst compile document.typ`, kept in Git, changed with another program and opened again here.

Next: the [manual](manual/index.md), or the [shortcuts](manual/shortcuts.md).
