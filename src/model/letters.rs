//! Commands on the letters: capitals, and signs that are not on the keyboard.

use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind};

use super::{
    Document, Edit, Outcome, PLACEHOLDER, Refusal, after, empty_line, in_code, text_leaves,
};

/// How the letters of the selection are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Case {
    Lower,
    /// The first letter of every word.
    Title,
    Upper,
}

impl Case {
    fn of(words: &str) -> Self {
        let letters = || words.chars().filter(|c| c.is_alphabetic());
        if letters().all(char::is_lowercase) {
            Self::Lower
        } else if !letters().any(char::is_lowercase) {
            Self::Upper
        } else {
            Self::Title
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Lower => Self::Title,
            Self::Title => Self::Upper,
            Self::Upper => Self::Lower,
        }
    }

    /// The words written so; `inside` tells whether the letter before is of the same word.
    fn write(self, words: &str, inside: &mut bool) -> String {
        let mut out = String::new();
        for c in words.chars() {
            match self {
                Self::Upper => out.extend(c.to_uppercase()),
                Self::Title if !*inside => out.extend(c.to_uppercase()),
                Self::Title | Self::Lower => out.extend(c.to_lowercase()),
            }
            *inside = c.is_alphanumeric() || *inside && matches!(c, '\'' | '’');
        }
        out
    }
}

impl Document {
    /// Goes from small letters to a capital for each word, then to all capitals, then back.
    pub fn change_case(&mut self) -> Outcome {
        let range = self.selection().or_else(|| self.word_at(self.caret));
        let mut range = range.ok_or(Refusal::Nothing)?;
        let selected = self.selected_ranges();
        if let ([first, .., last], true) = (&selected[..], self.area().is_some()) {
            range = first.start..last.end;
        }
        let within = |r: &Range<usize>| {
            selected.len() < 2
                || selected
                    .iter()
                    .any(|s| s.start <= r.start && r.end <= s.end)
        };
        let root = LinkedNode::new(self.source.root());
        let kind = |at: usize| after(&root, at).map(|l| l.kind());
        // Not the addresses.
        let parts: Vec<_> = text_leaves(&root, &range)
            .into_iter()
            .filter(|r| kind(r.start) != Some(SyntaxKind::Link) && within(r))
            .map(|r| (r.start.max(range.start)..r.end.min(range.end), r.start))
            .collect();
        let words: String = parts.iter().map(|(r, _)| &self.text()[r.clone()]).collect();
        if !words.chars().any(char::is_alphabetic) {
            return Err(if parts.is_empty() {
                Refusal::Code
            } else {
                Refusal::Nothing
            });
        }
        let case = Case::of(&words).next();
        let mut inside = false;
        let mut end = range.start;
        let mut edits = Vec::new();
        for (part, start) in parts {
            // A format or a sign can be in the middle of a word, a space cannot.
            inside &= !self.text()[end..part.start].contains([' ', '\n']);
            end = part.end;
            let old = &self.text()[part.clone()];
            if kind(start) == Some(SyntaxKind::Text) {
                let new = case.write(old, &mut inside);
                if new != old {
                    edits.push(Edit::new(part, new));
                }
            } else {
                inside &= old == "'";
            }
        }
        if edits.is_empty() {
            return Err(Refusal::Nothing);
        }
        // The same words stay selected, to go on to the next way.
        let moved = |pos: usize| {
            let before = edits.iter().filter(|e| e.range.end <= pos);
            before.fold(pos, |at, e| at + e.text.len() - e.range.len())
        };
        let places = (moved(self.caret), moved(self.anchor));
        self.commit_at(edits, Some(places), false)
    }

    /// A space where the line is never broken.
    pub fn hard_space(&mut self) -> Outcome {
        if let Some(result) = self.raw_insert(&PLACEHOLDER.to_string(), false) {
            return result;
        }
        self.as_one_step(|d| {
            if d.selection().is_some() {
                d.delete_selected(true)?;
            }
            d.pass_marker();
            let root = LinkedNode::new(d.source.root());
            let pos = d.caret;
            if in_code(&root, pos) {
                return Err(Refusal::Code);
            }
            if empty_line(&root, pos).is_some() || d.is_after_block_or_rule() {
                return Err(Refusal::Nothing);
            }
            d.commit(vec![Edit::new(pos..pos, "~")], Some(pos + 1), false)
        })
    }

    /// Makes a line across the page of a paragraph of three hyphens, when it ends.
    pub(super) fn start_rule(&mut self) -> Option<Outcome> {
        if self.selection().is_some() || !self.text()[..self.caret].ends_with("--") {
            return None;
        }
        let root = LinkedNode::new(self.source.root());
        let markup = self.enclosing_markup(&root);
        let block = super::blocks(self.text(), &markup, &(self.caret..self.caret));
        let block = block.first().filter(|b| !b.marked)?;
        let words = self.text()[block.start..block.end].trim_end();
        if words.replace('\\', "") != "---" {
            return None;
        }
        let range = block.start..block.start + words.len();
        Some(self.as_one_step(|d| {
            let start = range.start;
            d.commit(vec![Edit::new(range, "")], Some(start), false)?;
            d.insert_rule()
        }))
    }

    /// Adds a line as wide as the text.
    pub fn insert_rule(&mut self) -> Outcome {
        self.insert_block("#line(length: 100%)")
    }
}
