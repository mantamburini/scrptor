//! Commands on whole sections: a heading with all that is under it.

use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind};

use super::{Document, Edit, Outcome, Refusal};

/// A heading of the document, with the sections inside of it.
struct Section {
    /// From the heading to the next section, or to the end.
    range: Range<usize>,
    level: usize,
    /// The sign of the heading.
    sign: Range<usize>,
}

impl Document {
    fn sections(&self) -> Vec<Section> {
        let root = LinkedNode::new(self.source.root());
        let mut found: Vec<Section> = root
            .children()
            .filter(|c| c.kind() == SyntaxKind::Heading)
            .filter_map(|heading| {
                let sign = heading.children().next()?.range();
                Some(Section {
                    range: heading.offset()..self.text().len(),
                    level: sign.len(),
                    sign,
                })
            })
            .collect();
        for i in 0..found.len() {
            let next = found[i + 1..].iter().find(|s| s.level <= found[i].level);
            if let Some(next) = next.map(|s| s.range.start) {
                found[i].range.end = next;
            }
        }
        found
    }

    /// Moves the section with the caret over the one above or below, in the same chapter.
    pub fn move_section(&mut self, down: bool) -> Outcome {
        let all = self.sections();
        let i = self.section_at(&all, self.caret).ok_or(Refusal::Nothing)?;
        let own = &all[i];
        let beside = |s: &&Section| s.level <= own.level;
        let before = if down {
            let next = all[i + 1..].iter().find(beside);
            let next = next.filter(|s| s.level == own.level);
            let end = next.ok_or(Refusal::Nothing)?.range.end;
            (end < self.text().len()).then_some(end)
        } else {
            let previous = all[..i].iter().rev().find(beside);
            let previous = previous.filter(|s| s.level == own.level);
            Some(previous.ok_or(Refusal::Nothing)?.range.start)
        };
        self.place_section(&own.range, before)
    }

    /// Moves the section of the heading at `from` before that of the one at `before`, or
    /// to the end.
    pub fn carry_section(&mut self, from: usize, before: Option<usize>) -> Outcome {
        let all = self.sections();
        let place = |pos: usize| self.section_at(&all, pos).ok_or(Refusal::Nothing);
        let own = place(from)?;
        let before = before.map(place).transpose()?;
        self.place_section(&all[own].range, before.map(|i| all[i].range.start))
    }

    fn place_section(&mut self, range: &Range<usize>, before: Option<usize>) -> Outcome {
        let text = self.text();
        let to = before.unwrap_or(text.len());
        if range.start <= to && to <= range.end {
            return Err(Refusal::Nothing);
        }
        let section = text[range.clone()].trim_end();
        // The place in the section stays the same.
        let inside = |pos: usize| pos.clamp(range.start, range.start + section.len()) - range.start;
        let (caret, anchor) = (inside(self.caret), inside(self.anchor));
        let last = range.end == text.len();
        // The last one leaves the end of the file as it was.
        let gone = match last {
            true => text[..range.start].trim_end().len()..range.start + section.len(),
            false => range.clone(),
        };
        let (at, new, start) = match before {
            Some(to) => (to, format!("{section}\n\n"), to),
            None => {
                let end = text.trim_end().len();
                (end, format!("\n\n{section}"), end + 2)
            }
        };
        let start = if at > range.start {
            start - gone.len()
        } else {
            start
        };
        let mut edits = vec![Edit::new(gone, ""), Edit::new(at..at, new)];
        edits.sort_by_key(|e| e.range.start);
        self.commit_at(edits, Some((start + caret, start + anchor)), false)
    }

    /// Makes the headings of the section with the caret one level deeper, or back.
    pub fn shift_section(&mut self, deeper: bool) -> Outcome {
        let all = self.sections();
        let i = self.section_at(&all, self.caret).ok_or(Refusal::Nothing)?;
        if !deeper && all[i].level == 1 {
            return Err(Refusal::Nothing);
        }
        let end = all[i].range.end;
        let edits: Vec<_> = all[i..]
            .iter()
            .take_while(|s| s.range.start < end)
            .map(|s| {
                let level = if deeper { s.level + 1 } else { s.level - 1 };
                Edit::new(s.sign.clone(), "=".repeat(level))
            })
            .collect();
        let ends = [self.caret, self.anchor].map(|pos| super::shift(pos, &edits));
        self.commit_at(edits, Some((ends[0], ends[1])), false)
    }

    /// The innermost section with a place.
    fn section_at(&self, all: &[Section], pos: usize) -> Option<usize> {
        all.iter()
            .rposition(|s| s.range.contains(&pos) || pos == s.range.end && pos == self.text().len())
    }
}
