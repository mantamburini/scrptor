//! Where the lines of a paragraph are on the pages, compared with the paragraph alone.

use std::ops::Range;

use typst::syntax::Source;

use super::{AROUND, Base, notes};
use crate::map::Cell;

/// What sticks out of a column, such as a hyphen in the margin.
const BESIDE: f32 = 3.0;

/// The lines of the paragraph that are in one column of a page.
#[derive(Debug, Clone)]
pub struct Piece {
    pub page: usize,
    /// How much its letters move from where they are in the paragraph alone.
    pub dx: f32,
    pub dy: f32,
    /// Its lines in the paragraph alone, from one height to another.
    pub from: f32,
    pub to: f32,
    /// On the page.
    pub top: f32,
    pub bottom: f32,
    /// The sides of the column.
    pub left: f32,
    pub right: f32,
    /// Where the text of the column ends, without the notes and the foot.
    pub last: f32,
    /// Where its notes start.
    pub notes: Option<f32>,
    /// How much is drawn over and under its letters, such as the border of a table.
    pub over: f32,
    pub under: f32,
}

/// The letters of the paragraph on the pages, with the sides and the ends of their
/// columns.
pub struct Written {
    cells: Vec<(usize, Cell)>,
    /// For every page and column: left, right, last line and first note.
    columns: Vec<((usize, usize), Column)>,
}

#[derive(Debug, Clone, Copy)]
pub struct Column {
    left: f32,
    right: f32,
    last: f32,
    notes: Option<f32>,
}

impl Written {
    pub fn first_page(&self) -> Option<usize> {
        self.cells.first().map(|(page, _)| *page)
    }
}

/// What of `range` is on the pages around those that are drawn.
pub fn on_pages(
    base: &Base,
    source: &Source,
    range: &Range<usize>,
    is_part: impl Fn(&Cell) -> bool,
) -> Option<Written> {
    let first = base.images.iter().map(|(page, _)| *page).min()?;
    let last = base.images.iter().map(|(page, _)| *page).max()?;
    let mut written = Written {
        cells: Vec::new(),
        columns: Vec::new(),
    };
    for page in first.saturating_sub(1)..=last + 1 {
        if page >= base.layout.document.pages().len() {
            break;
        }
        let cells = base.layout.map.cells(page);
        let inside = |c: &&Cell| range.start <= c.range.start && c.range.end <= range.end;
        let own = cells.iter().filter(inside).filter(|c| is_part(c));
        let before = written.cells.len();
        written.cells.extend(own.map(|c| (page, c.clone())));
        let mut columns: Vec<usize> = written.cells[before..]
            .iter()
            .map(|(_, c)| c.column)
            .collect();
        columns.sort_unstable();
        columns.dedup();
        if columns.is_empty() {
            continue;
        }
        let text = cells.iter().filter(|c| c.editable && !c.aside);
        let ends = text.clone().map(|c| c.range.end).max()?;
        let starts = text.clone().map(|c| c.range.start).min()?;
        let notes = notes(source, &(starts..ends));
        let is_note = |c: &&Cell| {
            let after = notes.partition_point(|n| n.start <= c.range.start);
            after > 0 && c.range.end <= notes[after - 1].end
        };
        for column in columns {
            let own = || text.clone().filter(|c| c.column == column);
            let left = |column| {
                let its = text.clone().filter(|c| c.column == column);
                its.map(|c| c.x0).reduce(f32::min)
            };
            let own_left = left(column)?;
            // A title over both columns is not at their side.
            let is_left = cells.iter().any(|c| c.column < column && c.x1 < own_left);
            let right = left(column + 1).filter(|right| *right > own_left + 20.0);
            let right = right.filter(|right| own().all(|c| c.x0 < *right));
            let sides = (
                if is_left { own_left - BESIDE } else { 0.0 },
                right.map_or(f32::INFINITY, |right| right - BESIDE),
            );
            // Also what code makes, such as an image or a bibliography.
            let all = cells.iter().filter(|c| !c.aside && !is_note(c));
            let all = all.filter(|c| sides.0 <= c.x0 && c.x1 <= sides.1);
            let last = all.map(|c| c.bottom).fold(0.0, f32::max);
            written.columns.push((
                (page, column),
                Column {
                    left: sides.0,
                    right: sides.1,
                    last,
                    notes: own().filter(is_note).map(|c| c.top).reduce(f32::min),
                },
            ));
        }
    }
    Some(written)
}

/// How the letters of a paragraph alone are divided on the pages. Nothing if they are not
/// the same ones, or not in the same places.
pub fn pieces(alone: &[Cell], was: &Written) -> Option<Vec<Piece>> {
    if alone.len() != was.cells.len() || alone.is_empty() {
        return None;
    }
    let near = |x: f32, y: f32| (x - y).abs() < 0.1;
    let mut pieces: Vec<(Piece, usize)> = Vec::new();
    for (cell, (page, on_page)) in alone.iter().zip(&was.cells) {
        let own = pieces
            .last_mut()
            .filter(|(piece, column)| piece.page == *page && *column == on_page.column);
        let (dx, dy) = (on_page.x0 - cell.x0, on_page.top - cell.top);
        if cell.range != on_page.range || !near(cell.x1 + dx, on_page.x1) {
            return None;
        }
        if let Some((piece, _)) = own {
            if !near(dx, piece.dx) || !near(dy, piece.dy) || !near(cell.bottom + dy, on_page.bottom)
            {
                return None;
            }
            piece.top = piece.top.min(on_page.top);
            piece.bottom = piece.bottom.max(on_page.bottom);
        } else {
            let find =
                |((p, c), _): &&((usize, usize), Column)| (*p, *c) == (*page, on_page.column);
            let (_, column) = was.columns.iter().find(find)?;
            let piece = Piece {
                page: *page,
                dx,
                dy,
                from: f32::NEG_INFINITY,
                to: f32::INFINITY,
                top: on_page.top,
                bottom: on_page.bottom,
                left: column.left,
                right: column.right,
                last: column.last,
                notes: column.notes,
                over: AROUND,
                under: AROUND,
            };
            pieces.push((piece, on_page.column));
        }
    }
    let mut pieces: Vec<_> = pieces.into_iter().map(|(piece, _)| piece).collect();
    for i in 1..pieces.len() {
        let (above, below) = (
            pieces[i - 1].bottom - pieces[i - 1].dy,
            pieces[i].top - pieces[i].dy,
        );
        // Cells side by side in a table, for example.
        if below < above - AROUND {
            return None;
        }
        let middle = (above + below) / 2.0;
        pieces[i - 1].to = middle;
        pieces[i].from = middle;
    }
    Some(pieces)
}
