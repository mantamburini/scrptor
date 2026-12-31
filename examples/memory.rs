//! Measures how much memory is held while an invented long document is written, and how long
//! each key takes, with the same work as in the window: a preview and a complete layout.
//!
//! Usage: `cargo run --example memory [chapters [keys]]`; a chapter is about two pages.

mod invented;

use std::sync::Arc;
use std::time::{Duration, Instant};

use scrptor::engine::{Engine, give_back_memory, held_memory, render};
use scrptor::model::Document;
use scrptor::quick::{Base, Quick};

fn say(when: &str) {
    println!("{when:<20}{:>6} MB", held_memory().unwrap_or(0));
}

/// The median and the longest, in milliseconds.
fn times(times: &mut Vec<Duration>) -> String {
    times.sort();
    let (middle, last) = (times[times.len() / 2], times[times.len() - 1]);
    times.clear();
    format!("{} ms, at most {}", middle.as_millis(), last.as_millis())
}

fn main() {
    let number = |at| std::env::args().nth(at).and_then(|a| a.parse().ok());
    let text = invented::sample(number(1).unwrap_or(66), 1);
    let keys = number(2).unwrap_or(60);
    let folder = std::env::temp_dir().join(format!("scrptor-memory-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join("sources.yml"), invented::SOURCES).expect("written");
    let main = folder.join("main.typ");
    std::fs::write(&main, &text).expect("written");

    let mut engine = Engine::new(Some(&main));
    let mut previews = Quick::new(Some(&main));
    let mut doc = Document::new(&text);
    let middle = text.len() / 2;
    let at = middle + text[middle..].find("noted ").expect("there") + "noted".len();
    doc.set_caret(at, false);
    let mut last = Arc::new(engine.layout(&doc).expect("compiles"));
    println!("{} pages", last.document.pages().len());
    say("opened");
    let (mut quick, mut whole) = (Vec::new(), Vec::new());
    for key in 1..=keys {
        let caret = last.map.locate(doc.text(), doc.caret(), None);
        let page = caret.expect("seen").page;
        previews.set_base(Base {
            text: doc.text().to_owned(),
            images: vec![(page, render(&last.document.pages()[page], 2.0))],
            layout: last.clone(),
            scale: 2.0,
        });
        doc.insert(if key % 7 == 0 { " " } else { "a" })
            .expect("typed");
        let start = Instant::now();
        previews.preview(doc.text(), doc.caret(), &doc.layout_text().1);
        quick.push(start.elapsed());
        let start = Instant::now();
        last = Arc::new(engine.layout(&doc).expect("compiles"));
        whole.push(start.elapsed());
        if [5, 20, 60, 200, keys].contains(&key) {
            say(&format!("{key} keys"));
            println!("    preview {}", times(&mut quick));
            println!("    layout {}", times(&mut whole));
        }
    }
    let start = Instant::now();
    give_back_memory();
    let took = start.elapsed().as_millis();
    say("given back");
    println!("    in {took} ms");
    let _ = std::fs::remove_dir_all(&folder);
}
