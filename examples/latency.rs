//! Measures how long a keystroke takes to show up, on an invented long document.
//!
//! Usage: `cargo run --release --example latency [paragraphs [book]]`; with `book`, one file
//! against a project of ten chapters.

use std::sync::Arc;
use std::time::{Duration, Instant};

use scrptor::engine::{Engine, render};
use scrptor::map::PageMap;
use scrptor::model::Document;
use scrptor::project::Project;
use scrptor::quick::{Base, Quick};
use scrptor::world::{EditorWorld, load_fonts};

fn sample(paragraphs: usize) -> String {
    let words = [
        "mountain", "path", "water", "light", "café", "walking", "stone", "wind", "evening", "long",
    ];
    let mut text = String::from(
        "#set page(paper: \"a4\", numbering: \"1\")\n#set text(lang: \"en\")\n#set par(justify: true)\n#outline()\n\n",
    );
    let mut n = 7usize;
    for p in 0..paragraphs {
        if p % 12 == 0 {
            text += &format!("= Chapter {}\n\n", p / 12 + 1);
        }
        for w in 0..110 {
            n = (n * 31 + 17) % 10_007;
            let word = words[n % words.len()];
            text += &if w % 37 == 5 {
                format!("*{word}* ")
            } else {
                format!("{word} ")
            };
        }
        text += if p % 9 == 0 {
            "end#footnote[An invented note.].\n\n"
        } else {
            "end.\n\n"
        };
    }
    text
}

fn report(name: &str, times: &mut [Duration]) {
    times.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    println!(
        "{name:<34} median  {:6.1} ms   95% {:6.1} ms   max {:6.1} ms",
        ms(times[times.len() / 2]),
        ms(times[times.len() * 95 / 100]),
        ms(times[times.len() - 1]),
    );
}

/// Where the time goes: Typst itself or our map.
fn split(text: &str) {
    let mut world = EditorWorld::new(None, load_fonts());
    let (mut compile, mut map) = (vec![], vec![]);
    let at = text.len() / 2 + text[text.len() / 2..].find("mountain").expect("a word");
    for i in 0..9 {
        let edited = format!("{}{}{}", &text[..at], "a".repeat(i), &text[at..]);
        world.set_text(&edited);
        let t = Instant::now();
        let document = typst::compile(&world).output.expect("compiles");
        comemo::evict(10);
        if i > 0 {
            compile.push(t.elapsed());
        }
        let t = Instant::now();
        PageMap::new(&document, &world.active_source().unwrap(), Vec::new());
        map.push(t.elapsed());
    }
    report("Typst alone", &mut compile);
    report("map alone", &mut map);
}

/// The preview of the paragraph, shown before the complete layout.
fn preview(text: &str) {
    let mut engine = Engine::new(None);
    let layout = Arc::new(engine.layout_text(text, Vec::new()).expect("compiles"));
    let mut quick = Quick::new(None);
    // The first paragraph after the middle that is all on one page.
    let places = text[text.len() / 2..].match_indices("mountain ");
    let at = places
        .map(|(at, _)| text.len() / 2 + at)
        .find(|&at| {
            let page = layout.map.locate(text, at, None).expect("visible").page;
            quick.set_base(Base {
                text: text.to_owned(),
                images: vec![(page, render(&layout.document.pages()[page], 2.0))],
                layout: layout.clone(),
                scale: 2.0,
            });
            let edited = format!("{}a{}", &text[..at], &text[at..]);
            quick.preview(&edited, at + 1, &[]).is_some()
        })
        .expect("a preview");
    let mut times = vec![];
    for i in 1..20 {
        let edited = format!("{}{}{}", &text[..at], "a".repeat(i), &text[at..]);
        let t = Instant::now();
        quick.preview(&edited, at + i, &[]).expect("a preview");
        times.push(t.elapsed());
    }
    report("quick preview", &mut times);
}

/// The same text in one file and in a main file with ten chapters: each key in the middle
/// one.
fn book(paragraphs: usize) {
    const CHAPTERS: usize = 10;
    let text = sample(paragraphs);
    let (rules, body) = text.split_once("#outline()\n\n").expect("a start");
    let titles: Vec<_> = body.match_indices("= Chapter").map(|(at, _)| at).collect();
    let starts = (0..CHAPTERS).map(|i| titles[i * titles.len() / CHAPTERS]);
    let mut starts: Vec<_> = starts.collect();
    starts.push(body.len());
    let folder = std::env::temp_dir().join(format!("scrptor-latency-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let mut main_text = format!("{rules}#outline()\n\n");
    let mut chapters = vec![];
    for (i, part) in starts.windows(2).enumerate() {
        let path = folder.join(format!("{i}.typ"));
        std::fs::write(&path, &body[part[0]..part[1]]).expect("written");
        main_text += &format!("#include \"{i}.typ\"\n");
        chapters.push((path, body[part[0]..part[1]].to_owned()));
    }
    let main = folder.join("main.typ");
    std::fs::write(&main, &main_text).expect("written");
    let single = folder.join("single.typ");

    let (path, chapter) = &chapters[CHAPTERS / 2];
    for (name, main, active, text) in [
        ("one file", &single, &single, &text),
        ("ten files", &main, path, chapter),
    ] {
        let mut engine = Engine::new(Some(main));
        engine.set_active(active);
        let mut doc = Document::new(text);
        let at = text.len() / 2 + text[text.len() / 2..].find(' ').expect("a space");
        doc.set_caret(at, false);
        let start = Instant::now();
        let pages = engine
            .layout(&doc)
            .expect("compiles")
            .document
            .pages()
            .len();
        println!(
            "-- {name}: {pages} pages, first layout {:.0} ms",
            start.elapsed().as_secs_f64() * 1000.0
        );
        let (mut edit, mut layout, mut other) = (vec![], vec![], vec![]);
        for ch in " some new words here and there".chars() {
            let t = Instant::now();
            doc.insert(&ch.to_string()).expect("typed");
            edit.push(t.elapsed());
            let t = Instant::now();
            let result = engine.layout(&doc).expect("compiles");
            layout.push(t.elapsed());
            if name == "ten files" {
                let t = Instant::now();
                result.for_file(&chapters[2].0).expect("a map");
                other.push(t.elapsed());
            }
        }
        report("text edit", &mut edit);
        report("layout and map", &mut layout);
        if !other.is_empty() {
            report("map of another file", &mut other);
            let read = &scrptor::project::from_disk;
            let start = Instant::now();
            let mut project = Project::read(main, read);
            println!(
                "reading the project: {:.1} ms",
                start.elapsed().as_secs_f64() * 1000.0
            );
            let mut again = vec![];
            for i in 0..10 {
                let new = format!("{}\n\n{i}", doc.text());
                let t = Instant::now();
                project.read_again(&|p| match p == path {
                    true => Some(new.clone()),
                    false => read(p),
                });
                again.push(t.elapsed());
            }
            report("reading it again", &mut again);
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
}

fn main() {
    let paragraphs = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(500);
    if std::env::args().nth(2).is_some_and(|a| a == "book") {
        return book(paragraphs);
    }
    let text = sample(paragraphs);
    let start = Instant::now();
    let mut engine = Engine::new(None);
    println!(
        "start and fonts: {:.0} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    let mut doc = Document::new(&text);
    let start = Instant::now();
    let pages = engine
        .layout(&doc)
        .expect("compiles")
        .document
        .pages()
        .len();
    println!(
        "{pages} pages, {} KB; first layout {:.0} ms",
        text.len() / 1024,
        start.elapsed().as_secs_f64() * 1000.0
    );

    for (name, share) in [("start", 0.02), ("middle", 0.5), ("end", 0.97)] {
        let mut at = (text.len() as f64 * share) as usize;
        while !doc.text().is_char_boundary(at) || !doc.text()[at..].starts_with(' ') {
            at += 1;
        }
        doc.set_caret(at, false);
        let (mut edit, mut layout, mut locate, mut draw) = (vec![], vec![], vec![], vec![]);
        for ch in " some new words".chars() {
            let t = Instant::now();
            doc.insert(&ch.to_string()).expect("typed");
            edit.push(t.elapsed());
            let t = Instant::now();
            let result = engine.layout(&doc).expect("compiles");
            layout.push(t.elapsed());
            let t = Instant::now();
            let spot = result
                .map
                .locate(doc.text(), doc.caret(), None)
                .expect("visible");
            locate.push(t.elapsed());
            let t = Instant::now();
            render(&result.document.pages()[spot.page], 2.0);
            draw.push(t.elapsed());
        }
        println!("-- {name}");
        report("text edit", &mut edit);
        report("layout and map", &mut layout);
        report("caret lookup", &mut locate);
        report("page drawing", &mut draw);
    }
    println!("-- parts");
    split(&text);
    preview(&text);
}
