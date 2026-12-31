//! Compilation and rendering, without any graphical interface.

use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use typst::diag::SourceDiagnostic;
use typst::ecow::{EcoVec, eco_vec};
use typst::layout::PageRanges;
use typst::syntax::{DiagSpan, FileId, LinkedNode, Side, Source, Span, SyntaxKind, VirtualRoot};
use typst::{World, WorldExt};
use typst_kit::fonts::FontStore;
use typst_layout::{Page, PagedDocument};
use typst_pdf::PdfOptions;
use typst_render::RenderOptions;

use crate::map::{Hit, PageMap, Spot};
use crate::model::{Document, PLACEHOLDER};
use crate::project::{Link, linked, links};
use crate::spelling::{Speller, wrong_words};
use crate::syntax::{call_name, code_around};
use crate::world::{EditorWorld, Root, load_fonts};

/// How many layouts a result that Typst sets aside survives without being used: what the
/// last one did not need goes. On 144 pages each more keeps over 200 MB.
const CACHE_AGE: usize = 1;

/// The same after a compilation that failed, which does not get as far as the pages: what
/// it did not use is still needed when the code that does not work is set aside.
const CACHE_AGE_FAILED: usize = 10;

/// How many pieces of code that do not work are set aside to show the rest.
const MOST_PROBLEMS: usize = 8;

/// The wrong words of a text, and the text they were found in.
pub type Misspelled = (String, Vec<Range<usize>>);

/// A laid out project with the map of its active file to the text.
#[derive(Clone)]
pub struct Layout {
    pub document: PagedDocument,
    /// The letters of the active file can be edited; the others belong to other files.
    pub map: Arc<PageMap>,
    /// The code set aside because it does not work, in any file.
    pub broken: Vec<(PathBuf, Range<usize>)>,
    root: Root,
    active: FileId,
    /// The files as they were laid out: only the one that was active has stand-ins.
    sources: Arc<HashMap<FileId, Source>>,
    written: FileId,
    placeholders: Vec<usize>,
    /// The maps made so far.
    maps: Arc<Mutex<HashMap<FileId, Arc<PageMap>>>>,
}

/// Where the caret gets to with a step.
#[derive(Debug, Clone, PartialEq)]
pub enum Reached {
    /// In the active file.
    Here(usize, Spot),
    /// In another one, at this offset.
    Elsewhere(PathBuf, usize, Spot),
}

impl Layout {
    /// The file the map is of.
    pub fn active(&self) -> PathBuf {
        self.root.path(self.active)
    }

    /// The Typst files of the project this layout was made from, in no order.
    pub fn files(&self) -> Vec<PathBuf> {
        self.sources.keys().map(|id| self.root.path(*id)).collect()
    }

    /// The same pages with the map of another file: nothing is laid out again.
    pub fn for_file(&self, file: &Path) -> Option<Self> {
        let active = self.root.id(file)?;
        let map = self.map_of(active)?;
        Some(Self {
            map,
            active,
            ..self.clone()
        })
    }

    /// What is at a point of a page, and in which file. In the active one it is what
    /// [`PageMap::hit`] says for its text.
    pub fn hit(&self, text: &str, page: usize, x: f32, y: f32) -> Option<(PathBuf, Hit)> {
        let own = self.map.hit(text, page, x, y);
        let file = match &own {
            Some(Hit::Code(_)) => None,
            _ => self.map.foreign_near(page, x, y),
        };
        let Some(file) = file else {
            return own.map(|hit| (self.active(), hit));
        };
        let hit = self.map_of(file)?.hit(&self.text(file)?, page, x, y)?;
        Some((self.root.path(file), hit))
    }

    /// The caret one line above or below, as [`PageMap::step`], also when that line is of
    /// another file. With `x` far to the left or to the right it is the start or the end
    /// of the line: where the arrows to the sides go from the end of a file.
    pub fn step(&self, text: &str, from: Spot, x: f32, down: bool) -> Option<Reached> {
        let own = self.map.step(text, from, x, down);
        self.step_elsewhere(&own, from, x, down)
            .or_else(|| own.map(|(offset, spot)| Reached::Here(offset, spot)))
    }

    /// The same line after line, until one is `enough` or is of another file.
    pub fn steps(
        &self,
        text: &str,
        from: Spot,
        x: f32,
        down: bool,
        enough: impl Fn(&Spot) -> bool,
    ) -> Option<Reached> {
        if self.sources.len() < 2 {
            let reached = self.map.steps(text, from, x, down, enough);
            return reached.map(|(offset, spot)| Reached::Here(offset, spot));
        }
        let mut last = None;
        let mut seen = Vec::new();
        let mut spot = from;
        while let Some(reached) = self.step(text, spot, x, down) {
            let Reached::Here(_, at) = &reached else {
                return Some(reached);
            };
            // It would go around in circles.
            if seen.contains(at) {
                break;
            }
            seen.push(*at);
            spot = *at;
            last = Some(reached);
            if enough(&spot) {
                break;
            }
        }
        last
    }

    /// The first line of another file between a place and what the map of the active one
    /// says is next.
    fn step_elsewhere(
        &self,
        own: &Option<(usize, Spot)>,
        from: Spot,
        x: f32,
        down: bool,
    ) -> Option<Reached> {
        if self.map.is_aside(&from) {
            return None;
        }
        let pages = self.document.pages().len();
        let middle = |spot: &Spot| (spot.top + spot.bottom) / 2.0;
        let mut page = from.page;
        loop {
            let start = (page == from.page).then(|| middle(&from));
            let end = own.as_ref().filter(|(_, spot)| spot.page == page);
            let end = end.map(|(_, spot)| middle(spot));
            let nearer = |a: f32, b: f32| if down { a < b } else { a > b };
            let mut best: Option<(f32, FileId, Arc<PageMap>)> = None;
            for file in self.map.foreign_between(page, start, end, down) {
                let Some(map) = self.map_of(file) else {
                    continue;
                };
                let line = map.line_after(page, start, down).filter(|line| {
                    end.is_none_or(|end| nearer(*line, end - if down { 3.0 } else { -3.0 }))
                });
                if let Some(line) = line
                    && best.as_ref().is_none_or(|(known, ..)| nearer(line, *known))
                {
                    best = Some((line, file, map));
                }
            }
            if let Some((line, file, map)) = best {
                let (offset, spot) = map.on_line(&self.text(file)?, page, x, line)?;
                return Some(Reached::Elsewhere(self.root.path(file), offset, spot));
            }
            if own.as_ref().is_some_and(|(_, spot)| spot.page == page) {
                return None;
            }
            page = if down { page + 1 } else { page.checked_sub(1)? };
            if page >= pages {
                return None;
            }
        }
    }

    /// The first place where something is written, or the last, in whatever file.
    pub fn edge(&self, last: bool) -> Option<(PathBuf, usize, Spot)> {
        let pages = 0..self.document.pages().len();
        let maps: Vec<_> = self
            .sources
            .keys()
            .filter_map(|file| Some((*file, self.map_of(*file)?)))
            .collect();
        let on_page = |page: usize| {
            let lines = maps
                .iter()
                .filter_map(|(file, map)| Some((map.line_after(page, None, !last)?, *file, map)));
            let order = |a: &(f32, _, _), b: &(f32, _, _)| a.0.total_cmp(&b.0);
            let (line, file, map) = match last {
                true => lines.max_by(order)?,
                false => lines.min_by(order)?,
            };
            // Far off the page, but not so far that distances lose precision.
            let x = if last { 1.0e5 } else { -1.0e5 };
            let (offset, spot) = map.on_line(&self.text(file)?, page, x, line)?;
            Some((self.root.path(file), offset, spot))
        };
        match last {
            true => pages.rev().find_map(on_page),
            false => pages.into_iter().find_map(on_page),
        }
    }

    /// The pages from the first to the last with something of a file, or of those that it
    /// includes.
    pub fn pages_of(&self, file: &Path) -> Option<Range<usize>> {
        let mut open = vec![self.root.id(file)?];
        let mut seen = HashSet::new();
        let mut pages: Option<Range<usize>> = None;
        while let Some(file) = open.pop() {
            if !seen.insert(file) {
                continue;
            }
            let (Some(source), Some(map)) = (self.sources.get(&file), self.map_of(file)) else {
                continue;
            };
            let included = links(source).into_iter().filter(|link| link.include);
            open.extend(included.filter_map(|link| linked(file, &link.name)));
            if let Some(own) = map.written_pages() {
                pages = Some(match pages {
                    Some(known) => known.start.min(own.start)..known.end.max(own.end),
                    None => own,
                });
            }
        }
        pages
    }

    /// The active file with the files around it, from the main one, and where each one
    /// includes the next. Nothing if it is not included once, outside of anything else.
    pub(crate) fn chain(&self) -> Option<Vec<(Source, Link)>> {
        type Chain = Vec<(Source, Link)>;
        fn search(layout: &Layout, file: FileId, chain: &mut Chain, found: &mut Vec<Chain>) {
            if file == layout.active {
                found.push(chain.clone());
            }
            let Some(source) = layout.sources.get(&file) else {
                return;
            };
            for link in links(source).into_iter().filter(|link| link.include) {
                let Some(next) = linked(file, &link.name) else {
                    continue;
                };
                let inside = next == layout.root.main()
                    || chain
                        .iter()
                        .any(|(known, _)| known.id() == next || known.id() == file);
                if !inside && next != file && found.len() < 2 {
                    chain.push((source.clone(), link));
                    search(layout, next, chain, found);
                    chain.pop();
                }
            }
        }
        if self.active == self.root.main() {
            return Some(Vec::new());
        }
        let mut found = Vec::new();
        search(self, self.root.main(), &mut Vec::new(), &mut found);
        let chain = found.pop().filter(|_| found.is_empty())?;
        chain.iter().all(|(_, link)| link.top).then_some(chain)
    }

    pub(crate) fn sources(&self) -> &HashMap<FileId, Source> {
        &self.sources
    }

    /// The places of the text of the active file that have a stand-in on the page.
    pub(crate) fn stand_ins(&self) -> &[usize] {
        match self.active == self.written {
            true => &self.placeholders,
            false => &[],
        }
    }

    pub(crate) fn active_id(&self) -> FileId {
        self.active
    }

    /// Where what has this span is in the text of the active file, if it is of this kind.
    pub(crate) fn place_of(
        &self,
        span: Span,
        is_right: impl Fn(SyntaxKind) -> bool,
    ) -> Option<Range<usize>> {
        let source = self.sources.get(&self.active)?;
        let node = source.find(span).filter(|node| is_right(node.kind()))?;
        let range = node.range();
        if self.active != self.written {
            return Some(range);
        }
        let len = PLACEHOLDER.len_utf8();
        let back = |pos: usize| {
            let before = |(i, place): &(usize, &usize)| **place + i * len < pos;
            let count = self
                .placeholders
                .iter()
                .enumerate()
                .take_while(before)
                .count();
            pos - count * len
        };
        Some(back(range.start)..back(range.end))
    }

    fn map_of(&self, file: FileId) -> Option<Arc<PageMap>> {
        let known = |maps: &HashMap<_, Arc<PageMap>>| maps.get(&file).cloned();
        let maps = || self.maps.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(map) = known(&maps()) {
            return Some(map);
        }
        let source = self.sources.get(&file)?;
        let map = Arc::new(PageMap::new(&self.document, source, Vec::new()));
        maps().insert(file, map.clone());
        Some(map)
    }

    /// The other files with something on these pages.
    pub fn others_on(&self, pages: Range<usize>) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for page in pages {
            for file in self.map.foreign_between(page, None, None, true) {
                if !files.contains(&file) {
                    files.push(file);
                }
            }
        }
        files.into_iter().map(|id| self.root.path(id)).collect()
    }

    /// The wrong words of a file, in the text these pages were made from. `known` are those
    /// found before with their text: if it is the same, nothing is read again.
    pub fn misspelled(
        &self,
        file: &Path,
        speller: &Speller,
        known: Option<Misspelled>,
    ) -> Option<Misspelled> {
        let source = self.sources.get(&self.root.id(file)?)?;
        known.filter(|(text, _)| text == source.text()).or_else(|| {
            let words = wrong_words(&LinkedNode::new(source.root()), speller);
            Some((source.text().to_owned(), words))
        })
    }

    /// Where places of the text of a file are on some pages: page, left, top, right and
    /// bottom.
    pub fn marks(
        &self,
        file: &Path,
        places: &[Range<usize>],
        pages: Range<usize>,
    ) -> Vec<(usize, [f32; 4])> {
        let source = self.root.id(file).and_then(|id| self.sources.get(&id));
        source.map_or(Vec::new(), |source| {
            PageMap::marks(&self.document, source, places, pages)
        })
    }

    /// The text these pages were made from, as the document of the file has it.
    pub fn text_of(&self, file: &Path) -> Option<String> {
        self.text(self.root.id(file)?)
    }

    /// The text of a file as its document has it.
    fn text(&self, file: FileId) -> Option<String> {
        let text = self.sources.get(&file)?.text();
        Some(if file == self.written {
            without_placeholders(text, &self.placeholders)
        } else {
            text.to_owned()
        })
    }
}

/// The text of a document from the one laid out; the places of the stand-ins are the ones
/// without them.
pub fn without_placeholders(text: &str, placeholders: &[usize]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (i, place) in placeholders.iter().enumerate() {
        let at = place + i * PLACEHOLDER.len_utf8();
        out.push_str(&text[done..at]);
        done = at + PLACEHOLDER.len_utf8();
    }
    out.push_str(&text[done..]);
    out
}

/// Pixels that can be shared without copying them.
#[derive(Clone)]
pub struct Pixels(Arc<Vec<u8>>);

impl AsRef<[u8]> for Pixels {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl From<Vec<u8>> for Pixels {
    fn from(data: Vec<u8>) -> Self {
        Self(Arc::new(data))
    }
}

/// An RGBA image with premultiplied alpha.
#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub data: Pixels,
}

/// Compiles the versions of one project, which can be a document alone.
pub struct Engine {
    world: EditorWorld,
    /// The stand-ins in the text of the active file.
    placeholders: Vec<usize>,
    /// What was seen of the files, by the hash of their text.
    known: HashMap<FileId, (u128, Known)>,
    /// What the last layout was made from.
    last: u128,
    unchanged: bool,
}

/// What has to be known of a file before it is laid out.
#[derive(Clone)]
struct Known {
    /// The files it names, and whether they are included.
    next: Vec<(FileId, bool)>,
    endless: Option<Range<usize>>,
}

pub(crate) fn shared_fonts() -> Arc<FontStore> {
    static FONTS: OnceLock<Arc<FontStore>> = OnceLock::new();
    FONTS.get_or_init(load_fonts).clone()
}

/// The names of the available font families.
pub fn font_families() -> Vec<String> {
    shared_fonts()
        .book()
        .families()
        .map(|(name, _)| name.to_owned())
        .collect()
}

impl Engine {
    /// An engine for the file at `path`: images and imports are relative to it. It is the
    /// active file until another one is.
    pub fn new(path: Option<&Path>) -> Self {
        Self {
            world: EditorWorld::new(path, shared_fonts()),
            placeholders: Vec::new(),
            known: HashMap::new(),
            last: 0,
            unchanged: false,
        }
    }

    /// Makes another file of the project the active one: the next texts are its own. The
    /// one of before keeps its last text. False if it is not in the folder of the project.
    pub fn set_active(&mut self, file: &Path) -> bool {
        let Some(id) = self.world.root().id(file) else {
            return false;
        };
        let old = self.world.active();
        if id != old {
            let placeholders = std::mem::take(&mut self.placeholders);
            if !placeholders.is_empty()
                && let Ok(source) = self.world.active_source()
            {
                let text = without_placeholders(source.text(), &placeholders);
                self.world.set_file(old, Some(&text));
            }
            self.world.set_active(id);
        }
        true
    }

    /// The text of a file open in the editor that is not the active one; without a text,
    /// it is read from disk again.
    pub fn set_file(&mut self, file: &Path, text: Option<&str>) {
        if let Some(id) = self.world.root().id(file) {
            if id == self.world.active() {
                self.placeholders.clear();
            }
            self.world.set_file(id, text);
        }
    }

    /// Lays out the current state of a document, which is the active file.
    pub fn layout(&mut self, doc: &Document) -> Result<Layout, String> {
        let (text, placeholders) = doc.layout_text();
        self.layout_text(&text, placeholders)
    }

    /// Lays out the project with this text in the active file; `placeholders` are the
    /// offsets of the stand-ins.
    pub fn layout_text(&mut self, text: &str, placeholders: Vec<usize>) -> Result<Layout, String> {
        self.set_text(text, placeholders);
        match self.compile() {
            Ok(document) => Ok(self.with_map(document, Vec::new())),
            Err(problem) => Err(problem.message),
        }
    }

    /// Like [`Engine::layout_text`], but code that does not work is replaced by a sign
    /// on the page, in whatever file it is: the rest can still be seen and edited. The
    /// error comes along, with the name of its file if it is not the active one.
    pub fn layout_anyway(
        &mut self,
        text: &str,
        placeholders: Vec<usize>,
    ) -> Result<(Layout, Option<String>), String> {
        self.set_text(text, placeholders);
        let mut message = None;
        let mut broken = Vec::new();
        for _ in 0..=MOST_PROBLEMS {
            let problem = match self.compile() {
                Ok(document) => return Ok((self.with_map(document, broken), message)),
                Err(problem) => problem,
            };
            let message = message.get_or_insert(problem.message);
            let mut places = problem.places;
            places.sort_by_key(|(_, range)| range.start);
            let mut patched: HashMap<FileId, (Source, usize)> = HashMap::new();
            let mut changed = false;
            for (file, place) in places {
                let Ok(source) = self.world.source(file) else {
                    continue;
                };
                let (source, done) = patched.entry(file).or_insert((source, 0));
                if place.start >= *done {
                    *done = place.end;
                    let sign = sign(place.len());
                    if source.text()[place.clone()] != sign {
                        changed = true;
                        source.edit(place.clone(), &sign);
                        broken.push((file, place));
                    }
                }
            }
            if !changed {
                return Err(message.clone());
            }
            for (file, (source, _)) in patched {
                self.world.patch(file, source);
            }
        }
        Err(message.unwrap_or_default())
    }

    fn set_text(&mut self, text: &str, placeholders: Vec<usize>) {
        self.world.set_text(text);
        self.placeholders = placeholders;
    }

    /// Whether the last layout was of the same files as the one before.
    pub fn is_unchanged(&self) -> bool {
        self.unchanged
    }

    /// Compiles the files as they are now.
    fn compile(&mut self) -> Result<PagedDocument, Problem> {
        let active = self.world.active();
        let (included, endless) = self.look_through();
        if let Some((file, code)) = endless {
            let source = self.world.source(file);
            let source = source.as_ref().map_or("", |source| source.text());
            let message = ENDLESS.replace("{}", &source[code.clone()]);
            return Err(Problem {
                message: in_file(file, active, message),
                places: vec![(file, code)],
            });
        }
        let result = compile(&self.world);
        // The same text again uses only the last result, not those it was made from: they
        // would go, and the next letter would wait for a layout from the beginning.
        self.unchanged = false;
        if result.is_ok() {
            let now = self.world.used_hash();
            self.unchanged = std::mem::replace(&mut self.last, now) == now;
        }
        if !self.unchanged {
            comemo::evict(match result {
                Ok(_) => CACHE_AGE,
                Err(_) => CACHE_AGE_FAILED,
            });
        }
        result.map_err(|errors| {
            let places: Vec<_> = errors.iter().map(|e| self.place(e, &included)).collect();
            let messages = errors.iter().zip(&places).map(|(error, place)| {
                let place = place.as_ref().map(|(file, _)| *file);
                let file = error.span.id().or(place).unwrap_or(active);
                in_file(file, active, error.message.to_string())
            });
            let messages: Vec<_> = messages.collect();
            Problem {
                message: messages.join("; "),
                places: places.into_iter().flatten().collect(),
            }
        })
    }

    /// The files that are included, and the first list of contents that Typst would never
    /// finish.
    fn look_through(&mut self) -> (HashSet<FileId>, Option<(FileId, Range<usize>)>) {
        let main = self.world.main();
        let mut included = HashSet::from([main]);
        let mut seen = HashSet::from([main]);
        let mut open = vec![main];
        let mut found = None;
        while let Some(file) = open.pop() {
            let Ok(source) = self.world.source(file) else {
                continue;
            };
            let hash = typst::utils::hash128(&source);
            let known = match self.known.get(&file) {
                Some((old, known)) if *old == hash => known.clone(),
                _ => {
                    let next = links(&source).into_iter();
                    let known = Known {
                        next: next
                            .filter_map(|l| Some((linked(file, &l.name)?, l.include)))
                            .collect(),
                        endless: endless(&source),
                    };
                    self.known.insert(file, (hash, known.clone()));
                    known
                }
            };
            if let Some(code) = known.endless {
                found.get_or_insert((file, code));
            }
            for (next, include) in known.next {
                if include && included.contains(&file) && included.insert(next) {
                    seen.insert(next);
                    open.push(next);
                } else if seen.insert(next) {
                    open.push(next);
                }
            }
        }
        (included, found)
    }

    fn with_map(&self, document: PagedDocument, broken: Vec<(FileId, Range<usize>)>) -> Layout {
        let root = self.world.root().clone();
        let mut sources = self.world.used();
        let active = self.world.active();
        // Also when no file includes it any more.
        let source = self.world.active_source();
        let source = source.unwrap_or_else(|_| Source::new(active, String::new()));
        let map = PageMap::new(&document, &source, self.placeholders.clone());
        let map = Arc::new(map);
        sources.insert(active, source);
        let broken = broken.into_iter().map(|(file, range)| {
            let range = if file == active {
                let moved = |at: usize| {
                    let before =
                        |(i, place): &(usize, &usize)| **place + i * PLACEHOLDER.len_utf8() < at;
                    let count = self.placeholders.iter().enumerate();
                    at - count.take_while(before).count() * PLACEHOLDER.len_utf8()
                };
                moved(range.start)..moved(range.end)
            } else {
                range
            };
            (root.path(file), range)
        });
        Layout {
            document,
            maps: Arc::new(Mutex::new(HashMap::from([(active, map.clone())]))),
            map,
            broken: broken.collect(),
            active,
            written: active,
            placeholders: self.placeholders.clone(),
            sources: Arc::new(sources),
            root,
        }
    }

    /// The code an error comes from, in the innermost of the files that are `included`:
    /// for what goes wrong in a function of another file, where it is called.
    fn place(
        &self,
        error: &SourceDiagnostic,
        included: &HashSet<FileId>,
    ) -> Option<(FileId, Range<usize>)> {
        std::iter::once(error.span)
            .chain(error.trace.iter().map(|call| DiagSpan::from(call.span)))
            .filter_map(|span| Some((span.id().filter(|id| included.contains(id))?, span)))
            .find_map(|(file, span)| {
                let source = self.world.source(file).ok()?;
                let code = broken_code(&source, self.world.range(span)?)?;
                Some((file, code))
            })
    }

    /// The PDF of the project with this text in the active file: always the real one,
    /// without the caret stand-in.
    pub fn pdf(&mut self, text: &str) -> Result<Vec<u8>, String> {
        self.set_text(text, Vec::new());
        let document = self.compile().map_err(|problem| problem.message)?;
        pdf(&document, None)
    }

    /// The PDF of the pages of one file of the project, as they are in the whole: with the
    /// rules of the main file, the same numbers and the same citations.
    pub fn pdf_of(&mut self, text: &str, file: &Path) -> Result<Vec<u8>, String> {
        let layout = self.layout_text(text, Vec::new())?;
        let pages = layout.pages_of(file).ok_or(NO_PAGES)?;
        pdf(&layout.document, Some(pages))
    }
}

/// Why a project cannot be laid out.
struct Problem {
    message: String,
    /// The code to set aside.
    places: Vec<(FileId, Range<usize>)>,
}

/// A message with the name of its file, if it is not the active one.
fn in_file(file: FileId, active: FileId, message: String) -> String {
    if file == active || *file.get().root() != VirtualRoot::Project {
        return message;
    }
    format!("{}: {message}", file.get().vpath().get_without_slash())
}

/// Turns every page, or some, into a PDF.
fn pdf(document: &PagedDocument, pages: Option<Range<usize>>) -> Result<Vec<u8>, String> {
    let page_ranges = pages.map(|pages| {
        // The first one is number 1.
        let (first, last) = (
            NonZeroUsize::new(pages.start + 1),
            NonZeroUsize::new(pages.end),
        );
        PageRanges::new(vec![first..=last])
    });
    let options = PdfOptions {
        // Typst cannot tag only some of the pages.
        tagged: page_ranges.is_none(),
        page_ranges,
        ..PdfOptions::default()
    };
    careful(|| typst_pdf::pdf(document, &options))?.map_err(|errors| messages(&errors))
}

/// Runs a part of Typst that could stop for a mistake of its own: the program goes on.
fn careful<T>(run: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(run)).map_err(|cause| {
        let cause = cause
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| cause.downcast_ref::<&str>().copied())
            .unwrap_or_default();
        format!("{CRASHED}: {cause}")
    })
}

/// Lays out the document; what stops Typst is an error like the others.
pub(crate) fn compile(world: &EditorWorld) -> Result<PagedDocument, EcoVec<SourceDiagnostic>> {
    careful(|| typst::compile::<PagedDocument>(world).output).unwrap_or_else(|message| {
        let error = SourceDiagnostic::error(Span::detached(), message);
        Err(eco_vec![error])
    })
}

/// What Typst says when it stops for a mistake of its own.
const CRASHED: &str = "Typst stopped on this document";

/// Said when a file alone is asked for, and nothing of it is on the pages.
const NO_PAGES: &str = "nothing of this file is on the pages";

const ENDLESS: &str = "a list of contents cannot be in a note of a title or of a caption: {}";

/// A list of contents that lists itself, in a note of a heading or of a caption: Typst
/// 0.15 would go on forever.
fn endless(source: &Source) -> Option<Range<usize>> {
    fn search(node: &LinkedNode, title: bool, note: bool) -> Option<Range<usize>> {
        let name = (node.kind() == SyntaxKind::FuncCall)
            .then(|| call_name(node))
            .flatten();
        let name = name.as_deref();
        if note && name == Some("outline") {
            return code_around(&node.leftmost_leaf()?);
        }
        let note = note || (title && name == Some("footnote"));
        let title = title || node.kind() == SyntaxKind::Heading || name == Some("figure");
        node.children().find_map(|c| search(&c, title, note))
    }
    source.text().contains("outline").then_some(())?;
    search(&LinkedNode::new(source.root()), false, false)
}

fn broken_code(source: &Source, range: Range<usize>) -> Option<Range<usize>> {
    let root = LinkedNode::new(source.root());
    let leaf = root
        .leaf_at(range.start, Side::After)
        .or_else(|| root.leaf_at(range.start, Side::Before))?;
    code_around(&leaf)
}

/// What is shown in place of `len` bytes of code: as long, so that nothing moves.
fn sign(len: usize) -> String {
    match len {
        8.. => format!("#(\"⚠\"{})", " ".repeat(len - 8)),
        // A reference with a short name.
        7 => "#\"⚠ \"".to_owned(),
        6 => "#\"⚠\"".to_owned(),
        5 => "#\"! \"".to_owned(),
        4 => "#\"!\"".to_owned(),
        _ => " ".repeat(len),
    }
}

fn messages(errors: &[SourceDiagnostic]) -> String {
    let messages: Vec<_> = errors.iter().map(|e| e.message.to_string()).collect();
    messages.join("; ")
}

/// The memory of the program, in MB, where the system says it.
pub fn held_memory() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
    let kilobytes: usize = line.split_whitespace().next()?.parse().ok()?;
    Some(kilobytes / 1024)
}

/// Gives back to the system the memory that is no longer used: the C library keeps it, and
/// after some layouts of a long document it is a few hundred MB. It takes a while: for when
/// there is nothing else to do.
pub fn give_back_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: it can be called at any time, by any thread.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Renders a page at the given number of pixels per point.
pub fn render(page: &Page, pixels_per_point: f64) -> Image {
    let options = RenderOptions {
        pixel_per_pt: pixels_per_point.into(),
        ..RenderOptions::default()
    };
    let Ok(pixmap) = careful(|| typst_render::render(page, &options)) else {
        // A picture that cannot be drawn: the page is empty, the text can be corrected.
        let pixels = |length: typst::layout::Abs| (length.to_pt() * pixels_per_point).ceil();
        let (width, height) = (pixels(page.frame.width()), pixels(page.frame.height()));
        let (width, height) = (width.max(1.0) as u32, height.max(1.0) as u32);
        return Image {
            width,
            height,
            data: vec![255; width as usize * height as usize * 4].into(),
        };
    };
    Image {
        width: pixmap.width(),
        height: pixmap.height(),
        data: pixmap.take().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typst_stops_and_the_program_goes_on() {
        assert_eq!(careful(|| 1), Ok(1));
        let stopped = careful(|| panic!("cannot {}", "draw"));
        assert_eq!(stopped, Err::<(), _>(format!("{CRASHED}: cannot draw")));
    }
}
