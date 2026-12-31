# Scrptor

A word processor for Linux whose documents are plain [Typst](https://typst.app) files. You write on the page as it will be printed, with the menus and the keys of Word; what is saved is a `.typ` file that any other program can open.

![Version](https://img.shields.io/badge/version-0.2.0-orange) ![Rust](https://img.shields.io/badge/Rust-%E2%89%A51.92-orange?logo=rust) ![Typst](https://img.shields.io/badge/Typst-0.15.1-239DAD) ![GTK](https://img.shields.io/badge/GTK-4-4A90D9?logo=gtk) [![License](https://img.shields.io/badge/license-GPL--3.0--only-blue)](LICENSE) [![Code written by AI](https://img.shields.io/badge/code-written%20by%20AI-8a3ffc)](docs/how-it-was-made.md)

> [!IMPORTANT]
> **All of the code and the documentation were written by an AI**, Claude by Anthropic. A person directed the work and tried the program, and did not write a line of it. How it was done and how it is checked: [How it was made](docs/how-it-was-made.md).

![The window of Scrptor with a document and its outline](docs/images/window.png)

## State

Version 0.2.0, for Linux only. The program is young and defects are still found every day. It keeps a safety copy of what is not saved, but keep your own copy of the documents that matter. What is missing or does not work is in [Limitations](docs/limitations.md), what comes next in the [Roadmap](docs/roadmap.md).

## What it does

- **The page is the real one.** The Typst compiler is inside the program: line breaks, notes and page numbers are those of the PDF.
- **The file is plain Typst.** Each key is a small change to its text. Code that the editor does not know is shown on the page and stays as it was, byte by byte. A panel shows the code to those who want to see it.
- **Text:** headings, formats, fonts, colours, lists, quotes, alignment, columns.
- **Objects:** tables with merged cells, images, captions, footnotes, formulas, code, links.
- **Long documents:** outline, table of contents, cross-references, bibliography, books with a file for each chapter, a folder of files beside the page.
- **Whole document:** paper, margins, headers and footers, templates, packages of Typst Universe.
- **Tools:** find and replace, spelling, PDF, printing, formatted text pasted from and to other programs.

It is made with Rust and GTK. It uses the network only to download packages and templates.

## Build and install

There are no packages yet: the program is built from the source. It needs:

- Linux with GTK 4.14 and libadwaita 1.5, or later;
- Rust 1.92 or later;
- `glib-compile-resources`, `pkg-config` and the development files of OpenSSL.

On Arch Linux:

```bash
sudo pacman -S --needed git rust gtk4 libadwaita glib2 openssl pkgconf
git clone https://github.com/mantamburini/scrptor.git && cd scrptor
cargo build --release                 # the first time takes about ten minutes
target/release/scrptor document.typ   # without a name: a new document
data/install.sh                       # adds it to the applications of the current user
```

`data/install.sh --remove` takes it away. For the spelling, install the Hunspell dictionary of your language, such as `hunspell-en_us`. The interface is in English, or in Italian on Italian systems.

Then follow [Getting started](docs/getting-started.md): a document with a cover, contents and a table, in ten minutes.

## Documentation

| For | Read |
| --- | --- |
| Starting | [Getting started](docs/getting-started.md), [Questions](docs/faq.md) |
| Writing | [Manual](docs/manual/index.md), [Shortcuts](docs/manual/shortcuts.md) |
| Knowing what to expect | [Limitations and measurements](docs/limitations.md), [Roadmap](docs/roadmap.md), [Changelog](CHANGELOG.md) |
| Changing the program | [Contributing](CONTRIBUTING.md), [Development](docs/development.md), [Architecture](docs/architecture.md), [Translations](docs/translations.md) |

The index of everything: [docs/index.md](docs/index.md).

## License

Copyright (C) 2026 mantamburini. GPL-3.0-only, see [LICENSE](LICENSE). The document templates in [templates](templates) are under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/), so that what is written from them has no conditions.

Typst is a separate project, under Apache-2.0; Scrptor is not affiliated with it. The other libraries have licences that can go with the GPL: Apache-2.0, MIT, BSD, MPL-2.0, Unicode and the like. The fonts in the program, such as Libertinus Serif, New Computer Modern and DejaVu Sans Mono, keep their own: see the [NOTICE of typst-assets](https://github.com/typst/typst-assets/blob/main/NOTICE).
