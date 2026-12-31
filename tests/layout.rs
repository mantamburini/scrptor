//! The map between page and text, on documents really laid out by Typst.

use scrptor::engine::Engine;
use scrptor::map::{Hit, Spot};
use scrptor::model::Document;
use scrptor::syntax::Style;

fn spot(engine: &mut Engine, doc: &Document) -> Spot {
    let layout = engine.layout(doc).expect("compiles");
    layout
        .map
        .locate(doc.text(), doc.caret(), None)
        .expect("caret is visible")
}

#[test]
fn code_that_does_not_work_leaves_the_rest_on_the_page() {
    let mut engine = Engine::new(None);
    for (text, broken) in [
        ("= #outline()\n\nafter", "#outline()"),
        ("before #unknown after", "#unknown"),
        ("#set text(size: 3)\nafter", "#set text(size: 3)"),
        ("#box[a #pagebreak()]\n\nafter", "#pagebreak()"),
        ("#let f(x) = x + 1\n#f([a]) after", "#f([a])"),
        ("$ unknown $ after", "$ unknown $"),
        ("#image(\"no.png\") #unknown after", "#image(\"no.png\")"),
        ("see @fig after", "@fig"),
        ("see @figs, after", "@figs"),
        ("see @box-a after", "@box-a"),
        // Typst would never come back.
        ("= A#footnote[x #outline()] after", "#outline()"),
    ] {
        let result = engine.layout_anyway(text, Vec::new());
        let (layout, problem) = result.unwrap_or_else(|e| panic!("{text:?}: {e}"));
        assert!(problem.is_some(), "{text:?}");
        let start = text.find(broken).unwrap();
        let end = start + broken.len();
        let after = text.find("after").unwrap();
        assert!(layout.map.locate(text, after + 2, None).is_some());
        // The sign stands for the code: a click finds it.
        let cells = layout.map.cells(0);
        assert!(
            cells.iter().any(|c| !c.editable && c.range == (start..end)),
            "{text:?}: {:?}",
            cells.iter().map(|c| &c.range).collect::<Vec<_>>()
        );
    }
    let (_, problem) = engine.layout_anyway("fine", Vec::new()).unwrap();
    assert_eq!(problem, None);
}

#[test]
fn the_words_of_a_heading_are_not_in_the_table_of_contents() {
    let mut engine = Engine::new(None);
    let text = "#outline()\n\n= Title <a>\n\n#link(<a>)[there]";
    let layout = engine.layout(&Document::new(text)).unwrap();
    let title = text.find("Title").unwrap();
    let copies: Vec<_> = layout.map.cells(0).iter().filter(|c| c.copy).collect();
    assert_eq!(copies.len(), 5);
    let spot = layout.map.locate(text, title, None).unwrap();
    assert!(spot.top > copies[0].bottom);
    // Also when the caret comes from there, or a click is on them.
    let near = Spot {
        page: 0,
        x: copies[0].x0,
        top: copies[0].top,
        bottom: copies[0].bottom,
    };
    assert_eq!(layout.map.locate(text, title, Some(near)), Some(spot));
    assert_eq!(layout.map.vertical(text, spot, spot.x, false), None);
    // Of a link in a heading there are two: the arrows go on after it.
    let linked = "#outline()\n\n= T <a>\n\n== b #link(<a>)[there]\n\nAfter";
    let page = engine.layout(&Document::new(linked)).unwrap();
    let there = page.map.locate(linked, linked.find("there").unwrap(), None);
    let below = page.map.vertical(linked, there.unwrap(), 200.0, true);
    assert!(below >= linked.find("After"));
    // The words of a link are in their own place.
    let there = text.find("there").unwrap();
    assert!(layout.map.locate(text, there, None).is_some());
}

#[test]
fn a_formula_is_an_object() {
    let mut engine = Engine::new(None);
    let text = "a $x^2 + 1/3$ b";
    let map = engine.layout(&Document::new(text)).unwrap().map;
    let code = 2..13;
    let [x0, top, x1, bottom] = map.object(0, &code).unwrap();
    let mut x = x0;
    while x < x1 {
        let hit = map.hit(text, 0, x, (top + bottom) / 2.0);
        assert_eq!(hit, Some(Hit::Code(code.clone())), "at {x}");
        x += 0.5;
    }
    assert!(matches!(
        map.hit(text, 0, x1 + 4.0, bottom - 3.0),
        Some(Hit::Text(_))
    ));
    assert_eq!(map.object(0, &(0..1)), None);
}

#[test]
fn every_character_can_be_clicked() {
    let mut engine = Engine::new(None);
    let doc = Document::new(
        "#set text(lang: \"en\")\n= Title\n\nCafé \"no\" -- one *two* office \\# end.\n\n- item",
    );
    let layout = engine.layout(&doc).unwrap();
    let cells = layout.map.cells(0);
    let seen: String = cells
        .iter()
        .filter(|c| c.editable)
        .map(|c| &doc.text()[c.range.clone()])
        .collect();
    assert_eq!(seen, "TitleCafé \"no\" -- one two office \\# end.item");
    for cell in cells.iter().filter(|c| c.editable) {
        let y = (cell.top + cell.bottom) / 2.0;
        let left = layout.map.hit(doc.text(), 0, cell.x0 + 0.05, y);
        assert_eq!(left, Some(Hit::Text(cell.range.start)));
    }
}

#[test]
fn caret_is_visible_where_typst_draws_nothing() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("one\n\ntwo");
    doc.set_caret(3, false);
    let first = spot(&mut engine, &doc);
    doc.enter().unwrap();
    let empty = spot(&mut engine, &doc);
    assert!(empty.top > first.top + 10.0, "{first:?} {empty:?}");
    assert!((empty.x - 70.87).abs() < 0.1, "{empty:?}");

    for text in ["hello ", "= ", "- a\n- ", ""] {
        let mut doc = Document::new(text);
        doc.set_caret(text.len(), false);
        spot(&mut engine, &doc);
        assert_eq!(doc.text(), text, "the placeholder must not leak");
    }
    let mut doc = Document::new("");
    let start = spot(&mut engine, &doc);
    doc.tab(false).unwrap();
    let moved = spot(&mut engine, &doc);
    assert!((moved.x - start.x - 35.43).abs() < 0.1, "{moved:?}");

    // Every empty line is as high as a written one.
    let mut doc = Document::new("one");
    doc.set_caret(3, false);
    let mut tops = Vec::new();
    for _ in 0..4 {
        doc.enter().unwrap();
        tops.push(spot(&mut engine, &doc).top);
    }
    let mut written = Document::new("one\n\ntwo\n\nthree");
    written.set_caret(5, false);
    let second = spot(&mut engine, &written).top;
    written.set_caret(10, false);
    let step = spot(&mut engine, &written).top - second;
    for pair in tops.windows(2) {
        assert!((pair[1] - pair[0] - step).abs() < 0.1, "{tops:?} {step}");
    }

    // A new centred paragraph starts in the middle of the page.
    let mut doc = Document::new("#align(center)[a]");
    doc.set_caret(16, false);
    doc.enter().unwrap();
    let middle = spot(&mut engine, &doc);
    assert!((middle.x - 297.64).abs() < 2.0, "{middle:?}");

    let mut doc = Document::new("a ");
    doc.set_caret(2, false);
    doc.toggle(Style::Bold).unwrap();
    spot(&mut engine, &doc);
}

#[test]
fn caret_moves_while_typing() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("");
    let mut last = spot(&mut engine, &doc);
    for ch in ["H", "e", "y", "!", " ", "\"", "m", "\"", " ", "#", "*"] {
        doc.insert(ch).unwrap();
        let now = spot(&mut engine, &doc);
        assert!(now.x > last.x, "{ch:?}: {last:?} -> {now:?}");
        last = now;
    }
}

#[test]
fn up_and_down() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("one\n\ntwo\n\n#pagebreak()\n\nthe");
    let layout = engine.layout(&doc).unwrap();
    let from = layout.map.locate(doc.text(), 1, None).unwrap();
    let two = layout.map.vertical(doc.text(), from, from.x, true).unwrap();
    assert_eq!(two, 6);
    let from = layout.map.locate(doc.text(), two, None).unwrap();
    let the = layout.map.vertical(doc.text(), from, from.x, true).unwrap();
    assert_eq!(&doc.text()[the..], "he");
    let from = layout.map.locate(doc.text(), the, None).unwrap();
    assert_eq!(
        layout.map.vertical(doc.text(), from, from.x, false),
        Some(6)
    );
    doc.set_caret(6, false);
}

#[test]
fn line_edges() {
    let mut engine = Engine::new(None);
    let doc = Document::new("first line \\\nsecond line");
    let layout = engine.layout(&doc).unwrap();
    let all = 0..doc.text().len();
    let from = layout.map.locate(doc.text(), 3, None).unwrap();
    assert_eq!(layout.map.line_edge(doc.text(), from, true, &all), Some(10));
    assert_eq!(layout.map.line_edge(doc.text(), from, false, &all), Some(0));
    let from = layout.map.locate(doc.text(), 16, None).unwrap();
    assert_eq!(
        layout.map.line_edge(doc.text(), from, false, &all),
        Some(13)
    );
    assert_eq!(layout.map.line_edge(doc.text(), from, true, &all), Some(24));

    // In a table the line is the one of the cell.
    let mut doc = Document::new("#table(columns: 3, [a], [b *c* d], [e])");
    let map = engine.layout(&doc).unwrap().map;
    for (at, first, last) in [(20, 20, 21), (28, 25, 32), (36, 36, 37)] {
        doc.set_caret(at, false);
        let from = map.locate(doc.text(), at, None).unwrap();
        let edge = |end| map.line_edge(doc.text(), from, end, &doc.text_around());
        assert_eq!((edge(false), edge(true)), (Some(first), Some(last)));
    }
}

#[test]
fn generated_content_is_code() {
    let mut engine = Engine::new(None);
    let doc = Document::new("a $x + y$ b `cod` #upper(\"str\")");
    let layout = engine.layout(&doc).unwrap();
    let code: std::collections::BTreeSet<_> = layout
        .map
        .cells(0)
        .iter()
        .filter(|c| !c.editable)
        .map(|c| &doc.text()[c.range.clone()])
        .collect();
    assert_eq!(
        code.into_iter().collect::<Vec<_>>(),
        ["#upper(\"str\")", "$x + y$"]
    );
}

#[test]
fn every_place_in_raw_text_is_on_the_page() {
    let mut engine = Engine::new(None);
    for text in [
        "a `co de` b",
        "```rust\nfn a() {\n  b`c\n\n}\n```\n\nend",
        // The empty line has fewer spaces than the others.
        "- i\n  ```\n  a\n\n    b\n  ```\n- j",
    ] {
        let mut doc = Document::new(text);
        doc.set_caret(0, false);
        let mut last = None;
        loop {
            let layout = engine.layout(&doc).unwrap();
            let spot = layout.map.locate(doc.text(), doc.caret(), None);
            let spot = spot.unwrap_or_else(|| panic!("{} in {text:?}", doc.caret()));
            assert_ne!(last, Some(spot), "{} in {text:?}", doc.caret());
            last = Some(spot);
            let was = doc.caret();
            doc.move_by(true, false);
            if doc.caret() == was {
                break;
            }
        }
    }
}

#[test]
fn errors_are_reported() {
    let mut engine = Engine::new(None);
    let error = engine.layout(&Document::new("a #unknown b")).err().unwrap();
    assert!(error.contains("unknown variable"), "{error}");
}

#[test]
fn pdf_has_the_pages_of_the_editor() {
    let text = "= One\n\n#lorem(900)\n\n#pagebreak()\n\nLast";
    let mut engine = Engine::new(None);
    let pages = engine
        .layout(&Document::new(text))
        .unwrap()
        .document
        .pages()
        .len();
    let pdf = engine.pdf(text).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    // The page tree says how many they are.
    let count = format!("/Count {pages}");
    assert!(
        pdf.windows(count.len()).any(|w| w == count.as_bytes()),
        "{pages} pages"
    );
    assert!(engine.pdf("#nothing").is_err());
}

#[test]
fn an_empty_footnote_has_a_caret_at_the_bottom() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("Text");
    doc.set_caret(4, false);
    let above = spot(&mut engine, &doc);
    doc.footnote().unwrap();
    let note = spot(&mut engine, &doc);
    assert!(note.top > above.top + 300.0, "{note:?}");
    doc.insert("n").unwrap();
    doc.footnote().unwrap();
    let back = spot(&mut engine, &doc);
    assert!(
        (back.top - above.top).abs() < 5.0 && back.x > above.x,
        "{back:?}"
    );
}

#[test]
fn an_empty_quote_and_the_place_after_a_block_have_a_caret() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("Text");
    doc.set_caret(4, false);
    doc.insert_block("#pagebreak()").unwrap();
    assert_eq!(spot(&mut engine, &doc).page, 1);
    doc.toggle_quote().unwrap();
    assert_eq!(spot(&mut engine, &doc).page, 1);
}

#[test]
fn empty_cells_can_be_clicked() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("Text");
    doc.set_caret(4, false);
    doc.insert_table(2, 2, false, None).unwrap();
    let first = spot(&mut engine, &doc);
    let start = doc.caret();
    doc.next_cell(false).unwrap();
    let second = spot(&mut engine, &doc);
    assert!(
        second.x > first.x + 5.0 && second.top == first.top,
        "{second:?}"
    );
    let layout = engine.layout(&doc).unwrap();
    let hit = |x: f32| layout.map.hit(doc.text(), first.page, x, first.top + 3.0);
    assert_eq!(hit(first.x + 1.0), Some(Hit::Text(start)));
    assert_eq!(hit(second.x - 1.0), Some(Hit::Text(start)));
    assert_eq!(hit(second.x + 1.0), Some(Hit::Text(doc.caret())));
}

#[test]
fn references_and_citations_compile() {
    let folder = std::env::temp_dir().join(format!("scrptor-refs-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("b.bib");
    std::fs::write(
        &file,
        "@book{rossi, author = {Rossi, Anna and Bianchi, Ugo}, title = {A Title}, date = {1999}, publisher = {P}}",
    )
    .unwrap();
    let entries = scrptor::references::read_bibliography(&file).unwrap();
    assert_eq!(entries[0].key, "rossi");
    assert_eq!(entries[0].title, "A Title");
    assert!(
        entries[0].about.contains("Rossi") && entries[0].about.ends_with("1999"),
        "{entries:?}"
    );

    let mut engine = Engine::new(Some(&folder.join("a.typ")));
    let mut doc = Document::new("= One\n\nText");
    doc.set_caret(11, false);
    doc.insert_table(1, 2, true, Some("Numbers")).unwrap();
    doc.set_caret(doc.text().find("Text").unwrap() + 4, false);
    for index in 0..doc.places().len() {
        let place = doc.places().swap_remove(index);
        doc.insert_reference(&place).unwrap();
    }
    doc.add_bibliography("b.bib").unwrap();
    doc.insert_citation("rossi").unwrap();
    let result = engine.layout(&doc).map(|_| ());
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(result, Ok(()), "{}", doc.text());
}

#[test]
fn figures_compile() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("");
    doc.insert_table(80, 1, false, Some("Long")).unwrap();
    for i in 0..79 {
        doc.insert(&i.to_string()).unwrap();
        doc.next_cell(false).unwrap();
    }
    // A long table goes on to the next pages, in a figure too.
    let pages = engine.layout(&doc).unwrap().document.pages().len();
    assert!(pages > 1, "{pages}");
    let mut doc = Document::new("#table(columns: 1, [a])");
    doc.set_caret(20, false);
    for place in ["auto", "top", "bottom", "none"] {
        doc.set_placement(None, place).unwrap();
        engine.layout(&doc).unwrap();
    }
    doc.caption(None).unwrap();
    spot(&mut engine, &doc);
}

#[test]
fn templates_compile() {
    use scrptor::templates::Template;
    let alone = |t: &Template| t.files("en").is_none();
    for template in Template::ALL.into_iter().filter(alone) {
        for language in ["en", "it", "xx"] {
            let doc = Document::new(template.text(language));
            let result = Engine::new(None).layout(&doc).map(|_| ());
            assert_eq!(result, Ok(()), "{template:?} {language}");
        }
    }
}

#[test]
fn the_book_is_made_in_a_new_folder() {
    use scrptor::project::{Project, from_disk};
    use scrptor::templates::{Template, make};
    let base = std::env::temp_dir().join(format!("scrptor-new-book-{}", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    for (language, title) in [("en", "The First Day"), ("it", "Il primo giorno")] {
        let files = Template::Book.files(language).unwrap();
        let folder = base.join(language);
        let main = make(files, &folder).unwrap();
        let doc = Document::new(&std::fs::read_to_string(&main).unwrap());
        let layout = Engine::new(Some(&main)).layout(&doc).unwrap();
        // Cover, contents, two chapters, bibliography.
        assert_eq!(layout.document.pages().len(), 5, "{language}");
        let project = Project::read(&main, &from_disk);
        assert_eq!(project.files().len(), 3);
        assert_eq!(project.outline()[0].1.text, title);
        assert_eq!(project.bibliographies().len(), 1);

        // What is there is not touched, and nothing is added to it.
        std::fs::write(&main, "mine").unwrap();
        std::fs::remove_file(folder.join(files[3].0)).unwrap();
        assert!(make(files, &folder).is_err());
        assert_eq!(std::fs::read_to_string(&main).unwrap(), "mine");
        assert!(!folder.join(files[3].0).exists());
    }
    let empty = base.join("empty");
    std::fs::create_dir(&empty).unwrap();
    assert!(make(Template::Book.files("en").unwrap(), &empty).is_ok());
    std::fs::write(base.join("file"), "mine").unwrap();
    assert!(make(Template::Book.files("en").unwrap(), &base.join("file")).is_err());
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn projects_from_packages() {
    use scrptor::templates::start;
    let base = std::env::temp_dir().join(format!("scrptor-package-{}", std::process::id()));
    let package = base.join("package");
    std::fs::create_dir_all(package.join("template/sub")).unwrap();
    std::fs::write(package.join("template/main.typ"), "Hello").unwrap();
    std::fs::write(package.join("template/sub/a.txt"), "a").unwrap();
    let manifest = |path: &str| {
        let text = format!("[template]\npath = \"{path}\"\nentrypoint = \"main.typ\"\n");
        std::fs::write(package.join("typst.toml"), text).unwrap();
    };
    manifest("template");
    let first = start(&package, &base, "x");
    let second = start(&package, &base, "x");
    let copied = base.join("x/sub/a.txt").exists();
    manifest("../package");
    let outside = start(&package, &base, "y");
    std::fs::remove_dir_all(&base).unwrap();
    assert_eq!(first, Ok(base.join("x/main.typ")));
    assert_eq!(second, Ok(base.join("x-2/main.typ")));
    assert!(copied && outside.is_err());
}

/// Needs the internet: `cargo test --test layout -- --ignored`.
#[test]
#[ignore = "downloads a package"]
fn project_from_universe() {
    let base = std::env::temp_dir().join(format!("scrptor-universe-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    let packages = scrptor::universe::download(&base.join("list.json")).unwrap();
    let place = scrptor::universe::search(&packages, true, None, "charged-ieee")[0];
    let made = scrptor::templates::from_universe(&packages[place], &base);
    let picture = scrptor::universe::picture(&packages[place]);
    let result = made.map(|path| {
        let doc = Document::new(&std::fs::read_to_string(&path).unwrap());
        Engine::new(Some(&path)).layout(&doc).map(|_| ())
    });
    std::fs::remove_dir_all(&base).unwrap();
    assert_eq!(result, Ok(Ok(())));
    assert!(picture.is_ok_and(|data| data[8..].starts_with(b"WEBP")));
}

#[test]
fn quick_previews_are_like_the_real_page() {
    use scrptor::engine::render;
    use scrptor::quick::{Base, Quick};
    use std::sync::Arc;

    let before = "#set page(numbering: \"1\")\n#set par(justify: true, first-line-indent: 1em)\n#let x = 3\n\n= One\n\nFirst paragraph.\n\n";
    let words = "some *bold* words and #emph[others] to fill the line ".repeat(6);
    let text = format!("{before}{words}\n\nLast #x.");
    let scale = 2.0;
    let mut engine = Engine::new(None);
    let mut quick = Quick::new(None);
    let base = |engine: &mut Engine| {
        let layout = Arc::new(engine.layout_text(&text, Vec::new()).unwrap());
        Base {
            text: text.clone(),
            images: vec![(0, render(&layout.document.pages()[0], scale))],
            layout,
            scale,
        }
    };
    let first = base(&mut engine);
    quick.set_base(first);
    let place = before.len() + 60;
    // A letter, a word that may add a line, a deletion.
    for (cut, new) in [(0, "a"), (0, &"longer ".repeat(12)[..]), (3, "")] {
        let edited = format!("{}{new}{}", &text[..place], &text[place + cut..]);
        let caret = place + new.len();
        let preview = quick.preview(&edited, caret, &[]).expect("a preview");
        let real = engine.layout_text(&edited, Vec::new()).unwrap();
        let spot = real.map.locate(&edited, caret, None).unwrap();
        assert_eq!(preview.page, spot.page);
        let near = |a: f32, b: f32| (a - b).abs() < 0.1;
        assert!(near(preview.spot.x, spot.x) && near(preview.spot.top, spot.top));
        let real = render(&real.document.pages()[0], scale);
        let (a, b) = (preview.image.data.as_ref(), real.data.as_ref());
        let different = a
            .iter()
            .zip(b)
            .filter(|(a, b)| a.abs_diff(**b) > 60)
            .count();
        // Lines moved by a fraction of a pixel are drawn a little differently.
        let allowed = if new.len() > 1 { a.len() / 100 } else { 0 };
        assert!(different <= allowed, "{different} for {new:?}");
    }
    // What changes a rule can change everything.
    let edited = text.replacen("x = 3", "x = 4", 1);
    let caret = edited.find("x = 4").unwrap() + 5;
    assert!(quick.preview(&edited, caret, &[]).is_none());
}

#[test]
fn text_of_included_files_is_recognized() {
    let folder = std::env::temp_dir().join(format!("scrptor-include-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("parts")).unwrap();
    std::fs::write(folder.join("parts/one.typ"), "Included words").unwrap();
    let mut engine = Engine::new(Some(&folder.join("main.typ")));
    let doc = Document::new("Here\n\n#include \"parts/one.typ\"");
    let layout = engine.layout(&doc).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let here = layout.map.locate(doc.text(), 0, None).unwrap();
    let hit = |y: f32| layout.map.hit(doc.text(), 0, here.x + 3.0, y);
    assert_eq!(hit(here.top + 4.0), Some(Hit::Text(0)));
    assert_eq!(
        hit(here.top + 24.0),
        Some(Hit::File("parts/one.typ".into()))
    );
}

#[test]
fn nested_clips_and_masks_are_drawn() {
    // Large rectangles cut to shape three times, as heraldry programs do.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
<clipPath id="shield"><path d="M5 5H95V95H5Z"/></clipPath>
<clipPath id="animal"><path d="M20 20H80V80H20Z"/></clipPath>
<mask id="coat"><path d="M30 30H70V70H30Z" fill="#fff"/></mask>
<g clip-path="url(#shield)"><rect x="-1000" y="-1000" width="2000" height="2000" fill="#00f"/>
<g clip-path="url(#animal)"><g mask="url(#coat)">
<rect x="-1000" y="-1000" width="2000" height="2000" fill="#f00"/></g></g></g></svg>"##;
    let folder = std::env::temp_dir().join(format!("scrptor-svg-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("shield.svg"), svg).unwrap();
    let path = folder.join("document.typ");
    let text = "#set page(width: 100pt, height: 100pt, margin: 0pt)\n#image(\"shield.svg\")";
    let layout = Engine::new(Some(&path)).layout(&Document::new(text));
    std::fs::remove_dir_all(&folder).unwrap();
    let image = scrptor::engine::render(&layout.unwrap().document.pages()[0], 1.0);
    let color = |x: usize, y: usize| {
        let start = (y * image.width as usize + x) * 4;
        <[u8; 3]>::try_from(&image.data.as_ref()[start..start + 3]).unwrap()
    };
    assert_eq!(color(50, 50), [255, 0, 0], "the animal");
    assert_eq!(color(10, 50), [0, 0, 255], "the shield");
}

#[test]
fn the_caret_where_lines_are_broken() {
    let mut engine = Engine::new(None);
    let rules = "#set page(width: 100pt, margin: 10pt)\n#set text(hyphenate: true, lang: \"en\")\n";
    let text = format!("{rules}The extraordinary representation of incomprehensible things");
    let layout = engine.layout(&Document::new(&text)).unwrap();
    let map = &layout.map;
    let start = rules.len();
    let tops: Vec<f32> = map.cells(0).iter().map(|c| c.top).collect();
    assert!(tops.iter().any(|top| *top > tops[0]), "more lines");
    // From the start to the end with the right arrow, never up and never still.
    let mut spot = map.locate(&text, start, None).unwrap();
    for offset in start + 1..=text.len() {
        let next = map.locate(&text, offset, Some(spot)).unwrap();
        assert!(next != spot, "still at {:?}", &text[start..offset]);
        assert!(next.top >= spot.top, "up at {:?}", &text[start..offset]);
        spot = next;
    }
    // The hyphen has no letters of its own: after the first letter of the line below the
    // caret is on that line, also when nothing says where it was.
    let mut divided = 0;
    for pair in map
        .cells(0)
        .windows(2)
        .filter(|p| p[1].top > p[0].top + 3.0)
    {
        if pair[0].range.is_empty() {
            divided += 1;
            let first = pair[1].range.clone();
            assert_eq!(pair[0].range.end, first.start);
            let spot = map.locate(&text, first.end, None).unwrap();
            assert_eq!(spot.top, pair[1].top, "{:?}", &text[start..first.end]);
        }
    }
    assert!(divided > 0, "a word is divided");
    // Home and End stay on their line, Down goes to the next one.
    let mut line = map.locate(&text, start, None).unwrap();
    while let Some((_, below)) = map.step(&text, line, line.x, true) {
        assert!(below.top > line.top);
        for end in [false, true] {
            let offset = map.line_edge(&text, below, end, &(0..text.len())).unwrap();
            let edge = map.locate(&text, offset, Some(below)).unwrap();
            assert_eq!(edge.top, below.top, "{:?}", &text[start..offset]);
        }
        line = below;
    }
}

/// The words where the caret goes from a text, line after line, down or up.
fn lines_met(text: &str, from: &str, down: bool) -> Vec<String> {
    let mut engine = Engine::new(None);
    let layout = engine.layout(&Document::new(text)).unwrap();
    let map = &layout.map;
    let mut spot = map.locate(text, text.find(from).unwrap(), None).unwrap();
    let x = spot.x;
    let mut met = Vec::new();
    while let Some((offset, next)) = map.step(text, spot, x, down) {
        assert!(met.len() < 100, "it does not end: {met:?}");
        let word = |c: char| c.is_alphanumeric();
        let start = text[..offset].trim_end_matches(word).len();
        met.push(text[start..].chars().take_while(|c| word(*c)).collect());
        spot = next;
    }
    met
}

#[test]
fn the_arrows_stay_in_their_column() {
    let text = "#set page(width: 200pt, height: 100pt, margin: 10pt, columns: 2)\n\
        #set par(spacing: 8pt)\n\
        a1 \\ a2#footnote[f1]\n\n#v(3pt)\n\na3\n#colbreak()\n\
        b1\n\nb2 \\ b3\n#colbreak()\n\
        c1 \\ c2\n#colbreak()\nd1 \\ d2";
    let down = ["a2", "a3", "f1", "b1", "b2", "b3", "c1", "c2", "d1", "d2"];
    assert_eq!(lines_met(text, "a1", true), down);
    let up = ["d1", "c2", "c1", "b3", "b2", "b1", "f1", "a3", "a2", "a1"];
    assert_eq!(lines_met(text, "d2", false), up);

    // Home, End and the mouse too.
    let mut engine = Engine::new(None);
    let layout = engine.layout(&Document::new(text)).unwrap();
    let map = &layout.map;
    let at = |s: &str| text.find(s).unwrap();
    let [first, other] = ["a1", "b1"].map(|s| map.locate(text, at(s), None).unwrap());
    assert_eq!(first.top, other.top);
    let all = 0..text.len();
    assert_eq!(map.line_edge(text, first, true, &all), Some(at("a1") + 2));
    assert_eq!(map.line_edge(text, other, false, &all), Some(at("b1")));
    // Below the last line on the right there is text on the left only.
    let note = map.locate(text, at("f1"), None).unwrap();
    let hit = map.hit(text, 0, other.x + 3.0, note.top + 1.0);
    assert!(
        matches!(hit, Some(Hit::Text(o)) if o >= at("b3")),
        "{hit:?}"
    );
}

#[test]
fn a_title_across_the_page() {
    // Also from the middle of a centred text.
    for wrapped in [false, true] {
        let rules = "#set page(width: 200pt, height: 100pt, margin: 10pt, columns: 2)\n";
        let body = "a1 \\ a2\n#colbreak()\nb1 \\ b2";
        let text = match wrapped {
            true => format!("{rules}#align(center)[TT\n\nx1]\n\n{body}"),
            false => format!("{rules}TT\n\nx1\n\n{body}"),
        };
        let mut doc = Document::new(&text);
        doc.set_caret(text.find("TT").unwrap() + 1, false);
        doc.set_columns(scrptor::model::ACROSS).unwrap();
        let text = doc.text().to_owned();
        let layout = Engine::new(None).layout(&doc).unwrap();
        assert_eq!(layout.document.pages().len(), 1);
        let spot = |s: &str| {
            let at = text.find(s).unwrap();
            layout.map.locate(&text, at, None).unwrap()
        };
        assert!(spot("TT").top < spot("x1").top && spot("TT").top < spot("b1").top);
        let hit = layout
            .map
            .hit(&text, 0, spot("TT").x + 1.0, spot("TT").top + 2.0);
        assert!(matches!(hit, Some(Hit::Text(_))), "{hit:?}");
        let met = lines_met(&text, "TT", true);
        assert_eq!(met, ["x1", "a1", "a2", "b1", "b2"], "{text}");
    }
}

#[test]
fn a_title_over_the_columns() {
    let text = "#set page(width: 200pt, height: 200pt, margin: 10pt)\n\
        A title as wide as the whole of the page\n\n\
        #columns(2)[a1 \\ a2 \\ a3 #colbreak() b1 \\ b2]\n\n\
        end of it, also as wide as the page is";
    let met = lines_met(text, "A title", true);
    assert_eq!(met, ["a1", "a2", "a3", "b1", "b2", "end"]);
}

#[test]
fn beside_a_title_and_between_the_columns() {
    // A centred title is above the space between the columns.
    let text = "#set page(width: 200pt, height: 200pt, margin: 10pt, columns: 2)\n\
        #place(top + center, scope: \"parent\", float: true)[Title]\n\n\
        a1 \\ a2 \\ a3 \\ a4 #colbreak() b1 \\ b2";
    let layout = Engine::new(None).layout(&Document::new(text)).unwrap();
    let middle = |s: &str| {
        let spot = layout.map.locate(text, text.find(s).unwrap(), None);
        spot.map(|s| (s.top + s.bottom) / 2.0).unwrap()
    };
    let end = |s: &str| text.find(s).unwrap() + s.len();
    for (x, line, place) in [
        (20.0, "Title", end("[")),
        (180.0, "Title", end("Title")),
        (80.0, "a2", end("a2")),
        (101.0, "a2", end("a3 \\ a4 #colbreak() b1 \\ ")),
        (198.0, "a2", end("b2")),
        // Under the end of the second column.
        (150.0, "a4", end("b2")),
    ] {
        let hit = layout.map.hit(text, 0, x, middle(line));
        assert_eq!(hit, Some(Hit::Text(place)), "at {x}, beside {line}");
    }
}

#[test]
fn an_abstract_beside_a_column() {
    let text = "#set page(width: 200pt, height: 200pt, margin: 10pt, columns: 2)\n\
        #show: rest => [s1 \\ s2 \\ s3 \\ #rest]\n\n\
        a1 \\ a2 #colbreak() b1 \\ b2 \\ b3 \\ b4";
    let all = ["s2", "s3", "a1", "a2", "b1", "b2", "b3", "b4"];
    assert_eq!(lines_met(text, "s1", true), all);
}

#[test]
fn the_cells_of_a_table_are_not_columns() {
    let text = "#set page(width: 200pt, height: 200pt, margin: 10pt)\n\
        #table(columns: 2, [a1 \\ a2 \\ a3], [b1 \\ b2], [c1], [d1])\n\nend";
    assert_eq!(lines_met(text, "a1", true), ["a2", "a3", "c1", "end"]);
    assert_eq!(
        lines_met(text, "b1", true)[..3],
        ["b2", "a3", "d1"].map(String::from)[..]
    );
}

#[test]
fn a_bold_word_at_the_start_of_a_line() {
    let mut engine = Engine::new(None);
    for bold in ["*bold*", "#emph[bold]", "*_bold_*", "#text(red)[*bold*]"] {
        let text =
            format!("#set page(width: 100pt, margin: 10pt)\nSome words, long {bold} ones after");
        let mut doc = Document::new(&text);
        let layout = engine.layout(&doc).unwrap();
        let word = text.find("bold]").or(text.find("bold")).unwrap();
        let spot = layout.map.locate(&text, word + 1, None).unwrap();
        doc.set_caret(word, false);
        let start = layout.map.locate(&text, doc.caret(), None).unwrap();
        assert_eq!(start.top, spot.top, "{bold}");
        assert!((start.x - 10.0).abs() < 0.5, "{bold}: it starts the line");
    }
}

#[test]
fn a_note_that_ends_in_the_next_column() {
    let text = "#set page(width: 200pt, height: 100pt, margin: 10pt, columns: 2)\n\
        #set par(spacing: 6pt)\na1\n\na2#footnote[f1 \\ f2 \\ f3 \\ f4 \\ f5 \\ f6] w2\n\n\
        a3\n\na4\n\na5";
    let met = lines_met(text, "a1", true);
    let place = |s: &str| met.iter().position(|m| m == s);
    assert!(
        place("a2") < place("a3") && place("a3") < place("a4"),
        "{met:?}"
    );
    assert_eq!(met.len(), 10, "{met:?}");
}

#[test]
fn a_short_note_is_not_a_column() {
    let text = "#set page(width: 200pt, height: 200pt, margin: 10pt)\n\
        One line that is long, with a note#footnote[n1] in it\n\nOther line.";
    assert_eq!(lines_met(text, "One", true), ["Other", "n1"]);
    assert_eq!(lines_met(text, "One", true).len(), 2);
}

#[test]
fn the_arrows_leave_out_the_headers() {
    let mut engine = Engine::new(None);
    let text = "#set page(header: [Top])\n#set list(marker: [x])\n\nOne\n\n- Two";
    let layout = engine.layout(&Document::new(text)).unwrap();
    let map = &layout.map;
    let one = map.locate(text, text.find("One").unwrap(), None).unwrap();
    assert_eq!(map.vertical(text, one, one.x, false), None);
    let header = map.locate(text, text.find("Top").unwrap(), None).unwrap();
    assert!(map.vertical(text, header, header.x, true).is_some());
    // The sign of the lists is not text to write in.
    let sign = text.find("[x]").unwrap() + 1;
    assert_eq!(map.locate(text, sign, None), None);
}

#[test]
fn the_borders_of_the_columns_are_carried() {
    let mut engine = Engine::new(None);
    let mut carried = |text: &str, column: usize, by: f32| {
        let mut doc = Document::new(text);
        let layout = engine.layout(&doc).unwrap();
        let cell = &layout.map.cells(0)[0];
        let y = (cell.top + cell.bottom) / 2.0;
        // The lines from left to right.
        let mut borders: Vec<_> = (0..600)
            .filter_map(|x| layout.map.border(0, x as f32, y, 0.6))
            .collect();
        borders.dedup_by_key(|b| b.column);
        assert_eq!(borders.len(), borders[0].widths.len(), "{text}");
        doc.carry_border(&borders[column], by).unwrap();
        doc.text().to_owned()
    };
    // Two shares of the page, as in the tables of the editor.
    let text = "#figure(table(\n  columns: (1fr, 1fr),\n  [a], [b],\n))";
    let wider = text.replace("(1fr, 1fr)", "(1.5fr, 0.5fr)");
    // A half of a column: the page has 21 cm, with margins of 2.5.
    let half = 16.0 / 4.0 * 72.0 / 2.54;
    assert_eq!(carried(text, 0, half), wider);
    // The other column takes what is left.
    let text = "#table(columns: (3cm, 1fr), [a], [b])";
    let back = carried(text, 0, 72.0 / 2.54);
    assert_eq!(back, "#table(columns: (4cm, 1fr), [a], [b])");
    // At the edge the table gets narrower, and the first column stays as it was.
    let text = "#table(columns: (3cm, 4cm), [a], [b])";
    let edge = carried(text, 1, -72.0 / 2.54);
    assert_eq!(edge, "#table(columns: (3cm, 3cm), [a], [b])");
    // Never narrower than a letter.
    let least = carried(text, 0, -500.0);
    assert_eq!(least, "#table(columns: (0.5cm, 6.5cm), [a], [b])");
    let number = carried("#table(columns: 2, [aaaa], [b])", 0, 72.0 / 2.54);
    assert!(number.starts_with("#table(columns: ("), "{number}");
}

/// Carries the first border of the first table by some points, as the mouse does.
fn carry_first(doc: &mut Document, by: f32) -> scrptor::map::Border {
    let layout = Engine::new(None).layout(doc).unwrap();
    let cell = &layout.map.cells(0)[0];
    let y = (cell.top + cell.bottom) / 2.0;
    let borders = (0..600).filter_map(|x| layout.map.border(0, x as f32, y, 0.6));
    let mut border = borders.min_by_key(|b| b.column).unwrap();
    layout.map.measure_words(doc.text(), &mut border);
    doc.carry_border(&border, by).unwrap();
    border
}

#[test]
fn a_border_stops_at_the_longest_word() {
    for columns in [
        "2",
        "(auto, auto)",
        "(8cm, auto)",
        "(1fr, 1fr)",
        "(auto, 1fr)",
    ] {
        for by in [900.0, -900.0] {
            let table = "[a hippopotamus], [some thermometers, _photo_*graphs*], [b], [c]";
            let mut doc = Document::new(&format!("#table(columns: {columns}, {table})"));
            carry_first(&mut doc, by);
            // No letter of a column is over the border of the next one, or beyond the last.
            let layout = Engine::new(None).layout(&doc).unwrap();
            let y = layout.map.cells(0)[0].top + 2.0;
            let mut lines: Vec<f32> = (0..700)
                .filter_map(|x| layout.map.border(0, x as f32, y, 0.6))
                .map(|b| b.x)
                .collect();
            lines.dedup();
            let split = doc.text().find("[some").unwrap();
            for cell in layout.map.cells(0) {
                let first = cell.range.start < split
                    || cell.range.start > doc.text().find("[b]").unwrap()
                        && cell.range.start < doc.text().find("[c]").unwrap();
                let end = lines[usize::from(!first)];
                assert!(
                    cell.x1 < end - 1.0,
                    "{} by {by}: {cell:?} {lines:?}",
                    doc.text()
                );
            }
            // And it went as far as it could.
            let text = doc.text().to_owned();
            assert!(!text.contains(&format!("columns: {columns},")), "{text}");
        }
    }
}

#[test]
fn empty_cells_are_seen_in_a_selection() {
    let text = "#table(columns: 2, [a], [], [], [b])";
    let mut doc = Document::new(text);
    doc.set_caret(text.find("a]").unwrap(), false);
    doc.set_caret(text.find("b]").unwrap() + 1, true);
    let layout = Engine::new(None).layout(&doc).unwrap();
    let ranges = doc.selected_ranges();
    assert_eq!(ranges.len(), 4);
    for range in &ranges {
        let seen = layout.map.highlight(0, range);
        assert!(seen.len() == 1 && seen[0].x1 > seen[0].x0, "{range:?}");
    }
}

#[test]
fn the_map_of_a_full_page_is_quick() {
    // The time follows the number of letters, and not its square.
    let time = |words: usize| {
        let text = "#set page(height: auto)\n\n".to_owned() + &"stone water ".repeat(words);
        let mut world = scrptor::world::EditorWorld::new(None, scrptor::world::load_fonts());
        world.set_text(&text);
        let document = typst::compile(&world).output.expect("compiles");
        let times = (0..5).map(|_| {
            let start = std::time::Instant::now();
            scrptor::map::PageMap::new(&document, &world.active_source().unwrap(), Vec::new());
            start.elapsed().as_secs_f64()
        });
        times.fold(f64::MAX, f64::min)
    };
    let (short, long) = (time(500), time(4000));
    assert!(
        long < 24.0 * short,
        "8 times the letters: {short} s, {long} s"
    );
}

#[test]
fn the_arrows_never_go_around_in_circles() {
    let mut engine = Engine::new(None);
    for text in [
        // The second heading is in the list twice: its words lead back to the first page.
        "= \"a#h(1cm)\" b\n\n#pagebreak()\n\n= c#align(bottom)[] d\n\n#outline()\n\n#align(right)[== e]",
        "#align(center + bottom)[== #underline[_1\\. - a1\\. _c_\\@\\[1\\.#h(1.25cm)=-$x$+ \\[\"#h(1.25cm)\\##h(1.25cm)\"  _]]\n\n#pagebreak()\n\n= \\]#align(bottom)[] \\]\\[\\@t\\]a\\*\\*b\\*\n\n#outline()\n\n#align(right)[== *\\\\ *b*\\*\\@t`d`= \\@t\\\\*]",
        "#set page(columns: 2)\n#outline()\n\n= One#footnote[x]\n\ntext\n\n= Two\n\n#table(columns: 2, [a], [b \\ c \\ d])",
    ] {
        let doc = Document::new(text);
        let layout = engine.layout(&doc).expect("compiles");
        let pages = 0..layout.document.pages().len();
        for cell in pages
            .flat_map(|page| layout.map.cells(page))
            .filter(|c| c.editable)
        {
            let start = layout.map.locate(text, cell.range.start, None).unwrap();
            for down in [true, false] {
                let mut spot = start;
                let mut seen = Vec::new();
                while let Some((_, at)) = layout.map.step(text, spot, start.x, down) {
                    assert!(
                        !seen.contains(&at),
                        "{text:?} from {:?}, {down}",
                        cell.range
                    );
                    seen.push(at);
                    spot = at;
                }
            }
        }
    }
}

/// A selection made with the mouse goes over what is written by code.
#[test]
fn a_selection_gets_to_the_words_made_by_code() {
    let mut engine = Engine::new(None);
    let text = "#set page(header: [Top #lorem(3)])\nStart\n\n#lorem(60)\n\n#lorem(50)\n\nEnd";
    let mut doc = Document::new(text);
    let layout = engine.layout(&doc).unwrap();
    let code = |words: &str| {
        let start = text.find(words).unwrap();
        start..start + words.len()
    };
    let (first, second) = (code("#lorem(60)"), code("#lorem(50)"));
    let cells = layout.map.cells(0);
    let last = |code: &std::ops::Range<usize>| {
        let cell = cells.iter().rfind(|c| c.range == *code).unwrap();
        (cell.x1 + 60.0, (cell.top + cell.bottom) / 2.0)
    };
    let reached = |doc: &Document, at| layout.map.reached(text, 0, at, |code| doc.is_object(code));
    // On the words, and in the white at the end of their last line.
    let (x, y) = last(&first);
    assert_eq!(reached(&doc, (x - 65.0, y)), Some(first.clone()));
    assert_eq!(reached(&doc, (x, y)), Some(first.clone()));
    assert_eq!(reached(&doc, last(&second)), Some(second.clone()));
    // Down, up, and to a place in the text.
    doc.select_between(&first, &second);
    assert_eq!(doc.selection(), Some(first.start..second.end));
    doc.select_between(&second, &first);
    assert_eq!(doc.selection(), Some(first.start..second.end));
    assert_eq!(doc.caret(), first.start);
    let end = text.len();
    doc.select_between(&first, &(end..end));
    assert_eq!(doc.selection(), Some(first.start..end));
    let start = text.find("Start").unwrap();
    doc.select_between(&second, &(start..start));
    assert_eq!(doc.selection(), Some(start..second.end));
    // The header is made by a rule: it is not part of the text that is selected.
    let header = code("#lorem(3)");
    if let Some(cell) = cells.iter().find(|c| c.range == header) {
        let at = (cell.x0 + 1.0, (cell.top + cell.bottom) / 2.0);
        assert_ne!(reached(&doc, at), Some(header));
    }
}

#[test]
fn the_arrows_stop_at_an_empty_item() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("- a\n- \n+ c\n  + \n\nEnd");
    doc.set_caret(doc.text().len(), false);
    let layout = engine.layout(&doc).unwrap();
    let mut from = layout.map.locate(doc.text(), doc.caret(), None).unwrap();
    let mut stops = Vec::new();
    while let Some((at, next)) = layout.map.step(doc.text(), from, from.x, false) {
        stops.push(at);
        from = next;
    }
    assert_eq!(stops, [15, 10, 6, 2]);
    assert_eq!(doc.text().split_at(15).1, "\n\nEnd");
}

#[test]
fn the_caret_before_a_note_after_a_space() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("Body #footnote[x] text");
    doc.set_caret(5, false);
    let place = spot(&mut engine, &doc);
    doc.set_caret(1, false);
    let line = spot(&mut engine, &doc);
    assert_eq!((place.page, place.top), (line.page, line.top));
}

#[test]
fn the_margin_selects_the_line_beside() {
    let mut engine = Engine::new(None);
    let words = "Many words for the lines, one after the other. ".repeat(5);
    let text = format!(
        "{words}\n\n#align(center)[Title]\n\n- An item with $x^2$ and a note#footnote[Small.]\n\n#table(\n  columns: 2,\n  [a], [b \\\n  c],\n  [d], [e],\n)\n\n#lorem(3)\n\nEnd"
    );
    let doc = Document::new(&text);
    let layout = engine.layout(&doc).unwrap();
    let map = &layout.map;
    let line = |place: usize, lines: f32| {
        let spot = map.locate(&text, place, None).unwrap();
        let y = (spot.top + spot.bottom) / 2.0 + lines * 17.0;
        let around = |place| doc.text_around_place(place);
        let line = map.line_beside(
            &text,
            0,
            (30.0, y),
            around,
            |c| doc.is_object(c),
            |end| doc.after_notes(end),
        );
        let line = doc.whole_row(line.expect("a line"));
        text[line].to_owned()
    };
    let at = |words: &str| text.find(words).unwrap();
    // The first lines of a paragraph, with the space where they are broken.
    let first = line(0, 0.0);
    assert!(words.starts_with(&first) && first.ends_with(' ') && first.len() > 60);
    let second = line(0, 1.0);
    assert!(words[first.len()..].starts_with(&second), "{second}");
    assert_eq!(line(at("Title"), 0.0), "Title");
    assert_eq!(
        line(at("An item"), 0.0),
        "An item with $x^2$ and a note#footnote[Small.]"
    );
    assert_eq!(line(at("Small."), 0.0), "Small.");
    // A row of a table has all its cells.
    assert_eq!(line(at("c],"), 0.0), "a], [b \\\n  c");
    assert_eq!(line(at("e],"), 0.0), "d], [e");
    let boxed = map
        .cells(0)
        .iter()
        .find(|c| text[c.range.clone()].contains("lorem(3)"));
    let middle = boxed.map(|c| (c.top + c.bottom) / 2.0).expect("the words");
    let around = |place| doc.text_around_place(place);
    let object = |c: &std::ops::Range<usize>| doc.is_object(c);
    let line = map.line_beside(&text, 0, (30.0, middle), around, object, |end| end);
    assert!(text[line.unwrap()].ends_with("lorem(3)"));
    // The margin is at the left of the text, and not close to its letters.
    assert!(map.in_margin(0, 40.0, 70.8) && !map.in_margin(0, 68.0, 70.8));
    assert!(!map.in_margin(0, 40.0, 20.0));
}
