# Limiti e misure

## Limiti del prototipo

- Mancano: pulsanti per gli elenchi, immagini, note, tabelle, esportazione PDF.
- Elenchi e note già presenti nel file si modificano, ma non c'è un comando per crearli.
- Gli appunti con formattazione valgono solo fra finestre dello stesso programma in esecuzione.
- Il codice (formule, `#set`, funzioni) si vede ma non si modifica: cliccandolo, compare nella barra in basso.
- Spazi doppi e paragrafi vuoti ripetuti non si possono inserire: Typst li ignorerebbe.
- Le lettere accentate composte con i tasti morti compaiono solo a composizione finita.
- Se due punti del documento mostrano lo stesso testo (titolo e indice), modificandone uno cambia l'altro.
- Provato solo su Linux, con testo da sinistra a destra.

## Misure

Documento inventato con indice, note e testo giustificato; build ottimizzata, 29 dicembre 2026, portatile con 8 thread. Tempi mediani per ogni tasto.

| Passo | 11 pagine | 92 pagine |
| --- | --- | --- |
| Modifica del testo | 0,4 ms | 3 ms |
| Impaginazione e mappa | 13 ms | 102 ms |
| Ricerca del cursore | 0,1 ms | 1 ms |
| Disegno della pagina | non rilevato | 5 ms |

La prima impaginazione delle 92 pagine richiede circa 0,9 s. Il tempo cresce con la lunghezza del documento perché Typst, pur riusando il lavoro già fatto, ricontrolla tutto a ogni modifica.
