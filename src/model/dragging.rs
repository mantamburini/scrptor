//! What is done with the mouse: words selected by dragging, and carried elsewhere.

use std::ops::Range;

use typst::syntax::LinkedNode;

use super::{
    Copied, Document, Edit, Outcome, Refusal, blocks, code_around, is_figure, opened_at,
    starting_at,
};
use crate::syntax::after;
use crate::tables;

impl Document {
    /// Selects from the word or the paragraph `origin` to the one at `pos`, whole.
    pub fn select_up_to(&mut self, origin: &Range<usize>, pos: usize, paragraphs: bool) {
        self.set_caret(pos, false);
        match paragraphs {
            true => self.select_paragraph(),
            false => self.select_word(),
        }
        let piece = self.selection().unwrap_or(self.caret..self.caret);
        (self.anchor, self.caret) = match piece.start < origin.start {
            true => (origin.end, piece.start),
            false => (origin.start, piece.end.max(origin.end)),
        };
    }

    /// The end of the notes that follow a place at once.
    pub fn after_notes(&self, mut pos: usize) -> usize {
        let root = LinkedNode::new(self.source.root());
        loop {
            let rest = &self.text()[pos..];
            let code = pos + rest.len() - rest.trim_start_matches(['*', '_']).len();
            let note =
                after(&root, code + 1).filter(|_| self.text()[code..].starts_with("#footnote["));
            match note.and_then(|leaf| code_around(&leaf)) {
                Some(note) if note.end > pos => pos = note.end,
                _ => return pos,
            }
        }
    }

    /// What a click in the margin selects beside a line: in a table, all of its row.
    pub fn whole_row(&self, line: Range<usize>) -> Range<usize> {
        let root = LinkedNode::new(self.source.root());
        let Some((table, cell)) = tables::at(&root, line.start) else {
            return line;
        };
        let row = table.cells[cell].row;
        let words = table.cells.iter().filter(|c| c.row == row);
        let mut words = words.filter_map(|c| c.content.as_ref());
        match (words.next(), words.next_back()) {
            (Some(first), Some(last)) => first.start + 1..last.end - 1,
            _ => line,
        }
    }

    /// Carries the selection to `target`, or leaves it and puts a copy there. The spaces
    /// between the words stay one.
    pub fn carry(&mut self, target: usize, copy: bool) -> Outcome {
        let range = self.selection().ok_or(Refusal::Nothing)?;
        // A copy can go next to them.
        let on = |r: &Range<usize>| match copy {
            true => r.start < target && target < r.end,
            false => r.start <= target && target <= r.end,
        };
        if self.selected_ranges().iter().any(on) {
            return Err(Refusal::Nothing);
        }
        self.as_one_step(|d| {
            let (head, tail) = (d.text()[..target].to_owned(), d.text()[target..].to_owned());
            let carried = d.take(copy)?;
            // Where it goes must be as it was.
            let target = match target < range.start {
                true if d.text().starts_with(&head) => target,
                false if d.text().ends_with(&tail) => d.text().len() - tail.len(),
                _ => return Err(Refusal::Invalid),
            };
            d.put(target, &carried)
        })
    }

    /// Takes the selection away to put it elsewhere, also in another file, or only a copy
    /// of it.
    pub fn take(&mut self, copy: bool) -> Result<Carried, Refusal> {
        let copied = self.copy().ok_or(Refusal::Nothing)?;
        let words = self.area().is_none()
            && !copied.plain.contains('\n')
            && wordy(copied.plain.chars().next())
            && wordy(copied.plain.chars().next_back());
        let figure = self.area().is_none() && is_figure(copied.typst.trim());
        if copy {
            return Ok(Carried { copied, words });
        }
        self.as_one_step(|d| {
            d.delete_selection()?;
            let at = d.caret;
            // Where a figure was no empty line is left.
            if figure && d.text()[..at].ends_with("\n\n") && d.text()[at..].starts_with("\n\n") {
                return d.commit(vec![Edit::new(at..at + 2, "")], Some(at), false);
            }
            let near = |c: Option<char>| c.is_none_or(|c| c == ' ' || c == '\n');
            let before = &d.text()[..at];
            // The space after the sign of a heading or of an item is not between words.
            let line = before[before.rfind('\n').map_or(0, |i| i + 1)..].trim();
            let signs = line.trim_start_matches(['=', '-', '+', '/']);
            let sign = signs.trim_start_matches(|c: char| c.is_ascii_digit());
            let first = sign.is_empty() || sign == "." && signs != sign;
            // At the start of a format what counts is the space before it, and its first one.
            let root = LinkedNode::new(d.source.root());
            let mut edge = at;
            while let Some(w) = opened_at(&root, edge) {
                edge = w.outer.start;
            }
            let mut inside = at;
            while let Some(w) = starting_at(&root, inside) {
                inside = w.inner.start;
            }
            let after = &d.text()[inside..];
            let space = if !words {
                None
            } else if after.starts_with(' ') && near(before[..edge].chars().next_back()) {
                Some(inside..inside + 1)
            } else if before.ends_with(' ') && near(after.chars().next()) && !first {
                Some(at - 1..at)
            } else {
                None
            };
            let Some(space) = space else {
                return Ok(());
            };
            let start = space.start.min(at);
            d.commit(vec![Edit::new(space, "")], Some(start), false)
        })?;
        Ok(Carried { copied, words })
    }

    /// Puts at `target` what was taken elsewhere.
    pub fn put(&mut self, target: usize, carried: &Carried) -> Outcome {
        self.set_caret(target, false);
        // A format left empty goes away with the caret.
        let target = self.caret;
        if is_figure(carried.copied.typst.trim()) {
            // Between two paragraphs, where the pointer is closer.
            let root = LinkedNode::new(self.source.root());
            let markup = self.enclosing_markup(&root);
            if let Some(b) = blocks(self.text(), &markup, &(target..target)).first() {
                let start = target.saturating_sub(b.body) < b.end.saturating_sub(target);
                // Between two items it is after the first of them.
                let above = self.text()[..b.start].trim_end_matches(' ');
                let above = above.strip_suffix('\n').filter(|t| !t.ends_with('\n'));
                let edge = match above {
                    Some(above) if start && b.marked => above.trim_end().len(),
                    _ if start => b.body,
                    _ => b.end,
                };
                self.set_caret(edge, false);
            }
            return self.as_one_step(|d| {
                d.paste(&carried.copied)?;
                let (before, after) = d.text().split_at(d.caret);
                let at = before.len();
                let lines = after.len() - after.trim_start_matches('\n').len();
                if !before.ends_with("\n\n") || lines == 0 || lines == after.len() {
                    return Ok(());
                }
                d.commit(vec![Edit::new(at..at + lines, "")], Some(at), false)
            });
        }
        let mut copied = carried.copied.clone();
        let (before, after) = self.text().split_at(target);
        let ends = wordy(after.chars().next());
        let last = before.chars().next_back();
        let sign = last.is_some_and(|c| ".,;:!?)»”…".contains(c));
        if carried.words && (wordy(last) || sign) {
            copied.typst.insert(0, ' ');
            copied.plain.insert(0, ' ');
        }
        if carried.words && ends {
            copied.typst.push(' ');
            copied.plain.push(' ');
        }
        self.paste(&copied)
    }
}

/// What the mouse carries.
#[derive(Debug, Clone)]
pub struct Carried {
    copied: Copied,
    /// Words of a line, with spaces around them.
    words: bool,
}

fn wordy(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}
