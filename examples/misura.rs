//! Measures how long a keystroke takes to show up, on an invented long document.
//!
//! Usage: `cargo run --example misura [paragraphs]`

use std::time::{Duration, Instant};

use editor_typ::engine::{Engine, render};
use editor_typ::map::PageMap;
use editor_typ::model::Document;
use editor_typ::world::{EditorWorld, load_fonts};

fn sample(paragraphs: usize) -> String {
    let words = [
        "monte",
        "sentiero",
        "acqua",
        "luce",
        "perché",
        "camminare",
        "pietra",
        "vento",
        "sera",
        "lungo",
    ];
    let mut text = String::from(
        "#set page(paper: \"a4\", numbering: \"1\")\n#set text(lang: \"it\")\n#set par(justify: true)\n#outline()\n\n",
    );
    let mut n = 7usize;
    for p in 0..paragraphs {
        if p % 12 == 0 {
            text += &format!("= Capitolo {}\n\n", p / 12 + 1);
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
            "fine#footnote[Una nota inventata.].\n\n"
        } else {
            "fine.\n\n"
        };
    }
    text
}

fn report(name: &str, times: &mut [Duration]) {
    times.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    println!(
        "{name:<34} mediana {:6.1} ms   95% {:6.1} ms   max {:6.1} ms",
        ms(times[times.len() / 2]),
        ms(times[times.len() * 95 / 100]),
        ms(times[times.len() - 1]),
    );
}

/// Where the time goes: Typst itself or our map.
fn split(text: &str) {
    let mut world = EditorWorld::new(None, load_fonts());
    let (mut compile, mut map) = (vec![], vec![]);
    let at = text.len() / 2 + text[text.len() / 2..].find("monte").expect("a word");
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
        PageMap::new(&document, world.main_source(), None);
        map.push(t.elapsed());
    }
    report("solo Typst", &mut compile);
    report("solo mappa", &mut map);
}

fn main() {
    let paragraphs = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(500);
    let text = sample(paragraphs);
    let start = Instant::now();
    let mut engine = Engine::new(None);
    println!(
        "avvio e caratteri: {:.0} ms",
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
        "{pages} pagine, {} KB; prima impaginazione {:.0} ms",
        text.len() / 1024,
        start.elapsed().as_secs_f64() * 1000.0
    );

    for (name, share) in [("inizio", 0.02), ("meta'", 0.5), ("fine", 0.97)] {
        let mut at = (text.len() as f64 * share) as usize;
        while !doc.text().is_char_boundary(at) || !doc.text()[at..].starts_with(' ') {
            at += 1;
        }
        doc.set_caret(at, false);
        let (mut edit, mut layout, mut locate, mut draw) = (vec![], vec![], vec![], vec![]);
        for ch in " parole nuove".chars() {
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
        report("modifica del testo", &mut edit);
        report("impaginazione e mappa", &mut layout);
        report("ricerca del cursore", &mut locate);
        report("disegno della pagina", &mut draw);
    }
    println!("-- parti");
    split(&text);
}
