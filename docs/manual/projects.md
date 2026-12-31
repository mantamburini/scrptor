# Books and projects

A long document can be in more files: a main one, with the settings, the cover and the table of contents, and one for each chapter. The main file brings in the others with lines such as `#include "chapters/01-river.typ"`. Scrptor shows the whole book and writes each change in the file it belongs to.

- [A folder in the window](#a-folder-in-the-window)
- [Opening](#opening)
- [Writing](#writing)
- [Files and chapters](#files-and-chapters)
- [Saving](#saving)
- [Find and replace](#find-and-replace)
- [References and citations](#references-and-citations)
- [Settings](#settings)
- [PDF](#pdf)

## A folder in the window

**File > Open Folder** (Ctrl+Shift+O), or `scrptor FOLDER` from the terminal, puts the files of a folder beside the page.

![A folder with a book: its files over the outline, and a chapter on the page](../images/folder.png)

The panel (F9) then has two parts, **Files** over **Outline**; the line between them can be moved, and a click on the name of one folds it.

The first time the main text of the folder opens, if it is clear which it is: `main.typ`, the only text, or the only one that brings in others. If the document in the window is of that folder already, it stays. The next time the folder comes back as it was left: the last file, the place of the caret, the folders that were open in the panel. **File > Open Recent** has the folders too, with a `/` after the name. **File > Close Folder** goes on with the document alone. Files opened in other ways do not change the folder. Nothing of Scrptor is written in it.

In the tree the folders come first, then the files, with 2 before 10. Hidden files are not there, nor the PDF made from a text beside it, nor folders that programs make for themselves. The file with the caret is in another colour, the main file of the book has a star, and a dot marks the files with changes that are not saved. What other programs add, rename or take away appears by itself.

A click, or **Enter**, opens a text in this window, inside its book if it has one, with the caret where it was; if something else is not saved, the window asks first. Images, bibliographies and the rest open with their own program. An image can be dragged to the page.

| Command of the right button | Key in the tree | What it does |
| --- | --- | --- |
| **New File**, **New Folder** | | in the folder that is selected, or beside the file; without an extension it is a `.typ` |
| **Rename** | F2 | the name is written in its place: Enter gives it, Esc leaves the old one |
| **Move to Trash** | Delete | asks, and uses the trash of the system: nothing is deleted |
| **Copy Path**, **Show in Files** | | the whole path, the folder in the file manager |

A text with another name is changed also in the `#include` of its book, open or not. An image, a bibliography or a folder is renamed only on disk: if some text still has the old name, the bar at the bottom says which. A chapter that goes to the trash is taken away from the open book. A folder with files of the document that is open can be neither renamed nor thrown away. In the tree the right and left arrows open and close a folder.

**File > Go to File** (Ctrl+Alt+O) finds a file by some letters of its name or of its folders, in any order. The files used last come first: Enter at once goes back to the one before.

## Opening

To begin a new one, **File > New from Template** has a [book](files.md#templates) with two chapters.

Open the main file or any chapter: in both cases the window shows the whole book, and with a chapter the caret is in it. The main file is looked for in the folder of the chapter and in the three above it.

If the chapter is part of more than one book, the window asks once which one to open, and remembers the answer for that file. **Document > Open This File Alone** shows only the active file, without the look and the numbers that come from the main one; the same command, now with a tick, goes back to the book. This choice is remembered too.

The title has the name of the main file; under it there are the folder and, if it is not the main one, the file where the caret is.

## Writing

A click on the text of another file, or the arrows from the end of one to the next, take the caret there: from then on, what is written goes in that file. The page does not move. **Ctrl+Home** and **Ctrl+End** go to the first and to the last words of the book.

- A selection stays inside one file. The selected text can be dragged to another one.
- **Undo** and **Redo** follow the order in which things were done, in whatever file, and go where the change is.
- The arrows pass over an empty chapter, because there is nothing of it on the page.
- Two windows never have the same file: opening a chapter of a book already open goes there.

## Files and chapters

**View > Document Outline** (F9) shows, for a book, its files in the order they are read in, each with its headings; with a folder open, this is the lower part of the panel. The file with the caret is in another colour. A click leads to a heading or to the start of a file, also of an empty one. When the panel opens, and when the caret goes to another file, it scrolls to that file. A file that is not there, or that includes itself, has a warning sign.

The commands are in **Document > Chapter**, at the bottom of the panel and in the menu of the right button. In the panel they are about the chosen file, elsewhere about the one with the caret.

| Command | Key in the panel | What it does |
| --- | --- | --- |
| **Add Chapter** | Insert | asks for a title and makes a file after the chosen one; from the main file, after the last |
| **Move Up**, **Move Down** | Alt+Up, Alt+Down | exchanges the file with the one beside it |
| **Rename File** | F2 | changes the name of the file, on disk and in the book |
| **Take Away from the Book** | Delete | the file is not in the book any more, but it stays in its folder |

A new file goes next to the other chapters and is called as they are: after `01-river.typ` and `02-mill.typ`, a chapter with the title "The Bridge" is `03-the-bridge.typ`. Its number is the one after the highest, wherever it is in the book. In a document alone, **Add Chapter** starts a book: the file goes in the folder `chapters`.

All of this changes only the `#include` lines of the file the others are in, and Undo takes it back. Renaming writes that file at once, with whatever else was changed there, because a book with only one of the two names would not work. A file made for a chapter is not deleted by Undo.

## Saving

**File > Save** writes all the files that changed and says how many. The dot in the title is there if any of them has changes, and closing the window lists them by name. The safety copies, and the bar that says when another program has changed a file, are for each file.

**File > Save As** on the main file goes on with the new name, if it is in the same folder. In another one it writes a copy of that file only, because the chapters are not there, and the book goes on where it is. On a chapter it writes a copy, and the book keeps the file it has.

## Find and replace

The search goes through all the files, in the order of the book, and the numbers beside it count them all. **Replace All** also changes them all, and is undone in one step. The button **This file** limits both to the file with the caret.

## References and citations

**Insert > Cross-Reference** lists the headings, figures and tables of all the files, each with its file; a place in another file gets a label there, if it has none. **Insert > Citation** has the entries of all the bibliographies of the book; if there is none, the new one goes in the main file. Spelling follows the language of the main file, and wrong words are underlined in all the files on the pages: the right button corrects them where they are.

At the bottom right there are the words of the file with the caret and those of the whole book.

## Settings

**Document > Document Settings** are of the whole book: they are written in the main file, also when the caret is in a chapter, and the window says so.

## PDF

**File > Export as PDF** and **File > Print** are of the whole book. **File > Export This File as PDF** has only the pages with the active file, with the numbers, the citations and the references they have in the book. A page that is half of another chapter is there whole.

[Back to the manual](index.md)
