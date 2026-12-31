//! Projects of more files, on an invented book.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use scrptor::engine::{Engine, Layout, Reached, render};
use scrptor::map::{Hit, Spot};
use scrptor::model::Document;
use scrptor::project::{Change, Project, Trouble, find_books, find_mains, from_disk};
use scrptor::quick::{Base, Quick};
use scrptor::references::PlaceKind;
use scrptor::search::Query;

const MAIN: &str = r#"#set page(width: 300pt, height: 400pt, margin: 40pt, header: [An invented book])
#set text(lang: "en", size: 10pt)
#set par(justify: true)
#set heading(numbering: "1.1")
#show heading.where(level: 1): it => { pagebreak(weak: true); it }

#include "cover.typ"

#outline()

#include "chapters/one.typ"
#include "chapters/two.typ"
#include "chapters/three.typ"
#include "chapters/four.typ"

#pagebreak()

#include "chapters/five.typ"
#include "chapters/six.typ"

#bibliography(("books/rivers.bib", "books/roads.bib"))
"#;

const ONE: &str = "= The river <river>\n\nThe water goes down from the hills and nobody has ever counted the stones that it carries along. #footnote[They are many, and all of them are round.] Whoever looks at it in the evening sees another river @miller.\n\n== The bank\n\nThere are willows, and a path that is under water in spring.\n";
const TWO: &str = "= The mill\n\nThe wheel turns with the water of the river, described in @river, and it stops only when it freezes.\n\nThe flour goes to the village on a cart, twice a week.\n";
const FOUR: &str = "= The road\n\nBefore the bridge there is only dust.\n\n#include \"four/stones.typ\"\n\nAfter the bridge the road climbs @carter.\n";
const STONES: &str = "Here the stones are flat and wide.\n";
const FIVE: &str =
    "#set text(size: 14pt)\n\n= The hill\n\nFrom the top one sees the river of @river.\n";
const SIX: &str = "= The end\n\nEverything goes back to where it was.\n";

const FILES: [(&str, &str); 11] = [
    ("main.typ", MAIN),
    ("cover.typ", "#align(center)[*A cover*]\n\n#pagebreak()\n"),
    ("chapters/one.typ", ONE),
    ("chapters/two.typ", TWO),
    ("chapters/three.typ", ""),
    ("chapters/four.typ", FOUR),
    ("chapters/four/stones.typ", STONES),
    ("chapters/five.typ", FIVE),
    ("chapters/six.typ", SIX),
    (
        "books/rivers.bib",
        "@book{miller, author = {Someone, Invented}, title = {Rivers}, year = {1901}, publisher = {None}}\n",
    ),
    (
        "books/roads.bib",
        "@book{carter, author = {Other, Invented}, title = {Roads}, year = {1902}, publisher = {None}}\n",
    ),
];

/// The files of a book, deleted at the end.
struct Book(PathBuf);

impl Book {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("scrptor-book-{name}-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        let book = Self(path);
        for (file, text) in FILES {
            book.write(file, text);
        }
        book
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.path(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }

    /// With a file being written.
    fn engine(&self, active: &str) -> Engine {
        let mut engine = Engine::new(Some(&self.path("main.typ")));
        assert!(engine.set_active(&self.path(active)));
        engine
    }

    fn lay_out(&self, active: &str, text: &str) -> Layout {
        let mut engine = self.engine(active);
        engine.layout_text(text, Vec::new()).unwrap()
    }

    fn project(&self) -> Project {
        Project::read(&self.path("main.typ"), &from_disk)
    }

    fn name(&self, path: &Path) -> String {
        path.strip_prefix(&self.0).unwrap().display().to_string()
    }
}

impl Drop for Book {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn spot(layout: &Layout, text: &str, words: &str) -> Spot {
    let at = text.find(words).unwrap();
    layout.map.locate(text, at, None).expect("on the page")
}

fn hashes(layout: &Layout) -> Vec<u128> {
    let pages = layout.document.pages().iter();
    pages.map(typst::utils::hash128).collect()
}

/// What can be edited on the pages, in the order of the page and without what is there twice.
fn editable(layout: &Layout, text: &str) -> String {
    let pages = 0..layout.document.pages().len();
    let cells = pages.flat_map(|page| layout.map.cells(page));
    let cells = cells.filter(|c| c.editable && !c.copy && !c.aside);
    cells.map(|c| &text[c.range.clone()]).collect()
}

fn applied(text: &str, change: &Change) -> String {
    let mut new = text.to_owned();
    new.replace_range(change.range.clone(), &change.text);
    new
}

#[test]
fn a_chapter_is_written_in_the_book() {
    let book = Book::new("chapter");
    let whole = book.lay_out("main.typ", MAIN);
    let layout = book.lay_out("chapters/two.typ", TWO);
    assert_eq!(hashes(&whole), hashes(&layout));
    assert_eq!(layout.active(), book.path("chapters/two.typ"));
    let written = editable(&layout, TWO);
    assert!(written.starts_with("The mill"), "{written}");
    assert!(written.contains("twice a week."), "{written}");
    assert!(!written.contains("willows"), "{written}");
    // The heading is in the table of contents too: its place is the other one.
    let page = spot(&layout, TWO, "The mill").page;
    assert_eq!(page, spot(&layout, TWO, "wheel").page);

    // What is written goes there, with a stand-in after a space.
    let mut doc = Document::new(TWO);
    doc.set_caret(TWO.trim_end().len(), false);
    doc.insert(" ").unwrap();
    let mut engine = book.engine("chapters/two.typ");
    let layout = engine.layout(&doc).unwrap();
    let caret = layout.map.locate(doc.text(), doc.caret(), None).unwrap();
    assert_eq!(caret.page, page);
    // An empty chapter has a place for the caret too.
    engine.set_active(&book.path("chapters/three.typ"));
    let empty = Document::new("");
    let layout = engine.layout(&empty).unwrap();
    assert!(layout.map.locate("", 0, None).is_some());
}

#[test]
fn another_file_gets_its_map_without_a_new_layout() {
    let book = Book::new("maps");
    let layout = book.lay_out("chapters/one.typ", ONE);
    for (file, text) in &FILES[..9] {
        let path = book.path(file);
        let other = layout.for_file(&path).unwrap();
        assert_eq!(other.active(), path);
        let real = book.lay_out(file, text);
        for page in 0..real.document.pages().len() {
            assert_eq!(other.map.cells(page), real.map.cells(page), "{file} {page}");
        }
    }
    assert!(layout.for_file(&book.path("books/rivers.bib")).is_none());

    // Back to the first one, stand-ins included.
    let mut engine = book.engine("chapters/two.typ");
    let mut doc = Document::new(TWO);
    doc.set_caret(TWO.find("\n\nThe flour").unwrap(), false);
    doc.insert(" ").unwrap();
    let layout = engine.layout(&doc).unwrap();
    let there = layout.for_file(&book.path("chapters/one.typ")).unwrap();
    let back = there.for_file(&book.path("chapters/two.typ")).unwrap();
    let place = spot(&back, doc.text(), "flour");
    let (file, hit) = there
        .hit(
            ONE,
            place.page,
            place.x + 0.5,
            (place.top + place.bottom) / 2.0,
        )
        .unwrap();
    assert_eq!(file, book.path("chapters/two.typ"));
    assert_eq!(hit, Hit::Text(doc.text().find("flour").unwrap()));
}

#[test]
fn a_click_can_be_on_another_file() {
    let book = Book::new("click");
    let layout = book.lay_out("chapters/one.typ", ONE);
    let two = layout.for_file(&book.path("chapters/two.typ")).unwrap();
    let place = spot(&two, TWO, "wheel");
    let middle = (place.top + place.bottom) / 2.0;
    let click = |x, y| {
        let (file, hit) = layout.hit(ONE, place.page, x, y).unwrap();
        (book.name(&file), hit)
    };
    let wheel = TWO.find("wheel").unwrap();
    let two = "chapters/two.typ".to_owned();
    assert_eq!(
        click(place.x + 0.5, middle),
        (two.clone(), Hit::Text(wheel))
    );
    // Beside the text and between two lines too.
    let start = TWO.find("The wheel").unwrap();
    assert_eq!(click(5.0, middle), (two.clone(), Hit::Text(start)));
    assert_eq!(click(5.0, 390.0).0, two);
    // The active file is itself.
    let own = spot(&layout, ONE, "willows");
    let hit = layout.hit(ONE, own.page, own.x + 0.5, own.top + 3.0);
    let willows = ONE.find("willows").unwrap();
    assert_eq!(
        hit,
        Some((book.path("chapters/one.typ"), Hit::Text(willows)))
    );
    // The header is in the main file.
    let (file, hit) = layout.hit(ONE, own.page, 60.0, 26.0).unwrap();
    assert_eq!(book.name(&file), "main.typ");
    let Hit::Text(at) = hit else {
        panic!("{hit:?}");
    };
    let header = MAIN.find("An invented book").unwrap();
    assert!((header..header + 16).contains(&at));
}

#[test]
fn a_selection_stops_at_the_edge_of_its_file() {
    let book = Book::new("edge");
    let (one, two) = (book.path("chapters/one.typ"), book.path("chapters/two.typ"));
    let layout = book.lay_out("chapters/one.typ", ONE);
    let other = layout.for_file(&two).unwrap();
    let reached = |from: &scrptor::engine::Layout, text: &str, to: Spot| {
        let point = (to.x + 0.5, (to.top + to.bottom) / 2.0);
        from.map.reached(text, to.page, point, |_| true)
    };
    // The end of the chapter, on whatever word of the next one the pointer is.
    let end = ONE.trim_end().len();
    let to = spot(&other, TWO, "wheel");
    assert_eq!(reached(&layout, ONE, to), Some(end..end));
    // Back from the second chapter its start.
    let start = TWO.find("= ").unwrap() + 2;
    let to = spot(&layout.for_file(&one).unwrap(), ONE, "willows");
    assert_eq!(reached(&other, TWO, to), Some(start..start));
}

#[test]
fn the_arrows_go_from_a_chapter_to_the_next() {
    let book = Book::new("arrows");
    let mut layout = book.lay_out("cover.typ", FILES[1].1);
    let text = |file: &str| FILES.iter().find(|(name, _)| *name == file).unwrap().1;
    let mut file = "cover.typ".to_owned();
    let mut at = spot(&layout, text(&file), "A cover");
    let expected = [
        "cover.typ",
        "chapters/one.typ",
        "chapters/two.typ",
        "chapters/four.typ",
        "chapters/four/stones.typ",
        "chapters/four.typ",
        "chapters/five.typ",
        "chapters/six.typ",
    ];
    let walk = |layout: &mut Layout, file: &mut String, at: &mut Spot, down: bool, x: f32| {
        let mut visited = vec![file.clone()];
        for _ in 0..200 {
            match layout.step(text(file), *at, x, down) {
                None => return visited,
                Some(Reached::Here(_, spot)) => *at = spot,
                Some(Reached::Elsewhere(path, offset, spot)) => {
                    *layout = layout.for_file(&path).unwrap();
                    *file = book.name(&path);
                    *at = spot;
                    let there = layout.map.locate(text(file), offset, Some(spot));
                    assert_eq!(there, Some(spot));
                    visited.push(file.clone());
                }
            }
        }
        panic!("it never ends: {visited:?}");
    };
    let down = walk(&mut layout, &mut file, &mut at, true, 60.0);
    assert_eq!(down, expected);
    let mut up = walk(&mut layout, &mut file, &mut at, false, 60.0);
    up.reverse();
    assert_eq!(up, expected);

    // The arrow to the right, at the end of a chapter.
    let one = layout.for_file(&book.path("chapters/one.typ")).unwrap();
    let end = one.map.locate(ONE, ONE.trim_end().len(), None).unwrap();
    // After the note at the foot of the page there is nothing more of it.
    let next = one.steps(ONE, end, -1.0e5, true, |_| false).unwrap();
    let Reached::Elsewhere(path, 2, _) = next else {
        panic!("{next:?}");
    };
    assert_eq!(book.name(&path), "chapters/two.typ");
    // The text of the main file does not jump over what it includes.
    let main = "Before the river.\n\n#include \"chapters/six.typ\"\n\nAfter it.";
    let layout = book.lay_out("main.typ", main);
    let from = spot(&layout, main, "Before");
    let next = layout.step(main, from, from.x, true).unwrap();
    assert!(matches!(next, Reached::Elsewhere(_, 2, _)), "{next:?}");
}

#[test]
fn files_open_in_the_editor_win_over_the_disk() {
    let book = Book::new("overlay");
    let mut engine = book.engine("chapters/one.typ");
    let shown = |engine: &mut Engine, active: &str, text: &str, of: &str, its: &str| {
        engine.set_active(&book.path(active));
        let layout = engine.layout_text(text, Vec::new()).unwrap();
        editable(&layout.for_file(&book.path(of)).unwrap(), its)
    };
    let new = TWO.replace("The flour", "Another flour");
    let with = |engine: &mut Engine, its: &str| {
        shown(engine, "chapters/one.typ", ONE, "chapters/two.typ", its).contains("Another flour")
    };
    assert!(!with(&mut engine, TWO));
    engine.set_file(&book.path("chapters/two.typ"), Some(&new));
    assert!(with(&mut engine, &new));
    engine.set_file(&book.path("chapters/two.typ"), None);
    assert!(!with(&mut engine, TWO));
    // Something else changed it.
    book.write("chapters/two.typ", &new);
    assert!(with(&mut engine, &new));

    // The text of the file that is no longer the active one stays, without stand-ins.
    let mut doc = Document::new(ONE);
    doc.set_caret(ONE.trim_end().len(), false);
    doc.insert(" ").unwrap();
    engine.set_active(&book.path("chapters/one.typ"));
    engine.layout(&doc).unwrap();
    engine.set_active(&book.path("chapters/six.typ"));
    let layout = engine.layout_text(SIX, Vec::new()).unwrap();
    let one = layout.for_file(&book.path("chapters/one.typ")).unwrap();
    assert!(editable(&one, doc.text()).starts_with("The river"));

    // The ends of line of Windows do not move what is found on the page.
    book.write("chapters/five.typ", &FIVE.replace('\n', "\r\n"));
    let five = shown(
        &mut engine,
        "chapters/six.typ",
        SIX,
        "chapters/five.typ",
        FIVE,
    );
    assert!(five.starts_with("The hill"), "{five}");
}

#[test]
fn what_does_not_work_is_a_sign_in_its_own_file() {
    let book = Book::new("errors");
    let mut engine = book.engine("chapters/two.typ");
    let six = book.path("chapters/six.typ");

    // In the active chapter.
    let broken = TWO.replace("The flour", "#unknown The flour");
    let (layout, problem) = engine.layout_anyway(&broken, Vec::new()).unwrap();
    assert_eq!(problem.as_deref(), Some("unknown variable: unknown"));
    assert!(editable(&layout, &broken).contains("The flour"));
    let at = broken.find("#unknown").unwrap();
    assert_eq!(layout.broken, [(book.path("chapters/two.typ"), at..at + 8)]);
    assert!(layout.for_file(&six).is_some());

    // In another one: the name of the file comes along, and its text is still there.
    let bad = format!("{SIX}\n#nothing\n\nLast words.");
    engine.set_file(&six, Some(&bad));
    let (layout, problem) = engine.layout_anyway(TWO, Vec::new()).unwrap();
    let message = problem.unwrap();
    assert!(message.starts_with("chapters/six.typ: "), "{message}");
    assert!(editable(&layout, TWO).contains("The flour"));
    assert_eq!(layout.broken[0].0, six);
    let end = layout.for_file(&six).unwrap();
    assert!(editable(&end, &bad).contains("Last words."));
    assert!(engine.pdf(TWO).unwrap_err().starts_with("chapters/six.typ"));
    engine.set_file(&six, None);

    // Something that Typst would never finish, in a file that is only on disk.
    book.write(
        "chapters/five.typ",
        "= A#footnote[x #outline()] title\n\nAfter.",
    );
    let (_, problem) = engine.layout_anyway(TWO, Vec::new()).unwrap();
    assert!(problem.unwrap().starts_with("chapters/five.typ: "));
    book.write("chapters/five.typ", FIVE);

    // Nothing stays of all this.
    let (layout, problem) = engine.layout_anyway(TWO, Vec::new()).unwrap();
    assert_eq!((problem, layout.broken.len()), (None, 0));
}

#[test]
fn files_that_are_missing_or_include_themselves() {
    let book = Book::new("circles");
    book.write("chapters/six.typ", "Six.\n\n#include \"four.typ\"\n");
    book.write("chapters/four/stones.typ", "#include \"../six.typ\"\n");
    book.write(
        "chapters/one.typ",
        &format!("{ONE}\n#include \"none.typ\"\n\n#include \"one.typ\"\n"),
    );
    let mut engine = book.engine("chapters/two.typ");
    let (layout, problem) = engine.layout_anyway(TWO, Vec::new()).unwrap();
    assert!(problem.is_some());
    assert!(editable(&layout, TWO).contains("The flour"));

    let project = book.project();
    let trouble: Vec<_> = project
        .parts()
        .iter()
        .filter_map(|part| Some((book.name(&part.path), part.trouble?)))
        .collect();
    let expected = [
        ("chapters/none.typ", Trouble::Missing),
        ("chapters/one.typ", Trouble::Circular),
        ("chapters/four.typ", Trouble::Circular),
        ("chapters/six.typ", Trouble::Circular),
    ];
    assert_eq!(
        trouble,
        expected.map(|(name, trouble)| (name.to_owned(), trouble))
    );
    // What is above the folder of the main file cannot be read.
    book.write("chapters/one.typ", "#include \"../../other.typ\"");
    let project = book.project();
    let outside = project.parts().iter().find(|p| p.depth == 2).unwrap();
    assert_eq!(outside.trouble, Some(Trouble::Missing));
}

#[test]
fn a_file_can_be_included_twice() {
    let book = Book::new("twice");
    let main = "#set page(width: 300pt, height: 400pt)\n#include \"chapters/six.typ\"\n\n#include \"chapters/six.typ\"\n\nLast.";
    let layout = book.lay_out("main.typ", main);
    let six = layout.for_file(&book.path("chapters/six.typ")).unwrap();
    let cells = six.map.cells(0);
    let first = spot(&six, SIX, "Everything");
    let second = cells
        .iter()
        .rfind(|c| SIX[c.range.clone()] == *"E")
        .unwrap();
    assert!(second.top > first.bottom);
    let near = Spot {
        page: 0,
        x: second.x0,
        top: second.top,
        bottom: second.bottom,
    };
    let at = SIX.find("Everything").unwrap();
    let place = six.map.locate(SIX, at, Some(near)).unwrap();
    assert_eq!(place.top, second.top);

    // Which rules it has is not known: no preview.
    let main = "#include \"chapters/six.typ\"\n\n#pagebreak()\n\n#set text(fill: red)\n\n#include \"chapters/six.typ\"\n";
    book.write("main.typ", main);
    let six = book.lay_out("chapters/six.typ", SIX);
    let mut text = SIX.to_owned();
    text.insert_str(at, "Now ");
    let mut quick = Quick::new(Some(&book.path("main.typ")));
    quick.set_base(base(&six, SIX, 1));
    assert!(quick.preview(&text, at + 4, &[]).is_none());
}

#[test]
fn two_copies_on_a_page_are_not_columns() {
    let book = Book::new("copies");
    let line = "Left #h(1cm) right of a space.";
    book.write("line.typ", line);
    let main = "#include \"line.typ\"\n\n#include \"line.typ\"";
    let layout = book.lay_out("main.typ", main);
    let copies = layout.for_file(&book.path("line.typ")).unwrap();
    assert!(copies.map.cells(0).iter().all(|c| c.column == 0));
}

#[test]
fn text_made_by_another_file_belongs_to_it() {
    let book = Book::new("functions");
    book.write(
        "tools.typ",
        "#let sign(x) = [Signed: #x.]\n#let bad(x) = x + 1\n",
    );
    book.write(
        "chapters/six.typ",
        "#import \"/tools.typ\": *\n\n#sign[me] and #box[mine] here #bad([a])\n",
    );
    let six = "#import \"/tools.typ\": *\n\n#sign[me] and #box[mine] here #bad([a])\n";
    let mut engine = book.engine("chapters/six.typ");
    let (layout, problem) = engine.layout_anyway(six, Vec::new()).unwrap();
    // It goes wrong inside of the function: the sign is where it is called.
    assert!(problem.is_some());
    let bad = six.find("#bad").unwrap();
    assert_eq!(
        layout.broken,
        [(book.path("chapters/six.typ"), bad..bad + 9)]
    );
    // The words given to it are of this file, the others are not.
    assert_eq!(editable(&layout, six), "me and mine here ");
    let me = spot(&layout, six, "me]");
    let (file, _) = layout.hit(six, me.page, me.x - 10.0, me.top + 3.0).unwrap();
    assert_eq!(file, book.path("tools.typ"));
}

fn base(layout: &Layout, text: &str, page: usize) -> Base {
    Base {
        text: text.to_owned(),
        layout: Arc::new(layout.clone()),
        images: vec![(page, render(&layout.document.pages()[page], 2.0))],
        scale: 2.0,
    }
}

#[test]
fn quick_previews_have_the_rules_of_the_book() {
    let book = Book::new("quick");
    let main = book.path("main.typ");
    for (file, text, word) in [
        ("chapters/two.typ", TWO, "flour"),
        ("chapters/five.typ", FIVE, "top"),
        ("chapters/four/stones.typ", STONES, "flat"),
    ] {
        // Without references: a paragraph alone has nothing to refer to.
        let text = text.replace(" of @river", "");
        let mut engine = book.engine(file);
        let layout = engine.layout_text(&text, Vec::new()).unwrap();
        let page = spot(&layout, &text, word).page;
        let mut quick = Quick::new(Some(&main));
        assert!(!quick.turn_to(None));
        // The caret comes from the main file.
        let before = layout.for_file(&main).unwrap();
        quick.set_base(base(&before, &before.text_of(&main).unwrap(), page));
        assert!(quick.turn_to(Some(&book.path(file))));
        assert!(!quick.turn_to(Some(&book.path("nowhere.typ"))));

        let at = text.find(word).unwrap();
        let mut new = text.clone();
        new.insert_str(at, "very ");
        let caret = at + 5;
        let preview = quick.preview(&new, caret, &[]).expect(file);
        let real = engine.layout_text(&new, Vec::new()).unwrap();
        let place = real.map.locate(&new, caret, None).unwrap();
        assert_eq!(preview.page, place.page);
        assert!((preview.spot.x - place.x).abs() < 0.1, "{file}");
        assert!((preview.spot.top - place.top).abs() < 0.1, "{file}");
        let real = render(&real.document.pages()[page], 2.0);
        let different = preview.image.data.as_ref().iter().zip(real.data.as_ref());
        let different = different.filter(|(a, b)| a.abs_diff(**b) > 60).count();
        assert!(different <= real.data.as_ref().len() / 100, "{different}");
    }
    // Inside of something else its rules are not known: no wrong picture.
    let main_text = "#text(fill: red)[\n  #include \"chapters/six.typ\"\n]\n";
    book.write("main.typ", main_text);
    let layout = book.lay_out("chapters/six.typ", SIX);
    let mut quick = Quick::new(Some(&main));
    quick.set_base(base(&layout, SIX, 0));
    let new = SIX.replace("Everything", "Everythings");
    let caret = new.find("ings").unwrap() + 4;
    assert!(quick.preview(&new, caret, &[]).is_none());
}

#[test]
fn the_pdf_of_a_chapter_has_the_numbers_of_the_book() {
    let book = Book::new("pdf");
    let mut engine = book.engine("chapters/two.typ");
    let pages = |pdf: &[u8]| {
        let text = String::from_utf8_lossy(pdf);
        text.matches("/Type/Page/").count() + text.matches("/Type /Page\n").count()
    };
    let layout = engine.layout_text(TWO, Vec::new()).unwrap();
    let all = layout.document.pages().len();
    let four = book.path("chapters/four.typ");
    let one = layout.pages_of(&book.path("chapters/one.typ")).unwrap();
    let its = layout.pages_of(&four).unwrap();
    // Not the table of contents, where its heading is too.
    let stones = layout
        .pages_of(&book.path("chapters/four/stones.typ"))
        .unwrap();
    assert!(
        one.end <= its.start && its.contains(&stones.start),
        "{its:?}"
    );
    assert!(its.len() < all);
    let whole = engine.pdf(TWO).unwrap();
    let part = engine.pdf_of(TWO, &four).unwrap();
    assert!(whole.starts_with(b"%PDF") && part.starts_with(b"%PDF"));
    assert_eq!((pages(&whole), pages(&part)), (all, its.len()));
    assert!(
        engine
            .pdf_of(TWO, &book.path("chapters/three.typ"))
            .is_err()
    );
}

#[test]
fn the_first_and_the_last_words_of_the_book() {
    let book = Book::new("edges");
    let layout = book.lay_out("chapters/two.typ", TWO);
    let (file, offset, spot) = layout.edge(false).unwrap();
    assert_eq!((book.name(&file).as_str(), spot.page), ("cover.typ", 0));
    assert_eq!(offset, FILES[1].1.find("A cover").unwrap());
    let last = layout.document.pages().len() - 1;
    // The bibliography is not written in any file: the last words before it.
    let (file, offset, spot) = layout.edge(true).unwrap();
    assert_eq!(book.name(&file), "chapters/six.typ");
    assert_eq!(offset, SIX.trim_end().len());
    assert!(spot.page <= last);
}

#[test]
fn a_book_is_what_nobody_includes() {
    let book = Book::new("books");
    let books = |file: &str| -> Vec<_> {
        let books = find_books(&book.path(file), &from_disk);
        books.iter().map(|path| book.name(path)).collect()
    };
    let stones = "chapters/four/stones.typ";
    assert_eq!(books("main.typ"), [""; 0]);
    assert_eq!(books(stones), ["main.typ"]);
    book.write("proof.typ", "#include \"chapters/four.typ\"");
    book.write("all.typ", "#include \"proof.typ\"");
    assert_eq!(books(stones), ["main.typ", "all.typ"]);
    // Each of these is in the other.
    book.write("a.typ", "#include \"b.typ\"");
    book.write("b.typ", "#include \"a.typ\"\n#include \"c.typ\"");
    book.write("c.typ", "Alone");
    assert_eq!(books("c.typ").len(), 2);
}

#[test]
fn the_main_file_is_found() {
    let book = Book::new("mains");
    let mains = |file: &str| -> Vec<_> {
        let mains = find_mains(&book.path(file), &from_disk);
        mains.iter().map(|path| book.name(path)).collect()
    };
    assert_eq!(mains("main.typ"), [""; 0]);
    assert_eq!(mains("chapters/two.typ"), ["main.typ"]);
    // The one that nobody includes is the best.
    let stones = "chapters/four/stones.typ";
    book.write("proof.typ", "#include \"chapters/four.typ\"");
    book.write("all.typ", "#include \"proof.typ\"");
    assert_eq!(
        mains(stones),
        ["main.typ", "all.typ", "chapters/four.typ", "proof.typ"]
    );
    // What an open document says counts.
    let read = |path: &Path| {
        if path.ends_with("main.typ") {
            return Some(String::new());
        }
        from_disk(path)
    };
    assert!(find_mains(&book.path("chapters/two.typ"), &read).is_empty());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(book.path("main.typ"), book.path("again.typ")).unwrap();
        assert_eq!(mains("chapters/two.typ"), ["main.typ"]);
    }
}

#[test]
fn a_project_knows_its_files_and_their_words() {
    let book = Book::new("project");
    let mut project = book.project();
    assert_eq!(
        project.describe(),
        "main.typ: main.typ\n  cover.typ: cover.typ\n  chapters/one.typ: The river\n  chapters/two.typ: The mill\n  chapters/three.typ: three.typ\n  chapters/four.typ: The road\n    chapters/four/stones.typ: stones.typ\n  chapters/five.typ: The hill\n  chapters/six.typ: The end\n"
    );
    let headings: Vec<_> = project.outline().into_iter().map(|(_, h)| h.text).collect();
    let expected = [
        "The river",
        "The bank",
        "The mill",
        "The road",
        "The hill",
        "The end",
    ];
    assert_eq!(headings, expected);
    let books: Vec<_> = project
        .bibliographies()
        .iter()
        .map(|b| (book.name(&b.path), book.name(&b.file)))
        .collect();
    let main = || "main.typ".to_owned();
    assert_eq!(
        books,
        [
            ("books/rivers.bib".to_owned(), main()),
            ("books/roads.bib".to_owned(), main())
        ]
    );
    let query = Query {
        text: "THE BRIDGE".to_owned(),
        ..Query::default()
    };
    let found = project.find(&query);
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|(file, range)| {
        book.name(file) == "chapters/four.typ" && FOUR[range.clone()] == *"the bridge"
    }));
    let words: usize = FILES[..9]
        .iter()
        .map(|(_, text)| Document::new(text).words())
        .sum();
    assert_eq!(project.words(), words);

    // Only what changed is read again.
    let reads = Cell::new(0);
    project.read_again(&|path| {
        reads.set(reads.get() + 1);
        let text = from_disk(path)?;
        Some(text.replace("= The mill", "= The old mill"))
    });
    assert_eq!(reads.get(), 9);
    assert_eq!(project.parts()[3].title, "The old mill");
}

#[test]
fn places_of_other_files_can_be_referred_to() {
    let book = Book::new("places");
    let project = book.project();
    let places = project.places();
    let find = |text: &str| {
        let place = places.iter().find(|(_, place)| place.text == text);
        place.unwrap().clone()
    };
    let two = book.path("chapters/two.typ");
    let (file, place) = find("The river");
    assert_eq!(place.kind, PlaceKind::Heading);
    let reference = project.reference(&two, &file, &place);
    assert_eq!((reference.code.as_str(), reference.label), ("@river", None));
    // One without a label gets it in its own file, different from all the others.
    book.write("chapters/one.typ", &ONE.replace("<river>", "<the-hill>"));
    let project = book.project();
    let (file, place) = project
        .places()
        .into_iter()
        .find(|(_, place)| place.text == "The hill")
        .unwrap();
    let reference = project.reference(&two, &file, &place);
    assert_eq!(reference.code, "@the-hill-2");
    let label = reference.label.unwrap();
    assert_eq!(label.file, book.path("chapters/five.typ"));
    assert!(applied(FIVE, &label).contains("= The hill <the-hill-2>\n"));
    // Without numbers the words are a link.
    book.write("main.typ", &MAIN.replace("#set heading", "// "));
    let project = book.project();
    let code = project.reference(&two, &file, &place).code;
    assert_eq!(code, "#link(<the-hill-2>)[The hill]");
}

#[test]
fn chapters_are_added_moved_and_taken_away() {
    let book = Book::new("structure");
    let project = book.project();
    let index = |name: &str| {
        let mut parts = project.parts().iter();
        parts.position(|p| p.path.ends_with(name)).unwrap()
    };
    let new = book.path("chapters/new \"one\".typ");
    let line = r#"#include "chapters/new \"one\".typ""#;
    let main = |change: Option<Change>| {
        let change = change.unwrap();
        assert_eq!(change.file, book.path("main.typ"));
        // Its document takes it, and gives it back.
        let mut doc = Document::new(MAIN);
        doc.replace_code(&change.range, &change.text).unwrap();
        assert_eq!(doc.text(), applied(MAIN, &change));
        doc.undo();
        assert_eq!(doc.text(), MAIN);
        applied(MAIN, &change)
    };
    let two = "#include \"chapters/two.typ\"\n";
    let six = "#include \"chapters/six.typ\"\n";
    assert_eq!(
        main(project.add_after(index("two.typ"), &new)),
        MAIN.replace(two, &format!("{two}{line}\n"))
    );
    assert_eq!(
        main(project.add_after(0, &new)),
        MAIN.replace(six, &format!("{six}{line}\n"))
    );
    // An empty line before and after, as the one it follows.
    assert_eq!(
        main(project.add_after(index("cover.typ"), &new)),
        MAIN.replace("cover.typ\"\n", &format!("cover.typ\"\n\n{line}\n"))
    );
    assert_eq!(
        main(project.take_away(index("two.typ"))),
        MAIN.replace(two, "")
    );
    assert_eq!(
        main(project.take_away(index("cover.typ"))),
        MAIN.replace("#include \"cover.typ\"\n\n", "")
    );
    let one = "#include \"chapters/one.typ\"\n";
    let moved = MAIN.replace(two, "").replace(one, &format!("{two}{one}"));
    assert_eq!(
        main(project.move_before(index("two.typ"), Some(index("one.typ")))),
        moved
    );
    let last = MAIN.replace(two, "").replace(six, &format!("{six}{two}"));
    assert_eq!(main(project.move_before(index("two.typ"), None)), last);
    assert_eq!(project.move_before(index("six.typ"), None), None);
    // Not into another file, nor the main one.
    let stones = index("stones.typ");
    assert_eq!(project.move_before(stones, Some(index("one.typ"))), None);
    assert_eq!(project.take_away(0), None);
    assert_eq!(
        main(project.renamed(index("two.typ"), &book.path("chapters/2.typ"))),
        MAIN.replace("two.typ", "2.typ")
    );
    let change = project.take_away(stones).unwrap();
    assert_eq!(change.file, book.path("chapters/four.typ"));
    assert_eq!(
        applied(FOUR, &change),
        FOUR.replace("#include \"four/stones.typ\"\n\n", "")
    );
    // A main file without chapters: before the bibliography.
    book.write("main.typ", "Words.\n\n#bibliography(\"books/roads.bib\")\n");
    let change = book
        .project()
        .add_after(0, &book.path("cover.typ"))
        .unwrap();
    assert_eq!(
        applied("Words.\n\n#bibliography(\"books/roads.bib\")\n", &change),
        "Words.\n\n#include \"cover.typ\"\n\n#bibliography(\"books/roads.bib\")\n"
    );
    // In the middle of a line only the code goes away.
    book.write(
        "main.typ",
        "#[#include \"cover.typ\"] #include \"chapters/six.typ\"",
    );
    let change = book.project().take_away(1).unwrap();
    let text = "#[#include \"cover.typ\"] #include \"chapters/six.typ\"";
    assert_eq!(applied(text, &change), "#[] #include \"chapters/six.typ\"");
}

#[test]
fn every_letter_is_found_from_any_file() {
    let book = Book::new("letters");
    let layout = book.lay_out("chapters/two.typ", TWO);
    let mut letters = 0;
    for (file, text) in &FILES[..9] {
        let other = layout.for_file(&book.path(file)).unwrap();
        for page in 0..layout.document.pages().len() {
            for cell in other.map.cells(page) {
                let x = cell.x0 + (cell.x1 - cell.x0) * 0.1;
                let y = (cell.top + cell.bottom) / 2.0;
                let own = other.map.hit(text, page, x, y).unwrap();
                let hit = layout.hit(TWO, page, x, y);
                assert_eq!(hit, Some((book.path(file), own)), "{file} {page} {cell:?}");
                letters += 1;
            }
        }
    }
    assert!(letters > 500, "{letters}");
}

#[test]
fn letters_of_two_files_on_one_line() {
    let book = Book::new("line");
    book.write("word.typ", "borrowed");
    book.write("picture.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"50\" height=\"50\"><rect width=\"50\" height=\"50\"/></svg>");
    book.write("picture.typ", "#image(\"picture.svg\")");
    let main = "own #include \"word.typ\"\n words\n\n#include \"picture.typ\"\n";
    let layout = book.lay_out("main.typ", main);
    assert_eq!(editable(&layout, main).replace('\n', " "), "own words");
    let word = layout.for_file(&book.path("word.typ")).unwrap();
    assert_eq!(editable(&word, "borrowed"), "borrowed");
    let place = spot(&word, "borrowed", "rowed");
    let hit = layout.hit(main, 0, place.x + 0.5, place.top + 3.0);
    assert_eq!(hit, Some((book.path("word.typ"), Hit::Text(3))));
    // An image is an object of its own file.
    let own = spot(&layout, main, "own");
    let hit = layout.hit(main, 0, own.x + 5.0, place.bottom + 30.0);
    let code = Hit::Code(0.."#image(\"picture.svg\")".len());
    assert_eq!(hit, Some((book.path("picture.typ"), code)));
    // Beside it there is only the text.
    let (file, _) = layout
        .hit(main, 0, own.x + 200.0, place.bottom + 30.0)
        .unwrap();
    assert_ne!(file, book.path("picture.typ"));
}

#[test]
fn a_bibliography_with_an_error_says_which_file() {
    let book = Book::new("bib");
    book.write("books/roads.bib", "@book{carter, title = {");
    let mut engine = book.engine("chapters/two.typ");
    let problem = match engine.layout_anyway(TWO, Vec::new()) {
        Ok((_, problem)) => problem.unwrap(),
        Err(problem) => problem,
    };
    assert!(problem.starts_with("books/roads.bib: "), "{problem}");
}

#[test]
fn a_new_chapter_is_called_as_the_others() {
    let book = Book::new("names");
    let named = |main: &str, title: &str| {
        book.write("main.typ", main);
        let project = book.project();
        let last = project.parts().len() - 1;
        let file = project
            .new_file(last, title, &|path| path.exists())
            .unwrap();
        book.name(&file)
    };
    assert_eq!(
        named("Text", "The Old Bridge"),
        "chapters/01-the-old-bridge.typ"
    );
    assert_eq!(named("Text", "?"), "chapters/01.typ");
    let after = |names: &[&str]| -> String {
        let lines = names.iter().map(|name| format!("#include \"{name}\"\n"));
        lines.collect()
    };
    let main = after(&["cover.typ", "parts/09_hill.typ", "parts/10_road.typ"]);
    assert_eq!(named(&main, "Città d'acqua"), "parts/11_città_d_acqua.typ");
    assert_eq!(named(&after(&["chapter3.typ"]), "End"), "chapter4.typ");
    assert_eq!(named(&after(&["cap 03 hill.typ"]), "End"), "cap 04 end.typ");
    // Without numbers, only the title, and never the name of a file that is there.
    assert_eq!(
        named(&after(&["chapters/one.typ"]), "Two"),
        "chapters/two-2.typ"
    );
    assert_eq!(
        named(&after(&["chapters/one.typ"]), "?"),
        "chapters/chapter.typ"
    );
}

#[test]
fn a_new_chapter_starts_with_its_title() {
    let book = Book::new("title");
    assert_eq!(
        book.project().new_text(0, "A *new* one"),
        "= A \\*new\\* one\n\n"
    );
    book.write("chapters/six.typ", "== The end\n");
    let project = book.project();
    let last = project.parts().len() - 1;
    assert_eq!(project.new_text(last, "After"), "== After\n\n");
}
