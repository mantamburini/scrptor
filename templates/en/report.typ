#set page(paper: "a4", numbering: "1 / 1")
#set text(lang: "en")
#set par(justify: true)
#set heading(numbering: "1.1")

#align(center)[#text(size: 22pt)[*Title of the Report*]]

#align(center)[Author, date]

#outline()

#pagebreak()

= Summary

What the report is about and what it concludes, in a few lines.

= Analysis

The facts and the data.

== Data

Describe the table.

#figure(table(
  columns: (1fr, 1fr),
  table.header([Item], [Value]),
  [], [],
  [], [],
), caption: [Main data])

= Conclusions

What follows from the analysis.
