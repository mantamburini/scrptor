//! What is remembered from one run to the next: the last files and the size of the window.
//!
//! They are small text files. If one cannot be read or written, the program goes on
//! without it.

use std::fs;
use std::path::{Path, PathBuf};

/// How many files are in the list.
const FILES: usize = 10;
/// How many choices of a main file are kept.
const BOOKS: usize = 200;

/// The last files opened or saved, from the most recent.
pub fn files(folder: &Path) -> Vec<PathBuf> {
    let text = fs::read_to_string(folder.join("recent.txt")).unwrap_or_default();
    text.lines()
        .filter(|line| !line.is_empty())
        .take(FILES)
        .map(PathBuf::from)
        .collect()
}

/// Puts a file at the top of the list.
pub fn add_file(folder: &Path, file: &Path) {
    // One line for each: a name with more of them is not remembered.
    if !file.is_absolute() || file.to_str().is_none_or(|name| name.contains(['\n', '\r'])) {
        return;
    }
    let mut all = files(folder);
    all.retain(|other| other != file);
    all.insert(0, file.to_owned());
    all.truncate(FILES);
    write_files(folder, &all);
}

/// Takes a file out of the list, for example because it is no longer there.
pub fn forget_file(folder: &Path, file: &Path) {
    let mut all = files(folder);
    all.retain(|other| other != file);
    write_files(folder, &all);
}

/// Empties the list.
pub fn forget_files(folder: &Path) {
    write_files(folder, &[]);
}

fn write_files(folder: &Path, files: &[PathBuf]) {
    let lines: String = files.iter().map(|f| format!("{}\n", f.display())).collect();
    write(folder, "recent.txt", &lines);
}

/// The whole file or the old one: another window may be reading it.
fn write(folder: &Path, name: &str, text: &str) {
    let new = folder.join(format!("{name}.{}", std::process::id()));
    let done = fs::create_dir_all(folder)
        .and_then(|()| fs::write(&new, text))
        .and_then(|()| fs::rename(&new, folder.join(name)));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
}

/// The main file that a file was last opened in; itself, if it was opened alone.
pub fn book(folder: &Path, file: &Path) -> Option<PathBuf> {
    let known = books(folder).into_iter();
    known
        .rev()
        .find(|(path, _)| path == file)
        .map(|(_, main)| main)
}

/// Remembers the main file to open a file in.
pub fn set_book(folder: &Path, file: &Path, main: &Path) {
    let plain = |path: &Path| {
        path.to_str()
            .is_some_and(|p| !p.contains(['\n', '\r', '\t']))
    };
    if !plain(file) || !plain(main) {
        return;
    }
    let mut all = books(folder);
    all.retain(|(path, _)| path != file);
    all.push((file.to_owned(), main.to_owned()));
    let first = all.len().saturating_sub(BOOKS);
    let lines = all[first..].iter();
    let lines: String = lines
        .map(|(file, main)| format!("{}\t{}\n", file.display(), main.display()))
        .collect();
    write(folder, "books.txt", &lines);
}

fn books(folder: &Path) -> Vec<(PathBuf, PathBuf)> {
    let text = fs::read_to_string(folder.join("books.txt")).unwrap_or_default();
    let pairs = text.lines().filter_map(|line| line.split_once('\t'));
    pairs
        .map(|(file, main)| (file.into(), main.into()))
        .collect()
}

/// The size of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

/// The size of the last window that was closed.
pub fn size(folder: &Path) -> Option<Size> {
    let text = fs::read_to_string(folder.join("window.txt")).ok()?;
    let mut words = text.split_whitespace();
    let mut number = || {
        words
            .next()?
            .parse()
            .ok()
            .filter(|n| (300..20_000).contains(n))
    };
    let (width, height) = (number()?, number()?);
    Some(Size {
        width,
        height,
        maximized: words.next() == Some("maximized"),
    })
}

pub fn set_size(folder: &Path, size: Size) {
    let state = if size.maximized { " maximized" } else { "" };
    let text = format!("{} {}{state}\n", size.width, size.height);
    write(folder, "window.txt", &text);
}

/// How a folder was when it was last open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// The last file, and where the caret was in it.
    pub file: Option<PathBuf>,
    pub caret: usize,
    /// Whether the panel is seen, and in it the files and the outline.
    pub panel: bool,
    pub files: bool,
    pub outline: bool,
    /// The folders inside of it whose files are shown.
    pub open: Vec<PathBuf>,
}

impl Default for Folder {
    fn default() -> Self {
        Self {
            file: None,
            caret: 0,
            panel: true,
            files: true,
            outline: true,
            open: Vec::new(),
        }
    }
}

pub fn folder(data: &Path, folder: &Path) -> Option<Folder> {
    let text = fs::read_to_string(data.join("folders.txt")).unwrap_or_default();
    let mut lines = text.lines().map(|line| line.split('\t'));
    let mut words = lines.find_map(|mut words| {
        let own = words.next() == folder.to_str();
        own.then_some(words)
    })?;
    let shown = words.next()?;
    let caret = words.next()?.parse().ok()?;
    let file = words.next().filter(|file| !file.is_empty());
    Some(Folder {
        file: file.map(PathBuf::from),
        caret,
        panel: shown.contains('p'),
        files: shown.contains('f'),
        outline: shown.contains('o'),
        open: words.map(PathBuf::from).collect(),
    })
}

/// Remembers a folder: only here, because nothing of the program goes in the folder.
pub fn set_folder(data: &Path, folder: &Path, state: &Folder) {
    let plain = |path: &Path| {
        let path = path.to_str()?;
        (!path.contains(['\n', '\r', '\t'])).then(|| path.to_owned())
    };
    let Some(name) = plain(folder) else { return };
    let shown = [(state.panel, 'p'), (state.files, 'f'), (state.outline, 'o')];
    let mut words = vec![
        name.clone(),
        shown.iter().filter(|(on, _)| *on).map(|s| s.1).collect(),
        state.caret.to_string(),
        state.file.as_deref().and_then(plain).unwrap_or_default(),
    ];
    words.extend(state.open.iter().filter_map(|path| plain(path)));
    let text = fs::read_to_string(data.join("folders.txt")).unwrap_or_default();
    let others = text
        .lines()
        .filter(|line| line.split('\t').next() != Some(&name))
        .take(BOOKS - 1);
    let mut lines = vec![words.join("\t")];
    lines.extend(others.map(str::to_owned));
    write(data, "folders.txt", &(lines.join("\n") + "\n"));
}
