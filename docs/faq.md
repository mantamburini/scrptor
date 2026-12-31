# Questions

## Do I need to know Typst?

No. The menus write it for you. If you know it, its signs work while typing: `=` and a space for a heading, `*bold*`, `$x^2$`; and the [code panel](manual/code.md#typst-code) shows the rest.

## Can I open a document written by hand?

Yes, any `.typ` file. Text is edited on the page, also inside functions and tables. What the editor does not know is shown as it will be printed, and stays in the file as it was. A double click opens its code.

## Will it change my file when I save?

Only where you changed something. The rest is the same byte by byte, comments and line ends included. One exception: with the first table in a figure it adds a rule at the top, so that tables can go on to the next page.

## Can I open or save Word documents?

No. Text copied from Word or LibreOffice can be pasted with its headings, lists and tables. For whole files, [Pandoc](https://pandoc.org) turns `.docx` into Typst.

## How is it different from TyX, or from the Typst web app?

TyX shows the text without the page, and has a file format of its own. The web app shows code on the left and the page on the right. Here there is only the page, and the file is the `.typ`.

## Does it send anything to the internet?

No. It downloads the list of Typst Universe, and packages or templates, only when you ask for them, or when a document uses a package that is not on the computer yet.

## I pressed a key and the page shows ⚠

Some code does not work. The reason is at the bottom left; Undo goes back, a double click opens the code. See [When something does not work](manual/writing.md#when-something-does-not-work).

## The program stopped. Is my text lost?

Open the program again: it offers to recover what was not saved, up to a few seconds before. See [Opening and saving](manual/files.md#opening-and-saving).

## Why are two spaces, or two empty lines, not what I expect?

Typst ignores repeated spaces, and has no empty paragraphs. Enter on an empty line adds one, written as `~` in the file. For a distance between words there is Tab.

## Can a book be in more files?

Yes: a main file and one for each chapter, written on the same pages. **File > New from Template** has one to start from, and **File > Open Folder** shows all the files beside the page. See [Books and projects](manual/projects.md).

## Is there a package to install?

Not yet: the program is [built from the source](../README.md#build-and-install). A package for Arch Linux and a Flatpak come later.

## Does it work on Windows or macOS?

Not yet: both are in the [roadmap](roadmap.md#phase-6-other-systems), after version 1.0.

## Did an AI really write it?

Yes, all of it, this page included. See [How it was made](how-it-was-made.md).
