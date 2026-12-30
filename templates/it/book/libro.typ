#set page(paper: "a5", margin: 2cm, numbering: "1")
#set text(lang: "it", size: 10.5pt)
#set par(justify: true, first-line-indent: 1em, spacing: 0.65em)
#set heading(numbering: "1.1")
#show heading: set block(above: 1.6em, below: 1em)
#show heading.where(level: 1): it => pagebreak(weak: true) + it

#page(numbering: none)[
  #align(center + horizon)[
    #text(size: 26pt)[*Titolo del libro*]

    #v(1em)

    #text(size: 14pt)[Autore]
  ]
]

#outline()

#include "capitoli/01-il-primo-giorno.typ"
#include "capitoli/02-la-via-del-ritorno.typ"

#bibliography("libri.bib")
