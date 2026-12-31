//! The folder that a window has open: what is shown of it, in what order, how a file is
//! found by a few letters, and which names can be given.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::io;
use std::iter::Peekable;
use std::path::{Path, PathBuf};
use std::str::Chars;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::project::from_disk;

/// How many files are looked at in a folder with all those inside of it.
pub const MOST_FILES: usize = 20_000;
/// How many texts are read to know which ones name a file.
const MOST_TEXTS: usize = 2_000;

/// A file or a folder inside of the one that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    /// Also a link to one.
    pub folder: bool,
}

/// What a path is called.
pub fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

pub fn is_text(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "typ")
}

/// What there is in a folder: first the folders, then the files. Hidden files, what
/// programs make for themselves and the PDF made from a text beside it are left out.
pub fn list(folder: &Path) -> io::Result<Vec<Entry>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)?.flatten() {
        let path = entry.path();
        let is_folder = match entry.file_type() {
            Ok(kind) if kind.is_symlink() => path.is_dir(),
            Ok(kind) => kind.is_dir(),
            Err(_) => false,
        };
        let hidden = entry.file_name().as_encoded_bytes().starts_with(b".");
        if !hidden && !(is_folder && is_made(&path)) {
            found.push(Entry {
                path,
                folder: is_folder,
            });
        }
    }
    let texts: HashSet<PathBuf> = found
        .iter()
        .filter(|e| !e.folder && is_text(&e.path))
        .map(|e| e.path.with_extension("pdf"))
        .collect();
    found.retain(|e| e.folder || !texts.contains(&e.path));
    found.sort_by_cached_key(|e| (!e.folder, Natural(name(&e.path))));
    Ok(found)
}

/// Whether a folder has only what a program makes and can make again.
fn is_made(folder: &Path) -> bool {
    let known = ["node_modules", "__pycache__"];
    known.iter().any(|name| folder.ends_with(name)) || folder.join("CACHEDIR.TAG").exists()
}

/// All the files of a folder and of those inside of it, as they are shown. Links to other
/// folders are not followed: they could go round for ever.
pub fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![folder.to_owned()];
    while let Some(folder) = open.pop() {
        let (folders, files): (Vec<_>, Vec<_>) = list(&folder)
            .unwrap_or_default()
            .into_iter()
            .partition(|e| e.folder);
        found.extend(files.into_iter().map(|e| e.path));
        if found.len() >= MOST_FILES {
            found.truncate(MOST_FILES);
            break;
        }
        let inside = folders.into_iter().rev().map(|e| e.path);
        open.extend(inside.filter(|p| !p.is_symlink()));
    }
    found
}

/// The text to open first in a folder: the main one, if it is clear which it is.
pub fn first_text(folder: &Path) -> Option<PathBuf> {
    let files = list(folder).ok()?.into_iter().filter(|e| !e.folder);
    let mut texts: Vec<_> = files.map(|e| e.path).filter(|p| is_text(p)).collect();
    if let Some(main) = texts.iter().find(|p| p.ends_with("main.typ")) {
        return Some(main.clone());
    }
    if texts.len() > 1 {
        texts.retain(|p| from_disk(p).is_some_and(|text| text.contains("#include")));
    }
    let only = texts.pop();
    only.filter(|_| texts.is_empty())
}

/// A name in the order of a person: 2 before 10, capitals and small letters together.
#[derive(PartialEq, Eq)]
struct Natural(String);

impl Ord for Natural {
    fn cmp(&self, other: &Self) -> Ordering {
        natural(&self.0, &other.0)
    }
}

impl PartialOrd for Natural {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub fn natural(a: &str, b: &str) -> Ordering {
    let (one, two) = (fold(a), fold(b));
    let (mut left, mut right) = (one.chars().peekable(), two.chars().peekable());
    loop {
        let order = match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return a.cmp(b),
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (x, y) = (number(&mut left), number(&mut right));
                x.len().cmp(&y.len()).then(x.cmp(&y))
            }
            (x, y) => {
                left.next();
                right.next();
                x.cmp(&y)
            }
        };
        if order.is_ne() {
            return order;
        }
    }
}

/// The digits that come next, without the zeros before them.
fn number(text: &mut Peekable<Chars>) -> String {
    let mut digits = String::new();
    while let Some(digit) = text.next_if(char::is_ascii_digit) {
        digits.push(digit);
    }
    digits.trim_start_matches('0').to_owned()
}

/// Small letters without accents.
fn fold(text: &str) -> String {
    let plain = text.nfd().filter(|c| !is_combining_mark(*c));
    plain.flat_map(char::to_lowercase).collect()
}

/// How well a file fits what was typed, the lowest number first; none if it does not. The
/// words can be in any order, each with some letters of the name or of the folders.
pub fn fit(wanted: &str, file: &str) -> Option<usize> {
    let file = fold(file);
    let name = file.rsplit('/').next().unwrap_or(&file);
    let mut total = 0;
    for word in fold(wanted).split_whitespace() {
        total += if name.starts_with(word) {
            0
        } else if starts_a_word(name, word) {
            1
        } else if name.contains(word) {
            2
        } else if file.contains(word) {
            3
        } else if in_order(name, word) {
            4
        } else if in_order(&file, word) {
            5
        } else {
            return None;
        };
    }
    Some(total)
}

fn starts_a_word(name: &str, word: &str) -> bool {
    let mut places = name.match_indices(word);
    places.any(|(at, _)| !name[..at].ends_with(char::is_alphanumeric))
}

/// Whether the letters are all there, one after the other but not together.
fn in_order(text: &str, letters: &str) -> bool {
    let mut text = text.chars();
    letters.chars().all(|letter| text.any(|c| c == letter))
}

/// Whether a file can be called so: a name, not a path, and not of a hidden file.
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && !name.contains(char::is_control)
}

/// The name with its extension, if it was typed without: that of the file as it was, or
/// that of a text.
pub fn whole_name(typed: &str, extension: &str) -> String {
    let typed = typed.trim();
    let own = Path::new(typed).extension().and_then(|e| e.to_str());
    let own = own.filter(|e| e.len() <= 5 && e.chars().all(char::is_alphanumeric));
    // A dot before a number is of a date or of a version.
    let has = own.is_some_and(|e| !e.chars().all(|c| c.is_ascii_digit()));
    match has || typed.is_empty() || extension.is_empty() {
        true => typed.to_owned(),
        false => format!("{}.{extension}", typed.trim_end_matches('.')),
    }
}

/// The texts of a folder that have in their code the name of this file or folder.
pub fn naming(folder: &Path, path: &Path, is_folder: bool) -> Vec<PathBuf> {
    // As it is written in a text of Typst.
    let name = name(path).replace('\\', "\\\\").replace('"', "\\\"");
    let end = if is_folder { "/" } else { "\"" };
    let (alone, inside) = (format!("\"{name}{end}"), format!("/{name}{end}"));
    let mut texts = files(folder);
    texts.retain(|file| is_text(file));
    texts.truncate(MOST_TEXTS);
    texts.retain(|file| {
        from_disk(file).is_some_and(|text| text.contains(&alone) || text.contains(&inside))
    });
    texts
}
