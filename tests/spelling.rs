//! Spell checking with a tiny dictionary made here.

use std::fs;
use std::path::PathBuf;

use scrptor::model::Document;
use scrptor::spelling::{Speller, dictionary, follow};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("scrptor-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        // Latin-15 on purpose: 0xE8 is `è`.
        fs::write(path.join("it_IT.aff"), "SET ISO8859-15\nTRY aeiou\n").unwrap();
        let words = b"8\ncasa\nalbero\nella\ndella\nperch\xe8\ncane\nl'\nnero\n";
        fs::write(path.join("it_IT.dic"), words).unwrap();
        Self(path)
    }

    fn speller(&self) -> Speller {
        let (aff, dic) = dictionary("it", &["/nowhere".into(), self.0.clone()]).unwrap();
        Speller::new(&aff, &dic, &self.0.join("own/words.txt")).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wrong(text: &str, speller: &Speller) -> Vec<String> {
    let doc = Document::new(text);
    let found = doc.misspelled(speller);
    found
        .iter()
        .map(|r| doc.text()[r.clone()].to_owned())
        .collect()
}

#[test]
fn wrong_words_are_found_through_styles() {
    let folder = Folder::new("spelling");
    let speller = folder.speller();
    assert_eq!(
        wrong(
            "= Casa\n\nPerchè il c#strong[an]e nerro? dell'albero, dell’albbero ONU x1 #strong[cassa]",
            &speller
        ),
        ["il", "nerro", "dell’albbero", "cassa"]
    );
    assert_eq!(
        wrong("$x y$ #f(aa: \"zz\") `qq` #let zz = 3", &speller),
        [""; 0]
    );
    let addresses = "nerro https://zz.org/nerro_nerro www.nerro.it nerro\\@nerro.it cassa";
    assert_eq!(wrong(addresses, &speller), ["nerro", "cassa"]);
    assert_eq!(wrong("casa ἡμᾶς слово Vetö", &speller), ["Vetö"]);
    assert_eq!(speller.suggest("cana"), ["cane"]);
    assert_eq!(speller.suggest("dell'albro"), ["dell'albero"]);
}

#[test]
fn own_words_are_kept() {
    let folder = Folder::new("own-words");
    let speller = folder.speller();
    assert!(!speller.check("scrptor"));
    speller.add("scrptor").unwrap();
    assert!(speller.check("scrptor"));
    assert!(folder.speller().check("Scrptor"));
}

#[test]
fn correcting() {
    let mut doc = Document::new("un *nerro*. zz");
    doc.correct(&(4..9), "nero").unwrap();
    assert_eq!(doc.text(), "un *nero*. zz");
    assert!(doc.undo());
    assert_eq!(doc.text(), "un *nerro*. zz");
}

#[test]
fn places_follow_the_text() {
    let places = [0..2, 5..7, 9..11];
    assert_eq!(follow(&places, "aa bbcc  dd", "aa bbcc  dd"), places);
    assert_eq!(
        follow(&places, "aa b cc  dd", "aa bxx cc  dd"),
        [0..2, 7..9, 11..13]
    );
    assert_eq!(follow(&places, "aa b cc  dd", "aa b c  dd"), [0..2, 8..10]);
    assert_eq!(follow(&places, "aa b cc  dd", ""), [0..0; 0]);
}
