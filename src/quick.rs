//! A quick preview of the paragraph being written, for documents that take long to lay
//! out: only that paragraph is laid out, and drawn over the page of before.
//!
//! In a chapter of a project it gets the rules of the files it is included in, up to the
//! `#include`, and then its own.
//!
//! It is only given if the same work, done on the paragraph as it was, gives exactly
//! what is on the page. The real layout always follows and takes its place.

mod known_words;
mod pieces;
mod sheet;

use std::fmt::Write;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use typst::layout::{Abs, Frame, Point, Size};
use typst::syntax::{FileId, LinkedNode, Source, SyntaxKind};
use typst_layout::Page;

use crate::engine::{Image, Layout, compile, render, shared_fonts};
use crate::map::{Cell, PageMap, Spot};
use crate::model::PLACEHOLDER;
use crate::syntax::{call_name, is_marked_block, is_statement};
use crate::world::EditorWorld;

use known_words::{Reference, known_words, references};
use pieces::{Piece, on_pages, pieces};
use sheet::Sheet;

/// The page is another one: the paragraph alone, without what repeats.
fn page(rules: &str, real: &Page) -> String {
    let (width, height) = (real.frame.width().to_pt(), real.frame.height().to_pt());
    // The margins of Typst depend on the shorter side.
    let margin = match width > height && !rules.contains("margin:") {
        true => format!("margin: {}pt, ", height * 2.5 / 21.0),
        false => String::new(),
    };
    format!(
        "#set page(width: {width}pt, height: auto, flipped: false, {margin}header: none, footer: none, background: none, foreground: none)\n\n"
    )
}

/// The space around the lines that belongs to them, for tall and deep letters.
const AROUND: f32 = 1.5;

/// The last complete layout, with what is needed to draw on it.
pub struct Base {
    /// The text of the active file, without stand-ins.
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

/// Makes previews of one project.
pub struct Quick {
    world: EditorWorld,
    /// The active file of the last complete layout.
    source: Source,
    base: Option<Base>,
    /// The files it is included in, only with their rules. Nothing if they cannot be
    /// known: there are no previews.
    around: Option<Vec<(FileId, String)>>,
    known: Option<Known>,
}

/// What was found out about the paragraph being written, which is the same until the next
/// complete layout.
struct Known {
    head: String,
    range: Range<usize>,
    in_note: Option<usize>,
    pieces: Vec<Piece>,
    next: f32,
}

/// A paragraph laid out alone.
struct Part {
    page: Page,
    cells: Vec<Cell>,
    /// Where the line after it is.
    next: f32,
}

impl Quick {
    /// For the project with this main file.
    pub fn new(path: Option<&Path>) -> Self {
        Self {
            world: EditorWorld::new(path, shared_fonts()),
            source: Source::detached(""),
            base: None,
            around: None,
            known: None,
        }
    }

    pub fn set_base(&mut self, base: Base) {
        let same = self
            .base
            .as_ref()
            .is_some_and(|b| Arc::ptr_eq(&b.layout, &base.layout));
        self.source.replace(&base.text);
        if !same {
            self.around = base.layout.chain().map(|chain| {
                let files = chain.into_iter().map(|(source, link)| {
                    let mut text = rules(&source, link.code.start);
                    let _ = writeln!(text, "{}", &source.text()[link.code]);
                    (source.id(), text)
                });
                files.collect()
            });
            let sources = base.layout.sources();
            let known = self.base.as_ref().map(|base| base.layout.sources());
            for file in known.into_iter().flat_map(|known| known.keys()) {
                if !sources.contains_key(file) {
                    self.world.set_file(*file, None);
                }
            }
            let active = base.layout.active_id();
            let around = || self.around.iter().flatten().map(|(file, _)| *file);
            for (file, source) in sources {
                if *file != active && !around().any(|other| other == *file) {
                    self.world.set_file(*file, Some(source.text()));
                }
            }
            for (file, text) in self.around.iter().flatten() {
                self.world.set_file(*file, Some(text));
            }
            self.world.set_active(active);
        }
        self.base = Some(base);
        self.known = None;
    }

    /// Goes on with another file of the same pages: the caret went there, and nothing had to
    /// be laid out again. None is the document without a name. False if it is not on them.
    pub fn turn_to(&mut self, file: Option<&Path>) -> bool {
        let Some(base) = &self.base else {
            return false;
        };
        let Some(file) = file.filter(|file| base.layout.active() != **file) else {
            return true;
        };
        let (Some(layout), Some(text)) = (base.layout.for_file(file), base.layout.text_of(file))
        else {
            return false;
        };
        let (images, scale) = (base.images.clone(), base.scale);
        self.set_base(Base {
            text,
            layout: Arc::new(layout),
            images,
            scale,
        });
        true
    }

    /// The page with the caret for a new text of the active file, or nothing if the change
    /// is not in a few whole paragraphs. `stand_ins` are the
    /// places without anything on the page, as in [`Layout`].
    pub fn preview(&mut self, text: &str, caret: usize, stand_ins: &[usize]) -> Option<Preview> {
        self.around.as_ref()?;
        let base = self.base.take()?;
        let preview = self.preview_on(&base, text, caret, stand_ins);
        self.base = Some(base);
        preview
    }

    fn preview_on(
        &mut self,
        base: &Base,
        text: &str,
        caret: usize,
        stand_ins: &[usize],
    ) -> Option<Preview> {
        let changed = difference(&base.text, text);
        let old = Runs::of(&self.source).around(&changed)?;
        let mut source = self.source.clone();
        source.replace(text);
        // The rest of the document must be the same.
        let new = old.start..(old.end + text.len()).checked_sub(base.text.len())?;
        if !Runs::of(&source).fit(&new) || !(new.start..=new.end).contains(&caret) {
            return None;
        }

        // In a note, what moves is the note and not the paragraph it is in.
        let old_notes = notes(&self.source, &old);
        let note = old_notes
            .iter()
            .position(|n| (n.start..=n.end).contains(&changed.start));
        let new_notes = notes(&source, &new);
        if note.is_some_and(|i| {
            !new_notes
                .get(i)
                .is_some_and(|n| (n.start..=n.end).contains(&caret))
        }) {
            return None;
        }
        let old_links = references(&self.source, &old);
        let new_links = references(&source, &new);
        // The rules are the same as long as the page is.
        let known = self.known.take();
        let known = known.filter(|k| k.range == old && k.in_note == note);
        let known = match known {
            Some(known) => known,
            None => self.as_it_was(base, &old, note, (&old_notes, &old_links))?,
        };
        let (pieces, next) = (&known.pieces, known.next);
        let part = self.lay_out(&known.head, text, &new, stand_ins)?;
        let cells: Vec<_> = part
            .cells
            .iter()
            .filter(|c| is_part(c, note, &new_notes, &new_links))
            .cloned()
            .collect();
        let map = PageMap::from_cells(cells.clone());
        let mut spot = map.locate(text, caret, None)?;

        // Only the lines of the page the caret is in.
        let line = (spot.top + spot.bottom) / 2.0;
        let piece = pieces.iter().find(|p| p.from <= line && line < p.to)?;
        let (_, image) = base.images.iter().find(|(page, _)| *page == piece.page)?;
        let its = |c: &&Cell| (piece.from..piece.to).contains(&((c.top + c.bottom) / 2.0));
        let bottom = cells
            .iter()
            .filter(its)
            .map(|c| c.bottom)
            .fold(0.0, f32::max)
            + piece.dy;
        let top = cells
            .iter()
            .filter(its)
            .map(|c| c.top)
            .fold(f32::INFINITY, f32::min)
            + piece.dy;
        // The space under a heading is not the one under a paragraph.
        let is_last = note.is_none() && piece.to.is_infinite();
        let moved = if is_last {
            part.next - next
        } else {
            bottom - piece.bottom
        };
        let mut sheet = Sheet::new(image, base.scale as f32, piece);
        let shift = if note.is_some() {
            // The notes stand on the foot of the page: they grow upwards.
            sheet.move_up(piece, moved)?;
            -moved
        } else {
            let floor = piece
                .notes
                .unwrap_or(image.height as f32 / sheet.scale - 30.0);
            if moved > 0.0 && bottom > floor {
                return None;
            }
            sheet.move_down(piece, moved, floor);
            0.0
        };
        let start = if note.is_some() {
            top
        } else {
            piece.top.min(top)
        };
        let end = if note.is_some() {
            bottom
        } else {
            bottom.max(piece.bottom + moved)
        };
        let rows = start + shift - piece.over..end + shift + piece.under;
        let (dx, dy) = (piece.dx, piece.dy + shift);
        let (drawn, at) = part.draw(dx, dy, (piece.left, piece.right), rows, base, image.width)?;
        sheet.put(&drawn, at)?;

        let page = piece.page;
        self.known = Some(known);
        spot.page = page;
        spot.x += dx;
        spot.top += dy;
        spot.bottom += dy;
        Some(Preview {
            page,
            image: sheet.done(),
            spot,
        })
    }

    /// What the paragraph was before the changes, laid out alone, if it is exactly what is
    /// on the page.
    fn as_it_was(
        &mut self,
        base: &Base,
        old: &Range<usize>,
        note: Option<usize>,
        (notes, links): (&[Range<usize>], &[Reference]),
    ) -> Option<Known> {
        let is_part = |cell: &Cell| is_part(cell, note, notes, links);
        let was = on_pages(base, &self.source, old, is_part)?;
        let rules = rules(&self.source, old.start);
        let real = base.layout.document.pages().get(was.first_page()?)?;
        let words = known_words(base, &self.source, old, links)?;
        let start = format!("{rules}{}{words}", page(&rules, real));
        // The paragraph before decides the indentation of this one.
        ["x\n\n", ""].into_iter().find_map(|before| {
            let head = format!("{start}{before}");
            let part = self.lay_out(&head, &base.text, old, base.layout.stand_ins())?;
            let cells = part.cells.iter().filter(|c| is_part(c));
            let cells: Vec<_> = cells.cloned().collect();
            let mut pieces = pieces(&cells, &was)?;
            let same = pieces.iter_mut().all(|piece| {
                let image = base.images.iter().find(|(page, _)| *page == piece.page);
                image.is_none_or(|(_, image)| {
                    Sheet::new(image, base.scale as f32, piece).find_edges(piece);
                    part.is_drawn(piece, image, base)
                })
            });
            same.then(|| Known {
                head,
                range: old.clone(),
                in_note: note,
                pieces,
                next: part.next,
            })
        })
    }

    /// Lays out a part of `text` alone; the cells are the ones of its text.
    fn lay_out(
        &mut self,
        head: &str,
        text: &str,
        range: &Range<usize>,
        stand_ins: &[usize],
    ) -> Option<Part> {
        let mut alone = format!("{head}{}\n\nx", text.get(range.clone())?);
        let own = stand_ins
            .iter()
            .filter(|at| (range.start..=range.end).contains(at));
        let own: Vec<_> = own.map(|at| at - range.start + head.len()).collect();
        for at in own.iter().rev() {
            alone.insert(*at, PLACEHOLDER);
        }
        self.world.set_text(&alone);
        let document = compile(&self.world).ok()?;
        // What a template puts first is on the pages before.
        let page = document.pages().len().checked_sub(1)?;
        let end = head.len() + range.len();
        let source = self.world.active_source().ok()?;
        let map = PageMap::new(&document, &source, own);
        let is_own = |cell: &&Cell| cell.range.start >= head.len();
        if (0..page).any(|page| map.cells(page).iter().any(|c| is_own(&c))) {
            return None;
        }
        let next = map.cells(page).iter().find(|c| c.range.start >= end + 2)?;
        let cells = map
            .cells(page)
            .iter()
            .filter(|c| is_own(c) && c.range.end <= end)
            .cloned()
            .map(|mut cell| {
                cell.range.start = cell.range.start - head.len() + range.start;
                cell.range.end = cell.range.end - head.len() + range.start;
                cell
            })
            .collect();
        Some(Part {
            next: next.top,
            page: document.pages()[page].clone(),
            cells,
        })
    }
}

/// Whether a letter is of what is being written: a note, or else the paragraph without its
/// notes. What references say is not looked at.
fn is_part(cell: &Cell, note: Option<usize>, notes: &[Range<usize>], links: &[Reference]) -> bool {
    let inside = |n: &Range<usize>| n.start <= cell.range.start && cell.range.end <= n.end;
    cell.editable
        && !cell.copy
        // Not a stand-in just before one.
        && !links.iter().any(|(_, code)| !cell.range.is_empty() && inside(code))
        && match note {
            Some(i) => notes.get(i).is_some_and(inside),
            None => !notes.iter().any(inside),
        }
}

impl Part {
    /// Draws the rows of a page, in points, with this paragraph moved there. Returns also
    /// the first pixel, from the left and from the top.
    fn draw(
        &self,
        dx: f32,
        dy: f32,
        (left, right): (f32, f32),
        rows: Range<f32>,
        base: &Base,
        width: u32,
    ) -> Option<(Image, (usize, usize))> {
        let scale = base.scale as f32;
        let pixel = |points: f32| (points * scale).round().max(0.0);
        let (x, y) = (pixel(left), pixel(rows.start));
        let end = if right.is_finite() {
            pixel(right)
        } else {
            width as f32
        };
        let size = (end.min(width as f32) - x, pixel(rows.end) - y);
        if size.0 < 1.0 || size.1 < 1.0 {
            return None;
        }
        let points = |pixels: f32| Abs::pt(f64::from(pixels) / base.scale);
        let mut frame = Frame::hard(Size::new(points(size.0), points(size.1)));
        let place = Point::new(
            Abs::pt(f64::from(dx)) - points(x),
            Abs::pt(f64::from(dy)) - points(y),
        );
        frame.push_frame(place, self.page.frame.clone());
        let mut page = self.page.clone();
        page.frame = frame;
        Some((render(&page, base.scale), (x as usize, y as usize)))
    }

    /// Whether it is already on the page just like this: also what has no place in the
    /// text, such as the number of a heading.
    fn is_drawn(&self, piece: &Piece, image: &Image, base: &Base) -> bool {
        let rows = piece.top - piece.over..piece.bottom + piece.under;
        let sides = (piece.left, piece.right);
        let Some((drawn, (x, y))) = self.draw(piece.dx, piece.dy, sides, rows, base, image.width)
        else {
            return false;
        };
        let (row, own) = (image.width as usize * 4, drawn.width as usize * 4);
        let (page, drawn) = (image.data.as_ref(), drawn.data.as_ref());
        let mut different = 0;
        for (i, line) in drawn.chunks_exact(own).enumerate() {
            let at = (y + i) * row + x * 4;
            let Some(real) = page.get(at..(at + own).min((y + i + 1) * row)) else {
                return false;
            };
            // Letters moved by a fraction of a pixel are a little different.
            let far = |(a, b): &(&u8, &u8)| a.abs_diff(**b) > 60;
            different += line.iter().zip(real).filter(far).count();
        }
        different <= 8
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

/// What of a text is between empty lines: paragraphs, headings, tables, lists. One list
/// goes on over the empty lines, with its numbers.
struct Runs {
    runs: Vec<Range<usize>>,
    /// The rules and the definitions.
    rules: Vec<Range<usize>>,
}

impl Runs {
    fn of(source: &Source) -> Self {
        let root = LinkedNode::new(source.root());
        let (mut runs, mut rules) = (Vec::<Range<usize>>::new(), Vec::new());
        let mut last = SyntaxKind::Parbreak;
        let mut parted = true;
        for node in root.children() {
            let kind = node.kind();
            match kind {
                SyntaxKind::Parbreak => parted = true,
                SyntaxKind::Space
                | SyntaxKind::Hash
                | SyntaxKind::LineComment
                | SyntaxKind::BlockComment => {}
                _ if is_statement(kind) => {
                    rules.push(node.range());
                    parted = true;
                    last = kind;
                }
                _ => {
                    // The `#` belongs to what follows it.
                    let hash = source.text()[..node.offset()].ends_with('#');
                    let start = node.offset() - usize::from(hash);
                    match runs.last_mut() {
                        Some(run) if !parted || last == kind && is_item(kind) => {
                            run.end = node.range().end;
                        }
                        _ => runs.push(start..node.range().end),
                    }
                    parted = false;
                    last = kind;
                }
            }
        }
        Self { runs, rules }
    }

    /// All of what is touched by a change. Nothing if there are rules in it.
    fn around(&self, changed: &Range<usize>) -> Option<Range<usize>> {
        let first = self.runs.partition_point(|run| run.end < changed.start);
        // In an empty paragraph, what is before it.
        let is_under = |run: &Range<usize>| run.start <= changed.start;
        let first = match self.runs.get(first).is_some_and(is_under) {
            true => first,
            false => first.saturating_sub(1),
        };
        let last = self.runs.partition_point(|run| run.start <= changed.end);
        let start = self.runs.get(first)?.start.min(changed.start);
        let end = self.runs[..last].last().map_or(0, |run| run.end);
        let around = start..end.max(changed.end);
        self.fit(&around).then_some(around)
    }

    /// Whether a part of the text has only whole paragraphs and no rules.
    fn fit(&self, part: &Range<usize>) -> bool {
        let is_apart = |other: &Range<usize>| other.end <= part.start || part.end <= other.start;
        let is_inside = |run: &Range<usize>| part.start <= run.start && run.end <= part.end;
        self.rules.iter().all(is_apart)
            && self.runs.iter().all(|run| is_apart(run) || is_inside(run))
    }
}

fn is_item(kind: SyntaxKind) -> bool {
    is_marked_block(kind) && kind != SyntaxKind::Heading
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

/// What is written in the notes of some paragraphs, in order.
fn notes(source: &Source, range: &Range<usize>) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    for_each(source, range, &mut |node| {
        if node.kind() == SyntaxKind::FuncCall
            && call_name(node).is_some_and(|name| name == "footnote")
            && let Some(args) = node.children().next_back()
            && let Some(body) = args
                .children()
                .find(|n| n.kind() == SyntaxKind::ContentBlock)
        {
            found.push(body.offset() + 1..(body.range().end - 1).max(body.offset() + 1));
        }
    });
    found
}

/// Goes through what is in a range, from the start to the end.
fn for_each(source: &Source, range: &Range<usize>, see: &mut dyn FnMut(&LinkedNode)) {
    fn go(node: &LinkedNode, range: &Range<usize>, see: &mut dyn FnMut(&LinkedNode)) {
        for child in node.children() {
            if child.offset() >= range.end {
                break;
            }
            if child.range().end > range.start {
                see(&child);
                go(&child, range, see);
            }
        }
    }
    go(&LinkedNode::new(source.root()), range, see);
}
