//! A quick preview of the paragraph being written, for documents that take long to lay
//! out: only that paragraph is laid out, and drawn over the page of before.
//!
//! It is only given if the same work, done on the paragraph as it was, gives exactly
//! what is on the page. The real layout always follows and takes its place.

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use typst::layout::{Abs, Frame, Point};
use typst::syntax::{LinkedNode, Source, SyntaxKind};

use typst_layout::PagedDocument;

use crate::engine::{Image, Layout, render, shared_fonts};
use crate::map::{Cell, PageMap, Spot};
use crate::syntax::{is_marked_block, is_statement};
use crate::world::EditorWorld;

/// The page is another one: the paragraph alone, without what repeats.
const PAGE: &str =
    "#set page(height: auto, header: none, footer: none, background: none, foreground: none)\n\n";

/// The space around the lines that belongs to them, for tall and deep letters.
const AROUND: f32 = 1.5;

/// The last complete layout, with what is needed to draw on it.
pub struct Base {
    /// The text of the document, without stand-ins.
    pub text: String,
    pub layout: Arc<Layout>,
    /// The pages on screen, at `scale` pixels per point.
    pub images: Vec<(usize, Image)>,
    pub scale: f64,
}

/// A page with the new paragraph.
pub struct Preview {
    pub page: usize,
    pub image: Image,
    pub spot: Spot,
}

/// Makes previews of one document.
pub struct Quick {
    world: EditorWorld,
    /// The document of the last complete layout.
    source: Source,
    base: Option<Base>,
}

/// A paragraph laid out alone.
struct Part {
    document: PagedDocument,
    cells: Vec<Cell>,
}

impl Quick {
    pub fn new(path: Option<&Path>) -> Self {
        Self {
            world: EditorWorld::new(path, shared_fonts()),
            source: Source::detached(""),
            base: None,
        }
    }

    pub fn set_base(&mut self, base: Base) {
        self.source.replace(&base.text);
        self.base = Some(base);
    }

    /// The page with the caret for a new text, or nothing if the change is not all in
    /// one plain paragraph.
    pub fn preview(&mut self, text: &str, caret: usize) -> Option<Preview> {
        let base = self.base.take()?;
        let preview = self.preview_on(&base, text, caret);
        self.base = Some(base);
        preview
    }

    fn preview_on(&mut self, base: &Base, text: &str, caret: usize) -> Option<Preview> {
        let changed = difference(&base.text, text);
        let old = paragraph(&self.source, changed.start)?;
        let mut source = self.source.clone();
        source.replace(text);
        let new = paragraph(&source, old.start)?;
        // The rest of the document must be the same, but for spaces at the end.
        let end = (old.end + text.len()).checked_sub(base.text.len())?;
        let same = changed.start >= old.start
            && changed.end <= old.end
            && new.start == old.start
            && new.end <= end
            && text.get(new.end..end)?.trim().is_empty()
            && (new.start..=new.end).contains(&caret);
        if !same {
            return None;
        }

        let rules = rules(&source, new.start);
        let (page, was) = base.images.iter().find_map(|(page, _)| {
            let inside = |c: &&Cell| old.start <= c.range.start && c.range.end <= old.end;
            let cells = base.layout.map.cells(*page);
            let cells: Vec<_> = cells.iter().filter(inside).cloned().collect();
            (!cells.is_empty()).then_some((*page, cells))
        })?;
        // The paragraph before decides the indentation of this one.
        let before = ["x\n\n", ""].into_iter().find(|before| {
            self.lay_out(&rules, before, &base.text, &old)
                .is_some_and(|part| same_shape(&part.cells, &was))
        })?;
        let part = self.lay_out(&rules, before, text, &new)?;
        let (first, first_was) = (part.cells.first()?, was.first()?);
        let shift = first_was.top - first.top;
        let bottom_was = lowest(&was);
        let bottom = lowest(&part.cells) + shift;

        let real = base.layout.document.pages().get(page)?;
        let height = real.frame.size().y.to_pt() as f32;
        let moved = bottom - bottom_was;
        let last = lowest(base.layout.map.cells(page));
        if moved > 0.0 && last + moved > height - 30.0 {
            return None;
        }

        let mut drawn = real.clone();
        let mut frame = Frame::hard(real.frame.size());
        let alone = part.document.pages().first()?.frame.clone();
        frame.push_frame(Point::with_y(Abs::pt(f64::from(shift))), alone);
        drawn.frame = frame;
        let lines = render(&drawn, base.scale);
        let (_, image) = base.images.iter().find(|(index, _)| *index == page)?;
        let top = first_top(&was).min(first_top(&part.cells) + shift) - AROUND;
        let image = compose(
            image,
            &lines,
            base.scale as f32,
            top,
            bottom_was + AROUND,
            moved,
        )?;

        let map = PageMap::from_cells(part.cells);
        let mut spot = map.locate(text, caret, None)?;
        spot.page = page;
        spot.top += shift;
        spot.bottom += shift;
        Some(Preview { page, image, spot })
    }

    /// Lays out a paragraph of `text` alone; the cells are the ones of its text.
    fn lay_out(
        &mut self,
        rules: &str,
        before: &str,
        text: &str,
        range: &Range<usize>,
    ) -> Option<Part> {
        let head = format!("{rules}{PAGE}{before}");
        self.world
            .set_text(&format!("{head}{}", &text[range.clone()]));
        let document = typst::compile::<PagedDocument>(&self.world).output.ok()?;
        if document.pages().len() != 1 {
            return None;
        }
        let map = PageMap::new(&document, self.world.main_source(), Vec::new());
        let cells = map
            .cells(0)
            .iter()
            .filter(|cell| cell.range.start >= head.len())
            .cloned()
            .map(|mut cell| {
                cell.range.start = cell.range.start - head.len() + range.start;
                cell.range.end = cell.range.end - head.len() + range.start;
                cell
            })
            .collect();
        Some(Part { document, cells })
    }
}

/// What of `old` is not in `new`.
fn difference(old: &str, new: &str) -> Range<usize> {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let most = a.len().min(b.len()) - start;
    let same_end = a.iter().rev().zip(b.iter().rev());
    let end = same_end.take(most).take_while(|(x, y)| x == y).count();
    start..a.len() - end
}

/// The plain paragraph at `pos`: text between empty lines, not inside of anything.
fn paragraph(source: &Source, pos: usize) -> Option<Range<usize>> {
    let root = LinkedNode::new(source.root());
    let mut found: Option<Range<usize>> = None;
    for node in root.children() {
        let kind = node.kind();
        let apart = kind == SyntaxKind::Parbreak
            || is_marked_block(kind)
            || is_statement(kind)
            || matches!(kind, SyntaxKind::LineComment | SyntaxKind::BlockComment);
        if apart {
            if found.as_ref().is_some_and(|range| pos <= range.end) {
                break;
            }
            found = None;
        } else if kind != SyntaxKind::Space && kind != SyntaxKind::Hash {
            let start = found.map_or(node.offset(), |range| range.start);
            // The `#` belongs to what follows it.
            let hash = source.text()[..start].ends_with('#');
            found = Some(start - usize::from(hash)..node.range().end);
        }
    }
    found.filter(|range| range.start <= pos && pos <= range.end)
}

/// The rules and definitions before `pos`.
fn rules(source: &Source, pos: usize) -> String {
    let root = LinkedNode::new(source.root());
    let mut out = String::new();
    for node in root.children().take_while(|node| node.offset() < pos) {
        if is_statement(node.kind()) && node.kind() != SyntaxKind::ModuleInclude {
            out.push('#');
            out.push_str(&source.text()[node.range()]);
            out.push('\n');
        }
    }
    out
}

/// Whether the same letters are in the same places, but for the height on the page.
fn same_shape(a: &[Cell], b: &[Cell]) -> bool {
    let (Some(first_a), Some(first_b)) = (a.first(), b.first()) else {
        return false;
    };
    let near = |x: f32, y: f32| (x - y).abs() < 0.1;
    a.len() == b.len()
        && a.iter().zip(b).all(|(p, q)| {
            p.range == q.range
                && near(p.x0, q.x0)
                && near(p.x1, q.x1)
                && near(p.top - first_a.top, q.top - first_b.top)
                && near(p.bottom - first_a.top, q.bottom - first_b.top)
        })
}

fn lowest(cells: &[Cell]) -> f32 {
    cells.iter().map(|c| c.bottom).fold(0.0, f32::max)
}

fn first_top(cells: &[Cell]) -> f32 {
    cells.iter().map(|c| c.top).fold(f32::INFINITY, f32::min)
}

/// The page `old` with the rows from `top` to `bottom` taken from `new`, and the rows
/// below moved by `moved`; in points.
fn compose(
    old: &Image,
    new: &Image,
    scale: f32,
    top: f32,
    bottom: f32,
    moved: f32,
) -> Option<Image> {
    if (old.width, old.height) != (new.width, new.height) {
        return None;
    }
    let row = old.width as usize * 4;
    let rows = old.height as usize;
    let pixels = |points: f32| ((points * scale).round().max(0.0) as usize).min(rows);
    let (top, from) = (pixels(top), pixels(bottom));
    let to = pixels(bottom + moved);
    let (old_data, new_data) = (old.data.as_ref(), new.data.as_ref());
    let mut data = Vec::with_capacity(old_data.len());
    data.extend_from_slice(&old_data[..top * row]);
    data.extend_from_slice(new_data.get(top * row..to * row)?);
    let rest = (rows - from).min(rows - to);
    data.extend_from_slice(&old_data[from * row..(from + rest) * row]);
    // Where the page went up, its foot is empty.
    let done = data.len();
    data.extend_from_slice(&new_data[done..]);
    Some(Image {
        width: old.width,
        height: old.height,
        data: data.into(),
    })
}
