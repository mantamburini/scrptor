# Files, templates, PDF

How a document is opened, saved, started from a template and turned into a PDF. For a book with a file for each chapter see also [Books and projects](projects.md).

- [Opening and saving](#opening-and-saving)
- [Templates](#templates)
- [PDF and printing](#pdf-and-printing)
- [Language](#language)

## Opening and saving

The commands are in the **File** menu and in the toolbar. A file can also be opened from the terminal: `scrptor document.typ`. **File > Open Folder** shows all the files of a folder beside the page: see [A folder in the window](projects.md#a-folder-in-the-window). **File > Open Recent** has the last ten files and folders opened or saved; **Clear the List** forgets them. A file that is already open in another window of the same run brings that window forward. The window opens with the size it had the last time.

The title shows the name of the file and, below it, its folder. A dot before the name means there are unsaved changes. When the window is closed, the editor asks whether to save them. If another program has changed the file in the meantime, it warns before overwriting it.

When you come back to the window and another program has changed the file, a bar above the page says so. If there is nothing to save here, **Load Again** shows the new text, with the caret where it was; Undo starts again from there. Nothing is loaded without asking. If the file was deleted or renamed, the bar says that too: what is in the window counts as not saved, and saving writes the file again with its old name, and makes its folder again if that went away too. With a [folder open](projects.md#a-folder-in-the-window) the bar appears at once, without leaving the window.

A file is written whole or not at all: if the disk is full or the file can only be read, the old one stays as it was and the editor says why. A link goes on leading to its file, and permissions do not change.

Every few seconds, and when you leave the window, the changes that are not saved are copied to a private folder (`~/.local/share/scrptor/recovery`). If the program or the computer stops unexpectedly, the next start offers to recover them. The copy never touches the original file, and it is deleted when the document is saved or closed. If it cannot be written, for example because the disk is full, the bar at the bottom says so.

## Templates

![The window with the templates](../images/templates.png)

**File > New from Template** (Ctrl+Shift+T) opens a new document that is already set up: a letter, a report, an article or a book, in the language of the system (Italian and English for now). The window shows the first page of each: a click takes it. The text in it is only an example to write over.

**Book** has more files: the main one, with the rules, the cover and the table of contents, two chapters and a bibliography. It asks for the name of a new folder and writes them there; if there is already something with that name, nothing is written. How to go on is in [Books and projects](projects.md).

**Typst Universe** in the same list opens the [templates made by others](https://typst.app/universe): theses, articles, curricula, presentations. Search by name or by subject, or choose a category; the arrows and the mouse go from one to the other, and on the right there are the picture of the first page, the author, the licence and the instructions, in the language of who wrote them. **Create Document** makes a new folder with the template in the folder written next to it, the one of the open document or Documents; **Change Folder…** chooses another. The new document opens in its own window.

## PDF and printing

**File > Export as PDF** proposes the name and the folder of the document. **Export This File as PDF** is for the [documents in more files](projects.md#pdf). **File > Print** opens the print window of the system. Both use the document as it is on the page, even if it is not saved.

## Language

The interface follows the language of the system: English or, for now, Italian. New documents are set to the language of the system too, which matters for hyphenation and quotation marks.

[Back to the manual](index.md)
