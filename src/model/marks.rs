//! Formatted words that come in others with a format of their own.

use std::ops::Range;

use typst::syntax::{LinkedNode, Source, SyntaxKind};

use super::raw::leaves;
use super::{
    Document, Edit, Look, Looks, Outcome, Refusal, blocks, close_call, keep_marks, text_leaves,
};
use crate::syntax::{Style, Wrapper, after, before, is_textual, styles_at, wrapper, wrappers_at};

/// Whether two formats of two texts are the same.
fn alike(a: (&str, &Wrapper), b: (&str, &Wrapper)) -> bool {
    let open = |(text, w): (&str, &Wrapper)| text[w.outer.start..w.inner.start].to_owned();
    a.1.style == b.1.style && (a.1.style.is_some() || open(a) == open(b))
}

/// Pastes `code`, one line, at `pos`, which is in a format that some of its words have:
/// they join those around, and the others stay without it. The edit, and where the pasted
/// words end; none if there is nothing special to do.
pub(super) fn paste(
    text: &str,
    root: &LinkedNode,
    mut pos: usize,
    code: &str,
    is_format: &dyn Fn(&Wrapper) -> bool,
) -> Option<(Edit, usize)> {
    let start = pos;
    let source = Source::detached(code);
    let fragment = LinkedNode::new(source.root());
    let parts: Vec<_> = fragment.children().filter_map(|c| wrapper(&c)).collect();
    for w in wrappers_at(root, pos).iter().filter(|w| is_format(w)) {
        let same = |p: &&Wrapper| alike((text, w), (code, p));
        if !parts.iter().any(|p| same(&p)) {
            // Out of it, if nothing of it is on the other side.
            if pos == w.inner.end {
                pos = w.outer.end;
            } else if pos == w.inner.start {
                pos = w.outer.start;
            } else {
                return None;
            }
            continue;
        }
        let (mut left, mut right) = (
            text[w.inner.start..pos].to_owned(),
            text[pos..w.inner.end].to_owned(),
        );
        let first = parts.first().filter(same).filter(|p| p.outer.start == 0);
        let last = parts.last().filter(same);
        let last = last.filter(|p| p.outer.end == code.len());
        let mut middle = 0..code.len();
        if let Some(p) = first {
            left += &code[p.inner.clone()];
            middle.start = p.outer.end;
        }
        if first.is_some() && middle.start == code.len() {
            let words = &code[parts[0].inner.clone()];
            return Some((Edit::new(pos..pos, words), pos + words.len()));
        }
        let mut pasted = 0;
        if let Some(p) = last {
            right.insert_str(0, &code[p.inner.clone()]);
            pasted = p.inner.len();
            middle.end = p.outer.start;
        }
        let previous = text[..w.outer.start].chars().next_back();
        let rest = &text[w.outer.end..];
        let mut new = format(text, w, &left, previous, &code[middle.clone()]);
        let next = if right.trim().is_empty() {
            rest
        } else {
            &right
        };
        let mut middle = keep_marks(
            &code[middle],
            new.chars().next_back().or(previous),
            next.chars().next(),
        );
        if middle.ends_with(']') {
            // What follows must not look like a part of the code.
            middle += &close_call(next, 0)[1..];
        }
        new += &middle;
        let last = format(text, w, &right, new.chars().next_back(), rest);
        let opened = last.rfind(&*right).filter(|_| pasted > 0).unwrap_or(0);
        let caret = w.outer.start + new.len() + opened + pasted;
        new += &last;
        return Some((Edit::new(w.outer.clone(), new), caret));
    }
    // Next to one, outside of it.
    let pos = start;
    for w in [after(root, pos + 1), before(root, pos)]
        .into_iter()
        .flatten()
        .filter_map(|leaf| {
            std::iter::successors(Some(leaf), |n| n.parent().cloned()).find_map(|n| wrapper(&n))
        })
        .filter(|w| is_format(w))
    {
        let (part, inside) = match pos {
            _ if pos == w.outer.start => (
                parts.last().filter(|p| p.outer.end == code.len()),
                w.inner.start,
            ),
            _ if pos == w.outer.end => (parts.first().filter(|p| p.outer.start == 0), w.inner.end),
            _ => continue,
        };
        if part.is_some_and(|p| alike((text, &w), (code, p))) {
            return paste(text, root, inside, code, is_format);
        }
    }
    None
}

/// Words with the format of `w`, between a character and what follows.
fn format(text: &str, w: &Wrapper, words: &str, before: Option<char>, next: &str) -> String {
    if words.trim().is_empty() {
        return words.to_owned();
    }
    let open = &text[w.outer.start..w.inner.start];
    let wordy = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    // A mark between two letters is not one.
    let glued = wordy(before) && wordy(words.chars().next())
        || wordy(next.chars().next()) && wordy(words.chars().next_back());
    match w.style {
        Some(style) if glued && !open.starts_with('#') => {
            format!("#{}[{words}{}", style.function(), close_call(next, 0))
        }
        _ if open.starts_with('#') => format!("{open}{words}{}", close_call(next, 0)),
        _ => format!("{open}{words}{}", &text[w.inner.end..w.outer.end]),
    }
}

impl Document {
    /// What the signs just typed mean, as in the editors of Markdown: a heading, a list,
    /// a quote, code, or the format of the words between them. Undo leaves the signs.
    pub fn read_signs(&mut self, typed: &str) {
        let _ = match typed {
            " " => self.start_block(),
            "`" => self.close_raw(),
            "*" | "_" | "~" | "=" => self.close_marks(typed.chars().next().unwrap_or_default()),
            _ => Ok(()),
        };
    }

    /// `*bold*`, `_italic_`, `**bold**`, `~~strike~~` and `==highlight==`, when the last
    /// sign has been typed.
    fn close_marks(&mut self, sign: char) -> Outcome {
        let end = self.caret;
        let root = LinkedNode::new(self.source.root());
        let markup = self.enclosing_markup(&root);
        let block = blocks(self.text(), &markup, &(end..end));
        let start = block.first().ok_or(Refusal::Nothing)?.body.min(end);
        let mut signs: Vec<(char, Range<usize>)> = Vec::new();
        for leaf in leaves(&markup, &(start..end)) {
            let range = leaf.range();
            match leaf.kind() {
                SyntaxKind::Escape => {
                    let c = leaf.leaf_text().chars().nth(1).unwrap_or_default();
                    signs.push((c, range));
                }
                SyntaxKind::Space => signs.push((' ', range)),
                _ if is_textual(&leaf) => {
                    let text = &self.text()[range.start..range.end.min(end)];
                    let chars = text.char_indices();
                    signs.extend(chars.map(|(i, c)| {
                        let at = range.start + i;
                        (c, at..at + c.len_utf8())
                    }));
                }
                // Only words: what else there is could be in the way.
                _ => signs.clear(),
            }
        }
        let run = |to: usize| {
            let signs = signs[..to].iter().rev();
            signs.take_while(|(c, _)| *c == sign).count()
        };
        let size = run(signs.len());
        let style = match (sign, size) {
            ('*', 1 | 2) | ('_', 2) => Style::Bold,
            ('_', 1) => Style::Italic,
            ('~', 2) => Style::Strike,
            ('=', 2) => Style::Highlight,
            _ => return Err(Refusal::Nothing),
        };
        let close = signs.len() - size;
        let open = signs[..close].iter().rposition(|(c, _)| *c == sign);
        let open = open.ok_or(Refusal::Nothing)? + 1;
        let words = &signs[open..close];
        let blank = |c: Option<&(char, Range<usize>)>| c.is_none_or(|(c, _)| c.is_whitespace());
        let wordy = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let before = open.checked_sub(size + 1).map(|i| signs[i].0);
        if run(open) != size
            || blank(words.first())
            || blank(words.last())
            || !words.iter().any(|(c, _)| c.is_alphanumeric())
            || wordy(before)
            || wordy(self.text()[end..].chars().next())
        {
            return Err(Refusal::Nothing);
        }
        let (first, last) = (signs[open - size].1.start, signs[open - 1].1.end);
        let from = signs[close].1.start;
        let (left, right) = match style.mark() {
            Some(mark) => (mark.to_owned(), mark),
            None => (
                format!("#{}[", style.function()),
                close_call(self.text(), end),
            ),
        };
        let caret = end - (last - first) - (end - from) + left.len() + right.len();
        let edits = vec![Edit::new(first..last, left), Edit::new(from..end, right)];
        self.commit(edits, Some(caret), false)?;
        // What follows does not have the format.
        (self.caret, self.anchor) = (caret, caret);
        Ok(())
    }
}

/// How some words look, to give the same look to others.
#[derive(Debug, Clone, PartialEq)]
pub struct Format {
    styles: Vec<Style>,
    looks: Looks,
}

impl Document {
    /// The format of the first selected letter, or of the one before the caret.
    pub fn format(&self) -> Format {
        let root = LinkedNode::new(self.source.root());
        let at = self.selection().map_or(self.caret, |range| {
            let leaves = text_leaves(&root, &range);
            leaves
                .first()
                .map_or(range.start, |l| l.start.max(range.start) + 1)
        });
        let styles = styles_at(&root, at);
        Format {
            styles: Style::ALL
                .into_iter()
                .filter(|s| styles.contains(s))
                .collect(),
            looks: self.looks(),
        }
    }

    /// Gives a format to the selection or to the word, in place of its own.
    pub fn set_format(&mut self, format: &Format) -> Outcome {
        if let Some(outcome) = self.on_cells(|_| false, |d| d.set_format(format)) {
            return outcome;
        }
        if self.selection().is_none() {
            let word = self.word_at(self.caret).ok_or(Refusal::Nothing)?;
            (self.anchor, self.caret) = (word.start, word.end);
        }
        let before = self.text().to_owned();
        self.as_one_step(|d| {
            let set = |outcome: Outcome| match outcome {
                Ok(()) | Err(Refusal::Nothing) => Ok(()),
                other => other,
            };
            set(d.clear_styles())?;
            for style in &format.styles {
                if !d.has_style(*style) {
                    set(d.toggle(*style))?;
                }
            }
            let looks = format.looks.clone();
            if looks.font.is_some() {
                set(d.set_look(&Look::Font(looks.font)))?;
            }
            if looks.size.is_some() {
                set(d.set_look(&Look::Size(looks.size)))?;
            }
            if looks.color.is_some() {
                set(d.set_look(&Look::Color(looks.color)))?;
            }
            match d.text() == before {
                true => Err(Refusal::Nothing),
                false => Ok(()),
            }
        })
    }
}
