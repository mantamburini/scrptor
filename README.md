# Scrptor

![Rust](https://img.shields.io/badge/Rust-%E2%89%A51.92-orange?logo=rust) ![Typst](https://img.shields.io/badge/Typst-0.15.1-239DAD) ![GTK](https://img.shields.io/badge/GTK-4-4A90D9?logo=gtk) [![License](https://img.shields.io/badge/license-GPL--3.0--only-blue)](LICENSE) ![Status](https://img.shields.io/badge/status-prototype-red)

![The window of Scrptor with a document](docs/images/window.png)

Prototype of a visual editor for Typst: you write directly on the typeset page and get a plain `.typ` file.

The page on the screen is the one produced by the Typst compiler, which is built into the program. There is no intermediate format: every key is a small change to the text of the `.typ` file, so the code that the editor cannot edit stays as it is and is still shown typeset.

## Requirements

- Linux with GTK 4.14 and libadwaita 1.5, or later
- Rust 1.92 or later
- OpenSSL and `pkg-config`

On Arch Linux: `sudo pacman -S --needed rust gtk4 libadwaita glib2-devel openssl pkgconf`.

## Usage

```bash
cargo build --release                      # the first time takes several minutes
target/release/scrptor                     # new document
target/release/scrptor document.typ        # opens a file
```

The interface is in English, or in Italian on Italian systems. Commands and shortcuts: [docs/manual.md](docs/manual.md).

To have it among the applications, with its icon and for `.typ` files: `data/install.sh` copies the program to `~/.local/bin`; `data/install.sh --remove` takes it away.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and, for the working rules, [AGENTS.md](AGENTS.md).

## License

GPL-3.0-only, see [LICENSE](LICENSE). Typst is a separate project, distributed under Apache-2.0; Scrptor is not affiliated with it.

## Documentation

Roadmap, limitations, architecture and measurements: [docs/index.md](docs/index.md).
