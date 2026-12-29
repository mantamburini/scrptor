# editor-typ

![Rust](https://img.shields.io/badge/Rust-%E2%89%A51.92-orange?logo=rust) ![Typst](https://img.shields.io/badge/Typst-0.15.1-239DAD) ![GTK](https://img.shields.io/badge/GTK-4-4A90D9?logo=gtk) ![Stato](https://img.shields.io/badge/stato-prototipo-red)

Prototipo di editor visuale per Typst: si scrive direttamente sulla pagina impaginata e il risultato è un normale file `.typ`. Nome provvisorio.

La pagina sullo schermo è quella prodotta dal compilatore Typst, incorporato nel programma. Non c'è un formato intermedio: ogni tasto è una piccola modifica al testo del `.typ`, quindi il codice che l'editor non sa modificare resta com'è e viene comunque mostrato impaginato.

## Requisiti

- Linux con GTK 4.12 e libadwaita 1.5, o successivi
- Rust 1.92 o successivo
- OpenSSL e `pkg-config`

Su Arch Linux: `sudo pacman -S --needed rust gtk4 libadwaita openssl pkgconf`.

## Uso

```bash
cargo build --release                       # la prima volta servono diversi minuti
target/release/editor-typ                   # nuovo documento
target/release/editor-typ documento.typ     # apre un file
```

| Tasti | Effetto |
| --- | --- |
| Ctrl+B, Ctrl+I | grassetto, corsivo |
| Invio | nuovo paragrafo o nuova voce di elenco |
| Maiusc+Invio | a capo nello stesso paragrafo |
| Ctrl+Z, Ctrl+Maiusc+Z | annulla, ripeti |
| Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Maiusc+S | nuovo, apri, salva, salva con nome |
| Ctrl++, Ctrl+- | zoom |

Roadmap, limiti, architettura e misure: [docs/index.md](docs/index.md).
