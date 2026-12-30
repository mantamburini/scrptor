# How it was made

All of Scrptor was written by an AI: the code, the tests, the icons, the translation and this documentation. The AI is Claude, by Anthropic, used through Claude Code. The person who directs the project **has not written a single line of the program**.

It is said here, and at the top of the README, because those who use a program, or want to work on it, have the right to know.

## Who does what

| The person | The AI |
| --- | --- |
| decides what the program is for and what comes first | proposes how, and writes it |
| uses it and reports what is wrong or uncomfortable | finds the cause, corrects it, adds a test |
| corrects the course: *these signs are of Markdown, not of Typst* | writes the rule down, so that it holds in the next sessions |
| decides name, licence, when to publish | keeps documentation, roadmap and log up to date |

A request is a few lines in plain words, such as *Enter at the start of a heading should move it down*. The work goes on by items of the [roadmap](roadmap.md), one commit each.

Every commit written this way ends with a line that says so: `Co-Authored-By: Claude`, with the name of the model.

## How much

On 30 December 2026, after two days of work: about 130 commits, 26,000 lines of Rust and 9,700 of tests.

Not written for this project: the [libraries](../Cargo.toml), first of all Typst and GTK, and the copy of resvg in [vendor](../vendor/resvg).

## How it is checked

An AI makes mistakes, and it is sure of itself while it makes them. The checks do not rely on its word:

- **Tests on the text**: for each command, the text before and after.
- **Tests on the page**: where the letters and the caret are, on pages laid out by Typst.
- **Random tests**: thousands of sequences of commands, looking for what no writer expects: a crash, a caret that disappears, words lost, a file that no longer compiles. The same with keys and clicks on the real program, looking for what closes it.
- **Tests on the real program**: a hidden session where keys and mouse are sent to the window, with pictures to look at afterwards.
- **Use**: many defects were found by writing with it, not by the tests. Each has become a test.

How to run them is in [Development](development.md#tests).

What the design does for safety: a change that breaks the syntax is refused, code that the editor does not know is never rewritten, what is not saved is copied every few seconds.

## What it means for you

- **As a user**: it is a first version. The random tests still find rare defects. Keep copies of your documents, and do not assume that a person has read the code line by line.
- **As a developer**: read the code as you would that of somebody you do not know. The [architecture](architecture.md) says how it works and the [log](roadmap.md#log) why it is that way.
- **As a contributor**: code written by people is welcome, and so is code written with an AI. The rules are the same: a test, the documentation, and somebody who answers for it. Say in the commit if an AI wrote it.

## The instructions of the AI

They are in the repository, for anybody to read or use: [AGENTS.md](../AGENTS.md) has the principles and the checks of every change, and the [roadmap](roadmap.md#how-it-works) how a session starts and ends. Any coding agent can go on from there.
