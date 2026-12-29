//! Lists the wrong words of a document, with the time it takes.
//!
//! `cargo run --example spelling -- it FILE.typ`

use std::path::Path;
use std::time::Instant;

use scrptor::model::Document;
use scrptor::spelling::{Speller, dictionary, folders};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (Some(language), Some(file)) = (args.next(), args.next()) else {
        return Err("usage: spelling LANGUAGE FILE".into());
    };
    let start = Instant::now();
    let (aff, dic) =
        dictionary(&language, &folders(Path::new("."), &language)).ok_or("no dictionary")?;
    let speller = Speller::new(&aff, &dic, Path::new("words.txt"))?;
    println!("{} read in {:?}", dic.display(), start.elapsed());
    let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let doc = Document::new(&text);
    for time in ["first", "second"] {
        let start = Instant::now();
        let wrong = doc.misspelled(&speller);
        println!("{time} check: {:?}, {} wrong", start.elapsed(), wrong.len());
        if time == "first" {
            for word in wrong.iter().take(40) {
                let word = doc.plain(word);
                let start = Instant::now();
                let suggestions = speller.suggest(&word).join(", ");
                println!("  {word}: {suggestions} ({:?})", start.elapsed());
            }
        }
    }
    Ok(())
}
