# Scrptor

**Write on the page, get a clean Typst file.** A native editor for Linux that looks familiar to those who come from Word: no code to learn, no format of its own.

![Rust](https://img.shields.io/badge/Rust-%E2%89%A51.92-orange?logo=rust) ![Typst](https://img.shields.io/badge/Typst-0.15.1-239DAD) ![GTK](https://img.shields.io/badge/GTK-4-4A90D9?logo=gtk) [![License](https://img.shields.io/badge/license-GPL--3.0--only-blue)](LICENSE) ![Status](https://img.shields.io/badge/status-first%20version-orange) [![Code written by AI](https://img.shields.io/badge/code-written%20by%20AI-8a3ffc)](docs/how-it-was-made.md)

![The window of Scrptor with a document and its outline](docs/images/window.png)

[A tour](#a-tour) · [Why Scrptor](#why-scrptor) · [What works today](#what-works-today) · [Quick start](#quick-start) · [How it was made](#how-it-was-made) · [Documentation](#documentation)

> [!WARNING]
> Scrptor is young: rare defects are still found every day. It keeps a safety copy of what is not saved, but keep your own copy of the documents that matter.

## A tour

| | |
| --- | --- |
| ![A cover, with the title in the middle of the page and the outline on the left](docs/images/cover.png) **Real pages.** What is on the screen is the page made by Typst, breaks and notes included. | ![The code panel beside the page, with the current paragraph in grey](docs/images/code.png) **The code, if wanted.** The panel follows the caret and shows the Typst that is being written. |
| ![The squares to choose the size of a table](docs/images/table.png) **Tables and images** in a figure, with number and caption. | ![The panel where a formula is written, with its signs](docs/images/formula.png) **Formulas** seen on the page while they are written. |
| ![The templates with their first page](docs/images/templates.png) **Templates** of the program and of Typst Universe. | ![The window in the dark theme](docs/images/dark.png) **Dark theme**, the one of the system. |

## Why Scrptor

[Typst](https://typst.app) makes beautiful documents from a text full of signs. Scrptor keeps the documents and hides the signs.

| | |
| --- | --- |
| **The page is the real one** | The Typst compiler is inside the program. What is seen while writing is what will be in the PDF. |
| **The file is plain Typst** | Each key is a small change to the text of a `.typ` file. There is no other format, and the file can be opened anywhere. |
| **Unknown code is safe** | What the editor cannot edit is shown on the page and stays as it was, byte by byte. |
| **Readable code** | The editor writes the Typst that a person would write. |
| **Native** | Rust and GTK: no browser inside, no account, no network, except to download packages and templates. |

## What works today

| | |
| --- | --- |
| **Text** | headings, bold and the like, fonts, sizes, colours, lists, quotes, alignment, columns, position on the page |
| **Objects** | tables with merged cells, images, captions, footnotes, formulas, code, links |
| **Long documents** | table of contents, lists of figures and tables, cross-references, bibliography, outline with sections to drag |
| **Whole document** | paper, margins, headers and footers, page numbers, look of headings, templates |
| **Tools** | find and replace, spelling, PDF, printing, formatted text from and to other programs, packages of Typst Universe |

What is missing, and what is known not to work, is in [Limitations](docs/limitations.md); what comes next in the [Roadmap](docs/roadmap.md).

## Quick start

There are no packages yet: the program is built from the source. It needs Linux with GTK 4.14 and libadwaita 1.5, and Rust 1.92, or later. On Arch Linux:

```bash
sudo pacman -S --needed git rust gtk4 libadwaita glib2-devel openssl pkgconf
git clone https://codeberg.org/mantamburini/scrptor.git && cd scrptor
cargo build --release                 # the first time takes about ten minutes
target/release/scrptor                # new document
target/release/scrptor document.typ   # opens a file
data/install.sh                       # adds it to the applications, with its icon
```

Then follow [Getting started](docs/getting-started.md): a document with a cover, contents and a table, in ten minutes. The interface is in English, or in Italian on Italian systems.

## How it was made

**All the code of Scrptor was written by an AI**, Claude by Anthropic. The person who directs the project has not written a single line of it: they decide what the program must do, use it, and say what is wrong. How that works, how the code is checked and what it means for those who use it: [How it was made](docs/how-it-was-made.md).

## Documentation

| For | Read |
| --- | --- |
| Starting | [Getting started](docs/getting-started.md), [Questions](docs/faq.md) |
| Writing | [Manual](docs/manual/index.md), [Shortcuts](docs/manual/shortcuts.md) |
| Knowing what to expect | [Limitations and measurements](docs/limitations.md), [Roadmap](docs/roadmap.md) |
| Changing the program | [Contributing](CONTRIBUTING.md), [Development](docs/development.md), [Architecture](docs/architecture.md), [Translations](docs/translations.md) |

The index of everything: [docs/index.md](docs/index.md).

## License

Copyright (C) 2026 mantamburini. GPL-3.0-only, see [LICENSE](LICENSE). The document templates in [templates](templates) are an exception: they are given under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/), so that what is written from them has no conditions. Typst is a separate project, distributed under Apache-2.0; Scrptor is not affiliated with it. The libraries in the program have licences that can go with the GPL: Apache-2.0, MIT, BSD, MPL-2.0, Unicode and the like. The fonts that come with Typst and are in the program, such as Libertinus Serif, New Computer Modern and DejaVu Sans Mono, keep their own: they are in the [NOTICE of typst-assets](https://github.com/typst/typst-assets/blob/main/NOTICE).
