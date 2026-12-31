//! Raw text, which Typst shows as it is: code in the words, or lines of code in a block.
//! It is written on the page like the rest, but its rules are its own: spaces count, no
//! sign is special and there are no formats.

use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind};
use unicode_segmentation::UnicodeSegmentation;

use crate::syntax::is_raw_text;

use super::{
    Copied, Document, Edit, Outcome, Refusal, after, before, blocks, empty_line, escape_all,
    in_code, is_textual,
};

/// A piece of raw text.
#[derive(Debug, Clone)]
pub(super) struct Raw {
    pub outer: Range<usize>,
    /// The code alone, without the lines of the signs around it.
    pub inner: Range<usize>,
    /// Without the spaces that only follow those of the file.
    lines: Vec<Range<usize>>,
    /// How many backticks are on each side.
    fence: usize,
    /// On lines of its own.
    pub block: bool,
    /// What a new line starts with.
    indent: String,
}

fn read(node: &LinkedNode) -> Option<Raw> {
    let outer = node.range();
    // Raw text given to a function is code.
    if !is_raw_text(node) {
        return None;
    }
    let first = node.children().next()?;
    let fence = first.len();
    let end = node.children().next_back()?;
    let mut lines: Vec<_> = node
        .children()
        .filter(|c| c.kind() == SyntaxKind::Text)
        .map(|c| c.range())
        .collect();
    if fence < 3 && lines.is_empty() {
        lines.push(first.range().end..end.offset());
    }
    let inner = lines.first()?.start..lines.last()?.end;
    let trimmed = |c: &LinkedNode| c.kind() == SyntaxKind::RawTrimmed;
    let block = fence >= 3
        && node
            .children()
            .find(trimmed)
            .is_some_and(|c| c.leaf_text().contains('\n'));
    let mut spaces: Vec<_> = node
        .children()
        .filter(trimmed)
        .filter_map(|c| c.leaf_text().rsplit_once('\n').map(|(_, s)| s.to_owned()))
        .collect();
    let last = spaces.pop().unwrap_or_default();
    let written = lines.iter().any(|l| !l.is_empty());
    let indent = match written {
        true => spaces.into_iter().max_by_key(String::len).unwrap_or(last),
        false => last,
    };
    Some(Raw {
        outer,
        inner,
        lines,
        fence,
        block,
        indent,
    })
}

pub(super) fn is_block(node: &LinkedNode) -> bool {
    read(node).is_some_and(|raw| raw.block)
}

/// The raw text with `pos` in it, or at one of its ends.
pub(super) fn raw_at(root: &LinkedNode, pos: usize) -> Option<Raw> {
    [before(root, pos), after(root, pos)]
        .into_iter()
        .flatten()
        .filter_map(|leaf| leaf.parent().cloned())
        .filter(|node| node.kind() == SyntaxKind::Raw)
        .filter_map(|node| read(&node))
        .find(|raw| raw.outer.start <= pos && pos <= raw.outer.end)
}

/// The raw text whose code has `pos` in it.
pub(super) fn raw_around(root: &LinkedNode, pos: usize) -> Option<Raw> {
    raw_at(root, pos).filter(|raw| raw.inner.start <= pos && pos <= raw.inner.end)
}

/// Where the first text is, if it is this.
pub(super) fn first_place(node: &LinkedNode) -> Option<usize> {
    let raw = read(node)?;
    let inside = raw.block || raw.inner.is_empty();
    Some(if inside {
        raw.inner.start
    } else {
        raw.outer.start
    })
}

/// The empty lines of the blocks: they need something to have a place on the page.
pub(super) fn empty_lines(node: &LinkedNode, found: &mut Vec<usize>) {
    if node.kind() == SyntaxKind::Raw {
        let raw = read(node).filter(|raw| raw.block);
        let Some(raw) = raw else { return };
        for line in &raw.lines {
            if line.is_empty() {
                // With fewer spaces than the others, it would move all of them.
                let node = node.children().find(|c| c.range().end == line.start);
                let before = node.map_or(0, |c| {
                    c.leaf_text().rsplit_once('\n').map_or(0, |(_, s)| s.len())
                });
                let more = raw.indent.len().saturating_sub(before);
                found.extend(std::iter::repeat_n(line.start, more + 1));
            }
        }
        return;
    }
    for child in node.children() {
        empty_lines(&child, found);
    }
}

impl Raw {
    /// Its place for the caret closest to `pos`: never in the spaces before the lines.
    fn place(&self, pos: usize) -> usize {
        let line = self.lines.iter().find(|l| pos <= l.end);
        line.map_or(self.inner.end, |l| pos.max(l.start))
    }

    fn line(&self, pos: usize) -> usize {
        let at = self.lines.iter().position(|l| pos <= l.end);
        at.unwrap_or(self.lines.len() - 1)
    }

    /// The next place, if it is still in it.
    pub fn step(&self, text: &str, pos: usize, forward: bool) -> Option<usize> {
        let n = self.line(pos);
        let line = &self.lines[n];
        if forward {
            if pos < line.end {
                let next = text[pos.max(line.start)..line.end].graphemes(true).next();
                return Some(pos.max(line.start) + next.map_or(0, str::len));
            }
            return self.lines.get(n + 1).map(|l| l.start);
        }
        if pos > line.start {
            let last = text[line.start..pos].graphemes(true).next_back();
            return Some(pos - last.map_or(0, str::len));
        }
        n.checked_sub(1).map(|n| self.lines[n].end)
    }
}

impl Document {
    pub(super) fn has_raw(&self) -> bool {
        self.text().contains('`')
    }

    pub(super) fn raw(&self) -> Option<Raw> {
        if !self.has_raw() {
            return None;
        }
        raw_around(&LinkedNode::new(self.source.root()), self.caret)
    }

    /// Whether the caret is in raw text, and if that is a block.
    pub fn in_raw(&self) -> Option<bool> {
        self.raw().map(|raw| raw.block)
    }

    /// A selection is all in the same raw text, or has all of it.
    pub(super) fn with_whole_raw(&self, range: Range<usize>) -> Range<usize> {
        if !self.has_raw() {
            return range;
        }
        let root = LinkedNode::new(self.source.root());
        let first = raw_around(&root, range.start);
        let last = raw_around(&root, range.end);
        if let (Some(a), Some(b)) = (&first, &last)
            && a.outer == b.outer
        {
            return range;
        }
        // From its edge to one of its letters, only those letters.
        if let (None, Some(b)) = (&first, &last)
            && !b.block
            && range.start == b.outer.start
            && (b.inner.start + 1..b.inner.end).contains(&range.end)
        {
            return b.inner.start..range.end;
        }
        let start = match first {
            Some(raw) if range.start == raw.inner.end => raw.outer.end,
            Some(raw) => raw.outer.start,
            None => range.start,
        };
        let end = match last {
            Some(raw) if range.end == raw.inner.start && !raw.block => raw.outer.start,
            Some(raw) => raw.outer.end,
            None => range.end,
        };
        start..end.max(start)
    }

    /// The words of the line with the caret, in a block of code.
    pub(super) fn raw_line(&self) -> Option<Range<usize>> {
        let raw = self.raw().filter(|raw| raw.block)?;
        let place = self.caret.clamp(raw.inner.start, raw.inner.end);
        let (head, tail) = (&self.text()[..place], &self.text()[place..raw.inner.end]);
        let start = head.rfind('\n').map_or(0, |i| i + 1).max(raw.inner.start);
        let end = place + tail.find('\n').unwrap_or(tail.len());
        Some(start + raw.indent.len().min(end - start)..end)
    }

    /// The place for the caret, if `pos` is in raw text or at its edge.
    pub(super) fn raw_place(&self, root: &LinkedNode, pos: usize) -> Option<usize> {
        let raw = raw_at(root, pos)?;
        if raw.block {
            return (raw.outer.start..raw.outer.end)
                .contains(&pos)
                .then(|| raw.place(pos));
        }
        // What is typed before it is not a part of it; what is typed after it is, until
        // the caret leaves it.
        Some(if raw.inner.is_empty() {
            raw.inner.start
        } else if pos <= raw.inner.start {
            raw.outer.start
        } else {
            raw.place(pos)
        })
    }

    /// The raw text all around the caret, or that has all the selection.
    fn raw_target(&self) -> Option<(Raw, Range<usize>)> {
        let range = self.selection().unwrap_or(self.caret..self.caret);
        // With the selection made backwards the caret is at the edge.
        let raw = self.raw().or_else(|| {
            let root = LinkedNode::new(self.source.root());
            (self.has_raw() && !range.is_empty())
                .then(|| raw_around(&root, range.end))
                .flatten()
        })?;
        (raw.inner.start <= range.start && range.end <= raw.inner.end).then_some((raw, range))
    }

    /// Writes in raw text, in place of the selection. None if the caret is not there.
    pub(super) fn raw_insert(&mut self, typed: &str, typing: bool) -> Option<Outcome> {
        let (raw, range) = self.raw_target()?;
        let new: String = typed
            .replace("\r\n", "\n")
            .replace('\t', "  ")
            .chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .map(|c| if c == '\n' && !raw.block { ' ' } else { c })
            .collect();
        if new.is_empty() {
            return Some(Err(Refusal::Nothing));
        }
        let mut new = new.replace('\n', &format!("\n{}", raw.indent));
        // An empty line has no spaces in the file.
        let head = &self.text()[..range.start];
        let line = &head[head.rfind('\n').map_or(0, |i| i + 1)..];
        if raw.block && line.len() < raw.indent.len() && line.trim().is_empty() {
            new.insert_str(0, &raw.indent[line.len()..]);
        }
        let typing = typing && range.is_empty() && !typed.contains('\n');
        Some(self.raw_replace(&raw, range, &new, typing))
    }

    /// Changes a part of the code; the backticks around it are more than those in it.
    fn raw_replace(&mut self, raw: &Raw, range: Range<usize>, new: &str, typing: bool) -> Outcome {
        let text = self.text();
        let code = format!(
            "{}{new}{}",
            &text[raw.inner.start..range.start],
            &text[range.end..raw.inner.end]
        );
        let most = code
            .split(|c| c != '`')
            .map(str::len)
            .max()
            .unwrap_or_default();
        let short = raw.fence < 3;
        let open = &text[raw.outer.start + raw.fence..raw.inner.start];
        let close = &text[raw.inner.end..raw.outer.end - raw.fence];
        let caret = range.start - raw.inner.start + new.len();
        if !raw.block && !short && !code.is_empty() && code.trim().is_empty() {
            // Between three backticks, spaces alone would not be on the page.
            let edit = Edit::new(raw.outer.clone(), format!("`{code}`"));
            return self.commit(vec![edit], Some(raw.outer.start + 1 + caret), typing);
        }
        if short && most == 0 || !short && most < raw.fence && (raw.block || !code.ends_with('`')) {
            let caret = Some(raw.inner.start + caret);
            return self.commit(vec![Edit::new(range, new)], caret, typing);
        }
        let fence = "`".repeat((most + 1).max(3).max(raw.fence));
        let (open, close) = match raw.block {
            true => (open, close),
            false => (
                if short { " " } else { open },
                if code.ends_with('`') { " " } else { "" },
            ),
        };
        let whole = format!("{fence}{open}{code}{close}{fence}");
        let caret = raw.outer.start + fence.len() + open.len() + caret;
        self.commit(
            vec![Edit::new(raw.outer.clone(), whole)],
            Some(caret),
            typing,
        )
    }

    /// Enter in raw text: a new line, as far in as this one. After two empty lines at the
    /// end it leaves the block.
    pub(super) fn raw_enter(&mut self) -> Option<Outcome> {
        let Some((raw, range)) = self.raw_target() else {
            return self.start_raw_block();
        };
        if !raw.block {
            return Some(self.as_one_step(|d| {
                if !range.is_empty() {
                    d.raw_delete(false).unwrap_or(Ok(()))?;
                }
                let Some(raw) = d.raw() else {
                    return d.enter();
                };
                if d.caret < raw.inner.end && raw.fence < 3 {
                    let pos = d.caret;
                    return d.commit(vec![Edit::new(pos..pos, "`\n\n`")], Some(pos + 3), false);
                }
                (d.caret, d.anchor) = (raw.outer.end, raw.outer.end);
                d.enter()
            }));
        }
        let line = raw.lines[raw.line(range.start)].clone();
        let n = raw.line(range.start);
        // One empty line can be a part of the code, two are not.
        let blank = |n: usize| self.text()[raw.lines[n].clone()].trim().is_empty();
        if range.is_empty() && n > 1 && n + 1 == raw.lines.len() && blank(n) && blank(n - 1) {
            let from = raw.lines[n - 2].end;
            return Some(self.as_one_step(|d| {
                d.commit(vec![Edit::new(from..line.end, "")], Some(from), false)?;
                let end = raw.outer.end - (line.end - from);
                d.under_raw(end)
            }));
        }
        let words = &self.text()[line.start..range.start.max(line.start)];
        let spaces = words.len() - words.trim_start_matches(' ').len();
        let new = format!("\n{}{}", raw.indent, " ".repeat(spaces));
        Some(self.raw_replace(&raw, range, &new, false))
    }

    /// A new paragraph under a block that ends at `end`.
    fn under_raw(&mut self, end: usize) -> Outcome {
        let rest = &self.text()[end..];
        let blank = rest.len() - rest.trim_start_matches([' ', '\n']).len();
        let breaks = rest[..blank].matches('\n').count();
        let new = if blank == rest.len() || breaks == 0 {
            "\n\n".to_owned()
        } else {
            // Another line between the block and what follows.
            "\n\n~".to_owned()
        };
        let stay = blank == rest.len() && breaks >= 2;
        let edit = match stay {
            true => Edit::new(end..end + blank, "\n\n"),
            false => Edit::new(end..end, new),
        };
        self.commit(vec![edit], Some(end + 2), false)
    }

    /// Deletes in raw text the selection, or the character before or after the caret.
    pub(super) fn raw_delete(&mut self, forward: bool) -> Option<Outcome> {
        let (raw, mut range) = self.raw_target()?;
        if range.is_empty() {
            if raw.inner.is_empty() {
                return Some(self.remove_raw(&raw));
            }
            match raw.step(self.text(), self.caret, forward) {
                Some(to) => range = range.start.min(to)..range.end.max(to),
                // Out of the words of code there are others.
                None if !raw.block => {
                    let pos = if forward {
                        raw.outer.end
                    } else {
                        raw.outer.start
                    };
                    let from = self.caret;
                    (self.caret, self.anchor) = (pos, pos);
                    let result = match forward {
                        true => self.delete_forward(),
                        false => self.backspace(),
                    };
                    if result.is_err() {
                        (self.caret, self.anchor) = (from, from);
                        return Some(Err(Refusal::Nothing));
                    }
                    return Some(result);
                }
                None => return Some(Err(Refusal::Nothing)),
            }
        }
        if !raw.block && range == raw.inner {
            return Some(self.remove_raw(&raw));
        }
        Some(self.commit(vec![Edit::new(range.clone(), "")], Some(range.start), false))
    }

    fn remove_raw(&mut self, raw: &Raw) -> Outcome {
        let start = raw.outer.start;
        self.commit(vec![Edit::new(raw.outer.clone(), "")], Some(start), false)
    }

    /// The first letter of the code right after the caret, or the last before it.
    pub(super) fn beside_raw(&mut self) -> bool {
        if !self.has_raw() || self.selection().is_some() {
            return false;
        }
        let raw = raw_at(&LinkedNode::new(self.source.root()), self.caret);
        match raw {
            Some(raw) if !raw.block && self.caret == raw.outer.start => {
                (self.caret, self.anchor) = (raw.inner.start, raw.inner.start);
                true
            }
            _ => false,
        }
    }

    /// Tab in raw text: two spaces, or as many less at the start of the lines.
    pub(super) fn raw_tab(&mut self, back: bool) -> Option<Outcome> {
        let (raw, range) = self.raw_target()?;
        let (first, last) = (raw.line(range.start), raw.line(range.end));
        if !back && first == last {
            return self.raw_insert("  ", false);
        }
        let text = self.text();
        let edits: Vec<_> = raw.lines[first..=last]
            .iter()
            .filter_map(|l| {
                let words = &text[l.clone()];
                let spaces = words.len() - words.trim_start_matches(' ').len();
                match back {
                    true => (spaces > 0 && raw.block)
                        .then(|| Edit::new(l.start..l.start + spaces.min(2), "")),
                    false => (!l.is_empty()).then(|| Edit::new(l.start..l.start, "  ")),
                }
            })
            .collect();
        if edits.is_empty() {
            return Some(Err(Refusal::Nothing));
        }
        // The same letters stay selected.
        let moved = |pos: usize| {
            edits.iter().fold(pos as isize, |at, e| {
                let gone = e.range.end.min(pos).saturating_sub(e.range.start);
                let came = if e.range.start <= pos {
                    e.text.len()
                } else {
                    0
                };
                at + came as isize - gone as isize
            }) as usize
        };
        let places = (moved(self.caret), moved(self.anchor));
        Some(self.commit_at(edits, Some(places), false))
    }

    pub(super) fn raw_copy(&self) -> Option<Copied> {
        let (raw, range) = self.raw_target()?;
        if range.is_empty() {
            return None;
        }
        let indent = format!("\n{}", raw.indent);
        let plain = self.text()[range].replace(&indent, "\n");
        let mut typst = written(&plain);
        if plain.contains('\n') {
            typst = format!("\n\n{typst}\n\n");
        }
        Some(Copied { plain, typst })
    }

    /// Makes the selected words code, or code words again; without a selection what is
    /// typed next is code.
    pub fn toggle_raw(&mut self) -> Outcome {
        if let Some((raw, range)) = self.raw_target() {
            if raw.block {
                return Err(Refusal::Code);
            }
            if raw.inner.is_empty() {
                return self.remove_raw(&raw);
            }
            if range.is_empty() && self.caret == raw.inner.end {
                (self.caret, self.anchor) = (raw.outer.end, raw.outer.end);
                return Ok(());
            }
            return self.raw_to_words(&raw);
        }
        let Some(range) = self.selection() else {
            let root = LinkedNode::new(self.source.root());
            if self.is_after_block_or_rule() || empty_line(&root, self.caret).is_some() {
                return self.as_one_step(|d| {
                    d.start_paragraph()?;
                    d.toggle_raw()
                });
            }
            if in_code(&root, self.caret) {
                return Err(Refusal::Code);
            }
            let pos = self.caret;
            return self.commit(vec![Edit::new(pos..pos, "``")], Some(pos + 1), false);
        };
        let root = LinkedNode::new(self.source.root());
        // Only code is selected: all of it is words again.
        if let Some(raw) = raw_at(&root, range.start)
            && !raw.block
            && raw.outer == range
        {
            return self.raw_to_words(&raw);
        }
        let plain = self.copy().ok_or(Refusal::Nothing)?.plain;
        let plain = plain.trim_matches('\n');
        if plain.contains('\n') {
            return self.raw_block();
        }
        if plain.trim().is_empty() {
            return Err(Refusal::Nothing);
        }
        let code = written(plain);
        self.as_one_step(|d| {
            d.delete_selection()?;
            let pos = d.caret;
            let edge = (code.len() - plain.len()).div_ceil(2);
            let caret = pos + edge + plain.len();
            d.commit(vec![Edit::new(pos..pos, code)], Some(caret), false)?;
            d.anchor = pos + edge;
            Ok(())
        })
    }

    fn raw_to_words(&mut self, raw: &Raw) -> Outcome {
        let words = escape_all(&self.text()[raw.inner.clone()]);
        let start = raw.outer.start;
        let end = start + words.len();
        self.commit(vec![Edit::new(raw.outer.clone(), words)], Some(end), false)?;
        self.anchor = start;
        Ok(())
    }

    /// Makes code of the words between two backticks, when the second has been typed. Undo
    /// leaves them as they are.
    pub(super) fn close_raw(&mut self) -> Outcome {
        const SIGN: &str = "\\`";
        let end = self.caret;
        let root = LinkedNode::new(self.source.root());
        let markup = self.enclosing_markup(&root);
        let block = blocks(self.text(), &markup, &(end..end));
        let start = block.first().ok_or(Refusal::Nothing)?.start.min(end);
        let typed = &self.text()[start..end];
        let words = typed.strip_suffix(SIGN).ok_or(Refusal::Nothing)?;
        let at = words.rfind(SIGN).ok_or(Refusal::Nothing)?;
        let range = start + at..end;
        let inside = &words[at + SIGN.len()..];
        let simple = leaves(&markup, &range).iter().all(|leaf| {
            is_textual(leaf) || leaf.kind() == SyntaxKind::Space && !leaf.leaf_text().contains('\n')
        });
        if inside.trim() != inside || inside.is_empty() || !simple || words[..at].ends_with(SIGN) {
            return Err(Refusal::Nothing);
        }
        let code = self.plain(&(range.start + SIGN.len()..end - SIGN.len()));
        let code = written(&code);
        let caret = range.start + code.len();
        self.commit(vec![Edit::new(range, code)], Some(caret), false)?;
        // What follows is not code.
        (self.caret, self.anchor) = (caret, caret);
        Ok(())
    }

    /// Enter after three backticks, and the name of a language, starts a block of code.
    fn start_raw_block(&mut self) -> Option<Outcome> {
        if !self.has_raw() || self.selection().is_some() {
            return None;
        }
        let root = LinkedNode::new(self.source.root());
        let markup = self.enclosing_markup(&root);
        let block = blocks(self.text(), &markup, &(self.caret..self.caret));
        let block = block.first().filter(|b| !b.marked)?;
        let words = self.text()[block.start..block.end].trim_end();
        let language = words.strip_prefix("\\`\\`\\`")?.trim().to_owned();
        let known = |c: char| c.is_ascii_alphanumeric() || "+-".contains(c);
        if self.caret < block.start + words.len() || !language.chars().all(known) {
            return None;
        }
        let range = block.start..block.start + words.len();
        Some(self.as_one_step(|d| {
            let start = range.start;
            d.commit(vec![Edit::new(range, "")], Some(start), false)?;
            d.raw_block_in(&language)
        }))
    }

    /// Makes the selected paragraphs a block of code, or adds an empty one.
    pub fn raw_block(&mut self) -> Outcome {
        if self.raw_target().is_some() {
            return Err(Refusal::Code);
        }
        self.raw_block_in("")
    }

    pub(super) fn raw_block_in(&mut self, language: &str) -> Outcome {
        let plain = match self.selection() {
            Some(_) => self.copy().ok_or(Refusal::Nothing)?.plain,
            None => String::new(),
        };
        let plain = plain.trim_matches('\n').to_owned();
        self.as_one_step(|d| {
            if d.selection().is_some() {
                d.delete_selection()?;
            }
            // The cells of a table.
            let plain = plain.replace('\t', "  ");
            let longest = plain.split(|c| c != '`').map(str::len).max();
            let fence = "`".repeat(longest.unwrap_or_default().max(2) + 1);
            let open = format!("{fence}{language}\n");
            let code = format!("{open}{plain}\n{fence}");
            d.insert_block(&code)?;
            // The caret is under it: back in its last line.
            let grown = d.caret.min(d.text().len());
            let start = d.text()[..grown].rfind(&code).ok_or(Refusal::Invalid)?;
            let caret = start + open.len() + plain.len();
            // Without the empty lines for who goes on writing under it.
            let end = start + code.len();
            let rest = &d.text()[end..];
            let breaks = rest.len() - rest.trim_start_matches('\n').len();
            let keep = if rest.trim().is_empty() { 1 } else { 2 };
            if breaks > keep {
                let more = Edit::new(end + keep..end + breaks, "");
                d.commit(vec![more], Some(caret), false)?;
            }
            (d.caret, d.anchor) = (caret, caret);
            Ok(())
        })
    }
}

pub(super) fn leaves<'a>(node: &LinkedNode<'a>, range: &Range<usize>) -> Vec<LinkedNode<'a>> {
    let within = |c: &LinkedNode| c.range().end > range.start && c.offset() < range.end;
    let mut found = Vec::new();
    for child in node.children().filter(within) {
        if child.children().len() == 0 {
            found.push(child);
        } else {
            found.extend(leaves(&child, range));
        }
    }
    found
}

/// Code as it is written among the words, or in a block if it has more lines.
fn written(plain: &str) -> String {
    let most = plain.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((most + 1).max(3));
    if plain.contains('\n') {
        format!("{fence}\n{plain}\n{fence}")
    } else if most > 0 {
        let end = if plain.ends_with('`') { " " } else { "" };
        format!("{fence} {plain}{end}{fence}")
    } else {
        format!("`{plain}`")
    }
}
