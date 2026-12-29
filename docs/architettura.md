# Architettura

## Il percorso di un tasto

1. `model.rs` traduce il tasto in una modifica del testo Typst. I caratteri speciali vengono protetti: `#` diventa `\#`.
2. Se la modifica introduce un errore di sintassi che prima non c'era, viene annullata.
3. Un thread separato (`worker.rs`) impagina il nuovo testo con Typst e disegna solo le pagine visibili che sono cambiate. Se arrivano più tasti insieme, impagina solo l'ultima versione.
4. `map.rs` legge dalla pagina la posizione di ogni glifo e il punto del testo da cui proviene. Serve in entrambi i versi: dal clic al testo e dal testo al cursore.

| File | Compito |
| --- | --- |
| `src/model.rs` | testo, cursore, selezione, annulla |
| `src/syntax.rs` | distingue testo, formattazione e codice |
| `src/map.rs` | corrispondenza fra pagina e testo |
| `src/engine.rs`, `src/world.rs` | compilatore Typst, caratteri, file |
| `src/bin/editor-typ/` | interfaccia GTK |

## Il segnaposto

In un paragrafo vuoto, o dopo uno spazio finale, Typst non disegna nulla: il cursore non avrebbe una posizione. In questi casi si inserisce uno spazio unificatore **solo nella copia del testo inviata al compilatore**. Il documento e il file salvato non lo contengono mai.

## Grassetto dentro le parole

In Typst `*` e `_` non sono delimitatori fra due lettere. Quando serve, l'editor usa la forma estesa: `pa#strong[ro]la`.

## Testo dentro le funzioni

Il testo può stare in funzioni che l'editor non conosce: `#columns(2)[...]`, celle, modelli. Cancellazione, copia, formattazione e titoli scendono nel contenuto fra parentesi quadre e lasciano intatto il codice attorno.

## Appunti

Agli altri programmi va il testo semplice. L'editor ricorda anche la versione Typst dell'ultima copia e la usa se negli appunti c'è ancora lo stesso testo.

## Test

```bash
cargo test                                  # modello e mappa
tests/gui/prova.sh /tmp/prova-editor        # programma vero, in una sessione grafica invisibile
cargo run --release --example misura        # tempi su un documento di circa 90 pagine
```

La prova grafica richiede `mutter`, PyGObject e una build di sviluppo (`cargo build`). Non tocca la sessione dell'utente.
