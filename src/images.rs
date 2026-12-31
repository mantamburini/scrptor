//! Files used by the document, mostly images: Typst only reads those in the folder of
//! the document, so the others are copied there.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path};

/// The kinds of image Typst can read, by extension.
pub const EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "pdf"];

/// The folder, next to the document, where images are copied.
pub const FOLDER: &str = "images";

/// Whether the file looks like an image from its name.
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The path to write in the document at `document` to use `file`, which is copied to
/// the folder `target`, next to the document, if it is outside of the document's folder.
pub fn link(document: &Path, file: &Path, target: &str) -> io::Result<String> {
    let folder = document.parent().unwrap_or(Path::new("."));
    let inside = file
        .canonicalize()?
        .strip_prefix(folder.canonicalize()?)
        .ok()
        .and_then(portable);
    if let Some(path) = inside {
        return Ok(path);
    }
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("image");
    store(document, target, name, &fs::read(file)?)
}

/// The path to write in a chapter for a file that is in the folder of its book already:
/// up from the folder of the chapter. None if it is somewhere else.
pub fn in_book(book: &Path, document: &Path, file: &Path) -> Option<String> {
    let book = book.canonicalize().ok()?;
    let file = file.canonicalize().ok()?;
    let mut folder = document.parent()?.canonicalize().ok()?;
    let mut up = String::new();
    while folder.starts_with(&book) {
        if let Ok(inside) = file.strip_prefix(&folder) {
            return portable(inside).map(|path| up + &path);
        }
        up += "../";
        folder.pop();
    }
    None
}

/// Writes a new file in the folder `target`, next to the document, and returns its path. An existing file is
/// never overwritten: the name gets a number, unless the content is the same.
pub fn store(document: &Path, target: &str, name: &str, content: &[u8]) -> io::Result<String> {
    let folder = document.parent().unwrap_or(Path::new(".")).join(target);
    fs::create_dir_all(&folder)?;
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, "png"));
    for number in 1.. {
        let name = match number {
            1 => format!("{stem}.{extension}"),
            _ => format!("{stem}-{number}.{extension}"),
        };
        let path = folder.join(&name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => file.write_all(content)?,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                if fs::read(&path).ok().as_deref() != Some(content) {
                    continue;
                }
            }
            Err(error) => return Err(error),
        }
        return Ok(if target.is_empty() {
            name
        } else {
            format!("{target}/{name}")
        });
    }
    unreachable!("there is always another number")
}

/// A relative path as Typst wants it on every system: with `/`.
fn portable(path: &Path) -> Option<String> {
    let parts: Option<Vec<_>> = path
        .components()
        .map(|c| match c {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect();
    parts.map(|p| p.join("/"))
}
