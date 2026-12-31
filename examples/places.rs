//! Measures how long a key takes to show up in each kind of place of an invented long
//! document with notes, citations, references, lists and tables: with the preview of the
//! paragraph where there is one, and with the complete layout elsewhere.
//!
//! Usage: `cargo run --example places [chapters [columns]]`; a chapter is about three pages.

use std::sync::Arc;
use std::time::{Duration, Instant};

use scrptor::engine::{Engine, render};
use scrptor::model::Document;
use scrptor::quick::{Base, Quick};
use scrptor::search::Query;
use scrptor::spelling::Speller;
use scrptor::syntax::Style;

/// The kinds of places, with words that are only there.
const PLACES: [(&str, &str); 12] = [
    ("plain paragraph", "plainly"),
    ("paragraph with a note", "noted"),
    ("paragraph with a citation", "cited"),
    ("paragraph with a reference", "referred"),
    ("paragraph with a formula", "computed"),
    ("paragraph with a link", "linked"),
    ("inside a note", "inwardly"),
    ("list", "listed"),
    ("numbered list", "numbered"),
    ("quote", "quoted"),
    ("cell of a table", "tabled"),
    ("heading", "Chapter"),
];

fn words(count: usize, n: &mut usize) -> String {
    let words = [
        "mountain", "path", "water", "light", "café", "walking", "stone", "wind", "evening", "long",
    ];
    let mut text = String::new();
    for _ in 0..count {
        *n = (*n * 31 + 17) % 10_007;
        text += words[*n % words.len()];
        text.push(' ');
    }
    text
}

fn sample(chapters: usize, columns: usize) -> String {
    let mut text = format!(
        "#set page(paper: \"a4\", numbering: \"1\", columns: {columns})\n#set text(lang: \"en\")\n#set par(justify: true)\n#set heading(numbering: \"1.1\")\n\n#outline()\n\n"
    );
    let mut n = 7;
    for c in 1..=chapters {
        let mut w = |count| words(count, &mut n);
        text += &format!("= Chapter {c} <chapter-{c}>\n\n");
        for _ in 0..3 {
            text += &format!("{}plainly {}end.\n\n", w(60), w(60));
        }
        text += &format!(
            "{}noted {}end#footnote[An invented note, {}inwardly so.] and {}end.\n\n",
            w(40),
            w(20),
            w(8),
            w(30)
        );
        text += &format!(
            "{}cited {}as in @invented and {}end.\n\n",
            w(40),
            w(20),
            w(30)
        );
        text += &format!(
            "{}referred {}as in @chapter-{} and {}end.\n\n",
            w(40),
            w(20),
            c.max(2) - 1,
            w(30)
        );
        text += &format!("{}computed $x^2 + y_1$ {}end.\n\n", w(30), w(40));
        text += &format!(
            "{}linked #link(\"https://example.org\")[here] {}end.\n\n",
            w(30),
            w(40)
        );
        text += &format!("- {}\n- {}listed {}\n- {}\n\n", w(12), w(15), w(12), w(8));
        text += &format!("+ {}\n+ {}numbered {}\n+ {}\n\n", w(12), w(15), w(12), w(8));
        text += &format!("#quote(block: true)[{}quoted {}]\n\n", w(15), w(15));
        text += &format!(
            "#table(\n  columns: 3,\n  [{}], [tabled], [{}],\n  [one], [two], [three],\n)\n\n",
            w(2),
            w(2)
        );
        for _ in 0..3 {
            text += &format!("{}{}end.\n\n", w(60), w(60));
        }
    }
    text + "#bibliography(\"sources.yml\")\n"
}

fn middle(times: &mut [Duration]) -> f64 {
    times.sort();
    times[times.len() / 2].as_secs_f64() * 1000.0
}

fn main() {
    let number = |at| std::env::args().nth(at).and_then(|a| a.parse().ok());
    let text = sample(number(1).unwrap_or(30), number(2).unwrap_or(1));
    let folder = std::env::temp_dir().join(format!("scrptor-places-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let source =
        "invented:\n  type: Book\n  title: An invented book\n  author: Nobody\n  date: 1990\n";
    std::fs::write(folder.join("sources.yml"), source).expect("written");
    let main = folder.join("main.typ");
    std::fs::write(&main, &text).expect("written");

    let mut engine = Engine::new(Some(&main));
    let start = Instant::now();
    let pages = engine
        .layout_text(&text, Vec::new())
        .expect("compiles")
        .document
        .pages()
        .len();
    println!(
        "{pages} pages, first layout {:.0} ms\n{:<30}{:>9}{:>9}{:>9}{:>12}",
        start.elapsed().as_secs_f64() * 1000.0,
        "ms",
        "edit",
        "layout",
        "preview",
        "previews"
    );
    for (name, word) in PLACES {
        let from = text.len() / 2;
        let (mut edit, mut layout, mut quick, mut asked) = (vec![], vec![], vec![], 0);
        // More places, because a paragraph across two pages has no preview.
        for (at, _) in text[from..]
            .match_indices(&format!("{word} "))
            .take(6)
            .chain(text[from..].match_indices(&format!("{word}]")).take(6))
        {
            let mut doc = Document::new(&text);
            doc.set_caret(from + at + word.len(), false);
            let mut previews = Quick::new(Some(&main));
            let mut last = Arc::new(engine.layout(&doc).expect("compiles"));
            for ch in "abc".chars() {
                let page = last
                    .map
                    .locate(doc.text(), doc.caret(), None)
                    .expect("seen")
                    .page;
                previews.set_base(Base {
                    text: doc.text().to_owned(),
                    images: vec![(page, render(&last.document.pages()[page], 2.0))],
                    layout: last.clone(),
                    scale: 2.0,
                });
                let t = Instant::now();
                doc.insert(&ch.to_string()).expect("typed");
                edit.push(t.elapsed());
                asked += 1;
                let t = Instant::now();
                if previews
                    .preview(doc.text(), doc.caret(), &doc.layout_text().1)
                    .is_some()
                {
                    quick.push(t.elapsed());
                }
                let t = Instant::now();
                last = Arc::new(engine.layout(&doc).expect("compiles"));
                layout.push(t.elapsed());
            }
        }
        let count = quick.len();
        let shown = match count {
            0 => "-".to_owned(),
            _ => format!("{:.1}", middle(&mut quick)),
        };
        println!(
            "{name:<30}{:>9.1}{:>9.1}{shown:>9}{:>12}",
            middle(&mut edit),
            middle(&mut layout),
            format!("{count}/{asked}")
        );
    }

    println!("commands in the middle");
    let mut doc = Document::new(&text);
    let at = text.len() / 2 + text[text.len() / 2..].find("plainly").expect("there");
    doc.set_caret(at, false);
    type Command = fn(&mut Document);
    let commands: [(&str, Command); 7] = [
        ("Enter", |d| {
            let _ = d.enter();
        }),
        ("Backspace", |d| {
            let _ = d.backspace();
        }),
        ("bold of a word", |d| {
            let at = d.caret();
            d.select(&(at..at + 7));
            let _ = d.toggle(Style::Bold);
        }),
        ("paste of a page", |d| {
            let _ = d.paste_plain(&"An invented line of words, pasted.\n\n".repeat(40));
        }),
        ("Undo of the paste", |d| {
            let _ = d.undo();
        }),
        ("Undo of the bold", |d| {
            let _ = d.undo();
        }),
        ("Redo of the bold", |d| {
            let _ = d.redo();
        }),
    ];
    for (name, run) in commands {
        let t = Instant::now();
        run(&mut doc);
        let edit = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        engine.layout(&doc).expect("compiles");
        println!(
            "{name:<30}{edit:>9.1}{:>9.1}",
            t.elapsed().as_secs_f64() * 1000.0
        );
    }
    if std::env::args().nth(3).is_none() {
        whole(&text);
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// What the window asks of the whole document while one writes, and find and replace.
fn whole(text: &str) {
    println!("on the whole document");
    let mut doc = Document::new(text);
    let time = |name: &str, run: &mut dyn FnMut() -> usize| {
        let t = Instant::now();
        let count = run();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        println!("{name:<30}{ms:>9.1}  {count}");
    };
    time("words", &mut || doc.words());
    time("headings", &mut || doc.places().len());
    time("state of the toolbar", &mut || {
        let styles = [Style::Bold, Style::Italic].map(|s| usize::from(doc.has_style(s)));
        doc.alignment();
        doc.list_kind();
        doc.size();
        doc.table_lines();
        doc.placement(None);
        doc.link();
        doc.position();
        doc.in_table();
        doc.has_table_header();
        styles[0] + doc.heading_level() + doc.columns()
    });
    time("text to lay out", &mut || doc.layout_text().0.len());
    let base = std::env::temp_dir().join(format!("scrptor-words-{}", std::process::id()));
    let (aff, dic) = (base.with_extension("aff"), base.with_extension("dic"));
    std::fs::write(&aff, "SET UTF-8\n").expect("written");
    std::fs::write(&dic, "4\nmountain\npath\nwater\nlight\n").expect("written");
    let speller = Speller::new(&aff, &dic, &base).expect("a dictionary");
    time("wrong words", &mut || doc.misspelled(&speller).len());
    time("wrong words again", &mut || doc.misspelled(&speller).len());
    for file in [&aff, &dic] {
        let _ = std::fs::remove_file(file);
    }
    let query = Query {
        text: "stone".into(),
        ..Query::default()
    };
    time("find", &mut || doc.find(&query).len());
    time("find the next one", &mut || {
        doc.find_next(&query, false).map_or(0, |f| f.1)
    });
    time("replace all", &mut || {
        doc.replace_all(&query, "rock").unwrap_or(0)
    });
    time("undo of it", &mut || usize::from(doc.undo()));
}
