//! The map between the laid out pages and the Typst text.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use typst::layout::{Abs, Frame, FrameItem, Point, Transform};
use typst::model::Destination;
use typst::syntax::{FileId, Source, Span, SyntaxKind, SyntaxNode, VirtualRoot};
use typst_layout::PagedDocument;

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
    /// Text of another file of the project, included in this one.
    File(String),
}

/// Glyph positions of a whole document.
#[derive(Debug, Default)]
pub struct PageMap {
    pages: Vec<Vec<Cell>>,
    /// The text that comes from other files, and which ones.
    foreign: Vec<Vec<(Area, FileId)>>,
}

/// Left, top, right and bottom, in points.
type Area = [f32; 4];

struct Builder {
    index: HashMap<Span, Target>,
    placeholders: Vec<usize>,
    cells: Vec<Cell>,
    main: FileId,
    foreign: Vec<(Area, FileId)>,
    /// The last node looked up: consecutive glyphs share it.
    last: Option<(Span, Option<Target>)>,
    /// What leads to another place of the document, on this page.
    links: Vec<Area>,
}

#[derive(Debug, Clone)]
struct Target {
    range: Range<usize>,
    editable: bool,
    text: bool,
    aside: bool,
}

impl PageMap {
    /// Builds the map. Offsets refer to the document without the
    /// placeholders, which are at the given ones.
    pub fn new(document: &PagedDocument, source: &Source, placeholders: Vec<usize>) -> Self {
        let mut index = HashMap::new();
        index_nodes(source.root(), 0, None, Place::Text, &mut index);
        let mut builder = Builder {
            index,
            placeholders,
            cells: Vec::new(),
            main: source.id(),
            foreign: Vec::new(),
            last: None,
            links: Vec::new(),
        };
        let mut links = Vec::new();
        let (mut pages, foreign): (Vec<Vec<Cell>>, _) = document
            .pages()
            .iter()
            .map(|page| {
                builder.walk(&page.frame, Transform::identity());
                links.push(std::mem::take(&mut builder.links));
                (
                    std::mem::take(&mut builder.cells),
                    std::mem::take(&mut builder.foreign),
                )
            })
            .unzip();
        leave_out_copies(&mut pages, &links);
        Self { pages, foreign }
    }

    /// A map of a single page.
    pub(crate) fn from_cells(cells: Vec<Cell>) -> Self {
        Self {
            pages: vec![cells],
            foreign: Vec::new(),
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
        if let Some((_, file)) = self
            .foreign
            .get(page)
            .and_then(|all| all.iter().find(|(area, _)| over(*area)))
        {
            let path = file.get().vpath().get_without_slash();
            return Some(Hit::File(path.to_owned()));
        }
        self.own_hit(text, page, x, y)
    }

    /// The same, without considering other files.
    fn own_hit(&self, text: &str, page: usize, x: f32, y: f32) -> Option<Hit> {
        self.hit_within(text, page, (x, y), &(0..text.len()))
    }

    /// The same, among the letters that are in a part of the text.
    fn hit_within(
        &self,
        text: &str,
        page: usize,
        (x, y): (f32, f32),
        part: &Range<usize>,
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
        // From the text the headers are jumped over.
        let on_line = |c: &&Cell| c.editable && c.top <= middle && middle <= c.bottom;
        let aside = self
            .cells(page)
            .iter()
            .filter(on_line)
            .all(|cell| cell.aside);
        loop {
            let line = self
                .cells(page)
                .iter()
                .filter(|c| c.editable && !c.copy && (aside || !c.aside))
                .map(|c| (c.top + c.bottom) / 2.0)
                .filter(|m| match limit {
                    Some(limit) if down => *m > limit + 3.0,
                    Some(limit) => *m < limit - 3.0,
                    None => true,
                })
                .reduce(|a, b| if down { a.min(b) } else { a.max(b) });
            if let Some(line) = line {
                let offset = match self.own_hit(text, page, x, line)? {
                    Hit::Text(offset) => offset,
                    _ => self.nearest_on_line(page, x, line)?,
                };
                let near = Spot {
                    page,
                    x,
                    top: line,
                    bottom: line,
                };
                return self
                    .locate(text, offset, Some(near))
                    .map(|spot| (offset, spot));
            }
            limit = None;
            page = if down { page + 1 } else { page.checked_sub(1)? };
            if page >= self.pages.len() {
                return None;
            }
        }
    }

    fn nearest_on_line(&self, page: usize, x: f32, y: f32) -> Option<usize> {
        self.cells(page)
            .iter()
            .filter(|c| c.editable && !c.copy && c.top <= y && y <= c.bottom)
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
        match self.hit_within(text, from.page, (x, (from.top + from.bottom) / 2.0), part)? {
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
        self.cells(page).iter().filter(|c| !c.copy).filter(|cell| {
            let after = places.partition_point(|place| place.end <= cell.range.start);
            places
                .get(after)
                .is_some_and(|place| place.start < cell.range.end)
        })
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
            let selected = cell.range.start < range.end && range.start < cell.range.end;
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

/// The words of a heading are in the table of contents too, where they lead to it: they
/// are written in their own place.
fn leave_out_copies(pages: &mut [Vec<Cell>], links: &[Vec<Area>]) {
    if links.iter().all(Vec::is_empty) {
        return;
    }
    let under = |cell: &Cell, links: &[Area]| {
        let (x, y) = ((cell.x0 + cell.x1) / 2.0, (cell.top + cell.bottom) / 2.0);
        links
            .iter()
            .any(|[x0, top, x1, bottom]| *x0 <= x && x <= *x1 && *top <= y && y <= *bottom)
    };
    let mut places = HashSet::new();
    let mut copies = Vec::new();
    for (page, cells) in pages.iter().enumerate() {
        for (i, cell) in cells.iter().enumerate().filter(|(_, c)| c.editable) {
            if under(cell, &links[page]) {
                copies.push((page, i));
            } else {
                places.insert(cell.range.start);
            }
        }
    }
    for (page, i) in copies {
        let cell = &mut pages[page][i];
        cell.copy = places.contains(&cell.range.start);
    }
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
    fn walk(&mut self, frame: &Frame, ts: Transform) {
        for (pos, item) in frame.items() {
            let ts = ts.pre_concat(Transform::translate(pos.x, pos.y));
            match item {
                FrameItem::Group(group) => {
                    self.walk(&group.frame, ts.pre_concat(group.transform));
                }
                FrameItem::Text(text) => {
                    let size = text.size.to_pt();
                    if let Some(file) = text.glyphs.iter().find_map(|g| g.span.0.id())
                        && file != self.main
                        && *file.get().root() == VirtualRoot::Project
                    {
                        let width = text.width().to_pt();
                        let area = area(ts, [0.0, -0.8 * size, width, 0.25 * size]);
                        self.foreign.push((area, file));
                        continue;
                    }
                    let mut x = 0.0;
                    for glyph in &text.glyphs {
                        let width = glyph.x_advance.at(text.size).to_pt();
                        let start = x;
                        x += width;
                        let Some(target) = self.target(glyph.span.0) else {
                            continue;
                        };
                        let range = if target.text {
                            let len = glyph.range().len();
                            let start = target.range.start + usize::from(glyph.span.1);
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
                }
                FrameItem::Image(_, size, span) => {
                    if let Some(target) = self.target(*span)
                        && let Some(range) = self.without_placeholder(target.range)
                    {
                        let bounds = [0.0, 0.0, size.x.to_pt(), size.y.to_pt()];
                        self.push(ts, bounds, range, false, false);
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
        },
        None if visible && place != Place::Raw => Target {
            range,
            editable: true,
            text: matches!(kind, SyntaxKind::Text | SyntaxKind::Link),
            aside: place == Place::Aside,
        },
        None => Target {
            range,
            editable: false,
            text: false,
            aside: false,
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
                SyntaxKind::Equation | SyntaxKind::Raw | SyntaxKind::Ref | SyntaxKind::Label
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
