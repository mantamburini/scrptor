# Limitations and measurements

## Limitations of the prototype

- Missing: images, notes, tables.
- Notes already in the file can be edited, but there is no command to create them.
- Formatting is kept when pasting only between windows of the same running program.
- Code (formulas, `#set`, functions) is shown but cannot be edited: clicking it shows it in the bar at the bottom.
- Printing has not been tried on a real printer: only the print window has.
- Document settings only see the `#set` rules at the top of the file. If a template or a function sets the page or the font, its values win and the window does not show them.
- Double spaces and repeated empty paragraphs cannot be typed: Typst would ignore them.
- Accented letters typed with dead keys appear only when complete.
- If two places of the document show the same text (a heading and the table of contents), editing one changes the other.
- Only tried on Linux, with text that runs from left to right.

## Measurements

Invented document with table of contents, notes and justified text; optimized build, 29 December 2026, laptop with 8 threads. Median times for each key.

| Step | 11 pages | 92 pages |
| --- | --- | --- |
| Text edit | 0.4 ms | 3 ms |
| Layout and map | 13 ms | 102 ms |
| Caret lookup | 0.1 ms | 1 ms |
| Page drawing | not measured | 5 ms |

The first layout of the 92 pages takes about 0.9 s. The time grows with the length of the document because Typst, although it reuses the work already done, checks everything again after each change.
