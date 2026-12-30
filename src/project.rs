//! Projects of more files: a main file, and those it brings in with `#include`.
//!
//! Every text is asked to a function, so that open documents win over the disk. Nothing
//! is written here: what changes the structure of a project comes back as a [`Change`] to
//! the text of one file, for its document to do and undo.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use typst::syntax::{FileId, LinkedNode, Source, SyntaxKind, VirtualPath, ast};

use crate::files::Shape;
use crate::model::{Document, escape_all};
use crate::references::{self, Place, PlaceKind};
use crate::search::Query;
use crate::syntax::call_name;

/// How many folders above the one of a file its main file is looked for.
const FOLDERS_ABOVE: usize = 3;
/// How many files of a folder are read to look for the main one.
const MOST_FILES: usize = 300;
/// How many parts a project can have: a file can be included more than once.
const MOST_PARTS: usize = 2000;

/// Gives the text of a file, if there is one.
pub type Read<'a> = &'a dyn Fn(&Path) -> Option<String>;

/// The text of a file on disk, with plain ends of line.
pub fn from_disk(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    Some(Shape::read(&content).1)
}

/// What is wrong with an `#include`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// There is no such file, or it is out of the folder of the project.
    Missing,
    /// The file includes itself, directly or through others.
    Circular,
}

/// A file in its place in the project. The same file can have more than one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub path: PathBuf,
    /// How many files it is inside of: 0 for the main one.
    pub depth: usize,
    /// The part it is included in.
    pub parent: Option<usize>,
    /// The code that includes it, in the text of its parent.
    pub include: Range<usize>,
    /// Its first heading, or the name of the file.
    pub title: String,
    pub trouble: Option<Trouble>,
}

/// Text to be written in place of a range of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub file: PathBuf,
    pub range: Range<usize>,
    pub text: String,
}

/// A bibliography, and where it is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bibliography {
    /// The file with the entries.
    pub path: PathBuf,
    /// The file that has the command, and where.
    pub file: PathBuf,
    pub code: Range<usize>,
}

/// How to refer to a place from another file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// What is written where the reference is.
    pub code: String,
    /// The label to write in the file of the place, if there was none.
    pub label: Option<Change>,
}

/// What is known of a text.
struct Text {
    source: Source,
    document: Document,
    links: Vec<Link>,
    places: Vec<Place>,
}

/// The files of a project, in the order of the text.
#[derive(Clone, Default)]
pub struct Project {
    folder: PathBuf,
    parts: Vec<Part>,
    texts: HashMap<PathBuf, Arc<Text>>,
}

/// The name of another file, in the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    /// As it is written.
    pub name: String,
    /// The code, with its `#` if it has one.
    pub code: Range<usize>,
    /// `#include`; otherwise `#import`.
    pub include: bool,
    /// Not inside of anything else.
    pub top: bool,
}

/// The other files a text names with a plain string, in order.
pub(crate) fn links(source: &Source) -> Vec<Link> {
    fn collect(node: &LinkedNode, out: &mut Vec<Link>) {
        for child in node.children() {
            let kind = child.kind();
            if matches!(kind, SyntaxKind::ModuleInclude | SyntaxKind::ModuleImport) {
                let name = child.children().find_map(|c| {
                    let name = c.cast::<ast::Str>()?;
                    Some(name.get().to_string())
                });
                if let Some(name) = name
                    && !name.starts_with('@')
                {
                    let hash = child.prev_sibling_kind() == Some(SyntaxKind::Hash);
                    let range = child.range();
                    out.push(Link {
                        name,
                        code: range.start - usize::from(hash)..range.end,
                        include: kind == SyntaxKind::ModuleInclude,
                        top: node.parent().is_none(),
                    });
                }
            } else if child.children().next().is_some() {
                collect(&child, out);
            }
        }
    }
    let mut out = Vec::new();
    if source.text().contains("include") || source.text().contains("import") {
        collect(&LinkedNode::new(source.root()), &mut out);
    }
    out
}

/// The file a name leads to, from another file of the same project.
pub(crate) fn linked(from: FileId, name: &str) -> Option<FileId> {
    let place = from.get();
    let path = beside(place.vpath(), name)?;
    Some(typst::syntax::RootedPath::new(place.root().clone(), path).intern())
}

fn beside(from: &VirtualPath, name: &str) -> Option<VirtualPath> {
    from.parent()?.join(name).ok()
}

/// The files that bring in `file` with `#include`, directly or through others: the best
/// ones first. They are in its folder or in one above, because Typst does not let a file
/// include what is above its own folder.
pub fn find_mains(file: &Path, read: Read) -> Vec<PathBuf> {
    let home = std::env::home_dir();
    let mut texts = HashMap::new();
    // How far, its path and the files it reaches.
    let mut mains: Vec<(usize, PathBuf, HashSet<PathBuf>)> = Vec::new();
    let folders = file.ancestors().skip(1).take(FOLDERS_ABOVE + 1);
    for (far, folder) in folders.enumerate() {
        if folder.as_os_str().is_empty() {
            break;
        }
        for path in texts_in(folder).into_iter().filter(|p| p != file) {
            let reached = reached(folder, &path, read, &mut texts);
            if reached.contains(file) {
                mains.push((far, path, reached));
            }
        }
        if home.as_deref() == Some(folder) {
            break;
        }
    }
    let included = |path: &PathBuf| {
        let mut others = mains.iter().filter(|(_, other, _)| other != path);
        others.any(|(.., reached)| reached.contains(path))
    };
    let mut order: Vec<_> = mains
        .iter()
        .map(|(far, path, _)| {
            let main = path.file_stem().is_some_and(|name| name == "main");
            (included(path), *far, !main, path.clone())
        })
        .collect();
    order.sort();
    order.into_iter().map(|(.., path)| path).collect()
}

/// The main files a file can be opened in: those that no other one includes.
pub fn find_books(file: &Path, read: Read) -> Vec<PathBuf> {
    let mains = find_mains(file, read);
    let inside = |main: &PathBuf, other: &PathBuf| {
        let folder = other.parent().unwrap_or(Path::new(""));
        reached(folder, other, read, &mut HashMap::new()).contains(main)
    };
    let top = |main: &&PathBuf| !mains.iter().any(|m| m != *main && inside(main, m));
    let top: Vec<_> = mains.iter().filter(top).cloned().collect();
    // Two files that include each other are one as good as the other.
    if top.is_empty() { mains } else { top }
}

/// The parts of a name with a number: what is before it, the number and the rest.
fn numbered(name: &str) -> Option<(&str, &str, &str)> {
    let start = name.find(|c: char| c.is_ascii_digit())?;
    let digits = &name[start..];
    let end = digits.find(|c: char| !c.is_ascii_digit());
    let (number, rest) = digits.split_at(end.unwrap_or(digits.len()));
    Some((&name[..start], number, rest))
}

/// The Typst files of a folder, by name; not those that are elsewhere through a link.
fn texts_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(files) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = files
        .flatten()
        .filter(|file| {
            let kind = file.file_type();
            kind.is_ok_and(|kind| kind.is_file())
                && Path::new(&file.file_name())
                    .extension()
                    .is_some_and(|e| e == "typ")
        })
        .map(|file| file.path())
        .collect();
    paths.sort();
    paths.truncate(MOST_FILES);
    paths
}

/// The files included from `main`, directly or not.
fn reached(
    folder: &Path,
    main: &Path,
    read: Read,
    texts: &mut HashMap<PathBuf, Vec<String>>,
) -> HashSet<PathBuf> {
    let mut found = HashSet::new();
    let mut open = vec![main.to_path_buf()];
    while let Some(path) = open.pop() {
        let names = texts.entry(path.clone()).or_insert_with(|| {
            let text = read(&path).filter(|text| text.contains("include"));
            let links = text.map(|text| links(&Source::detached(text)));
            let links = links.unwrap_or_default().into_iter();
            links.filter(|l| l.include).map(|l| l.name).collect()
        });
        let Ok(place) = VirtualPath::virtualize(folder, &path) else {
            continue;
        };
        for name in names.iter() {
            let next = beside(&place, name).and_then(|p| p.realize(folder).ok());
            if let Some(next) = next
                && found.len() < MOST_PARTS
                && found.insert(next.clone())
            {
                open.push(next);
            }
        }
    }
    found
}

impl Project {
    /// Reads a project from its main file.
    pub fn read(main: &Path, read: Read) -> Self {
        let mut project = Self {
            folder: main.parent().map(Path::to_path_buf).unwrap_or_default(),
            ..Self::default()
        };
        project.parts.push(Part {
            path: main.to_path_buf(),
            depth: 0,
            parent: None,
            include: 0..0,
            title: String::new(),
            trouble: None,
        });
        project.read_again(read);
        project
    }

    /// Reads all the texts again; only for those that changed there is something to do.
    pub fn read_again(&mut self, read: Read) {
        let old = std::mem::take(&mut self.texts);
        let mut main = self.parts.swap_remove(0);
        main.title = name_of(&main.path);
        main.trouble = None;
        self.parts.clear();
        self.add(main, read, &old);
    }

    fn add(&mut self, mut part: Part, read: Read, old: &HashMap<PathBuf, Arc<Text>>) {
        if self.parts.len() >= MOST_PARTS {
            return;
        }
        let mut above = part.parent;
        while let Some(index) = above {
            if self.parts[index].path == part.path {
                part.trouble = Some(Trouble::Circular);
            }
            above = self.parts[index].parent;
        }
        let text = match self.texts.get(&part.path) {
            Some(text) => Some(text.clone()),
            None => read(&part.path).map(|text| match old.get(&part.path) {
                Some(known) if known.document.text() == text => known.clone(),
                _ => Arc::new(Text::new(&text)),
            }),
        };
        let index = self.parts.len();
        let Some(text) = text.filter(|_| part.trouble.is_none()) else {
            part.trouble.get_or_insert(Trouble::Missing);
            self.parts.push(part);
            return;
        };
        self.texts.insert(part.path.clone(), text.clone());
        if index > 0
            && let Some(first) = text.headings().next()
        {
            part.title.clone_from(&first.text);
        }
        let (path, depth) = (part.path.clone(), part.depth + 1);
        self.parts.push(part);
        for link in text.links.iter().filter(|link| link.include) {
            let next = VirtualPath::virtualize(&self.folder, &path).ok();
            let next = next.and_then(|place| beside(&place, &link.name));
            let next = next.and_then(|place| place.realize(&self.folder).ok());
            // Out of the project: Typst would not read it.
            let outside = next.is_none();
            let next = next.unwrap_or_else(|| path.with_file_name(&link.name));
            let part = Part {
                title: name_of(&next),
                path: next,
                depth,
                parent: Some(index),
                include: link.code.clone(),
                trouble: outside.then_some(Trouble::Missing),
            };
            self.add(part, read, old);
        }
    }

    /// The parts in the order of the text; the first one is the main file.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn main(&self) -> &Path {
        self.parts.first().map_or(Path::new(""), |main| &main.path)
    }

    /// The files that can be read, each once, in the order of the text.
    pub fn files(&self) -> Vec<&Path> {
        let mut seen = HashSet::new();
        let readable = self.parts.iter().filter(|part| part.trouble.is_none());
        readable
            .map(|part| part.path.as_path())
            .filter(|path| seen.insert(*path))
            .collect()
    }

    /// The text of a file, as it was read.
    pub fn text(&self, file: &Path) -> Option<&str> {
        self.texts.get(file).map(|text| text.document.text())
    }

    fn known(&self) -> impl Iterator<Item = (&Path, &Text)> {
        let files = self.files().into_iter();
        files.filter_map(|file| Some((file, &**self.texts.get(file)?)))
    }

    /// The headings in the order they are read in, with the part each one is in.
    pub fn outline(&self) -> Vec<(usize, Place)> {
        let mut out = Vec::new();
        if !self.parts.is_empty() {
            self.add_headings(0, &mut out);
        }
        out
    }

    fn add_headings(&self, index: usize, out: &mut Vec<(usize, Place)>) {
        let part = &self.parts[index];
        let Some(text) = self.texts.get(&part.path) else {
            return;
        };
        if part.trouble.is_some() {
            return;
        }
        let mut headings = text.headings().peekable();
        for (inner, child) in self.children(index) {
            while let Some(heading) = headings.next_if(|h| h.start < child.include.start) {
                out.push((index, heading.clone()));
            }
            self.add_headings(inner, out);
        }
        out.extend(headings.map(|heading| (index, heading.clone())));
    }

    /// The parts included directly in another one.
    fn children(&self, index: usize) -> impl Iterator<Item = (usize, &Part)> {
        let parts = self.parts.iter().enumerate().skip(index + 1);
        parts.filter(move |(_, part)| part.parent == Some(index))
    }

    /// The places a reference can lead to, with their files.
    pub fn places(&self) -> Vec<(PathBuf, Place)> {
        let mut out = Vec::new();
        for (file, text) in self.known() {
            // Two labels with the same name would be of no use.
            let twice = self.parts.iter().filter(|p| p.path == file).count() > 1;
            for place in &text.places {
                let mut place = place.clone();
                place.repeated |= twice;
                if place.is_reachable() {
                    out.push((file.to_path_buf(), place));
                }
            }
        }
        out
    }

    /// How to refer from the file `from` to a place given by [`Project::places`].
    pub fn reference(&self, from: &Path, file: &Path, place: &Place) -> Reference {
        let mut used = Vec::new();
        for (_, text) in self.known() {
            references::labels(&LinkedNode::new(text.source.root()), &mut used);
        }
        let label = match &place.label {
            Some(label) => label.clone(),
            None => references::label_apart(place, &used),
        };
        let code = references::label_code(&label);
        let numbered = self.has_numbers(from) || self.has_numbers(file);
        let code = if place.kind == PlaceKind::Heading && !numbered {
            format!("#link({code})[{}]", escape_all(&place.text))
        } else {
            match code.strip_prefix('<').and_then(|c| c.strip_suffix('>')) {
                Some(name) => format!("@{name}"),
                None => format!("#ref({code})"),
            }
        };
        let label = place.label.is_none().then(|| Change {
            file: file.to_path_buf(),
            range: place.end..place.end,
            text: format!(" <{label}>"),
        });
        Reference { code, label }
    }

    /// Whether the headings of a file have numbers, by a rule of its own or of the files
    /// it is included in.
    fn has_numbers(&self, file: &Path) -> bool {
        let mut at = self.parts.iter().position(|part| part.path == file);
        while let Some(index) = at {
            let part = &self.parts[index];
            let text = self.texts.get(&part.path);
            if text
                .is_some_and(|t| references::numbered_headings(&LinkedNode::new(t.source.root())))
            {
                return true;
            }
            at = part.parent;
        }
        false
    }

    /// The bibliographies asked for in any of the files.
    pub fn bibliographies(&self) -> Vec<Bibliography> {
        let mut out = Vec::new();
        for (file, text) in self.known() {
            if !text.document.text().contains("bibliography") {
                continue;
            }
            let Ok(place) = VirtualPath::virtualize(&self.folder, file) else {
                continue;
            };
            let root = LinkedNode::new(text.source.root());
            for (name, code) in references::bibliographies(&root) {
                let path = beside(&place, &name).and_then(|p| p.realize(&self.folder).ok());
                out.extend(path.map(|path| Bibliography {
                    path,
                    file: file.to_path_buf(),
                    code,
                }));
            }
        }
        out
    }

    /// The places where a text is, in all the files.
    pub fn find(&self, query: &Query) -> Vec<(PathBuf, Range<usize>)> {
        self.known()
            .flat_map(|(file, text)| {
                let found = text.document.find(query).into_iter();
                found.map(move |range| (file.to_path_buf(), range))
            })
            .collect()
    }

    /// How many words there are: a file included twice is read twice.
    pub fn words(&self) -> usize {
        let count: HashMap<_, _> = self
            .known()
            .map(|(file, text)| (file, text.document.words()))
            .collect();
        let shown = self.parts.iter().filter(|part| part.trouble.is_none());
        shown.filter_map(|p| count.get(p.path.as_path())).sum()
    }

    // ------------------------------------------------------------- structure

    /// Includes `file` after a part, in the same file; after the main one, at the end of
    /// it but before the bibliography.
    pub fn add_after(&self, index: usize, file: &Path) -> Option<Change> {
        let part = self.parts.get(index)?;
        let last = self.children(0).last().map(|(last, _)| last);
        let anchor = if index == 0 { last } else { Some(index) };
        let Some(anchor) = anchor else {
            let text = self.text(&part.path)?;
            let code = format!("#include \"{}\"", self.name_from(&part.path, file)?);
            let root = Source::detached(text);
            let list = LinkedNode::new(root.root()).children().find(|node| {
                call_name(node).as_deref() == Some("bibliography")
                    && node.prev_sibling_kind() == Some(SyntaxKind::Hash)
            });
            let new = match list {
                Some(list) => {
                    let at = list.offset() - 1;
                    format!("{}{code}\n\n{}", &text[..at], &text[at..])
                }
                None if text.trim().is_empty() => format!("{code}\n"),
                None => format!("{}\n\n{code}\n", text.trim_end()),
            };
            return change(&part.path, text, &new);
        };
        let part = &self.parts[anchor];
        let parent = &self.parts[part.parent?].path;
        let text = self.text(parent)?;
        let hash = if text[part.include.clone()].starts_with('#') {
            "#"
        } else {
            ""
        };
        let code = format!("{hash}include \"{}\"", self.name_from(parent, file)?);
        let new = with_line(text, &part.include, &code, false);
        change(parent, text, &new)
    }

    /// Where a new chapter after a part goes: next to those that are in the same file, with
    /// the number after theirs and the words of its title, if that is how they are called.
    pub fn new_file(
        &self,
        after: usize,
        title: &str,
        taken: &dyn Fn(&Path) -> bool,
    ) -> Option<PathBuf> {
        let parent = self.parts.get(after)?.parent.unwrap_or(0);
        let beside: Vec<_> = self.children(parent).map(|(_, part)| &part.path).collect();
        let names = beside.iter().filter_map(|path| {
            let (before, number, rest) = numbered(path.file_stem()?.to_str()?)?;
            Some((*path, before, number, rest))
        });
        let names: Vec<_> = names.collect();
        let most = names.iter().filter_map(|n| n.2.parse::<u32>().ok()).max();
        let (folder, before, width, rest) = match (names.last(), beside.last()) {
            (Some((path, before, number, rest)), _) => {
                (path.parent()?.to_owned(), *before, number.len(), *rest)
            }
            (None, Some(path)) => (path.parent()?.to_owned(), "", 0, ""),
            (None, None) => {
                let parent = self.parts[parent].path.parent()?;
                (parent.join("chapters"), "", 2, "-")
            }
        };
        let gap: String = rest.chars().take_while(|c| !c.is_alphanumeric()).collect();
        let between = if gap.contains('_') { "_" } else { "-" };
        let words = title
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join(between);
        let number = most.map_or(1, |most| most + 1);
        let name = match (width, before.is_empty(), rest.is_empty()) {
            (0, ..) if words.is_empty() => "chapter".to_owned(),
            (0, ..) => words,
            // As in `chapter3`.
            (_, false, true) => format!("{before}{number:0width$}"),
            _ if words.is_empty() => format!("{before}{number:0width$}"),
            _ => {
                let gap = if gap.is_empty() { "-" } else { &gap };
                format!("{before}{number:0width$}{gap}{words}")
            }
        };
        let names = std::iter::once(format!("{name}.typ"))
            .chain((2..1000).map(|n| format!("{name}{between}{n}.typ")));
        names
            .map(|name| folder.join(name))
            .find(|path| !taken(path))
    }

    /// The text of a new chapter: its title, as large as that of the part it follows.
    pub fn new_text(&self, after: usize, title: &str) -> String {
        let near = |index: usize| {
            let part = self.parts.get(index)?;
            let first = self.texts.get(&part.path)?.headings().next()?;
            Some(first.level.max(1))
        };
        let last = self.children(0).last().map(|(index, _)| index);
        let level = if after == 0 {
            last.and_then(near)
        } else {
            near(after)
        };
        let signs = "=".repeat(level.unwrap_or(1));
        format!("{signs} {}\n\n", escape_all(title))
    }

    /// Moves a part before another one of the same file, or after all of them.
    pub fn move_before(&self, index: usize, before: Option<usize>) -> Option<Change> {
        let part = self.parts.get(index)?;
        let parent = part.parent?;
        let (target, first) = match before {
            Some(before) => (before, true),
            None => (self.children(parent).last()?.0, false),
        };
        let place = &self.parts.get(target)?;
        if target == index || place.parent != Some(parent) {
            return None;
        }
        let parent = &self.parts[parent].path;
        let text = self.text(parent)?;
        let code = &text[part.include.clone()];
        let mut new = with_line(text, &place.include, code, first);
        let added = new.len() - text.len();
        let moved = if place.include.start < part.include.start {
            added
        } else {
            0
        };
        let old = part.include.start + moved..part.include.end + moved;
        new = without_line(&new, &old);
        change(parent, text, &new)
    }

    /// Takes a part away from the file it is included in. Its own file stays.
    pub fn take_away(&self, index: usize) -> Option<Change> {
        let part = self.parts.get(index)?;
        let parent = &self.parts[part.parent?].path;
        let text = self.text(parent)?;
        change(parent, text, &without_line(text, &part.include))
    }

    /// Includes another file in place of a part, as when it was renamed.
    pub fn renamed(&self, index: usize, file: &Path) -> Option<Change> {
        let part = self.parts.get(index)?;
        let parent = &self.parts[part.parent?].path;
        let text = self.text(parent)?;
        let start = part.include.start + text[part.include.clone()].find('"')?;
        let new = format!("\"{}\"", self.name_from(parent, file)?);
        Some(Change {
            file: parent.clone(),
            range: start..part.include.end,
            text: new,
        })
    }

    /// How a file is written in the code of another one.
    fn name_from(&self, from: &Path, file: &Path) -> Option<String> {
        let from = VirtualPath::virtualize(&self.folder, from).ok()?.parent()?;
        let to = VirtualPath::virtualize(&self.folder, file).ok()?;
        let name = to.relative_from(&from).to_string();
        Some(name.replace('\\', "\\\\").replace('"', "\\\""))
    }

    /// The parts with their depth, for tests and messages.
    pub fn describe(&self) -> String {
        let mut out = String::new();
        for part in &self.parts {
            let name = part.path.strip_prefix(&self.folder).unwrap_or(&part.path);
            let trouble = part.trouble.map_or(String::new(), |t| format!(" ({t:?})"));
            let indent = "  ".repeat(part.depth);
            let _ = writeln!(out, "{indent}{}: {}{trouble}", name.display(), part.title);
        }
        out
    }
}

impl Text {
    fn new(text: &str) -> Self {
        let document = Document::new(text);
        let source = Source::detached(text);
        Self {
            links: links(&source),
            places: document.places(),
            source,
            document,
        }
    }

    fn headings(&self) -> impl Iterator<Item = &Place> {
        let places = self.places.iter();
        places.filter(|place| place.kind == PlaceKind::Heading)
    }
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// The line with only this code, with its end.
fn line_of(text: &str, code: &Range<usize>) -> Option<Range<usize>> {
    let start = text[..code.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[code.end..].find('\n');
    let end = end.map_or(text.len(), |at| code.end + at + 1);
    let alone =
        text[start..code.start].trim().is_empty() && matches!(text[code.end..end].trim(), "" | ";");
    alone.then_some(start..end)
}

fn is_blank(line: Option<&str>) -> bool {
    line.is_none_or(|line| line.trim().is_empty())
}

/// The text with one more line of code, after another one or before it, divided from it as
/// that is from the others.
fn with_line(text: &str, by: &Range<usize>, code: &str, before: bool) -> String {
    let Some(line) = line_of(text, by) else {
        // In the middle of other things.
        return match before {
            true => format!("{}{code}\n{}", &text[..by.start], &text[by.start..]),
            false => format!("{}\n{code}{}", &text[..by.end], &text[by.end..]),
        };
    };
    let indent = &text[line.start..by.start];
    let apart = is_blank(text[..line.start].lines().next_back())
        && is_blank(text[line.end..].lines().next());
    let blank = if apart { "\n" } else { "" };
    if before {
        let at = line.start;
        return format!("{}{indent}{code}\n{blank}{}", &text[..at], &text[at..]);
    }
    let (head, rest) = text.split_at(line.end);
    let end = if head.ends_with('\n') { "" } else { "\n" };
    format!("{head}{end}{blank}{indent}{code}\n{rest}")
}

/// The text without some code, nor the line it was alone on.
fn without_line(text: &str, code: &Range<usize>) -> String {
    let Some(mut line) = line_of(text, code) else {
        return format!("{}{}", &text[..code.start], &text[code.end..]);
    };
    let (above, below) = (&text[..line.start], &text[line.end..]);
    if is_blank(above.lines().next_back()) && is_blank(below.lines().next()) {
        // Only one of the two empty lines around it stays.
        if let Some(end) = below.find('\n') {
            line.end += end + 1;
        } else if let Some(before) = above.strip_suffix('\n') {
            line.start = before.rfind('\n').map_or(0, |at| at + 1);
        }
    }
    format!("{}{}", &text[..line.start], &text[line.end..])
}

/// What is different between two texts of a file.
fn change(file: &Path, old: &str, new: &str) -> Option<Change> {
    let same = old.bytes().zip(new.bytes());
    let mut start = same.take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(start) {
        start -= 1;
    }
    let most = old.len().min(new.len()) - start;
    let same = old.bytes().rev().zip(new.bytes().rev());
    let mut end = same.take(most).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - end) {
        end -= 1;
    }
    (old != new).then(|| Change {
        file: file.to_path_buf(),
        range: start..old.len() - end,
        text: new[start..new.len() - end].to_owned(),
    })
}
