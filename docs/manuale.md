# Manuale

- [Aprire e salvare](#aprire-e-salvare)
- [Scrivere](#scrivere)
- [Selezionare](#selezionare)
- [Titoli e stili del paragrafo](#titoli-e-stili-del-paragrafo)
- [Grassetto e corsivo](#grassetto-e-corsivo)
- [Copiare e incollare](#copiare-e-incollare)
- [Pulsante destro](#pulsante-destro)
- [Codice Typst](#codice-typst)
- [Scorciatoie](#scorciatoie)

## Aprire e salvare

I comandi sono nel menu **File** e nella barra degli strumenti. Un file si può aprire anche dal terminale: `editor-typ documento.typ`.

Il pallino prima del nome del file indica modifiche non salvate. Chiudendo la finestra, l'editor chiede se salvarle. Se un altro programma ha cambiato il file nel frattempo, avvisa prima di sovrascriverlo.

## Scrivere

Si clicca sulla pagina e si scrive. I caratteri speciali di Typst (`#`, `*`, `$`...) compaiono così come sono: ci pensa l'editor a scriverli correttamente nel file.

- **Invio:** nuovo paragrafo; in un elenco, nuova voce. Su una voce vuota chiude l'elenco.
- **Maiusc+Invio:** a capo nello stesso paragrafo.
- **Backspace a inizio titolo o voce:** la trasforma in testo normale.

Typst non prevede paragrafi vuoti né spazi doppi: premere più volte Invio o Spazio non ha effetto.

## Selezionare

Con il mouse, trascinando o con un doppio clic sulla parola; da tastiera, con Maiusc e le frecce. Canc, Backspace o un nuovo testo sostituiscono la selezione.

Se la selezione attraversa più celle di una tabella, si cancella il testo e le celle restano. Le regole come `#set`, comprese nella selezione, non vengono cancellate.

## Titoli e stili del paragrafo

L'elenco nella barra degli strumenti mostra lo stile del paragrafo in cui si trova il cursore: **Normale**, **Titolo 1**, **Titolo 2**, **Titolo 3**. Sceglierne un altro cambia il paragrafo, o tutti quelli selezionati. Gli stessi stili sono in **Formato > Stile** e nel menu del pulsante destro.

L'aspetto dei titoli dipende dal documento: l'editor scrive solo il livello (`=`, `==`, `===`). Una voce di un elenco annidato non può diventare un titolo.

## Grassetto e corsivo

Agiscono sulla selezione. Senza selezione agiscono sulla parola in cui si trova il cursore oppure, fuori da una parola, su ciò che si scriverà dopo.

## Copiare e incollare

Fra documenti aperti nello stesso programma si conserva la formattazione. Da altri programmi arriva solo il testo: ogni riga diventa un paragrafo.

## Pulsante destro

Apre un menu con Taglia, Copia, Incolla, Grassetto, Corsivo, Stile e Seleziona tutto. Se si clicca sulla selezione, i comandi valgono per la selezione; altrimenti il cursore si sposta nel punto cliccato.

## Codice Typst

Formule, immagini, indici e altri contenuti prodotti da codice si vedono impaginati ma non si modificano sulla pagina: cliccandoli, il codice compare nella barra in basso. Il testo *dentro* una funzione, per esempio in una colonna o nella cella di una tabella, si modifica normalmente.

## Scorciatoie

| Tasti | Effetto |
| --- | --- |
| Ctrl+N, Ctrl+O | nuovo, apri |
| Ctrl+S, Ctrl+Maiusc+S | salva, salva con nome |
| Ctrl+W | chiudi |
| Ctrl+Z, Ctrl+Maiusc+Z | annulla, ripeti |
| Ctrl+X, Ctrl+C, Ctrl+V | taglia, copia, incolla |
| Ctrl+A | seleziona tutto |
| Ctrl+B, Ctrl+I | grassetto, corsivo |
| Ctrl+Alt+1, 2, 3 | titolo di livello 1, 2, 3 |
| Ctrl+Alt+0 | testo normale |
| Ctrl+frecce | parola precedente o successiva |
| Ctrl+Home, Ctrl+Fine | inizio o fine del documento |
| Ctrl++, Ctrl+-, Ctrl+0 | ingrandisci, riduci, dimensione reale |
