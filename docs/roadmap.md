# Roadmap

Obiettivo: un'applicazione nativa che all'apparenza ricordi Word, in cui si scrive sulla pagina impaginata e il risultato è un file `.typ`.

- [Come si usa](#come-si-usa)
- [Punti fermi](#punti-fermi)
- [Stato](#stato)
- [Fase 0: prototipo](#fase-0-prototipo)
- [Fase 1: scrivere davvero](#fase-1-scrivere-davvero)
- [Fase 2: contenuti](#fase-2-contenuti)
- [Fase 3: aspetto del documento](#fase-3-aspetto-del-documento)
- [Fase 4: documenti lunghi](#fase-4-documenti-lunghi)
- [Fase 5: pubblicazione](#fase-5-pubblicazione)
- [Dopo la 1.0](#dopo-la-10)
- [Decisioni aperte](#decisioni-aperte)
- [Diario](#diario)

## Come si usa

1. Si esegue **un punto alla volta**, nell'ordine indicato.
2. A inizio sessione si leggono [Stato](#stato) e l'ultima voce del [Diario](#diario).
3. Un punto è finito quando la condizione "Fatto quando" è vera, i test passano (`cargo test` e `tests/gui/prova.sh`) e la documentazione in `docs/`, a partire dal [manuale](manuale.md), è aggiornata nello stesso commit.
4. A fine punto si spunta la casella, si aggiorna lo Stato e si aggiunge una riga al Diario.
5. I numeri non cambiano: un punto nuovo prende il primo numero libero della sua fase, uno abbandonato resta con il motivo.
6. Ogni punto finito si chiude con un commit locale. La pubblicazione si decide a parte.

## Punti fermi

- Applicazione nativa in Rust con GTK 4 e libadwaita. Nessuna app web, nessuna pagina web incorporata.
- Il `.typ` è l'unico formato: nessun file intermedio o proprietario.
- Il codice che l'editor non sa interpretare non si tocca: resta identico nel file e si vede impaginato.
- La pagina mostrata è quella del compilatore Typst, non un'imitazione.
- L'editor scrive Typst leggibile, come lo scriverebbe una persona.
- Test, esempi e documentazione usano solo testi inventati: il repository sarà pubblico.

## Stato

- **Fase in corso:** 1
- **Prossimo punto:** 1.1, prove d'uso ancora in corso; poi 1.4
- **Versione:** 0.0.1, prototipo, commit solo locali; repository su Codeberg creato e vuoto

## Fase 0: prototipo

- [x] **0.1 Prototipo.** Pagina A4, clic, cursore, scrittura, cancellazione, selezione, annulla, grassetto, corsivo, apri e salva. Dettagli in [Architettura](architettura.md) e [Limiti e misure](limiti.md).

## Fase 1: scrivere davvero

Porta alla versione 0.1: un testo semplice si scrive dall'inizio alla fine senza aprire il codice.

- [ ] **1.1 Prova d'uso e correzioni.** Il prototipo si usa su un testo vero; si correggono i difetti di cursore e selezione. Comprende le prove rimaste scoperte: selezione con il mouse, tasti morti, finestre Apri e Salva con nome, file cambiato sul disco, schermi ad alta densità. *Fatto quando:* i difetti segnalati sono chiusi, ciascuno con un test dove possibile.
- [x] **1.2 Copia, taglia, incolla.** Testo semplice verso e da altri programmi; dentro l'editor si conserva la formattazione. *Fatto quando:* incollare un testo con `#`, `*` o più paragrafi lo mostra com'era.
- [x] **1.3 Stili di paragrafo.** Menu a tendina come in Word: Normale, Titolo 1, 2, 3. *Fatto quando:* si cambia lo stile di uno o più paragrafi e il menu segue il cursore.
- [ ] **1.4 Elenchi.** Pulsanti per elenco puntato e numerato; Tab e Maiusc+Tab cambiano livello. *Fatto quando:* si crea, annida e scioglie un elenco senza scrivere simboli.
- [ ] **1.5 Altri formati del carattere.** Sottolineato, barrato, apice, pedice, cancella formattazione. *Fatto quando:* si combinano fra loro e con grassetto e corsivo.
- [ ] **1.6 Esporta in PDF e stampa.** *Fatto quando:* il PDF ha le stesse pagine viste nell'editor.
- [ ] **1.7 Trova e sostituisci.** *Fatto quando:* cerca nel testo visibile e la sostituzione si annulla in un solo passo.
- [ ] **1.8 Salvataggio di sicurezza.** Copia automatica recuperabile dopo un blocco. *Fatto quando:* chiudendo il programma a forza si recupera il lavoro.
- [x] **1.9 Menu e pulsante destro.** Barra dei menu, barra degli strumenti separata e menu del pulsante destro. *Fatto quando:* ogni comando esistente si trova in un menu.

## Fase 2: contenuti

Porta alla versione 0.2: relazioni e articoli completi.

- [ ] **2.1 Pannello del codice.** Il codice cliccato si modifica in un pannello laterale, con gli errori segnalati. *Fatto quando:* una formula o una funzione si corregge senza uscire dall'editor.
- [ ] **2.2 Collegamenti.** Inserire, modificare, togliere, aprire.
- [ ] **2.3 Note a piè di pagina.** *Fatto quando:* si inserisce una nota, la si scrive in fondo alla pagina e si torna al punto di partenza.
- [ ] **2.4 Immagini.** Da file, appunti o trascinamento, con larghezza e didascalia. *Fatto quando:* il percorso scritto nel `.typ` è relativo al documento.
- [ ] **2.5 Tabelle semplici.** Creare, scrivere nelle celle, spostarsi con Tab, aggiungere e togliere righe e colonne. *Fatto quando:* funziona sulle tabelle create dall'editor e lascia intatte quelle che non capisce.
- [ ] **2.6 Indice, interruzione di pagina, citazione a blocco.**
- [ ] **2.7 Riferimenti incrociati.** Scelta da un elenco di titoli, figure e tabelle.
- [ ] **2.8 Bibliografia.** Citazioni scelte da un file BibLaTeX o Hayagriva.
- [ ] **2.9 Formule.** Inserimento e modifica con anteprima; un editor visuale completo è fuori dalla 1.0.

## Fase 3: aspetto del documento

Porta alla versione 0.3: il documento si imposta senza conoscere Typst.

- [ ] **3.1 Imposta pagina.** Formato, orientamento, margini. *Fatto quando:* modifica le regole `#set` esistenti senza duplicarle.
- [ ] **3.2 Carattere e paragrafo.** Tipo, dimensione, colore, allineamento, interlinea, spazio fra paragrafi: per tutto il documento o per la selezione.
- [ ] **3.3 Intestazione, piè di pagina, numeri di pagina.**
- [ ] **3.4 Stili del documento.** Aspetto dei titoli e del testo, scritto come regole `#set` e `#show` leggibili.
- [ ] **3.5 Modelli.** Nuovo documento da lettera, relazione, articolo o da un pacchetto di Typst Universe.
- [ ] **3.6 Barra strumenti definitiva.** Riordino di menu e pulsanti ora che le funzioni ci sono, con tema scuro e scorciatoie. *Fatto quando:* chi conosce Word trova i comandi senza istruzioni.

## Fase 4: documenti lunghi

Porta alla versione 0.4: un libro si scrive con la stessa fluidità di una lettera.

- [ ] **4.1 Velocità.** Oggi circa 100 ms per tasto su 92 pagine. Strada da studiare: mostrare subito la pagina corrente e completare il resto dopo. *Fatto quando:* il tasto si vede entro 30 ms su 300 pagine, o si documenta perché non è possibile.
- [ ] **4.2 Struttura del documento.** Pannello laterale con i titoli, per spostarsi.
- [ ] **4.3 Documenti in più file.** Modificare sulla pagina anche il testo dei file inclusi con `#include`.
- [ ] **4.4 Controllo ortografico.** Italiano e altre lingue, secondo la lingua impostata nel documento.
- [ ] **4.5 Conteggio parole e pagina corrente** nella barra di stato.

## Fase 5: pubblicazione

Porta alla versione 1.0. I punti 5.1 e 5.2 si possono anticipare per pubblicare prima.

- [ ] **5.1 Nome, icona e licenza.** Vedi [Decisioni aperte](#decisioni-aperte).
- [ ] **5.2 Repository pubblico su Codeberg.** Controllo che non ci siano dati personali, guida per contribuire, test automatici.
- [ ] **5.3 Accessibilità e lingue.** Lettori di schermo, uso da sola tastiera, interfaccia in italiano e inglese.
- [ ] **5.4 Pacchetti.** AUR e Flatpak.
- [ ] **5.5 Revisione del manuale.** Il manuale cresce insieme al programma; qui si rilegge per intero, con le immagini.
- [ ] **5.6 Versione 1.0.** *Fatto quando:* un documento lungo vero è stato scritto per intero con l'editor.

## Dopo la 1.0

Idee non promesse: Windows, revisioni e commenti, tabelle complesse, editor visuale delle formule, importazione da Word e Markdown.

## Decisioni aperte

| Decisione | Serve per | Note |
| --- | --- | --- |
| Nome definitivo | 5.1 | meglio senza "Typst", per non sembrare un prodotto ufficiale |
| Licenza | 5.1 | GPL-3.0 o Apache-2.0 |
| Windows | nessun punto prima della 1.0 | GTK funziona, ma distribuirlo è più scomodo |
| Primo push su Codeberg | 5.2 | da decidere |

## Diario

| Data | Punto | Esito |
| --- | --- | --- |
| 2026-12-29 | 0.1 | Prototipo funzionante, 24 test automatici più la prova grafica. Impaginazione: 13 ms su 11 pagine, 102 ms su 92. |
| 2026-12-29 | 1.1 | Da una prova: Canc e Backspace non agivano sulla selezione nel testo dentro una funzione. Corretto, insieme al cursore iniziale nei documenti di quel tipo. |
| 2026-12-29 | 1.2, 1.3, 1.9 | Taglia, copia, incolla; Normale e Titolo 1-3; barra dei menu e pulsante destro. |
