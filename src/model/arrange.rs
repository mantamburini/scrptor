//! Paragraphs, items and rows put in order, and paragraphs made one.

use std::cmp::Ordering;
use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::{
    Block, Document, Edit, ListKind, Outcome, Refusal, after, ancestor_call, is_inline, shift,
};
use crate::search;
use crate::syntax::is_block_call;
use crate::tables;

/// What decides the place of some words.
struct Key {
    number: Option<f64>,
    pieces: Vec<Piece>,
}

/// Words, or a number among them: `Chapter 9` goes before `Chapter 10`.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Piece {
    Number(u128),
    Words(String),
}

impl Key {
    /// Capitals, accents and the signs at the start do not count.
    fn new(words: &str) -> Self {
        let plain: String = words
            .nfd()
            .filter(|c| !is_combining_mark(*c))
            .flat_map(char::to_lowercase)
            .collect();
        let mut pieces: Vec<Piece> = Vec::new();
        for c in plain
            .trim_start_matches(|c: char| !c.is_alphanumeric())
            .chars()
        {
            match (c.to_digit(10), pieces.last_mut()) {
                (Some(digit), Some(Piece::Number(n))) => {
                    *n = n.saturating_mul(10).saturating_add(digit.into());
                }
                (Some(digit), _) => pieces.push(Piece::Number(digit.into())),
                (None, Some(Piece::Words(words))) => words.push(c),
                (None, _) => pieces.push(Piece::Words(c.into())),
            }
        }
        Self {
            number: number(words),
            pieces,
        }
    }

    fn compare(&self, other: &Self) -> Ordering {
        match (self.number, other.number) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            _ => self.pieces.cmp(&other.pieces),
        }
    }
}

/// The value of an amount, with its unit or without: `1.250,50 €`. A single sign with three
/// digits after it divides the thousands.
fn number(words: &str) -> Option<f64> {
    let sign = |c: char| c.is_whitespace() || "€$£%+'’".contains(c);
    let digits: String = words
        .replace('−', "-")
        .chars()
        .filter(|c| !sign(*c))
        .collect();
    let last = digits.rfind(['.', ',']);
    let decimal = last.filter(|i| {
        let once = digits.matches(&digits[*i..=*i]).count() == 1;
        let both = digits.contains('.') && digits.contains(',');
        once && (both || digits.len() - i != 4)
    });
    let plain: String = digits
        .char_indices()
        .filter_map(|(i, c)| match c {
            '.' | ',' if Some(i) == decimal => Some('.'),
            '.' | ',' => None,
            c => Some(c),
        })
        .collect();
    let first = plain.trim_start_matches('-').chars().next()?;
    let known = plain
        .chars()
        .all(|c| c.is_ascii_digit() || ".-".contains(c));
    plain
        .parse()
        .ok()
        .filter(|_| known && first.is_ascii_digit())
}

/// The places in order; those with nothing in them are the last.
fn sorted(words: &[String], down: bool) -> Vec<usize> {
    let keys: Vec<_> = words.iter().map(|w| Key::new(w)).collect();
    let mut order: Vec<_> = (0..keys.len()).collect();
    order.sort_by(|a, b| {
        let empty = |i: &usize| words[*i].trim().is_empty();
        let by_words = keys[*a].compare(&keys[*b]);
        let by_words = if down { by_words.reverse() } else { by_words };
        empty(a).cmp(&empty(b)).then(by_words)
    });
    order
}

impl Document {
    /// Puts in alphabetical order, or from the last with `down`, the selected paragraphs
    /// or items, the list of the caret, or the rows of its table by the column it is in.
    pub fn sort(&mut self, down: bool) -> Outcome {
        self.in_order(|d| d.sort_chosen(down))
    }

    fn sort_chosen(&mut self, down: bool) -> Outcome {
        if self.in_table() && self.list_kind().is_none() {
            return self.sort_rows(down);
        }
        let root = LinkedNode::new(self.source.root());
        let chosen = self.chosen(&root).ok_or(Refusal::Nothing)?;
        let kind = |b: &Block| {
            let node = chosen.markup.children().find(|c| c.offset() == b.start);
            node.map(|n| n.kind())
                .filter(|k| ListKind::of(*k).is_some() || *k == SyntaxKind::TermItem)
        };
        let all = &chosen.all;
        let (mut first, mut last) = (chosen.first, chosen.last);
        if first == last {
            // All the list.
            let same = kind(&all[first]).ok_or(Refusal::Nothing)?;
            while first > 0 && kind(&all[first - 1]) == Some(same) {
                first -= 1;
            }
            while last + 1 < all.len() && kind(&all[last + 1]) == Some(same) {
                last += 1;
            }
        }
        let blocks = &all[first..=last];
        let other = |b: &Block| {
            let call = after(&root, b.start + 1).and_then(|l| ancestor_call(&l, b.start + 1));
            kind(b) != kind(&blocks[0])
                || b.marked && kind(b).is_none()
                || self.stands_alone(&root, b)
                || call.is_some_and(|c| is_block_call(&c))
        };
        if blocks.iter().any(other) {
            return Err(Refusal::Code);
        }
        // The signs stay: the numbers of a list are in order already.
        let places: Vec<_> = blocks.iter().map(|b| b.body.min(b.end)..b.end).collect();
        let order = sorted(&self.words_in(&places), down);
        let edits = self.reordered(&places, &order)?;
        let new = |place: &Range<usize>| {
            let i = places.iter().position(|p| p == place).unwrap_or(0);
            shift(place.start, &edits[..i])
        };
        let ends = match self.selection() {
            Some(_) => {
                let end = &places[places.len() - 1];
                (
                    new(end) + places[order[order.len() - 1]].len(),
                    new(&places[0]),
                )
            }
            // The caret stays in its words.
            None => {
                let at = chosen.first - first;
                let within = self.caret.clamp(places[at].start, places[at].end);
                let to = order.iter().position(|i| *i == at).unwrap_or(at);
                let caret = new(&places[to]) + within - places[at].start;
                (caret, caret)
            }
        };
        self.commit_at(edits, Some(ends), false)
    }

    /// The rows under the header, by the words of a column.
    fn sort_rows(&mut self, down: bool) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let start = self.selection().map_or(self.caret, |s| s.start);
        let (table, cell) = tables::at(&root, start).ok_or(Refusal::Code)?;
        let rows = table.plain_rows().ok_or(Refusal::Merged)?;
        let column = table.cells[cell].column;
        let place = |i: usize| table.cells[i].range.clone();
        let by: Vec<_> = rows.iter().map(|row| place(row[column])).collect();
        let order = sorted(&self.words_in(&by), down);
        let mut places = Vec::new();
        let mut from = Vec::new();
        for (row, new) in rows.iter().zip(&order) {
            places.extend(row.iter().map(|i| place(*i)));
            from.extend((0..row.len()).map(|c| new * row.len() + c));
        }
        let edits = self.reordered(&places, &from)?;
        // The caret stays in its row.
        let at = places.iter().position(|p| *p == place(cell));
        let to = at.and_then(|at| from.iter().position(|i| *i == at));
        let caret = match (at, to) {
            (Some(at), Some(to)) => {
                let within = start.clamp(places[at].start, places[at].end) - places[at].start;
                shift(places[to].start, &edits[..to]) + within
            }
            _ => shift(start, &edits),
        };
        self.commit(edits, Some(caret), false)
    }

    /// The edits that put in each place what is in another.
    fn reordered(&self, places: &[Range<usize>], order: &[usize]) -> Result<Vec<Edit>, Refusal> {
        if order.iter().enumerate().all(|(i, from)| i == *from) {
            return Err(Refusal::Nothing);
        }
        let new = |from: &usize| &self.text()[places[*from].clone()];
        let edits = places.iter().zip(order);
        Ok(edits
            .map(|(place, from)| Edit::new(place.clone(), new(from)))
            .collect())
    }

    /// What is read in some places.
    fn words_in(&self, places: &[Range<usize>]) -> Vec<String> {
        let mut glyphs = Vec::new();
        search::collect(&LinkedNode::new(self.source.root()), true, &mut glyphs);
        let within = |place: &Range<usize>| {
            glyphs
                .iter()
                .filter_map(|glyph| match glyph {
                    Some((c, at)) if place.start <= at.start && at.end <= place.end => Some(*c),
                    _ => None,
                })
                .collect()
        };
        places.iter().map(within).collect()
    }

    /// Makes one paragraph of the selected ones, and of the lines in them: a text copied
    /// from a PDF has one for each line. A word divided at the end of a line is whole again.
    pub fn join_paragraphs(&mut self) -> Outcome {
        self.selection().ok_or(Refusal::Nothing)?;
        self.without_justified(true, Self::join_chosen)
    }

    fn join_chosen(&mut self) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let chosen = self.chosen(&root).ok_or(Refusal::Nothing)?;
        let blocks = &chosen.all[chosen.first..=chosen.last];
        if !blocks.iter().all(|b| is_inline(&root, b, false)) {
            return Err(Refusal::Code);
        }
        let text = self.text();
        let mut edits: Vec<Edit> = Vec::new();
        let mut join = |gap: Range<usize>| {
            let head = text[..gap.start].trim_end();
            let words = head.strip_suffix(['-', '\u{2010}']);
            let divided = words.is_some_and(|w| w.ends_with(char::is_alphabetic))
                && text[gap.end..].starts_with(char::is_lowercase);
            edits.push(match divided {
                true => Edit::new(words.map_or(0, str::len)..gap.end, ""),
                false => Edit::new(head.len()..gap.end, " "),
            });
        };
        let range = chosen.range();
        let spaces = |at: usize| at + text[at..].len() - text[at..].trim_start().len();
        for (i, block) in blocks.iter().enumerate() {
            let breaks = chosen
                .markup
                .children()
                .filter(|c| c.kind() == SyntaxKind::Linebreak)
                .filter(|c| block.start <= c.offset() && spaces(c.range().end) < block.end);
            breaks.for_each(|c| join(c.offset()..spaces(c.range().end)));
            if let Some(next) = blocks.get(i + 1) {
                // A comment or a rule in between stays where it is.
                if !text[block.end..next.start].trim().is_empty() {
                    return Err(Refusal::Code);
                }
                join(block.end..next.start);
            }
        }
        if edits.is_empty() {
            return Err(Refusal::Nothing);
        }
        let ends = (shift(range.end, &edits), range.start);
        self.commit_at(edits, Some(ends), false)
    }
}
