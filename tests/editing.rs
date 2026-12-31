//! What someone who writes expects from the commands, tried on random sequences of
//! them: a letter appears at the caret and nothing else moves, Enter and Backspace go
//! back to the same page, a style changes only what is selected, the caret is always
//! seen. A failure is reduced to the shortest sequence that shows it.
//!
//! `EDITING_SECONDS=60 cargo test --test editing -- --nocapture` looks for longer, with
//! `EDITING_FILE=document.typ` starting from any place of a document (never written).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use scrptor::engine::{Engine, Layout};
use scrptor::map::Hit;
use scrptor::model::{ACROSS, Alignment, Copied, Document, ListKind, Look, PLACEHOLDER, Position};
use scrptor::syntax::Style;
use scrptor::tables::TableChange;
use typst::layout::{Frame, FrameItem};
use typst::syntax::{Source, SyntaxKind};

/// Where the sequences start.
const STARTS: [&str; 15] = [
    "",
    "Alpha beta gamma",
    "= Title\n\nFirst one here.\n\nSecond line there.\n\n",
    "Before\n\n- one item\n- two items\n  - inner\n\nAfter",
    "Text above\n\n#figure(table(\n  columns: (1fr, 1fr),\n  [aa], [bb],\n  [], [dd],\n), caption: [Legend])\n\nBelow",
    "One *bold* and _slanted words_ here#footnote[Small note.] go on.\n\n#align(center)[Middle]\n\nEnd",
    "#set page(numbering: \"1\")\n#set heading(numbering: \"1.\")\n\n#outline()\n\n= First\n\ntext\n\n= Second\n\n#quote(block: true)[Said so.]\n\nlast",
    "/ Term: what it means\n/ Other: more words\n\n+ one\n  + inner one\n  + inner two\n+ two\n\nend",
    "Lines that are\nbroken in the file\nbut not on the page.\n\nWith $a + b$ in it.\n\n$ x^2 $\n\nAnd `raw` text.",
    "Before.\n\n```rust\nfn a() {\n    b\n\n}\n```\n\n- Item\n  ```\n  c\n    d\n  ```\n\nAfter `e f` it.",
    "#let note(body) = block(inset: 8pt, body)\n// About this\n\nFirst.\n\n#note[\n  Inside it.\n\n  - one\n  - two\n]\n\n// Last part\nEnd.",
    "#columns(2)[\n  = Left\n\n  Some words here.\n\n  #colbreak()\n\n  Other words.\n]",
    "#table(\n  columns: 3,\n  table.header([*A*], [B], [C]),\n  [a], table.cell(colspan: 2)[wide],\n  [- x\n  - y], [], [c],\n)\n\nBelow",
    "#text(size: 14pt)[Big words] and #link(\"https://x.org\")[a site], https://y.org/a_b too.#footnote[One *note*.]\n\n#quote(block: true, attribution: [Someone])[\n  Quoted.\n\n  Twice.\n]\n",
    "= One <one>\n\nSee @tab and #link(<one>)[there].\n\n#align(center)[\n  = Two\n\n  *Bold* line \\\n  second line\n]\n\n#figure(rect(), caption: [A box]) <tab>\n",
];

/// The text and the place of the caret.
struct Start(String, Option<usize>);

type Command = (&'static str, fn(&mut Document, &Layout));

/// The caret on the page, as the window finds it.
fn go(
    doc: &mut Document,
    layout: &Layout,
    extend: bool,
    how: impl Fn(&Layout, &str, scrptor::map::Spot) -> Option<usize>,
) {
    let map = &layout.map;
    let spot = map
        .locate(doc.text(), doc.caret(), None)
        .or_else(|| map.nearest(doc.text(), doc.caret()));
    if let Some(target) = spot.and_then(|spot| how(layout, doc.text(), spot)) {
        doc.set_caret(target, extend);
    }
}

/// Clicks on a letter of the page: always the same one for the same text.
fn click(doc: &mut Document, layout: &Layout, seed: usize, extend: bool) {
    let page = doc.text().len() % layout.document.pages().len();
    let cells: Vec<_> = layout
        .map
        .cells(page)
        .iter()
        .filter(|c| c.editable)
        .collect();
    if cells.is_empty() {
        return;
    }
    let cell = cells[doc.text().len() * seed % cells.len()];
    let (x, y) = (cell.x0 + 0.1, (cell.top + cell.bottom) / 2.0);
    if let Some(Hit::Text(place)) = layout.map.hit(doc.text(), page, x, y) {
        doc.set_caret(place, extend);
    }
}

const COMMANDS: &[Command] = &[
    ("type", |d, _| _ = d.insert("w")),
    ("word", |d, _| _ = d.insert("word")),
    ("space", |d, _| _ = d.insert(" ")),
    ("enter", |d, _| _ = d.enter()),
    ("shift enter", |d, _| _ = d.line_break()),
    ("backspace", |d, _| _ = d.backspace()),
    ("delete", |d, _| _ = d.delete_forward()),
    ("tab", |d, _| {
        _ = if d.in_table() && d.list_kind().is_none() {
            d.next_cell(false)
        } else if d.list_kind().is_some() {
            d.change_level(true)
        } else {
            d.tab(false)
        }
    }),
    ("delete word left", |d, _| _ = d.delete_word(false)),
    ("delete word right", |d, _| _ = d.delete_word(true)),
    ("paragraph up", |d, _| d.move_paragraph(false, false)),
    ("paragraph down", |d, _| d.move_paragraph(true, false)),
    ("select paragraph", |d, _| d.select_paragraph()),
    ("left", |d, _| d.move_by(false, false)),
    ("right", |d, _| d.move_by(true, false)),
    ("select left", |d, _| d.move_by(false, true)),
    ("select right", |d, _| d.move_by(true, true)),
    ("select word left", |d, _| d.move_word(false, true)),
    ("select word right", |d, _| d.move_word(true, true)),
    ("word left", |d, _| d.move_word(false, false)),
    ("up", |d, l| {
        go(d, l, false, |l, t, s| l.map.vertical(t, s, s.x, false))
    }),
    ("down", |d, l| {
        go(d, l, false, |l, t, s| l.map.vertical(t, s, s.x, true))
    }),
    ("select up", |d, l| {
        go(d, l, true, |l, t, s| l.map.vertical(t, s, s.x, false))
    }),
    ("select down", |d, l| {
        go(d, l, true, |l, t, s| l.map.vertical(t, s, s.x, true))
    }),
    ("home", |d, l| {
        let part = d.text_around();
        go(d, l, false, |l, t, s| l.map.line_edge(t, s, false, &part))
    }),
    ("end", |d, l| {
        let part = d.text_around();
        go(d, l, false, |l, t, s| l.map.line_edge(t, s, true, &part));
        d.move_to_line_end(d.caret(), false);
    }),
    ("select home", |d, l| {
        let part = d.text_around();
        go(d, l, true, |l, t, s| l.map.line_edge(t, s, false, &part))
    }),
    ("move up", |d, _| _ = d.move_block(false)),
    ("move down", |d, _| _ = d.move_block(true)),
    ("duplicate", |d, _| _ = d.duplicate_block()),
    ("delete paragraph", |d, _| _ = d.delete_block()),
    ("paste a page", |d, _| {
        let html = "<h2>Ti<b>t</b>le</h2><p>a <i>b</i>c</p><ul><li>d</li></ul><table><tr><td>e</td><td>f</td></tr></table>";
        _ = d.paste_html(html, "Title a bc d e f");
    }),
    ("paste a word", |d, _| _ = d.paste_html("<b>g</b>", "g")),
    ("ctrl home", |d, _| d.move_to_edge(false, false)),
    ("ctrl end", |d, _| d.move_to_edge(true, false)),
    ("bold", |d, _| _ = d.toggle(Style::Bold)),
    ("italic", |d, _| _ = d.toggle(Style::Italic)),
    ("size", |d, _| _ = d.set_look(&Look::Size(Some(20.0)))),
    ("heading 1", |d, _| _ = d.set_heading(1)),
    ("heading 2", |d, _| _ = d.set_heading(2)),
    ("normal", |d, _| _ = d.set_heading(0)),
    ("bullets", |d, _| _ = d.toggle_list(ListKind::Bulleted)),
    ("numbers", |d, _| _ = d.toggle_list(ListKind::Numbered)),
    ("center", |d, _| _ = d.set_alignment(Alignment::Center)),
    ("justify", |d, _| _ = d.set_alignment(Alignment::Justified)),
    ("align left", |d, _| _ = d.set_alignment(Alignment::Left)),
    ("highlight", |d, _| _ = d.toggle(Style::Highlight)),
    ("case", |d, _| _ = d.change_case()),
    ("hard space", |d, _| _ = d.hard_space()),
    ("rule", |d, _| _ = d.insert_rule()),
    ("code", |d, _| _ = d.toggle_raw()),
    ("code block", |d, _| _ = d.raw_block()),
    ("quote", |d, _| _ = d.toggle_quote()),
    ("table", |d, _| _ = d.insert_table(2, 2, false, Some(""))),
    ("caption", |d, _| _ = d.caption(None)),
    ("merge", |d, _| _ = d.change_table(TableChange::Merge)),
    ("carry", |d, _| {
        let target = d.text().len() / 3;
        let target = (target..).find(|i| d.text().is_char_boundary(*i)).unwrap();
        _ = d.carry(target, false)
    }),
    ("format", |d, _| {
        let format = d.format();
        d.move_word(true, false);
        _ = d.set_format(&format)
    }),
    ("section up", |d, _| _ = d.move_section(false)),
    ("section down", |d, _| _ = d.move_section(true)),
    ("section deeper", |d, _| _ = d.shift_section(true)),
    ("section back", |d, _| _ = d.shift_section(false)),
    ("signs", |d, _| {
        let group = d.start_group();
        for key in "so $a^2$ *b* _c_ `e` ".chars() {
            let key = key.to_string();
            if d.insert(&key).is_ok() {
                d.read_signs(&key);
            }
        }
        d.end_group(group);
    }),
    ("header row", |d, _| {
        _ = d.set_table_header(!d.has_table_header())
    }),
    ("lines of rows", |d, _| {
        _ = d.set_table_lines(scrptor::tables::Lines::Rows)
    }),
    ("all lines", |d, _| {
        _ = d.set_table_lines(scrptor::tables::Lines::All)
    }),
    ("cell color", |d, _| _ = d.set_cell_color(Some("#e8e8e8"))),
    ("no cell color", |d, _| _ = d.set_cell_color(None)),
    ("list from", |d, _| _ = d.set_list_start(4)),
    ("split", |d, _| _ = d.change_table(TableChange::Split)),
    ("column width", |d, _| _ = d.set_column_width("2cm")),
    ("column right", |d, _| _ = d.align_columns("right")),
    ("row below", |d, _| {
        _ = d.change_table(TableChange::RowBelow)
    }),
    ("contents", |d, _| _ = d.insert_block("#outline()")),
    ("page break", |d, _| _ = d.insert_block("#pagebreak()")),
    ("footnote", |d, _| _ = d.footnote()),
    ("undo", |d, _| _ = d.undo()),
    ("redo", |d, _| _ = d.redo()),
    ("phrase 1. a", |d, _| _ = d.insert("1. a")),
    ("phrase - a = b", |d, _| _ = d.insert("- a = b")),
    ("phrase = a", |d, _| _ = d.insert("= a")),
    ("phrase #1 $5 <a> @b", |d, _| _ = d.insert("#1 $5 <a> @b")),
    ("phrase x_y*z [k] `c` ~", |d, _| {
        _ = d.insert("x_y*z [k] `c` ~")
    }),
    ("phrase http://a.b/c_d, ok", |d, _| {
        _ = d.insert("http://a.b/c_d, ok")
    }),
    ("phrase a//b /* c */ \\d", |d, _| {
        _ = d.insert("a//b /* c */ \\d")
    }),
    ("phrase (a) .b;c", |d, _| _ = d.insert("(a) .b;c")),
    ("phrase / k: v + 2", |d, _| _ = d.insert("/ k: v + 2")),
    ("lines", |d, _| _ = d.paste_plain("one\n\n- two\nthree")),
    ("cut", |d, _| _ = d.cut()),
    ("cut, paste", |d, _| {
        if let Ok(copied) = d.cut() {
            // As from another place: in this one the text only comes back.
            _ = d.paste(&Copied {
                plain: format!("{} ", copied.plain),
                ..copied
            });
        }
    }),
    ("move to the end", |d, _| {
        if let Ok(copied) = d.cut() {
            d.move_to_edge(true, false);
            _ = d.paste(&copied);
        }
    }),
    ("copy after", |d, _| {
        if let (Some(copied), Some(range)) = (d.copy(), d.selection()) {
            d.set_caret(range.end, false);
            _ = d.paste(&copied);
        }
    }),
    ("superscript", |d, _| _ = d.toggle(Style::Superscript)),
    ("underline", |d, _| _ = d.toggle(Style::Underline)),
    ("color", |d, _| {
        _ = d.set_look(&Look::Color(Some("#ff0000".into())))
    }),
    ("clear", |d, _| _ = d.clear_styles()),
    ("link", |d, _| _ = d.set_link("x.org", "site")),
    ("remove link", |d, _| _ = d.remove_link()),
    ("two columns", |d, _| _ = d.set_columns(2)),
    ("one column", |d, _| _ = d.set_columns(1)),
    ("across the page", |d, _| _ = d.set_columns(ACROSS)),
    ("column break", |d, _| _ = d.column_break()),
    ("middle", |d, _| _ = d.set_position(Position::Middle)),
    ("top", |d, _| _ = d.set_position(Position::Top)),
    ("align right", |d, _| _ = d.set_alignment(Alignment::Right)),
    ("shift tab", |d, _| {
        _ = if d.in_table() && d.list_kind().is_none() {
            d.next_cell(true)
        } else if d.list_kind().is_some() {
            d.change_level(false)
        } else {
            d.tab(true)
        }
    }),
    ("column after", |d, _| {
        _ = d.change_table(TableChange::ColumnAfter)
    }),
    ("delete row", |d, _| {
        _ = d.change_table(TableChange::DeleteRow)
    }),
    ("delete column", |d, _| {
        _ = d.change_table(TableChange::DeleteColumn)
    }),
    ("delete table", |d, _| {
        _ = d.change_table(TableChange::DeleteTable)
    }),
    ("top of page", |d, _| _ = d.set_placement(None, "top")),
    ("no figure", |d, _| _ = d.leave_figure(None)),
    ("formula", |d, _| {
        if let Ok(range) = d.insert_formula(false) {
            assert_eq!(&d.text()[range], "$x$");
        }
    }),
    ("formula alone", |d, _| {
        if let Ok(range) = d.insert_formula(true) {
            assert_eq!(&d.text()[range], "$ x $");
        }
    }),
    ("reference", |d, _| {
        if let Some(place) = d.places().first() {
            _ = d.insert_reference(place);
        }
    }),
    ("font", |d, _| {
        _ = d.set_look(&Look::Font(Some("Libertinus Serif".into())))
    }),
    ("no size", |d, _| _ = d.set_look(&Look::Size(None))),
    ("cells", |d, _| _ = d.paste_plain("a*\t1\nb\t2\n")),
    ("items", |d, _| _ = d.paste_plain("•\tone\no\ttwo\nthree")),
    ("correct", |d, _| {
        if let Some(range) = d.selection() {
            _ = d.correct(&range, "right");
        }
    }),
    ("sort", |d, _| _ = d.sort(false)),
    ("sort down", |d, _| _ = d.sort(true)),
    ("join paragraphs", |d, _| _ = d.join_paragraphs()),
    ("select all", |d, _| d.select_all()),
    ("click", |d, l| click(d, l, 7919, false)),
    ("click elsewhere", |d, l| click(d, l, 104_729, false)),
    ("select to a click", |d, l| click(d, l, 31, true)),
    ("select word", |d, _| d.select_word()),
    ("replace e", |d, _| {
        let query = scrptor::search::Query {
            text: "e".into(),
            match_case: true,
            whole_words: false,
        };
        _ = d.replace_all(&query, "* #");
    }),
];

/// A letter on the page: what it is, its size in tenths, whether it is bold, slanted.
type Letter = (char, i64, bool, bool);

fn letters(layout: &Layout) -> Vec<Letter> {
    fn walk(frame: &Frame, out: &mut Vec<Letter>) {
        for (_, item) in frame.items() {
            match item {
                FrameItem::Group(group) => walk(&group.frame, out),
                FrameItem::Text(text) => {
                    let variant = text.font.info().variant;
                    let size = (text.size.to_pt() * 10.0).round() as i64;
                    let bold = variant.weight.to_number() >= 600;
                    let slanted = variant.style != typst::text::FontStyle::Normal;
                    let seen = text
                        .text
                        .chars()
                        .filter(|c| !c.is_whitespace() && *c != PLACEHOLDER && *c != '.');
                    out.extend(seen.map(|c| (c, size, bold, slanted)));
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for page in layout.document.pages() {
        walk(&page.frame, &mut out);
    }
    out
}

fn plain(letters: &[Letter]) -> String {
    letters.iter().map(|l| l.0).collect()
}

fn sorted(all: &[Letter]) -> Vec<char> {
    let mut all: Vec<_> = all
        .iter()
        .map(|l| l.0)
        .filter(|c| c.is_alphabetic())
        // Some documents have the titles in capitals.
        .flat_map(char::to_lowercase)
        .collect();
    all.sort_unstable();
    all
}

/// Lays out, or the error.
fn look(engine: &mut Engine, doc: &Document) -> Result<Layout, String> {
    engine.layout(doc)
}

/// The labels in the code, also where the page has nothing to be of.
fn count_labels(node: &typst::syntax::SyntaxNode) -> usize {
    usize::from(node.kind() == SyntaxKind::Label) + node.children().map(count_labels).sum::<usize>()
}

/// What is wrong after `command`, if anything.
fn judge(
    engine: &mut Engine,
    doc: &mut Document,
    before: &Layout,
    command: &Command,
) -> Result<Layout, String> {
    let (name, run) = *command;
    let old_text = doc.text().to_owned();
    let old = letters(before);
    let selected = doc.selection();
    let selected_words: String = doc
        .selected_ranges()
        .iter()
        .map(|r| &doc.text()[r.clone()])
        .collect();
    let old_caret = doc.caret();
    let had = doc.has_style(match name {
        "bold" => Style::Bold,
        "italic" => Style::Italic,
        "underline" => Style::Underline,
        _ => Style::Superscript,
    });
    let source = Source::detached(old_text.clone());
    let labels = |doc: &Document| doc.places().iter().filter(|p| p.label.is_some()).count();
    let written = |doc: &Document| count_labels(Source::detached(doc.text()).root());
    let (old_labels, old_written) = (labels(doc), written(doc));
    let gone = |doc: &Document| labels(doc) < old_labels || written(doc) < old_written;
    let run = std::panic::AssertUnwindSafe(|| run(doc, before));
    if std::panic::catch_unwind(run).is_err() {
        return Err(format!("{name}: crashes"));
    }
    if doc.text().get(doc.caret()..).is_none() {
        return Err(format!("{name}: the caret is out of the text"));
    }
    let after = look(engine, doc).map_err(|e| {
        let missing = |e: &str| e.starts_with("cannot reference") || e.starts_with("label `");
        // The heading or the figure of a reference is gone: the writer wanted it.
        if e.split("; ").all(missing) && (gone(doc) || selected.is_some()) {
            return String::new();
        }
        // It was already so.
        let mut old = Document::new(&old_text);
        // Without the mark of the caret, a label can have nothing to be of.
        old.set_caret(old_text.len(), false);
        if e.split("; ").all(missing) && look(engine, &old).is_err() {
            return String::new();
        }
        format!("{name}: does not compile ({e})")
    })?;
    let new = letters(&after);
    let fail = |what: &str| Err(format!("{name}: {what}"));

    let hidden = after.map.locate(doc.text(), doc.caret(), None).is_none();
    // Line after line, the arrows get to an end.
    if let Some(start) = after.map.locate(doc.text(), doc.caret(), None) {
        for down in [true, false] {
            let (mut spot, mut seen) = (start, Vec::new());
            while let Some((_, at)) = after.map.step(doc.text(), spot, start.x, down) {
                if seen.contains(&at) {
                    return fail("the arrows go around in circles");
                }
                seen.push(at);
                spot = at;
            }
        }
    }
    let written = (0..after.document.pages().len())
        .any(|page| after.map.cells(page).iter().any(|c| c.editable));
    let lost = written && after.map.nearest(doc.text(), doc.caret()).is_none();
    if hidden && (doc.selection().is_none() || lost) {
        return fail("the caret is not on the page");
    }
    // Whether there are words to go to on one side.
    let words_on = |left: bool| {
        (0..before.document.pages().len()).any(|page| {
            before.map.cells(page).iter().any(|c| {
                let side = if left {
                    c.range.end <= old_caret
                } else {
                    c.range.start >= old_caret
                };
                side && c.editable && old_text[c.range.clone()].chars().any(char::is_alphanumeric)
            })
        })
    };
    // The edges of notes, captions and cells: deleting stops there.
    let closed = {
        let root = typst::syntax::LinkedNode::new(source.root());
        let edge = if name == "backspace" {
            scrptor::syntax::before(&root, old_caret)
        } else {
            scrptor::syntax::after(&root, old_caret)
        };
        doc.in_footnote()
            || doc.in_raw() == Some(true)
            || doc.in_table()
            || edge.is_some_and(|l| {
                matches!(l.kind(), SyntaxKind::LeftBracket | SyntaxKind::RightBracket)
            })
    };
    let count = |all: &[Letter], c: char| all.iter().filter(|l| l.0 == c).count();
    match name {
        // Letters of a heading are also in the table of contents.
        "type" if selected.is_none() => {
            let more = count(&new, 'w').saturating_sub(count(&old, 'w'));
            if more == 0 {
                return fail("the letter does not appear");
            }
            // Words divided at the end of a line can change too.
            let without = |all: &[Letter]| plain(all).replace(['w', '-', '\u{2010}'], "");
            if !old_text.contains("outline") && without(&new) != without(&old) {
                return fail("other text changes");
            }
            let mut back = doc.clone();
            _ = back.backspace();
            let again = look(engine, &back).map_err(|e| format!("type, backspace: {e}"))?;
            if letters(&again) != old {
                return fail("backspace after it does not go back to the same page");
            }
        }
        phrase if phrase.starts_with("phrase ") => {
            let typed = &phrase["phrase ".len()..];
            let letters = |c: &char| !c.is_whitespace() && !matches!(c, '.' | '-');
            // The letters of the selection went away.
            let gone = if selected.is_some() { 0 } else { usize::MAX };
            if gone > 0 && !old_text.contains("outline") && !old_text.contains("+ ") {
                for c in typed.chars().filter(letters) {
                    let times = typed.chars().filter(|t| *t == c).count();
                    if count(&new, c) != count(&old, c) + times {
                        return fail(&format!("{c} is not on the page as it was typed"));
                    }
                }
            }
        }
        "cut" if selected.is_some() && doc.text() != old_text => {
            let mut back = Document::new(&old_text);
            let range = selected.clone().unwrap_or_default();
            back.set_caret(range.start, false);
            back.set_caret(range.end, true);
            // Without the formats that were not used.
            let text = back.text().to_owned();
            if let Ok(copied) = back.cut()
                && (back.paste(&copied).is_err() || back.text() != text)
            {
                return fail("pasted in the same place, it does not come back");
            }
        }
        // In code the words are pasted without their formats.
        "cut, paste" if selected.is_some() && doc.in_raw().is_none() => {
            if !old_text.contains("outline") && sorted(&new) != sorted(&old) {
                return fail("the words change");
            }
            let paragraphs = |t: &str| t.split("\n\n").filter(|p| !p.trim().is_empty()).count();
            // From the middle of a note or of a cell to the text around, the place to paste
            // is not inside of it any more.
            if !selected_words.contains(['[', ']'])
                && paragraphs(doc.text()) != paragraphs(&old_text)
            {
                return fail("paragraphs are joined or divided");
            }
        }
        "enter" if selected.is_none() => {
            if doc.text() == old_text {
                return fail("nothing happens");
            }
            if !old_text.contains("outline")
                && plain(&new).replace(['•', '‣'], "") != plain(&old).replace(['•', '‣'], "")
                && !old_text.contains("+ ")
                && !old_text.contains("4. ")
                // The heading left above has a number too.
                && !old_text.contains("numbering")
            {
                return fail("text appears or disappears");
            }
            let mut on = doc.clone();
            _ = on.insert("w");
            let written = look(engine, &on).map_err(|e| format!("enter, type: {e}"))?;
            if count(&letters(&written), 'w') <= count(&new, 'w') {
                return fail("a letter typed after it does not appear");
            }
        }
        "backspace" | "delete" if selected.is_none() => {
            // The box made by a function of the document is not left with its words.
            // Nor does a line come in the comment above it.
            let above = old_text[..old_caret].trim_end();
            let comment = above.lines().last().is_some_and(|l| l.starts_with("//"));
            let boxed = name == "backspace" && (above.ends_with('[') || comment);
            if doc.text() == old_text
                && doc.selection().is_none()
                && doc.caret() == old_caret
                && !boxed
                && !closed
                && words_on(name == "backspace")
            {
                return fail("nothing happens");
            }
            if !old_text.contains("outline")
                && !old_text.contains("+ ")
                && plain(&old).replace(['•', '‣'], "").chars().count()
                    > plain(&new).replace(['•', '‣'], "").chars().count() + 1
                && !old_text.contains("footnote")
            {
                return fail("more than a letter disappears");
            }
        }
        "left" | "right" if selected.is_none() => {
            if doc.text() != old_text {
                // A format that was not used went away.
            } else if doc.caret() == old_caret {
                if !doc.in_footnote() && words_on(name == "left") {
                    return fail("the caret does not move");
                }
            } else {
                let spot = |l: &Layout, d: &str, c| l.map.locate(d, c, None);
                let (a, b) = (
                    spot(before, &old_text, old_caret),
                    spot(&after, doc.text(), doc.caret()),
                );
                // An empty paragraph closes when the caret leaves it.
                let phantom = (old_text[..old_caret].ends_with('\n') || old_caret == 0)
                    && old_text[old_caret..]
                        .trim_start_matches(' ')
                        .starts_with('\n');
                // The last line of a note is always at the bottom of the page.
                if a == b && !phantom && doc.alignment() == Alignment::Left && !doc.in_footnote() {
                    return fail("the caret moves in the text but not on the page");
                }
            }
        }
        "bold" | "italic" | "size" | "heading 1" | "heading 2" | "normal" | "bullets"
        | "numbers" | "center" | "justify" | "align left" | "align right" | "quote" | "sort"
        | "sort down" => {
            if !old_text.contains("outline") && sorted(&new) != sorted(&old) {
                return fail("the words change");
            }
            if name.starts_with("heading")
                && selected.is_none()
                && doc.text() != old_text
                && doc.heading_level() == 0
            {
                return fail("the paragraph is not a heading");
            }
            if name == "center"
                && selected.is_none()
                && doc.text() != old_text
                && doc.alignment() != Alignment::Center
            {
                return fail("the paragraph is not centered");
            }
            if selected.is_none() && !name.starts_with("select") && doc.selection().is_some() {
                return fail("something is selected");
            }
            if selected.is_some()
                && matches!(name, "bold" | "italic" | "size")
                && doc.text() != old_text
            {
                let changed = old.iter().zip(&new).filter(|(a, b)| a != b).count();
                let inside = selected_words
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .count();
                // A reference takes the format, and its words are more than its code.
                let inside = inside + 6 * selected_words.matches('@').count();
                if !old_text.contains("outline")
                    && old.len() == new.len()
                    && changed > inside
                    && !old_text.contains("#super")
                    // A format is for the whole of an address.
                    && !old_text.contains("://")
                {
                    return fail("letters that were not selected change");
                }
            }
        }
        _ => {}
    }
    // Everything that is not typing goes back with one command.
    let typing = ["cut", "cut, paste", "move to the end", "copy after"].contains(&name)
        || ["type", "word", "space", "undo", "redo"].contains(&name)
        || name.starts_with("phrase");
    let unused = [
        "``",
        "**",
        "__",
        ")[]",
        "strong[]",
        "emph[]",
        "super[]",
        "underline[]",
        "highlight[]",
        "smallcaps[]",
    ];
    // The place to write left by the last command goes away with the caret.
    let closed = match (
        old_text[..old_caret].ends_with("\n\n"),
        &old_text[old_caret..],
    ) {
        (true, rest) if rest.starts_with("\n\n") => {
            format!("{}{rest}", &old_text[..old_caret - 2])
        }
        _ => old_text.clone(),
    };
    let edited = doc.text() != old_text && doc.text() != closed;
    if !typing && edited && !unused.iter().any(|u| old_text.contains(u)) {
        let mut back = doc.clone();
        back.undo();
        // Letters deleted one after the other come back together, and go with Redo.
        let mut again = back.clone();
        let more = matches!(name, "backspace" | "delete")
            && selected.is_none()
            && back.text().len() > old_text.len()
            && again.redo()
            && again.text() == doc.text();
        if back.text() != old_text && back.text() != closed && !more {
            return fail("one undo is not enough");
        }
    }
    if let Some(style) = match name {
        "bold" => Some(Style::Bold),
        "italic" => Some(Style::Italic),
        "underline" => Some(Style::Underline),
        "superscript" => Some(Style::Superscript),
        _ => None,
    } && selected.is_some()
        && doc.text() != old_text
        && doc.has_style(style) == had
    {
        return fail("the style of the selection is the same as before");
    }
    Ok(after)
}

/// Runs a sequence; the failure and how many commands it took.
fn attempt(
    engine: &mut Engine,
    start: &Start,
    sequence: &[usize],
) -> Option<(usize, String, String)> {
    let mut doc = Document::new(&start.0);
    if let Some(caret) = start.1 {
        doc.set_caret(caret, false);
    }
    let mut layout = look(engine, &doc).expect("the start compiles");
    for (i, &command) in sequence.iter().enumerate() {
        let before = doc.text().to_owned();
        let caret = doc.caret();
        if std::env::var_os("EDITING_TRACE").is_some() {
            // The last line of a thread that hangs says where.
            let id = std::thread::current().id();
            eprintln!("{id:?} {} {before:?} {caret}", COMMANDS[command].0);
        }
        match judge(engine, &mut doc, &layout, &COMMANDS[command]) {
            Ok(after) => layout = after,
            Err(problem) if problem.is_empty() => return None,
            Err(problem) => {
                let show = |text: &str, caret: usize, other: usize| {
                    // Of a long document only what is around the changes.
                    let from = caret.min(other).saturating_sub(200);
                    let to = (caret.max(other) + 200).min(text.len());
                    let from = text.floor_char_boundary(from);
                    let to = text.ceil_char_boundary(to);
                    format!("{}|{}", &text[from..caret], &text[caret..to])
                };
                let seen = format!(
                    "{:?}\n      to {:?}",
                    show(&before, caret, doc.caret()),
                    show(doc.text(), doc.caret(), caret),
                );
                return Some((i + 1, problem, seen));
            }
        }
    }
    None
}

/// Takes away the commands that are not needed to see the same problem.
fn reduce(
    engine: &mut Engine,
    start: &Start,
    mut sequence: Vec<usize>,
    problem: &str,
) -> Vec<usize> {
    let mut i = 0;
    while i < sequence.len() {
        let mut shorter = sequence.clone();
        shorter.remove(i);
        match attempt(engine, start, &shorter) {
            Some((len, p, _)) if p == problem => {
                shorter.truncate(len);
                sequence = shorter;
                i = 0;
            }
            _ => i += 1,
        }
    }
    sequence
}

#[test]
fn commands_do_what_is_expected() {
    let seconds = std::env::var("EDITING_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok());
    let sequences = if seconds.is_some() { usize::MAX } else { 60 };
    let end = Instant::now() + Duration::from_secs(seconds.unwrap_or(3600));
    let salt: u64 = std::env::var("EDITING_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    type Found = BTreeMap<String, (usize, Vec<String>)>;
    let search = |thread: u64| -> (usize, Found) {
        let file = std::env::var_os("EDITING_FILE").map(std::path::PathBuf::from);
        let mut engine = Engine::new(file.as_deref());
        let text = file.map(|f| {
            let content = std::fs::read_to_string(f).expect("a document");
            let mut text = scrptor::files::Shape::read(&content).1;
            // One long page without divided words: headers and hyphens that come and go
            // would look like changes of the text.
            for (rule, plain) in [
                ("paper: \"a4\"", "width: 21cm, height: auto"),
                ("paper: \"a5\"", "width: 14.8cm, height: auto"),
                ("justify: true", "justify: false"),
                ("hyphenate: true", "hyphenate: false"),
            ] {
                text = text.replace(rule, plain);
            }
            text
        });
        // Any place where a click puts the caret.
        let places: Vec<usize> = text
            .iter()
            .flat_map(|text| {
                let layout = look(&mut engine, &Document::new(text)).expect("the file compiles");
                let pages = 0..layout.document.pages().len();
                let cells = pages.flat_map(|page| layout.map.cells(page).to_vec());
                let cells = cells.filter(|c| c.editable);
                cells.map(|c| c.range.start).collect::<Vec<_>>()
            })
            .collect();
        let mut found = Found::new();
        let mut seed = (thread + 1) * 0x9E37_79B9 * salt;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut done = 0;
        while done < sequences && Instant::now() < end {
            done += 1;
            let start = match &text {
                Some(text) => Start(text.clone(), Some(places[next(places.len())])),
                None => Start(STARTS[next(STARTS.len())].to_owned(), None),
            };
            let sequence: Vec<usize> = (0..12).map(|_| next(COMMANDS.len())).collect();
            if let Some((len, problem, _)) = attempt(&mut engine, &start, &sequence) {
                let known = found.entry(problem.clone()).or_default();
                known.0 += 1;
                if known.1.len() >= 3 {
                    continue;
                }
                let short = reduce(&mut engine, &start, sequence[..len].to_vec(), &problem);
                let (_, _, seen) = attempt(&mut engine, &start, &short).expect("still fails");
                let names: Vec<_> = short.iter().map(|&c| COMMANDS[c].0).collect();
                let line = format!("{names:?}\n    from {seen}");
                if !known.1.contains(&line) {
                    known.1.push(line);
                }
            }
        }
        (done, found)
    };
    let results: Vec<_> = std::thread::scope(|scope| {
        let search = &search;
        let threads: Vec<_> = (0..4).map(|t| scope.spawn(move || search(t))).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let mut all = Found::new();
    let mut done = 0;
    for (n, found) in results {
        done += n;
        for (problem, (times, lines)) in found {
            let known = all.entry(problem).or_default();
            known.0 += times;
            known.1.extend(lines);
        }
    }
    println!("{done} sequences");
    let mut report = String::new();
    for (problem, (times, mut lines)) in all {
        lines.sort_by_key(String::len);
        lines.truncate(4);
        report += &format!("\n{problem} ({times})\n  {}\n", lines.join("\n  "));
    }
    assert!(report.is_empty(), "{report}");
}
