//! The map between the laid out pages and the Typst text.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use typst::layout::{Abs, Frame, FrameItem, Point, Transform};
use typst::model::Destination;
use typst::syntax::{FileId, LinkedNode, Side, Source, Span, SyntaxKind, SyntaxNode, VirtualRoot};
use typst::visualize::Geometry;
use typst_layout::PagedDocument;

use unicode_segmentation::UnicodeSegmentation;

use crate::syntax::is_textual_kind;

/// A glyph (or an object) on a page, in points.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub x0: f32,
    pub x1: f32,
    pub top: f32,
    pub bottom: f32,
    /// The text it stands for.
    pub range: Range<usize>,
    /// Whether it can be edited in place; otherwise `range` is a code expression.
    pub editable: bool,
    /// Written in a rule: a header, or the words a function adds.
    pub aside: bool,
    /// The same words are elsewhere, and this is only where they are listed.
    pub copy: bool,
    /// Which column of the page it is in, in the order of reading.
    pub column: usize,
}

impl Cell {
    fn middle(&self) -> f32 {
        (self.top + self.bottom) / 2.0
    }
}

/// Where to draw the caret, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub page: usize,
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
}

/// What is under a point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    Text(usize),
    Code(Range<usize>),
    /// Text of another file of the project.
    File(String),
}

/// Glyph positions of a whole document, for the text of one of its files.
#[derive(Debug, Default)]
pub struct PageMap {
    pages: Vec<Vec<Cell>>,
    /// The text and the images that come from other files, and which ones.
    foreign: Vec<Vec<(Area, FileId, Thing)>>,
    /// The vertical lines of the tables of each page, with the code of their table.
    lines: Vec<Vec<(Range<usize>, Area)>>,
}

/// The border at the right of a column of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct Border {
    pub page: usize,
    /// The code of the table, without the `#`.
    pub table: Range<usize>,
    /// The column at its left.
    pub column: usize,
    /// How wide all the columns are, in points.
    pub widths: Vec<f32>,
    /// How narrow they can get; see [`PageMap::measure_words`].
    pub least: Vec<f32>,
    pub x: f32,
    /// The height of the table on this page.
    pub top: f32,
    pub bottom: f32,
}

/// No column gets narrower than this: a letter with the space around it.
const LEAST: f32 = 14.0;
/// The space that Typst leaves at the sides of what is in a cell.
const INSET: f32 = 5.0;

impl Border {
    /// How far it can be carried when `by` points are asked: until the longest word of the
    /// column that gets narrower. A column that is too narrow already stays as it is.
    pub fn limit(&self, by: f32) -> f32 {
        let room = |column: usize| Some((self.widths.get(column)? - self.least[column]).max(0.0));
        let left = room(self.column).unwrap_or(0.0);
        by.clamp(-left, room(self.column + 1).unwrap_or(f32::MAX))
    }
}

/// What another file has at a place of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Thing {
    Text,
    Image,
}

/// Left, top, right and bottom, in points.
pub(crate) type Area = [f32; 4];

struct Builder {
    index: HashMap<Span, Target>,
    placeholders: Vec<usize>,
    cells: Vec<Cell>,
    file: FileId,
    foreign: Vec<(Area, FileId, Thing)>,
    /// The last node looked up: consecutive glyphs share it.
    last: Option<(Span, Option<Target>)>,
    /// What leads to another place of the document, on this page.
    links: Vec<Area>,
    /// The vertical lines of the tables, on this page.
    lines: Vec<(Span, Area)>,
}

#[derive(Debug, Clone)]
struct Target {
    range: Range<usize>,
    editable: bool,
    text: bool,
    aside: bool,
    /// Where every byte of the page is in the file, for raw text with tabs: Typst makes
    /// spaces of them.
    tabs: Option<Rc<[usize]>>,
}

impl PageMap {
    /// Builds the map of the file `source`. Offsets refer to its text without the
    /// placeholders, which are at the given ones.
    pub fn new(document: &PagedDocument, source: &Source, placeholders: Vec<usize>) -> Self {
        let mut builder = Builder::new(source, placeholders);
        let mut links = Vec::new();
        let mut lines = Vec::new();
        let (mut pages, foreign): (Vec<Vec<Cell>>, _) = document
            .pages()
            .iter()
            .map(|page| {
                builder.walk(&page.frame, Transform::identity());
                links.push(std::mem::take(&mut builder.links));
                lines.push(std::mem::take(&mut builder.lines));
                (
                    std::mem::take(&mut builder.cells),
                    std::mem::take(&mut builder.foreign),
                )
            })
            .unzip();
        leave_out_copies(&mut pages, &links);
        let lines = lines.into_iter().map(|page| {
            let place = |(span, area): (Span, Area)| {
                let range = builder.without_placeholder(source.find(span)?.range())?;
                Some((range, area))
            };
            page.into_iter().filter_map(place).collect()
        });
        let lines = lines.collect();
        let mut text = source.text().to_owned();
        for place in &builder.placeholders {
            if text[*place..].starts_with(crate::model::PLACEHOLDER) {
                text.remove(*place);
            }
        }
        for page in &mut pages {
            find_columns(page, &text);
        }
        Self {
            pages,
            foreign,
            lines,
        }
    }

    /// Where some places of a file, sorted and not overlapping, are on a few pages. Much
    /// quicker than a map of the whole document, for what is done at every layout.
    pub(crate) fn marks(
        document: &PagedDocument,
        source: &Source,
        places: &[Range<usize>],
        pages: Range<usize>,
    ) -> Vec<(usize, Area)> {
        let mut builder = Builder::new(source, Vec::new());
        let root = LinkedNode::new(source.root());
        // What is listed elsewhere, such as in the table of contents.
        let listed = |cell: &Cell| {
            let mut node = root.leaf_at(cell.range.start, Side::After);
            while let Some(inner) =
                node.take_if(|n| !matches!(n.kind(), SyntaxKind::Heading | SyntaxKind::Named))
            {
                node = inner.parent().cloned();
            }
            node.is_some()
        };
        let mut found = Vec::new();
        let shown = document.pages().iter().enumerate();
        for (number, page) in shown.take(pages.end).skip(pages.start) {
            builder.walk(&page.frame, Transform::identity());
            let links = std::mem::take(&mut builder.links);
            let cells = std::mem::take(&mut builder.cells);
            let wrong = marked(&cells, places).filter(|c| !(is_under(c, &links) && listed(c)));
            found.extend(wrong.map(|c| (number, [c.x0, c.top, c.x1, c.bottom])));
        }
        found
    }

    /// The file of what is at a point of a page, or closer to it than any text of this
    /// one, if it is another file.
    pub(crate) fn foreign_near(&self, page: usize, x: f32, y: f32) -> Option<FileId> {
        let foreign = self.foreign.get(page)?;
        // As for the letters of this file: see `hit_within`.
        let far = |[x0, top, x1, bottom]: &Area| {
            let dy = (top - y).max(y - bottom).max(0.0);
            (dy, *x0 > x, (x0 - x).max(x - x1).max(0.0))
        };
        let over = |[x0, top, x1, bottom]: &Area| *x0 <= x && x < *x1 && *top <= y && y < *bottom;
        if let Some((_, file, _)) = foreign.iter().find(|(area, ..)| over(area)) {
            return Some(*file);
        }
        let order = |a: &(f32, bool, f32), b: &(f32, bool, f32)| {
            a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
        };
        let own = self.cells(page).iter().filter(|c| c.editable);
        let own = own
            .map(|c| far(&[c.x0, c.top, c.x1, c.bottom]))
            .min_by(order);
        foreign
            .iter()
            .filter(|(.., thing)| *thing == Thing::Text)
            .map(|(area, file, _)| (far(area), *file))
            .min_by(|(a, _), (b, _)| order(a, b))
            .filter(|(foreign, _)| own.is_none_or(|own| order(foreign, &own).is_lt()))
            .map(|(_, file)| file)
    }

    /// Where a selection that goes on the text of another file stops: at the end of this
    /// one or at its start; nowhere if the other one is in the middle of it.
    fn edge_towards(&self, page: usize, x: f32, y: f32) -> Option<usize> {
        let own = self.pages.iter().enumerate();
        let own = own.flat_map(|(page, cells)| cells.iter().map(move |c| (page, c)));
        let own = own.filter(|(_, c)| in_text(c));
        let last = own.clone().max_by_key(|(_, c)| c.range.end)?;
        let first = own.min_by_key(|(_, c)| c.range.start)?;
        // On the same page the text can go on in the next column.
        let far = |c: &Cell| 4.0 * (c.x1 - c.x0).max(c.bottom - c.top);
        if page > last.0 || page == last.0 && (y > last.1.bottom || x > last.1.x1 + far(last.1)) {
            return Some(last.1.range.end);
        }
        if page < first.0 || page == first.0 && (y < first.1.top || x < first.1.x0 - far(first.1)) {
            return Some(first.1.range.start);
        }
        None
    }

    /// The other files with something on a page between two heights, if given.
    pub(crate) fn foreign_between(
        &self,
        page: usize,
        start: Option<f32>,
        end: Option<f32>,
        down: bool,
    ) -> Vec<FileId> {
        let (top, bottom) = if down { (start, end) } else { (end, start) };
        let mut files = Vec::new();
        for (area, file, _) in self.foreign.get(page).map_or(&[][..], Vec::as_slice) {
            let middle = (area[1] + area[3]) / 2.0;
            let inside = top.is_none_or(|top| middle > top) && bottom.is_none_or(|b| middle < b);
            if inside && !files.contains(file) {
                files.push(*file);
            }
        }
        files
    }

    /// The height of the first line of text after another one, or of the page.
    pub(crate) fn line_after(&self, page: usize, line: Option<f32>, down: bool) -> Option<f32> {
        self.cells(page)
            .iter()
            .filter(|c| in_text(c))
            .map(Cell::middle)
            .filter(|m| match line {
                Some(line) if down => *m > line + 3.0,
                Some(line) => *m < line - 3.0,
                None => true,
            })
            .reduce(|a, b| if down { a.min(b) } else { a.max(b) })
    }

    /// The place in the text on a line of a page.
    pub(crate) fn on_line(
        &self,
        text: &str,
        page: usize,
        x: f32,
        line: f32,
    ) -> Option<(usize, Spot)> {
        let offset = match self.hit_within(text, page, (x, line), &(0..text.len()), None)? {
            Hit::Text(offset) => offset,
            _ => self.nearest_on_line(page, x, line, None)?,
        };
        let near = Spot {
            page,
            x,
            top: line,
            bottom: line,
        };
        Some((offset, self.locate(text, offset, Some(near))?))
    }

    /// Whether a place is on a line made by a rule, such as a header.
    pub(crate) fn is_aside(&self, spot: &Spot) -> bool {
        let middle = (spot.top + spot.bottom) / 2.0;
        let line = self.cells(spot.page).iter();
        let mut line = line
            .filter(|c| c.editable && c.top <= middle && middle <= c.bottom)
            .peekable();
        line.peek().is_some() && line.all(|c| c.aside)
    }

    /// The pages from the first to the last with something of this file.
    pub(crate) fn written_pages(&self) -> Option<Range<usize>> {
        let pages = |fits: &dyn Fn(&Cell) -> bool| {
            let mut pages = (0..self.pages.len()).filter(|page| self.pages[*page].iter().any(fits));
            let first = pages.next()?;
            Some(first..pages.next_back().unwrap_or(first) + 1)
        };
        let made = pages(&|c| !c.editable);
        let Some(text) = pages(&in_text) else {
            return made;
        };
        // What code makes before the text is where a heading is listed.
        let end = made.map_or(0, |made| made.end);
        Some(text.start..text.end.max(end))
    }

    /// A map of a single page.
    pub(crate) fn from_cells(cells: Vec<Cell>) -> Self {
        Self {
            pages: vec![cells],
            foreign: Vec::new(),
            lines: Vec::new(),
        }
    }

    /// The border between two columns that is no farther than `near` from a point.
    pub fn border(&self, page: usize, x: f32, y: f32, near: f32) -> Option<Border> {
        let lines = self.lines.get(page)?;
        let (table, area) = lines
            .iter()
            .filter(|(_, a)| (a[0] - x).abs() <= near && a[1] <= y && y <= a[3])
            .min_by(|(_, a), (_, b)| (a[0] - x).abs().total_cmp(&(b[0] - x).abs()))?;
        let own = || lines.iter().filter(|(t, _)| t == table).map(|(_, a)| a);
        let mut places: Vec<f32> = own().map(|a| a[0]).collect();
        places.sort_by(f32::total_cmp);
        places.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        let at = places.iter().position(|p| (p - area[0]).abs() < 0.5)?;
        Some(Border {
            page,
            table: table.clone(),
            // The edge at the left has no column to make wider.
            column: at.checked_sub(1)?,
            widths: places.windows(2).map(|p| p[1] - p[0]).collect(),
            least: vec![LEAST; places.len() - 1],
            x: area[0],
            top: own().map(|a| a[1]).fold(f32::MAX, f32::min),
            bottom: own().map(|a| a[3]).fold(f32::MIN, f32::max),
        })
    }

    /// Finds how narrow the columns of the table of a border can get without words that
    /// stick out of them. `text` is that of the map.
    pub fn measure_words(&self, text: &str, border: &mut Border) {
        let mut words = vec![0.0_f32; border.widths.len()];
        let mut inset = INSET;
        for (cells, lines) in self.pages.iter().zip(&self.lines) {
            let own = lines.iter().filter(|(table, _)| *table == border.table);
            let mut places: Vec<f32> = own.map(|(_, area)| area[0]).collect();
            places.sort_by(f32::total_cmp);
            places.dedup_by(|a, b| (*a - *b).abs() < 0.5);
            if places.len() != words.len() + 1 {
                continue;
            }
            let inside = |cell: &&Cell| {
                border.table.start <= cell.range.start && cell.range.end <= border.table.end
            };
            let mut word: Option<Cell> = None;
            for cell in cells.iter().filter(inside) {
                let letters = text.get(cell.range.clone()).unwrap_or_default();
                if letters.chars().all(char::is_whitespace) {
                    word = None;
                    continue;
                }
                let goes_on = word.take().filter(|w| {
                    cell.editable
                        && w.range.end <= cell.range.start
                        && (w.middle() - cell.middle()).abs() < 2.0
                        && (w.x1 - cell.x0).abs() < 1.0
                });
                let x0 = goes_on.map_or(cell.x0, |w| w.x0);
                // Over a border there are cells put together: they have the room of both.
                if let Some(column) = places
                    .windows(2)
                    .position(|p| p[0] - 0.5 <= x0 && x0 < p[1] && cell.x0 < p[1])
                {
                    words[column] = words[column].max(cell.x1 - x0);
                    inset = inset.min((x0 - places[column]).max(0.0));
                }
                // A line can end after a hyphen, and code is not made of words.
                if cell.editable && !letters.ends_with(['-', '–', '—']) {
                    word = Some(Cell { x0, ..cell.clone() });
                }
            }
        }
        // A little more: at the exact width a word would go to the next line.
        for (least, word) in border.least.iter_mut().zip(words) {
            *least = LEAST.max(word + 2.0 * inset + 0.5);
        }
    }

    /// The cells of a page.
    pub fn cells(&self, page: usize) -> &[Cell] {
        self.pages.get(page).map_or(&[], Vec::as_slice)
    }

    /// Where the caret goes for a text offset.
    ///
    /// The same text can be on several pages, as in a header: the one closest to `near`
    /// wins.
    pub fn locate(&self, text: &str, offset: usize, near: Option<Spot>) -> Option<Spot> {
        let middle = |spot: &Spot| (spot.top + spot.bottom) / 2.0;
        let far = |spot: &Spot| {
            near.map_or(0.0, |n| {
                (spot.page as f32 - n.page as f32).abs() * 10_000.0
                    + (middle(spot) - middle(&n)).abs()
            })
        };
        // What ends or goes on at the offset, and what starts there.
        let mut left: Option<(f32, Spot, bool)> = None;
        let mut right: Option<(f32, Spot, bool)> = None;
        for (page, cells) in self.pages.iter().enumerate() {
            for cell in cells.iter().filter(|c| c.editable && !c.copy) {
                let Range { start, end } = cell.range;
                if offset < start || offset > end {
                    continue;
                }
                let spot = Spot {
                    page,
                    x: cell.x0 + (cell.x1 - cell.x0) * fraction(text, cell, offset),
                    top: cell.top,
                    bottom: cell.bottom,
                };
                let best = match offset > start || start == end {
                    true => &mut left,
                    false => &mut right,
                };
                let distance = far(&spot);
                if best.is_none_or(|(known, ..)| distance < known) {
                    let blank = offset == end && is_blank(text, cell);
                    *best = Some((distance, spot, blank));
                }
            }
        }
        // A format can open the line: its signs are not on the page.
        if right.is_none()
            && let Some((_, before, true)) = &left
            && let Some((page, cell)) = self.first_after(text, offset)
        {
            let spot = Spot {
                page,
                x: cell.x0,
                top: cell.top,
                bottom: cell.bottom,
            };
            if !same_line(before, &spot) {
                right = Some((far(&spot), spot, false));
            }
        }
        match (left, right) {
            // Where a line is broken the caret goes after the space, to the next one. If
            // there is none, as in a divided word, it stays on the line it was on.
            (Some((a, before, blank)), Some((b, after, _)))
                if !same_line(&before, &after) && (blank || b < a) =>
            {
                Some(after)
            }
            // Elsewhere the glyph on the left decides, as in word processors.
            (left, right) => left.or(right).map(|(_, spot, _)| spot),
        }
    }

    /// The first letter after an offset, if there are only the signs of formats before it.
    fn first_after(&self, text: &str, offset: usize) -> Option<(usize, &Cell)> {
        let pages = self.pages.iter().enumerate();
        let (page, cell) = pages
            .flat_map(|(page, cells)| cells.iter().map(move |c| (page, c)))
            .filter(|(_, c)| c.editable && !c.copy && c.range.start > offset)
            .min_by_key(|(_, c)| c.range.start)?;
        let signs = text.get(offset..cell.range.start)?;
        let opens = signs.chars().all(|c| matches!(c, '*' | '_'))
            || signs.starts_with(['#', '*', '_']) && signs.ends_with(['[', '*', '_']);
        (opens && !signs.contains(['\n', ']']) && !signs.contains("footnote"))
            .then_some((page, cell))
    }

    /// The place closest to an offset that is not on the page, such as the end of a
    /// table of contents or a space that is not shown.
    pub fn nearest(&self, text: &str, offset: usize) -> Option<Spot> {
        let cells = || {
            let pages = self.pages.iter().enumerate();
            pages.flat_map(|(page, cells)| {
                let cells = cells.iter().filter(|c| c.editable && !c.copy);
                cells.map(move |c| (page, c))
            })
        };
        let left = cells()
            .filter(|(_, c)| c.range.end <= offset)
            .max_by_key(|(_, c)| c.range.end);
        let right = cells()
            .filter(|(_, c)| c.range.start >= offset)
            .min_by_key(|(_, c)| c.range.start);
        let near = |from: usize, to: usize, stop: &str| {
            text.get(from..to)
                .is_some_and(|between| !between.contains(stop))
        };
        let at = |(page, c): (usize, &Cell), x| Spot {
            page,
            x,
            top: c.top,
            bottom: c.bottom,
        };
        // Above a table or a list of contents that has no words of its own.
        let block = text[offset..].starts_with('#').then(|| {
            let pages = self.pages.iter().enumerate();
            let mut cells = pages.flat_map(|(page, cells)| cells.iter().map(move |c| (page, c)));
            cells.find(|(_, c)| !c.editable && c.range.start.abs_diff(offset) <= 1)
        });
        if let Some(Some(first)) = block {
            return Some(at(first, first.1.x0));
        }
        match (left, right) {
            (Some(l), _) if near(l.1.range.end, offset, "\n") => Some(at(l, l.1.x1)),
            (_, Some(r)) if near(offset, r.1.range.start, "\n\n") => Some(at(r, r.1.x0)),
            (Some(l), _) => Some(at(l, l.1.x1)),
            (_, Some(r)) => Some(at(r, r.1.x0)),
            _ => None,
        }
    }

    /// What is at a point of a page; falls back to the closest text.
    pub fn hit(&self, text: &str, page: usize, x: f32, y: f32) -> Option<Hit> {
        let over = |[x0, top, x1, bottom]: [f32; 4]| x0 <= x && x < x1 && top <= y && y < bottom;
        if let Some((_, file, _)) = self
            .foreign
            .get(page)
            .and_then(|all| all.iter().find(|(area, ..)| over(*area)))
        {
            let path = file.get().vpath().get_without_slash();
            return Some(Hit::File(path.to_owned()));
        }
        let column = self.column_under(page, x, y);
        self.hit_within(text, page, (x, y), &(0..text.len()), column)
    }

    /// What a selection made with the mouse gets to at a point: a place in the text, or
    /// all of what some code makes, if `object` says that it can be selected. Between two
    /// of them it is the closest.
    pub fn reached(
        &self,
        text: &str,
        page: usize,
        (x, y): (f32, f32),
        object: impl Fn(&Range<usize>) -> bool,
    ) -> Option<Range<usize>> {
        if self.foreign_near(page, x, y).is_some() {
            return self.edge_towards(page, x, y).map(|at| at..at);
        }
        let hit = match self.hit(text, page, x, y)? {
            Hit::Code(code) if object(&code) => return Some(code),
            Hit::File(_) => return None,
            hit => hit,
        };
        let far = |c: &Cell| {
            let dy = (c.top - y).max(y - c.bottom).max(0.0);
            let dx = (c.x0 - x).max(x - c.x1).max(0.0);
            (dy, dx)
        };
        let columns = self.cells(page).iter().any(|c| c.column > 0);
        let nearer = |a: (f32, f32), b: (f32, f32)| {
            if columns {
                // On the same line there can be another column.
                a.1.hypot(3.0 * a.0).total_cmp(&b.1.hypot(3.0 * b.0))
            } else {
                a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
            }
        };
        let mut best: Option<((f32, f32), &Cell)> = None;
        let mut last: Option<(&Range<usize>, bool)> = None;
        for cell in self.cells(page).iter().filter(|c| !c.copy) {
            if !cell.editable {
                // Its letters are one after the other.
                let known = last.filter(|(code, _)| **code == cell.range);
                let fits = known.map_or_else(|| object(&cell.range), |(_, fits)| fits);
                last = Some((&cell.range, fits));
                if !fits {
                    continue;
                }
            }
            let place = far(cell);
            if best.is_none_or(|(b, _)| nearer(place, b).is_lt()) {
                best = Some((place, cell));
            }
        }
        match (best, hit) {
            (Some((_, cell)), _) if !cell.editable => Some(cell.range.clone()),
            (_, Hit::Text(place)) => Some(place..place),
            // On something made by a rule, such as a header.
            (Some((_, cell)), _) => {
                let x = x.clamp(cell.x0, cell.x1 - 0.01);
                match self.hit(text, page, x, cell.middle())? {
                    Hit::Text(place) => Some(place..place),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Whether a point is in the white at the left of a page, where the lines are selected.
    /// `margin` is how wide the document says it is: a template can have another, and then
    /// the text tells.
    pub fn in_margin(&self, page: usize, x: f32, margin: f32) -> bool {
        // Close to the first letter a click is for the letter.
        const NEAR: f32 = 5.0;
        let cells = self.cells(page).iter();
        let text = cells.map(|c| c.x0).fold(margin, f32::min);
        x < text - NEAR
    }

    /// The line beside a point of the margin: its text with the space at its end, or all
    /// of what some code makes, if `object` says that it can be selected. `part` gives the
    /// text around a place, because a line does not go out of a cell or of a note, and
    /// `notes` the end of the notes after one: their numbers are not in the map.
    pub fn line_beside(
        &self,
        text: &str,
        page: usize,
        (x, y): (f32, f32),
        part: impl Fn(usize) -> Range<usize>,
        object: impl Fn(&Range<usize>) -> bool,
        notes: impl Fn(usize) -> usize,
    ) -> Option<Range<usize>> {
        let apart = |top: f32, bottom: f32| (top - y).max(y - bottom).max(0.0);
        let column = self.column_under(page, x, y);
        let cells = self.cells(page).iter().filter(|c| !c.copy);
        let cells = cells.filter(|c| column.is_none_or(|column| c.column == column));
        let nearest = cells
            .clone()
            .filter(|c| c.editable && !c.aside)
            .min_by(|a, b| {
                let far = |c: &Cell| (apart(c.top, c.bottom), c.x0);
                far(a).partial_cmp(&far(b)).expect("finite")
            });
        let thing = self.reached(text, page, (x, y), &object);
        if let Some(code) = thing.filter(|code| !code.is_empty()) {
            let near = |[_, top, _, bottom]: [f32; 4]| apart(top, bottom);
            let far = self.object(page, &code).map_or(f32::MAX, near);
            if nearest.is_none_or(|c| far < apart(c.top, c.bottom)) {
                return Some(code);
            }
        }
        let first = nearest?;
        let part = part(first.range.start);
        let on_line = |c: &&Cell| {
            let (a, b) = (c.middle(), first.middle());
            c.top <= b && b <= c.bottom || first.top <= a && a <= first.bottom
        };
        let inside = |c: &&Cell| part.start <= c.range.start && c.range.end <= part.end;
        let (mut start, mut end) = (first.range.start, first.range.end);
        for cell in cells.clone().filter(inside).filter(on_line) {
            // A formula or a note in the line is part of it.
            if cell.editable || object(&cell.range) && !cell.range.contains(&first.range.start) {
                start = start.min(cell.range.start);
                end = end.max(cell.range.end);
            }
        }
        end = notes(end);
        // Only that of a line that goes on: it is not seen.
        let space = cells.filter(|c| c.editable && c.range.start == end);
        let space = space.map(|c| c.range.clone()).next();
        let space = space.filter(|s| {
            let blank = |t: &str| !t.is_empty() && t.chars().all(char::is_whitespace);
            text.get(s.clone()).is_some_and(blank)
        });
        Some(start..space.map_or(end, |s| s.end))
    }

    /// The column at a point, if the page has more than one.
    fn column_under(&self, page: usize, x: f32, y: f32) -> Option<usize> {
        let cells = self.cells(page);
        // What a template writes, such as a header, is found where it is.
        let aside = |c: &Cell| c.editable && c.aside && c.top <= y && y < c.bottom;
        if cells.iter().any(|c| aside(c) && c.x0 <= x && x < c.x1) {
            return None;
        }
        let areas = column_areas(cells.iter());
        (areas.len() > 1)
            .then(|| column_at(&areas, cells, x, y))
            .flatten()
    }

    /// The column of a place in the text, if the page has more than one.
    fn column_of(&self, spot: &Spot) -> Option<usize> {
        let cells = self.cells(spot.page);
        if cells.iter().all(|c| c.column == 0) {
            return None;
        }
        let middle = (spot.top + spot.bottom) / 2.0;
        let far = |c: &Cell| (c.x0 - spot.x).max(spot.x - c.x1).max(0.0);
        cells
            .iter()
            .filter(|c| c.editable && !c.copy && c.top <= middle && middle <= c.bottom)
            .min_by(|a, b| {
                let line = |c: &Cell| (c.top - spot.top).abs() > 1.0;
                (far(a).total_cmp(&far(b))).then(line(a).cmp(&line(b)))
            })
            .map(|c| c.column)
    }

    /// What is at a point, among the letters that are in a part of the text and in a
    /// column, if given.
    fn hit_within(
        &self,
        text: &str,
        page: usize,
        (x, y): (f32, f32),
        part: &Range<usize>,
        column: Option<usize>,
    ) -> Option<Hit> {
        let cells = self.pages.get(page)?;
        let inside = |c: &&Cell| c.x0 <= x && x < c.x1 && c.top <= y && y < c.bottom;
        if let Some(cell) = cells.iter().rev().filter(|c| !c.editable).find(inside)
            && !cells.iter().filter(|c| c.editable).any(|c| inside(&c))
        {
            return Some(Hit::Code(cell.range.clone()));
        }
        // Between the signs of a formula, it is still the formula.
        let formula = |c: &&Cell| {
            !c.editable
                && text
                    .get(c.range.clone())
                    .is_some_and(|t| t.starts_with('$'))
                && self
                    .object(page, &c.range)
                    .is_some_and(|[x0, top, x1, bottom]| {
                        x0 <= x && x < x1 && top <= y && y < bottom
                    })
        };
        if !cells.iter().filter(|c| c.editable).any(|c| inside(&c)) {
            // Its signs are one after the other: one try each is enough.
            let mut firsts = cells
                .iter()
                .enumerate()
                .filter(|(i, c)| *i == 0 || cells[i - 1].range != c.range);
            if let Some((_, cell)) = firsts.find(|(_, c)| formula(c)) {
                return Some(Hit::Code(cell.range.clone()));
            }
        }
        let distance = |c: &Cell| {
            let dy = (c.top - y).max(y - c.bottom).max(0.0);
            // On the same line the text on the left wins: in a table it is the one of
            // the cell under the pointer.
            let right = c.x0 > x;
            let dx = (c.x0 - x).max(x - c.x1).max(0.0);
            (dy, right, dx)
        };
        let cell = cells
            .iter()
            .filter(|c| c.editable && part.start <= c.range.start && c.range.end <= part.end)
            .filter(|c| column.is_none_or(|column| c.column == column))
            .min_by(|a, b| distance(a).partial_cmp(&distance(b)).expect("finite"))?;
        let ratio = ((x - cell.x0) / (cell.x1 - cell.x0).max(0.01)).clamp(0.0, 1.0);
        let slice = text.get(cell.range.clone())?;
        // A ligature stands for more characters; an escape only for one.
        let stops: Vec<usize> = if slice.starts_with('\\') {
            vec![0, slice.len()]
        } else {
            slice
                .char_indices()
                .map(|(i, _)| i)
                .chain([slice.len()])
                .collect()
        };
        // The space where a line is broken is not seen: its end is on the next line.
        if is_blank(text, cell)
            && cells.iter().any(|next| {
                next.editable
                    && next.range.start == cell.range.end
                    && (next.top - cell.top).abs() > 3.0
            })
        {
            return Some(Hit::Text(cell.range.start));
        }
        let index = (ratio * (stops.len() - 1) as f32).round() as usize;
        Some(Hit::Text(cell.range.start + stops[index]))
    }

    /// The offset one line above or below, keeping the column `x`.
    pub fn vertical(&self, text: &str, from: Spot, x: f32, down: bool) -> Option<usize> {
        self.step(text, from, x, down).map(|(offset, _)| offset)
    }

    /// The same, with its place on the page: where a word is divided there are two.
    pub fn step(&self, text: &str, from: Spot, x: f32, down: bool) -> Option<(usize, Spot)> {
        let middle = (from.top + from.bottom) / 2.0;
        let mut page = from.page;
        let mut limit = Some(middle);
        let mut column = self.column_of(&from);
        // From the text the headers are jumped over.
        let on_line = |c: &&Cell| c.editable && c.top <= middle && middle <= c.bottom;
        let aside = self
            .cells(page)
            .iter()
            .filter(on_line)
            .filter(|c| column.is_none_or(|column| c.column == column))
            .all(|cell| cell.aside);
        loop {
            let line = self
                .cells(page)
                .iter()
                .filter(|c| c.editable && !c.copy && (aside || !c.aside))
                .filter(|c| column.is_none_or(|column| c.column == column))
                .map(Cell::middle)
                .filter(|m| match limit {
                    Some(limit) if down => *m > limit + 3.0,
                    Some(limit) => *m < limit - 3.0,
                    None => true,
                })
                .reduce(|a, b| if down { a.min(b) } else { a.max(b) });
            if let Some(line) = line {
                let all = 0..text.len();
                let offset = match self.hit_within(text, page, (x, line), &all, column)? {
                    Hit::Text(offset) => offset,
                    _ => self.nearest_on_line(page, x, line, column)?,
                };
                let near = Spot {
                    page,
                    x,
                    top: line,
                    bottom: line,
                };
                let spot = self.locate(text, offset, Some(near))?;
                // Lines of cells side by side can overlap: never back to where it was.
                let reached = (spot.top + spot.bottom) / 2.0;
                let still = page == from.page
                    && spot.page == page
                    && column == self.column_of(&from)
                    && if down {
                        reached < middle + 0.5
                    } else {
                        reached > middle - 0.5
                    };
                // The words of a heading in the list of contents are written elsewhere.
                let back = if down {
                    spot.page < page
                } else {
                    spot.page > page
                };
                if still || back {
                    limit = Some(line);
                    continue;
                }
                return Some((offset, spot));
            }
            limit = None;
            // After a column, the one that is read next.
            let last = |page: usize| self.cells(page).iter().map(|c| c.column).max();
            let next = column.and_then(|c| if down { Some(c + 1) } else { c.checked_sub(1) });
            if let Some(next) = next.filter(|n| Some(*n) <= last(page)) {
                column = Some(next);
                continue;
            }
            page = if down { page + 1 } else { page.checked_sub(1)? };
            if page >= self.pages.len() {
                return None;
            }
            column = last(page)
                .filter(|last| *last > 0)
                .map(|last| if down { 0 } else { last });
        }
    }

    /// The same line after line, until one is `enough`.
    pub fn steps(
        &self,
        text: &str,
        from: Spot,
        x: f32,
        down: bool,
        enough: impl Fn(&Spot) -> bool,
    ) -> Option<(usize, Spot)> {
        let mut spot = from;
        let mut last = None;
        let mut seen = Vec::new();
        while let Some((offset, at)) = self.step(text, spot, x, down) {
            // It would go around in circles.
            if seen.contains(&at) {
                break;
            }
            seen.push(at);
            spot = at;
            last = Some((offset, at));
            if enough(&at) {
                break;
            }
        }
        last
    }

    fn nearest_on_line(&self, page: usize, x: f32, y: f32, column: Option<usize>) -> Option<usize> {
        self.cells(page)
            .iter()
            .filter(|c| c.editable && !c.copy && c.top <= y && y <= c.bottom)
            .filter(|c| column.is_none_or(|column| c.column == column))
            .min_by(|a, b| (a.x0 - x).abs().total_cmp(&(b.x0 - x).abs()))
            .map(|c| c.range.start)
    }

    /// The offset at the start or end of the visual line, in a part of the text: the lines
    /// of other cells of a table are at the same height.
    pub fn line_edge(
        &self,
        text: &str,
        from: Spot,
        end: bool,
        part: &Range<usize>,
    ) -> Option<usize> {
        // Far off the page, but not so far that distances lose precision.
        let x = if end { 1.0e5 } else { -1.0e5 };
        let line = (x, (from.top + from.bottom) / 2.0);
        match self.hit_within(text, from.page, line, part, self.column_of(&from))? {
            Hit::Text(offset) => Some(offset),
            _ => None,
        }
    }

    /// The glyphs of a page that are in one of many places, sorted and not overlapping.
    pub fn marked<'a>(
        &'a self,
        page: usize,
        places: &'a [Range<usize>],
    ) -> impl Iterator<Item = &'a Cell> {
        marked(self.cells(page), places)
    }

    /// Where an image, a formula or another object made by exactly this code is.
    pub fn object(&self, page: usize, code: &Range<usize>) -> Option<[f32; 4]> {
        self.cells(page)
            .iter()
            .filter(|c| !c.editable && c.range == *code)
            .map(|c| [c.x0, c.top, c.x1, c.bottom])
            .reduce(|a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            })
    }

    /// The rectangles that highlight a range on a page.
    pub fn highlight(&self, page: usize, range: &Range<usize>) -> Vec<Cell> {
        let mut merged: Vec<Cell> = Vec::new();
        for cell in self.cells(page) {
            // A selected cell with nothing in it is seen as well.
            let empty = range.is_empty() && cell.range == *range;
            let selected = empty || cell.range.start < range.end && range.start < cell.range.end;
            if !selected || cell.copy || (!cell.editable && cell.range.end > range.end) {
                continue;
            }
            match merged.last_mut() {
                Some(last) if last.top == cell.top && (last.x1 - cell.x0).abs() < 1.0 => {
                    last.x1 = cell.x1;
                }
                _ => merged.push(cell.clone()),
            }
        }
        merged
    }
}

/// The cells that are in one of many places, sorted and not overlapping.
fn marked<'a>(cells: &'a [Cell], places: &'a [Range<usize>]) -> impl Iterator<Item = &'a Cell> {
    cells.iter().filter(|c| !c.copy).filter(|cell| {
        let after = places.partition_point(|place| place.end <= cell.range.start);
        places
            .get(after)
            .is_some_and(|place| place.start < cell.range.end)
    })
}

/// Whether a cell is in one of the links of its page.
fn is_under(cell: &Cell, links: &[Area]) -> bool {
    let (x, y) = ((cell.x0 + cell.x1) / 2.0, (cell.top + cell.bottom) / 2.0);
    links
        .iter()
        .any(|[x0, top, x1, bottom]| *x0 <= x && x <= *x1 && *top <= y && y <= *bottom)
}

/// The words of a heading are in the table of contents too, where they lead to it: they
/// are written in their own place.
fn leave_out_copies(pages: &mut [Vec<Cell>], links: &[Vec<Area>]) {
    if links.iter().all(Vec::is_empty) {
        return;
    }
    let end = pages.iter().flatten().map(|c| c.range.start + 1).max();
    // For every place of the text, whether it is written outside of the links.
    let mut places = vec![false; end.unwrap_or(0)];
    let mut copies = Vec::new();
    for (page, cells) in pages.iter().enumerate() {
        for (i, cell) in cells.iter().enumerate().filter(|(_, c)| c.editable) {
            if is_under(cell, &links[page]) {
                copies.push((page, i));
            } else {
                places[cell.range.start] = true;
            }
        }
    }
    // Of the words of a link in a heading, which are in a link in both places, the larger
    // ones are written, or the last.
    let mut written: HashMap<usize, (f32, usize, f32)> = HashMap::new();
    for &(page, i) in &copies {
        let cell = &pages[page][i];
        let height = cell.bottom - cell.top;
        let best = written.entry(cell.range.start).or_insert((0.0, 0, 0.0));
        if height > best.0 - 0.1 {
            *best = (height, page, cell.middle());
        }
    }
    for (page, i) in copies {
        let cell = &mut pages[page][i];
        let (_, own, line) = written[&cell.range.start];
        let elsewhere = own != page || (line - cell.middle()).abs() > 1.0;
        cell.copy = places[cell.range.start] || elsewhere;
    }
}

/// Whether it is in the flow of the text: not in a header, nor listed elsewhere.
fn in_text(cell: &Cell) -> bool {
    cell.editable && !cell.aside && !cell.copy
}

/// Numbers the columns of a page. They are not written in the page: a column starts where
/// the text goes back up, to the right of what was written until there.
fn find_columns(cells: &mut [Cell], text: &str) {
    let mut order: Vec<usize> = (0..cells.len()).filter(|i| in_text(&cells[*i])).collect();
    order.sort_by_key(|i| cells[*i].range.start);
    // The same text again, as from a file included twice, is not where it goes on.
    let mut repeated = Vec::new();
    order.dedup_by(|b, a| {
        let (first, again) = (&cells[*a].range, &cells[*b].range);
        let same = first.start == again.start && !first.is_empty() && !again.is_empty();
        if same {
            repeated.push(*b);
        }
        same
    });
    // The cells of every column, and where the column on its left ends.
    let mut columns: Vec<(Vec<usize>, f32)> = vec![(Vec::new(), f32::MIN)];
    let mut current = 0;
    let mut previous: Option<usize> = None;
    for (position, index) in order.iter().copied().enumerate() {
        let cell = &cells[index];
        if let Some(before) = previous.map(|p| &cells[p]) {
            let up = cell.bottom < before.middle();
            // After a note the line it is in goes on.
            let note = (up || columns.len() > 1)
                .then(|| start_of_note(text, before.range.end..cell.range.start))
                .flatten();
            let mark = note.and_then(|note| {
                let mut written = order[..position].iter().rev();
                written.find(|i| cells[**i].range.end <= note)
            });
            let goes_on = mark.is_some_and(|mark| {
                let mark = &cells[*mark];
                let gap = cell.x0 - mark.x1;
                let height = cell.bottom - cell.top;
                (mark.middle() - cell.middle()).abs() < height / 2.0
                    && (0.0..2.0 * height).contains(&gap)
            });
            // Looked for only when the text goes back up: it goes through the whole column.
            let written: &[usize] = if up { &columns[current].0 } else { &[] };
            let right = written
                .iter()
                .map(|i| &cells[*i])
                .filter(|c| c.bottom > cell.top)
                .map(|c| c.x1)
                .reduce(f32::max);
            let between = text.get(before.range.end..cell.range.start);
            let holds = |(all, edge): &(Vec<usize>, f32)| {
                let mut all = all.iter().map(|i| &cells[*i]);
                cell.x0 > *edge && all.any(|c| c.x0 <= cell.x1 && cell.x0 <= c.x1)
            };
            // The note itself can end in the next column: the text goes on in its own.
            let is_note = note.is_some_and(|start| text[..start].ends_with("#footnote"));
            let below = mark.filter(|mark| is_note && cell.middle() > cells[**mark].middle());
            let back = mark.filter(|_| goes_on).or(below).and_then(|mark| {
                let its = columns.iter().position(|(all, _)| all.contains(mark))?;
                (goes_on || holds(&columns[its])).then_some(its)
            });
            if let Some(back) = back {
                current = back;
            } else if right.is_some_and(|right| cell.x0 > right)
                && !between.is_some_and(is_between_cells)
            {
                // What is above both, such as a title, is of neither.
                let left = std::mem::take(&mut columns[current].0);
                let is_wide = |i: &&usize| cells[**i].x1 > cell.x0 && cells[**i].top < cell.top;
                let end = left.iter().filter(is_wide).map(|i| cells[*i].bottom);
                let end = end.reduce(f32::max).unwrap_or(f32::MIN);
                let (above, left): (Vec<_>, Vec<_>) =
                    left.into_iter().partition(|i| cells[*i].middle() < end);
                columns[current].0 = left;
                if !above.is_empty() {
                    let edge = columns[current].1;
                    columns.insert(current, (above, edge));
                    current += 1;
                }
                let right = right.unwrap_or(f32::MIN);
                if !columns.get(current + 1).is_some_and(holds) {
                    columns.insert(current + 1, (Vec::new(), right));
                }
                current += 1;
            } else if up && columns.len() > 1 {
                // Back from a note or a wide figure.
                current = columns.iter().rposition(holds).unwrap_or(current);
            } else if cell.x0 < columns[current].1 && cell.top > before.middle() {
                // The text as wide as the page starts again.
                columns.push((Vec::new(), f32::MIN));
                current = columns.len() - 1;
            }
        }
        columns[current].0.push(index);
        previous = Some(index);
    }
    columns.retain(|(all, _)| !all.is_empty());
    for (number, (all, _)) in columns.iter().enumerate() {
        for index in all {
            cells[*index].column = number;
        }
    }
    if columns.len() < 2 {
        return;
    }
    if !repeated.is_empty() {
        let areas = column_areas(columns.iter().flat_map(|(all, _)| all).map(|i| &cells[*i]));
        for index in repeated {
            let cell = &mut cells[index];
            cell.column = under(&areas, cell.x0, cell.middle()).unwrap_or(0);
        }
    }
    // What a template writes, such as an abstract, goes with the column it is in: a line
    // of it always as a whole.
    let areas = column_areas(cells.iter());
    let mut line: Option<(f32, f32, usize)> = None;
    for cell in cells.iter_mut().filter(|c| c.editable && c.aside) {
        let column = match line {
            Some((top, end, column))
                if (top - cell.top).abs() < 1.0
                    && (cell.x0 - end).abs() < 2.0 * (cell.bottom - cell.top) =>
            {
                column
            }
            _ => under(&areas, cell.x0, cell.middle()).unwrap_or(0),
        };
        cell.column = column;
        line = Some((cell.top, cell.x1, column));
    }
}

/// How large the columns of a page are.
fn column_areas<'a>(cells: impl Iterator<Item = &'a Cell>) -> Vec<Area> {
    let mut areas: Vec<Area> = Vec::new();
    for cell in cells.filter(|c| in_text(c)) {
        let empty = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        areas.resize(areas.len().max(cell.column + 1), empty);
        let [x0, top, x1, bottom] = &mut areas[cell.column];
        (*x0, *top) = (x0.min(cell.x0), top.min(cell.top));
        (*x1, *bottom) = (x1.max(cell.x1), bottom.max(cell.bottom));
    }
    areas
}

/// Which column a point of the page is for. Beside a line that is as wide as the page, as
/// a short title is, it is that line; beside the columns, the closest one.
fn column_at(areas: &[Area], cells: &[Cell], x: f32, y: f32) -> Option<usize> {
    let far = |[x0, top, x1, bottom]: &Area| {
        let down = (top - y).max(y - bottom).max(0.0);
        (down, (x0 - x).max(x - x1).max(0.0))
    };
    let all = areas.iter().enumerate();
    let (closest, _) = all.min_by(|(_, a), (_, b)| {
        let (a, b) = (far(a), far(b));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    })?;
    // The lines can be short: a column goes on up to the one at its right.
    let starts = |area: &Area| area[0] - 6.0 <= x;
    let covered = |a: &Area| {
        let beside = |b: &Area| b[0] > a[0] && b[1] < a[3] && a[1] < b[3];
        areas.iter().any(|b| starts(b) && beside(b))
    };
    let its = areas.iter().enumerate();
    let its = its.filter(|(_, a)| starts(a) && !covered(a));
    let its = its.min_by(|(_, a), (_, b)| far(a).0.total_cmp(&far(b).0));
    let Some((own, _)) = its else {
        return Some(closest);
    };
    let [x0, top, x1, bottom] = areas[own];
    let first = cells.iter().find(|c| c.column == own && in_text(c));
    let line = first.map_or(0.0, |c| c.bottom - c.top);
    // An image can be the first thing of a column.
    let shown =
        |c: &Cell| !c.editable && c.x0 < x1.max(x) && x0 < c.x1 && c.top <= y && y <= c.bottom;
    let above = y < top - 0.8 * line && !cells.iter().any(shown);
    let below = far(&areas[closest]).0 == 0.0 && areas[closest][1] > bottom;
    Some(if above || below { closest } else { own })
}

/// Which of the areas is above, below or at a point.
fn under(areas: &[Area], x: f32, y: f32) -> Option<usize> {
    let far = |[_, top, _, bottom]: &Area| (top - y).max(y - bottom).max(0.0);
    let all = areas.iter().enumerate();
    all.filter(|(_, [x0, _, x1, _])| *x0 <= x && x <= *x1)
        .min_by(|(_, a), (_, b)| far(a).total_cmp(&far(b)))
        .map(|(column, _)| column)
}

/// Where the square brackets that are closed in a part of the text were opened.
fn start_of_note(text: &str, between: Range<usize>) -> Option<usize> {
    let mut depth = 0;
    let mut open = 0;
    for c in text.get(between.clone())?.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        open = open.max(-depth);
    }
    let mut starts = text.get(..between.start)?.char_indices().rev();
    while open > 0 {
        match starts.next()? {
            (start, '[') if open == 1 => return Some(start),
            (_, '[') => open -= 1,
            (_, ']') => open += 1,
            _ => {}
        }
    }
    None
}

/// Whether a cell of a table ends in this text, and another one starts.
fn is_between_cells(text: &str) -> bool {
    let mut depth = 0;
    for (i, c) in text.char_indices() {
        match c {
            '[' => depth += 1,
            ']' if depth > 0 => depth -= 1,
            ']' if text[i + 1..].trim_start().starts_with([',', '[']) => return true,
            _ => {}
        }
    }
    false
}

fn is_blank(text: &str, cell: &Cell) -> bool {
    text.get(cell.range.clone())
        .is_some_and(|t| !t.is_empty() && t.chars().all(char::is_whitespace))
}

fn same_line(a: &Spot, b: &Spot) -> bool {
    a.page == b.page && (a.top - b.top).abs() < 3.0
}

fn fraction(text: &str, cell: &Cell, offset: usize) -> f32 {
    if offset <= cell.range.start {
        return 0.0;
    }
    if offset >= cell.range.end {
        return 1.0;
    }
    let count = |r: Range<usize>| text.get(r).map_or(1, |s| s.chars().count()) as f32;
    count(cell.range.start..offset) / count(cell.range.clone()).max(1.0)
}

/// Where a box is on the page.
fn area(ts: Transform, b: [f64; 4]) -> Area {
    let point = |x, y| Point::new(Abs::pt(x), Abs::pt(y)).transform(ts);
    let (p, q) = (point(b[0], b[1]), point(b[2], b[3]));
    let (px, py) = (p.x.to_pt() as f32, p.y.to_pt() as f32);
    let (qx, qy) = (q.x.to_pt() as f32, q.y.to_pt() as f32);
    [px.min(qx), py.min(qy), px.max(qx), py.max(qy)]
}

impl Builder {
    fn new(source: &Source, placeholders: Vec<usize>) -> Self {
        let mut index = HashMap::new();
        index_nodes(source.root(), 0, None, Place::Text, &mut index);
        Self {
            index,
            placeholders,
            cells: Vec::new(),
            file: source.id(),
            foreign: Vec::new(),
            last: None,
            links: Vec::new(),
            lines: Vec::new(),
        }
    }

    fn walk(&mut self, frame: &Frame, ts: Transform) {
        for (pos, item) in frame.items() {
            let ts = ts.pre_concat(Transform::translate(pos.x, pos.y));
            match item {
                FrameItem::Group(group) => {
                    self.walk(&group.frame, ts.pre_concat(group.transform));
                }
                FrameItem::Text(text) => {
                    let size = text.size.to_pt();
                    // Where the letters of another file start, on this line: they can be
                    // side by side with those of this one.
                    let mut foreign: Option<(f64, FileId)> = None;
                    let bounds = |start, end| area(ts, [start, -0.8 * size, end, 0.25 * size]);
                    let mut x = 0.0;
                    for glyph in &text.glyphs {
                        let width = glyph.x_advance.at(text.size).to_pt();
                        let start = x;
                        x += width;
                        let file = glyph.span.0.id().filter(|id| *id != self.file);
                        let known = foreign.map(|(_, file)| file);
                        if file.is_some() && file == known {
                            continue;
                        }
                        if let Some((from, file)) = foreign.take() {
                            self.foreign.push((bounds(from, start), file, Thing::Text));
                        }
                        if let Some(file) = file {
                            if *file.get().root() == VirtualRoot::Project {
                                foreign = Some((start, file));
                            }
                            continue;
                        }
                        let Some(target) = self.target(glyph.span.0) else {
                            continue;
                        };
                        let range = if target.text {
                            // The hyphen of a divided word is not in the text: it takes no
                            // letters from the line below.
                            let hyphen = text.text.get(glyph.range()) == Some("\u{ad}");
                            let len = if hyphen { 0 } else { glyph.range().len() };
                            let offset = usize::from(glyph.span.1);
                            let (offset, len) = match &target.tabs {
                                Some(tabs) => {
                                    let at = |i: usize| tabs[i.min(tabs.len() - 1)];
                                    (at(offset), at(offset + len) - at(offset))
                                }
                                None => (offset, len),
                            };
                            let start = target.range.start + offset;
                            start.min(target.range.end)..(start + len).min(target.range.end)
                        } else {
                            target.range.clone()
                        };
                        let Some(range) = self.without_placeholder(range) else {
                            continue;
                        };
                        self.push(
                            ts,
                            [start, -0.8 * size, x, 0.25 * size],
                            range,
                            target.editable,
                            target.aside,
                        );
                    }
                    if let Some((from, file)) = foreign {
                        self.foreign.push((bounds(from, x), file, Thing::Text));
                    }
                }
                FrameItem::Image(_, size, span) => {
                    if let Some(file) = span.id().filter(|id| *id != self.file) {
                        if *file.get().root() == VirtualRoot::Project {
                            let bounds = [0.0, 0.0, size.x.to_pt(), size.y.to_pt()];
                            self.foreign.push((area(ts, bounds), file, Thing::Image));
                        }
                    } else if let Some(target) = self.target(*span)
                        && let Some(range) = self.without_placeholder(target.range)
                    {
                        let bounds = [0.0, 0.0, size.x.to_pt(), size.y.to_pt()];
                        self.push(ts, bounds, range, false, false);
                    }
                }
                FrameItem::Shape(shape, span) if span.id() == Some(self.file) => {
                    if let Geometry::Line(to) = shape.geometry
                        && to.x == Abs::zero()
                    {
                        let area = area(ts, [0.0, 0.0, 0.0, to.y.to_pt()]);
                        self.lines.push((*span, area));
                    }
                }
                FrameItem::Link(Destination::Location(_) | Destination::Position(_), size) => {
                    let bounds = [0.0, 0.0, size.x.to_pt(), size.y.to_pt()];
                    self.links.push(area(ts, bounds));
                }
                _ => {}
            }
        }
    }

    fn push(
        &mut self,
        ts: Transform,
        b: [f64; 4],
        range: Range<usize>,
        editable: bool,
        aside: bool,
    ) {
        let [x0, top, x1, bottom] = area(ts, b);
        self.cells.push(Cell {
            x0,
            x1,
            top,
            bottom,
            range,
            editable,
            aside,
            copy: false,
            column: 0,
        });
    }

    /// Converts a range of the compiled text to the document's text.
    fn without_placeholder(&self, range: Range<usize>) -> Option<Range<usize>> {
        let len = crate::model::PLACEHOLDER.len_utf8();
        let back = |pos: usize| {
            // How many are before `pos`: every one moves those that follow.
            let (mut low, mut high) = (0, self.placeholders.len());
            while low < high {
                let middle = low.midpoint(high);
                if self.placeholders[middle] + middle * len < pos {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            match low.checked_sub(1) {
                Some(last) => self.placeholders[last].max(pos.saturating_sub(low * len)),
                None => pos,
            }
        };
        Some(back(range.start)..back(range.end))
    }

    fn target(&mut self, span: Span) -> Option<Target> {
        if let Some((last, target)) = &self.last
            && *last == span
        {
            return target.clone();
        }
        let target = self.index.get(&span).cloned();
        self.last = Some((span, target.clone()));
        target
    }
}

fn spaces_of_tabs(line: &str) -> Rc<[usize]> {
    // As wide as Typst makes them, unless the document says otherwise.
    const WIDTH: usize = 2;
    let mut places = Vec::new();
    let mut column = 0;
    for (at, grapheme) in line.grapheme_indices(true) {
        if grapheme == "\t" {
            let width = WIDTH - column % WIDTH;
            places.extend(std::iter::repeat_n(at, width));
            column += width;
        } else {
            places.extend(at..at + grapheme.len());
            column += 1;
        }
    }
    places.push(line.len());
    places.into()
}

/// What is around a node.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    Text,
    Raw,
    /// The definition of a function, or a rule.
    Aside,
    /// A rule that is not about the page: the sign of the lists, for example.
    Fixed,
}

/// Classifies every node in one pass: searching them one by one gets slow on long
/// documents. `code` is the outermost code expression around the node, if any.
fn index_nodes(
    node: &SyntaxNode,
    offset: usize,
    code: Option<&Range<usize>>,
    place: Place,
    index: &mut HashMap<Span, Target>,
) {
    let kind = node.kind();
    let range = offset..offset + node.len();
    let visible = is_textual_kind(kind) || kind == SyntaxKind::Space;
    let target = match code {
        Some(code) => Target {
            range: code.clone(),
            editable: false,
            text: false,
            aside: false,
            tabs: None,
        },
        None if visible => Target {
            range,
            editable: true,
            text: matches!(kind, SyntaxKind::Text | SyntaxKind::Link),
            aside: place == Place::Aside,
            tabs: (place == Place::Raw && node.leaf_text().contains('\t'))
                .then(|| spaces_of_tabs(node.leaf_text())),
        },
        None => Target {
            range,
            editable: false,
            text: false,
            aside: false,
            tabs: None,
        },
    };
    index.insert(node.span(), target);

    let mut at = offset;
    let mut hash = None;
    for child in node.children() {
        let end = at + child.len();
        // Markup inside code (a footnote, a caption) can be edited again.
        let own = if child.kind() == SyntaxKind::Markup && place != Place::Fixed {
            None
        } else if let Some(code) = code {
            Some(code.clone())
        } else if let Some(hash) = hash {
            Some(hash..end)
        } else {
            matches!(
                child.kind(),
                SyntaxKind::Equation | SyntaxKind::Ref | SyntaxKind::Label
            )
            .then_some(at..end)
        };
        hash = (child.kind() == SyntaxKind::Hash).then_some(at);
        let place = match child.kind() {
            SyntaxKind::Raw => Place::Raw,
            _ if place != Place::Text => place,
            SyntaxKind::SetRule => {
                let page = child.children().any(|c| c.leaf_text() == "page");
                if page { Place::Aside } else { Place::Fixed }
            }
            SyntaxKind::ShowRule | SyntaxKind::LetBinding => Place::Aside,
            _ => Place::Text,
        };
        index_nodes(child, at, own.as_ref(), place, index);
        at = end;
    }
}
