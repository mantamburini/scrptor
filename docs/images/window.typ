#set page(paper: "a4", numbering: "1")
#set text(lang: "en")
#set heading(numbering: "1.1")
#show heading: set text(fill: rgb("#17555c"))

= The Mountain Path

The path starts behind the *old mill* and climbs through the beech wood. It takes about _two hours_ to reach the pass, where the view opens on both valleys.#footnote[In winter the last part is closed.]

== What to Bring

- water, at least one liter each;
- a map, because the signs are few;
- something warm for the pass.

#figure(table(
  columns: (1fr, 1fr, 1fr),
  table.header([Stretch], [Climb], [Time]),
  [Mill to spring], [350 m], [50 min],
  [Spring to pass], [420 m], [70 min],
), caption: [The two stretches]) <tab-stretches>

As #ref(<tab-stretches>) shows, the second one is steeper. The time in hours is about

$ t = d / 4 + h / 400 $

where $d$ is the distance in kilometers and $h$ the climb in meters.
