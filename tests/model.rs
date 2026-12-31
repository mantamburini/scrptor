//! Editing operations, checked on the resulting Typst text.
//! In the examples `|` is the caret and `[[`..`]]` the selection.

use scrptor::model::{ACROSS, Alignment, Copied, Document, ListKind, Look, Position, Refusal};
use scrptor::search::Query;
use scrptor::syntax::Style;
use scrptor::tables::{Lines, TableChange};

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

/// Pastes as from another place: what is cut and pasted where it was only comes back.
#[track_caller]
fn paste(d: &mut Document, copied: &Copied) {
    let plain = format!("{} ", copied.plain);
    let typst = copied.typst.clone();
    d.paste(&Copied { plain, typst }).unwrap();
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
    check("a| b", typed(" "), "a | b");
}

#[test]
fn enter_makes_paragraphs() {
    check("a|b", enter, "a\n\n|b");
    check("a| b", enter, "a\n\n|b");
    check("a\n\n|", enter, "a\n\n~\n\n|");
    check("= T|", enter, "= T\n\n|");
    check("a *b|c* d", enter, "a *b*\n\n*|c* d");
    check("a *b|*", enter, "a *b*\n\n*|*");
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
fn words_added_in_the_middle_keep_their_spaces() {
    check("one| two", typed(" and a half"), "one and a half| two");
    check("one |two", typed("and "), "one and |two");
}

#[test]
fn backspace_works_on_what_is_seen() {
    check("ab|", backspace, "a|");
    check("e\u{301}|", backspace, "|");
    check("a \\#|", backspace, "a |");
    check("a\n\n|b", backspace, "a|b");
    check("= |T", backspace, "|T");
    check("a\n- |b", backspace, "a\n\n|b");
    // The format stays on for the next letter.
    check("a *b|* c", backspace, "a *|* c");
    check("a *|* c", backspace, "a| c");
    check("a *bc|* c", backspace, "a *b|* c");
    check("#strong[ab]|c", backspace, "#strong[a|]c");
    check("*b* |c", backspace, "#strong[b|]c");
}

#[test]
fn code_is_never_damaged() {
    for text in [
        "#set text(lang: \"en\")\n\n|a",
        "#outline()\n\n|a",
        "$ x $\n\n|a",
    ] {
        let mut doc = open(text);
        // At most it is selected: only a second key would delete it.
        let selected = doc.backspace().is_ok();
        assert_eq!(selected, !text.starts_with("#set"), "{text}");
        assert_eq!(format!("{}|a", doc.text().trim_end_matches('a')), text);
    }
    check("|\n\n#align(center)[b]", delete, "#align(center)[|b]");
    check(
        "a|#footnote[n]",
        |d| d.move_by(true, false),
        "a#footnote[n]|",
    );
    check("a|#footnote[n] b", delete, "a#footnote[n]| b");
    check(
        "a[[b\n\n#set text(red)\n\nc]]d",
        backspace,
        "a|\n\n#set text(red)\n\nd",
    );
}

#[test]
fn delete_forward() {
    check("a|bc", delete, "a|c");
    check("a|\n\nb", delete, "a|b");
    check("a |*b* c", delete, "a *|* c");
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
fn styles_inside_styles() {
    check("*_[[ab]]_*", bold, "_ab|_");
    check("*_[[a]]b_*", bold, "_a|#strong[b]_");
    check("*a _b [[c]]_*", bold, "*a* _*b* c|_");
    check("_*a [[b]] c*_", italic, "*_a_ b| _c_*");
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
    check("br|ead", bold, "*br|ead*");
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
    doc.insert("one two").unwrap();
    assert!(doc.is_modified());
    doc.undo();
    assert_eq!(doc.text(), "one ");
    doc.redo();
    assert_eq!(doc.text(), "one two");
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

fn style(style: Style) -> impl FnOnce(&mut Document) {
    move |d| _ = d.toggle(style)
}

fn clear(d: &mut Document) {
    let _ = d.clear_styles();
}

#[test]
fn other_styles() {
    use Style::{Strike, Subscript, Superscript, Underline};
    check("a [[b]] c", style(Underline), "a #underline[b|] c");
    check("[[a]](s)", style(Underline), "#underline[a|]\\(s)");
    check("[[a]].b", style(Strike), "#strike[a|]\\.b");
    check("[[a]].", style(Strike), "#strike[a|].");
    check("m[[2]]", style(Superscript), "m#super[2|]");
    check("H[[2]]O", style(Subscript), "H#sub[2|]O");
    check("a #underline[[[b]]] c", style(Underline), "a b| c");
    check(
        "#underline[a [[b]] c]",
        style(Underline),
        "#underline[a] b| #underline[c]",
    );
    check(
        "a |",
        |d| {
            style(Underline)(d);
            typed("b")(d);
            style(Underline)(d);
            typed(" c")(d)
        },
        "a #underline[b] c|",
    );
    check("a [[b #underline[c] d]]", bold, "a *b #underline[c] d|*");
    check("a[[b]](c)", bold, "a#strong[b|]\\(c)");
}

#[test]
fn clearing_styles() {
    check("a [[*b _c_* #underline[d]]] e", clear, "a b c d| e");
    check("*a [[b]] c*", clear, "*a* b| *c*");
    check("a *_b|c_*", clear, "a b|c");
    assert_eq!(open("a [[b]]").clear_styles(), Err(Refusal::Nothing));
}

fn heading(level: usize) -> impl FnOnce(&mut Document) {
    move |d| {
        let _ = d.set_heading(level);
    }
}

#[test]
fn titles() {
    check("Ti|tle\n\ntext", heading(1), "= Ti|tle\n\ntext");
    check("= Ti|tle", heading(3), "=== Ti|tle");
    check("== Ti|tle\ntext", heading(0), "Ti|tle\n\ntext");
    check("first\n= Ti|tle", heading(0), "first\n\nTi|tle");
    check("a|b\ncd \\\nef", heading(2), "== a|b cd \\ ef");
    check(
        "#columns(2)[\n  = a|b\n]",
        heading(0),
        "#columns(2)[\n  a|b\n]",
    );
    check("== Ti|tle", heading(1), "= Ti|tle");
    check("un *te|xt*", heading(1), "= un *te|xt*");
    check("|", heading(1), "= |");
    check("= |", heading(0), "|");
    check(
        "a\n\n|",
        |d| {
            heading(2)(d);
            typed("b")(d)
        },
        "a\n\n== b|",
    );
    check("- wo|rd", heading(1), "= wo|rd");
    check(
        "#set text(red)\nte|xt",
        heading(1),
        "#set text(red)\n= te|xt",
    );
    check(
        "#align(center)[te|xt]",
        heading(1),
        "#align(center)[= te|xt]",
    );
    check("#text(red)[te|xt]", heading(1), "= #text(red)[te|xt]");
    check("a[[b\n\ncd\n\ne]]f", heading(2), "== ab\n\n== cd\n\n== e|f");
    assert_eq!(open("- a\n  - b|").set_heading(1), Err(Refusal::List));
}

#[test]
fn title_level_follows_the_caret() {
    for (text, level) in [
        ("a|", 0),
        ("= a|", 1),
        ("=== |a", 3),
        ("== |", 2),
        ("= a\n\nb|", 0),
        ("- a|", 0),
        ("= a *b|*", 1),
    ] {
        assert_eq!(open(text).heading_level(), level, "{text:?}");
    }
}

fn list(kind: ListKind) -> impl FnOnce(&mut Document) {
    move |d| _ = d.toggle_list(kind)
}

fn level(deeper: bool) -> impl FnOnce(&mut Document) {
    move |d| _ = d.change_level(deeper)
}

#[test]
fn making_lists() {
    use ListKind::{Bulleted, Numbered};
    check("a|b", list(Bulleted), "- a|b");
    check("|", list(Numbered), "+ |");
    check(
        "x\n\na[[b\n\nc]]d\n\ny",
        list(Bulleted),
        "x\n\n- ab\n- c|d\n\ny",
    );
    check("= a|b", list(Bulleted), "- a|b");
    check("a|b\nc", list(Bulleted), "- a|b c");
    check("- a\n- b|", list(Numbered), "- a\n+ b|");
    check("1. a|", list(Bulleted), "- a|");
    check("[[- - a\n-\n  - b]]", list(Numbered), "- + a\n+ \n  + b|");
    check("#columns(2)[a|b]", list(Bulleted), "#columns(2)[- a|b]");
}

#[test]
fn removing_lists() {
    use ListKind::{Bulleted, Numbered};
    check("- a|b", list(Bulleted), "a|b");
    check("- a\n- b|\n- c", list(Bulleted), "- a\n\nb|\n\n- c");
    check("[[- a\n- b]]", list(Bulleted), "a\n\nb|");
    check("x\n+ a|", list(Numbered), "x\n\na|");
    check("- a\n  - b|\n  - c", list(Bulleted), "- a\n\nb|\n\n  - c");
    check("- a|\n  - b", list(Bulleted), "a|\n\n  - b");
}

#[test]
fn list_levels() {
    check("- a\n- b|", level(true), "- a\n  - b|");
    check("1. a\n2. b|", level(true), "1. a\n   1. b|");
    check(
        "- a\n- b|\n  - c\n- d",
        level(true),
        "- a\n  - b|\n    - c\n- d",
    );
    check("- a\n  - b|\n  - c", level(false), "- a\n- b|\n  - c");
    check("- a\n- [[b\n- c]]", level(true), "- a\n  - b\n  - c|");
    assert_eq!(open("- a|").change_level(true), Err(Refusal::Nothing));
    assert_eq!(open("- a|").change_level(false), Err(Refusal::Nothing));
    assert_eq!(open("a|").change_level(true), Err(Refusal::Nothing));
}

#[test]
fn list_kind_follows_the_caret() {
    for (text, kind) in [
        ("- a|", Some(ListKind::Bulleted)),
        ("- a\n  + b|", Some(ListKind::Numbered)),
        ("- |", Some(ListKind::Bulleted)),
        ("a|", None),
        ("- a\n\nb|", None),
    ] {
        assert_eq!(open(text).list_kind(), kind, "{text:?}");
    }
}

fn query(text: &str) -> Query {
    Query {
        text: text.into(),
        ..Query::default()
    }
}

#[track_caller]
fn found(text: &str, query: &Query, expected: &[&str]) {
    let ranges = Document::new(text).find(query);
    let found: Vec<_> = ranges.into_iter().map(|r| &text[r]).collect();
    assert_eq!(found, expected, "{text:?}");
}

#[test]
fn finding_what_is_seen() {
    found("One two *One*", &query("one"), &["One", "One"]);
    found("br*ea*d", &query("bread"), &[]);
    found("br#strong[ea]d", &query("bread"), &["br#strong[ea]d"]);
    found("a *b* c", &query("a b c"), &["a *b* c"]);
    found("50\\$ l'altro ~x", &query("$ l’altro"), &["\\$ l'altro"]);
    found("a\nb", &query("a b"), &["a\nb"]);
    found("a\n\nb\n- c\n- d", &query("c d"), &[]);
    found(
        "#let x = \"word\"\n// word\n$word$ #upper(`word`)",
        &query("word"),
        &[],
    );
    found(
        "#table([word], [another word])",
        &query("word"),
        &["word", "word"],
    );
    found("aaaa", &query("aa"), &["aa", "aa"]);
    found("Perché", &query("PERCHÉ"), &["Perché"]);
    found("a", &query(""), &[]);
}

#[test]
fn find_options() {
    let exact = Query {
        match_case: true,
        ..query("One")
    };
    found("one One", &exact, &["One"]);
    let whole = Query {
        whole_words: true,
        ..query("one")
    };
    found("one phone one's #strong[one]s", &whole, &["one", "one"]);
}

#[test]
fn going_through_the_matches() {
    let mut doc = open("|a b a *a*");
    let mut go = |back| doc.find_next(&query("a"), back).unwrap().0;
    assert_eq!([go(false), go(false), go(false), go(false)], [0, 1, 2, 0]);
    assert_eq!([go(true), go(true)], [2, 1]);
    assert_eq!(doc.find_next(&query("z"), false), None);
}

#[test]
fn replacing() {
    let one = |new: &'static str| {
        move |d: &mut Document| {
            d.find_next(&query("two"), false);
            let _ = d.replace(&query("two"), new);
        }
    };
    check("|one two two", one("x"), "one x| two");
    check("|one *two* two", one("x"), "one *x|* two");
    check("|one two.", one("50 #$"), "one 50 \\#\\$|.");
    check("|one t#strong[w]o.", one("x"), "one x|.");
    check("|*two* a", one(""), "| a");
    check("|two", one("- a"), "\\- a|");
    check("x| two", |d| _ = d.replace(&query("two"), "y"), "x| two");
}

#[test]
fn replacing_everything_is_one_step() {
    let mut doc = open("|a *a* b#emph[a]b\n\n- a");
    assert_eq!(doc.replace_all(&query("a"), "aa"), Ok(4));
    assert_eq!(doc.text(), "aa *aa* b#emph[aa]b\n\n- aa");
    doc.undo();
    assert_eq!(doc.text(), "a *a* b#emph[a]b\n\n- a");
    assert_eq!(doc.replace_all(&query("z"), "y"), Err(Refusal::Nothing));
}

#[test]
fn replacing_everything_is_like_one_by_one() {
    let text = "ab ab-ab *ab* _x ab_ #emph[ab]ab\n\n= ab <ab>\n\n- ab\n+ ab. ab\n\nab: see @ab.ab `ab` #let ab = 1\n\n$ab$ #link(\"ab\")[ab] //ab\nab \\ab /ab: ab";
    for new in ["xyz", "x y", "1", "http", "é", "x.", "日", "let"] {
        let mut at_once = Document::new(text);
        let count = at_once.replace_all(&query("ab"), new).unwrap_or(0);
        let mut one_by_one = Document::new(text);
        let mut done = 0;
        for range in one_by_one.find(&query("ab")).iter().rev() {
            one_by_one.select(range);
            done += usize::from(one_by_one.replace(&query("ab"), new).is_ok());
        }
        assert_eq!((at_once.text(), count), (one_by_one.text(), done), "{new}");
        assert!(at_once.undo() && !at_once.undo());
        assert_eq!(at_once.text(), text);
    }
}

#[test]
fn replacing_hundreds_of_words_does_not_take_minutes() {
    let mut doc = Document::new(&"Some words of a long book.\n\n".repeat(4000));
    let start = std::time::Instant::now();
    assert_eq!(doc.replace_all(&query("words"), "letters"), Ok(4000));
    // One by one it took minutes.
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

#[test]
fn code_around_the_caret() {
    let code = |marked: &str| {
        let doc = open(marked);
        doc.code_at(doc.caret()).map(|r| doc.text()[r].to_owned())
    };
    assert_eq!(code("a $x|^2$ b").as_deref(), Some("$x^2$"));
    assert_eq!(code("a #f(|1) b").as_deref(), Some("#f(1)"));
    assert_eq!(code("a #table([b $x|$]) c").as_deref(), Some("$x$"));
    assert_eq!(code("a #table([b| d]) c").as_deref(), Some("#table([b d])"));
    assert_eq!(code("a| b"), None);

    let doc = Document::new("#f[a #g[$x$]]");
    let inner = doc.code_at(9).unwrap();
    assert_eq!(&doc.text()[inner.clone()], "$x$");
    let middle = doc.code_outside(&inner).unwrap();
    assert_eq!(&doc.text()[middle.clone()], "#g[$x$]");
    assert_eq!(doc.code_outside(&middle), Some(0..13));
    assert_eq!(doc.code_outside(&(0..13)), None);
}

#[test]
fn replacing_code() {
    let mut doc = open("a $x$ b|");
    assert_eq!(doc.replace_code(&(2..5), "$x^2$"), Ok(2..7));
    assert_eq!((doc.text(), doc.caret()), ("a $x^2$ b", 9));
    let error = doc.replace_code(&(2..7), "$x^2").unwrap_err();
    assert!(error.contains("unclosed"), "{error}");
    assert_eq!(doc.text(), "a $x^2$ b");
    doc.undo();
    assert_eq!(doc.text(), "a $x$ b");
}

fn link(address: &'static str, text: &'static str) -> impl FnOnce(&mut Document) {
    move |d| _ = d.set_link(address, text)
}

#[test]
fn making_links() {
    check(
        "a [[b]] c",
        link("https://x.y", ""),
        "a #link(\"https://x.y\")[b|] c",
    );
    check(
        "a [[*b* c]](d)",
        link("x.y", ""),
        "a #link(\"https://x.y\")[*b* c|]\\(d)",
    );
    check(
        "a |",
        |d| {
            link("me@x.y", "me")(d);
            typed(", b")(d)
        },
        "a #link(\"mailto:me@x.y\")[me], b|",
    );
    check(
        "a |",
        link("https://x.y", ""),
        "a #link(\"https://x.y\")[https:\\/\\/x.y]|",
    );
    check("[[a\n\nb]]", link("x.y", ""), "a\n\nb|");
}

#[test]
fn changing_links() {
    check(
        "#link(\"a\")[b|c]",
        link("tel:1", ""),
        "#link(\"tel:1\")[b|c]",
    );
    check(
        "#link(\"a\")[b *c|*]",
        link("tel:1", ""),
        "#link(\"tel:1\")[b *c|*]",
    );
    check("#link(<a>)[b|]", link("tel:1", ""), "#link(\"tel:1\")[b|]");
    check(
        "a https://x.y| b",
        link("http://z.y", ""),
        "a http://z.y| b",
    );
    check("#link(\"a\")[b|c] d", |d| _ = d.remove_link(), "b|c d");
    assert_eq!(open("a|").remove_link(), Err(Refusal::Nothing));
    let doc = open("a https://x.y|");
    assert_eq!(
        doc.link().and_then(|l| l.address).as_deref(),
        Some("https://x.y")
    );
    let mut doc = open("https://x.y|");
    doc.remove_link().unwrap();
    assert_eq!(doc.text(), "https\\:\\/\\/x.y");
    assert_eq!(doc.link(), None);
}

fn insert(code: &'static str) -> impl FnOnce(&mut Document) {
    move |d| _ = d.insert_block(code)
}

fn quote(d: &mut Document) {
    let _ = d.toggle_quote();
}

#[test]
fn footnotes() {
    let note = |d: &mut Document| _ = d.footnote();
    check("a| b", note, "a#footnote[|] b");
    check("[[a]](b)", note, "a#footnote[|]\\(b)");
    check("a#footnote[n|] b", note, "a#footnote[n]| b");
    check("a#footnote[|] b", note, "a| b");
    check(
        "a| b",
        |d| {
            note(d);
            typed("n.")(d);
            note(d);
            typed(", c")(d)
        },
        "a#footnote[n.], c| b",
    );
}

#[test]
fn deleting_code_takes_two_keys() {
    let mut doc = open("a#footnote[n]| b");
    doc.backspace().unwrap();
    assert_eq!(doc.selection(), Some(1..13));
    doc.backspace().unwrap();
    assert_eq!(show(&doc), "a| b");
    check("#set page()\n\n|a", backspace, "#set page()\n\n|a");
    check(
        "a $x$ b|",
        |d| {
            left(d);
            left(d);
            backspace(d);
            backspace(d)
        },
        "a | b",
    );
}

#[test]
fn separate_blocks() {
    check("a|", insert("#x()"), "a\n\n#x()\n\n|");
    check("|", insert("#x()"), "#x()\n\n|");
    check("a b|c d", insert("#x()"), "a b\n\n#x()\n\n|c d");
    check("|a", insert("#x()"), "#x()\n\n|a");
    check("*a b|c d*", insert("#x()"), "*a b*\n\n#x()\n\n*|c d*");
    check("- a|b\n\nc", insert("#x()"), "- ab\n\n#x()\n\n|\n\nc");
}

#[test]
fn quotes() {
    check("a\n\nb|c\n\nd", quote, "a\n\n#quote(block: true)[b|c]\n\nd");
    check("[[a\n\nb]]", quote, "#quote(block: true)[a\n\nb|]");
    check("#quote(block: true)[\n  b|c\n]\n\nd", quote, "b|c\n\nd");
    check("|", quote, "#quote(block: true)[|]");
    check("a|", quote, "#quote(block: true)[a|]");
    check("|a", quote, "#quote(block: true)[|a]");
    check(
        "#quote(block: true)[a|]",
        |d| {
            enter(d);
            enter(d);
            typed("b")(d)
        },
        "#quote(block: true)[a]\n\nb|",
    );
}

#[test]
fn images() {
    check(
        "a|",
        |d| _ = d.insert_image("images/x.png", 80.0, "Fig #1"),
        "a\n\n#figure(image(\"images/x.png\", width: 80%), caption: [Fig \\#1])\n\n|",
    );
    let mut doc = open("|a #image(\"x.png\") b #figure(image(\"y.png\", width: 5cm)) #f(1)");
    assert_eq!(doc.image_width(&(2..17)), Some(None));
    assert_eq!(doc.image_width(&(20..55)), Some(None));
    assert_eq!(doc.image_width(&(0..doc.text().len())), None);
    doc.set_image_width(&(20..55), 40.0).unwrap();
    doc.set_image_width(&(2..17), 62.5).unwrap();
    assert_eq!(
        doc.text(),
        "a #image(\"x.png\", width: 62.5%) b #figure(image(\"y.png\", width: 40%)) #f(1)"
    );
    assert_eq!(doc.image_width(&(2..31)), Some(Some(62.5)));
}

fn table(change: TableChange) -> impl FnOnce(&mut Document) {
    move |d| _ = d.change_table(change)
}

#[test]
fn new_tables() {
    check(
        "a|",
        |d| _ = d.insert_table(2, 2, true, None),
        "a\n\n#table(\n  columns: (1fr, 1fr),\n  table.header([|], []),\n  [], [],\n)\n\n",
    );
    let mut doc = open("|");
    doc.insert_table(1, 2, false, None).unwrap();
    let (text, places) = doc.layout_text();
    assert_eq!(places.len(), 2);
    assert_eq!(text.matches("[\u{a0}]").count(), 2);
    assert!(
        Document::new("a\n\n#table(columns: 1, [], ..x)")
            .layout_text()
            .1
            .is_empty()
    );
}

#[test]
fn tables_in_figures() {
    const RULE: &str = "#show figure.where(kind: table): set block(breakable: true)";
    let caption = |d: &mut Document| _ = d.caption(None);
    let leave = |d: &mut Document| _ = d.leave_figure(None);
    let mut doc = open("#set page(paper: \"a4\")\n\n|");
    doc.insert_table(1, 1, false, Some("")).unwrap();
    assert_eq!(
        show(&doc),
        format!(
            "#set page(paper: \"a4\")\n{RULE}\n\n#figure(table(\n  columns: (1fr,),\n  [|],\n))\n\n"
        )
    );
    // The rule is written once, and a single undo takes all away.
    doc.insert_table(1, 1, false, Some("x")).unwrap();
    assert_eq!(doc.text().matches("breakable").count(), 1);
    assert!(doc.undo() && doc.undo() && !doc.undo());

    // A table that is already there gets a caption to write in.
    check(
        "#table(columns: 1, [a|])\n\nb",
        |d| {
            caption(d);
            typed("Cap")(d)
        },
        &format!("{RULE}\n\n#figure(table(columns: 1, [a]), caption: [Cap|])\n\nb"),
    );
    check(
        "#figure(table(columns: 1, [a|]))",
        caption,
        "#figure(table(columns: 1, [a]), caption: [|])",
    );
    check(
        "#figure(table(columns: 1, [a|]), caption: [*b* c]) <t>",
        caption,
        "#figure(table(columns: 1, [a]), caption: [*b* c|]) <t>",
    );
    check(
        "#figure(table(columns: 1, [a|]), caption: [b]) <t>\n\nc",
        leave,
        "#table(columns: 1, [a|])\n\nc",
    );
    check(
        "#figure(table(columns: 1, [a]), caption: [b|])\n\nc",
        leave,
        "#table(columns: 1, [a])|\n\nc",
    );
    // What is not known is not thrown away.
    let mut doc = open("#figure(table(columns: 1, [a|]), kind: \"x\")");
    assert_eq!(doc.leave_figure(None), Err(Refusal::Code));
    // An image is not on the page as text: it is the code clicked.
    let mut doc = open("a|\n\n#image(\"a.png\")");
    doc.caption(Some(3..18)).unwrap();
    assert_eq!(show(&doc), "a\n\n#figure(image(\"a.png\"), caption: [|])");
    assert_eq!(open("a|").caption(None), Err(Refusal::Nothing));
}

#[test]
fn page_breaks_and_contents_are_not_inside_other_things() {
    let page = |d: &mut Document| _ = d.insert_block("#pagebreak()");
    for (before, after) in [
        (
            "a#footnote[no|te] b\n\nc",
            "a#footnote[note] b\n\n#pagebreak()\n\n|\n\nc",
        ),
        (
            "= a#footnote[no|te]\n\nc",
            "= a#footnote[note]\n\n#pagebreak()\n\n|\n\nc",
        ),
        (
            "#align(center)[a|b]\n\nc",
            "#align(center)[ab]\n\n#pagebreak()\n\n|\n\nc",
        ),
        (
            "#figure(table(columns: 1, [a|]), caption: [b])",
            "#figure(table(columns: 1, [a]), caption: [b])\n\n#pagebreak()\n\n|",
        ),
        (
            "- a#footnote[*n|*]",
            "- a#footnote[*n*]\n\n#pagebreak()\n\n|",
        ),
    ] {
        check(before, page, after);
    }
}

#[test]
fn joining_aligned_paragraphs() {
    check("*a|*\n\n#align(center)[b]", delete, "#strong[a|]b");
    check("a\n\n#align(center)[|b]\n\nc", backspace, "a|b\n\nc");
    check(
        "a\n\n#align(center)[|b\n\nc]",
        backspace,
        "a|b\n\n#align(center)[c]",
    );
    check(
        "#align(center)[a|]\n\nb\n\nc",
        delete,
        "#align(center)[a|b]\n\nc",
    );
    check(
        "#align(center)[a]\n\n#align(right)[|b\n\nc]",
        backspace,
        "#align(center)[a|b]\n\n#align(right)[c]",
    );
    check(
        "#align(center)[a]\n\n#align(center)[|b]",
        backspace,
        "#align(center)[a|b]",
    );
}

#[test]
fn aligning_paragraphs_that_are_not_the_same() {
    check(
        "[[a\n\n#align(right)[b]\n\nc]]",
        |d| _ = d.set_alignment(Alignment::Center),
        "#align(center)[a\n\nb\n\nc|]",
    );
    let left = |d: &mut Document| _ = d.set_alignment(Alignment::Left);
    check("[[a\n\n#align(right)[b]\n\nc]]", left, "a\n\nb\n\nc|");
    // Page breaks do not go in the command.
    check(
        "[[a\n\n#pagebreak()\n\nb]]",
        |d| _ = d.set_alignment(Alignment::Center),
        "#align(center)[a]\n\n#pagebreak()\n\n#align(center)[b|]",
    );
}

#[test]
fn arrows_go_through_quotes_and_captions() {
    let right = |d: &mut Document| d.move_by(true, false);
    let left = |d: &mut Document| d.move_by(false, false);
    check("a|\n\n#quote[b]\n\nc", right, "a\n\n#quote[|b]\n\nc");
    check("a\n\n#quote[b|]\n\nc", right, "a\n\n#quote[b]\n\n|c");
    check("a\n\n#quote[|b]\n\nc", left, "a|\n\n#quote[b]\n\nc");
    check(
        "#figure(table([a|]), caption: [b])\n\nc",
        right,
        "#figure(table([a]), caption: [|b])\n\nc",
    );
    check("#quote[|b]", backspace, "|b");
}

#[test]
fn what_replaces_a_selection_has_its_format() {
    check("a *[[b]]* c", typed("x"), "a *x|* c");
    check("[[a]]", |d| _ = d.enter(), "~\n\n|");
    let mut doc = open("a [[b]] c");
    doc.enter().unwrap();
    doc.undo();
    assert_eq!(doc.text(), "a b c");
}

#[test]
fn signs_of_typst_are_words() {
    check("- |", typed("= a"), "- \\= a|");
    check("- |", typed("/ a"), "- \\/ a|");
    check("*|*b", typed("= a"), "#strong[\\= a|]b");
    check("*|*", typed("http://a.b"), "#strong[http:\\/\\/a.b|]");
    // Without its start an address is a comment.
    check("h|ttp://a.b", backspace, "|ttp:/\\/a.b");
}

#[test]
fn moving_paragraphs() {
    let mut doc = open("[[a\n\n]]b\n\nc");
    let copied = doc.cut().unwrap();
    doc.move_to_edge(true, false);
    paste(&mut doc, &copied);
    assert_eq!(doc.text(), "b\n\nca");
    let mut doc = open("a\n\n[[b\n\n]]c");
    let copied = doc.cut().unwrap();
    doc.set_caret(0, false);
    paste(&mut doc, &copied);
    assert_eq!(show(&doc), "b\n\n|a\n\nc");
}

#[test]
fn everything_is_selected_and_moved_whole() {
    let text = "= T\n\n#pagebreak()\n\na\n\n#table(columns: 1, [b])";
    let mut doc = open(&format!("#set text(lang: \"en\")\n\n|{text}"));
    doc.select_all();
    let copied = doc.cut().unwrap();
    assert_eq!(doc.text(), "#set text(lang: \"en\")\n\n");
    paste(&mut doc, &copied);
    assert_eq!(doc.text(), format!("#set text(lang: \"en\")\n\n{text}"));
}

#[test]
fn words_do_not_stick_to_blocks() {
    check(
        "|#table(columns: 1, [a])",
        typed("x"),
        "x|\n\n#table(columns: 1, [a])",
    );
    check(
        "#quote(block: true)[a]|",
        typed("x"),
        "#quote(block: true)[a]\n\nx|",
    );
    check(
        "a\n\n|#quote(block: true)[b]",
        backspace,
        "a|\n\n#quote(block: true)[b]",
    );
}

#[test]
fn placing_figures() {
    let place = |to: &'static str| move |d: &mut Document| _ = d.set_placement(None, to);
    let figure = "#figure(table(columns: 1, [a|]), caption: [b])";
    let top = "#figure(table(columns: 1, [a|]), caption: [b], placement: top)";
    check(figure, place("top"), top);
    check(top, place("auto"), &top.replace("top", "auto"));
    check(top, place("none"), figure);
    check(
        "#table(columns: 1, [a|])",
        place("bottom"),
        "#figure(table(columns: 1, [a|]), placement: bottom)",
    );
    assert_eq!(open(top).placement(None).as_deref(), Some("top"));
    assert_eq!(open(figure).placement(None).as_deref(), Some("none"));
    assert_eq!(open("a|").placement(None), None);
}

#[test]
fn enter_after_a_caption() {
    check(
        "#figure([a], caption: [b|]) <f>\n\nc",
        |d| {
            enter(d);
            typed("x")(d)
        },
        "#figure([a], caption: [b]) <f>\n\nx|\n\nc",
    );
    check(
        "#figure([a], caption: [b|])",
        enter,
        "#figure([a], caption: [b])\n\n|",
    );
}

#[test]
fn moving_between_cells() {
    let next = |d: &mut Document| _ = d.next_cell(false);
    let back = |d: &mut Document| _ = d.next_cell(true);
    check(
        "#table(columns: 2, [a|b], [c])",
        next,
        "#table(columns: 2, [ab], [c|])",
    );
    check(
        "#table(columns: 2, [a], [c|])",
        back,
        "#table(columns: 2, [a|], [c])",
    );
    check(
        "#table(columns: 2, [a|], [c])",
        back,
        "#table(columns: 2, [a|], [c])",
    );
    check(
        "#table(columns: 2, [a], [c|])",
        next,
        "#table(columns: 2, [a], [c],\n  [|], [])",
    );
}

#[test]
fn rows_and_columns() {
    use TableChange::*;
    let t = "#table(columns: 2, [a], [b|], [c], [d])";
    check(
        t,
        table(RowAbove),
        "#table(columns: 2, [], [|],\n  [a], [b], [c], [d])",
    );
    check(
        t,
        table(RowBelow),
        "#table(columns: 2, [a], [b],\n  [], [|], [c], [d])",
    );
    check(
        t,
        table(ColumnBefore),
        "#table(columns: 3, [a], [|], [b], [c], [], [d])",
    );
    check(
        t,
        table(ColumnAfter),
        "#table(columns: 3, [a], [b], [|], [c], [d], [])",
    );
    check(t, table(DeleteRow), "#table(columns: 2, [c], [d|])");
    check(t, table(DeleteColumn), "#table(columns: 1, [a|], [c])");
    check(
        "x\n\n#figure(table(columns: 1, [a|]), caption: [b])",
        table(DeleteRow),
        "x\n\n|",
    );
    let t = "#table(columns: (1fr, auto), [a|], [b])";
    check(
        t,
        table(ColumnAfter),
        "#table(columns: (1fr, 1fr, auto), [a], [|], [b])",
    );
    check(
        t,
        table(ColumnBefore),
        "#table(columns: (1fr, 1fr, auto), [|], [a], [b])",
    );
    check(t, table(DeleteColumn), "#table(columns: (auto,), [b|])");
}

#[test]
fn table_headers() {
    use TableChange::*;
    let t = "#table(columns: 1, table.header([a|]), [b])";
    check(
        t,
        table(RowBelow),
        "#table(columns: 1, table.header([a]),\n  [|], [b])",
    );
    check(t, table(DeleteRow), "#table(columns: 1, [b|])");
}

#[test]
fn other_tables_are_left_alone() {
    for text in [
        "#table(columns: 2, [a|], ..rows)",
        "#table(columns: 2, table.cell(x: 1)[a|], [b])",
        "#table(columns: 2, [a|])",
        "#table(columns: n, [a|])",
    ] {
        check(text, table(TableChange::RowBelow), text);
    }
}

fn refer(index: usize) -> impl FnOnce(&mut Document) {
    move |d| {
        let places = d.places();
        d.insert_reference(&places[index]).unwrap();
    }
}

#[test]
fn places_to_refer_to() {
    use scrptor::references::PlaceKind::{Figure, Heading, Table};
    let doc = Document::new(
        "= One *two* <a>\n\n#figure(image(\"x\"), caption: [A _b_]) <f:x>\n\n#figure(table(columns: 1, [a]))\n\n== Three\n<b>\n#f(figure[a])",
    );
    let places: Vec<_> = doc
        .places()
        .into_iter()
        .map(|p| (p.kind, p.text, p.label.unwrap_or_default()))
        .collect();
    let expected = [
        (Heading, "One two", "a"),
        (Figure, "A b", "f:x"),
        (Table, "", ""),
        (Heading, "Three", ""),
    ];
    assert_eq!(places.len(), expected.len(), "{places:?}");
    for (found, (kind, text, label)) in places.iter().zip(expected) {
        assert_eq!(
            (found.0, found.1.as_str(), found.2.as_str()),
            (kind, text, label)
        );
    }
}

#[test]
fn cross_references() {
    check(
        "= Àb #1\n\nSee |.",
        refer(0),
        "= Àb #1 <àb-1>\n\nSee #link(<àb-1>)[Àb \\#1]|.",
    );
    check(
        "See |\n\n= A <x>",
        refer(0),
        "See #link(<x>)[A]|\n\n= A <x>",
    );
    check(
        "#set heading(numbering: \"1.\")\n\nSee |(b)\n\n= A",
        refer(0),
        "#set heading(numbering: \"1.\")\n\nSee @a|(b)\n\n= A <a>",
    );
    check(
        "#figure([x], caption: [Cat])\n\n<fig-cat>\n\nSee |",
        refer(0),
        "#figure([x], caption: [Cat]) <fig-cat-2>\n\n<fig-cat>\n\nSee @fig-cat-2|",
    );
}

#[test]
fn citations() {
    check(
        "a |",
        |d| {
            d.add_bibliography("b.bib").unwrap();
            d.insert_citation("x1").unwrap();
            typed(".")(d)
        },
        "a @x1.|\n\n#bibliography(\"b.bib\")\n",
    );
    check(
        "a |",
        |d| d.insert_citation("a/b").unwrap(),
        "a #cite(label(\"a/b\"))|",
    );
    // Not with letters after it, nor where a place has the same name.
    let cite = |d: &mut Document| d.insert_citation("x1").unwrap();
    check("a |b", cite, "a #cite(<x1>)|b");
    check("= A <x1>\n\nb |", cite, "= A <x1>\n\nb #cite(<x1>)|");
    check(
        "a |",
        |d| {
            d.insert_citation("x1").unwrap();
            typed("b")(d)
        },
        "a #ref(<x1>)b|",
    );
    assert_eq!(
        open("|a #bibliography((\"x.bib\", \"y.bib\"))")
            .bibliography()
            .as_deref(),
        Some("x.bib")
    );
    assert_eq!(open("|a").bibliography(), None);
}

#[test]
fn formulas() {
    check(
        "a| b",
        |d| assert_eq!(d.insert_formula(false), Ok(1..4)),
        "a$x$| b",
    );
    check(
        "a|",
        |d| assert_eq!(d.insert_formula(true), Ok(3..8)),
        "a\n\n$ x $\n\n|",
    );
    check(
        "a| b",
        |d| {
            let _ = d.insert_formula(false);
            typed("c")(d)
        },
        "a$x$c| b",
    );
}

fn look(look: Look) -> impl FnOnce(&mut Document) {
    move |d| _ = d.set_look(&look)
}

#[test]
fn font_size_and_colour() {
    let red = || Look::Color(Some("#c00000".into()));
    let big = || Look::Size(Some(14.0));
    check("a [[b]] c", look(big()), "a #text(size: 14pt)[b|] c");
    check(
        "a [[b]](c)",
        look(red()),
        "a #text(fill: rgb(\"#c00000\"))[b|]\\(c)",
    );
    check(
        "#text(size: 14pt)[[[ab]]]",
        look(red()),
        "#text(size: 14pt, fill: rgb(\"#c00000\"))[ab|]",
    );
    check(
        "#text(size: 9pt)[[[ab]]]",
        look(big()),
        "#text(size: 14pt)[ab|]",
    );
    check(
        "[[a #text(size: 9pt, fill: red)[b] c]]",
        look(big()),
        "#text(size: 14pt)[a #text(fill: red)[b] c|]",
    );
    check(
        "#text(size: 9pt)[a [[b]] c]",
        look(big()),
        "#text(size: 9pt)[a #text(size: 14pt)[b|] c]",
    );
    check(
        "#text(size: 9pt)[a [[b]] c]",
        look(Look::Size(None)),
        "#text(size: 9pt)[a] b| #text(size: 9pt)[c]",
    );
    check("#text(size: 9pt)[[[b]]]", look(Look::Size(None)), "b|");
    check(
        "[[a\n\n*b*]]",
        look(big()),
        "#text(size: 14pt)[a]\n\n*#text(size: 14pt)[b|]*",
    );
    check("[[*a* #text(size: 9pt, font: \"X\")[b]]]", clear, "a b|");
    let doc = open("#text(font: \"X\")[a #text(size: 9pt, fill: rgb(\"#F00\"))[b|]]");
    let looks = doc.looks();
    assert_eq!(
        (looks.font.as_deref(), looks.size, looks.color.as_deref()),
        (Some("X"), Some(9.0), Some("#ff0000"))
    );
}

#[test]
fn aligning_paragraphs() {
    let align = |a: Alignment| move |d: &mut Document| _ = d.set_alignment(a);
    use Alignment::{Center, Left, Right};
    check(
        "a\n\nb|c\n\nd",
        align(Center),
        "a\n\n#align(center)[b|c]\n\nd",
    );
    check("= T|", align(Center), "#align(center)[= T|]");
    check("#align(center)[b|c]", align(Right), "#align(right)[b|c]");
    check("#align(center)[b|c]\n\nd", align(Left), "b|c\n\nd");
    check(
        "#align(center)[#columns(2)[b|c]]",
        align(Right),
        "#align(center)[#columns(2)[#align(right)[b|c]]]",
    );
    check(
        "#align(center)[a|]",
        |d| {
            enter(d);
            typed("b")(d)
        },
        "#align(center)[a\n\nb|]",
    );
    check("#align(center)[a|b]", enter, "#align(center)[a\n\n|b]");
    check(
        "#align(center)[*a|b*]",
        enter,
        "#align(center)[*a*\n\n*|b*]",
    );
    check("#align(center)[= T|]", enter, "#align(center)[= T\n\n|]");
    check(
        "#align(center)[- a|]",
        enter,
        "#align(center)[- a\n               - |]",
    );
    check("#align(center)[a\n\n|]", backspace, "#align(center)[a|]");
    // Only the paragraph of the caret changes.
    check(
        "#align(center)[a\n\n|]\n\nz",
        |d| {
            align(Left)(d);
            typed("b")(d)
        },
        "#align(center)[a]\n\nb|\n\nz",
    );
    check(
        "#align(center)[a\n\n|]",
        align(Right),
        "#align(center)[a]\n\n#align(right)[|]",
    );
    check(
        "#align(center)[a\n\nb|b\n\nc]",
        align(Left),
        "#align(center)[a]\n\nb|b\n\n#align(center)[c]",
    );
    check(
        "#align(center)[a|\n\nb]",
        align(Right),
        "#align(right)[a|]\n\n#align(center)[b]",
    );
    let mut doc = open("#align(center)[a|\n\nb]");
    doc.move_by(false, false);
    doc.move_by(true, true);
    doc.set_caret(doc.text().len() - 1, true);
    align(Right)(&mut doc);
    assert_eq!(doc.text(), "#align(right)[a\n\nb]");
    check("#align(center)[|]", align(Left), "|");
    assert_eq!(open("#align(center)[|]").alignment(), Center);
    assert_eq!(open("#align(center)[a\n\n|]").alignment(), Center);
    assert_eq!(open("#align(center)[b|c]").alignment(), Center);
    assert_eq!(open("b|c").alignment(), Left);
}

#[test]
fn text_under_a_table_is_not_part_of_it() {
    const TABLE: &str = "#table(\n  columns: 2,\n  [a], [b],\n)";
    let with = |tail: &str| format!("{TABLE}{tail}");
    // From the end of the document and from the last cell.
    for tail in ["", "\n", "\n\n"] {
        for how in 0..2 {
            let mut doc = Document::new(&with(tail));
            if how == 0 {
                doc.move_to_edge(true, false);
            } else {
                doc.set_caret(TABLE.find("b]").unwrap() + 1, false);
                doc.move_by(true, false);
            }
            doc.insert("- x").unwrap();
            assert_eq!(doc.text().trim_end(), with("\n\n\\- x"), "{tail:?} {how}");
        }
    }
    // Also where it was written in the same paragraph, by hand or by older versions.
    let heading = |from: &str, to: &str| {
        let mut doc = Document::new(&with(from));
        doc.set_caret(TABLE.len() + from.find(char::is_alphabetic).unwrap(), false);
        doc.set_caret(doc.text().len(), true);
        doc.set_heading(1).unwrap();
        assert_eq!(doc.text(), with(to));
        assert!(doc.undo() && !doc.undo(), "a single step");
        assert_eq!(doc.text(), with(from));
    };
    heading("uno\n\ndue\n\ntre", "\n\n= uno\n\n= due\n\n= tre");
    heading("\nuno", "\n\n= uno");
    heading("\n\nuno", "\n\n= uno");
    // Where the table had become a title, Normal and then the style put it right.
    let mut doc = Document::new("= #figure([a], caption: [b])one\n\n= two");
    doc.set_caret(doc.text().find("one").unwrap(), false);
    doc.set_heading(0).unwrap();
    doc.set_heading(1).unwrap();
    assert_eq!(doc.text(), "#figure([a], caption: [b])\n\n= one\n\n= two");
    // With the table selected too, only the text changes.
    let mut doc = Document::new(&with("uno"));
    doc.set_caret(TABLE.len() - 5, false);
    doc.select_all();
    let _ = doc.set_heading(1);
    assert!(!doc.text().contains("= #table"), "{:?}", doc.text());
    // The label stays with its figure.
    check(
        "#figure([a]) <f> te|xt",
        heading_1,
        "#figure([a]) <f>\n\n= te|xt",
    );
    check(
        "one #image(\"a.png\") t|wo",
        heading_1,
        "one\n\n#image(\"a.png\")\n\n= t|wo",
    );
}

fn heading_1(d: &mut Document) {
    let _ = d.set_heading(1);
}

#[test]
fn arrows_go_from_cell_to_cell() {
    let mut doc = open("x\n\n#table(columns: 2, [a|], [])\n\ny");
    let at = |doc: &Document| doc.caret();
    let start = at(&doc);
    doc.move_by(true, false);
    assert_eq!(at(&doc), doc.text().find("[]").unwrap() + 1);
    doc.move_by(true, false);
    assert_eq!(at(&doc), doc.text().find('y').unwrap());
    doc.set_caret(doc.text().find("[]").unwrap() + 1, false);
    doc.move_by(false, false);
    assert_eq!(at(&doc), start);
    // Delete does not take the next cell in.
    check(
        "#table(columns: 2, [a|], [b])",
        delete,
        "#table(columns: 2, [a|], [b])",
    );
}

#[test]
fn blocks_take_the_place_of_an_empty_line() {
    let contents = |d: &mut Document| _ = d.insert_block("#outline()");
    for line in ["= |~", "|~", "|", "= |"] {
        check(
            &format!("{line}\n\n= one\n\n= two"),
            contents,
            "#outline()\n\n|\n\n= one\n\n= two",
        );
    }
    check("a\n\n== |~\n\nb", contents, "a\n\n#outline()\n\n|\n\nb");
    check("= one|", contents, "= one\n\n#outline()\n\n|");
}

#[test]
fn no_hard_space_after_words() {
    // Enter after a space at the end of a line with something under it.
    check("a |\n\nb", enter, "a \n\n|\n\nb");
    check("= a |\n\n= b", enter, "= a \n\n|\n\n= b");
    // A selection takes the empty line in, or leaves it out.
    check(
        "~\n\n|a",
        |d| {
            d.move_by(false, true);
            typed("b")(d)
        },
        "b|a",
    );
    check("b[[\n\n]]~\n\nc", typed("a"), "ba|\n\nc");
    // The ones already there go away with the style.
    check("on|e ~\n\nb", heading_1, "= on|e\n\nb");
    check("on|e~\n\nb", heading_1, "= on|e\n\nb");
    check("on|e \\~", heading_1, "= on|e \\~");
    check("|~\n\nb", heading_1, "= |~\n\nb");
}

#[test]
fn enter_at_the_start_of_a_title() {
    check("= |T", enter, "= ~\n\n= |T");
    check("a\n\n== |T\n\nb", enter, "a\n\n== ~\n\n== |T\n\nb");
    check("= *|T*", enter, "= ~\n\n= *|T*");
    check("#align(center)[= |T]", enter, "#align(center)[= ~\n\n= |T]");
    check("= |", enter, "= ~\n\n|");
    // The line above is a title to write in.
    check("= |~\n\n= T", typed("New"), "= New|\n\n= T");
    check("= ~|\n\n= T", typed("New"), "= New|\n\n= T");
    // Backspace and Delete take it away, and the title stays one.
    check("= ~\n\n= |T", backspace, "= |T");
    check("~\n\n= |T", backspace, "= |T");
    check("a\n\n= ~\n\n|b", backspace, "a\n\n|b");
    check("= |~\n\n= T", delete, "= |T");
    check("a|\n\n= ~\n\n= T", delete, "a|\n\n= T");
    assert_eq!(open("= |~\n\n= T").heading_level(), 1);
    assert_eq!(open("= |~\n\n= T").places().len(), 1);
}

#[test]
fn size_of_the_characters() {
    let size = |s: f64| move |d: &mut Document| _ = d.set_size(s);
    let mut doc = open("one [[two]] three");
    doc.set_size(14.0).unwrap();
    assert_eq!(doc.text(), "one #text(size: 14pt)[two] three");
    assert_eq!(doc.size(), Some(14.0));
    // The size of the document: no command is left.
    doc.set_size(11.0).unwrap();
    assert_eq!(doc.text(), "one two three");
    assert_eq!(doc.size(), Some(11.0));
    // Without a word it is for what is typed next; the last choice counts.
    check(
        "a |",
        |d| {
            size(14.0)(d);
            size(20.0)(d);
            typed("b")(d)
        },
        "a #text(size: 20pt)[b|]",
    );
    check(
        "a\n\n|~\n\nb",
        |d| {
            size(14.0)(d);
            typed("c")(d)
        },
        "a\n\n#text(size: 14pt)[c|]\n\nb",
    );
    let mut doc = open("a |");
    doc.set_size(14.0).unwrap();
    doc.set_caret(0, false);
    assert_eq!(doc.text(), "a ", "nothing is left behind");
    let heading = open("= T|").size().unwrap();
    assert!((heading - 15.4).abs() < 0.01);
}

#[test]
fn a_table_of_contents_is_not_a_title() {
    // It would list itself, without end.
    for text in ["#outline()|", "#outline() a|", "[[a\n\n#outline()]]"] {
        let mut doc = open(text);
        let _ = doc.set_heading(1);
        assert!(!doc.text().contains("= #outline"), "{:?}", doc.text());
    }
    assert_eq!(open("#outline()|").set_heading(1), Err(Refusal::Code));
}

#[test]
fn empty_lines() {
    check("a\n\n|", enter, "a\n\n~\n\n|");
    check("|", enter, "~\n\n|");
    check("a\n\n|b", enter, "a\n\n~\n\n|b");
    check("#set text(red)\n|", enter, "#set text(red)\n~\n\n|");
    check(
        "#align(center)[a|]",
        |d| {
            enter(d);
            enter(d);
            typed("b")(d)
        },
        "#align(center)[a\n\n~\n\nb|]",
    );
    // One key takes one line away.
    check("a\n\n~\n\n|", backspace, "a\n\n|");
    check("a\n\n~\n\n|b", backspace, "a\n\n|b");
    check("a\n\n|~\n\nb", backspace, "a|\n\nb");
    check("a|\n\n~\n\nb", delete, "a|\n\nb");
    check("a\n\n|~\n\nb", delete, "a\n\n|b");
    // Writing on an empty line fills it.
    check("a\n\n|~\n\nb", typed("cd"), "a\n\ncd|\n\nb");
    check("a\n\n~|\n\nb", typed("- c"), "a\n\n\\- c|\n\nb");
    check(
        "a\n\n|~\n\nb",
        |d| {
            bold(d);
            typed("c")(d)
        },
        "a\n\n*c|*\n\nb",
    );
    check("a\n\n|~\n\nb", |d| _ = d.paste_plain("c"), "a\n\nc|\n\nb");
    check(
        "a\n\n|~\n\nb",
        |d| _ = d.tab(false),
        "a\n\n#h(1.25cm)|\n\nb",
    );
    // The caret stops once on each.
    let mut doc = open("a|\n\n~\n\n~\n\nb");
    let mut stops = Vec::new();
    for forward in [true, true, true, false, false, false] {
        doc.move_by(forward, false);
        stops.push(doc.caret());
    }
    assert_eq!(stops, [3, 6, 9, 6, 3, 1]);
    // A hard space next to words is not an empty line.
    check("a~|b", typed("c"), "a~c|b");
}

#[test]
fn tab_in_the_text() {
    let tab = |d: &mut Document| _ = d.tab(false);
    let back = |d: &mut Document| _ = d.tab(true);
    check("|", tab, "#h(1.25cm)|");
    check("a|b", tab, "a#h(1.25cm)|b");
    check("|(b)", tab, "#h(1.25cm)|\\(b)");
    check("a [[b]] c", tab, "a #h(1.25cm)| c");
    check(
        "|",
        |d| {
            tab(d);
            typed("(a)")(d)
        },
        "#h(1.25cm)\\(a)|",
    );
    check("a#h(1.25cm)|b", backspace, "a|b");
    check("a|#h(1.25cm)b", delete, "a|b");
    check("a#h(1.25cm)|b", back, "a|b");
    check("|#h(1.25cm)b", back, "|b");
    check("a|", back, "a|");
    check("[[a\n\nb]]", tab, "#h(1.25cm)a\n\n#h(1.25cm)b|");
    check("[[#h(1.25cm)a\n\nb]]", back, "a\n\nb|");
    // What was not at the start of a line does not become a heading.
    check("#h(1.25cm)|= b", backspace, "|\\= b");
}

#[test]
fn counting_words() {
    let words = |text: &str| open(text).words();
    assert_eq!(words("|"), 0);
    assert_eq!(
        words("|= One two\n\n- three *f*our -- l'io well-known $x + y$ #f(a: 1)[five]"),
        7
    );
    assert_eq!(
        words("|#table(columns: 2, [a], [b c])#text(fill: red)[d]e"),
        4
    );
    assert_eq!(words("one [[two th]]ree"), 2);
}

fn copied(from: &str) -> (String, String) {
    let c = open(from).copy().unwrap();
    (c.plain, c.typst)
}

#[test]
fn copying() {
    assert_eq!(
        copied("a [[b \\# -- *c*]] d"),
        ("b # – c".into(), "b \\# -- *c*".into())
    );
    assert_eq!(copied("a *b[[c d]]e* f"), ("c d".into(), "*c d*".into()));
    assert_eq!(
        copied("[[= T\n\n- a\n- b]]"),
        ("T\n\n- a\n- b".into(), "= T\n\n- a\n- b".into())
    );
    assert_eq!(
        copied("x[[y\n\n#set text(red)\n\nz]]"),
        ("y\n\nz".into(), "y\n\nz".into())
    );
    assert!(open("a|").copy().is_none());
}

#[test]
fn pasting() {
    let plain = |text: &'static str| move |d: &mut Document| _ = d.paste_plain(text);
    check("a |b", plain("#1 *x*"), "a \\#1 \\*x\\*|b");
    check(
        "a|",
        plain(" b\n\n- c\r\n1. d\n"),
        "a b\n\n\\- c\n\n1\\. d|",
    );
    check("a *b|c*", plain("x\ny"), "a *bx*\n\n*y|c*");
    check(
        "a |",
        plain("see https://x.it/a_b_c now"),
        "a see https://x.it/a_b_c now|",
    );
    check("a [[b]] c", plain("x"), "a x| c");
    let rich = |from: &'static str| {
        let copied = open(from).copy().unwrap();
        move |d: &mut Document| _ = d.paste(&copied)
    };
    check("a | b", rich("[[*x* y]]"), "a *x* y| b");
    check("a|b", rich("[[*x*]] y"), "a#strong[x|]b");
    check(
        "a\n\n|",
        rich("one\n\n[[two\n\n- *three*]]"),
        "a\n\ntwo\n\n- *three|*",
    );
}

/// Real documents keep much of their text inside functions the editor does not know.
#[test]
fn selections_inside_functions() {
    check(
        "#columns(2)[ab [[cd]] ef]",
        backspace,
        "#columns(2)[ab | ef]",
    );
    check("#columns(2)[ab [[cd]] ef]", delete, "#columns(2)[ab | ef]");
    check(
        "#columns(2)[ab [[cd]] ef]",
        typed("x"),
        "#columns(2)[ab x| ef]",
    );
    check(
        "#columns(2)[ab [[cd]] ef]",
        bold,
        "#columns(2)[ab *cd|* ef]",
    );
    check(
        "#columns(2)[ab *[[cd]]* ef]",
        bold,
        "#columns(2)[ab cd| ef]",
    );
    check("#columns(2)[a[[b\n\nc]]d]", backspace, "#columns(2)[a|d]");
    check("#columns(2)[a[[b]]c]", heading(1), "#columns(2)[= ab|c]");
    check(
        "#show: it => [x #it]\n#f(a: 1)[#g[u [[v]] z]]",
        backspace,
        "#show: it => [x #it]\n#f(a: 1)[#g[u | z]]",
    );
    check("#let x = [u [[v]] z]", backspace, "#let x = [u | z]");
    check("#table([a[[b], [c]]d])", backspace, "#table([|], [])");
    check("x[[y #columns(2)[ab]] cd]", backspace, "x|#columns(2)[ cd]");
    assert_eq!(
        copied("#columns(2)[ab *[[cd]]* ef]"),
        ("cd".into(), "*cd*".into())
    );
    assert_eq!(
        copied("#table([a[[b], [c]]d])"),
        (
            "ab\ncd".into(),
            "\n\n#table(\n  columns: 1,\n  [ab],\n  [cd],\n)\n\n".into()
        )
    );
}

#[test]
fn documents_open_on_the_first_words() {
    for (text, caret) in [
        ("#set page(header: [x])\n\na", 24),
        ("#columns(2)[\n  First]", 15),
        ("#let f(x) = [y]\n#f[a]", 19),
        ("", 0),
    ] {
        assert_eq!(Document::new(text).caret(), caret, "{text:?}");
    }
}

/// Random operations: the text stays valid and undo always goes back.
#[test]
fn random_editing_is_safe() {
    let start = "#set text(lang: \"en\")\n#let note(x) = [*#x*]\n\n= Title\n\nA *text* con _various
styles_ and #note[code] and $x^2$.\n\n- one\n- due *three*\n  - four\n\n#figure([x], caption: [y])\n\nEnd#footnote[Note.]";
    let mut seed = 12345u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for _ in 0..150 {
        let mut doc = Document::new(start);
        let mut clip = None;
        for _ in 0..40 {
            let before = doc.text().to_owned();
            let action = next(37);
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
                10 => drop(doc.set_heading(next(4) as usize)),
                12 => clip = doc.copy().or(clip),
                13 => drop(clip.as_ref().map(|c| doc.paste(c))),
                15 => drop(doc.toggle_list(ListKind::Bulleted)),
                16 => drop(doc.toggle_list(ListKind::Numbered)),
                17 => drop(doc.change_level(next(2) == 0)),
                18 => drop(doc.toggle(Style::ALL[next(6) as usize])),
                32 => drop(doc.set_look(&match next(4) {
                    0 => Look::Size(Some(9.0)),
                    1 => Look::Size(None),
                    2 => Look::Font(Some("X".into())),
                    _ => Look::Color(Some("#ff0000".into())),
                })),
                35 => drop(doc.caption(None)),
                36 => drop(doc.leave_figure(None)),
                34 => drop(doc.tab(next(3) == 0)),
                33 => drop(doc.set_alignment(
                    [Alignment::Left, Alignment::Center, Alignment::Right][next(3) as usize],
                )),
                29 => drop(doc.insert_formula(next(2) == 0)),
                30 => drop(doc.insert_citation("k")),
                31 => {
                    let places = doc.places();
                    if !places.is_empty() {
                        let _ = doc.insert_reference(&places[next(places.len() as u64) as usize]);
                    }
                }
                26 => drop(doc.insert_table(1, 2, next(2) == 0, Some("c"))),
                27 => drop(doc.next_cell(next(2) == 0)),
                28 => {
                    use TableChange::*;
                    let changes = [
                        RowAbove,
                        RowBelow,
                        ColumnBefore,
                        ColumnAfter,
                        DeleteRow,
                        DeleteColumn,
                    ];
                    let _ = doc.change_table(changes[next(6) as usize]);
                }
                23 => drop(doc.footnote()),
                24 => drop(doc.insert_block("#pagebreak()")),
                25 => drop(doc.toggle_quote()),
                21 => drop(doc.set_link("x.y", "a/b")),
                22 => drop(doc.remove_link()),
                20 => drop(doc.replace_all(
                    &query(["a", "b", " "][next(3) as usize]),
                    ["", "x", "1. "][next(3) as usize],
                )),
                19 => drop(doc.clear_styles()),
                14 => drop(doc.paste_plain("x *y*\n- z")),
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
                doc.text().contains("#let note(x)"),
                "{action}: {before:?} -> {:?}",
                doc.text()
            );
        }
        while doc.undo() {}
        assert_eq!(doc.text(), start);
    }
}

/// Every sequence of four commands, from different places: the mark of an empty line
/// is never next to words.
#[test]
fn hard_spaces_are_only_on_empty_lines() {
    let commands: [fn(&mut Document); 12] = [
        |d| _ = d.insert("a"),
        |d| _ = d.insert(" "),
        enter,
        heading_1,
        backspace,
        |d| d.move_by(false, false),
        |d| _ = d.set_heading(0),
        |d| d.move_by(true, false),
        |d| d.move_by(true, true),
        |d| d.move_by(false, true),
        |d| _ = d.paste_plain("x "),
        delete,
    ];
    for start in ["|", "b \n\n|~\n\nc ", "= b\n\n= |~\n\nc", "b |\n\nc \n\nd "] {
        for sequence in 0..12usize.pow(4) {
            let mut doc = open(start);
            let mut rest = sequence;
            for _ in 0..4 {
                commands[rest % 12](&mut doc);
                rest /= 12;
            }
            for line in doc.text().split("\n\n") {
                let words = line.trim().trim_start_matches(['=', ' ']);
                assert!(
                    words == "~" || !words.contains('~'),
                    "{start:?} {sequence}: {:?}",
                    doc.text()
                );
            }
        }
    }
}

#[test]
fn full_stops_after_formats() {
    check("#sym.pi|", typed("."), "#sym.pi.|");
    check("#sym.pi|", typed(".b"), "#sym.pi\\.b|");
    check("#sym.pi|", typed(". b"), "#sym.pi. b|");
    check("#h(1cm)|b", typed("."), "#h(1cm)\\.|b");
    let back = |d: &mut Document| _ = d.backspace();
    check("#sym.pi |.b", back, "#sym.pi|\\.b");
}

#[test]
fn a_page_break_goes_before_a_heading() {
    let page = |d: &mut Document| d.insert_block("#pagebreak()").unwrap();
    let rule = "#set heading(numbering: \"1.\")\n\n";
    check(
        &format!("{rule}= |Title\n\ntext"),
        page,
        &format!("{rule}~\n\n#pagebreak()\n\n= |Title\n\ntext"),
    );
    check("a\n\n= |*T*", page, "a\n\n#pagebreak()\n\n= *|T*");
    check(
        "== One |two <a>",
        page,
        "== One \n\n#pagebreak()\n\n== |two <a>",
    );
    check("= Title|\n\nb", page, "= Title\n\n#pagebreak()\n\n|\n\nb");
    // Also before a list, but not between its items.
    check("a\n\n+ |b\n+ c", page, "a\n\n#pagebreak()\n\n+ |b\n+ c");
    check("- b\n- |c\n\nd", page, "- b\n- c\n\n#pagebreak()\n\n|\n\nd");
}

#[test]
fn page_breaks_go_away_at_once() {
    let back = |d: &mut Document| _ = d.backspace();
    let forward = |d: &mut Document| _ = d.delete_forward();
    check("a\n\n#pagebreak()\n\n|b", back, "a\n\n|b");
    check("a|\n\n#pagebreak()\n\nb", forward, "a|\n\nb");
    check("a\n\n#pagebreak()\n\n|", back, "a|");
    check("#pagebreak()\n\n|b", back, "|b");
}

#[test]
fn a_format_after_a_line_break() {
    let color = |d: &mut Document| _ = d.toggle(Style::Strike);
    check("a \\|", color, "a \\ #strike[|]");
}

#[test]
fn what_other_programs_get() {
    let copy = |text: &str| open(text).copy().unwrap().plain;
    assert_eq!(copy("[[a#footnote[b] c]]"), "a c");
    assert_eq!(copy("[[a\n\n#pagebreak()\n\nb]]"), "a\n\n\n\nb");
    assert_eq!(copy("[[a#h(1em)b #emph[c];d /* e */]]"), "a b cd ");
    assert_eq!(
        copy("[[a\n\n#table(columns: 2, [b], [*c*], [d], [e])\n\nf]]"),
        "a\n\nb\tc\nd\te\n\nf"
    );
}

#[test]
fn whole_paragraphs_go_back_next_to_an_aligned_one() {
    let around = |d: &mut Document| {
        let copied = d.cut().unwrap();
        paste(d, &copied);
    };
    let text = "a *b*\n\n#align(center)[|c]\n\nd";
    check("[[a *b*\n\n#align(center)[]]c]\n\nd", around, text);
}

#[test]
fn enter_before_signs_that_are_words() {
    let enter = |d: &mut Document| _ = d.enter();
    check("a|= b", enter, "a\n\n|\\= b");
    check("a|- b", enter, "a\n\n|\\- b");
}

#[test]
fn the_semicolon_after_a_command_belongs_to_it() {
    check("[[a #emph[b]; c d]]", bold, "*a #emph[b]; c d|*");
    check("a #emph[bc]|; d", backspace, "a #emph[b|]; d");
}

#[test]
fn whole_paragraphs_go_back_next_to_a_link() {
    let around = |d: &mut Document| {
        let copied = d.cut().unwrap();
        paste(d, &copied);
    };
    check(
        "= #link(\"x.org\")[a][[b\n\n]]c",
        around,
        "= #link(\"x.org\")[a]b\n\n|c",
    );
}

#[test]
fn a_line_of_the_file_is_not_a_paragraph() {
    let around = |d: &mut Document| {
        let copied = d.cut().unwrap();
        paste(d, &copied);
    };
    check("a [[b\n]]c", around, "a b |c");
    check("a[[\nb]] c", around, "a b| c");
}

#[test]
fn what_is_written_after_a_variable_is_not_its_name() {
    check("#x|", typed("ab"), "#x;ab|");
    check("#x |b", backspace, "#x;|b");
    let paste = |d: &mut Document| d.paste_plain("-a").unwrap();
    check("#x| b", paste, "#x;-a| b");
    check("#x| b", typed("-"), "#x;-| b");
}

#[test]
fn square_brackets_in_the_text() {
    check("|[a] b", delete, "|a\\] b");
    check("[a]|", backspace, "\\[a|");
    check("[[[a]] b]", |d| d.insert("c").unwrap(), "c| b\\]");
    check("[[[a b]] c]", bold, "*\\[a b|* c\\]");
}

#[test]
fn titles_and_lists_leave_the_spaces_out() {
    let title = |d: &mut Document| d.set_heading(1).unwrap();
    check("[[a\n\n#v(1em)\n\nb]]", title, "= a\n\n#v(1em)\n\n= b|");
}

#[test]
fn words_are_deleted_whole() {
    let left = |d: &mut Document| _ = d.delete_word(false);
    let right = |d: &mut Document| _ = d.delete_word(true);
    check("one two|", left, "one |");
    check("one two |three", left, "one |three");
    check("one| two", right, "one|");
    check("a\n\n|b", left, "a|b");
    check("a|\n\nb c", right, "a|b c");
    check("- a\n- b|", left, "- a\n- |");
    check(
        "#table(columns: 2, [a|], [b])",
        right,
        "#table(columns: 2, [a|], [b])",
    );
    check("a #footnote[b|] c", left, "a #footnote[|] c");
}

#[test]
fn from_paragraph_to_paragraph() {
    let down = |d: &mut Document| d.move_paragraph(true, false);
    let up = |d: &mut Document| d.move_paragraph(false, false);
    check("a |b\nc\n\nd", down, "a b\nc\n\n|d");
    check("a\n\nb |c", up, "a\n\n|b c");
    check("= a b\n\n|c", up, "= |a b\n\nc");
    check("- a\n- b|", up, "- a\n- |b");
    let mut doc = Document::new("a\n\nb *c*\nd\n\ne");
    doc.set_caret(5, false);
    doc.select_paragraph();
    assert_eq!(doc.selection(), Some(3..10));
}

#[test]
fn signs_typed_first_start_a_list() {
    let sign = |s: &'static str| {
        move |d: &mut Document| {
            for c in s.chars() {
                d.insert(&c.to_string()).unwrap();
            }
            _ = d.start_block();
        }
    };
    check("|", sign("- "), "- |");
    check("a\n\n|b", sign("1. "), "a\n\n+ |b");
    check("a |", sign("- "), "a - |");
    let mut doc = Document::new("");
    sign("- ")(&mut doc);
    doc.undo();
    assert_eq!(doc.text(), "\\- ");
}

#[test]
fn signs_written_in_an_address() {
    check("h|ttp://a.b", typed("#"), "h\\#|ttp:/\\/a.b");
    check("http://a.b/|c", typed("("), "http://a.b/\\(|c");
    check("http://a.b/|c", typed("#"), "http://a.b/#|c");
}

#[test]
fn paragraphs_go_back_inside_an_aligned_one() {
    let around = |d: &mut Document| {
        let copied = d.cut().unwrap();
        paste(d, &copied);
    };
    let text = "#align(center)[a *b*\n\nc|d]";
    check("#align(center)[a [[*b*\n\nc]]d]", around, text);
}

#[test]
fn one_undo_for_what_replaces_the_selection() {
    let mut doc = open("a [[bc]] d");
    for c in ["x", "y", "z"] {
        doc.insert(c).unwrap();
    }
    assert_eq!(doc.text(), "a xyz d");
    doc.undo();
    assert_eq!(doc.text(), "a bc d");
}

#[test]
fn a_figure_is_selected_as_a_whole() {
    let text = "#set page(header: [#x])\n\na $b$ c";
    let mut doc = Document::new(text);
    let rule = text.find("#x").unwrap();
    doc.select_object(&(rule..rule + 2));
    assert_eq!(doc.selection(), None);
    let formula = text.find('$').unwrap();
    doc.select_object(&(formula..formula + 3));
    doc.delete_forward().unwrap();
    assert!(doc.text().ends_with("a  c"));
}

#[test]
fn a_command_does_not_select_anything() {
    check(
        "#align(center)[\n  #text(red)[a] \\\n\n  *b #h(1em) è| c*\n]",
        |d| {
            d.set_alignment(Alignment::Right).unwrap();
            assert_eq!(d.selection(), None);
            d.insert("w").unwrap();
        },
        "#align(center)[\n  #text(red)[a] \\ ]\n\n#align(right)[*b #h(1em) èw| c*\n]",
    );
}

#[test]
fn rules_stay_on_a_line_of_their_own() {
    check(
        "#align(center)[\n  *a [[b*\n]\n\n#let f(x) = [\n  *#x*\n\n  y\n]\n\n= ]]c",
        |d| d.backspace().unwrap(),
        "#align(center)[\n  *a |*]\n\n#let f(x) = [\n  *#x*\n\n  y\n]\n\nc",
    );
    check(
        "a [[b\n\n#set par(justify: true)\n\n]]c",
        |d| d.backspace().unwrap(),
        "a |\n\n#set par(justify: true)\n\nc",
    );
}

#[test]
fn half_a_pair_of_brackets_is_copied() {
    let again = |d: &mut Document| {
        let copied = d.cut().unwrap();
        paste(d, &copied);
    };
    check("[a[[b]\\\n[c]]d]", again, "\\[ab\\]\\\n\\[c|d\\]");
}

#[test]
fn out_of_a_note_with_the_arrows() {
    let right = |d: &mut Document| d.move_by(true, false);
    let left = |d: &mut Document| d.move_by(false, false);
    check("a#footnote[n|] b", right, "a#footnote[n]| b");
    check("a#footnote[n|]\n\nb", right, "a#footnote[n]|\n\nb");
    check("a#footnote[n|]", right, "a#footnote[n]|");
    check("a#footnote[|n] b", left, "a|#footnote[n] b");
    check("#footnote[n\n\nm]|", left, "|#footnote[n\n\nm]");
    // Nothing is selected half in and half out.
    let mut doc = Document::new("a#footnote[n] b");
    doc.set_caret(12, false);
    doc.move_by(true, true);
    assert_eq!(doc.selection(), None);
}

#[test]
fn the_arrows_enter_the_commands_of_the_writer() {
    let right = |d: &mut Document| d.move_by(true, false);
    let left = |d: &mut Document| d.move_by(false, false);
    check(
        "a|\n\n#f(x: 1)[\n  - b\n]\n\nc",
        right,
        "a\n\n#f(x: 1)[\n  - |b\n]\n\nc",
    );
    check("a\n\n#f[\n  b|\n]\n\nc", right, "a\n\n#f[\n  b\n]\n\n|c");
    check("a\n\n#f[\n  b\n]\n\n|c", left, "a\n\n#f[\n  b|\n]\n\nc");
    check(
        "a|\n\n#align(center)[\n  #text(red)[b]\n]",
        right,
        "a\n\n#align(center)[\n  #text(red)[|b]\n]",
    );
}

#[test]
fn commands_next_to_an_address() {
    let bold = |d: &mut Document| d.toggle(Style::Bold).unwrap();
    let note = |d: &mut Document| {
        d.footnote().unwrap();
        d.insert("x y").unwrap();
    };
    check(
        "see http://a.b|",
        note,
        "see #link(\"http://a.b\")#footnote[x y|]",
    );
    check(
        "http://a.b/c|_d",
        |d| d.insert(" ").unwrap(),
        "http://a.b/c |\\_d",
    );
    check("[[http://a.b]] c", bold, "#strong[http://a.b|] c");
    check("http://a.b[[c d]]", bold, "*http://a.bc d|*");
}

#[test]
fn a_rule_ends_with_its_line() {
    let typed = |d: &mut Document| {
        d.insert("(").unwrap();
        d.insert("a").unwrap();
    };
    check("#set text(red)|", typed, "#set text(red)\n\n(a|");
    check(
        "#set text(red)|",
        |d| d.toggle(Style::Bold).unwrap(),
        "#set text(red)\n\n*|*",
    );
}

#[test]
fn a_size_without_its_name() {
    let mut doc = Document::new("#text(20pt, red)[ab]");
    doc.set_caret(18, false);
    assert_eq!(doc.looks().size, Some(20.0));
    doc.set_size(12.0).unwrap();
    assert_eq!(doc.text(), "#text(size: 12pt, red)[ab]");
}

#[test]
fn an_aligned_paragraph_does_not_take_a_definition() {
    check(
        "[[a\n\n#let f(x) = x\n\nb]]",
        |d| d.set_alignment(Alignment::Center).unwrap(),
        "#align(center)[a]\n\n#let f(x) = x\n\n#align(center)[b|]",
    );
}

#[test]
fn a_slash_before_the_end_of_the_bold() {
    check("*24/|7* b", |d| d.enter().unwrap(), "*24\\/*\n\n*|7* b");
}

#[test]
fn letters_after_a_reference() {
    check("see @a| b", typed("s."), "see #ref(<a>)s.| b");
    check("see @a|", typed(". b"), "see @a. b|");
    check("see @a.|", typed("b"), "see #ref(<a>).b|");
    check("see @a.|", typed(" b"), "see @a. b|");
    check("see @a:|", typed("."), "see @a:.|");
    check("see @a[[ c]]d", backspace, "see #ref(<a>)|d");
}

#[test]
fn the_label_of_a_heading_is_the_last_thing() {
    let enter = |d: &mut Document| d.enter().unwrap();
    let right = |d: &mut Document| d.move_by(true, false);
    let left = |d: &mut Document| d.move_by(false, false);
    check("= A| <x>\n\nb", right, "= A <x>\n\n|b");
    check("= A <x>\n\n|b", left, "= A| <x>\n\nb");
    check("= A| <x>\n\nb", typed(" c"), "= A c| <x>\n\nb");
    check("= A| <x>\n\nb", enter, "= A <x>\n\n|\n\nb");
    check("= *A|* <x>\n\nb", enter, "= *A* <x>\n\n|\n\nb");
    check("= A|B <x>", enter, "= A\n\n= |B <x>");
    check("= A <x>\n\n|b", backspace, "= A|b <x>");
    check("= A| <x>\n\nb", delete, "= A|b <x>");
    let mut doc = Document::new("= A <x>");
    doc.move_to_edge(true, false);
    doc.insert("b").unwrap();
    assert_eq!(doc.text(), "= Ab <x>");
}

#[test]
fn a_new_row_starts_where_the_others_do() {
    check(
        "#figure(\n  table(\n    columns: 2,\n    [a], [b|],\n  ),\n)",
        |d| d.next_cell(false).unwrap(),
        "#figure(\n  table(\n    columns: 2,\n    [a], [b],\n    [|], [],\n  ),\n)",
    );
}

#[test]
fn the_edges_of_the_text_are_in_the_words() {
    let edge = |end| move |d: &mut Document| d.move_to_edge(end, false);
    let text = |a, b| format!("#align(center)[\n  #v(1cm)\n  #emph[{a}a]\n\n  b *c{b}*\n]\n");
    check(&text("", "|"), edge(false), &text("|", ""));
    // At the end, out of the format of the last word.
    let after = text("", "").replace("*c*", "*c*|");
    check(&text("|", ""), edge(true), &after);
}

#[test]
fn no_line_before_the_code_that_starts_a_block() {
    let right = |d: &mut Document| d.move_by(true, false);
    for code in [
        "#set text(red)\n  ",
        "#v(1em)\n  ",
        "#table([",
        "#v(1em)\n\n  #table([",
    ] {
        let end = if code.ends_with('[') { "])" } else { "" };
        for call in ["#align(center)", "#block(width: 1cm)"] {
            let text = |a, b| format!("a{a}\n\n{call}[\n  {code}{b}b{end}\n]\n\nc");
            check(&text("|", ""), right, &text("", "|"));
        }
    }
}

#[test]
fn cells_and_lists_of_other_programs() {
    let paste = |text: &'static str| move |d: &mut Document| d.paste_plain(text).unwrap();
    let across = "#show figure.where(kind: table): set block(breakable: true)\n\n";
    check(
        "a|",
        paste("Name\tPrice\nTea *\t1,20\n"),
        &format!(
            "{across}a\n\n#figure(table(\n  columns: 2,\n  [Name], [Price],\n  [Tea \\*], [1,20],\n))\n\n|"
        ),
    );
    check("a |b", paste("one\ttwo"), "a one two|b");
    check(
        "a\n\n|~",
        paste("Text:\n•\tone\no\ttwo\n•\tthree\nEnd\n1.\tfirst\n2.\tsecond"),
        "a\n\nText:\n\n- one\n  - two\n- three\n\nEnd\n\n+ first\n+ second|",
    );
    check("|", paste("• one\n• two\n"), "- one\n- two|");
    check(
        "|",
        paste("- one\n2 two\n1. x"),
        "\\- one\n\n2 two\n\n1\\. x|",
    );
}

#[test]
fn a_sign_alone_needs_its_space() {
    check("+|", typed("ab"), "+ ab|");
}

#[test]
fn comments_after_the_code_are_not_places_to_write() {
    for code in [
        "#let b = 2 // z",
        "#let b = 2; // z",
        "#set text(red) /* z */",
        "#v(1em)  // z",
    ] {
        let text = |a, b| format!("{code}\n\na{a}\n\n{code}\n\n{b}end");
        check(&text("|", ""), |d| d.move_by(true, false), &text("", "|"));
        check(&text("", "|"), |d| d.move_by(false, false), &text("|", ""));
        let start = format!("{code}\n\n|a b");
        check(&start, |d| d.move_word(false, false), &start);
        check(&start, |d| d.move_by(false, false), &start);
    }
}

#[test]
fn a_page_break_goes_after_what_cannot_be_divided() {
    let page = |d: &mut Document| _ = d.insert_block("#pagebreak()");
    let own = "#let note(body) = block(inset: 1em, body)\n\n#note[a";
    check(
        &format!("{own}|b]\n\nc"),
        page,
        &format!("{own}b]\n\n#pagebreak()\n\n|\n\nc"),
    );
    let part = "#let part(body) = page(block(body))\n\n#part[a";
    check(
        &format!("{part}|b]"),
        page,
        &format!("{part}\n\n#pagebreak()\n\n|b]"),
    );
    let mut doc = Document::new("#columns(2)[one two]");
    doc.set_caret(16, false);
    assert_eq!(doc.insert_block("#pagebreak()"), Err(Refusal::Columns));
}

#[test]
fn a_caption_on_its_own_line() {
    for (sign, comma) in [("", ","), (",", "")] {
        let from = format!("#figure(\n  image(\"a.png\"){sign} // pic\n)");
        let mut doc = Document::new(&from);
        doc.caption(Some(0..from.len())).unwrap();
        let end = if comma.is_empty() { "," } else { "" };
        let to = format!("#figure(\n  image(\"a.png\"), // pic\n  caption: []{end}\n)");
        assert_eq!(doc.text(), to);
        assert_eq!(doc.caret(), to.find("[]").unwrap() + 1);
    }
}

#[test]
fn where_a_new_formula_is() {
    for text in [
        "a|b",
        "#table(columns: 1, [a|b])",
        "#align(center)[a|b]",
        "a|\n\n#pagebreak()",
        "|",
    ] {
        let mut doc = Document::new(&text.replace('|', ""));
        doc.set_caret(text.find('|').unwrap(), false);
        let range = doc.insert_formula(true).unwrap();
        assert_eq!(&doc.text()[range], "$ x $", "in {text}");
    }
}

#[test]
fn a_label_goes_where_its_heading_goes() {
    let center = |d: &mut Document| d.set_alignment(Alignment::Center).unwrap();
    let left = |d: &mut Document| d.set_alignment(Alignment::Left).unwrap();
    let quote = |d: &mut Document| d.toggle_quote().unwrap();
    let contents = |d: &mut Document| d.insert_block("#outline()").unwrap();
    check(
        "= On|e <one>\n\na",
        center,
        "#align(center)[= On|e <one>]\n\na",
    );
    check(
        "#align(center)[= On|e <one>]\n\na",
        left,
        "= On|e <one>\n\na",
    );
    check(
        "= On|e <one>\n\na",
        quote,
        "#quote(block: true)[= On|e <one>]\n\na",
    );
    check(
        "= On|e <one>\n\na",
        contents,
        "= One <one>\n\n#outline()\n\n|\n\na",
    );

    let mut doc = Document::new("= One\n\na");
    doc.set_caret(5, false);
    let place = doc.places().remove(0);
    doc.insert_reference(&place).unwrap();
    assert_eq!(doc.text(), "= One#link(<one>)[One] <one>\n\na");
}

#[test]
fn a_copy_has_no_label_of_its_own() {
    let mut doc = Document::new("= One <one>\n\n#figure([a]) <two>\n\nSee @two.");
    doc.select_all();
    let copied = doc.copy().unwrap();
    doc.move_to_edge(true, false);
    doc.enter().unwrap();
    paste(&mut doc, &copied);
    assert_eq!(doc.text().matches("<one>").count(), 1);
    assert_eq!(doc.text().matches("<two>").count(), 1);
    assert_eq!(doc.text().matches("@two").count(), 2);
    // The names in the commands are references.
    let mut doc = Document::new("= One <one>\n\nSee #ref(<one>)x.");
    doc.set_caret(16, false);
    doc.set_caret(doc.text().len(), true);
    assert_eq!(doc.copy().unwrap().typst, " #ref(<one>)x.");
    let copied = doc.copy().unwrap();
    doc.set_caret(doc.text().len(), false);
    paste(&mut doc, &copied);
    assert_eq!(doc.text().matches("#ref(<one>)").count(), 2);

    // What is moved keeps it.
    let mut doc = Document::new("= One <one>\n\n#figure([a]) <two>\n\nSee @two.");
    doc.select_all();
    let cut = doc.cut().unwrap();
    paste(&mut doc, &cut);
    assert_eq!(doc.text().matches("<two>").count(), 1);
}

#[test]
fn a_line_break_copied_at_the_end_of_a_format() {
    let copied = |text: &str| {
        let mut doc = Document::new(&text.replace("[[", "").replace("]]", ""));
        doc.set_caret(text.find("[[").unwrap(), false);
        doc.set_caret(text.find("]]").unwrap() - 2, true);
        doc.copy().unwrap().typst
    };
    assert_eq!(copied("#text(red)[[[one \\\n]]two]"), "#text(red)[one] \\ ");
    assert_eq!(copied("*[[one \\\n]]two*"), "*one* \\ ");
}

#[test]
fn a_correction_across_formats() {
    let mut doc = Document::new("a #strong[bc]d");
    doc.correct(&(10..14), "x").unwrap();
    assert_eq!(doc.text(), "a #strong[x]");
    let mut doc = Document::new("a *bc* #emph[de]");
    doc.correct(&(3..14), "x").unwrap();
    assert_eq!(doc.text(), "a *x*#emph[e]");
}

#[test]
fn brackets_in_an_address() {
    check("|", typed("http://a.b/c_(d"), "http://a.b/c_\\(d|");
    check("|", typed("http://a.b/c_(d) e"), "http://a.b/c_(d) e|");
    check("|", typed("(http://a.b/c) e"), "(http://a.b/c) e|");
    check("|", typed("http://a.b/c,(d) e"), "http://a.b/c,(d) e|");
    check("|", typed("http://a.b/c (d) e"), "http://a.b/c (d) e|");
    let two = "https://a.b/c http://a.b/c_(d)|";
    check("https://a.b/c |", typed("http://a.b/c_(d)"), two);
}

#[test]
fn a_reference_in_an_empty_format() {
    let mut doc = Document::new("**Above\n\n#figure([a], caption: [Legend])");
    doc.set_caret(1, false);
    let place = doc.places().remove(0);
    doc.insert_reference(&place).unwrap();
    let to = "#strong[@fig-legend]Above\n\n#figure([a], caption: [Legend]) <fig-legend>";
    assert_eq!((doc.text(), doc.caret()), (to, 19));
}

#[test]
fn what_comes_next_to_an_address_or_a_command() {
    let bold = |d: &mut Document| d.toggle(Style::Bold).unwrap();
    let delete = |d: &mut Document| d.delete_forward().unwrap();
    check("http://a.b/c,|", bold, "#link(\"http://a.b/c\"),*|*");
    check(
        "http://a.b/c| *d*",
        delete,
        "#link(\"http://a.b/c\")#strong[|d]",
    );
    check(
        "http://a.b/c,| #emph[d]",
        delete,
        "#link(\"http://a.b/c\"),|#emph[d]",
    );
    check("#text(red)[a].|\n\nb", delete, "#text(red)[a]\\.|b");
    check("= _One_| <a>\n\nb", delete, "= _One_ |b <a>");
    check("#text(red)[a]|b;c", delete, "#text(red)[a|]\\;c");
    check(
        "http://a.b/c,| #text(red)[d]",
        delete,
        "#link(\"http://a.b/c\"),|#text(red)[d]",
    );
    let back = |d: &mut Document| d.backspace().unwrap();
    check(
        "#text(red)[a].\n\n#align(center)[|b]",
        back,
        "#text(red)[a]\\.|b",
    );
    check("[[= One]] <a>\n\nb", back, "= |\n\nb");
    let site = |d: &mut Document| d.set_link("x.org", "site").unwrap();
    let link = "#link(\"http://a.b/c\"),#link(\"https://x.org\")[site]|";
    check("http://a.b/c,|", site, link);
    let page = |d: &mut Document| d.insert_block("#pagebreak()").unwrap();
    check("- a\n  - |\n\nb", page, "- a\n\n#pagebreak()\n\n|\n\nb");
}

#[test]
fn signs_at_the_start_of_the_new_line() {
    let enter = |d: &mut Document| d.enter().unwrap();
    check(
        "#text(red)[a|= b]",
        enter,
        "#text(red)[a]\n\n#text(red)[|\\= b]",
    );
    check(
        "#text(red)[a|1. b]",
        enter,
        "#text(red)[a]\n\n#text(red)[|1\\. b]",
    );
    check("- a|- b", enter, "- a\n- |\\- b");
    check("a|= b", enter, "a\n\n|\\= b");
    check("a|-b", enter, "a\n\n|-b");
}

#[test]
fn a_heading_joined_to_a_paragraph_keeps_its_label() {
    let delete = |d: &mut Document| d.backspace().unwrap();
    check("= On[[e <a>\n\nTw]]o\n\nb", delete, "= On|o <a>\n\nb");
    check("= On[[e <a>\n\nTwo]]\n\nb", delete, "= On| <a>\n\nb");
    check("[[= One <a>\n\nTw]]o\n\nb", delete, "= |o\n\nb");
}

#[test]
fn a_formula_at_the_end_of_a_heading() {
    let mut doc = Document::new("= a $x$ <l>\n\nb");
    doc.set_caret(11, false);
    let range = doc.insert_formula(false).unwrap();
    assert_eq!(doc.text(), "= a $x$$x$ <l>\n\nb");
    assert_eq!(range, 7..10);
}

#[test]
fn the_caret_stays_in_the_paragraph_that_is_aligned() {
    let center = |d: &mut Document| d.set_alignment(Alignment::Center).unwrap();
    let to = "#align(center)[a|]\n\n#align(right)[b]";
    check("#align(right)[a |\n\nb]", center, to);
}

#[test]
fn a_table_pasted_back_in_its_block() {
    let from = "a\n\n#block(width: 90%)[\n  #grid(\n    columns: 2,\n    [a], [b],\n  )\n]\n";
    let mut doc = Document::new(from);
    doc.move_to_edge(true, false);
    doc.backspace().unwrap();
    let cut = doc.cut().unwrap();
    assert!(!doc.text().contains("#grid"));
    paste(&mut doc, &cut);
    assert!(
        doc.text()
            .contains("  #grid(\n    columns: 2,\n    [a], [b],\n  )"),
        "{}",
        doc.text()
    );
}

#[test]
fn enter_in_a_coloured_item() {
    let enter = |d: &mut Document| d.enter().unwrap();
    let red = |a: &str, b: &str| format!("#text(red)[{a}]{b}");
    let to = format!("- {}\n- {}", red("on", ""), red("|e", " two"));
    check("- #text(red)[on|e] two", enter, &to);
    let to = format!("- {}\n- {}\n- c", red("b", ""), red("|", ""));
    check("- #text(red)[b|]\n- c", enter, &to);
    check("+ a\n+ #text(red)[|]", enter, "+ a\n\n#text(red)[|]");
    let to = format!("+ *a {}*\n+ *{}*", red("on", ""), red("|e", ""));
    check("+ *a #text(red)[on|e]*", enter, &to);
    let to = format!("/ {}:\n/ {}", red("T", ""), red("|erm", ": what"));
    check("/ #text(red)[T|erm]: what", enter, &to);
    let to = format!("= {}\n\n= {}", red("on", ""), red("|e", " two"));
    check("= #text(red)[on|e] two", enter, &to);
    let to = format!("a {}\n\n{}", red("on", ""), red("|e", " two"));
    check("a #text(red)[on|e] two", enter, &to);
}

#[test]
fn everything_in_a_box_is_cut_and_pasted_back() {
    let again = |from: &str| {
        let mut doc = Document::new(from);
        doc.select_all();
        let cut = doc.cut().unwrap();
        paste(&mut doc, &cut);
        doc.text().to_owned()
    };
    let columns = "#columns(2)[\n  = One\n\n$ x $\n\n  Two\n\n  #colbreak()\n\n  Three.|]";
    let columns = columns.replace('|', "");
    assert_eq!(again(&columns), columns);
    // A page break cannot be there: the rest can.
    let mut doc = Document::new("#columns(2)[c ]");
    doc.set_caret(14, false);
    let copied = Copied {
        plain: String::new(),
        typst: "a $x$\n\n#pagebreak()\n\nb".into(),
    };
    paste(&mut doc, &copied);
    assert_eq!(doc.text(), "#columns(2)[c a $x$\n\nb]");
}

#[test]
fn a_sign_copied_from_the_middle_of_a_line() {
    for (from, to) in [
        ("= a [[/ k: v]]", "\\/ k: v|"),
        ("a [[- b *c*]]", "\\- b *c|*"),
        ("a [[1. b]]", "1\\. b|"),
    ] {
        let mut doc = open(from);
        let copied = doc.copy().unwrap();
        check("|", |d| paste(d, &copied), to);
        doc.cut().unwrap();
        paste(&mut doc, &copied);
        assert!(!doc.text().contains("\n"), "{}", doc.text());
    }
}

#[test]
fn the_end_of_a_document_that_ends_with_a_comment() {
    for (from, to) in [
        ("a\n\n// c\n", "a\n\n// c\nw|"),
        ("a\n\n// c", "a\n\n// c\nw|"),
        ("a // c\n", "aw| // c\n"),
        ("#let x = 1 // c", "#let x = 1 // c\nw|"),
    ] {
        let mut doc = Document::new(from);
        doc.move_to_edge(true, false);
        doc.insert("w").unwrap();
        assert_eq!(show(&doc), to);
    }
    let mut doc = open("a\n\n// c\n[[End.]]");
    let cut = doc.cut().unwrap();
    doc.move_to_edge(true, false);
    paste(&mut doc, &cut);
    assert_eq!(show(&doc), "a\n\n// c\nEnd.|");
}

#[test]
fn comments_are_pasted_as_comments() {
    let mut doc = open("[[a\n\n// c\nEnd.]]");
    let cut = doc.cut().unwrap();
    paste(&mut doc, &cut);
    assert_eq!(show(&doc), "a\n\n// c\nEnd.|");
    let mut doc = open("[[a\n\n// c\n]]End.");
    let cut = doc.cut().unwrap();
    paste(&mut doc, &cut);
    assert!(doc.text().contains("\n// c"), "{}", doc.text());
    assert!(doc.text().ends_with("\nEnd."), "{}", doc.text());
}

#[test]
fn terms_are_cut_with_what_they_mean() {
    let cut = |d: &mut Document| _ = d.cut().unwrap();
    check("/ [[Term: what\n/ ]]Other: more", cut, "/ |Other: more");
    check("/ Te[[rm: wh]]at", cut, "/ Te|: at");
    let copied = open("/ a[[Term: what\n/ Oth]]er: more").copy().unwrap();
    assert_eq!(copied.typst, "Term: what\n/ Oth");
    check(
        "/ A: b\n/ [[Term: what\n/ Oth]]er: more",
        cut,
        "/ A: b\n/ |er: more",
    );
    let copied = open("/ Te: [[wh]]at").copy().unwrap();
    assert_eq!((&*copied.typst, &*copied.plain), ("wh", "wh"));
    let copied = open("/ [[Term: what\n/ Oth]]er: more").copy().unwrap();
    assert_eq!(copied.plain, "/ Term: what\n/ Oth");
    check("|", |d| paste(d, &copied), "/ Term: what\n/ Oth:|");
}

#[test]
fn a_number_before_a_full_stop() {
    check("|. b", typed("1"), "1|\\. b");
}

#[test]
fn a_quote_that_ends_keeps_who_said_it() {
    let quote = |d: &mut Document| d.toggle_quote().unwrap();
    let from = "#quote(block: true, attribution: [Some *one*])[a| b]\n\nc";
    check(from, quote, "a| b\n\n--- Some *one*\n\nc");
    let from = "#quote(block: true, attribution: \"A_b\")[a|]";
    check(from, quote, "a|\n\n--- A\\_b");
}

#[test]
fn enter_in_an_address() {
    let to = "http://a.b/c\n\n|\\_d e";
    check("http://a.b/c|_d e", enter, to);
}

#[test]
fn a_full_stop_that_comes_next_to_a_command() {
    let cut = |d: &mut Document| _ = d.cut().unwrap();
    let to = "#link(\"x\")[a |];.org b";
    check("#link(\"x\")[a [[b]:/c]].org b", cut, to);
}

#[test]
fn a_bracket_after_the_comma_of_an_address() {
    let to = "http://a.b/c,\\(a|, ok";
    check("http://a.b/c,|, ok", typed("(a"), to);
}

#[test]
fn corrections_of_more_paragraphs() {
    let mut doc = open("#columns(2)[\n  = [[Left <left>\n\n#link(<left>)[Left] ]]\n\n  Some\n]");
    let range = doc.selection().unwrap();
    _ = doc.correct(&range, "right");
}

#[test]
fn coloured_words_are_in_their_item() {
    let doc = open("a\n\n+ b #text(red)[Al|pha]");
    assert_eq!(doc.list_kind(), Some(ListKind::Numbered));
    let deeper = |d: &mut Document| d.change_level(true).unwrap();
    check("- a\n- #text(red)[b|]", deeper, "- a\n  - #text(red)[b|]");
    let bullets = |d: &mut Document| d.toggle_list(ListKind::Bulleted).unwrap();
    check("- a\n- #text(red)[b|]", bullets, "- a\n\n#text(red)[b|]");
}

#[test]
fn delete_at_the_end_brings_the_words_below() {
    check("- b|\n- d e", delete, "- b|d e");
    check("- b|\n  - d\n- e", delete, "- b|d\n- e");
    check("a|\n\n= d\n\ne", delete, "a|d\n\ne");
    check("= a|\n\n= d", delete, "= a|d");
    check(
        "- #text(red)[b|]\n- #text(red)[d]",
        delete,
        "- #text(red)[b|d]",
    );
    check("- #text(red)[b|]\n- d", delete, "- #text(red)[b|]d");
}

#[test]
fn lists_and_headings_right_after_a_bracket() {
    let bullets = |d: &mut Document| d.toggle_list(ListKind::Bulleted).unwrap();
    let title = |d: &mut Document| d.set_heading(1).unwrap();
    let table = |cell: &str| format!("#table(columns: 2, [{cell}], [b])");
    check(&table("- a|"), bullets, &table("a|"));
    check(&table("- a|"), title, &table("= a|"));
    check("#align(center)[- a|]", bullets, "#align(center)[a|]");
    check("#align(center)[- a|]", title, "#align(center)[= a|]");
    check("  - a\n  - b|", title, "  - a\n  = b|");
}

#[test]
fn an_alignment_that_is_there_already() {
    let center = |d: &mut Document| d.set_alignment(Alignment::Center).unwrap();
    let from = "#align(center)[a\n\nb|\n\nc]";
    check(from, center, from);
}

#[test]
fn delete_at_the_end_of_a_quote() {
    let from = "#quote(block: true)[a\n\nb|]\n\nc *d*\n\ne";
    check(from, delete, "#quote(block: true)[a\n\nb|c *d*]\n\ne");
}

#[test]
fn the_caret_after_a_format_that_was_not_used() {
    let right = |d: &mut Document| d.move_by(true, false);
    let mut doc = open("One*|**bold* and");
    right(&mut doc);
    assert_eq!(show(&doc), "One#strong[b|old] and");
}

#[test]
fn cut_from_a_link_to_the_label() {
    let mut doc = open("#text(red)[#link(\"x\")[[[One];] <on]]e>\n\nSee");
    _ = doc.cut();
}

#[test]
fn a_size_after_a_line_break_before_the_label() {
    let size = |d: &mut Document| d.set_look(&Look::Size(Some(20.0))).unwrap();
    check("= a \\ <l>|", size, "= a \\ #text(size: 20pt)[|]<l>");
}

#[test]
fn bold_letters_pasted_before_a_bracket() {
    let mut doc = open("*a[[b]](c)*");
    let copied = doc.copy().unwrap();
    doc.set_caret(3, false);
    paste(&mut doc, &copied);
    assert!(!doc.text().contains("](c"), "{}", doc.text());
}

#[test]
fn a_table_of_contents_does_not_join_a_heading() {
    let mut doc = open("= a\n\n|#outline()\n\nb");
    _ = doc.backspace();
    assert!(doc.text().contains("\n\n#outline()"), "{}", doc.text());
}

#[test]
fn tables_with_lines_and_alignments() {
    use TableChange::*;
    let t = "#table(\n  columns: (1fr, 2fr),\n  align: (left, right),\n  table.header([a], [b|]),\n  [c], [d],\n  table.hline(),\n  [e], [f],\n)";
    check(
        t,
        table(ColumnAfter),
        "#table(\n  columns: (1fr, 2fr, 2fr),\n  align: (left, right, right),\n  table.header([a], [b], [|]),\n  [c], [d], [],\n  table.hline(),\n  [e], [f], [],\n)",
    );
    check(
        t,
        table(DeleteColumn),
        "#table(\n  columns: (1fr,),\n  align: (left,),\n  table.header([a|]),\n  [c],\n  table.hline(),\n  [e],\n)",
    );
    let t = "#table(\n  [a|],\n  [b],\n)";
    let to = "#table(\n  columns: 2,\n  [a], [|],\n  [b], [],\n)";
    check(t, table(ColumnAfter), to);
    let t = "#grid(columns: 2, image(\"x\"), [b|])";
    let to = "#grid(columns: 2, image(\"x\"), [b],\n  [|], [])";
    check(t, |d| d.next_cell(false).unwrap(), to);
    check(t, |d| _ = d.next_cell(true), t);
}

#[test]
fn tables_with_merged_cells() {
    use TableChange::*;
    let wide =
        |head: &str, n: usize| format!("#table(\n  columns: {n},\n  {head},\n  [c], [d], [e],\n)");
    let t = wide("[a], table.cell(colspan: 2)[b|]", 3);
    let to =
        "#table(\n  columns: 4,\n  [a], table.cell(colspan: 2)[b], [|],\n  [c], [d], [e], [],\n)";
    check(&t, table(ColumnAfter), to);
    let to = "#table(\n  columns: 2,\n  [a], [b|],\n  [c], [e],\n)";
    check(&t, table(DeleteColumn), to);
    let t = wide("[a], table.cell(colspan: 2)[b]", 3).replace("[d]", "[d|]");
    let to = "#table(\n  columns: 4,\n  [a], table.cell(colspan: 3)[b],\n  [c], [d], [|], [e],\n)";
    check(&t, table(ColumnAfter), to);
    let tall = |n: usize, rest: &str| {
        format!("#table(\n  columns: 2,\n  table.cell(rowspan: {n})[a], [b],\n{rest}  [d], [e],\n)")
    };
    let t = tall(2, "  [c|],\n");
    check(&t, table(RowAbove), &tall(3, "  [|],\n  [c],\n"));
    check(&t, table(RowBelow), &tall(2, "  [c],\n  [], [|],\n"));
    let to = "#table(\n  columns: 2,\n  [a], [b],\n  [d], [e|],\n)";
    check(&t, table(DeleteRow), to);
    // The cell that starts here goes down.
    let t = t.replace('|', "").replace("[b]", "[b|]");
    check(
        &t,
        table(DeleteRow),
        "#table(\n  columns: 2,\n  [a], [c|],\n  [d], [e],\n)",
    );
}

#[test]
fn a_part_of_an_address_is_cut_and_pasted_back() {
    let mut doc = open("http://a.b/c[[_d, ok\n\n$ x $]]\n\ne");
    let cut = doc.cut().unwrap();
    assert_eq!(cut.typst, "\\_d, ok\n\n$ x $");
    paste(&mut doc, &cut);
    assert!(doc.text().contains("_d, ok\n\n$ x $"), "{}", doc.text());
}

#[test]
fn commands_on_more_cells() {
    let table = |a: &str, b: &str, c: &str| format!("#table(columns: 2, [{a}], [{b}], [{c}], [d])");
    let run = |from: &str, action: &dyn Fn(&mut Document)| {
        let mut doc = Document::new(from);
        doc.set_caret(from.find("[a").unwrap() + 1, false);
        doc.set_caret(from.find("c]").unwrap() + 1, true);
        action(&mut doc);
        let text = doc.text().to_owned();
        assert!(doc.selection().is_some());
        doc.undo();
        assert_eq!(doc.text(), from);
        text
    };
    let center = |d: &mut Document| d.set_alignment(Alignment::Center).unwrap();
    let centered = |s: &str| format!("#align(center)[{s}]");
    let from = table("a", "", "c");
    assert_eq!(
        run(&from, &center),
        table(&centered("a"), "", &centered("c"))
    );
    let bullets = |d: &mut Document| d.toggle_list(ListKind::Bulleted).unwrap();
    let from = table("a", "- b", "c");
    assert_eq!(run(&from, &bullets), table("- a", "- b", "- c"));
    let from = table("a", "b", "c");
    let twice = |d: &mut Document| {
        bullets(d);
        bullets(d);
    };
    let mut doc = open(&from.replace("[a]", "[|a]"));
    doc.set_caret(from.find("c]").unwrap() + 1, true);
    twice(&mut doc);
    assert_eq!(doc.text(), from);
}

#[test]
fn a_list_of_aligned_paragraphs() {
    let mut doc = open("#align(center)[a [[b]\n\nc]] d");
    doc.toggle_list(ListKind::Bulleted).unwrap();
    assert_eq!(doc.text(), "#align(center)[- a b]\n\n- c d");
}

#[test]
fn the_colon_of_a_term_is_not_a_step() {
    let left = |d: &mut Document| d.move_by(false, false);
    let right = |d: &mut Document| d.move_by(true, false);
    check("/ Te: |ab", left, "/ Te|: ab");
    check("/ Te|: ab", right, "/ Te: |ab");
    check("/ #text(red)[Te]: |ab", left, "/ #text(red)[Te|]: ab");
}

#[test]
fn delete_at_the_end_of_a_figure() {
    // Nothing joins it: the caret goes on, and only a second key deletes.
    let figure = "#figure(image(\"a\"), caption: [C *d*])";
    let after = format!("{figure}\n\n|b");
    check(
        &after.replace("d*", "d|*").replace("|b", "b"),
        delete,
        &after,
    );
    // Under it, the caret is seen before the next words already.
    check(
        &format!("{figure}|\n\nbc"),
        delete,
        &after.replace('b', "c"),
    );
    check("$ x $|\n\n*bc*", delete, "$ x $\n\n*|c*");
    let table = "#table(\n  [a],\n)";
    check(
        &format!("{figure}| <x>\n\n= b"),
        delete,
        &format!("{figure} <x>\n\n= |"),
    );
    check(
        &format!("a\n\n{figure}|"),
        delete,
        &format!("a\n\n{figure}|"),
    );
    let mut doc = open(&format!("{figure}|\n\n{table}\n\nb"));
    delete(&mut doc);
    let selected = doc.selection().map(|range| &doc.text()[range]);
    assert_eq!(selected, Some(table));
    let from = "#align(center)[#image(\"a\")]|\n\nb";
    let mut doc = open(from);
    _ = doc.delete_forward();
    assert_eq!(doc.text(), from.replace('|', ""));
}

#[test]
fn figures_written_by_hand() {
    let to_caption = |d: &mut Document| {
        let image = d.text().find("image").unwrap();
        d.caption(Some(image - 1..image)).unwrap();
    };
    let from = "#figure(caption: [C])[#image(\"a\")]|\n\nb";
    check(
        from,
        to_caption,
        "#figure(caption: [C|])[#image(\"a\")]\n\nb",
    );
    let from = "#figure(\n  image(\"a\"),\n  caption: [C|],\n  placement: top,\n)";
    let to = "#figure(\n  image(\"a\"),\n  caption: [C|],\n)";
    check(from, |d| d.set_placement(None, "none").unwrap(), to);
}

#[test]
fn a_question_mark_after_a_hyphen() {
    check("|", typed("a-?"), "a-\\?|");
    check("a|? b", typed("-"), "a-|\\? b");
    check("a-|b? c", delete, "a-|\\? c");
    check("|", |d| d.paste_plain("(-?)").unwrap(), "(-\\?)|");
}

#[test]
fn a_sign_left_alone_on_its_line() {
    let enter = |d: &mut Document| d.enter().unwrap();
    check("-|b", enter, "\\-\n\n|b");
    check("1.|b", enter, "1\\.\n\n|b");
    check("/|b", enter, "\\/\n\n|b");
    check("a\n\n/|\\/b", enter, "a\n\n\\/\n\n|\\/b");
    check("/|b", typed(" "), "\\/ |b");
    check("/|b\n\nc", delete, "\\/|\n\nc");
    check("-|b", typed(" "), "- |b");
    check("-|b", |d| d.line_break().unwrap(), "\\- \\\n|b");
    check("/|b", |d| d.line_break().unwrap(), "\\/ \\\n|b");
}

#[test]
fn delete_before_a_space_at_the_start_of_a_command() {
    check("#note[\n  | it.\n]", delete, "#note[\n   |t.\n]");
}

#[test]
fn enter_on_an_empty_item_goes_up_one_level() {
    let enter = |d: &mut Document| d.enter().unwrap();
    check("- a\n  - b\n  - |\n- c", enter, "- a\n  - b\n- |\n- c");
    check("- a\n  - b\n- |", enter, "- a\n  - b\n\n|");
    check("+ a\n  - b\n  - |", enter, "+ a\n  - b\n+ |");
    check("- a\n  - |\n  - c", enter, "- a\n- |\n  - c");
}

#[test]
fn an_item_that_changes_level_takes_the_sign_of_the_others() {
    let up = |d: &mut Document| d.change_level(false).unwrap();
    let down = |d: &mut Document| d.change_level(true).unwrap();
    check("+ a\n  - b|\n+ c", up, "+ a\n+ b|\n+ c");
    check("1. a\n   - b|", up, "1. a\n2. b|");
    check("- a\n  + b\n- c|", down, "- a\n  + b\n  + c|");
    check("- a\n- c|", down, "- a\n  - c|");
}

#[test]
fn a_quote_of_a_list_with_an_empty_item() {
    let quote = |d: &mut Document| d.toggle_quote().unwrap();
    check(
        "- a\n  - |\n- b",
        quote,
        "#quote(block: true)[- a\n  - |]\n- b",
    );
}

#[test]
fn a_term_cut_in_the_middle_of_its_description() {
    let from = "a t[[wo\n\n/ B: thr]]ee";
    check(from, |d| _ = d.cut().unwrap(), "a t|ee");
    check(
        "/ A: t[[wo\n/ B: thr]]ee",
        |d| _ = d.cut().unwrap(),
        "/ A: t|ee",
    );
    check(
        "/ A[[a: two\n/ B: thr]]ee",
        |d| _ = d.cut().unwrap(),
        "/ A|: ee",
    );
    let back = |d: &mut Document| {
        let copied = d.cut().unwrap();
        paste(d, &copied);
    };
    check(from, back, "a two\n\n/ B: thr|ee");
    check("/ A[[a: two\n/ B: thr]]ee", back, "/ Aa: two\n/ B: thr|ee");
    check("/ B[[b: thr]]ee", back, "/ Bb: thr|ee");
}

#[test]
fn delete_on_an_empty_paragraph_at_the_start_of_a_command() {
    check(
        "#columns(2)[\n  |\n\n  Words.\n]",
        delete,
        "#columns(2)[\n  |Words.\n]",
    );
}

#[test]
fn a_word_with_a_sign_in_it_is_divided() {
    check("a|_b c", typed(" "), "a |\\_b c");
    check("a_|b c", typed(" "), "a\\_ |b c");
    check("a|*b *c*", typed("."), "a.|\\*b *c*");
    check("|a_b c", delete, "|\\_b c");
    check("a_b| c", backspace, "a\\_| c");
    check("a|_b c", |d| d.enter().unwrap(), "a\n\n|\\_b c");
    check("[[a]]_b c", |d| d.paste_plain("x y").unwrap(), "x y|\\_b c");
}

#[test]
fn an_address_that_loses_a_bracket_is_text() {
    let from = "http://a.b/c_d(e|) f";
    check(from, typed(" "), "http:\\/\\/a.b/c\\_d(e |) f");
    check(from, delete, "http:\\/\\/a.b/c\\_d(e| f");
    check(
        from,
        |d| d.enter().unwrap(),
        "http:\\/\\/a.b/c\\_d(e\n\n|) f",
    );
    check(from, typed("]"), "http:\\/\\/a.b/c\\_d(e\\]|) f");
}

#[test]
fn bold_words_divided_before_a_slash() {
    check("*a|/b*", |d| d.enter().unwrap(), "*a*\n\n*|\\/b*");
}

#[test]
fn a_command_after_a_broken_address_stays_a_command() {
    let from = "http://a.b/c(d)|, o#text(red)[k]";
    let mut doc = open(from);
    doc.move_by(false, true);
    doc.insert("x").unwrap();
    assert!(doc.text().ends_with(", o#text(red)[k]"), "{}", doc.text());
    let from = "http://a.b/c|( #text(fill: rgb(\"#ff0000\"))[k]";
    let mut doc = open(from);
    _ = doc.delete_forward();
    assert!(
        doc.text().contains("#text(fill: rgb(\"#ff0000\"))[k]"),
        "{}",
        doc.text()
    );
}

#[test]
fn bold_words_that_start_with_a_slash() {
    let bold = |d: &mut Document| d.toggle(Style::Bold).unwrap();
    check("[[/b]] c", bold, "*\\/b|* c");
    check("a [[/]] b", bold, "a *\\/|* b");
    check("*|b*", typed("/"), "*\\/|b*");
    check("*|a/b*", delete, "#strong[|/b]");
}

#[test]
fn a_format_that_starts_with_a_sign() {
    let under = |d: &mut Document| d.toggle(Style::Underline).unwrap();
    check("a [[- b]]", under, "a #underline[\\- b|]");
    check("a[[/ b:]]c", under, "a#underline[\\/ b:|]c");
    check("a [[1. b]]", under, "a #underline[1\\. b|]");
    let bold = |d: &mut Document| d.toggle(Style::Bold).unwrap();
    check("/[[\\*b\\*]]/ c", bold, "/#strong[\\*b\\*|]/ c");
}

#[test]
fn a_format_on_a_part_of_an_address_is_for_all_of_it() {
    let doc = |action: &dyn Fn(&mut Document)| {
        let mut doc = Document::new("a http://a.b/c d");
        doc.set_caret(9, false);
        doc.set_caret(10, true);
        action(&mut doc);
        doc.text().to_owned()
    };
    let bold = doc(&|d| d.toggle(Style::Bold).unwrap());
    assert_eq!(bold, "a #strong[http://a.b/c] d");
    let red = doc(&|d| d.set_size(20.0).unwrap());
    assert_eq!(red, "a #text(size: 20pt)[http://a.b/c] d");
}

#[test]
fn a_sign_that_comes_to_the_start_of_a_line() {
    check("|a - b", delete, "| \\- b");
    check("a| - b", backspace, "| \\- b");
    check("x\n\n|a 1. b", delete, "x\n\n| 1\\. b");
    check("= |a = b", delete, "= | = b");
    check("#table([|a / b: c])", delete, "#table([| \\/ b: c])");
    // Those that were signs stay signs.
    check("x|\n- b", backspace, "|\n- b");
}

#[test]
fn a_deletion_that_changes_the_format_before_it() {
    check("*• one*\n\n|o", backspace, "#strong[• one|]o");
}

#[test]
fn a_line_break_in_a_title_or_in_an_item() {
    let line_break = |d: &mut Document| d.line_break().unwrap();
    check("= A|B <x>", line_break, "= A \\ |B <x>");
    check("- a\n  - b|c", line_break, "- a\n  - b \\ |c");
    check("/ A|B: c", line_break, "/ A \\ |B: c");
    check("/ A: b|c", line_break, "/ A: b \\ |c");
    check("= A \\ |B", backspace, "= A|B");
    check("- a\n\nB|C", line_break, "- a\n\nB \\\n|C");
}

#[test]
fn a_format_after_an_address() {
    let size = |d: &mut Document| d.set_size(20.0).unwrap();
    check(
        "http://a.b/c,| d",
        size,
        "#link(\"http://a.b/c\"),#text(size: 20pt)[|] d",
    );
    check(
        "http://a.b/c_d| e",
        size,
        "#link(\"http://a.b/c_d\")#text(size: 20pt)[|] e",
    );
}

#[test]
fn a_link_on_more_items_or_cells() {
    let link = |d: &mut Document| d.set_link("http://x.y", "").unwrap();
    check(
        "- [[a\n- b]]",
        link,
        "- #link(\"http://x.y\")[a]\n- #link(\"http://x.y\")[b|]",
    );
    check(
        "#table([a], [b[[c], [d]]e])",
        link,
        "#table([a], [b#link(\"http://x.y\")[c]], [#link(\"http://x.y\")[d|]e])",
    );
}

#[test]
fn a_slash_before_a_comment() {
    check("x |// Last\ny", typed("a/b"), "x a\\/b|// Last\ny");
    check("x|/* c */ y", typed("/"), "x\\/|/* c */ y");
}

#[test]
fn the_end_of_the_line_is_outside_of_its_format() {
    let end = |words: &'static str| {
        move |d: &mut Document| {
            let end = d.caret();
            d.move_to_line_end(end, false);
            d.insert(words).unwrap();
        }
    };
    let italic = |d: &mut Document| {
        d.toggle(Style::Italic).unwrap();
        d.move_to_line_end(d.caret(), false);
        d.insert("?").unwrap();
    };
    check(
        "It is a [[live preview]]",
        italic,
        "It is a _live preview_?|",
    );
    check("a _b|_", end(" c"), "a _b_ c|");
    check("a _b|_", end("c"), "a #emph[b]c|");
    check("a *b _c|_*", end("?"), "a *b _c_*?|");
    check(
        "a #text(size: 20pt)[b|]",
        end("?"),
        "a #text(size: 20pt)[b]?|",
    );
    check("= a _b|_ <x>", end("?"), "= a _b_?| <x>");
    check("- a _b|_", end("?"), "- a _b_?|");
    // The format of all the paragraph goes on.
    check("*b|*", end("?"), "*b?|*");
    check("*b _c|_*", end("?"), "*b _c_?|*");
    check("- *b|*", end("?"), "- *b?|*");
    check("#table([*b|*], [c])", end("?"), "#table([*b?|*], [c])");
    check(
        "a _b|_",
        |d| {
            d.move_to_edge(true, false);
            d.insert("?").unwrap();
        },
        "a _b_?|",
    );
}

#[test]
fn justified_paragraphs() {
    let to = |alignment| move |d: &mut Document| d.set_alignment(alignment).unwrap();
    let justify = to(Alignment::Justified);
    check("x\n\na|b", justify, "x\n\n#par(justify: true)[a|b]");
    check("#par(justify: true)[a|b]", to(Alignment::Left), "a|b");
    check(
        "#par(justify: true)[a|b]",
        to(Alignment::Right),
        "#align(right)[a|b]",
    );
    check(
        "#align(center)[a\n\nb|\n\nc]",
        justify,
        "#align(center)[a]\n\n#par(justify: true)[b|]\n\n#align(center)[c]",
    );
    // A command for each paragraph, and inside of the items.
    check(
        "[[a\n\n= T\n\n- b\n  - c]]",
        justify,
        "#par(justify: true)[a]\n\n= T\n\n- #par(justify: true)[b]\n  - #par(justify: true)[c|]",
    );
    let mut doc = open("[[#par(justify: true)[a]\n\n#par(justify: true)[b]]]");
    assert_eq!(doc.alignment(), Alignment::Justified);
    doc.set_alignment(Alignment::Left).unwrap();
    assert_eq!(doc.text(), "a\n\nb");
    assert!(doc.undo());
    assert_eq!(
        doc.text(),
        "#par(justify: true)[a]\n\n#par(justify: true)[b]"
    );
    assert_eq!(
        open("= a|").set_alignment(Alignment::Justified),
        Err(Refusal::Title)
    );
}

#[test]
fn a_document_with_justified_lines() {
    let rule = "#set par(justify: true)\n\n";
    let mut doc = Document::new(&format!("{rule}a"));
    doc.set_caret(doc.text().len(), false);
    assert_eq!(doc.alignment(), Alignment::Justified);
    doc.set_alignment(Alignment::Left).unwrap();
    assert_eq!(doc.text(), format!("{rule}#par(justify: false)[a]"));
    assert_eq!(doc.alignment(), Alignment::Left);
    doc.set_alignment(Alignment::Justified).unwrap();
    assert_eq!(doc.text(), format!("{rule}a"));
}

#[test]
fn writing_in_a_justified_paragraph() {
    let enter = |d: &mut Document| d.enter().unwrap();
    let par = "#par(justify: true)";
    let on = |from: &str, action: &dyn Fn(&mut Document), to: &str| {
        let full = |text: &str| text.replace("J[", &format!("{par}["));
        check(&full(from), |d| action(d), &full(to));
    };
    on("J[a|b]", &enter, "J[a]\n\nJ[|b]");
    on("J[a|]", &enter, "J[a]\n\nJ[|]");
    on("J[a *b|*]", &enter, "J[a *b*]\n\nJ[*|*]");
    on("- J[a|]", &enter, "- J[a]\n- J[|]");
    on("- J[a]\n- J[|]", &enter, "- J[a]\n\n|");
    on("J[a]\n\nJ[|b]", &backspace, "J[a|b]");
    on("J[a|]\n\nb", &delete, "J[a|b]");
    on("J[a|]", &|d| d.set_heading(1).unwrap(), "= a|");
    on(
        "J[a|]",
        &|d| d.toggle_quote().unwrap(),
        "#quote(block: true)[J[a|]]",
    );
    on(
        "J[a|]",
        &|d| d.toggle_list(ListKind::Bulleted).unwrap(),
        "- J[a|]",
    );
    let paste = |typst: &str| {
        let copied = Copied {
            typst: typst.to_owned(),
            plain: typst.to_owned(),
        };
        move |d: &mut Document| paste(d, &copied)
    };
    on("J[a|b]", &paste("c\n\nd"), "J[ac]\n\nJ[d|b]");
    on("- a|b", &paste("#par(justify: true)[c]"), "- J[ac|b]");
    // Only words go in the command.
    let table = |d: &mut Document| d.insert_block("#table([x])").unwrap();
    let mut doc = open("#par(justify: true)[a|]");
    table(&mut doc);
    assert!(
        doc.text().starts_with("#par(justify: true)[a]\n\n#table("),
        "{}",
        doc.text()
    );
}

#[test]
fn moving_paragraphs_up_and_down() {
    let up = |d: &mut Document| d.move_block(false).unwrap();
    let down = |d: &mut Document| d.move_block(true).unwrap();
    check("a\n\nb|\n\nc", up, "b|\n\na\n\nc");
    check("= A| <x>\n\nb\n\nc", down, "b\n\n= A| <x>\n\nc");
    // An item with those inside of it, and only among the others.
    check("- a|\n  - b\n- c", down, "- c\n- a|\n  - b");
    check("- a\n  - b\n  - c|", up, "- a\n  - c|\n  - b");
    assert!(open("- a\n  - b|\n- c").move_block(true).is_err());
    check("- a\n- b|\n\nc", down, "- a\n\nc\n\n- b|");
    // Out of the alignment that it shares, with one of its own.
    check(
        "#align(center)[a\n\nb|]\n\nc",
        down,
        "#align(center)[a]\n\nc\n\n#align(center)[b|]",
    );
    check("a\n\n#table([b|])\n\nc", up, "#table([b|])\n\na\n\nc");
    check("a|\n\nb // note\n\nc", down, "b // note\n\na|\n\nc");
}

#[test]
fn duplicating_and_deleting_paragraphs() {
    let twice = |d: &mut Document| d.duplicate_block().unwrap();
    check("a|b\n\nc", twice, "ab\n\na|b\n\nc");
    check("= A| <x>", twice, "= A <x>\n\n= A|");
    check("- a\n  - b|\n- c", twice, "- a\n  - b\n  - b|\n- c");
    let delete = |d: &mut Document| d.delete_block().unwrap();
    check("a\n\nb|b\n\nc", delete, "a\n\n|c");
    check("a\n\n#align(center)[b|]", delete, "a|");
    check("- a\n- b|\n\nc", delete, "- a|\n\nc");
    check(
        "a|\n\n#set text(red)\n\nb",
        delete,
        "\n\n#set text(red)\n\n|b",
    );
}

#[test]
fn formats_in_the_description_of_a_term() {
    let bold = |d: &mut Document| d.toggle(Style::Bold).unwrap();
    check("/ T: [[ab]] c", bold, "/ T: *ab|* c");
    check("/ [[T: ab]] c", bold, "/ *T*: *ab|* c");
}

#[test]
fn an_item_is_cut_and_pasted_in_its_list() {
    let text = "- one\n- two\n- three";
    let mut d = Document::new(text);
    d.set_caret(5, false);
    d.set_caret(11, true);
    let copied = d.cut().unwrap();
    assert_eq!(d.text(), "- one\n- three");
    paste(&mut d, &copied);
    assert_eq!(d.text(), text);
}

#[test]
fn writing_in_code() {
    let insert = |new: &'static str| move |d: &mut Document| d.insert(new).unwrap();
    // No sign is special, and spaces count.
    check("a `b|c` d", insert("#*  $"), "a `b#*  $|c` d");
    // Backticks inside need more of them around.
    check("a `b|c` d", insert("`"), "a ``` b`|c``` d");
    check("a `b|` d", insert("`"), "a ``` b`| ``` d");
    check("```\na|\n```", insert("```"), "````\na```|\n````");
    let enter = |d: &mut Document| d.enter().unwrap();
    check("```\n  a|b\n```", enter, "```\n  a\n  |b\n```");
    check(
        "- x\n  ```\n  a|\n  ```",
        enter,
        "- x\n  ```\n  a\n  |\n  ```",
    );
    // After two empty lines at the end the block is over.
    check("```\na\n|\n```", enter, "```\na\n\n|\n```");
    check("```\na\n\n|\n```\n\nb", enter, "```\na\n```\n\n|~\n\nb");
    let backspace = |d: &mut Document| d.backspace().unwrap();
    check("```\na\n|b\n```", backspace, "```\na|b\n```");
    check("a `b|` c", backspace, "a | c");
    check("```\n|\n```\n\nb", backspace, "|\n\nb");
    let tab = |d: &mut Document| d.tab(false).unwrap();
    check("```\n|a\n```", tab, "```\n  |a\n```");
    let back = |d: &mut Document| d.tab(true).unwrap();
    check("```\n   a|\n```", back, "```\n a|\n```");
    let mut d = open("```\na|\n```");
    assert!(d.toggle(Style::Bold).is_err());
    assert!(d.set_heading(1).is_err());
}

#[test]
fn words_become_code() {
    let code = |d: &mut Document| d.toggle_raw().unwrap();
    check("a [[*b* c]] d", code, "a `b c|` d");
    check("a `b|c` d", code, "a bc| d");
    check("a `bc|` d", code, "a `bc`| d");
    check("a|", code, "a`|`");
    let block = |d: &mut Document| d.raw_block().unwrap();
    check("[[a\n\n*b*]]\n\nc", block, "```\na\n\nb|\n```\n\nc");
    // Nothing is left if nothing was written.
    let mut d = open("a|b");
    code(&mut d);
    d.set_caret(0, false);
    assert_eq!(d.text(), "ab");
}

#[test]
fn code_in_a_selection() {
    // From the words on it is taken as a whole.
    let mut d = Document::new("x `ab` y");
    d.set_caret(0, false);
    d.set_caret(4, true);
    assert_eq!(d.selection(), Some(0..6));
    let copied = d.cut().unwrap();
    assert_eq!((d.text(), copied.plain.as_str()), (" y", "x `ab`"));
    // Inside, it is only some of its letters.
    let mut d = open("- ```\n  a[[b\n  c]]d\n  ```");
    let copied = d.cut().unwrap();
    assert_eq!(
        (d.text(), copied.plain.as_str()),
        ("- ```\n  ad\n  ```", "b\nc")
    );
    d.paste(&copied).unwrap();
    assert_eq!(d.text(), "- ```\n  ab\n  cd\n  ```");
}

#[test]
fn signs_typed_at_the_start_or_around_words() {
    let typed = |text: &str, keys: &str, expected: &str| {
        let mut d = open(text);
        for c in keys.chars() {
            if c == '\n' {
                d.enter().unwrap();
                continue;
            }
            d.insert(&c.to_string()).unwrap();
            // As the window does.
            d.read_signs(&c.to_string());
        }
        let mut text = d.text().to_owned();
        text.insert(d.caret(), '|');
        assert_eq!(text, expected, "from {keys:?}");
    };
    typed("|", "== A\nb", "== A\n\nb|");
    typed("|", "=== A", "=== A|");
    typed("|", "+ a", "+ a|");
    typed("|", "see `a*b` c", "see `a*b` c|");
    typed("|", "``a`` b", "\\`\\`a\\`\\` b|");
    typed(
        "|\n\nz",
        "```rust\nf\n  g\n\n\nb",
        "```rust\nf\n  g\n```\n\nb|\n\nz",
    );
    typed("|", "see *a b* c", "see *a b* c|");
    typed("|", "*a* _b_ c", "*a* _b_ c|");
    typed("- |", "*a*: b", "- *a*: b|");
    typed("|", "(_a_)", "(_a_)|");
    typed("|", "2 * 3 * 4", "2 \\* 3 \\* 4|");
    typed("|", "2*3*4 a_b_c", "2*3*4 a_b_c|");
    typed("|", "a == b == c", "a == b == c|");
    typed("|", "*** **", "\\*\\*\\* \\*\\*|");
    let mut d = open("|");
    for c in ["*", "a", "*"] {
        d.insert(c).unwrap();
        d.read_signs(c);
    }
    d.undo();
    assert_eq!(d.text(), "\\*a\\*", "one step back there are the signs");
    // Among the words they are only signs.
    typed("a|", " # b", "a \\# b|");
}

#[test]
fn small_and_capital_letters() {
    let next = |d: &mut Document| d.change_case().unwrap();
    // One after the other, on the same words.
    let mut d = open("a [[one #strong[t]wo l'ora]] b");
    for expected in [
        "One #strong[T]wo L'ora",
        "ONE #strong[T]WO L'ORA",
        "one #strong[t]wo l'ora",
    ] {
        next(&mut d);
        assert_eq!(d.text(), format!("a {expected} b"));
    }
    check("say hel|lo", next, "say Hel|lo");
    check("[[stra\u{df}e X]]", next, "STRASSE X|");
    // Not the addresses and the code.
    check(
        "[[see https://a.org/b now]]",
        next,
        "See https://a.org/b Now|",
    );
    assert!(open("`ab|c`").change_case().is_err());
    assert!(open("|").change_case().is_err());
}

#[test]
fn a_space_that_does_not_break() {
    let space = |d: &mut Document| d.hard_space().unwrap();
    check("10|km", space, "10~|km");
    check("10[[ ]]km", space, "10~|km");
    check("`10|km`", space, "`10\u{a0}|km`");
    // Alone in its line it would be an empty one.
    assert!(open("a\n\n|~\n\nb").hard_space().is_err());
}

#[test]
fn a_line_across_the_page() {
    let mut d = open("a|\n\nb");
    d.insert_rule().unwrap();
    assert_eq!(d.text(), "a\n\n#line(length: 100%)\n\n\n\nb");
}

#[test]
fn the_signs_of_markdown_are_only_letters() {
    for keys in [
        "# a",
        "## a",
        "> a",
        "* a",
        "1) a",
        "**a** b",
        "__a__ b",
        "~~a~~ b",
        "==a== b",
        "[a](x.org) b",
        "| a | b |\nc",
        "---\nc",
    ] {
        let mut d = Document::new("");
        for c in keys.chars() {
            if c == '\n' {
                d.enter().unwrap();
            } else {
                d.insert(&c.to_string()).unwrap();
                d.read_signs(&c.to_string());
            }
        }
        let text = d.text().to_owned();
        for made in [
            "#quote",
            "#strike",
            "#highlight",
            "#link",
            "table(",
            "#line",
            "#strong",
        ] {
            assert!(!text.contains(made), "from {keys:?}: {text}");
        }
        let root = typst::syntax::parse(&text);
        assert!(
            root.children().all(|n| !matches!(
                n.kind(),
                typst::syntax::SyntaxKind::Heading
                    | typst::syntax::SyntaxKind::ListItem
                    | typst::syntax::SyntaxKind::EnumItem
                    | typst::syntax::SyntaxKind::Strong
                    | typst::syntax::SyntaxKind::Emph
            )),
            "from {keys:?}: {text}"
        );
        println!("{keys:?} -> {text:?}");
    }
}

#[test]
fn code_is_found_and_replaced() {
    let query = |text: &str| Query {
        text: text.to_owned(),
        ..Query::default()
    };
    let text = "an x and `f(x)`\n\n```\nx = 1\n```\n\n#upper(`x`)";
    let mut d = Document::new(text);
    assert_eq!(d.find(&query("x")).len(), 3);
    assert_eq!(d.find(&query("f(x)")).first(), Some(&(10..14)));
    d.set_caret(0, false);
    d.find_next(&query("f(x)"), false).unwrap();
    assert_eq!(d.selection(), Some(10..14));
    d.replace(&query("f(x)"), "#*").unwrap();
    assert!(d.text().starts_with("an x and `#*`\n"));
    assert_eq!(d.replace_all(&query("x"), "`y"), Ok(2));
    assert!(
        d.text().contains("an \\`y and `#*`\n\n```\n`y = 1\n```"),
        "{}",
        d.text()
    );
}

#[test]
fn accents_are_found_however_they_are_written() {
    let query = |text: &str| Query {
        text: text.to_owned(),
        ..Query::default()
    };
    let d = Document::new("perche\u{301} e perch\u{e9}");
    for typed in ["perch\u{e9}", "perche\u{301}"] {
        assert_eq!(d.find(&query(typed)), [0..8, 11..18], "{typed:?}");
    }
}

#[test]
fn backspace_at_the_start_of_a_quote_on_lines_of_its_own() {
    let mut d = open("#quote(block: true)[\n  |Words.\n\n  More.\n]\n");
    d.backspace().unwrap();
    assert!(d.text().starts_with("Words.\n\n"), "{}", d.text());
}

#[test]
fn formatted_words_are_cut_and_pasted_across_the_edge_of_a_format() {
    for marked in [
        "*a[[b* c]] d",
        "x [[y *b]]c* d",
        "a *[[b]]c* d",
        "_a *[[b* c]]d_",
        "#underline[a[[b] c]]d",
        "#text(fill: red)[a[[b] c]]d",
        "*a[[b c]]d* e",
        "*a _[[b_ c]]d* e",
        "a[[ *b*]] c",
        "- *a[[b* c]] d",
        "#par(justify: true)[a *b[[c* d]] e]",
    ] {
        let mut d = open(marked);
        let text = d.text().to_owned();
        let copied = d.cut().unwrap();
        paste(&mut d, &copied);
        assert_eq!(d.text(), text);
    }
    // Words in italics stay so in others in italics, which they would turn straight.
    let mut d = open("[[_a_]] _bc_");
    let copied = d.copy().unwrap();
    d.set_caret("_a_ _b".len(), false);
    paste(&mut d, &copied);
    assert_eq!(d.text(), "_a_ _bac_");
}

#[test]
fn aligned_and_justified_paragraphs_are_cut_and_pasted() {
    for marked in [
        "- #par(justify: true)[Fi[[rst]\n- #par(justify: true)[se]]cond]",
        "+ #par(justify: true)[Fi[[rst]\n+ #par(justify: true)[se]]cond]\n  + in",
        "#par(justify: true)[Fi[[rst]\n\n#par(justify: true)[se]]cond]",
    ] {
        let mut d = open(marked);
        let text = d.text().to_owned();
        let copied = d.cut().unwrap();
        paste(&mut d, &copied);
        assert_eq!(d.text(), text);
    }
    // The two paragraphs are in the same command, as if they were written there.
    let mut d = open("#align(center)[a[[b]\n\n#align(center)[c]]d]");
    let copied = d.cut().unwrap();
    paste(&mut d, &copied);
    assert_eq!(d.text(), "#align(center)[ab\n\ncd]");
}

/// Like `open`, where the signs of the selection would be taken for those of the cells.
fn chosen(marked: &str) -> Document {
    let Some(start) = marked.find('«') else {
        return open(marked);
    };
    let text = marked.replace('«', "");
    let end = text.find('»').expect("the end");
    let mut d = Document::new(&text.replace('»', ""));
    d.set_caret(start, false);
    d.set_caret(end, true);
    d
}

#[test]
fn cells_become_one_and_are_divided() {
    let table = |rows: &str| format!("#table(\n  columns: 3,\n  {rows},\n)");
    let change = |marked: &str, change: TableChange, expected: &str| {
        let mut d = chosen(&table(marked));
        d.change_table(change).unwrap();
        assert_eq!(d.text(), table(expected), "from {marked:?}");
    };
    let merge = TableChange::Merge;
    change(
        "[«a], [b»], [c]",
        merge,
        "table.cell(colspan: 2)[a\n\nb], [c]",
    );
    change(
        "[a], [«b], [c],\n  [d], [e], [»]",
        merge,
        "[a], table.cell(colspan: 2, rowspan: 2)[b\n\nc\n\ne],\n  [d]",
    );
    // What a cell already says stays; one that is only partly inside comes in.
    change(
        "table.cell(fill: red)[«a], [b»], [c]",
        merge,
        "table.cell(fill: red, colspan: 2)[a\n\nb], [c]",
    );
    change(
        "[«a], [b], [c],\n  [d»], table.cell(colspan: 2)[e]",
        merge,
        "table.cell(rowspan: 2)[a\n\nd], [b], [c],\n  table.cell(colspan: 2)[e]",
    );
    let split = TableChange::Split;
    change(
        "[a], table.cell(colspan: 2, rowspan: 2)[b|],\n  [d]",
        split,
        "[a], [b], [],\n  [d], [], []",
    );
    change(
        "table.cell(rowspan: 2)[a|], [b], [c],\n  [d], [e]",
        split,
        "[a], [b], [c],\n  [], [d], [e]",
    );
    // The header is apart.
    let mut d = chosen("#table(columns: 1, table.header([«a]), [b»])");
    assert!(d.change_table(merge).is_err());
    assert!(chosen("#table([a|])").change_table(split).is_err());
}

#[test]
fn a_table_is_pasted_whole_in_a_cell() {
    let mut d = open("#table([|x])");
    let table = "#figure(table(\n  columns: 2,\n  [a], [b],\n))";
    let copied = Copied {
        plain: "a\n\nb".into(),
        typst: table.into(),
    };
    paste(&mut d, &copied);
    assert!(
        d.text().contains(table) && d.text().contains('x'),
        "{}",
        d.text()
    );
}

#[test]
fn the_end_of_pasted_words_is_not_a_field() {
    let mut d = open("[[#link(\"https://x.org\")[there].]]\n\nTwo");
    let copied = d.copy().unwrap();
    d.set_caret(d.text().len() - 3, false);
    paste(&mut d, &copied);
    assert!(d.text().ends_with("[there]\\.Two"), "{}", d.text());
}

#[test]
fn the_format_of_some_words_is_given_to_others() {
    let given = |from: &str, marked: &str| {
        let format = open(from).format();
        let mut d = open(marked);
        d.set_format(&format).unwrap();
        d.text().to_owned()
    };
    assert_eq!(given("a *_b|_* c", "x yy| z"), "x *_yy_* z");
    assert_eq!(given("a [[_b_ c]]", "x *[[y z]]*"), "x _y z_");
    assert_eq!(given("pla|in", "x *y|* z"), "x y z");
    let look = "#text(fill: rgb(\"#ff0000\"), size: 14pt)[re|d]";
    let text = given(look, "x [[y]] z");
    assert!(text.contains("14pt") && text.contains("ff0000"), "{text}");
}

#[test]
fn signs_are_escaped_only_where_they_need_it() {
    let typed = |keys: &str, expected: &str| {
        let mut d = Document::new("");
        for c in keys.chars() {
            d.insert(&c.to_string()).unwrap();
        }
        assert_eq!(d.text(), expected);
        assert_eq!(d.plain(&(0..d.text().len())), keys);
    };
    typed("1.5 and a_b*c", "1.5 and a_b*c");
    typed("+39 =x", "+39 =x");
    typed("a_ b", "a\\_ b");
    typed("_b", "\\_b");
    // They come back when what followed is deleted.
    for (marked, expected) in [
        ("1.5| x", "1\\. x"),
        ("a_b| x", "a\\_ x"),
        ("=x| y", "\\= y"),
        ("-5| y", "\\- y"),
    ] {
        let mut d = open(marked);
        d.backspace().unwrap();
        assert_eq!(d.text(), expected);
    }
}

#[test]
fn words_typed_after_a_comment_are_seen() {
    let mut d = open("#align(center)[A\n\n// note\n[[End.]]]");
    d.insert("x").unwrap();
    assert_eq!(d.text(), "#align(center)[A\n\n// note\nx]");
    // The caret is after the words pasted, not in the name of their function.
    let mut d = open("[[w#strong[g]]]One");
    let copied = d.copy().unwrap();
    d.set_caret(copied.typst.len(), false);
    paste(&mut d, &copied);
    assert!(
        d.text()[d.caret()..]
            .trim_start_matches(']')
            .starts_with("One")
    );
}

#[test]
fn a_list_starts_from_another_number() {
    let mut d = open("+ a\n+ b|\n  + in\n+ c\n\nText");
    assert_eq!(d.list_start(), Some(1));
    d.set_list_start(5).unwrap();
    assert_eq!(d.text(), "5. a\n+ b\n  + in\n+ c\n\nText");
    assert_eq!(d.list_start(), Some(5));
    d.set_list_start(1).unwrap();
    assert_eq!(d.text(), "+ a\n+ b\n  + in\n+ c\n\nText");
    let mut d = open("+ a\n  + in|\n+ c");
    d.set_list_start(3).unwrap();
    assert_eq!(d.text(), "+ a\n  3. in\n+ c");
    let mut d = open("1. a|\n2. b");
    d.set_list_start(7).unwrap();
    assert_eq!(d.text(), "7. a\n8. b");
    assert!(open("- a|").set_list_start(2).is_err());
}

#[test]
fn whole_pages_do_not_go_in_paragraphs() {
    let mut d = open("[[A\n\n#page(header: none)[In]\n\nB]]");
    d.set_heading(1).unwrap();
    assert_eq!(d.text(), "= A\n\n#page(header: none)[In]\n\n= B");
    let mut d = open("[[A\n\n#page[In]\n\nB]]");
    d.toggle_list(ListKind::Numbered).unwrap();
    assert_eq!(d.text(), "+ A\n\n#page[In]\n\n+ B");
    for text in [
        "[[A\n\n#page[In]\n\nB]]",
        "[[A\n\n#set page(numbering: \"1\")\n\nB]]",
    ] {
        assert!(open(text).toggle_quote().is_err());
    }
}

#[test]
fn the_caret_leaves_cells_made_by_code() {
    let mut d = open("#grid(columns: 2, [a|], [b], [c], stack(x), stack(y), [d])\n\nEnd");
    d.change_table(TableChange::DeleteRow).unwrap();
    assert_eq!(
        show(&d),
        "#grid(columns: 2, [c|], stack(x), stack(y), [d])\n\nEnd"
    );
    let mut d = open("#grid(columns: 2, [a|], [b], stack(x), stack(y))\n\nEnd");
    d.change_table(TableChange::DeleteRow).unwrap();
    d.insert("x").unwrap();
    assert!(d.text().ends_with("xEnd"), "{}", d.text());
}

#[test]
fn functions_with_a_page_break_stay_out_of_lists() {
    let part = "#let part(title) = {\n  pagebreak()\n  title\n}\n#let day(x) = part[Day #x]\n\n";
    let mut d = open(&format!("{part}[[A\n\n#day[one]\n\nB]]"));
    d.toggle_list(ListKind::Bulleted).unwrap();
    assert_eq!(d.text(), format!("{part}- A\n\n#day[one]\n\n- B"));
    let mut d = open(&format!("{part}#day[one]|"));
    assert!(d.toggle_quote().is_err());
    // What is written once and shown in more places cannot have a name.
    let d = open("#let song = [\n  == Song\n]\n\n#song\n#song\n\n= Title\n\n|");
    let places = d.places().into_iter().filter(|p| p.is_reachable());
    assert_eq!(places.map(|p| p.text).collect::<Vec<_>>(), ["Title"]);
}

#[test]
fn an_indented_list_stays_under_its_paragraph() {
    let text = "#box[\n  A|b\n  - c\n  - d\n]";
    let styled = |command: fn(&mut Document)| {
        let mut d = open(text);
        command(&mut d);
        d.text().to_owned()
    };
    let list = "\n  - c\n  - d\n]";
    assert_eq!(
        styled(|d| d.set_heading(1).unwrap()),
        format!("#box[\n  = Ab{list}")
    );
    let quote = styled(|d| d.toggle_quote().unwrap());
    assert_eq!(quote, format!("#box[\n  #quote(block: true)[Ab]{list}"));
    let numbers = styled(|d| d.toggle_list(ListKind::Numbered).unwrap());
    assert_eq!(numbers, format!("#box[\n  + Ab{list}"));
    let center = styled(|d| d.set_alignment(Alignment::Center).unwrap());
    assert_eq!(center, format!("#box[\n  #align(center)[Ab]{list}"));
}

#[test]
fn formulas_are_typed() {
    let page = |keys: &str| {
        let mut d = Document::new("");
        for c in keys.chars() {
            if c == '\n' {
                d.enter().unwrap();
            } else {
                d.insert(&c.to_string()).unwrap();
                d.read_signs(&c.to_string());
            }
        }
        d
    };
    for (keys, expected) in [
        ("so $x^2_1$ is", "so $x^2_1$ is"),
        ("$ sum_(i=1)^n i $", "$ sum_(i=1)^n i $"),
        ("($a*b$)", "($a*b$)"),
        // Prices, and what Typst would not understand.
        ("$5 and $6", "\\$5 and \\$6"),
        ("5$ and 6$", "5\\$ and 6\\$"),
        ("$USD$ ", "\\$USD\\$ "),
        ("$alpha + #$ ", "\\$alpha + \\#\\$ "),
        ("so $ a $", "so \\$ a \\$"),
    ] {
        let d = page(keys);
        assert!(d.text().contains(expected), "from {keys:?}: {}", d.text());
    }
    // In the code they are letters.
    let mut d = open("```\na|b\n```");
    for sign in ["$", ")", "*", "`"] {
        d.insert(sign).unwrap();
        d.read_signs(sign);
    }
    assert_eq!(show(&d), "```\na$)*`|b\n```");
    // One Undo brings the signs back.
    let mut d = page("$x$");
    d.undo();
    assert_eq!(d.text(), "\\$x\\$");
}

#[test]
fn lines_and_colours_of_a_table() {
    let mut d = open("#table(\n  columns: 2,\n  [a|], [b],\n)");
    assert_eq!(d.table_lines(), Some(Lines::All));
    d.set_table_lines(Lines::Rows).unwrap();
    assert_eq!(
        show(&d),
        "#table(\n  columns: 2, stroke: (x: none),\n  [a|], [b],\n)"
    );
    assert_eq!(d.table_lines(), Some(Lines::Rows));
    d.set_table_lines(Lines::None).unwrap();
    assert!(d.text().contains("stroke: none"));
    d.set_table_lines(Lines::All).unwrap();
    assert_eq!(show(&d), "#table(\n  columns: 2,\n  [a|], [b],\n)");
    let mut d = open("#grid(columns: 2, [a|], [b])");
    assert_eq!(d.table_lines(), Some(Lines::None));
    d.set_table_lines(Lines::All).unwrap();
    assert_eq!(d.text(), "#grid(columns: 2, stroke: 1pt, [a], [b])");

    let text = "#table(columns: 2, [«a], [b], table.cell(colspan: 2)[c»])";
    let mut d = chosen(text);
    d.set_cell_color(Some("#e8e8e8")).unwrap();
    assert_eq!(
        d.text(),
        "#table(columns: 2, table.cell(fill: rgb(\"#e8e8e8\"))[a], \
         table.cell(fill: rgb(\"#e8e8e8\"))[b], \
         table.cell(fill: rgb(\"#e8e8e8\"), colspan: 2)[c])"
    );
    assert_eq!(d.cell_color().as_deref(), Some("rgb(\"#e8e8e8\")"));
    d.set_cell_color(None).unwrap();
    assert_eq!(
        d.text(),
        "#table(columns: 2, [a], [b], table.cell(colspan: 2)[c])"
    );
    assert!(d.set_cell_color(None).is_err());
}

#[test]
fn a_comment_stays_hidden_next_to_a_format() {
    let mut d = open("a\n\n|// note\nb");
    d.toggle(Style::Bold).unwrap();
    d.insert("x").unwrap();
    assert_eq!(d.text(), "a\n\n*x* // note\nb");
}

#[test]
fn whole_sections_are_moved() {
    let text = "Start\n\n= One <a>\n\nx\n\n== In\n\n= Two\n\ny|\n\n= Three\n\nz\n";
    let mut d = open(text);
    d.move_section(false).unwrap();
    let moved = "Start\n\n= Two\n\ny|\n\n= One <a>\n\nx\n\n== In\n\n= Three\n\nz\n";
    assert_eq!(show(&d), moved);
    assert!(d.move_section(false).is_err());
    d.move_section(true).unwrap();
    assert_eq!(show(&d), text);
    d.move_section(true).unwrap();
    let last = "Start\n\n= One <a>\n\nx\n\n== In\n\n= Three\n\nz\n\n= Two\n\ny|\n";
    assert_eq!(show(&d), last);
    assert!(d.move_section(true).is_err());
    d.move_section(false).unwrap();
    assert_eq!(show(&d), text);

    // Only among those of its chapter.
    let mut d = open("= A\n\n== B|\n\n= C\n\n== D");
    assert!(d.move_section(true).is_err());
    assert!(d.move_section(false).is_err());
    // By hand, anywhere but in itself.
    let place = |d: &Document, word: &str| d.text().find(word).unwrap();
    let (b, c) = (place(&d, "B"), place(&d, "D"));
    d.carry_section(b, Some(c)).unwrap();
    assert_eq!(d.text(), "= A\n\n= C\n\n== B\n\n== D");
    let (from, into) = (place(&d, "C"), place(&d, "B"));
    assert!(d.carry_section(from, Some(into)).is_err());
    let from = place(&d, "A");
    d.carry_section(from, None).unwrap();
    assert_eq!(d.text(), "= C\n\n== B\n\n== D\n\n= A");

    let mut d = open("= A|\n\n== B\n\n= C");
    d.shift_section(true).unwrap();
    assert_eq!(show(&d), "== A|\n\n=== B\n\n= C");
    d.shift_section(false).unwrap();
    assert_eq!(show(&d), "= A|\n\n== B\n\n= C");
    assert!(d.shift_section(false).is_err());
}

#[test]
fn the_first_row_becomes_a_header() {
    let plain = "#table(\n  columns: 2,\n  [a], [b],\n  [c|], [d],\n)";
    let mut d = open(plain);
    assert!(!d.has_table_header());
    d.set_table_header(true).unwrap();
    let headed = "#table(\n  columns: 2,\n  table.header([a], [b]),\n  [c|], [d],\n)";
    assert_eq!(show(&d), headed);
    assert!(d.has_table_header());
    d.set_table_header(false).unwrap();
    assert_eq!(show(&d), plain);
    // The caret in the row itself, and other ways to write it.
    let mut d = open("#table(columns: 2, table.header(repeat: false, [a|], [b]), [c], [d])");
    d.set_table_header(false).unwrap();
    assert_eq!(show(&d), "#table(columns: 2, [a|], [b], [c], [d])");
    d.set_table_header(true).unwrap();
    assert_eq!(
        show(&d),
        "#table(columns: 2, table.header([a|], [b]), [c], [d])"
    );
    let mut d = open("#table(columns: 2, table.header[a|][b], [c], [d])");
    d.set_table_header(false).unwrap();
    assert_eq!(show(&d), "#table(columns: 2, [a|], [b], [c], [d])");
    // A merged cell takes the rows it goes over.
    let mut d = open("#table(columns: 2, table.cell(rowspan: 2)[a|], [b], [c], [d], [e])");
    d.set_table_header(true).unwrap();
    assert!(d.text().contains("[a], [b], [c]), [d]"), "{}", d.text());
}

#[test]
fn the_block_of_a_place() {
    let d = open(
        "= Title\n\n#set par(justify: true)\nOne *bold*\nline.\n\n- a\n- b\n\n```\nx\ny\n```\n\n#table([c], [d])|",
    );
    let block = |word: &str| {
        let at = d.text().find(word).unwrap();
        &d.text()[d.block_at(at)]
    };
    assert_eq!(block("Title"), "= Title");
    assert_eq!(block("bold"), "One *bold*\nline.");
    assert_eq!(block("\n\n- a"), "One *bold*\nline.");
    assert_eq!(block("b\n\n`"), "- b");
    assert_eq!(block("y\n"), "```\nx\ny\n```");
    assert_eq!(block("justify"), "#set par(justify: true)");
    assert_eq!(block("d]"), "d");
}

#[test]
fn an_empty_aligned_line_goes_away_alone() {
    let delete = |d: &mut Document| _ = d.delete_forward();
    let backspace = |d: &mut Document| _ = d.backspace();
    for rest in ["- one\n- two\n\nAfter", "= Head\n\nAfter", "After"] {
        let text = format!("#align(center)[A\n\n|]\n\n{rest}");
        let mut d = open(&text);
        delete(&mut d);
        assert_eq!(d.text(), format!("#align(center)[A]\n\n{rest}"));
        assert!(d.caret() > "#align(center)[A]".len());
        let mut d = open(&format!("#align(center)[|]\n\n{rest}"));
        delete(&mut d);
        assert_eq!(d.text(), rest);
    }
    check(
        "#align(center)[A\n\n]\n\n- |one",
        backspace,
        "#align(center)[A]\n\n- |one",
    );
    check("#align(center)[]\n\n|After", backspace, "|After");
    // With words before the caret the two are joined.
    check(
        "#align(center)[A|]\n\nAfter",
        delete,
        "#align(center)[A|After]",
    );
}

#[test]
fn words_are_carried_with_the_mouse() {
    let carry = |marked: &str, target: &str, copy: bool| {
        let mut d = open(marked);
        let pos = d.text().find(target).unwrap();
        d.carry(pos, copy)
            .unwrap_or_else(|e| panic!("{marked:?} {e:?}"));
        let text = d.text().to_owned();
        d.undo();
        assert_eq!(d.text(), open(marked).text(), "one step");
        text
    };
    assert_eq!(
        carry("One [[two]] three four.", "four", false),
        "One three two four."
    );
    assert_eq!(
        carry("One two [[three]] four.", "two", false),
        "One three two four."
    );
    assert_eq!(
        carry("One two [[three]].", "One", true),
        "three One two three."
    );
    assert_eq!(
        carry("One [[two ]]three.", "three", true),
        "One two two three."
    );
    // The formats go along.
    assert_eq!(carry("a [[*b*]] c\n\nd e", "e", false), "a c\n\nd *b* e");
    assert_eq!(carry("= a [[b]] c\n\nd e", "d", false), "= a c\n\nb d e");
    // The first word: the sign of an item or of a heading stays, and so does what follows.
    assert_eq!(
        carry("More.\n\n- [[one]] two\n- three", "More", false),
        "one More.\n\n- two\n- three"
    );
    assert_eq!(carry("= [[One]] two\n\nx", "x", false), "= two\n\nOne x");
    assert_eq!(carry("+ [[a]] b c", "c", false), "+ b a c");
    // After the end of a sentence, but not inside of a bracket.
    assert_eq!(carry("[[One]] two.\n\nx", "\n\nx", false), "two. One\n\nx");
    assert_eq!(carry("[[One]] (two)", "two", false), "(One two)");
    assert_eq!(carry("Some *[[a]] b* c", "c", false), "Some *b* *a* c");
    assert_eq!(carry("[[One]] two\n\nx", "x", false), "two\n\nOne x");
    // On itself nothing happens.
    let mut d = open("One [[two]] three.");
    assert!(d.carry(5, false).is_err());
    assert!(d.carry(7, false).is_err());
}

#[test]
fn a_double_click_goes_on_word_by_word() {
    let mut d = open("One two three four.|");
    d.select_up_to(&(4..7), 10, false);
    assert_eq!(d.selection(), Some(4..13));
    d.select_up_to(&(4..7), 1, false);
    assert_eq!((d.selection(), d.caret()), (Some(0..7), 0));
    let mut d = open("One.\n\nTwo three.\n\nFour.|");
    d.select_up_to(&(6..16), 20, true);
    assert_eq!(d.selection(), Some(6..23));
}

#[test]
fn cells_are_selected_as_a_rectangle() {
    let table = |rows: &str| format!("#table(\n  columns: 3,\n  {rows},\n)");
    let start = "[a], [«b], [c],\n  [d], [e], [f»],\n  [g], [h], [i]";
    let mut d = chosen(&table(start));
    let words: Vec<_> = d.selected_ranges().into_iter().collect();
    let words: Vec<_> = words.iter().map(|r| &d.text()[r.clone()]).collect();
    assert_eq!(words, ["b", "c", "e", "f"]);
    d.toggle(Style::Bold).unwrap();
    assert!(d.has_style(Style::Bold));
    let bold = "[a], [*b*], [*c*],\n  [d], [*e*], [*f*],\n  [g], [h], [i]";
    assert_eq!(d.text(), table(bold));
    d.toggle(Style::Bold).unwrap();
    d.set_look(&Look::Size(Some(8.0))).unwrap();
    assert!(d.text().contains("[d], [#text(size: 8pt)[e]]"));
    d.clear_styles().unwrap();

    let mut d = chosen(&table(start));
    let copied = d.cut().unwrap();
    assert_eq!(copied.plain, "b\tc\ne\tf");
    let empty = "[a], [], [],\n  [d], [], [],\n  [g], [h], [i]";
    assert_eq!(d.text(), table(empty));
    paste(&mut d, &copied);
    assert_eq!(d.text(), table(&start.replace(['«', '»'], "")));
    // Out of a table it is a new one.
    let mut d = open("Text|");
    paste(&mut d, &copied);
    assert_eq!(
        d.text().trim_end(),
        "Text\n\n#table(\n  columns: 2,\n  [b], [c],\n  [e], [f],\n)"
    );
    // What is typed takes the place of all of them.
    let mut d = chosen(&table(start));
    d.insert("x").unwrap();
    assert_eq!(
        d.text(),
        table("[a], [x], [],\n  [d], [], [],\n  [g], [h], [i]")
    );
}

#[test]
fn a_selection_from_outside_has_the_whole_table() {
    let text =
        "One two.\n\n#figure(table(\n  columns: 2,\n  [a], [«b],\n), caption: [C])\n\nAfter» it.";
    let mut d = chosen(text);
    let copied = d.cut().unwrap();
    assert_eq!(d.text().trim_end(), "One two.\n\n it.");
    assert!(
        copied
            .typst
            .contains("[a], [b],\n), caption: [C])\n\nAfter")
    );
    let mut d = chosen("One.\n\n#figure(table([a], [«b]), caption: [»C])\n\nAfter");
    assert!(d.cut().unwrap().typst.contains("caption: [C])"));
    assert_eq!(d.text(), "One.\n\n\n\nAfter");
    let mut d = chosen("One «two.\n\n#table(columns: 2, [a], [»b])\n\nAfter");
    d.backspace().unwrap();
    assert_eq!(d.text(), "One \n\nAfter");
}

#[test]
fn a_figure_goes_between_the_paragraphs() {
    let text = "One par.\n\n#figure(image(\"b.svg\"), caption: [Cap]) <fig>\n\nTwo par.\n\n- first\n- second";
    let figure = "#figure(image(\"b.svg\"), caption: [Cap]) <fig>";
    let carry = |target: &str| {
        let mut d = Document::new(text);
        let code = d.code_at(text.find("#figure").unwrap() + 1).unwrap();
        d.select_object(&code);
        d.carry(text.find(target).unwrap(), false).unwrap();
        let now = d.text().to_owned();
        d.undo();
        assert_eq!(d.text(), text);
        now.replace(figure, "FIG")
    };
    let list = "- first\n- second";
    assert_eq!(
        carry("e par."),
        format!("FIG\n\nOne par.\n\nTwo par.\n\n{list}")
    );
    assert_eq!(
        carry("Two"),
        format!("One par.\n\nFIG\n\nTwo par.\n\n{list}")
    );
    assert_eq!(
        carry(".\n\n-"),
        format!("One par.\n\nTwo par.\n\nFIG\n\n{list}")
    );
    assert_eq!(
        carry("econd"),
        "One par.\n\nTwo par.\n\n- first\n\nFIG\n\n- second"
    );
    // Pasted in the middle of a line it divides it.
    let copied = Copied {
        plain: "Cap".to_owned(),
        typst: "#figure(image(\"b.svg\"))".to_owned(),
    };
    check(
        "Some |words",
        |d| paste(d, &copied),
        "Some \n\n#figure(image(\"b.svg\"))\n\n|words",
    );
}

#[test]
fn what_is_typed_over_words_has_their_format() {
    for (from, to) in [
        ("Some *[[bold]] words* x", "Some *New| words* x"),
        ("Some *bold [[words]]* x", "Some *bold New|* x"),
        (
            "Some #text(size: 14pt)[@@big]] words] x",
            "Some #text(size: 14pt)[New| words] x",
        ),
        (
            "Some #highlight[@@big words]]] x",
            "Some #highlight[New|] x",
        ),
    ] {
        let from = from.replace("@@", "[[");
        check(
            &from,
            |d| {
                "New"
                    .chars()
                    .for_each(|c| d.insert(&c.to_string()).unwrap())
            },
            to,
        );
    }
}

#[test]
fn three_clicks_on_code_take_the_line() {
    let mut d = Document::new("a\n\n```\none\n  two;\n```\n\nb");
    d.set_caret(d.text().find("wo").unwrap(), false);
    d.select_paragraph();
    assert_eq!(d.selection().map(|r| &d.text()[r]), Some("  two;"));
}

#[test]
fn the_first_letters_of_code_are_replaced_alone() {
    for back in [false, true] {
        let mut d = Document::new("x `one two` y");
        let ends = if back { (6, 2) } else { (2, 6) };
        d.set_caret(ends.0, false);
        d.set_caret(ends.1, true);
        assert_eq!(d.selection(), Some(3..6));
        d.insert("N").unwrap();
        assert_eq!(show(&d), "x `N| two` y");
        d.undo();
        d.set_caret(ends.0, false);
        d.set_caret(ends.1, true);
        d.backspace().unwrap();
        assert_eq!(d.text(), "x ` two` y");
        d.undo();
        assert_eq!(d.text(), "x `one two` y");
    }
}

#[test]
fn whole_paragraphs_do_not_join_what_follows() {
    // With its end, a paragraph copied from Word stays one.
    let html = "<p>One</p><p>Two <b>b</b></p>";
    check(
        "Start.\n\n|Last words",
        |d| d.paste_html(html, "One\r\nTwo b\r\n").unwrap(),
        "Start.\n\nOne\n\nTwo *b*\n\n|Last words",
    );
    check(
        "|Last words",
        |d| d.paste_html(html, "One\nTwo b").unwrap(),
        "One\n\nTwo #strong[b|]Last words",
    );
    check(
        "Some |words",
        |d| d.paste_plain("one\ntwo\n").unwrap(),
        "Some one\n\ntwo\n\n|words",
    );
    // At the end there is nothing to divide, and a line alone goes among the words.
    check(
        "Some |\n\nx",
        |d| d.paste_plain("one\ntwo\n").unwrap(),
        "Some one\n\ntwo|\n\nx",
    );
    check(
        "Some |words",
        |d| d.paste_plain("one\n").unwrap(),
        "Some one|words",
    );
}

#[test]
fn pasted_cells_go_in_the_cells() {
    // Rows and columns are added when there is no room.
    let mut d = open("#table(\n  columns: 2,\n  [a], [b],\n  [c], [d|],\n)");
    d.paste_plain("1\t2 *\n3\t4\n").unwrap();
    assert_eq!(
        d.text(),
        "#table(\n  columns: 3,\n  [a], [b], [],\n  [c], [1], [2 \\*],\n  [], [3], [4],\n)"
    );
    // With their formats, from a page of the web.
    let mut d = open("#table(columns: 2, [|a], [b])");
    let html = "<table><tr><td><b>x</b></td><td>y</td></tr></table>";
    d.paste_html(html, "x\ty").unwrap();
    assert_eq!(d.text(), "#table(columns: 2, [*x*], [y])");
    // The caret stays in the table, and one step takes all back.
    assert!(d.in_table());
    d.undo();
    assert_eq!(d.text(), "#table(columns: 2, [a], [b])");
}

#[test]
fn width_and_alignment_of_the_columns() {
    let mut d = chosen("#table(columns: 3, [a], [b|], [c])");
    assert_eq!(d.column_width().as_deref(), Some("auto"));
    d.set_column_width("2cm").unwrap();
    d.align_columns("right").unwrap();
    assert_eq!(
        d.text(),
        "#table(columns: (auto, 2cm, auto), align: (auto, right, auto), [a], [b], [c])"
    );
    d.set_column_width("1fr").unwrap();
    assert_eq!(d.column_width().as_deref(), Some("1fr"));
    let mut d = chosen("#table(columns: (1fr, 1fr), align: center, [«a], [b»])");
    d.align_columns("left").unwrap();
    assert!(d.text().contains("align: (left, left),"));
    // A function decides it: it stays.
    let mut d = chosen("#table(columns: 2, align: (x, y) => left, [a|], [b])");
    assert!(d.align_columns("right").is_err());
}

#[test]
fn an_escaped_sign_is_a_letter() {
    let size = |d: &mut Document| {
        d.tab(false).unwrap();
        d.set_size(20.0).unwrap();
    };
    check(
        "[[\\#a\n\nb]]",
        size,
        "#h(1.25cm)#text(size: 20pt)[\\#a]\n\n#h(1.25cm)#text(size: 20pt)[b|]",
    );
}

#[test]
fn what_is_under_a_figure_stays_there() {
    let cut = |d: &mut Document| _ = d.cut().unwrap();
    check(
        "#figure([a], caption: [b[[c] )\n\nd]]e",
        cut,
        "#figure([a], caption: [b|] )\n\ne",
    );
}

#[test]
fn comments_do_not_hide_the_text() {
    let title = |d: &mut Document| _ = d.set_heading(1);
    let list = |d: &mut Document| _ = d.toggle_list(ListKind::Bulleted);
    check("// c\n|b", title, "// c\n= |b");
    check("// c\n|b", list, "// c\n- |b");
    check("a\n// c\n|b", title, "= a /* c */ |b");
    check("a\n\n// c\n\n|b", backspace, "a\n// c\n|b");
    check("a|\n\n// c\n\nb", delete, "a\n// c\n|b");
    check("// c\n\n|b", backspace, "// c\n\n|b");
    let mut doc = Document::new("a\n// c\nb");
    doc.set_caret(7, false);
    doc.backspace().unwrap();
    assert_eq!((doc.text(), doc.caret()), ("a\n// c\nb", 1));
}

#[test]
fn a_title_keeps_the_lines_of_a_command() {
    let title = |d: &mut Document| _ = d.set_heading(1);
    check("#text(9pt)[\n  a|b\n]", title, "= #text(9pt)[\n  a|b\n]");
    check("a *b\nc* |d", title, "= a *b c* |d");
}

#[test]
fn enter_in_a_description() {
    check("/ T: a| b\n/ U: c", enter, "/ T: a\n\n|b\n/ U: c");
    check("/ Ti|me: a\n/ U: c", enter, "/ Ti:\n/ |me: a\n/ U: c");
    check("/ T: a|\n/ U: c", enter, "/ T: a\n\n|\n/ U: c");
}

#[test]
fn what_replaces_everything_goes_after_the_rules() {
    let all = |d: &mut Document| {
        d.select_all();
        d.insert("x").unwrap();
    };
    check("a|\n\n#let f = [b]\n\n#f c", all, "#let f = [b]\n\nx|");
    let rest = |d: &mut Document| d.insert("x").unwrap();
    check("- [[a\n\n#let f = [b]\n\nc]]", rest, "#let f = [b]\n\nx|");
}

#[test]
fn headers_have_no_notes_nor_page_breaks() {
    let text = "#set page(footer: [a|])\n\nb";
    check(text, |d| assert!(d.footnote().is_err()), text);
    check(
        text,
        |d| assert!(d.insert_block("#pagebreak()").is_err()),
        text,
    );
    check(
        "#block[a|]\n\nb",
        |d| d.insert_block("#pagebreak()").unwrap(),
        "#block[a]\n\n#pagebreak()\n\n|\n\nb",
    );
}

#[test]
fn paragraphs_have_a_position_on_the_page() {
    let place = |position| move |d: &mut Document| d.set_position(position).unwrap();
    let middle = place(Position::Middle);
    check("a|\n\nb", middle, "#align(horizon)[a|]\n\nb");
    check(
        "#align(center)[= T|]",
        middle,
        "#align(center + horizon)[= T|]",
    );
    check(
        "#align(center + horizon)[a|]",
        place(Position::Bottom),
        "#align(center + bottom)[a|]",
    );
    check("#align(horizon)[a|]", place(Position::Top), "a|");
    // The two directions do not touch each other.
    let across = |a| move |d: &mut Document| d.set_alignment(a).unwrap();
    check(
        "#align(right + bottom)[a|]",
        across(Alignment::Left),
        "#align(bottom)[a|]",
    );
    let mut d = open("[[#align(horizon)[a]\n\n#align(bottom)[b]\n\nc]]");
    d.set_alignment(Alignment::Center).unwrap();
    assert_eq!(
        d.text(),
        "#align(center + horizon)[a]\n\n#align(center + bottom)[b]\n\n#align(center)[c]"
    );
    let d = open("#align(center + bottom)[a|]");
    assert_eq!(d.position(), Position::Bottom);
    assert_eq!(d.alignment(), Alignment::Center);
    for text in ["#table([a|])", "#block[a|]"] {
        let refused = open(text).set_position(Position::Middle);
        assert_eq!(refused, Err(Refusal::NoPage), "{text}");
    }
}

#[test]
fn paragraphs_in_columns() {
    let columns = |n| move |d: &mut Document| d.set_columns(n).unwrap();
    check("a|\n\nb", columns(2), "#columns(2)[a|]\n\nb");
    check("#columns(2)[a|]", columns(3), "#columns(3)[a|]");
    check(
        "#columns(2, gutter: 1em)[a|]",
        columns(3),
        "#columns(3, gutter: 1em)[a|]",
    );
    check("#columns[a|]", columns(3), "#columns(3)[a|]");
    check(
        "#columns(2)[\n  a|\n\n  #colbreak()\n\n  b\n]\n\nc",
        columns(1),
        "a|\n\n  b\n\nc",
    );
    // The title of an article, over the columns of the page.
    let across = "#place(top, scope: \"parent\", float: true)[";
    check("a|\n\nb", columns(ACROSS), &format!("{across}a|]\n\nb"));
    check(&format!("{across}a|]\n\nb"), columns(1), "a|\n\nb");
    check("#columns(2)[a|]", columns(ACROSS), &format!("{across}a|]"));
    check(
        "#align(center)[a|\n\nb]",
        columns(ACROSS),
        "#place(top + center, scope: \"parent\", float: true)[a|]\n\n#align(center)[b]",
    );
    let enter = |d: &mut Document| {
        d.enter().unwrap();
        d.enter().unwrap();
    };
    check(
        &format!("{across}a|]\n\nb"),
        enter,
        &format!("{across}a]\n\n|\n\nb"),
    );
    let mut noted = open("a#footnote[n]|\n\nb");
    assert_eq!(noted.set_columns(ACROSS), Err(Refusal::NoNotes));
    assert_eq!(noted.text(), "a#footnote[n]\n\nb");
    let refused = open(&format!("{across}a|]")).footnote();
    assert_eq!(refused, Err(Refusal::NoNotes));
    let refused = open("#figure[a|]").set_columns(ACROSS);
    assert_eq!(refused, Err(Refusal::Code));
    let mut d = open("a\n\n[[= b\n\nc]]\n\nd");
    d.set_columns(2).unwrap();
    assert_eq!(d.text(), "a\n\n#columns(2)[= b\n\nc]\n\nd");
    assert_eq!(d.columns(), 2);
    let turn = |d: &mut Document| d.column_break().unwrap();
    check(
        "#columns(2)[one |two]",
        turn,
        "#columns(2)[one \n\n#colbreak()\n\n|two]",
    );
    check(
        "#set page(columns: 2)\n\na|\n\nb",
        turn,
        "#set page(columns: 2)\n\na\n\n#colbreak()\n\n|\n\nb",
    );
    assert_eq!(open("a|").column_break(), Err(Refusal::NoColumns));
}

#[test]
fn merge_from_a_table_in_a_cell() {
    let text = "#table(\n  columns: 3,\n  table.header([x], [one], [C]),\n  [o], table.cell(colspan: 2)[two],\n  [threeTitle\n\n#figure(table(\n  columns: (1fr, 1fr),\n  [e], [f|],\n))], [], [c],\n)\n\nBelow";
    for anchor in 0..text.len() {
        for caret in ["[f", "[e", "three", "two", "[c"] {
            let mut d = open(text);
            let at = d.text().find(caret).unwrap() + 1;
            d.set_caret(anchor.min(d.text().len()), false);
            d.set_caret(at, true);
            _ = d.change_table(TableChange::Merge);
        }
    }
}

#[test]
fn writing_above_the_first_block() {
    let rules = "#set page(paper: \"a4\")\n#set text(lang: \"it\")\n\n";
    for block in [
        "#outline()",
        "#table(columns: 2, [a], [b])",
        "#figure(image(\"a.png\"), caption: [c])",
    ] {
        let text = format!("{rules}{block}\n\n= Start\n");
        let mut doc = Document::new(&text);
        doc.move_to_edge(true, false);
        doc.move_to_edge(false, false);
        assert_eq!(doc.caret(), rules.len(), "{block}");
        let mut other = Document::new(&text);
        other.set_caret(rules.len(), false);
        doc.enter().unwrap();
        assert_eq!(doc.text(), format!("{rules}~\n\n{block}\n\n= Start\n"));
        doc.undo();
        doc.insert("T").unwrap();
        assert_eq!(doc.text(), format!("{rules}T\n\n{block}\n\n= Start\n"));
        other.paste_plain("one two").unwrap();
        assert_eq!(
            other.text(),
            format!("{rules}one two\n\n{block}\n\n= Start\n")
        );
    }
    // From the first words, the left arrow goes there too.
    let mut doc = Document::new("#outline()\n\n= Start\n");
    let words = doc.text().find("Start").unwrap();
    doc.set_caret(words, false);
    doc.move_by(false, false);
    assert_eq!(doc.caret(), 0);
    doc.move_by(true, false);
    assert_eq!(doc.caret(), words);
    // What starts with words is not a block.
    let mut doc = Document::new("#align(center)[Title]\n\nText");
    doc.move_to_edge(false, false);
    assert_eq!(doc.caret(), "#align(center)[".len());
}

/// Before `#set page` Typst makes a page of anything, even of the caret.
#[test]
fn the_caret_is_never_above_the_rules() {
    let rules = "#set page(paper: \"a4\")\n#set text(lang: \"it\")\n\n";
    for (body, place) in [
        ("#outline()\n\n= Start\n", 0),
        ("~\n\n#outline()\n\n= Start\n", 0),
        ("Text\n", 0),
        ("= Start\n", 2),
        ("~\n", 0),
        ("\n", 0),
        ("", 0),
    ] {
        let text = format!("{rules}{body}");
        let second = text.find("#set text").unwrap();
        for pos in [0, second - 1, second] {
            let mut doc = Document::new(&text);
            doc.set_caret(text.len(), false);
            doc.set_caret(pos, false);
            assert_eq!(doc.caret(), rules.len() + place, "{pos} in {body:?}");
            doc.enter().unwrap();
            doc.insert("x").unwrap();
            assert!(doc.text().starts_with(rules), "{:?}", doc.text());
        }
    }
}

#[test]
fn dashes_at_the_start_of_a_line() {
    let typed = |text: &str| {
        let mut doc = Document::new("");
        for c in text.chars() {
            doc.insert(&c.to_string()).unwrap();
        }
        doc.text().trim_end().to_owned()
    };
    assert_eq!(typed("--- she said"), "--- she said");
    assert_eq!(typed("-- she said"), "-- she said");
    assert_eq!(typed("-5"), "\\-5");
}

/// Each command looks at the whole text a few times, never once for each paragraph.
#[test]
fn a_long_document_is_not_slow() {
    let mut text = String::new();
    for i in 0..1500 {
        text += &format!("== Part {i} <part-{i}>\n\nSome *bold* words.\n\n- one\n- two\n\n");
    }
    let mut doc = Document::new(&(text + "The end."));
    doc.move_to_edge(true, false);
    let start = std::time::Instant::now();
    assert_eq!(doc.heading_level(), 0);
    assert!(doc.block_at(doc.caret()).len() > 3);
    doc.insert("!").unwrap();
    doc.enter().unwrap();
    doc.backspace().unwrap();
    assert!(doc.text().ends_with("The end.!"));
    let time = start.elapsed();
    assert!(time.as_secs_f32() < 1.5, "{time:?}");
}

#[test]
fn all_the_text_carried_out_of_its_format() {
    let link = "#link(\"https://x.org\")[site]";
    let text = format!("#text(font: \"Libertinus Serif\")[1\\. a{link}]");
    let mut doc = Document::new(&text);
    doc.select_all();
    let end = doc.text().len();
    // Nothing to assert on the place: there is no other text. It must not stop there.
    _ = doc.carry(end, false);
    assert!(
        doc.text().is_empty() || doc.text().contains("site"),
        "{}",
        doc.text()
    );
}

#[test]
fn a_link_from_the_selection() {
    let link = |marked: &str, text: &str| {
        let mut doc = open(marked);
        doc.set_link("x.org", text).unwrap();
        doc.text().to_owned()
    };
    // As the window proposes it, or without the text.
    let whole = "a #link(\"https://x.org\")[*bold* word] b";
    assert_eq!(link("a [[*bold* word]] b", "bold word"), whole);
    assert_eq!(link("a [[*bold* word]] b", ""), whole);
    // With other words.
    assert_eq!(
        link("a [[word]] b", "site"),
        "a #link(\"https://x.org\")[site] b"
    );
}

/// The code has one empty line between the blocks, as a person writes it.
#[test]
fn no_more_empty_lines_than_needed() {
    let mut doc = open("~|\n\n= Start\n\nText");
    doc.insert_block("#outline()").unwrap();
    // There is a place where to write under it.
    let mut other = open("~|\n\n= Start\n\nText");
    other.insert_block("#outline()").unwrap();
    other.insert("x").unwrap();
    assert_eq!(other.text(), "#outline()\n\nx\n\n= Start\n\nText");
    // If nothing is written there, it goes away with the caret.
    doc.move_to_edge(true, false);
    assert_eq!(doc.text(), "#outline()\n\n= Start\n\nText");
    assert_eq!(doc.caret(), doc.text().len());
    doc.undo();
    assert_eq!(doc.text(), "~\n\n= Start\n\nText");
    doc.redo();
    assert_eq!(doc.text(), "#outline()\n\n= Start\n\nText");
}

#[test]
fn the_empty_place_stays_while_there_is_something_to_redo() {
    let mut doc = open("~|\n\n= Start\n\nText");
    doc.insert_block("#outline()").unwrap();
    doc.insert("x").unwrap();
    let written = doc.text().to_owned();
    doc.undo();
    doc.move_to_edge(true, false);
    doc.redo();
    assert_eq!(doc.text(), written);
}

/// Between two paragraphs the last thing of the first one does not count: a note or a
/// formula is not selected, and so not lost with a second key.
#[test]
fn paragraphs_join_after_notes_and_formulas() {
    for end in [
        "`x`",
        "$x$",
        "#footnote[n]",
        "@tab",
        "#cite(<a>)",
        "#sym.arrow",
    ] {
        for next in ["text", "(text)", "*text*"] {
            let marked = format!("One {end}\n\n|{next}\n\nEnd");
            let mut back = open(&marked);
            back.backspace().unwrap();
            assert_eq!(back.selection(), None, "{marked}");
            // The label would go on in the text.
            let end = match end {
                "@tab" if next == "text" => "#ref(<tab>)",
                _ => end,
            };
            assert!(back.text().starts_with(&format!("One {end}")), "{marked}");
            assert_eq!(back.text().matches("\n\n").count(), 1, "{marked}");
            let mut forward = open(&format!("One {end}|\n\n{next}\n\nEnd"));
            forward.delete_forward().unwrap();
            assert_eq!(forward.text(), back.text(), "{marked}");
            back.undo();
            assert_eq!(back.text(), marked.replace('|', ""));
        }
    }
    // What stands alone is still selected first.
    for alone in ["$ x $", "#figure(table([a]))", "#image(\"x.png\")"] {
        let mut doc = open(&format!("{alone}\n\n|text"));
        doc.backspace().unwrap();
        assert_eq!(doc.selection(), Some(0..alone.len()));
    }
}

#[test]
fn lines_pasted_in_a_list_are_items() {
    let paste = |text: &'static str| move |d: &mut Document| d.paste_plain(text).unwrap();
    check("- a|b\n- c", paste("1\n2\n\n3"), "- a1\n- 2\n- 3|b\n- c");
    check(
        "+ |\n+ c",
        paste("• one\r\n• two\r\n"),
        "+ one\n+ two|\n+ c",
    );
    check("- a\n  - [[b]]", paste("x\ny"), "- a\n  - x\n  - y|");
    check("- a|b", paste("one"), "- aone|b");
}

#[test]
fn a_style_ends_where_it_is_turned_off() {
    let off = |d: &mut Document| {
        d.toggle(Style::Bold).unwrap();
        d.insert("x").unwrap();
    };
    check("#strong[#emph[b|]]", off, "#strong[#emph[b]]#emph[x|]");
    check("*ab | cd*", off, "*ab *x|* cd*");
    check("*ab _c | d_ e*", off, "*ab _c _*_x|_*_ d_ e*");
    let mut code = open("#strong[g`|`]");
    code.toggle(Style::Bold).unwrap_err();
    check("*ab _c|_ d*", off, "*ab _c_*_x|_* d*");
    // Off and on again.
    let twice = |d: &mut Document| {
        d.toggle(Style::Bold).unwrap();
        d.toggle(Style::Bold).unwrap();
        d.insert("x").unwrap();
    };
    check("*ab | cd*", twice, "*ab x| cd*");
}

#[test]
fn an_empty_note_goes_away() {
    check("a#footnote[|] b", backspace, "a| b");
    check("a#footnote[|] b", delete, "a| b");
}

#[test]
fn after_a_pasted_link() {
    let paste = |d: &mut Document| {
        d.paste_html("<a href='https://x.org'>x</a>", "x").unwrap();
        d.insert("!").unwrap();
    };
    check("see |", paste, "see #link(\"https://x.org\")[x]!|");
}

/// With the arrows, every place is reached from the one beside it, in both directions.
#[test]
fn arrows_go_through_what_is_in_a_cell() {
    for inner in [
        "#quote(block: true)[]",
        "#quote(block: true)[q]",
        "#columns(2)[]",
        "#columns(2)[q]",
        "#align(center)[q]",
        "x\n\n#quote(block: true)[q]",
    ] {
        let text = format!("a\n\n#table(columns: 3, [b], [{inner}], [c])\n\nd");
        let mut doc = Document::new(&text);
        let mut places = vec![doc.caret()];
        for _ in 0..30 {
            doc.move_by(true, false);
            places.push(doc.caret());
        }
        places.dedup();
        assert_eq!(places.last(), Some(&text.len()), "{text}");
        for letter in ["b", "c"] {
            let at = text.find(&format!("[{letter}]")).unwrap() + 1;
            assert!(places.contains(&at), "{letter} in {text}: {places:?}");
        }
        for letter in ["c", "b"] {
            let at = text.find(&format!("[{letter}]")).unwrap() + 1;
            while doc.caret() > at {
                let from = doc.caret();
                doc.move_by(false, false);
                assert!(doc.caret() < from, "stuck at {from} in {text}");
            }
            assert_eq!(doc.caret(), at, "{letter} in {text}");
        }
    }
}

#[test]
fn words_do_not_stay_on_the_line_of_a_pasted_table() {
    let paste = |d: &mut Document| {
        let table = "x\n\n#figure(table(\n  columns: 1,\n  [a],\n))";
        let copied = Copied {
            plain: "x a".into(),
            typst: table.into(),
        };
        paste(d, &copied);
    };
    let table = "#figure(table(\n  columns: 1,\n  [a],\n))";
    check("One | two", paste, &format!("One x\n\n{table}\n\n|two"));
    check("One |\n\ntwo", paste, &format!("One x\n\n{table}\n\n|two"));
}

#[test]
fn one_link_over_part_of_a_format() {
    let link = |marked: &str| {
        let mut doc = open(marked);
        let before = doc.text().to_owned();
        doc.set_link("x.org", "").unwrap();
        let text = doc.text().to_owned();
        doc.undo();
        assert_eq!(doc.text(), before);
        text.replace("https://x.org", "x")
    };
    assert_eq!(link("a [[b *c]] d* e"), "a #link(\"x\")[b *c*]* d* e");
    assert_eq!(link("a *b [[c* d]] e"), "a *b *#link(\"x\")[*c* d] e");
    assert_eq!(
        link("a _b [[c_ d *e]] f*"),
        "a _b _#link(\"x\")[_c_ d *e*]* f*"
    );
    assert_eq!(link("*a [[b]] c*"), "*a #link(\"x\")[b] c*");
}

#[test]
fn code_that_is_not_there_is_not_replaced() {
    let mut doc = Document::new("caffè");
    // Past the end, and in the middle of a letter.
    for range in [3..20, 5..6] {
        assert!(doc.replace_code(&range, "x").is_err());
    }
    assert_eq!(doc.text(), "caffè");
}

#[test]
fn undo_goes_past_the_start_of_a_group() {
    // The settings are open, and the last changes to the page are undone.
    for undone in 1..=3 {
        for written in 0..=4 {
            let mut doc = Document::new("start");
            doc.set_caret(5, false);
            for word in ["\n\none more", "\n\ntwo", "\n\nthree"] {
                doc.insert(word).unwrap();
                doc.enter().unwrap();
            }
            let group = doc.start_group();
            for _ in 0..undone {
                doc.undo();
            }
            for _ in 0..written {
                doc.enter().unwrap();
                doc.insert("x").unwrap();
            }
            doc.end_group(group);
            let end = doc.text().to_owned();
            let mut steps = 0;
            while doc.undo() {
                steps += 1;
                assert!(doc.text().get(doc.caret()..).is_some());
            }
            assert_eq!(doc.text(), "start", "{undone} undone, {written} written");
            for _ in 0..steps {
                doc.redo();
            }
            assert_eq!(doc.text(), end, "{undone} undone, {written} written");
        }
    }
}

#[test]
fn saved_in_a_group() {
    let write = |doc: &mut Document, times: usize| {
        for _ in 0..times {
            doc.enter().unwrap();
            doc.insert("x").unwrap();
        }
    };
    let mut doc = Document::new("start");
    doc.set_caret(5, false);
    let group = doc.start_group();
    write(&mut doc, 1);
    doc.mark_saved();
    write(&mut doc, 1);
    doc.end_group(group);
    // As many changes as there were when it was saved, but others.
    for _ in 0..4 {
        assert!(doc.is_modified());
        write(&mut doc, 1);
    }
    let group = doc.start_group();
    write(&mut doc, 2);
    doc.mark_saved();
    doc.end_group(group);
    assert!(!doc.is_modified());
    doc.undo();
    assert!(doc.is_modified());
}

#[test]
fn delete_from_code_selects_what_follows() {
    // As from other words: the first time it is only selected.
    for start in ["ab|", "`ab|`"] {
        let mut doc = open(&format!("{start}\n\n#line()\n\nend"));
        let before = doc.text().to_owned();
        doc.delete_forward().unwrap();
        let selected = doc.selection().map(|s| before[s].to_owned());
        assert_eq!(selected.as_deref(), Some("#line()"), "{start}");
        assert_eq!(doc.text(), before);
        doc.delete_forward().unwrap();
        assert!(!doc.text().contains("line"), "{start}");
    }
}

#[test]
fn some_words_do_not_take_the_alignment_along() {
    for text in [
        "#align(center)[A big [[title]] here]\n\nSome text",
        "#par(justify: true)[A big [[title]] here]\n\nSome text",
    ] {
        let mut doc = open(text);
        let copied = doc.copy().unwrap();
        doc.move_to_edge(true, false);
        doc.insert(" ").unwrap();
        paste(&mut doc, &copied);
        assert!(
            doc.text().ends_with("\n\nSome text title"),
            "{}",
            doc.text()
        );
    }
}

#[test]
fn quote_on_cells_goes_away_with_a_second_command() {
    let text = "#table(\n  columns: 2,\n  [a], [b],\n)";
    let mut doc = Document::new(text);
    doc.set_caret(text.find("a]").unwrap(), false);
    doc.set_caret(text.find("b]").unwrap() + 1, true);
    doc.toggle_quote().unwrap();
    assert_eq!(doc.text().matches("#quote(").count(), 2);
    doc.toggle_quote().unwrap();
    assert_eq!(doc.text(), text);
}

#[test]
fn the_start_of_the_document_can_be_an_empty_heading() {
    let home = |d: &mut Document| {
        d.move_to_edge(false, false);
        d.insert("x").unwrap();
    };
    check("= \n\nZ|", home, "= x|\n\nZ");
    check(
        "#set text(size: 12pt)\n\n= \n\nZ|",
        home,
        "#set text(size: 12pt)\n\n= x|\n\nZ",
    );
    check("= Title\n\nZ|", home, "= x|Title\n\nZ");
}

#[test]
fn enter_at_the_start_of_an_indented_block_adds_a_line() {
    for open in ["#columns(2)[", "#align(center)[", "#quote(block: true)["] {
        let mut doc = Document::new(&format!("{open}\n  One\n\n  Two\n]"));
        doc.set_caret(doc.text().find("One").unwrap(), false);
        doc.enter().unwrap();
        assert_eq!(doc.text(), format!("{open}\n  ~\n\n  One\n\n  Two\n]"));
        assert!(doc.text()[doc.caret()..].starts_with("One"));
    }
}

/// A file can be opened with an error in it: whatever is typed, the program goes on.
#[test]
fn code_that_is_not_closed_does_no_harm() {
    for text in [
        "#set text(lang: \"it",
        "#set page(paper: \"a4)\n\nHello world",
        "#let a = \"x",
        "#image(\"a.png",
        "#align(center)[perch\u{e9}",
        "See #link(\"x\")[t\u{e9}",
        "One #quote[\u{e9}",
        "One #table(columns: 2, [a], [\u{e9}",
        "\u{2028}Hello\n\nmore",
        "#table(columns: 1, table.cell(rowspan: 9223372036854775807)[a], [b])",
    ] {
        let orders: [fn(&mut Document); 8] = [
            |d| _ = d.insert("e"),
            |d| _ = d.backspace(),
            |d| _ = d.enter(),
            |d| d.move_by(true, false),
            |d| d.move_by(false, false),
            |d| d.select_all(),
            |d| _ = d.set_alignment(Alignment::Center),
            |d| _ = d.cut(),
        ];
        for first in orders {
            for second in orders {
                let mut doc = Document::new(text);
                doc.move_to_edge(true, false);
                first(&mut doc);
                second(&mut doc);
                assert!(doc.text().is_char_boundary(doc.caret()), "{text:?}");
                doc.move_to_edge(false, false);
                for _ in 0..text.len() + 4 {
                    doc.move_by(true, false);
                }
                while doc.undo() {}
                assert_eq!(doc.text(), text);
            }
        }
    }
}

#[test]
fn a_space_takes_the_place_of_the_selected_words() {
    let mut doc = open("One [[two]] three");
    doc.insert(" ").unwrap();
    let words: Vec<_> = doc.text().split_whitespace().collect();
    assert_eq!(words, ["One", "three"]);
    doc.undo();
    assert_eq!(doc.text(), "One two three");
}

#[test]
fn a_second_look_joins_the_first() {
    let all = |from: &str, commands: &[&dyn Fn(&mut Document)], to: &str| {
        let mut doc = Document::new(from);
        doc.select_all();
        commands.iter().for_each(|command| command(&mut doc));
        assert_eq!(doc.text(), to);
        while doc.undo() {}
        assert_eq!(doc.text(), from);
    };
    let big = |d: &mut Document| d.set_look(&Look::Size(Some(20.0))).unwrap();
    let red = |d: &mut Document| d.set_look(&Look::Color(Some("#ff0000".into()))).unwrap();
    let font = |d: &mut Document| d.set_look(&Look::Font(Some("X".into()))).unwrap();
    let clean = |d: &mut Document| d.clear_styles().unwrap();
    let both = |s: &str| format!("#text(size: 20pt, fill: rgb(\"#ff0000\"))[{s}]");
    let from = "= Head\n\nPara\n\nEnd";
    let to = format!("= {}\n\n{}\n\n{}", both("Head"), both("Para"), both("End"));
    all(from, &[&big, &red], &to);
    all(from, &[&red, &big], &to);
    all(from, &[&big, &red, &clean], from);
    all("Uno\n\nDue", &[&big, &red, &clean], "Uno\n\nDue");
    all(
        "a",
        &[&big, &red, &font],
        "#text(font: \"X\", size: 20pt, fill: rgb(\"#ff0000\"))[a]",
    );
    all("*a*", &[&big, &red], &format!("*{}*", both("a")));
    // Those that were chosen before typing, too.
    check(
        "a |",
        |d| {
            big(d);
            red(d);
            typed("b")(d)
        },
        &format!("a {}", both("b|")),
    );
    check(
        "a |",
        |d| [big, red, big].iter().for_each(|f| f(d)),
        &format!("a {}", both("|")),
    );
}

#[test]
fn clearing_a_part_of_the_words_with_a_look() {
    check(
        "#text(size: 9pt)[a [[b]] c]",
        clear,
        "#text(size: 9pt)[a] b| #text(size: 9pt)[c]",
    );
    check(
        "#text(red)[one t|wo #text(size: 9pt)[six]]",
        clear,
        "#text(fill: red)[one] t|wo #text(size: 9pt, fill: red)[six]",
    );
    check(
        "#text(lang: \"en\", red)[[[a]]]",
        clear,
        "#text(lang: \"en\")[a|]",
    );
    check("[[#text(weight: \"bold\")[a]]]", clear, "a|");
}

#[test]
fn left_inside_of_something_centered() {
    let align = |a: Alignment| move |d: &mut Document| d.set_alignment(a).unwrap();
    use Alignment::{Center, Left, Right};
    let quote = |s: &str| format!("#align(center)[#quote(block: true)[{s}]]");
    check(
        &quote("Al|pha"),
        align(Left),
        &quote("#align(left)[Al|pha]"),
    );
    check(
        &quote("#align(left)[Al|pha]"),
        align(Center),
        &quote("Al|pha"),
    );
    check(
        &quote("Al|pha"),
        align(Right),
        &quote("#align(right)[Al|pha]"),
    );
    assert_eq!(open(&quote("Al|pha")).alignment(), Center);
    assert_eq!(open(&quote("#align(left)[Al|pha]")).alignment(), Left);
    let table = |s: &str| format!("#figure(table(\n  columns: 2,\n  [{s}], [b],\n))");
    check(&table("a|"), align(Left), &table("#align(left)[a|]"));
    assert_eq!(open(&table("a|")).alignment(), Center);
    let table = |s: &str| {
        format!("#figure(table(\n  columns: 2,\n  align: (left, right),\n  [a], [{s}],\n))")
    };
    assert_eq!(open(&table("b|")).alignment(), Right);
    check(&table("b|"), align(Left), &table("#align(left)[b|]"));
    let from = "#set align(center)\n\na|";
    check(from, align(Left), "#set align(center)\n\n#align(left)[a|]");
}

#[test]
fn an_item_comes_back_in_its_list() {
    use ListKind::{Bulleted, Numbered};
    let twice = |d: &mut Document| {
        list(Bulleted)(d);
        list(Bulleted)(d)
    };
    check("- a\n- b|\n- c", twice, "- a\n- b|\n- c");
    check("- a\n- b\n\nc|", list(Bulleted), "- a\n- b\n- c|");
    check("a|\n\n- b\n- c", list(Bulleted), "- a|\n- b\n- c");
    check("+ a\n\nb|", list(Bulleted), "+ a\n\n- b|");
    check("- a\n\nb|", list(Numbered), "- a\n\n+ b|");
    // A list with empty lines keeps them.
    check("- a\n\n- b\n\nc|", list(Bulleted), "- a\n\n- b\n\n- c|");
    check("[[a\n\nb]]\n\n- c", list(Bulleted), "- a\n- b|\n- c");
}

#[test]
fn a_table_leaves_one_empty_line_below() {
    let table = |d: &mut Document| d.insert_table(1, 1, false, Some("")).unwrap();
    for from in ["a\n\n|b", "a|\n\nb", "a\n\n|\n\nb", "|a\n\nb"] {
        let mut doc = open(from);
        let before = doc.text().to_owned();
        table(&mut doc);
        assert!(!doc.text().contains("\n\n\n"), "{:?}", doc.text());
        doc.undo();
        assert_eq!(doc.text(), before);
    }
}

#[test]
fn the_halves_of_a_format_join_again() {
    let back = |d: &mut Document| {
        enter(d);
        backspace(d)
    };
    check("*be|ta*", back, "*be|ta*");
    check("#text(red)[be|ta]", back, "#text(red)[be|ta]");
    check("*_be|ta_*", back, "*_be|ta_*");
    check("*be|*\n\n*ta*", delete, "*be|ta*");
    check("*be*\n\n|_ta_", backspace, "*be|*_ta_");
}

#[test]
fn what_is_cut_comes_back_as_it_was() {
    for from in [
        "- a [[b\n  - c]] d\n\ne",
        "a *b [[c* d\n\n= e]] f <x>\n\nSee @x",
        "#align(center)[a [[b\n\nc]] d]",
        "a\n\n[[#figure(table(columns: 1, [b]), caption: [c]) <t>]]\n\nd @t",
        "#text(red)[a[[b]]]c",
    ] {
        let mut doc = open(from);
        let before = doc.text().to_owned();
        let end = doc.caret();
        let cut = doc.cut().unwrap();
        let after = doc.text().to_owned();
        assert_ne!(after, before);
        doc.paste(&cut).unwrap();
        assert_eq!((doc.text(), doc.caret()), (&*before, end));
        doc.undo();
        assert_eq!(doc.text(), after);
        doc.undo();
        assert_eq!(doc.text(), before);
    }
}

#[test]
fn a_formula_alone_is_not_justified() {
    let justify = |d: &mut Document| d.set_alignment(Alignment::Justified).unwrap();
    check(
        "[[$ x $\n\na b]]",
        justify,
        "$ x $\n\n#par(justify: true)[a b|]",
    );
}

#[test]
fn a_reference_is_selected_as_a_whole() {
    let mut doc = open("= A <first>\n\nSee @fi|rst now");
    doc.select_word();
    assert_eq!(&doc.text()[doc.selection().unwrap()], "@first");
}

#[test]
fn after_a_pasted_table_one_writes_in_what_follows() {
    let table = "#figure(table(\n  columns: 1,\n  [e],\n))";
    let copied = Copied {
        plain: "e".into(),
        typst: format!("\n\n{table}\n\n"),
    };
    check(
        "a\n\n|b",
        |d| d.paste(&copied).unwrap(),
        &format!("a\n\n{table}\n\n|b"),
    );
    check(
        &format!("{table}|\n\nb"),
        |d| d.set_link("x.org", "site").unwrap(),
        &format!("{table}\n\n#link(\"https://x.org\")[site]|\n\nb"),
    );
}

#[test]
fn paragraphs_pasted_in_the_middle_of_a_format() {
    let copied = Copied {
        plain: "x y\n\nz".into(),
        typst: "x *y*\n\n_z_ ".into(),
    };
    check(
        "#text(size: 14pt)[a |b]",
        |d| d.paste(&copied).unwrap(),
        "#text(size: 14pt)[a ]x *y*\n\n_z_ |#text(size: 14pt)[b]",
    );
}

#[test]
fn enter_after_formats_that_were_just_chosen_in_a_heading() {
    let mut doc = open("= One| <one>\n\nSee @one");
    italic(&mut doc);
    doc.set_look(&Look::Color(Some("#ff0000".into()))).unwrap();
    doc.enter().unwrap();
    assert!(doc.text().starts_with("= One"), "{}", doc.text());
    assert!(doc.text().contains(" <one>\n\n"), "{}", doc.text());
}

#[test]
fn nothing_is_carried_between_the_cells() {
    let mut doc = open("a [[b]] c\n\n#table(\n  columns: 1,\n  [d],\n)");
    let target = doc.text().find("  [d]").unwrap() + 1;
    let before = doc.text().to_owned();
    assert_eq!(doc.carry(target, false), Err(Refusal::Code));
    assert_eq!(doc.text(), before);
}

#[test]
fn putting_in_order() {
    let up = |d: &mut Document| d.sort(false).unwrap();
    let down = |d: &mut Document| d.sort(true).unwrap();
    check(
        "- pear\n- Éclair\n- ap|ple",
        up,
        "- ap|ple\n- Éclair\n- pear",
    );
    check("- a\n- c|\n- b", down, "- c|\n- b\n- a");
    // With what is inside of them; the numbers stay where they are.
    check("1. b\n   - x\n2. a|", up, "1. a|\n2. b\n   - x");
    check("- z\n  - b|\n  - a\n- y", up, "- z\n  - a\n  - b|\n- y");
    check("/ b: x|\n/ a: y", up, "/ a: y\n/ b: x|");
    check("- Part 10|\n- *Part 9*", up, "- *Part 9*\n- Part 10|");
    check("x\n\n[[b\n\na]]\n\nc", up, "x\n\na\n\nb|\n\nc");
    assert_eq!(open("b|\n\na").sort(false), Err(Refusal::Nothing));
    assert_eq!(open("- a\n- b|").sort(false), Err(Refusal::Nothing));
    assert_eq!(open("[[b\n\n= a]]").sort(false), Err(Refusal::Code));
}

#[test]
fn rows_in_order() {
    let table = |rows: &str| {
        format!("#figure(table(\n  columns: 2,\n  table.header([N], [A]),\n  {rows},\n))")
    };
    let from = table("[b], [1.250,5|]").replace("],\n))", "],\n  [c], [9],\n  [a], [20],\n))");
    let to = |rows: [&str; 3]| table(&rows.join(",\n  "));
    check(
        &from,
        |d| d.sort(false).unwrap(),
        &to(["[c], [9]", "[a], [20]", "[b], [1.250,5|]"]),
    );
    let from = to(["[b|], [1]", "[], [2]", "[a], [3]"]);
    check(
        &from,
        |d| d.sort(false).unwrap(),
        &to(["[a], [3]", "[b|], [1]", "[], [2]"]),
    );
    let mut doc = open("#table(columns: 2, [b|], [c], table.cell(colspan: 2)[a])");
    assert_eq!(doc.sort(false), Err(Refusal::Merged));
}

#[test]
fn paragraphs_become_one() {
    let join = |d: &mut Document| d.join_paragraphs().unwrap();
    check(
        "x\n\n[[Some long-\n\nwinded *text*\n\nof a PDF]]\n\ny",
        join,
        "x\n\nSome longwinded *text* of a PDF|\n\ny",
    );
    check("[[a \\\nb]]", join, "a b|");
    check(
        "#par(justify: true)[[[a]\n\n#par(justify: true)[b]]]",
        join,
        "#par(justify: true)[a b|]",
    );
    assert_eq!(open("[[- a\n\nb]]").join_paragraphs(), Err(Refusal::Code));
    assert_eq!(open("[[a b]]").join_paragraphs(), Err(Refusal::Nothing));
}

#[test]
fn the_arrows_stop_after_a_note_or_a_formula() {
    for code in ["$x$", "#footnote[n]", "@k"] {
        let (at_end, before) = (format!("a{code}|\n\nb"), format!("a|{code}\n\nb"));
        check(&format!("a{code}\n\n|b"), left, &at_end);
        check(&at_end, left, &before);
        check(&before, right, &at_end);
        check(&at_end, right, &format!("a{code}\n\n|b"));
        // Alone in its paragraph, also at the start of the document.
        let (at_end, before) = (format!("a\n\n{code}|\n\nb"), format!("a\n\n|{code}\n\nb"));
        check(&format!("a|\n\n{code}\n\nb"), right, &before);
        check(&format!("a\n\n{code}\n\n|b"), left, &at_end);
        check(&at_end, left, &before);
        check(&format!("{code}|\n\nb"), left, &format!("|{code}\n\nb"));
    }
}

#[test]
fn the_colour_of_a_cell_with_a_table_inside() {
    let from = "#table(\n  columns: 2,\n  [[[a]], [b #table(\n  columns: 1,\n  [c],\n)],\n)";
    for backwards in [true, false] {
        let mut doc = open(&from.replacen("[[[a]]", "[|a]", 1));
        let (a, c) = (doc.caret(), doc.text().find("c]").unwrap());
        doc.set_caret(if backwards { c } else { a }, false);
        doc.set_caret(if backwards { a } else { c }, true);
        let _ = doc.set_cell_color(None);
        doc.set_cell_color(Some("#e8e8e8")).unwrap();
    }
}

#[test]
fn deleting_between_a_term_and_its_description() {
    check("/ Te: |ab", backspace, "/ Te|: ab");
    check("/ Te: #text(red)[|ab]", backspace, "/ Te|: #text(red)[ab]");
    check("/ Te|: ab", delete, "/ Te: |ab");
    check("/ *Te|*: ab", delete, "/ *Te*: |ab");
    check("/ Te|: ab", backspace, "/ T|: ab");
    check("/ Te: a|b", backspace, "/ Te: |b");
}

#[test]
fn a_hard_space_alone_is_deleted_like_a_letter() {
    let figure = |caption: &str| format!("#figure(rect(), caption: [{caption}])\n\nBelow");
    check(&figure("|~"), delete, &figure("|"));
}

#[test]
fn tab_before_a_table_starts_a_paragraph_as_a_letter_does() {
    let tab = |d: &mut Document| d.tab(false).unwrap();
    check("|#outline()\n\nA", tab, "#h(1.25cm)|\n\n#outline()\n\nA");
}

#[test]
fn a_space_at_the_end_of_an_item_is_still_in_the_list() {
    for text in ["- one |", "- a\n- one |\n- b", "- a\n  - one |\n\nEnd"] {
        assert_eq!(open(text).list_kind(), Some(ListKind::Bulleted), "{text:?}");
    }
    check("- one |", enter, "- one \n- |");
    check("- *one* |\n\nEnd", enter, "- *one* \n- |\n\nEnd");
    let deeper = |d: &mut Document| d.change_level(true).unwrap();
    check("- a\n- one |", deeper, "- a\n  - one |");
    check("- one |", |d| d.line_break().unwrap(), "- one \\ |");
    check("/ A: one |", |d| d.line_break().unwrap(), "/ A: one \\ |");
    // Under the list, a line that begins with nothing yet is out of it.
    assert_eq!(open("- one\n\n|~\n\nEnd").list_kind(), None);
}

#[test]
fn the_format_goes_on_in_the_next_paragraph() {
    let twice = |d: &mut Document| {
        d.enter().unwrap();
        d.insert("b").unwrap();
    };
    check("*Abc|*", twice, "*Abc*\n\n*b|*");
    check("*Abc|*\n\nEnd", twice, "*Abc*\n\n*b|*\n\nEnd");
    check("A _*bc|*_", twice, "A _*bc*_\n\n_*b|*_");
    check(
        "#text(size: 14pt)[Abc|]",
        twice,
        "#text(size: 14pt)[Abc]\n\n#text(size: 14pt)[b|]",
    );
    check("#align(center)[*A|*]", twice, "#align(center)[*A*\n\n*b|*]");
    check("- *A|*\n- c", twice, "- *A*\n- *b|*\n- c");
    // Chosen and not used yet: nothing is left behind.
    let italic = |d: &mut Document| {
        d.toggle(Style::Italic).unwrap();
        d.enter().unwrap();
        d.insert("b").unwrap();
    };
    check("Abc|", italic, "Abc\n\n_b|_");
    // After a heading, after the format was ended and before other words it does not.
    check("= *Abc|*", twice, "= *Abc*\n\nb|");
    check("*Abc*| d", twice, "*Abc*\n\nb|d");
    let ended = |d: &mut Document| {
        d.toggle(Style::Bold).unwrap();
        d.enter().unwrap();
        d.insert("b").unwrap();
    };
    check("*Abc|*", ended, "*Abc*\n\nb|");
    // Nothing typed: Backspace goes back, and another line leaves no signs.
    let back = |d: &mut Document| {
        d.enter().unwrap();
        d.backspace().unwrap();
    };
    check("*Abc|*", back, "*Abc|*");
    let empty = |d: &mut Document| {
        d.enter().unwrap();
        d.enter().unwrap();
        d.insert("b").unwrap();
    };
    check("*Abc|*", empty, "*Abc*\n\n~\n\n*b|*");
    let away = |d: &mut Document| {
        d.enter().unwrap();
        d.move_by(false, false);
    };
    check("*Abc|*", away, "*Abc|*\n\n");
    // The signs of a list are read all the same.
    let list = |d: &mut Document| {
        d.enter().unwrap();
        for c in ["-", " ", "b"] {
            d.insert(c).unwrap();
            d.read_signs(c);
        }
    };
    check("*Abc|*", list, "*Abc*\n\n- *b|*");
}

#[test]
fn writing_after_the_title_across_the_page() {
    let title = "#place(top, scope: \"parent\", float: true)[= A]";
    check(&format!("{title}|"), typed("b"), &format!("{title}\n\nb|"));
    check("#columns(2)[A]|", typed("b"), "#columns(2)[A]\n\nb|");
}

#[test]
fn bold_goes_back_to_its_signs() {
    let word = |d: &mut Document| {
        for c in ["n", "e", "w", " "] {
            d.insert(c).unwrap();
        }
    };
    check("a |*b* c", word, "a new |*b* c");
    check("a |_b_ c", word, "a new |_b_ c");
    let second_thought = |d: &mut Document| {
        d.insert("x").unwrap();
        d.backspace().unwrap();
    };
    check("a |*b* c", second_thought, "a |*b* c");
    check("a *b*| c", second_thought, "a *b|* c");
    // What was written so by others stays.
    check("a|#strong[b] c", typed(" "), "a |#strong[b] c");
}

#[test]
fn undo_leaves_the_caret_where_it_was() {
    let back = |command: fn(&mut Document) -> Result<(), Refusal>| {
        move |d: &mut Document| {
            command(d).unwrap();
            d.undo();
            assert_eq!(d.selection(), None);
        }
    };
    let word = |d: &mut Document| d.delete_word(false);
    check("one two|", back(word), "one two|");
    let word = |d: &mut Document| d.delete_word(true);
    check("one |two", back(word), "one |two");
    check("= A|\n\nb", back(Document::delete_forward), "= A|\n\nb");
}

#[test]
fn backspace_after_a_line_break_joins_the_lines() {
    let twice = |d: &mut Document| {
        d.line_break().unwrap();
        d.backspace().unwrap();
    };
    for text in ["ab|", "ab|cd", "= ab|", "- ab|cd"] {
        check(text, twice, text);
    }
    check("ab| \\\ncd", delete, "ab|cd");
}

#[test]
fn an_inner_item_made_a_paragraph_leaves_no_blanks() {
    let twice = |d: &mut Document| {
        backspace(d);
        backspace(d)
    };
    check("- a\n  - |b\n- c", twice, "- a\n\n|b\n- c");
}

#[test]
fn a_format_at_the_end_of_a_word_is_for_what_comes_next() {
    let size = |size: f64| {
        move |d: &mut Document| {
            d.set_size(size).unwrap();
            d.insert("b").unwrap();
        }
    };
    check("one|", size(20.0), "one#text(size: 20pt)[b|]");
    let big = "#text(size: 20pt)[one|]";
    check(big, size(11.0), "#text(size: 20pt)[one]b|");
    check(
        "o|ne",
        |d| d.set_size(20.0).unwrap(),
        "#text(size: 20pt)[o|ne]",
    );
    let clear = |d: &mut Document| {
        d.clear_styles().unwrap();
        d.insert("b").unwrap();
    };
    check(big, clear, "#text(size: 20pt)[one]b|");
    check("*_one|_*", clear, "*_one_*b|");
    check("*one | two*", clear, "*one *b|* two*");
}

#[test]
fn enter_after_the_authors_goes_on_in_the_columns() {
    let title = |inner: &str| format!("#place(top, scope: \"parent\", float: true)[= A{inner}]");
    let twice = |d: &mut Document| {
        d.enter().unwrap();
        d.enter().unwrap();
    };
    let authors = title("\n\n#align(center)[B|]");
    let after = title("\n\n#align(center)[B]") + "\n\n|";
    check(&authors, twice, &after);
    let authors = "#quote(block: true)[a\n\n#par(justify: true)[b|]]";
    check(
        authors,
        twice,
        "#quote(block: true)[a\n\n#par(justify: true)[b]]\n\n|",
    );
}

#[test]
fn backspace_under_a_quote_or_a_title_across_the_page() {
    let quote = "#quote(block: true)[Said";
    check(
        &format!("{quote}]\n\n|b\n\nc"),
        backspace,
        &format!("{quote}|b]\n\nc"),
    );
    let title = "#place(top, scope: \"parent\", float: true)[= A";
    check(
        &format!("{title}]\n\n|b"),
        backspace,
        &format!("{title}|]\n\nb"),
    );
}

#[test]
fn deleted_letters_come_back_together() {
    let mut doc = open("one two three|");
    for _ in 0..7 {
        doc.backspace().unwrap();
    }
    assert_eq!(show(&doc), "one tw|");
    doc.insert("x").unwrap();
    doc.undo();
    assert_eq!(show(&doc), "one tw|");
    doc.undo();
    assert_eq!(show(&doc), "one two|");
    doc.undo();
    assert_eq!(show(&doc), "one two three|");
    doc.redo();
    assert_eq!(show(&doc), "one two|");
    let mut doc = open("one |two three");
    for _ in 0..3 {
        doc.delete_forward().unwrap();
    }
    doc.undo();
    assert_eq!(show(&doc), "one |two three");
    // From another place it is another step.
    doc.delete_forward().unwrap();
    doc.move_by(true, false);
    doc.move_by(false, false);
    doc.delete_forward().unwrap();
    doc.undo();
    assert_eq!(show(&doc), "one |wo three");
}

#[test]
fn the_state_of_what_is_selected() {
    let doc = open("[[- a\n- b\n\n]]End");
    assert_eq!(doc.list_kind(), Some(ListKind::Bulleted));
    assert_eq!(open("[[= A\n\n]]End").heading_level(), 1);
    let twice = |d: &mut Document| {
        d.toggle_quote().unwrap();
        d.toggle_quote().unwrap();
    };
    let mut doc = open("[[a\n\nb\n\n]]End");
    twice(&mut doc);
    assert_eq!(doc.text(), "a\n\nb\n\nEnd");
}

#[test]
fn a_list_made_titles_and_back() {
    let mut doc = open("[[+ a\n+ b]]\n\nEnd");
    doc.set_heading(1).unwrap();
    assert_eq!(doc.text(), "= a\n\n= b\n\nEnd");
    doc.set_heading(0).unwrap();
    assert_eq!(doc.text(), "a\n\nb\n\nEnd");
    let mut doc = open("[[= a\n= b]]\nEnd");
    doc.set_heading(0).unwrap();
    assert_eq!(doc.text(), "a\n\nb\n\nEnd");
}

#[test]
fn a_format_ended_at_the_start_of_its_words() {
    let ended = |d: &mut Document| {
        d.toggle(Style::Bold).unwrap();
        d.insert("x").unwrap();
    };
    check("*|b* c", ended, "x|#strong[b] c");
    // Before them, instead, the words that are typed join them.
    check("a |*b* c", ended, "a *x|b* c");
    let clear = |d: &mut Document| {
        d.clear_styles().unwrap();
        d.insert("x").unwrap();
    };
    check("*|b* c", clear, "x|#strong[b] c");
    let red = |d: &mut Document| d.set_look(&Look::Color(Some("#ff0000".into()))).unwrap();
    let mut doc = open("see https://|a.b now");
    red(&mut doc);
    assert_eq!(
        doc.text(),
        "see #text(fill: rgb(\"#ff0000\"))[https://a.b] now"
    );
}

#[test]
fn a_format_on_words_with_a_note_or_a_reference() {
    let big = look(Look::Size(Some(14.0)));
    check("[[See @tab and]] on", bold, "*See @tab and|* on");
    check("[[a#footnote[b] and]] on", bold, "*a#footnote[b] and|* on");
    check(
        "[[a $x + y$ b]] on",
        big,
        "#text(size: 14pt)[a $x + y$ b|] on",
    );
    check(
        "[[a #link(\"https://x.org\")[b] `c` d]] on",
        bold,
        "*a #link(\"https://x.org\")[b] `c` d|* on",
    );
    check("[[a \\\nb]] c", bold, "*a \\\nb|* c");
    // The name of a reference would take the sign.
    check("[[see @tab]] on", italic, "#emph[see @tab|] on");
    // Taken from a part, the rest keeps it.
    check("*[[See]] @tab and*", bold, "See| *@tab and*");
    // A note does not look like the words around it.
    let doc = open("#text(size: 14pt)[a#footnote[b|]]");
    assert_eq!(doc.size(), Some(11.0));
}

#[test]
fn a_format_on_tables_and_captions_selected_from_outside() {
    let table = |a: &str, b: &str| format!("#table(\n  columns: 2,\n  [{a}], [{b}],\n)");
    let all = |from: &str, to: &str| {
        let mut doc = Document::new(from);
        doc.select_all();
        doc.toggle(Style::Bold).unwrap();
        assert_eq!(doc.text(), to);
        assert!(doc.has_style(Style::Bold));
        doc.toggle(Style::Bold).unwrap();
        assert_eq!(doc.text(), from);
    };
    let text = |a, b, c, d| format!("{a}\n\n{}\n\n{d}", table(b, c));
    all(&text("a", "b", "c", "d"), &text("*a*", "*b*", "*c*", "*d*"));
    all(
        "a\n\n#figure(rect(), caption: [b])\n\nc",
        "*a*\n\n#figure(rect(), caption: [*b*])\n\n*c*",
    );
}

#[test]
fn a_look_changed_or_taken_off_leaves_no_other_inside() {
    let big = || look(Look::Size(Some(14.0)));
    let none = || look(Look::Size(None));
    check(
        "#text(size: 9pt)[*[[a]]*]",
        big(),
        "#text(size: 14pt)[*a|*]",
    );
    check("#text(size: 9pt)[*[[a]]*]", none(), "*a|*");
    check("#text(size: 9pt)[_*[[a]]*_ ] b", none(), "_*a|*_  b");
    check(
        "#text(size: 14pt)[a [[b] c]] d",
        big(),
        "#text(size: 14pt)[a b c|] d",
    );
    check("*a [[b* c]] d", bold, "*a b c|* d");
    check(
        "#text(size: 9pt)[a [[b]] c]",
        none(),
        "#text(size: 9pt)[a] b| #text(size: 9pt)[c]",
    );
}

#[test]
fn a_style_taken_off_around_another() {
    check(
        "a#underline[_[[b c]]_]",
        |d| _ = d.toggle(Style::Underline),
        "a#emph[b c|]",
    );
}

#[test]
fn a_size_for_what_is_typed_next() {
    let size = |s: Option<f64>| move |d: &mut Document| d.set_look(&Look::Size(s)).unwrap();
    // As bold does, at the start of a word too.
    check("|ab", size(Some(14.0)), "#text(size: 14pt)[|]ab");
    let small = |s: &str| format!("#text(size: 9pt)[{s}]");
    check(
        &small("ab|"),
        size(Some(14.0)),
        "#text(size: 9pt)[ab]#text(size: 14pt)[|]",
    );
    check(&small("|ab"), size(None), "|#text(size: 9pt)[ab]");
    check(
        &small("ab |cd"),
        size(None),
        "#text(size: 9pt)[ab ]|#text(size: 9pt)[cd]",
    );
    check(
        "#text(size: 9pt, fill: red)[ab|]",
        size(None),
        "#text(size: 9pt, fill: red)[ab]#text(fill: red)[|]",
    );
}

#[test]
fn the_size_of_a_selection() {
    let size = |from: &str| open(from).size();
    assert_eq!(size("a[[ #text(size: 14pt)[b]]] c"), Some(14.0));
    assert_eq!(size("[[a #text(size: 14pt)[b]]] c"), None);
    assert_eq!(size("= T\n\n[[a b]] c"), Some(11.0));
    assert_eq!(size("= [[T\n\na]] b c"), None);
}

#[test]
fn a_numbered_list_divided_goes_on() {
    let numbers = |d: &mut Document| d.toggle_list(ListKind::Numbered).unwrap();
    type Step<'a> = (&'a dyn Fn(&mut Document), &'a str);
    let steps = |from: &str, steps: &[Step]| {
        let mut doc = open(from);
        for (command, to) in steps {
            command(&mut doc);
            assert_eq!(show(&doc), *to, "from {from:?}");
        }
    };
    let list = "+ a\n+ b|\n+ c";
    steps(list, &[(&numbers, "+ a\n\nb|\n\n2. c"), (&numbers, list)]);
    let align = |a: Alignment| move |d: &mut Document| d.set_alignment(a).unwrap();
    steps(
        list,
        &[
            (
                &align(Alignment::Center),
                "+ a\n#align(center)[2. b|]\n3. c",
            ),
            (&align(Alignment::Left), list),
        ],
    );
    let two = |d: &mut Document| (enter(d), enter(d)).0;
    steps(
        list,
        &[
            (&two, "+ a\n+ b\n\n|\n+ c"),
            (&|d| typed("x")(d), "+ a\n+ b\n\nx|\n3. c"),
            (&backspace, "+ a\n+ b\n\n|\n+ c"),
        ],
    );
    // An inner list has numbers of its own.
    let inner = |d: &mut Document| d.change_level(true).unwrap();
    check(list, inner, "+ a\n  + b|\n+ c");
}

#[test]
fn numbers_written_one_by_one_stay_in_order() {
    let list = "1. a\n2. b|\n3. c";
    check(list, enter, "1. a\n2. b\n3. |\n4. c");
    check(list, |d| d.delete_block().unwrap(), "1. a\n2. |c");
    check(
        "1. a|\n2. b\n3. c",
        |d| d.delete_block().unwrap(),
        "1. |b\n2. c",
    );
    check(list, |d| d.move_block(false).unwrap(), "1. b|\n2. a\n3. c");
    check(
        list,
        |d| d.duplicate_block().unwrap(),
        "1. a\n2. b\n3. b|\n4. c",
    );
    check(
        list,
        |d| d.change_level(true).unwrap(),
        "1. a\n   1. b|\n2. c",
    );
    check("4. a|\n+ b", |d| d.move_block(true).unwrap(), "4. b\n+ a|");
    // Those that are not in order are left.
    check("1. a\n1. b|\n1. c", enter, "1. a\n1. b\n2. |\n1. c");
}

#[test]
fn rows_and_columns_of_the_selected_cells() {
    let change = |c: TableChange| move |d: &mut Document| d.change_table(c).unwrap();
    let table = |columns: usize, rows: &str| format!("#table(\n  columns: {columns},\n{rows}\n)");
    let three = "  [a], [b[[],\n  [c], [d]]],\n  [e], [f],";
    check(
        &table(2, three),
        change(TableChange::DeleteRow),
        &table(2, "  [e], [f|],"),
    );
    check(
        &table(2, three),
        change(TableChange::RowAbove),
        &table(
            2,
            "  [], [|],\n  [], [],\n  [a], [b],\n  [c], [d],\n  [e], [f],",
        ),
    );
    check(
        &table(2, three),
        change(TableChange::RowBelow),
        &table(
            2,
            "  [a], [b],\n  [c], [d],\n  [], [],\n  [], [|],\n  [e], [f],",
        ),
    );
    check(
        &table(3, "  [a[[], [b]]], [c],"),
        change(TableChange::DeleteColumn),
        &table(1, "  [c|],"),
    );
    check(
        &table(2, "  [a[[], [b]]],"),
        change(TableChange::DeleteColumn),
        "|",
    );
}

#[test]
fn the_first_row_of_a_tall_cell_goes_away() {
    let delete = |d: &mut Document| d.change_table(TableChange::DeleteRow).unwrap();
    let table = |rows: &str| format!("#table(\n  columns: 2,\n{rows}\n)");
    check(
        &table("  table.cell(rowspan: 2)[a], [b|],\n  [d],"),
        delete,
        &table("  [a], [d|],"),
    );
    check(
        &table("  [b|], table.cell(rowspan: 3, fill: red)[a],\n  [d],\n  [e],"),
        delete,
        &table("  [d|], table.cell(fill: red, rowspan: 2)[a],\n  [e],"),
    );
    // The last row leaves no empty line.
    check(
        &table("  [a], [b],\n  [c|], [d],"),
        delete,
        &table("  [a|], [b],"),
    );
}

#[test]
fn headings_and_lists_of_all_the_text_in_columns() {
    let all = |from: &str, command: &dyn Fn(&mut Document), to: &str| {
        let mut doc = Document::new(from);
        doc.select_all();
        command(&mut doc);
        assert_eq!(doc.text(), to);
        doc.undo();
        assert_eq!(doc.text(), from);
    };
    let title = |d: &mut Document| d.set_heading(1).unwrap();
    let items = |d: &mut Document| d.toggle_list(ListKind::Bulleted).unwrap();
    for (open, end) in [
        ("#columns(2)[", "]"),
        ("#quote(block: true)[", "]"),
        ("#columns(2)[", "]\n\nEnd"),
    ] {
        let (heading, item) = match end.len() {
            1 => (end.to_owned(), end.to_owned()),
            _ => ("]\n\n= End".to_owned(), "]\n\n- End".to_owned()),
        };
        let from = format!("{open}\n  One.\n\n  Two.\n{end}");
        let to = format!("{open}\n  = One.\n\n  = Two.\n{heading}");
        all(&from, &title, &to);
        let to = format!("{open}\n  - One.\n  - Two.\n{item}");
        all(&from, &items, &to);
    }
}

#[test]
fn a_selection_with_more_styles_has_none() {
    let doc = open("= [[T\n\na]]");
    assert_eq!((doc.shared_level(), doc.heading_level()), (None, 1));
    assert_eq!(open("= [[T\n\n= a]]").shared_level(), Some(1));
    assert_eq!(open("[[a\n\nb]]").shared_level(), Some(0));
    let doc = open("[[a\n\n#align(center)[b]]]");
    assert_eq!(doc.shared_alignment(), None);
    assert_eq!(open("[[a\n\nb]]").shared_alignment(), Some(Alignment::Left));
    assert_eq!(open("- [[a\n\nb]]").shared_list(), None);
    assert_eq!(open("- [[a\n- b]]").shared_list(), Some(ListKind::Bulleted));
    assert_eq!(open("a|").shared_list(), None);
}

#[test]
fn bold_over_words_of_another_size() {
    check(
        "[[a #text(size: 9pt)[b] c]] d",
        bold,
        "*a #text(size: 9pt)[b] c|* d",
    );
}

#[test]
fn letters_are_above_the_line_or_below_it() {
    let above = |d: &mut Document| d.toggle(Style::Superscript).unwrap();
    let below = |d: &mut Document| d.toggle(Style::Subscript).unwrap();
    check("a#super[[[b]]]", below, "a#sub[b|]");
    check("a#sub[b[[c]]]", above, "a#sub[b]#super[c|]");
    check("a#sub[[[b]]]", below, "ab|");
    let mut doc = open("a|");
    above(&mut doc);
    below(&mut doc);
    assert_eq!(show(&doc), "a#sub[|]");
}

#[test]
fn all_the_selected_links_are_removed() {
    let link = |s: &str| format!("#link(\"https://x.org\")[{s}]");
    check(
        &format!("- [[{}\n- a {}]] b", link("c"), link("d")),
        |d| d.remove_link().unwrap(),
        "- c\n- a d| b",
    );
}

#[test]
fn beside_columns_and_quotes_it_is_the_paragraph_next_to_the_caret() {
    let heading = |d: &mut Document| d.set_heading(2).unwrap();
    let list = |d: &mut Document| d.toggle_list(ListKind::Bulleted).unwrap();
    let text = "#columns(2)[\n  One\n\n  Two\n]";
    let last = |sign: &str| format!("#columns(2)[\n  One\n\n  {sign} Two\n]|");
    check(&format!("{text}|"), heading, &last("=="));
    check(&format!("{text}|"), list, &last("-"));
    let first = "|#quote(block: true)[== One\n\nTwo]";
    check("|#quote(block: true)[One\n\nTwo]", heading, first);
    assert_eq!(open(first).heading_level(), 2);
    assert_eq!(open(&last("==")).heading_level(), 2);
}

#[test]
fn backspace_right_after_enter_gives_the_words_back() {
    for text in [
        "one| two",
        "= one| two",
        "*one| two*",
        "#text(size: 14pt)[one| two] three",
        "#text(size: 14pt)[*one| two*] three",
        "one |two",
        "a\n\none| two\n\nb",
    ] {
        let twice = |d: &mut Document| {
            d.enter().unwrap();
            d.backspace().unwrap();
        };
        check(text, twice, text);
        let twice = |d: &mut Document| {
            d.line_break().unwrap();
            d.backspace().unwrap();
        };
        check(text, twice, text);
    }
}

#[test]
fn clearing_a_part_of_a_word_keeps_it_selected() {
    let mut doc = open("_w[[F]]irst_");
    doc.set_size(20.0).unwrap();
    doc.clear_styles().unwrap();
    assert_eq!(doc.text(), "#emph[w]F#emph[irst]");
    assert_eq!(&doc.text()[doc.selection().unwrap()], "F");
}

#[test]
fn more_formats_together() {
    let small = |d: &mut Document| {
        d.set_size(11.0).unwrap();
        d.insert("b").unwrap();
    };
    check(
        "#text(size: 14pt, fill: red)[a|]",
        small,
        "#text(size: 14pt, fill: red)[a]#text(fill: red)[b|]",
    );
    let empty = |d: &mut Document| {
        d.enter().unwrap();
        d.enter().unwrap();
        d.insert("b").unwrap();
    };
    let big = |words: &str| format!("#text(size: 14pt)[{words}]");
    check(
        &big("*a|*"),
        empty,
        &format!("{}\n\n~\n\n{}", big("*a*"), big("*b|*")),
    );
    let away = |d: &mut Document| {
        d.enter().unwrap();
        d.move_by(false, false);
    };
    check(&big("*a|*"), away, &format!("{}\n\n", big("*a|*")));
}

#[test]
fn words_next_to_a_format_with_a_command() {
    let left = |d: &mut Document| d.move_word(false, false);
    let link = "a #link(\"http://x.org\")[si|te] b";
    let start = "a |#link(\"http://x.org\")[site] b";
    check(link, left, start);
    let word = |d: &mut Document| d.delete_word(false).unwrap();
    check("a #text(red)[site|] b", word, "a | b");
    let right = |d: &mut Document| d.move_word(true, false);
    check("a| #text(red)[b c] d", right, "a #text(red)[b| c] d");
}

#[test]
fn delete_before_a_quote_and_at_the_end_of_the_columns() {
    let quote = |words: &str| format!("#quote(block: true)[{words}]");
    check(&format!("a|\n\n{}\n\nd", quote("b")), delete, "a|b\n\nd");
    check(
        &format!("a|\n\n{}\n\nd", quote("b\n\nc")),
        delete,
        &format!("a|b\n\n{}\n\nd", quote("c")),
    );
    check("#columns(2)[a|]\n\nb", delete, "#columns(2)[a]\n\n|b");
    let title = "#place(top, scope: \"parent\", float: true)[= A";
    check(
        &format!("{title}|]\n\nb"),
        delete,
        &format!("{title}]\n\n|b"),
    );
}

#[test]
fn the_alignment_of_a_placed_title() {
    let title = "#place(top + center, scope: \"parent\", float: true)[= T|]";
    let doc = open(title);
    assert_eq!(doc.alignment(), Alignment::Center);
    check(
        title,
        |d| d.set_alignment(Alignment::Left).unwrap(),
        "#place(top, scope: \"parent\", float: true)[= T|]",
    );
    // It is only as wide as its words: a command inside would not be seen.
    let place = |at: &str, words: &str| {
        format!("#place({at}, scope: \"parent\", float: true)[{words}]\n\nb")
    };
    let center = |d: &mut Document| d.set_alignment(Alignment::Center).unwrap();
    let across = |d: &mut Document| d.set_columns(ACROSS).unwrap();
    check(&place("top", "T|"), center, &place("top + center", "T|"));
    check(
        "#align(center)[T|]\n\nb",
        across,
        &place("top + center", "T|"),
    );
    check(
        "#align(center)[[[T\n\nS]]]\n\nb",
        across,
        &place("top + center", "T\n\nS|"),
    );
    // One of two has its own, both of them the one of the command.
    let one = place("top", "T\n\n#align(center)[S|]");
    check(&place("top", "T\n\nS|"), center, &one);
    for words in ["T", "T\n\nS"] {
        let mut doc = Document::new(&place("top", words));
        let start = doc.text().find('T').unwrap();
        doc.set_caret(start, false);
        doc.set_caret(start + words.len(), true);
        doc.set_alignment(Alignment::Center).unwrap();
        assert_eq!(doc.text(), place("top + center", words));
        assert_eq!(doc.alignment(), Alignment::Center, "{words}");
        doc.set_alignment(Alignment::Left).unwrap();
        assert_eq!(doc.text(), place("top", words));
    }
}

#[test]
fn a_title_goes_out_of_the_columns() {
    let across = |d: &mut Document| d.set_columns(ACROSS).unwrap();
    let title = "#place(top, scope: \"parent\", float: true)[T|]";
    let after = format!("{title}\n\n#columns(2)[a\n\nb]\n\nc");
    check("#columns(2)[T|\n\na\n\nb]\n\nc", across, &after);
    check("#columns(2)[a\n\nT|\n\nb]\n\nc", across, &after);
    check("#columns(2)[a\n\nb\n\nT|]\n\nc", across, &after);
    check(
        "#columns(2)[#align(center)[T|]\n\na\n\nb]\n\nc",
        across,
        &after.replace("top", "top + center"),
    );
}

#[test]
fn the_edges_of_columns_and_quotes() {
    let columns = |words: &str| format!("#columns(2)[{words}]");
    let (left, right) = ("one|\n\n#colbreak()\n\ntwo", "one\n\n#colbreak()\n\n|two");
    check(&columns(left), delete, &columns("one|\n\ntwo"));
    let back = |d: &mut Document| d.backspace().unwrap();
    check(&columns(right), back, &columns("one\n\n|two"));
    for text in [columns("one|"), "a\n\n#quote(block: true)[b|]".to_owned()] {
        let mut doc = open(&text);
        assert_eq!(doc.delete_forward(), Err(Refusal::Nothing));
        assert_eq!((show(&doc), doc.selection()), (text, None));
    }
}

#[test]
fn a_quote_is_not_left_empty_by_a_selection_that_goes_out_of_it() {
    let delete = |from: &str, to: &str| {
        let mut doc = open(from);
        let original = doc.text().to_owned();
        doc.delete_forward().unwrap();
        assert_eq!(show(&doc), to, "from {from:?}");
        doc.undo();
        assert_eq!(doc.text(), original);
    };
    let quote = "Before\n\n#quote(block: true)[\n  [[One.\n]\n\nAf]]ter";
    delete(quote, "Before\n\n|ter");
    delete(&quote.replace("Af]]ter", "]]After"), "Before\n\n|After");
    // What stays in it is as it was, and the rest is under it.
    delete(
        "#quote(block: true)[\n  One.\n\n  [[Two.\n\n  Three.\n]\n\nAf]]ter",
        "#quote(block: true)[\n  One.\n]\n\n|ter",
    );
    // From the middle of a paragraph the words join it.
    delete(
        "#quote(block: true)[\n  Sa[[id so.\n]\n\nAf]]ter *b*.\n\nEnd",
        "#quote(block: true)[\n  Sa|ter *b*.\n]\n\nEnd",
    );
    let across = "#place(top, scope: \"parent\", float: true)";
    delete(
        &format!("{across}[One [[]\n\nAf]]ter"),
        &format!("{across}[One |ter]"),
    );
    delete("#columns(2)[\n  [[One.\n]\n\nAf]]ter", "|ter");
}

#[test]
fn an_item_goes_up_level_by_level_with_the_ones_inside() {
    // An empty one leaves the list, and those inside it stay items.
    check(
        "- a\n- |\n  - b\n    - deep\n  - c\n\nEnd",
        enter,
        "- a\n\n|\n- b\n  - deep\n- c\n\nEnd",
    );
    check(
        "- a\n  - |\n    - c\n\nEnd",
        enter,
        "- a\n- |\n  - c\n\nEnd",
    );
    check("- a\n  - |b\n  - c", backspace, "- a\n- |b\n  - c");
    check("- a\n  + |b", backspace, "- a\n- |b");
    check("- a\n- |b", backspace, "- a\n\n|b");
}

#[test]
fn a_table_in_a_list_leaves_no_blank_lines() {
    for (from, to) in [
        (
            "- a|\n- b",
            "- a\n\n#table(\n  columns: (1fr, 1fr),\n  [|], [],\n  [], [],\n)\n\n- b",
        ),
        ("- a\n  - in|\n  - on", "- a\n  - in\n  - on\n\n#table("),
        (
            "- |\n- b",
            "#table(\n  columns: (1fr, 1fr),\n  [|], [],\n  [], [],\n)\n\n- b",
        ),
    ] {
        let mut doc = open(from);
        doc.insert_table(2, 2, false, None).unwrap();
        assert!(show(&doc).starts_with(to), "{:?}", show(&doc));
    }
}

#[test]
fn a_new_paragraph_starts_where_the_others_of_its_block_do() {
    let on = |d: &mut Document| {
        enter(d);
        typed("x")(d)
    };
    for command in [
        "place(top)",
        "align(right)",
        "block(inset: 8pt)",
        "columns(2)",
    ] {
        let marked = |body: &str| format!("#{command}[\n{body}\n]");
        check(&marked("  One|"), on, &marked("  One\n\n  x|"));
        check(
            &marked("  One|\n\n  Two"),
            on,
            &marked("  One\n\n  x|\n\n  Two"),
        );
        check(&marked("  O|ne"), enter, &marked("  O\n\n  |ne"));
        check(&marked("  O *n|e*"), enter, &marked("  O *n*\n\n  *|e*"));
        // Nothing is left on the line if nothing is written.
        check(&marked("  One|"), enter, &marked("  One\n\n|"));
    }
    check("#align(right)[One|]", on, "#align(right)[One\n\nx|]");
    let par = "#align(right)[\n  #par(justify: true)[O|ne]\n]";
    let two = "#align(right)[\n  #par(justify: true)[O]\n\n  #par(justify: true)[|ne]\n]";
    check(par, enter, two);
    let back = |d: &mut Document| {
        enter(d);
        backspace(d)
    };
    check(par, back, par);
    let out = |d: &mut Document| {
        enter(d);
        on(d)
    };
    check(
        "#align(center)[\n  - One|\n]",
        out,
        "#align(center)[\n  - One\n\n  x|\n]",
    );
}

#[test]
fn right_stays_at_the_end_of_columns_that_end_the_text() {
    for text in [
        "#columns(2)[\n  One|\n]\n",
        "#columns(2)[One\n\n#table(\n  [a],\n)|]",
    ] {
        check(text, right, text);
    }
    let from = "#columns(2)[\n  One|\n]\n\nTwo";
    check(from, right, "#columns(2)[\n  One\n]\n\n|Two");
}

#[test]
fn a_label_stays_with_its_words() {
    // Enter before it, and a table there, leave it to the words above.
    check("Words| <one>", enter, "Words <one>\n\n|");
    check("- Words| <one>\n- b", enter, "- Words <one>\n- |\n- b");
    check(
        "#par(justify: true)[Words| <one>]\n\nEnd",
        enter,
        "#par(justify: true)[Words <one>]\n\n#par(justify: true)[|]\n\nEnd",
    );
    let mut doc = open("+ #par(justify: true)[Words| <one>]\n\nEnd");
    doc.insert_table(1, 1, false, None).unwrap();
    assert_eq!(
        doc.text(),
        "+ #par(justify: true)[Words <one>]\n+ #table(\n  columns: (1fr,),\n  [],\n)\n\nEnd"
    );
    // On a line of its own it is still of the paragraph above.
    check(
        "#align(right)[Words|\n\n<one>]\n\nEnd",
        |d| d.set_alignment(Alignment::Left).unwrap(),
        "Words|\n\n<one>\n\nEnd",
    );
    check(
        "#align(right)[Words|\n\n<one>\n\nMore]",
        |d| d.set_alignment(Alignment::Left).unwrap(),
        "Words|\n\n<one>\n\n#align(right)[More]",
    );
    // A heading ends at its label: the words after it would be out.
    check(
        "`a `<one>#link(\"https://x.org\")[site|]\n\nEnd",
        |d| d.set_heading(1).unwrap(),
        "= `a `#link(\"https://x.org\")[site|]<one>\n\nEnd",
    );
}

#[test]
fn a_reference_leaves_the_caret_after_it() {
    let mut doc = open("= #strong[T• a]\n\nSee | now");
    let place = doc.places()[0].clone();
    doc.insert_reference(&place).unwrap();
    assert!(
        doc.text()[..doc.caret()].ends_with("See #link(<t-a>)[T• a]"),
        "{}",
        show(&doc)
    );
}

#[test]
fn justified_lines_of_all_the_text_go_back_to_the_left() {
    // Also with a list, a table or a box, which do not take the command around them.
    for text in [
        "First.\n\n- one\n- two\n\nEnd.",
        "First.\n\n#table([a])\n\nEnd.",
        "First.\n\n#note[\n  Inside.\n\n  - one\n]\n\nEnd.",
    ] {
        let mut doc = Document::new(text);
        doc.select_all();
        doc.set_alignment(Alignment::Justified).unwrap();
        assert!(doc.text().starts_with("#par(justify: true)[First.]"));
        doc.set_alignment(Alignment::Left).unwrap();
        assert_eq!(doc.text(), text);
    }
    let mut doc = Document::new("First.\n\n- one\n- two");
    doc.select_all();
    doc.set_alignment(Alignment::Justified).unwrap();
    assert_eq!(doc.shared_alignment(), Some(Alignment::Justified));
}

#[test]
fn the_arrows_pass_the_break_at_the_end_of_a_term() {
    check("/ Term \\ |: words", right, "/ Term \\ : w|ords");
    check("/ Term \\ : |words", left, "/ Term |\\ : words");
    check("/ Term|: words", right, "/ Term: |words");
}

#[test]
fn the_arrows_pass_the_label_of_a_paragraph() {
    check("Words <one>|", left, "Word|s <one>");
    check("Words <one>\n\n|Next", left, "Words| <one>\n\nNext");
    check("Words| <one>\n\nNext", right, "Words <one>\n\n|Next");
    check("- Words| <one>\n- Next", right, "- Words <one>\n- |Next");
}

#[test]
fn no_note_at_the_end_of_a_selection_in_a_title_across() {
    let title = "One\n\n#place(top, scope: \"parent\", float: true)[Title]\n\nEnd";
    let mut doc = Document::new(title);
    doc.set_caret(title.find("itle").unwrap(), false);
    doc.set_caret(1, true);
    assert_eq!(doc.footnote(), Err(Refusal::NoNotes));
    assert_eq!(doc.text(), title);
}

#[test]
fn what_is_typed_over_the_word_after_a_hard_space() {
    // It closed the program at the end of the text.
    check("a\n\n~[[last]]", typed("new"), "a\n\nnew|");
    check("a\n\n~[[last]]\n\nb", typed("new"), "a\n\nnew|\n\nb");
    check("a\n\n~[[last]]", typed("/ k: v"), "a\n\n\\/ k: v|");
}

#[test]
fn bold_around_a_function_with_bold_words_in_it() {
    let mut doc = open("[[#strong[a *b* c]d]] e");
    doc.toggle(Style::Bold).unwrap();
    assert_eq!(doc.text(), "*a b cd* e");
    assert!(doc.has_style(Style::Bold));
}

#[test]
fn a_box_among_words_is_not_justified() {
    let justify = |d: &mut Document| d.set_alignment(Alignment::Justified).unwrap();
    // Typst would leave it out of the page.
    let mut doc = open("[[a#x[b\n\n- c]\n\nd]]");
    justify(&mut doc);
    assert_eq!(doc.text(), "a#x[b\n\n- c]\n\n#par(justify: true)[d]");
    let mut doc = open("a #link(\"x\")[b\n\n- c] d|");
    assert_eq!(doc.set_alignment(Alignment::Justified), Err(Refusal::Title));
    let define = |body: &str| format!("#let x(body) = {body}\n\na #x[b] c|");
    let mut doc = open(&define("block(body)"));
    assert_eq!(doc.set_alignment(Alignment::Justified), Err(Refusal::Title));
    let mut doc = open(&define("strong(body)"));
    justify(&mut doc);
    assert!(doc.text().ends_with("#par(justify: true)[a #x[b] c]"));
}

#[test]
fn what_is_typed_before_a_comment_goes_after_it() {
    check(
        "a\n\n|// x\nb",
        typed("http://c.d "),
        "a\n\n// x\nhttp://c.d |b",
    );
}

#[test]
fn the_arrows_beside_a_table_with_words_on_its_line() {
    check("#table([a])| bc", right, "#table([a]) b|c");
    check("a\n\n#line()|\n\nbc", right, "a\n\n#line()\n\nb|c");
    check("$ x $| bc", right, "$ x $ b|c");
    check("#table([a]) |bc", left, "#table([a|]) bc");
    check("a\n\n$ x $ |bc", left, "a\n\n|$ x $ bc");
}

#[test]
fn a_reference_is_one_word() {
    let mut doc = open("a @t|ab b");
    doc.select_word();
    assert_eq!(doc.selection(), Some(2..6));
}

#[test]
fn a_deletion_ends_in_a_quote_or_a_title_across_the_page() {
    let place = |words: &str| format!("#place(top, scope: \"parent\", float: true)[{words}]");
    let from = format!("a[[b\n\n{}\n\ne", place("= c]]d"));
    check(&from, delete, "a|d\n\ne");
    let from = format!("a[[b\n\n{}\n\ne", place("= c]]d\n\nf"));
    check(&from, delete, &format!("a|d\n\n{}\n\ne", place("f")));
    let from = format!("{}\n\n{}\n\ne", place("a[[b"), place("= c]]d"));
    check(&from, delete, &format!("{}\n\ne", place("a|d")));
    check("a[[b\n\n#quote(block: true)[c]]d]", delete, "a|d");
}

#[test]
fn the_label_of_emptied_words_keeps_something_to_be_of() {
    let leave = |d: &mut Document| d.set_caret(0, false);
    let color = |d: &mut Document| d.set_look(&Look::Color(Some("#ff0000".into()))).unwrap();
    check(
        "a\n\n- [[b]] <x>\n\n@x",
        |d| {
            delete(d);
            color(d);
            leave(d)
        },
        "|a\n\n- ~ <x>\n\n@x",
    );
    check(
        "a\n\n= b| <x>\n\n@x",
        |d| {
            backspace(d);
            leave(d)
        },
        "|a\n\n= ~ <x>\n\n@x",
    );
    // What is written there takes its place.
    check("- |~ <x>\n\n@x", typed("w"), "- w| <x>\n\n@x");
    check("- |~ <x>\n\na", delete, "- ~ <x>\n\n|a");
}

#[test]
fn delete_at_the_end_of_a_box_or_before_a_comment() {
    let note = "#let note(body) = block(body)\n\n#note[\n  a\n\n  - b|\n]\n\nc";
    let to = "#let note(body) = block(body)\n\n#note[\n  a\n\n  - b\n]\n\n|c";
    check(note, delete, to);
    check("#block[a|]\n\nb", delete, "#block[a]\n\n|b");
    check("a|\n// x\nb", delete, "a\n// x\n|b");
    check("#block[a]|\n\n// x\nb", delete, "#block[a]\n\n// x\n|b");
    // The words under a quote join it, also after bold ones; a rectangle does not.
    let quote = |words: &str| format!("#quote(block: true)[{words}]");
    let from = format!("{}\n\nc", quote("a *b|*"));
    check(&from, delete, &quote("a #strong[b|]c"));
    let mut doc = open(&format!("{}\n\n#rect()", quote("a|")));
    delete(&mut doc);
    assert_eq!(doc.selection().map(|r| &doc.text()[r]), Some("#rect()"));
    // The label of a title is not on the page.
    let from = "#columns(2)[= A #link(<x>)[b]| <x>]\n\nc";
    check(from, delete, "#columns(2)[= A #link(<x>)[b] <x>]\n\n|c");
}

#[test]
fn a_table_moves_from_an_empty_cell_too() {
    let up = |d: &mut Document| d.move_block(false).unwrap();
    let down = |d: &mut Document| d.move_block(true).unwrap();
    check(
        "a\n\n#table([b], [|])\n\nc",
        up,
        "#table([b], [|])\n\na\n\nc",
    );
    check(
        "a\n\n#table([b], [|])\n\nc",
        down,
        "a\n\nc\n\n#table([b], [|])",
    );
    // An empty document has nothing to move.
    assert!(open("|").move_block(true).is_err());
}

#[test]
fn the_end_of_an_article_is_in_its_columns() {
    let end = |d: &mut Document| d.move_to_edge(true, false);
    check(
        "|a\n\n#columns(2)[b\n\nc]\n",
        end,
        "a\n\n#columns(2)[b\n\nc|]\n",
    );
    check("|#columns(2)[b\n\n]", end, "#columns(2)[b\n\n|]");
    check("|#columns(2)[\n  b\n]", end, "#columns(2)[\n  b|\n]");
    check(
        "|#columns(2)[#table([b])]",
        |d| {
            d.move_to_edge(true, false);
            typed("c")(d)
        },
        "#columns(2)[#table([b])\n\nc|]",
    );
    // Not when something comes after them.
    check("|#columns(2)[b]\n\nc", end, "#columns(2)[b]\n\nc|");
}

#[test]
fn a_paragraph_that_goes_through_a_list_leaves_it_as_it_was() {
    let up = |d: &mut Document| d.move_block(false).unwrap();
    let down = |d: &mut Document| d.move_block(true).unwrap();
    let list = "- a\n- b\n- c";
    let thrice = |go: fn(&mut Document)| move |d: &mut Document| (0..3).for_each(|_| go(d));
    check(
        &format!("{list}\n\nP|"),
        thrice(up),
        &format!("P|\n\n{list}"),
    );
    check(
        &format!("P|\n\n{list}"),
        thrice(down),
        &format!("{list}\n\nP|"),
    );
    // Unless its items are far from each other.
    let wide = "- a\n\n- b\n\n- c";
    check(
        &format!("{wide}\n\nP|"),
        thrice(up),
        &format!("P|\n\n{wide}"),
    );
    check(
        &format!("P|\n\n{wide}"),
        thrice(down),
        &format!("{wide}\n\nP|"),
    );
}

#[test]
fn the_alignment_of_more_cells_is_theirs() {
    // From the cell with `one` to the one with `two`.
    let of = |text: &str| {
        let mut d = Document::new(text);
        d.set_caret(text.find("one").unwrap(), false);
        d.set_caret(text.find("two").unwrap() + 3, true);
        d.shared_alignment()
    };
    let center = Some(Alignment::Center);
    assert_eq!(
        of("#figure(table(columns: 2, [one], [two], [], []))"),
        center
    );
    assert_eq!(
        of("#table(columns: 2, [one], [two])"),
        Some(Alignment::Left)
    );
    let ends = "#table(columns: 2, align: (left, right), [one], [two])";
    assert_eq!(of(ends), None);
    let column = "#table(columns: 2, align: (left, right), [a], [one], [], [two])";
    assert_eq!(of(column), Some(Alignment::Right));
    let own = "#table(columns: 1, [#align(right)[one]], [#align(right)[two]])";
    assert_eq!(of(own), Some(Alignment::Right));
}
