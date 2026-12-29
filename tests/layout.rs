//! The map between page and text, on documents really laid out by Typst.

use editor_typ::engine::Engine;
use editor_typ::map::{Hit, Spot};
use editor_typ::model::Document;
use editor_typ::syntax::Style;

fn spot(engine: &mut Engine, doc: &Document) -> Spot {
    let layout = engine.layout(doc).expect("compiles");
    layout
        .map
        .locate(doc.text(), doc.caret(), None)
        .expect("caret is visible")
}

#[test]
fn every_character_can_be_clicked() {
    let mut engine = Engine::new(None);
    let doc = Document::new(
        "#set text(lang: \"it\")\n= Titolo\n\nPerché \"no\" -- uno *due* officina \\# fine.\n\n- voce",
    );
    let layout = engine.layout(&doc).unwrap();
    let cells = layout.map.cells(0);
    let seen: String = cells
        .iter()
        .filter(|c| c.editable)
        .map(|c| &doc.text()[c.range.clone()])
        .collect();
    assert_eq!(
        seen,
        "TitoloPerché \"no\" -- uno due officina \\# fine.voce"
    );
    for cell in cells.iter().filter(|c| c.editable) {
        let y = (cell.top + cell.bottom) / 2.0;
        let left = layout.map.hit(doc.text(), 0, cell.x0 + 0.05, y);
        assert_eq!(left, Some(Hit::Text(cell.range.start)));
    }
}

#[test]
fn caret_is_visible_where_typst_draws_nothing() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("uno\n\ndue");
    doc.set_caret(3, false);
    let first = spot(&mut engine, &doc);
    doc.enter().unwrap();
    let empty = spot(&mut engine, &doc);
    assert!(empty.top > first.top + 10.0, "{first:?} {empty:?}");
    assert!((empty.x - 70.87).abs() < 0.1, "{empty:?}");

    for text in ["ciao ", "= ", "- a\n- ", ""] {
        let mut doc = Document::new(text);
        doc.set_caret(text.len(), false);
        spot(&mut engine, &doc);
        assert_eq!(doc.text(), text, "the placeholder must not leak");
    }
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
    for ch in ["C", "i", "a", "o", " ", "\"", "m", "\"", " ", "#", "*"] {
        doc.insert(ch).unwrap();
        let now = spot(&mut engine, &doc);
        assert!(now.x > last.x, "{ch:?}: {last:?} -> {now:?}");
        last = now;
    }
}

#[test]
fn up_and_down() {
    let mut engine = Engine::new(None);
    let mut doc = Document::new("uno\n\ndue\n\n#pagebreak()\n\ntre");
    let layout = engine.layout(&doc).unwrap();
    let from = layout.map.locate(doc.text(), 1, None).unwrap();
    let due = layout.map.vertical(doc.text(), from, from.x, true).unwrap();
    assert_eq!(due, 6);
    let from = layout.map.locate(doc.text(), due, None).unwrap();
    let tre = layout.map.vertical(doc.text(), from, from.x, true).unwrap();
    assert_eq!(&doc.text()[tre..], "e");
    let from = layout.map.locate(doc.text(), tre, None).unwrap();
    assert_eq!(
        layout.map.vertical(doc.text(), from, from.x, false),
        Some(6)
    );
    doc.set_caret(6, false);
}

#[test]
fn line_edges() {
    let mut engine = Engine::new(None);
    let doc = Document::new("prima riga \\\nseconda riga");
    let layout = engine.layout(&doc).unwrap();
    let from = layout.map.locate(doc.text(), 3, None).unwrap();
    assert_eq!(layout.map.line_edge(doc.text(), from, true), Some(10));
    assert_eq!(layout.map.line_edge(doc.text(), from, false), Some(0));
    let from = layout.map.locate(doc.text(), 16, None).unwrap();
    assert_eq!(layout.map.line_edge(doc.text(), from, false), Some(13));
    assert_eq!(layout.map.line_edge(doc.text(), from, true), Some(25));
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
        ["#upper(\"str\")", "$x + y$", "`cod`"]
    );
}

#[test]
fn errors_are_reported() {
    let mut engine = Engine::new(None);
    let error = engine.layout(&Document::new("a #ignota b")).err().unwrap();
    assert!(error.contains("unknown variable"), "{error}");
}
