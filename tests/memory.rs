//! How much Typst keeps of what it has laid out. Alone in its program, because it is the
//! memory of the whole process that is measured.

#[path = "../examples/invented/mod.rs"]
mod invented;

use std::time::{Duration, Instant};

use scrptor::engine::{Engine, give_back_memory, held_memory};
use scrptor::model::Document;

#[test]
fn writing_does_not_fill_the_memory_and_mistakes_do_not_slow_it_down() {
    // Nothing to read from disk.
    let text = invented::sample(20, 1);
    let text = text
        .replace("@invented", "the book")
        .replace("#bibliography(\"sources.yml\")", "");
    let mut engine = Engine::new(None);
    let mut doc = Document::new(&text);
    let at = text.len() / 2 + text[text.len() / 2..].find("noted ").unwrap() + 5;
    doc.set_caret(at, false);
    let mut time = |doc: &Document, broken: bool| -> Duration {
        let (text, stand_ins) = doc.layout_text();
        let start = Instant::now();
        let (_, problem) = engine.layout_anyway(&text, stand_ins).unwrap();
        assert_eq!(problem.is_some(), broken);
        start.elapsed()
    };
    let first = time(&doc, false);
    let opened = held_memory().unwrap();
    for _ in 0..15 {
        doc.insert("a").unwrap();
        time(&doc, false);
    }
    let written = held_memory().unwrap();
    // It was six times as much when the results of ten layouts were kept.
    assert!(
        written < opened * 3,
        "{written} MB, and {opened} just opened"
    );

    // Code that does not work takes two compilations, and the first one lays out nothing.
    let mut slowest = Duration::ZERO;
    for with in ["#nothing", "#nothin", "#nothi"] {
        let broken = text[..at].to_owned() + " " + with + &text[at..];
        slowest = slowest.max(time(&Document::new(&broken), true));
    }
    assert!(
        slowest < first * 3 / 5,
        "{slowest:?}, and {first:?} at first"
    );

    // What is no longer used goes back to the system.
    let before = held_memory().unwrap();
    drop(engine);
    comemo::evict(0);
    give_back_memory();
    let after = held_memory().unwrap();
    assert!(after < before / 2, "{after} MB of {before}");
}
