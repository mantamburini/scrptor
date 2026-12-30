//! Templates for new documents: the ones of the program and those of Typst Universe.

use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use crate::universe::{Package, obtain};

/// The templates of the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    Letter,
    Report,
    Article,
    /// More files: see [`Template::files`].
    Book,
}

macro_rules! template {
    ($name:literal) => {
        include_str!(concat!("../templates/", $name))
    };
}

/// The files of the book, the main one first.
const BOOK: [(&str, &str); 4] = [
    ("book.typ", template!("en/book/book.typ")),
    (
        "chapters/01-the-first-day.typ",
        template!("en/book/chapters/01-the-first-day.typ"),
    ),
    (
        "chapters/02-the-road-back.typ",
        template!("en/book/chapters/02-the-road-back.typ"),
    ),
    ("books.bib", template!("en/book/books.bib")),
];
const LIBRO: [(&str, &str); 4] = [
    ("libro.typ", template!("it/book/libro.typ")),
    (
        "capitoli/01-il-primo-giorno.typ",
        template!("it/book/capitoli/01-il-primo-giorno.typ"),
    ),
    (
        "capitoli/02-la-via-del-ritorno.typ",
        template!("it/book/capitoli/02-la-via-del-ritorno.typ"),
    ),
    ("libri.bib", template!("it/book/libri.bib")),
];

impl Template {
    pub const ALL: [Self; 4] = [Self::Letter, Self::Report, Self::Article, Self::Book];

    /// The files of a template that needs a folder, the main one first.
    pub fn files(self, language: &str) -> Option<&'static [(&'static str, &'static str)]> {
        match (self, language) {
            (Self::Book, "it") => Some(&LIBRO),
            (Self::Book, _) => Some(&BOOK),
            _ => None,
        }
    }

    /// The text of the template, or of its main file, in English if it is not there in
    /// `language`.
    pub fn text(self, language: &str) -> &'static str {
        match (self, language) {
            (Self::Letter, "it") => template!("it/letter.typ"),
            (Self::Report, "it") => template!("it/report.typ"),
            (Self::Article, "it") => template!("it/article.typ"),
            (Self::Letter, _) => template!("en/letter.typ"),
            (Self::Report, _) => template!("en/report.typ"),
            (Self::Article, _) => template!("en/article.typ"),
            (Self::Book, "it") => LIBRO[0].1,
            (Self::Book, _) => BOOK[0].1,
        }
    }
}

/// Writes the files of a template in `folder`, which is made now or is empty: what is there
/// is never touched. Returns the main file.
pub fn make(files: &[(&str, &str)], folder: &Path) -> io::Result<PathBuf> {
    if let Err(error) = fs::create_dir(folder) {
        let empty = fs::read_dir(folder).is_ok_and(|mut inside| inside.next().is_none());
        if !empty {
            return Err(error);
        }
    }
    for (name, text) in files {
        let path = folder.join(name);
        if let Some(inside) = path.parent() {
            fs::create_dir_all(inside)?;
        }
        fs::File::create_new(path)?.write_all(text.as_bytes())?;
    }
    Ok(folder.join(files.first().map_or("", |(name, _)| name)))
}

/// Starts a project from a template of Typst Universe, in a new folder inside `folder`.
/// Returns the file to open. Downloads the package if it is not there yet.
pub fn from_universe(package: &Package, folder: &Path) -> Result<PathBuf, String> {
    start(&obtain(package)?, folder, &package.name)
}

/// Copies the template in the package at `package` to a new folder of `folder`.
pub fn start(package: &Path, folder: &Path, name: &str) -> Result<PathBuf, String> {
    let manifest = fs::read_to_string(package.join("typst.toml")).map_err(|e| e.to_string())?;
    let manifest: toml::Table = manifest
        .parse()
        .map_err(|e: toml::de::Error| e.to_string())?;
    let field = |key: &str| {
        let value = manifest.get("template")?.get(key)?.as_str()?;
        // Nothing outside of the package.
        let inside = |c| matches!(c, Component::Normal(_) | Component::CurDir);
        Path::new(value).components().all(inside).then_some(value)
    };
    let (Some(source), Some(entry)) = (field("path"), field("entrypoint")) else {
        return Err(format!("{name}: no template"));
    };
    let target = (1..)
        .map(|n| match n {
            1 => folder.join(name),
            _ => folder.join(format!("{name}-{n}")),
        })
        .find(|path| !path.exists())
        .expect("there is always another number");
    copy(&package.join(source), &target).map_err(|e| e.to_string())?;
    Ok(target.join(entry))
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy(&entry.path(), &target)?;
        } else if kind.is_file() {
            // Not `fs::copy`: packages can be read-only.
            fs::write(target, fs::read(entry.path())?)?;
        }
    }
    Ok(())
}
