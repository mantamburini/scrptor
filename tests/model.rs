//! Editing operations, checked on the resulting Typst text.
//! In the examples `|` is the caret and `[[`..`]]` the selection.

use editor_typ::model::{Document, Refusal};
use editor_typ::syntax::Style;

fn open(marked: &str) -> Document {
    if let Some(a) = marked.find("[[") {
        let text = marked.replacen("[[", "", 1);
        let b = text.find("]]").unwrap();
        let mut doc = Document::new(&text.replacen("]]", "", 1));
        doc.set_caret(a, false);
        doc.set_caret(b, true);
        return doc;
    }
    let at = marked.find('|').expect("caret");
    let mut doc = Document::new(&marked.replacen('|', "", 1));
    doc.set_caret(at, false);
    doc
}

fn show(doc: &Document) -> String {
    let mut text = doc.text().to_owned();
    text.insert(doc.caret(), '|');
    text
}

#[track_caller]
fn check(from: &str, action: impl FnOnce(&mut Document), to: &str) {
    let mut doc = open(from);
    let original = doc.text().to_owned();
    action(&mut doc);
    assert_eq!(show(&doc), to, "from {from:?}");
    while doc.undo() {}
    assert_eq!(doc.text(), original, "undo from {from:?}");
}

fn typed(text: &'static str) -> impl FnOnce(&mut Document) {
    move |d| {
        let _ = d.insert(text);
    }
}

fn enter(d: &mut Document) {
    let _ = d.enter();
}

fn backspace(d: &mut Document) {
    let _ = d.backspace();
}

fn delete(d: &mut Document) {
    let _ = d.delete_forward();
}

fn bold(d: &mut Document) {
    let _ = d.toggle(Style::Bold);
}

fn italic(d: &mut Document) {
    let _ = d.toggle(Style::Italic);
}

fn right(d: &mut Document) {
    d.move_by(true, false);
}

fn left(d: &mut Document) {
    d.move_by(false, false);
}

#[test]
fn typing_is_literal() {
    check("a|", typed("b c"), "ab c|");
    check(
        "a |",
        typed("#x *y* _z_ $5 <k> @me [q]"),
        "a \\#x \\*y\\* \\_z\\_ \\$5 \\<k> \\@me \\[q\\]|",
    );
    check("|", typed("- a"), "\\- a|");
    check("|", typed("= a"), "\\= a|");
    check("|", typed("+ a"), "\\+ a|");
    check("|", typed("1. a"), "1\\. a|");
    check("a|", typed(" // b"), "a /\\/ b|");
    check("a |", typed("https://x.it/a_b c"), "a https://x.it/a_b c|");
    check("a - b|", typed(" = c"), "a - b = c|");
}

#[test]
fn spaces_do_not_pile_up() {
    check("a |", typed(" "), "a |");
    check("a| b", typed(" "), "a |b");
}

#[test]
fn enter_makes_paragraphs() {
    check("a|b", enter, "a\n\n|b");
    check("a| b", enter, "a\n\n|b");
    check("a\n\n|", enter, "a\n\n|");
    check("= T|", enter, "= T\n\n|");
    check("a *b|c* d", enter, "a *b*\n\n*|c* d");
    check("a *b|*", enter, "a *b*\n\n|");
}

#[test]
fn enter_in_lists() {
    check("- a|", enter, "- a\n- |");
    check("- a|b", enter, "- a\n- |b");
    check("- a\n  - b|", enter, "- a\n  - b\n  - |");
    check("1. a|", enter, "1. a\n2. |");
    check("+ a|", enter, "+ a\n+ |");
    check(
        "- a|",
        |d| {
            enter(d);
            enter(d)
        },
        "- a\n\n|",
    );
    check(
        "- a|",
        |d| {
            enter(d);
            enter(d);
            typed("b")(d)
        },
        "- a\n\nb|",
    );
}

#[test]
fn backspace_works_on_what_is_seen() {
    check("ab|", backspace, "a|");
    check("e\u{301}|", backspace, "|");
    check("a \\#|", backspace, "a |");
    check("a\n\n|b", backspace, "a|b");
    check("= |T", backspace, "|T");
    check("a\n- |b", backspace, "a\n\n|b");
    check("a *b|* c", backspace, "a | c");
    check("a *bc|* c", backspace, "a *b|* c");
    check("#strong[ab]|c", backspace, "#strong[a|]c");
    check("*b* |c", backspace, "#strong[b|]c");
}

#[test]
fn code_is_never_damaged() {
    for text in [
        "#set text(lang: \"it\")\n\n|a",
        "#outline()\n\n|a",
        "$x$\n\n|a",
    ] {
        let mut doc = open(text);
        assert_eq!(doc.backspace(), Err(Refusal::Code), "{text}");
        assert_eq!(show(&doc), text);
    }
    check("a|#footnote[n] b", delete, "a|#footnote[n] b");
    check(
        "a[[b\n\n#set text(red)\n\nc]]d",
        backspace,
        "a|#set text(red)\n\nd",
    );
}

#[test]
fn delete_forward() {
    check("a|bc", delete, "a|c");
    check("a|\n\nb", delete, "a|b");
    check("a |*b* c", delete, "a | c");
}

#[test]
fn deletion_does_not_create_lists() {
    check("[[a ]]- b", backspace, "|\\- b");
    check("[[a ]]= b", backspace, "|\\= b");
}

#[test]
fn selection_deletion() {
    check("a[[b *c]]d* e", backspace, "a|#strong[d] e");
    check("a [[b\n\n= T]]it", backspace, "a |it");
    check("a [[*b*]] c", backspace, "a | c");
    check("a [[b]] c", typed("x"), "a x| c");
}

#[test]
fn bold_on_selection() {
    check("a [[b]] c", bold, "a *b|* c");
    check("a [[b ]]c", bold, "a *b* |c");
    check("a[[b]]c", bold, "a#strong[b|]c");
    check("[[a\n\n- b\n\n= c]]", bold, "*a*\n\n- *b*\n\n= *c|*");
    check("a [[b _c_ d]]", bold, "a *b _c_ d|*");
    check("a [[b *c* d]]", bold, "a *b c d|*");
    check("a [[b _c]] d_", bold, "a *b* _*c|* d_");
}

#[test]
fn bold_off_selection() {
    check("a *[[b]]* c", bold, "a b| c");
    check("a *b [[c]] d*", bold, "a *b* c| *d*");
    check("*a[[b]]c*", bold, "#strong[a]b|#strong[c]");
    check("#strong[[[a]]]b", bold, "a|b");
}

#[test]
fn bold_while_typing() {
    check(
        "a |",
        |d| {
            bold(d);
            typed("b")(d);
            bold(d);
            typed(" c")(d)
        },
        "a *b* c|",
    );
    check(
        "a|",
        |d| {
            bold(d);
            typed("b")(d);
            bold(d);
            typed("c")(d)
        },
        "a#strong[b]c|",
    );
    check(
        "a |",
        |d| {
            bold(d);
            italic(d);
            typed("b")(d)
        },
        "a *_b|_*",
    );
    check(
        "a |",
        |d| {
            bold(d);
            bold(d)
        },
        "a |",
    );
    check("pa|ne", bold, "*pa|ne*");
    // Turned on, then moved away: nothing is left in the file.
    check(
        "ab |",
        |d| {
            bold(d);
            d.set_caret(0, false)
        },
        "|ab ",
    );
}

#[test]
fn typing_next_to_bold_keeps_it_bold() {
    check("x |*b*", typed("a"), "x a|#strong[b]");
    check("|*b*", typed("a"), "*a|b*");
}

#[test]
fn arrows_follow_what_is_seen() {
    let walk = |text: &str| {
        let mut doc = Document::new(text);
        let mut forward = vec![doc.caret()];
        loop {
            right(&mut doc);
            if forward.last() == Some(&doc.caret()) {
                break;
            }
            forward.push(doc.caret());
            assert!(forward.len() < 100, "loop in {text:?}: {forward:?}");
        }
        let mut backward = vec![doc.caret()];
        loop {
            left(&mut doc);
            if backward.last() == Some(&doc.caret()) {
                break;
            }
            backward.push(doc.caret());
            assert!(backward.len() < 100, "loop in {text:?}: {backward:?}");
        }
        backward.reverse();
        assert_eq!(forward, backward, "asymmetric in {text:?}");
        forward
    };
    assert_eq!(walk("ab c"), [0, 1, 2, 3, 4]);
    assert_eq!(walk("a *b* c"), [0, 1, 2, 4, 6, 7]);
    assert_eq!(walk("a\n\nb"), [0, 1, 3, 4]);
    assert_eq!(walk("a\n\n= T\n\n- x\n- y"), [0, 1, 5, 6, 10, 11, 14, 15]);
    assert_eq!(walk("a \\# “è”"), [0, 1, 2, 4, 5, 8, 10, 13]);
    assert_eq!(walk("#set text(red)\n\nab"), [16, 17, 18]);
    walk("a\n\n*b* c\n\n_d_");
    walk("a #footnote[n] b\n\n#outline()\n\nc $x$ d");
}

#[test]
fn undo_groups_typing_by_word() {
    let mut doc = open("|");
    doc.insert("uno due").unwrap();
    assert!(doc.is_modified());
    doc.undo();
    assert_eq!(doc.text(), "uno ");
    doc.redo();
    assert_eq!(doc.text(), "uno due");
    doc.undo();
    doc.undo();
    assert_eq!(doc.text(), "");
    assert!(!doc.is_modified());
}

#[test]
fn saved_state_is_tracked() {
    let mut doc = open("a|");
    doc.insert("b").unwrap();
    doc.mark_saved();
    assert!(!doc.is_modified());
    doc.insert("c").unwrap();
    assert!(doc.is_modified());
    doc.undo();
    assert!(!doc.is_modified());
    doc.undo();
    doc.insert("x").unwrap();
    assert!(doc.is_modified());
    doc.undo();
    assert!(doc.is_modified());
}

/// Random operations: the text stays valid and undo always goes back.
#[test]
fn random_editing_is_safe() {
    let start = "#set text(lang: \"it\")\n#let nota(x) = [*#x*]\n\n= Titolo\n\nUn *testo* con _vari
stili_ e #nota[codice] e $x^2$.\n\n- uno\n- due *tre*\n  - quattro\n\n#figure([x], caption: [y])\n\nFine#footnote[Nota.]";
    let mut seed = 12345u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for _ in 0..150 {
        let mut doc = Document::new(start);
        for _ in 0..40 {
            let before = doc.text().to_owned();
            let action = next(12);
            match action {
                0 | 1 => drop(doc.insert(["a", " ", "*", "=", "è", "1.", "/"][next(7) as usize])),
                2 => drop(doc.enter()),
                3 => drop(doc.backspace()),
                4 => drop(doc.delete_forward()),
                5 => drop(doc.toggle(Style::Bold)),
                6 => drop(doc.toggle(Style::Italic)),
                7 => doc.move_by(next(2) == 0, next(2) == 0),
                8 => doc.move_word(next(2) == 0, next(2) == 0),
                9 => drop(doc.line_break()),
                _ => {
                    let at = next(before.len() as u64 + 1) as usize;
                    if let Some(at) = (at..=before.len()).find(|i| before.is_char_boundary(*i)) {
                        doc.set_caret(at, action == 11);
                    }
                }
            }
            let source = typst::syntax::Source::detached(doc.text());
            assert!(
                !source.root().diagnosis().errors,
                "{action}: {before:?} -> {:?}",
                doc.text()
            );
            assert!(doc.text().is_char_boundary(doc.caret()));
            assert!(
                doc.text().contains("#let nota(x)"),
                "{action}: {before:?} -> {:?}",
                doc.text()
            );
        }
        while doc.undo() {}
        assert_eq!(doc.text(), start);
    }
}
