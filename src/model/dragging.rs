//! What is done with the mouse: words selected by dragging, and carried elsewhere.

use std::ops::Range;

use super::{Document, Edit, Outcome, Refusal};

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
        let copied = self.copy().ok_or(Refusal::Nothing)?;
        let cells = self.area().is_some();
        let wordy = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let words = !cells
            && !copied.plain.contains('\n')
            && wordy(copied.plain.chars().next())
            && wordy(copied.plain.chars().next_back());
        self.as_one_step(|d| {
            let (head, tail) = (d.text()[..target].to_owned(), d.text()[target..].to_owned());
            let mut target = target;
            if !copy {
                d.delete_selection()?;
                let at = d.caret;
                let near = |c: Option<char>| c.is_none_or(|c| c == ' ' || c == '\n');
                let (before, after) = d.text().split_at(at);
                // The space after the sign of a heading or of an item is not between words.
                let line = before[before.rfind('\n').map_or(0, |i| i + 1)..].trim();
                let signs = line.trim_start_matches(['=', '-', '+', '/']);
                let sign = signs.trim_start_matches(|c: char| c.is_ascii_digit());
                let first = sign.is_empty() || sign == "." && signs != sign;
                let space = if !words {
                    None
                } else if after.starts_with(' ') && near(before.chars().next_back()) {
                    Some(at..at + 1)
                } else if before.ends_with(' ') && near(after.chars().next()) && !first {
                    Some(at - 1..at)
                } else {
                    None
                };
                if let Some(space) = space {
                    let start = space.start;
                    d.commit(vec![Edit::new(space, "")], Some(start), false)?;
                }
                // Where it goes must be as it was.
                target = match target < range.start {
                    true if d.text().starts_with(&head) => target,
                    false if d.text().ends_with(&tail) => d.text().len() - tail.len(),
                    _ => return Err(Refusal::Invalid),
                };
            }
            d.set_caret(target, false);
            // A format left empty goes away with the caret.
            let target = d.caret;
            let mut copied = copied.clone();
            let (before, after) = d.text().split_at(target);
            let ends = wordy(after.chars().next());
            if words && wordy(before.chars().next_back()) {
                copied.typst.insert(0, ' ');
                copied.plain.insert(0, ' ');
            }
            if words && ends {
                copied.typst.push(' ');
                copied.plain.push(' ');
            }
            d.paste(&copied)
        })
    }
}
