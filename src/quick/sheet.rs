//! The drawing of a page, with a paragraph put in place of what it was.

use std::ops::Range;

use super::AROUND;
use super::pieces::Piece;
use crate::engine::Image;

/// A page being changed.
pub struct Sheet {
    data: Vec<u8>,
    width: u32,
    height: u32,
    pub scale: f32,
    /// The pixels of the column in a row.
    side: Range<usize>,
}

impl Sheet {
    pub fn new(image: &Image, scale: f32, piece: &Piece) -> Self {
        let pixel = |points: f32| (points * scale).round().clamp(0.0, image.width as f32) as usize;
        Self {
            data: image.data.as_ref().to_vec(),
            width: image.width,
            height: image.height,
            scale,
            side: pixel(piece.left)..pixel(piece.right),
        }
    }

    fn row(&self, points: f32) -> usize {
        ((points * self.scale).round().max(0.0) as usize).min(self.height as usize)
    }

    fn bytes(&self, row: usize) -> Range<usize> {
        let start = row * self.width as usize;
        (start + self.side.start) * 4..(start + self.side.end) * 4
    }

    /// Whether nothing is drawn in a row.
    fn is_blank(&self, row: usize) -> bool {
        let row = &self.data[self.bytes(row)];
        // Every pixel is like the one before.
        row.get(4..).is_none_or(|rest| rest == &row[..rest.len()])
    }

    /// The first of some blank rows, going down from a height.
    fn blank_below(&self, from: usize, to: usize) -> Option<usize> {
        let enough = self.scale.ceil() as usize * 2;
        let mut found = 0;
        for row in from..to {
            found = if self.is_blank(row) { found + 1 } else { 0 };
            if found == enough {
                return Some(row + 1 - enough);
            }
        }
        None
    }

    /// Looks for what is drawn just over and under the letters.
    pub fn find_edges(&self, piece: &mut Piece) {
        let far = self.row(12.0);
        let first = self.row(piece.top - piece.over);
        let mut above = (first.saturating_sub(far)..=first).rev();
        if let Some(row) = above.find(|row| self.is_blank(*row)) {
            piece.over = piece.top - row as f32 / self.scale;
        }
        let last = self.row(piece.bottom + piece.under);
        let mut below = last..(last + far).min(self.height as usize);
        if let Some(row) = below.find(|row| self.is_blank(*row)) {
            piece.under = row as f32 / self.scale - piece.bottom;
        }
    }

    fn copy(&mut self, from: usize, to: usize) {
        let (from, to) = (self.bytes(from), self.bytes(to).start);
        self.data.copy_within(from, to);
    }

    /// Moves what is between two heights, and does not go under the `floor`.
    pub fn move_down(&mut self, piece: &Piece, moved: f32, floor: f32) {
        let from = piece.bottom + piece.under;
        let start = self.row(from);
        let floor = self.row(floor);
        let by = self.row(from + moved) as isize - start as isize;
        let end = self.blank_below(self.row(piece.last + AROUND).max(start), floor);
        let end = end.unwrap_or(floor).max(start);
        let Some(blank) = (end < self.height as usize).then_some(end) else {
            return;
        };
        if by > 0 {
            let by = by as usize;
            for row in (start..end).rev().filter(|row| row + by < floor) {
                self.copy(row, row + by);
            }
        } else if by < 0 {
            let by = by.unsigned_abs().min(start);
            for row in start..end {
                self.copy(row, row - by);
            }
            for row in end - by.min(end)..end {
                self.copy(blank, row);
            }
        }
    }

    /// Moves the notes over the one that ends at the foot, with their line.
    pub fn move_up(&mut self, piece: &Piece, moved: f32) -> Option<()> {
        let from = piece.top - piece.over;
        let end = self.row(from);
        let first = self.row(piece.notes? - AROUND);
        // The line over the notes is close to them.
        let near = first.saturating_sub(self.row(20.0));
        let line = (near..first).rev().find(|row| !self.is_blank(*row))?;
        let start = (near..line).rev().find(|row| self.is_blank(*row))?;
        let by = end as isize - self.row(from - moved) as isize;
        if by > 0 {
            let by = by as usize;
            for row in start.max(by)..end {
                self.copy(row, row - by);
            }
        } else if by < 0 {
            let by = by.unsigned_abs();
            for row in (start..end).rev() {
                self.copy(row, row + by);
            }
            for row in start..start + by {
                self.copy(start, row);
            }
        }
        Some(())
    }

    /// Puts a drawing with its first pixel there.
    pub fn put(&mut self, drawn: &Image, (x, y): (usize, usize)) -> Option<()> {
        let (row, own) = (self.width as usize * 4, drawn.width as usize * 4);
        for (i, line) in drawn.data.as_ref().chunks_exact(own).enumerate() {
            let at = (y + i) * row + x * 4;
            self.data.get_mut(at..at + own)?.copy_from_slice(line);
        }
        Some(())
    }

    pub fn done(self) -> Image {
        Image {
            width: self.width,
            height: self.height,
            data: self.data.into(),
        }
    }
}
