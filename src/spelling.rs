//! Spell checking with the Hunspell dictionaries of the system.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{self, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use typst::syntax::LinkedNode;
use unicode_segmentation::UnicodeSegmentation;

use crate::search::{Glyph, collect};

/// The variant to prefer where the document only gives a language.
const VARIANTS: [&str; 6] = ["it_IT", "en_US", "de_DE", "fr_FR", "es_ES", "pt_PT"];

/// Checks the words of one language.
pub struct Speller {
    dictionary: spellbook::Dictionary,
    /// Whether the language is written with Latin letters.
    latin: bool,
    /// The words added by the user, and where they are kept.
    own: RefCell<BTreeSet<String>>,
    own_path: PathBuf,
    /// Words already checked: the same ones come back at each change.
    known: RefCell<HashMap<String, bool>>,
}

/// The folders where the dictionaries for a language usually are.
pub fn folders(data: &Path, language: &str) -> Vec<PathBuf> {
    let mut all = vec![
        data.join("dictionaries"),
        "/usr/share/hunspell".into(),
        "/usr/share/myspell/dicts".into(),
        "/app/share/hunspell".into(),
    ];
    // Flatpak runtimes come with many.
    let subfolders = |path: &Path| -> Vec<PathBuf> {
        let entries = fs::read_dir(path).into_iter().flatten().flatten();
        let mut found: Vec<_> = entries.map(|entry| entry.path()).collect();
        found.sort();
        found
    };
    for runtime in subfolders(Path::new("/var/lib/flatpak/runtime")) {
        for version in subfolders(&runtime.join(std::env::consts::ARCH)) {
            let files = version.join("active/files");
            all.push(files.join("share/hunspell"));
            all.push(files.join(format!("{language}/share/{language}/hunspell")));
        }
    }
    all
}

/// The files (`.aff` and `.dic`) for a language, given as `it` or `it_IT`.
pub fn dictionary(language: &str, folders: &[PathBuf]) -> Option<(PathBuf, PathBuf)> {
    let both = |folder: &Path, name: &str| {
        let files = (
            folder.join(format!("{name}.aff")),
            folder.join(format!("{name}.dic")),
        );
        (files.0.is_file() && files.1.is_file()).then_some(files)
    };
    for folder in folders {
        let preferred = VARIANTS
            .into_iter()
            .filter(|name| name.starts_with(&format!("{language}_")));
        if let Some(files) = [language]
            .into_iter()
            .chain(preferred)
            .find_map(|name| both(folder, name))
        {
            return Some(files);
        }
        let mut others: Vec<_> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.path().file_stem()?.to_str().map(str::to_owned))
            .filter(|name| name.starts_with(&format!("{language}_")))
            .collect();
        others.sort();
        if let Some(files) = others.iter().find_map(|name| both(folder, name)) {
            return Some(files);
        }
    }
    None
}

/// The text of a dictionary file, in the encoding that its `.aff` declares.
fn decode(bytes: &[u8], encoding: &'static encoding_rs::Encoding) -> String {
    encoding.decode(bytes).0.into_owned()
}

fn declared_encoding(aff: &[u8]) -> &'static encoding_rs::Encoding {
    aff.split(|b| *b == b'\n')
        .find_map(|line| line.strip_prefix(b"SET "))
        .and_then(|name| {
            // Some say `ISO8859-15` for `ISO-8859-15`.
            let name = String::from_utf8_lossy(name).trim().to_uppercase();
            let name = name.replace("ISO8859", "ISO-8859");
            encoding_rs::Encoding::for_label(name.as_bytes())
        })
        .unwrap_or(encoding_rs::UTF_8)
}

fn is_latin(c: char) -> bool {
    matches!(c, 'a'..='z' | 'A'..='Z' | '\u{aa}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}')
}

impl Speller {
    /// Reads a dictionary; `own` is the file with the words of the user.
    pub fn new(aff: &Path, dic: &Path, own: &Path) -> Result<Self, String> {
        let read = |path: &Path| fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
        let (aff, dic) = (read(aff)?, read(dic)?);
        let encoding = declared_encoding(&aff);
        let list = decode(&dic, encoding);
        let letters = || list.chars().filter(|c| c.is_alphabetic()).take(10_000);
        let latin = letters().filter(|c| is_latin(*c)).count() * 2 > letters().count();
        let dictionary = spellbook::Dictionary::new(&decode(&aff, encoding), &list)
            .map_err(|e| e.to_string())?;
        let words = fs::read_to_string(own).unwrap_or_default();
        Ok(Self {
            dictionary,
            latin,
            own: RefCell::new(words.lines().map(str::to_owned).collect()),
            own_path: own.to_owned(),
            known: RefCell::default(),
        })
    }

    /// Whether a word is right.
    pub fn check(&self, word: &str) -> bool {
        if let Some(right) = self.known.borrow().get(word) {
            return *right;
        }
        let right = self.look_up(&word.replace('’', "'"));
        self.known.borrow_mut().insert(word.to_owned(), right);
        right
    }

    fn look_up(&self, word: &str) -> bool {
        let own = self.own.borrow();
        let right = |word: &str| {
            self.dictionary.check(word) || own.contains(word) || own.contains(&word.to_lowercase())
        };
        // Abbreviations and codes.
        let skipped = word.chars().any(|c| c.is_numeric() || c == '.' || c == '_')
            || word.chars().count() > 1 && !word.chars().any(char::is_lowercase)
            // A word in Greek is not a wrong one in Italian.
            || self.latin && word.chars().any(|c| c.is_alphabetic() && !is_latin(c));
        if skipped || right(word) {
            return true;
        }
        // Elisions: `dell'albero` is `della` and `albero`, `jusqu'ici` is `jusque`…
        word.split_once('\'').is_some_and(|(first, rest)| {
            let whole = || {
                ["", "'", "a", "o", "e", "i"]
                    .iter()
                    .any(|end| right(&format!("{first}{end}")))
            };
            !first.is_empty() && !rest.is_empty() && self.look_up(rest) && whole()
        })
    }

    /// Words similar to a wrong one, the best first.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        let plain = word.replace('’', "'");
        let mut found = Vec::new();
        self.dictionary.suggest(&plain, &mut found);
        if found.is_empty()
            && let Some((first, rest)) = plain.split_once('\'')
        {
            self.dictionary.suggest(rest, &mut found);
            for word in &mut found {
                word.insert_str(0, &format!("{first}'"));
            }
        }
        found.truncate(6);
        found
    }

    /// Adds a word to those of the user.
    pub fn add(&self, word: &str) -> io::Result<()> {
        let word = word.replace('’', "'");
        self.known.borrow_mut().clear();
        self.own.borrow_mut().insert(word.clone());
        if let Some(folder) = self.own_path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.own_path)?;
        writeln!(file, "{word}")
    }
}

/// The wrong words of a document, in order.
pub(crate) fn wrong_words(root: &LinkedNode, speller: &Speller) -> Vec<Range<usize>> {
    let mut glyphs: Vec<Glyph> = Vec::new();
    collect(root, false, &mut glyphs);
    let mut wrong = Vec::new();
    for paragraph in glyphs.split(Option::is_none) {
        let places: Vec<_> = paragraph.iter().flatten().collect();
        let text: String = places.iter().map(|(c, _)| c).collect();
        let mut at = 0;
        let mut position = 0;
        let addresses = addresses(&text);
        for (start, word) in text.unicode_word_indices() {
            at += text[position..start].chars().count();
            position = start;
            let length = word.chars().count();
            if !addresses.iter().any(|a| a.contains(&start)) && !speller.check(word) {
                wrong.push(places[at].1.start..places[at + length - 1].1.end);
            }
        }
    }
    wrong
}

/// Where the addresses of web pages and of mail are: they are not words.
fn addresses(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let mail = word
            .split_once('@')
            .is_some_and(|(name, host)| !name.is_empty() && host.contains('.'));
        if word.contains("://") || word.contains("www.") || mail {
            found.push(start..start + word.len());
        }
        start += word.len();
    }
    found
}

/// Moves places found in `old` to where they are in `new`, and leaves out those that
/// changed: all but the ones in the middle of what is different.
pub fn follow(places: &[Range<usize>], old: &str, new: &str) -> Vec<Range<usize>> {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let most = a.len().min(b.len()) - start;
    let same_end = a.iter().rev().zip(b.iter().rev());
    let end = same_end.take(most).take_while(|(x, y)| x == y).count();
    places
        .iter()
        .filter_map(|place| {
            if place.end < start || a.len() == b.len() && start == a.len() {
                Some(place.clone())
            } else if place.start > a.len() - end {
                Some(place.start + b.len() - a.len()..place.end + b.len() - a.len())
            } else {
                None
            }
        })
        .collect()
}
