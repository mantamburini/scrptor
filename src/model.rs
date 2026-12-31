//! The document: Typst text, caret, selection and undo history.
//!
//! The `.typ` text is the only state. Every operation is a small textual edit, so
//! whatever the editor does not understand is left exactly as it was.

mod arrange;
mod cells;
mod dragging;
mod letters;
mod lists;
mod marks;
pub use marks::Format;
mod moving;
mod raw;
mod sections;
mod typed;

use std::ops::Range;

use typst::syntax::{LinkedNode, Source, SyntaxKind, SyntaxNode, ast};
use unicode_segmentation::UnicodeSegmentation;

use crate::html;
use crate::map::Border;
use crate::references::{self, Place, PlaceKind};
use crate::search::{self, Query};
use crate::settings::{self, Setting, Settings};
use crate::spelling::{self, Speller};
use crate::syntax;
use crate::syntax::{
    Style, Wrapper, after, before, body, call_name, closed_at, code_end, ending_at, in_code,
    is_after_block, is_block_call, is_closed, is_marked_block, is_marker, is_statement, is_textual,
    marker_before, opened_at, starting_at, styles_at, wrapper, wrappers_at,
};
use crate::tables::{self, Lines, Table, TableChange, new_table};

/// Stands in for "nothing" where the caret sits but Typst would draw no glyph.
/// It only exists in the text sent to the compiler, never in the document.
pub const PLACEHOLDER: char = '\u{a0}';

/// The number of columns of a text that goes over all those of the page.
pub const ACROSS: usize = 0;

/// A hard space: alone in a paragraph, it is an empty line on the page.
const EMPTY_LINE: &str = "~";

/// What the Tab key writes: the distance between the tab stops of Word.
const TAB: &str = "#h(1.25cm)";

/// The text of a new document in a language (an ISO 639 code).
pub fn new_document(language: &str) -> String {
    format!("#set page(paper: \"a4\")\n#set text(lang: \"{language}\")\n\n")
}

/// Why an operation did nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The caret touches Typst code that only the code itself can change.
    Code,
    /// The edit would have made the document invalid.
    Invalid,
    /// There is nothing to do here.
    Nothing,
    /// Titles cannot be made inside nested lists.
    List,
    /// Titles are not justified one by one.
    Title,
    /// Typst has no page breaks inside columns.
    Columns,
    /// A break of columns where there are none.
    NoColumns,
    /// Typst loses the text of a note that is over the columns of the page.
    NoNotes,
    /// A place on the page for what is in something else.
    NoPage,
    /// A merged cell starts in the row to delete.
    Merged,
}

type Outcome = Result<(), Refusal>;

/// A replacement of a range of text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Edit {
    range: Range<usize>,
    text: String,
}

impl Edit {
    fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self {
            range,
            text: text.into(),
        }
    }
}

#[derive(Debug, Clone)]
struct Change {
    start: usize,
    old: String,
    new: String,
    before: (usize, usize),
    after: (usize, usize),
    typing: bool,
}

/// An open document.
#[derive(Clone)]
pub struct Document {
    source: Source,
    caret: usize,
    anchor: usize,
    undo: Vec<Change>,
    /// How few changes there were to undo since the last group was started.
    lowest: usize,
    redo: Vec<Change>,
    /// Undo depth at the last save; `None` if that state is unreachable.
    saved: Option<usize>,
    last_cut: Option<LastCut>,
}

/// The last thing cut: pasted where it was, it comes back exactly as it was.
#[derive(Clone)]
struct LastCut {
    copied: Copied,
    before: Source,
    /// Where the selection ended.
    end: usize,
    after: Source,
    caret: usize,
}

impl Document {
    /// Opens a text, with the caret at the first editable place.
    pub fn new(text: &str) -> Self {
        let mut doc = Self {
            source: Source::detached(text),
            caret: 0,
            anchor: 0,
            undo: Vec::new(),
            lowest: 0,
            redo: Vec::new(),
            saved: Some(0),
            last_cut: None,
        };
        doc.caret = doc.first_position();
        doc.anchor = doc.caret;
        doc
    }

    /// The Typst text, exactly as it is saved.
    pub fn text(&self) -> &str {
        self.source.text()
    }

    /// Caret offset in the text.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// The selected range, if not empty.
    pub fn selection(&self) -> Option<Range<usize>> {
        (self.caret != self.anchor)
            .then(|| self.caret.min(self.anchor)..self.caret.max(self.anchor))
            .map(|range| self.with_whole_raw(range))
            .map(|range| self.with_whole_tables(range))
            .filter(|range| !range.is_empty())
    }

    /// Whether there are unsaved changes.
    pub fn is_modified(&self) -> bool {
        self.saved != Some(self.undo.len())
    }

    /// Records that the current state is on disk.
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
        if let Some(last) = self.undo.last_mut() {
            last.typing = false;
        }
    }

    /// Records that the current state is not on disk, whatever is undone.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    /// Whether the character at the caret (or the selection) has `style`.
    pub fn has_style(&self, style: Style) -> bool {
        let root = LinkedNode::new(self.source.root());
        if self.area().is_some() {
            let mut leaves = self
                .selected_ranges()
                .into_iter()
                .flat_map(|range| text_leaves(&root, &range))
                .peekable();
            return leaves.peek().is_some()
                && leaves.all(|r| styles_at(&root, r.end.min(r.start + 1)).contains(&style));
        }
        match self.selection() {
            None => styles_at(&root, self.caret).contains(&style),
            Some(range) => {
                let runs = text_leaves(&root, &range);
                !runs.is_empty()
                    && runs.iter().all(|r| {
                        let middle = r.start.max(range.start) + 1;
                        styles_at(&root, middle.min(r.end)).contains(&style)
                    })
            }
        }
    }

    /// The text to lay out. Where the caret would have no place on the page, and in
    /// the empty cells of tables, it has a stand-in: their offsets in the document
    /// follow, in order.
    pub fn layout_text(&self) -> (String, Vec<usize>) {
        let text = self.text();
        let mut places = if text.contains("table(") || text.contains("grid(") {
            tables::empty_cells(&LinkedNode::new(self.source.root()))
        } else {
            Vec::new()
        };
        // An item with nothing in it is a line where to go, too.
        let ends = |line: &str| {
            let sign = line.trim();
            !sign.is_empty()
                && (matches!(sign, "-" | "+") || sign.strip_suffix('.').is_some_and(is_number))
        };
        if text.lines().any(ends) {
            let root = LinkedNode::new(self.source.root());
            empty_items(text, &root, &mut places);
            places.sort_unstable();
            places.dedup();
        }
        if text.contains("```") {
            raw::empty_lines(&LinkedNode::new(self.source.root()), &mut places);
            places.sort_unstable();
        }
        if self.needs_placeholder()
            && let Err(index) = places.binary_search(&self.caret)
        {
            places.insert(index, self.caret);
        }
        let mut out = String::with_capacity(text.len() + 2 * places.len());
        let mut done = 0;
        for place in &places {
            out.push_str(&text[done..*place]);
            out.push(PLACEHOLDER);
            done = *place;
        }
        out.push_str(&text[done..]);
        (out, places)
    }

    fn needs_placeholder(&self) -> bool {
        if self.selection().is_some() {
            return false;
        }
        if let Some(raw) = self.raw() {
            return raw.inner.is_empty();
        }
        let root = LinkedNode::new(self.source.root());
        if self.below_rules(&root, self.caret).is_some() {
            return false;
        }
        let left = before(&root, self.caret);
        let right = after(&root, self.caret);
        if left.as_ref().is_some_and(is_textual) || right.as_ref().is_some_and(is_textual) {
            return false;
        }
        !in_code(&root, self.caret)
    }

    // ---------------------------------------------------------------- caret

    /// The cell, the note or the like that the caret is in, or the whole document.
    pub fn text_around(&self) -> Range<usize> {
        self.text_around_place(self.caret)
    }

    pub fn text_around_place(&self, pos: usize) -> Range<usize> {
        let root = LinkedNode::new(self.source.root());
        content_around(&root, &(pos..pos)).range()
    }

    /// Moves the caret, keeping the anchor if `extend`.
    pub fn set_caret(&mut self, pos: usize, extend: bool) {
        let mut pos = pos.min(self.text().len());
        while !self.text().is_char_boundary(pos) {
            pos -= 1;
        }
        if pos == self.caret && !extend {
            self.anchor = pos;
            return;
        }
        if !extend {
            pos = self.close_gap(pos);
        }
        let on_line = empty_line(&LinkedNode::new(self.source.root()), pos);
        // A selection can include the empty line it ends on.
        let mut pos = match on_line {
            Some(line) if extend && pos <= self.anchor => line.start,
            Some(line) if extend => line.end,
            _ if extend => whole(&LinkedNode::new(self.source.root()), self.canonical(pos)),
            _ => self.canonical(pos),
        };
        if pos != self.caret {
            if let Some(last) = self.undo.last_mut() {
                last.typing = false;
            }
            if self.selection().is_none() {
                pos = self.drop_empty_wrapper(pos);
            }
        }
        self.caret = pos;
        if !extend {
            self.anchor = pos;
        }
    }

    /// The space where to write that the last command left, such as the one under a table
    /// of contents, has two empty lines around it. If the caret leaves it with nothing
    /// written, one is enough: it was never to be, so Undo does not see it.
    fn close_gap(&mut self, target: usize) -> usize {
        let caret = self.caret;
        let text = self.source.text();
        let saved = self.saved == Some(self.undo.len());
        // What can be redone counts on the text as it is.
        let fixed = saved || !self.redo.is_empty();
        let Some(change) = self.undo.last_mut().filter(|c| {
            !fixed
                && self.anchor == caret
                && c.after == (caret, caret)
                && text[..caret].ends_with("\n\n")
                && text[caret..].starts_with("\n\n")
                && !text[..caret].trim().is_empty()
                && !text[caret..].trim().is_empty()
        }) else {
            return target;
        };
        let inside = change.start..change.start + change.new.len();
        let gone = [caret..caret + 2, caret - 2..caret]
            .into_iter()
            .find(|g| inside.start <= g.start && g.end <= inside.end);
        let Some(gone) = gone else {
            return target;
        };
        let place = gone.start;
        change
            .new
            .replace_range(place - change.start..gone.end - change.start, "");
        change.after = (place, place);
        self.source.edit(gone.clone(), "");
        (self.caret, self.anchor) = (place, place);
        match target >= gone.end {
            true => target - 2,
            false => target.min(place),
        }
    }

    /// Removes the `**` left behind when bold was turned on and nothing was typed.
    fn drop_empty_wrapper(&mut self, target: usize) -> usize {
        let root = LinkedNode::new(self.source.root());
        let raw = self.raw().filter(|raw| !raw.block && raw.inner.is_empty());
        // With all those around that have nothing else in them.
        let mut empty = None;
        for w in wrappers_at(&root, self.caret) {
            let nothing = match &empty {
                Some(inner) => w.inner == *inner,
                None => w.inner.is_empty(),
            };
            if nothing && self.is_format(&w) {
                empty = Some(w.outer);
            }
        }
        let empty = raw.map(|raw| raw.outer).or(empty);
        let place = empty.clone().unwrap_or(self.caret..self.caret);
        // A label needs something to be of, or the references to it do not compile.
        let bare = starts_line(&root, place.start)
            || before(&root, place.start)
                .is_some_and(|l| is_marker(l.kind()) || marker_before(&root, &l).is_some());
        let keep = bare && label_alone(&root, place.end);
        let (empty, mark) = match empty {
            Some(empty) => (empty, if keep { EMPTY_LINE } else { "" }),
            None if keep => (place, EMPTY_LINE),
            None => return target,
        };
        // What is around can change too: the place goes along with it.
        let (caret, anchor) = (self.caret, self.anchor);
        (self.caret, self.anchor) = (target, target);
        if self
            .commit(vec![Edit::new(empty, mark)], None, false)
            .is_ok()
        {
            return self.caret;
        }
        (self.caret, self.anchor) = (caret, anchor);
        target
    }

    /// Takes away a format that was turned on at the caret and not used.
    fn drop_unused_format(&mut self) {
        if self.selection().is_none() {
            self.drop_empty_wrapper(self.caret);
        }
    }

    /// Whether the space is not on the page: at the start of a line, after a line
    /// break, or after another one.
    fn is_hidden(&self, root: &LinkedNode, leaf: &LinkedNode) -> bool {
        if leaf.kind() != SyntaxKind::Space || leaf.leaf_text().contains('\n') {
            return false;
        }
        let mut start = leaf.offset();
        while let Some(w) = opened_at(root, start) {
            start = w.outer.start;
        }
        while let Some(w) = ending_at(root, start) {
            start = w.inner.end;
        }
        starts_line(root, start)
            || self.text()[..start].ends_with([' ', '\n'])
            || before(root, start).is_some_and(|l| {
                l.kind() == SyntaxKind::Linebreak || self.space_around(&l).is_some()
            })
    }

    /// Whether it only changes how the characters look.
    fn is_format(&self, w: &Wrapper) -> bool {
        w.style.is_some() || self.text()[w.outer.clone()].starts_with("#text(")
    }

    /// Of the positions that look the same, picks the one that extends the format
    /// of the text on the left (as word processors do).
    fn canonical(&self, mut pos: usize) -> usize {
        let root = LinkedNode::new(self.source.root());
        if self.has_raw()
            && let Some(place) = self.raw_place(&root, pos)
        {
            return place;
        }
        pos = whole(&root, pos);
        // The semicolon that ends an expression belongs to it.
        if after(&root, pos).is_some_and(|l| l.kind() == SyntaxKind::Semicolon && l.offset() == pos)
        {
            pos += 1;
        }
        if let Some(tail) = label_of_heading(&root, pos) {
            pos = tail.start;
        }
        while let Some(w) = ending_at(&root, pos) {
            pos = w.inner.end;
        }
        // And end on the line before.
        if let Some(space) = before(&root, pos)
            && space.range().end == pos
            && space.kind() == SyntaxKind::Space
            && space.leaf_text().contains('\n')
            && closed_at(&root, pos).is_some_and(|w| {
                w.inner.end == pos && !self.text()[w.inner.start..pos].trim().is_empty()
            })
            && before(&root, space.offset()).is_some_and(|l| l.kind() != SyntaxKind::Linebreak)
        {
            pos = space.offset();
            while let Some(w) = ending_at(&root, pos) {
                pos = w.inner.end;
            }
        }
        // Between the sign of a line break and the space it needs.
        if let Some(space) = after(&root, pos).filter(|l| l.kind() == SyntaxKind::Space)
            && before(&root, space.offset()).is_some_and(|l| l.kind() == SyntaxKind::Linebreak)
        {
            pos = space.range().end;
        }
        if let Some(below) = self.below_rules(&root, pos) {
            return below;
        }
        // An empty line has a single place for the caret.
        if let Some(line) = empty_line(&root, pos) {
            return line.start;
        }
        // The text of a command can start on the next line.
        if let Some(space) = after(&root, pos)
            && space.offset() == pos
            && space.kind().is_trivia()
            && space.leaf_text().contains('\n')
            && opened_at(&root, pos).is_some_and(|w| space.range().end < w.inner.end)
        {
            pos = space.range().end;
        }
        let glued = |at: usize| {
            before(&root, at).is_some_and(|l| {
                let blank = l.kind() == SyntaxKind::Space
                    && !l.leaf_text().contains('\n')
                    && !starts_line(&root, l.offset());
                let broken =
                    || before(&root, l.offset()).is_some_and(|b| b.kind() == SyntaxKind::Linebreak);
                is_textual(&l) || (blank && marker_before(&root, &l).is_none() && !broken())
            })
        };
        while let Some(w) = opened_at(&root, pos)
            && !w.inner.is_empty()
            && !self.text()[w.outer.start..].starts_with("#par(")
            && glued(w.outer.start)
        {
            pos = w.outer.start;
        }
        while let Some(w) = starting_at(&root, pos)
            && !glued(pos)
        {
            pos = w.inner.start;
            // The text of a command can start on the next line.
            if let Some(space) = after(&root, pos).filter(|l| l.kind().is_trivia())
                && space.leaf_text().contains('\n')
                && space.range().end < w.inner.end
            {
                pos = space.range().end;
            }
        }
        // The caret is never before the sign of a heading or of an item.
        if after(&root, pos).is_some_and(|l| is_marker(l.kind()) && l.offset() == pos) {
            return skip_markers(&root, pos);
        }
        // Nor between the sign and its space.
        if before(&root, pos).is_some_and(|l| is_marker(l.kind()) || is_term_colon(&l))
            && self.text()[pos..].starts_with(' ')
        {
            return pos + 1;
        }
        pos
    }

    fn first_position(&self) -> usize {
        let root = LinkedNode::new(self.source.root());
        let end = self.text().len();
        // A heading or an item with nothing in it yet comes first as well.
        let mut first = root
            .children()
            .filter(|n| !n.kind().is_trivia() && !is_statement(n.kind()))
            .filter(|n| n.kind() != SyntaxKind::Hash);
        if let Some(block) = first.next()
            && is_marked_block(block.kind())
            && body(&block).is_none_or(|b| b.range().is_empty())
        {
            return skip_markers(&root, block.offset());
        }
        match first_text(&root) {
            Some(pos) => pos,
            None => end,
        }
    }

    /// The caret position after (or before) the current one.
    pub fn neighbour(&self, forward: bool) -> usize {
        // After a break that ends a term the caret is already seen before the first word
        // of the description.
        let root = LinkedNode::new(self.source.root());
        let same_place = |end: usize, start: usize| {
            self.text()[end..start].trim_end_matches(' ') == ":"
                && after(&root, end).is_some_and(|l| is_term_colon(&l))
                && before_blank(&root, end).is_some_and(|l| l.kind() == SyntaxKind::Linebreak)
        };
        if forward {
            let mut next = self.step_right(self.caret);
            if self.caret < next && same_place(self.caret, next) {
                next = self.step_right(next);
            }
            // Nothing on the page is after the columns that end the text.
            let last = next > self.caret && self.text()[next..].trim().is_empty();
            let columns = last.then(|| self.call_around("columns")).flatten();
            match columns {
                Some((code, _)) if self.caret < code.end && code.end <= next => self.caret,
                _ => next,
            }
        } else {
            let next = self.step_left(self.caret);
            match next < self.caret && same_place(next, self.caret) {
                true => self.step_left(next),
                false => next,
            }
        }
    }

    /// Moves by one character.
    pub fn move_by(&mut self, forward: bool, extend: bool) {
        let target = match self.selection() {
            Some(range) if !extend => {
                if forward {
                    range.end
                } else {
                    range.start
                }
            }
            _ => self.neighbour(forward),
        };
        self.go(target, extend);
    }

    /// Moves by one word.
    pub fn move_word(&mut self, forward: bool, extend: bool) {
        self.go(self.next_word(forward), extend);
    }

    /// Moves with a key. A selection is all in a note, or all out of it.
    fn go(&mut self, pos: usize, extend: bool) {
        if extend && self.note_at(pos) != self.note_at(self.anchor) {
            return;
        }
        self.set_caret(pos, extend);
    }

    /// Where the footnote around `pos` starts.
    fn note_at(&self, pos: usize) -> Option<usize> {
        let mut node = before(&LinkedNode::new(self.source.root()), pos);
        while let Some(n) = node {
            if call_name_is(&n, "footnote") && pos < n.range().end {
                return Some(n.offset());
            }
            node = n.parent().cloned();
        }
        None
    }

    fn next_word(&self, forward: bool) -> usize {
        let root = LinkedNode::new(self.source.root());
        let mut pos = self.caret;
        let mut seen = false;
        loop {
            let next = if forward {
                self.step_right(pos)
            } else {
                self.step_left(pos)
            };
            if next == pos || (next > pos) != forward {
                break;
            }
            let (a, b) = (pos.min(next), pos.max(next));
            // Not the letters of the command of a format or of a link.
            let hidden: Vec<_> = [a, b]
                .iter()
                .flat_map(|at| wrappers_at(&root, *at))
                .flat_map(|w| [w.outer.start..w.inner.start, w.inner.end..w.outer.end])
                .collect();
            let wordy = self.text()[a..b]
                .char_indices()
                .any(|(i, c)| c.is_alphanumeric() && !hidden.iter().any(|h| h.contains(&(a + i))));
            if seen && !wordy {
                break;
            }
            seen |= wordy;
            pos = next;
        }
        pos
    }

    /// Goes to the end of the line, found on the page. What is typed there is outside of
    /// a format that ends with the line, unless the format is that of the whole paragraph.
    pub fn move_to_line_end(&mut self, target: usize, extend: bool) {
        self.set_caret(target, extend);
        if !extend {
            self.leave_format();
            self.leave_link();
        }
    }

    /// What is written after a link that was just pasted is not part of it.
    fn leave_link(&mut self) {
        let root = LinkedNode::new(self.source.root());
        let (mut pos, mut out) = (self.caret, None);
        while let Some(w) = wrappers_at(&root, pos)
            .into_iter()
            .find(|w| w.inner.end == pos && !w.inner.is_empty())
        {
            pos = w.outer.end;
            if self.text()[w.outer.start..].starts_with("#link(") {
                out = Some(pos);
            }
        }
        if let Some(pos) = out {
            (self.caret, self.anchor) = (pos, pos);
        }
    }

    fn leave_format(&mut self) {
        let mut pos = self.caret;
        if let Some(raw) = self.raw().filter(|raw| !raw.block && raw.inner.end == pos) {
            pos = raw.outer.end;
        }
        let root = LinkedNode::new(self.source.root());
        while let Some(w) = wrappers_at(&root, pos)
            .into_iter()
            .find(|w| w.inner.end == pos && !w.inner.is_empty())
        {
            let mut start = w.outer.start;
            while let Some(around) = opened_at(&root, start) {
                start = around.outer.start;
            }
            let whole = starts_line(&root, start)
                || before(&root, start)
                    .is_some_and(|l| is_marker(l.kind()) || marker_before(&root, &l).is_some());
            if !self.is_format(&w) || whole {
                break;
            }
            pos = w.outer.end;
        }
        (self.caret, self.anchor) = (pos, pos);
    }

    /// Moves to the start or the end of the document.
    pub fn move_to_edge(&mut self, end: bool, extend: bool) {
        let target = if end {
            // With Shift, all of the columns are selected.
            let inside = self.end_of_last_columns().filter(|_| !extend);
            inside
                .or_else(|| self.after_last_block())
                .unwrap_or(self.text().trim_end().len())
                .max(self.first_position())
        } else {
            self.before_first_block()
                .unwrap_or_else(|| self.first_position())
        };
        self.set_caret(target, extend);
        if end && !extend {
            self.leave_format();
        }
    }

    /// The end of the text in columns that is the last thing in the document: who writes an
    /// article goes on in its columns.
    fn end_of_last_columns(&self) -> Option<usize> {
        let root = LinkedNode::new(self.source.root());
        let last = root.children().rfind(|c| !c.kind().is_trivia())?;
        let call = Some(last).filter(|c| call_name(c).as_deref() == Some("columns"))?;
        let body = call.children().next_back()?.children().next_back()?;
        if body.kind() != SyntaxKind::ContentBlock || !is_closed(&body) {
            return None;
        }
        let start = body.offset() + 1;
        let words = &self.text()[start..body.range().end - 1];
        let end = words.trim_end().len();
        let empty = words[end..].matches('\n').count() >= 2;
        Some(start + end + if empty { 2 } else { 0 })
    }

    /// Where to write above a table, a list of contents or the like that is the first thing
    /// in the document.
    pub fn before_first_block(&self) -> Option<usize> {
        let root = LinkedNode::new(self.source.root());
        let first = first_shown(&root)?;
        let hash = first.offset().checked_sub(1)?;
        opens_block(&root, hash).then_some(hash)
    }

    /// For a place above the rules that start the document, where the text begins. What is
    /// written before `#set page` would have a page of its own.
    fn below_rules(&self, root: &LinkedNode, pos: usize) -> Option<usize> {
        let mut last = None;
        for child in root.children() {
            match child.kind() {
                SyntaxKind::Hash | SyntaxKind::Semicolon => {}
                kind if kind.is_trivia() => {}
                SyntaxKind::ModuleInclude => break,
                kind if is_statement(kind) => last = Some(child.range()),
                _ => break,
            }
        }
        let last = last.filter(|rule| pos < rule.start && !in_code(root, pos))?;
        let empty = || {
            let rest = &self.text()[last.end..];
            last.end + (rest.len() - rest.trim_start_matches('\n').len()).min(2)
        };
        self.before_first_block()
            .or_else(|| first_text(root))
            .or_else(|| Some(empty()))
    }

    /// Makes room for a paragraph above the block that starts at the caret.
    fn part_from_block(&mut self) -> Outcome {
        let pos = self.caret;
        self.commit(vec![Edit::new(pos..pos, "\n\n")], None, false)?;
        (self.caret, self.anchor) = (pos, pos);
        Ok(())
    }

    fn is_before_block(&self) -> bool {
        self.selection().is_none() && opens_block(&LinkedNode::new(self.source.root()), self.caret)
    }

    /// Where to write under a table or a figure that is the last thing in the document.
    pub fn after_last_block(&self) -> Option<usize> {
        let text = self.text();
        let end = text.trim_end().len();
        // Never in a comment: before the one at the end of a line, or under it.
        let root = LinkedNode::new(self.source.root());
        if let Some(comment) =
            before(&root, end).filter(|l| end > 0 && l.kind() == SyntaxKind::LineComment)
        {
            let line = text[..comment.offset()].rfind('\n').map_or(0, |i| i + 1);
            let words = text[line..comment.offset()].trim_end();
            let code = before(&root, comment.offset())
                .is_some_and(|l| ancestor(&l, is_statement).is_some());
            if !words.is_empty() && !code {
                return Some(line + words.len());
            }
            let breaks = text[end..].len() - text[end..].trim_start_matches('\n').len();
            return Some(end + breaks.min(2));
        }
        let blank = if text[end..].starts_with("\n\n") {
            2
        } else {
            0
        };
        is_after_block(&LinkedNode::new(self.source.root()), end).then_some(end + blank)
    }

    /// Selects everything that can be edited.
    pub fn select_all(&mut self) {
        let root = LinkedNode::new(self.source.root());
        let end = self.text().trim_end().len();
        // From the sign of a title or from the start of a table: all of it is selected.
        let first = first_shown(&root).map(|child| {
            let hash = child.offset().saturating_sub(1);
            match self.text().as_bytes().get(hash) == Some(&b'#') {
                true => hash..child.range().end,
                false => child.range(),
            }
        });
        // Unless everything is in one command, such as the one for the columns.
        if let Some(first) = first.filter(|f| f.end < end) {
            self.anchor = first.start;
            self.caret = end;
            return;
        }
        self.anchor = self.first_position();
        // The end of the words in that command, not after it.
        let words = first_shown(&root).and_then(|child| {
            let code = child.offset().checked_sub(1)?..code_end(&child);
            Some(holder(&root, code, &["columns", "quote"])?.1)
        });
        let end = words.map_or(end, |words| {
            words.start + self.text()[words].trim_end().len()
        });
        self.caret = self.canonical(end).max(self.anchor);
    }

    /// Selects the word around the caret.
    pub fn select_word(&mut self) {
        let Some(mut word) = self.word_at(self.caret) else {
            return;
        };
        // The name in a reference is not a word: all of it is selected.
        let root = LinkedNode::new(self.source.root());
        if let Some(reference) =
            after(&root, word.start).and_then(|l| ancestor(&l, |k| k == SyntaxKind::Ref))
        {
            word = reference.range();
        }
        (self.anchor, self.caret) = (word.start, word.end);
    }

    /// Selects a figure, a formula or the like, unless it is made by a rule.
    pub fn select_object(&mut self, code: &Range<usize>) {
        if self.is_object(code) {
            self.anchor = code.start;
            self.caret = code.end;
        }
    }

    /// Whether what this code makes is in the text, and not made by a rule.
    pub fn is_object(&self, code: &Range<usize>) -> bool {
        let root = LinkedNode::new(self.source.root());
        let mut node = after(&root, code.start + 1);
        while let Some(n) = node {
            if is_statement(n.kind()) {
                return false;
            }
            node = n.parent().cloned();
        }
        code.end <= self.text().len()
    }

    /// Selects from what the mouse was pressed on to what it is on now, both as a whole:
    /// for a place in the text the range is empty.
    pub fn select_between(&mut self, from: &Range<usize>, to: &Range<usize>) {
        let back = to.start < from.start;
        self.anchor = if back { from.end } else { from.start };
        if to.is_empty() && !from.contains(&to.start) {
            return self.set_caret(to.start, true);
        }
        self.caret = if back { to.start } else { to.end.max(from.end) };
    }

    /// The end of the selection that stays where it is.
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// Selects the paragraph, or the cell of a table, around the caret.
    pub fn select_paragraph(&mut self) {
        // In a block of code it is the line, as in any editor.
        if let Some(line) = self.raw_line() {
            (self.anchor, self.caret) = (line.start, line.end);
            return;
        }
        let (start, end) = (self.edge(self.caret, false), self.edge(self.caret, true));
        self.anchor = start;
        self.caret = end;
    }

    /// Moves to the start of the paragraph, or of the one before; or to the next one.
    pub fn move_paragraph(&mut self, forward: bool, extend: bool) {
        let mut pos = self.edge(self.caret, forward);
        if forward {
            let next = self.step_right(pos);
            // Down from the last one there is only its end.
            pos = if next == pos { pos } else { next };
        } else if pos == self.caret {
            pos = self.edge(self.step_left(pos), false);
        }
        self.go(pos, extend);
    }

    /// The first or the last place of the paragraph around `pos`.
    fn edge(&self, mut pos: usize, end: bool) -> usize {
        loop {
            let next = if end {
                self.step_right(pos)
            } else {
                self.step_left(pos)
            };
            if next == pos || (next > pos) != end || self.is_apart(pos, next) {
                return pos;
            }
            pos = next;
        }
    }

    /// Whether two places next to each other are in different paragraphs, cells or notes.
    fn is_apart(&self, a: usize, b: usize) -> bool {
        let root = LinkedNode::new(self.source.root());
        let slice = &self.text()[a.min(b)..a.max(b)];
        let start = a.min(b);
        slice
            .match_indices('\n')
            .any(|(i, _)| ends_paragraph(&root, start + i))
            || content_around(&root, &(a..a)).offset() != content_around(&root, &(b..b)).offset()
    }

    /// Deletes to the start or to the end of the word; at the edge of a paragraph, as
    /// the key alone does.
    pub fn delete_word(&mut self, forward: bool) -> Outcome {
        self.keeping_the_caret(|d| d.delete_one_word(forward))
    }

    fn delete_one_word(&mut self, forward: bool) -> Outcome {
        if self.selection().is_some() {
            return self.delete_selection();
        }
        let origin = self.caret;
        let word = self.next_word(forward);
        let edge = self.edge(origin, forward);
        let mut target = if forward {
            word.min(edge)
        } else {
            word.max(edge)
        };
        if let Some(raw) = self.raw() {
            target = target.clamp(raw.inner.start, raw.inner.end);
        }
        if target == origin {
            return if forward {
                self.delete_forward()
            } else {
                self.backspace()
            };
        }
        self.caret = target;
        let result = self.delete_selection();
        if result.is_err() {
            self.caret = origin;
        }
        result
    }

    /// Makes a list or a heading of a paragraph that starts with the sign Typst has for it,
    /// just typed. It is a step of its own: Undo leaves the sign as it is.
    pub fn start_block(&mut self) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let markup = self.enclosing_markup(&root);
        let block = blocks(self.text(), &markup, &(self.caret..self.caret))
            .into_iter()
            .next()
            .filter(|b| !b.marked && starts_line(&root, b.start))
            .ok_or(Refusal::Nothing)?;
        if self.in_header() || self.selection().is_some() {
            return Err(Refusal::Nothing);
        }
        let typed = block.start.min(self.caret)..self.caret;
        // In a format that went on from the paragraph above: the sign comes before it.
        let mut inside = typed.clone();
        let (mut open, mut close) = (String::new(), String::new());
        while let Some(w) = wrappers_at(&root, self.caret)
            .into_iter()
            .find(|w| w.outer.start == inside.start && w.inner.end >= self.caret)
            .filter(|w| self.is_format(w))
        {
            open.push_str(&self.text()[w.outer.start..w.inner.start]);
            close.insert_str(0, &self.text()[w.inner.end..w.outer.end]);
            inside.start = w.inner.start;
        }
        if !open.is_empty() && self.text()[self.caret..].starts_with(&close) {
            let (start, end) = (typed.start, self.caret + close.len());
            let sign = self.text()[inside].to_owned();
            return self.as_one_step(|d| {
                let edit = Edit::new(start..end, sign.clone());
                d.commit(vec![edit], Some(start + sign.len()), false)?;
                d.start_block()?;
                let indent = match d.text()[..d.caret].ends_with('\n') {
                    true => d.block_indent(&LinkedNode::new(d.source.root()), d.caret),
                    false => String::new(),
                };
                let caret = d.caret + indent.len() + open.len();
                let edit = Edit::new(d.caret..d.caret, indent + &open + &close);
                d.commit(vec![edit], Some(caret), false)
            });
        }
        let written = &self.text()[typed.clone()];
        let sign = match written {
            "\\- " => "- ",
            "\\+ " | "1\\. " => "+ ",
            _ => "",
        };
        if !sign.is_empty() {
            let caret = typed.start + sign.len();
            return self.commit(vec![Edit::new(typed, sign)], Some(caret), false);
        }
        let written = written.replace('\\', "");
        let level = ["= ", "== ", "=== "]
            .iter()
            .position(|sign| written == *sign);
        let level = level.ok_or(Refusal::Nothing)? + 1;
        self.as_one_step(|d| {
            let start = typed.start;
            d.commit(vec![Edit::new(typed, "")], Some(start), false)?;
            d.set_heading(level)
        })
    }

    /// The word the caret is in the middle of. At its edges a format is for what is typed
    /// next.
    fn word_around(&self) -> Option<Range<usize>> {
        // An address is one word, also at its slashes.
        let root = LinkedNode::new(self.source.root());
        let inside = |l: &LinkedNode| l.kind() == SyntaxKind::Link && l.range().end > self.caret;
        if let Some(address) = before(&root, self.caret).filter(inside) {
            return Some(address.range());
        }
        self.word_at(self.caret)
            .filter(|word| word.start < self.caret && self.caret < word.end)
    }

    fn word_at(&self, pos: usize) -> Option<Range<usize>> {
        let text = self.text();
        // A reference is one word, with its sign.
        let root = LinkedNode::new(self.source.root());
        let reference = [before(&root, pos), after(&root, pos)]
            .into_iter()
            .flatten()
            .find(|l| l.kind() == SyntaxKind::RefMarker);
        if let Some(leaf) = reference {
            return Some(leaf.range());
        }
        let wordy = |c: char| c.is_alphanumeric();
        let start = pos
            - text[..pos]
                .chars()
                .rev()
                .take_while(|c| wordy(*c))
                .map(char::len_utf8)
                .sum::<usize>();
        let end = pos
            + text[pos..]
                .chars()
                .take_while(|c| wordy(*c))
                .map(char::len_utf8)
                .sum::<usize>();
        (start < end).then_some(start..end)
    }

    fn step_right(&self, from: usize) -> usize {
        let root = LinkedNode::new(self.source.root());
        let mut pos = match empty_line(&root, from) {
            Some(line) => line.end,
            None => from,
        };
        // Under a table or a formula the caret is seen before the words already.
        if let Some(words) = words_below(&root, pos) {
            pos = words;
        }
        // Where the code we are in is seen from: inside it, once entered.
        let mut origin = from;
        loop {
            if let Some(tail) = label_to_pass(&root, pos).filter(|t| pos < t.end) {
                pos = tail.end;
                continue;
            }
            if let Some(w) = closed_at(&root, pos)
                && pos >= w.inner.end
            {
                pos = w.outer.end;
                continue;
            }
            if let Some(w) = starting_at(&root, pos) {
                pos = w.inner.start;
                continue;
            }
            let Some(leaf) = after(&root, pos) else {
                return from;
            };
            let end = leaf.range().end;
            if leaf.parent_kind() == Some(SyntaxKind::Raw)
                && let Some(raw) = raw::raw_at(&root, pos)
                && pos <= raw.inner.end
            {
                // Before the words of code there is the place before their first letter.
                let inside = match raw.block {
                    true if pos < raw.inner.start => Some(raw.inner.start),
                    _ => raw.step(self.text(), pos, true),
                };
                if let Some(next) = inside {
                    return next;
                }
                (pos, origin) = (raw.outer.end, raw.outer.end);
                continue;
            }
            if is_textual(&leaf) {
                return match leaf.kind() {
                    SyntaxKind::Text | SyntaxKind::Link => {
                        let rest = &self.text()[pos..end];
                        pos + rest.graphemes(true).next().map_or(0, str::len)
                    }
                    _ => end,
                };
            }
            // The spaces at the start of a line are one thing with the break before.
            if matches!(leaf.kind(), SyntaxKind::Parbreak | SyntaxKind::Space)
                && pos > leaf.offset()
                && self.text()[leaf.offset()..pos].contains('\n')
                && self.text()[pos..end].chars().all(|c| c == ' ')
                && after(&root, end).is_some()
            {
                pos = end;
                continue;
            }
            // Of more spaces in a row only one is shown.
            let more = leaf.kind() == SyntaxKind::Space
                && !leaf.leaf_text().contains('\n')
                && leaf.offset() < pos;
            if (more || self.is_hidden(&root, &leaf)) && after(&root, end).is_some() {
                pos = end;
                continue;
            }
            match leaf.kind() {
                SyntaxKind::Space | SyntaxKind::Parbreak | SyntaxKind::Linebreak => {
                    // The space after a line break is one thing with it.
                    let space = after(&root, end).filter(|l| {
                        leaf.kind() == SyntaxKind::Linebreak && l.kind() == SyntaxKind::Space
                    });
                    let end = space.map_or(end, |l| l.range().end);
                    let target = skip_markers(&root, end);
                    // A break before code or before the end is not a place to stop.
                    let next = after(&root, target);
                    let leads_on = next.as_ref().is_some_and(is_textual)
                        || starting_at(&root, target).is_some();
                    if leads_on || target != end || leaf.kind() == SyntaxKind::Linebreak {
                        // Before a rule or a table inside a command there is no line.
                        let place = self.canonical(target);
                        if starting_at(&root, target).is_some()
                            && place > target
                            && self.starts_code(&root, place)
                        {
                            (pos, origin) = (place, place);
                            continue;
                        }
                        return target;
                    }
                    if next.is_none() {
                        let inline =
                            leaf.kind() == SyntaxKind::Space && !leaf.leaf_text().contains('\n');
                        return if inline { target } else { from };
                    }
                    if leaf.kind() == SyntaxKind::Space && !leaf.leaf_text().contains('\n') {
                        return target;
                    }
                    pos = target;
                }
                kind if is_marker(kind) => return skip_markers(&root, pos),
                _ => match code_around(&leaf) {
                    Some(code) if code.start <= pos && code.end > pos && code.start >= origin => {
                        // A note or a formula at the edges of a paragraph: before and after
                        // it there is a place, as with a letter.
                        let in_line =
                            before(&root, code.end).is_some_and(|l| ends_in_line(self.text(), &l));
                        if in_line && self.text()[from..code.start].contains('\n') {
                            return code.start;
                        }
                        if let Some(first) = stops(self.text(), &root, &code).first() {
                            let start = first_place(&root, first);
                            let on = !first.is_empty()
                                && (starting_at(&root, start).is_some()
                                    || self.starts_code(&root, start));
                            if on {
                                (pos, origin) = (start, start);
                                continue;
                            }
                            return start;
                        }
                        pos = self.end_of_code_line(&root, &code).unwrap_or(code.end);
                        // Inline code: stop right after it.
                        let rest = &self.text()[pos..];
                        if !rest.is_empty() && (in_line || !rest.starts_with('\n')) {
                            return pos;
                        }
                        if rest.trim().is_empty() {
                            let end = match self.is_statement_at(&code) {
                                true => from,
                                false => pos,
                            };
                            return self.after_last_block().unwrap_or(end);
                        }
                    }
                    Some(code) => match self.next_stop(&root, origin, true) {
                        Some(Some(cell)) => return cell,
                        // Out of the table.
                        Some(None) if !self.text()[code.end..].trim().is_empty() => {
                            (pos, origin) = (code.end, code.end);
                        }
                        Some(None) => return self.after_last_block().unwrap_or(from),
                        // Out of a note, or of the text given to another command.
                        None => {
                            pos = code.end;
                            if !is_after_block(&root, pos) && !self.is_statement_at(&code) {
                                return pos;
                            }
                            if self.text()[pos..].trim().is_empty() {
                                return self.after_last_block().unwrap_or(from);
                            }
                        }
                    },
                    None => pos = end,
                },
            }
        }
    }

    /// Never before the first text: only rules and comments are there.
    fn step_left(&self, from: usize) -> usize {
        let pos = self.left_of(from);
        let first = self.first_position();
        if pos <= first && first <= from {
            // Then above what comes before all the words.
            match self.before_first_block() {
                Some(above) if from == first || pos < first && from == above => above,
                _ => first,
            }
        } else {
            pos
        }
    }

    fn left_of(&self, from: usize) -> usize {
        let root = LinkedNode::new(self.source.root());
        let mut pos = from;
        let mut origin = from;
        loop {
            if let Some(tail) = label_to_pass(&root, pos).filter(|t| t.start < pos) {
                pos = tail.start;
                continue;
            }
            if let Some(w) = opened_at(&root, pos) {
                pos = w.outer.start;
                continue;
            }
            if let Some(w) = ending_at(&root, pos) {
                pos = w.inner.end;
                if self.text()[pos..from].contains('\n')
                    && before(&root, pos).as_ref().is_some_and(is_textual)
                    && from != w.outer.end
                {
                    return pos;
                }
                continue;
            }
            let Some(leaf) = before(&root, pos) else {
                return from;
            };
            let start = leaf.offset();
            if leaf.parent_kind() == Some(SyntaxKind::Raw)
                && let Some(raw) = raw::raw_at(&root, pos)
                && pos >= raw.inner.start
            {
                if pos > raw.inner.end && (raw.block || self.text()[pos..from].contains('\n')) {
                    return raw.inner.end;
                }
                match raw.step(self.text(), pos, false) {
                    Some(next) if !raw.block && next == raw.inner.start => return raw.outer.start,
                    Some(next) => return next,
                    None => {
                        (pos, origin) = (raw.outer.start, raw.outer.start);
                        continue;
                    }
                }
            }
            // The colon of a term is not on the page: from the description to the term.
            let colon = match leaf.kind() {
                SyntaxKind::Space => before(&root, start),
                _ => Some(leaf.clone()),
            };
            if let Some(colon) = colon.filter(is_term_colon)
                && !self.text()[colon.offset()..from].contains('\n')
            {
                return colon.offset();
            }
            if is_textual(&leaf) {
                let crossed_break = self.text()[pos..from].contains('\n');
                if crossed_break {
                    return pos;
                }
                return match leaf.kind() {
                    SyntaxKind::Text | SyntaxKind::Link => {
                        let head = &self.text()[start..pos];
                        pos - head.graphemes(true).next_back().map_or(0, str::len)
                    }
                    _ => start,
                };
            }
            if let Some(sign) = before(&root, start)
                && sign.kind() == SyntaxKind::Linebreak
                && leaf.kind() == SyntaxKind::Space
                && !self.text()[pos..from].contains('\n')
            {
                // A line break is crossed like a character.
                return sign.offset();
            }
            if self.is_hidden(&root, &leaf) && marker_before(&root, &leaf).is_none() {
                pos = start;
                continue;
            }
            match leaf.kind() {
                SyntaxKind::Space if marker_before(&root, &leaf).is_some() => {
                    let marker = marker_before(&root, &leaf).expect("checked");
                    if self.text()[pos..from].contains('\n') {
                        // An empty heading or item: stop in it.
                        return pos;
                    }
                    pos = marker.offset();
                }
                SyntaxKind::Space if !leaf.leaf_text().contains('\n') => {
                    if self.text()[pos..from].contains('\n') {
                        // Between a rule and the comment on its line there is no text.
                        let code = before(&root, start).and_then(|l| match l.kind() {
                            SyntaxKind::Semicolon => code_around(&before(&root, l.offset())?),
                            _ => code_around(&l),
                        });
                        if code.is_some_and(|c| self.end_of_code_line(&root, &c).is_some()) {
                            pos = start;
                            continue;
                        }
                        return pos;
                    }
                    // Seen in the same place as the end of the table or formula above.
                    if ends_alone(&root, start) {
                        pos = start;
                        continue;
                    }
                    return start;
                }
                SyntaxKind::Space | SyntaxKind::Parbreak | SyntaxKind::Linebreak => pos = start,
                kind if is_marker(kind) => pos = start,
                _ => match code_around(&leaf) {
                    Some(code) if code.end > origin => match self.next_stop(&root, origin, false) {
                        Some(Some(cell)) => return cell,
                        // A quote can be in a cell: from there on it is the cell that counts.
                        Some(None) => (pos, origin) = (code.start, code.start),
                        None => {
                            pos = code.start;
                            if !starts_block(&root, pos) && !self.is_statement_at(&code) {
                                return pos;
                            }
                        }
                    },
                    Some(code) if code.end >= pos && code.start < pos => {
                        if code.end == pos
                            && self.text()[pos..from].contains('\n')
                            && ends_in_line(self.text(), &leaf)
                        {
                            return pos;
                        }
                        if let Some(last) = stops(self.text(), &root, &code).last() {
                            if !last.is_empty() && is_after_block(&root, last.end) {
                                (pos, origin) = (last.end, last.end);
                                continue;
                            }
                            return last.end;
                        }
                        pos = code.start;
                        // Before a note or a formula, also at the start of a line.
                        let first = after(&root, pos + 1).and_then(|l| ancestor_call(&l, pos + 1));
                        let alone = first.is_some_and(|c| is_block_call(&c));
                        let head = &self.text()[..pos];
                        if (!alone || !(head.is_empty() || head.ends_with('\n')))
                            && !self.text()[code.end..from].contains('\n')
                        {
                            return pos;
                        }
                    }
                    Some(_) => return from,
                    None if start < pos => pos = start,
                    None => return from,
                },
            }
        }
    }

    /// Whether a rule, a table, a space or the like starts at `pos`: a line of its own.
    fn starts_code(&self, root: &LinkedNode, pos: usize) -> bool {
        starts_block(root, pos)
            || after(root, pos)
                .filter(|l| l.kind() == SyntaxKind::Hash && l.offset() == pos)
                .and_then(|l| code_around(&l))
                .is_some_and(|code| {
                    self.is_statement_at(&code) || self.text()[code].starts_with("#v(")
                })
    }

    /// Where the line of a rule, a definition or a table ends, when only spaces and comments
    /// follow it there.
    fn end_of_code_line(&self, root: &LinkedNode, code: &Range<usize>) -> Option<usize> {
        let space = self.text()[code.clone()].starts_with("#v(");
        if !space && !self.is_statement_at(code) && !is_after_block(root, code.end) {
            return None;
        }
        let mut end = code.end;
        while let Some(leaf) = after(root, end).filter(|l| l.offset() >= end) {
            let blank = leaf.kind() == SyntaxKind::Space && !leaf.leaf_text().contains('\n');
            let comment = matches!(
                leaf.kind(),
                SyntaxKind::LineComment | SyntaxKind::BlockComment
            );
            if !blank && !comment {
                break;
            }
            end = leaf.range().end;
        }
        let rest = &self.text()[end..];
        (rest.is_empty() || rest.starts_with('\n')).then_some(end)
    }

    /// Whether the code is a rule or a definition, which is not a place in the text.
    fn is_statement_at(&self, code: &Range<usize>) -> bool {
        after(&LinkedNode::new(self.source.root()), code.start + 1)
            .and_then(|l| ancestor(&l, is_statement))
            .is_some_and(|n| n.offset() == code.start + 1)
    }

    /// From a table cell, a caption or a quote, the place in the next or in the previous
    /// one of the same code; an inner `None` if there are no more.
    fn next_stop(&self, root: &LinkedNode, pos: usize, forward: bool) -> Option<Option<usize>> {
        let mut node = before(root, pos)?;
        while node.kind() != SyntaxKind::ContentBlock
            || node.range().end <= pos
            || node
                .parent()
                .and_then(|p| p.parent())
                .is_some_and(|c| wrapper(c).is_some())
        {
            node = node.parent()?.clone();
        }
        let all = stops(self.text(), root, &code_around(&node)?);
        let here = all.iter().position(|s| {
            s.start <= pos && pos < node.range().end && s.start == node.offset() + 1
        })?;
        Some(if forward {
            all.get(here + 1).map(|s| first_place(root, s))
        } else {
            here.checked_sub(1).map(|i| all[i].end)
        })
    }

    // --------------------------------------------------------------- editing

    /// Types text as the user means it: characters special to Typst are escaped.
    pub fn insert(&mut self, typed: &str) -> Outcome {
        if let Some(result) = self.raw_insert(typed, true) {
            return result;
        }
        if self.selection().is_some() {
            self.as_one_step(|d| {
                d.delete_selected(true)?;
                match d.insert(typed) {
                    // A space next to another one is not written, but the words go away.
                    Err(Refusal::Nothing) => {
                        d.set_caret(d.caret, false);
                        Ok(())
                    }
                    other => other,
                }
            })?;
            // The letters that follow are undone together with it.
            if let Some(last) = self.undo.last_mut() {
                last.typing = true;
            }
            return Ok(());
        }
        self.pass_marker();
        self.pass_comment();
        if self.is_after_block_or_rule() {
            return self.as_one_step(|d| {
                d.start_paragraph()?;
                d.insert(typed)
            });
        }
        // Before a table or the like that starts the line: a paragraph of its own.
        if self.is_before_block() {
            return self.as_one_step(|d| {
                d.part_from_block()?;
                d.insert(typed)
            });
        }
        let mut result = Ok(());
        for (i, line) in typed.split('\n').enumerate() {
            if i > 0 {
                result = self.enter();
            }
            for ch in line.chars().filter(|c| !c.is_control()) {
                result = self.insert_char(ch);
            }
        }
        result
    }

    /// What is written right after a comment would be a part of it: the caret goes on the
    /// next line.
    fn pass_comment(&mut self) {
        let root = LinkedNode::new(self.source.root());
        if self.text()[self.caret..].starts_with('\n')
            && before(&root, self.caret).is_some_and(|l| l.kind() == SyntaxKind::LineComment)
        {
            self.caret += 1;
            self.anchor = self.caret;
        }
        // Nor does it go before one that starts the line: the words are under it.
        let mut pos = self.caret;
        while starts_line(&root, pos)
            && let Some(comment) = after(&root, pos)
                .filter(|l| l.offset() == pos && l.kind() == SyntaxKind::LineComment)
            && self.text()[comment.range().end..].starts_with('\n')
        {
            pos = comment.range().end + 1;
        }
        if pos > self.caret && after(&root, pos).as_ref().is_some_and(is_textual) {
            (self.caret, self.anchor) = (pos, pos);
        }
    }

    fn insert_char(&mut self, ch: char) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        // After the hard space of a line that is empty now: what is typed takes its place.
        if let Some(line) = empty_line(&root, self.caret).filter(|l| l.end == self.caret) {
            (self.caret, self.anchor) = (line.start, line.start);
        }
        let pos = self.caret;
        let left = before(&root, pos);

        if in_code(&root, pos) {
            return Err(Refusal::Code);
        }

        if ch == ' ' {
            // Typst merges spaces: a second one would be invisible.
            let mut start = pos;
            while let Some(w) = opened_at(&root, start) {
                start = w.outer.start;
            }
            if self.text()[..start].ends_with([' ', '\t', '\n'])
                || starts_line(&root, start)
                || before(&root, start).is_some_and(|l| self.space_around(&l).is_some())
            {
                return Err(Refusal::Nothing);
            }
            // Before another space it is needed: a word may be about to follow.
        }

        // It must not be the first sign of the comment that comes after it.
        if ch == '/' && after(&root, pos).is_some_and(|l| l.offset() == pos && is_comment(l.kind()))
        {
            return self.commit(vec![Edit::new(pos..pos, "\\/")], Some(pos + 2), true);
        }

        // `…/Name_(place)`: with its pair, the bracket is a part of the address.
        if ch == ')'
            && let Some(sign) = bracket_in_address(&self.text()[..pos])
        {
            let edits = vec![Edit::new(sign..sign + 1, ""), Edit::new(pos..pos, ")")];
            return self.commit(edits, Some(pos), true);
        }

        let mut text = self.escaped(ch, pos, left.as_ref());
        if left
            .as_ref()
            .is_some_and(|l| l.kind() == SyntaxKind::Linebreak || is_marker(l.kind()))
        {
            text.insert(0, ' ');
        }
        // An empty line starts where the others of its block do only when it is written.
        let blank = |c: Option<char>| c.is_none_or(|c| c == '\n');
        if blank(self.text()[..pos].chars().next_back()) && blank(self.text()[pos..].chars().next())
        {
            text.insert_str(0, &self.block_indent(&root, pos));
        }
        let caret = pos + text.len();
        // The first character takes the place of what keeps an empty line open, also
        // when bold or another format was turned on there.
        let outer = wrappers_at(&root, pos)
            .into_iter()
            .take_while(|w| w.inner.is_empty() && self.is_format(w))
            .last()
            .map_or(pos..pos, |w| w.outer);
        let link_end = left
            .filter(|l| l.kind() == SyntaxKind::Link && pos < l.range().end)
            .map(|l| l.range().end);
        let edits = match self.empty_line_after(&root, &outer) {
            Some(line) if line.start == pos => vec![Edit::new(line, text.clone())],
            Some(line) => vec![Edit::new(pos..pos, text.clone()), Edit::new(line, "")],
            None if needless_escape(&self.text()[..pos], ch) => vec![
                Edit::new(pos - 2..pos - 1, ""),
                Edit::new(pos..pos, text.clone()),
            ],
            None => vec![Edit::new(pos..pos, text.clone())],
        };
        let caret = if edits.len() == 2 && edits[0].text.is_empty() {
            caret - 1
        } else {
            caret
        };
        let result = self.commit(edits, Some(caret), true);
        // What ends an address in the middle leaves the rest of it as simple text.
        if result == Err(Refusal::Invalid)
            && let Some(end) = link_end
        {
            for sign in self.text()[pos..end].chars() {
                if "\\*_#$`<@~[]".contains(sign) {
                    text.push('\\');
                }
                text.push(sign);
            }
            return self.commit(vec![Edit::new(pos..end, text)], Some(caret), true);
        }
        result
    }

    /// Whether nothing else is written on the line of the file.
    fn is_line_over(&self, pos: usize) -> bool {
        let rest = self.text()[pos..].trim_start_matches(' ');
        rest.is_empty() || rest.starts_with('\n')
    }

    /// The spaces before the paragraphs of the command around `pos`, if its words are on
    /// lines of their own.
    fn block_indent(&self, root: &LinkedNode, pos: usize) -> String {
        let around = content_around(root, &(pos..pos));
        let words = &self.text()[around.range()];
        if around.parent().is_none() || !words.starts_with('\n') {
            return String::new();
        }
        let line = words.lines().find(|line| !line.trim().is_empty());
        let line = line.unwrap_or_default();
        line[..line.len() - line.trim_start_matches(' ').len()].to_owned()
    }

    /// The mark of the empty line right after `range`, which is alone with it.
    fn empty_line_after(&self, root: &LinkedNode, range: &Range<usize>) -> Option<Range<usize>> {
        if range.is_empty() {
            return empty_line(root, range.start);
        }
        let mark = after(root, range.end).filter(is_line_mark)?;
        (starts_line(root, range.start) && ends_line(root, mark.range().end)).then(|| mark.range())
    }

    /// Writing before the sign of a heading or of an item would break it.
    fn pass_marker(&mut self) {
        let root = LinkedNode::new(self.source.root());
        if after(&root, self.caret).is_some_and(|l| is_marker(l.kind()) && l.offset() == self.caret)
        {
            self.caret = skip_markers(&root, self.caret);
            self.anchor = self.caret;
        }
    }

    /// Whether what is written at the caret needs a paragraph of its own.
    fn is_after_block_or_rule(&self) -> bool {
        let root = LinkedNode::new(self.source.root());
        let rule = || {
            let leaf = before(&root, self.caret)?;
            let rule = ancestor(&leaf, is_statement)?;
            (rule.range().end == self.caret || leaf.kind() == SyntaxKind::Semicolon).then_some(())
        };
        is_after_block(&root, self.caret) || rule().is_some()
    }

    /// Gets ready to write at the caret: under a table a new paragraph starts, and an
    /// empty line loses its mark.
    fn start_paragraph(&mut self) -> Outcome {
        self.pass_marker();
        if self.is_after_block_or_rule() {
            let at = self.caret;
            self.commit(vec![Edit::new(at..at, "\n\n")], Some(at + 2), false)?;
            // In a file with an error the code can go on: a string without its end.
            return match self.is_after_block_or_rule() {
                true => Err(Refusal::Code),
                false => Ok(()),
            };
        }
        let line = empty_line(&LinkedNode::new(self.source.root()), self.caret);
        match line {
            Some(line) => {
                let caret = line.start;
                self.commit(vec![Edit::new(line, "")], Some(caret), false)
            }
            None => Ok(()),
        }
    }

    fn escaped(&self, ch: char, pos: usize, left: Option<&LinkedNode>) -> String {
        // Letters written in the middle of `http://` undo the address.
        let in_address = |l: &LinkedNode| {
            l.kind() == SyntaxKind::Link && self.text()[l.offset()..pos].contains("://")
        };
        // The comma at the end is not of the address, until something follows it.
        let last_sign = |l: &LinkedNode| {
            ends_address(&l.leaf_text()[..pos.min(l.range().end) - l.offset()])
                && l.prev_leaf()
                    .is_some_and(|p| p.range().end == l.offset() && in_address(&p))
        };
        let in_link = left.is_some_and(|l| in_address(l) || last_sign(l));
        let after_code = left.is_some_and(|l| {
            !is_textual(l)
                && l.kind() != SyntaxKind::RefMarker
                && l.parent_kind() != Some(SyntaxKind::Markup)
                && !l.kind().is_trivia()
                && !matches!(
                    l.kind(),
                    SyntaxKind::Star | SyntaxKind::Underscore | SyntaxKind::LeftBracket
                )
                && !is_marker(l.kind())
        });
        let head = &self.text()[..pos];
        let mut start = head.rfind(['\n', '[']).map_or(0, |i| i + 1);
        let root = LinkedNode::new(self.source.root());
        // The words start after the signs of a list and of the formats.
        loop {
            let blank = head[start..].len() - head[start..].trim_start().len();
            let Some(leaf) = after(&root, start + blank).filter(|l| l.range().end <= pos) else {
                break;
            };
            start = match leaf.kind() {
                kind if is_marker(kind) => skip_markers(&root, leaf.offset()).min(pos),
                SyntaxKind::Star | SyntaxKind::Underscore => leaf.range().end,
                _ => break,
            };
        }
        // At the start of a format, which may become a function with its own lines.
        // An address goes on up to the next space, code included.
        let swallows = |c: char| "#*_[$`<@\\".contains(c);
        if ch == '/'
            && line_before_address(head)
            && self.text()[pos..]
                .split(char::is_whitespace)
                .next()
                .is_some_and(|word| word.contains(swallows))
        {
            return "\\/".into();
        }
        let line = if opened_at(&root, pos).is_some() {
            ""
        } else {
            &head[start..]
        };
        let mut next = self.text()[pos..].chars();
        let field = next.next().is_some_and(|c| c.is_alphabetic() || c == '_');
        if ch == '.' && after_code && !field {
            return ".".into();
        }
        escape(ch, line, in_link, after_code)
    }

    /// Enter: new paragraph, new list item, or end of the list.
    pub fn enter(&mut self) -> Outcome {
        if let Some(result) = self.raw_enter() {
            return result;
        }
        if self.selection().is_some() {
            return self.as_one_step(|d| {
                d.delete_selection()?;
                d.enter()
            });
        }
        // The format of the last words goes on in the new paragraph.
        let (open, close) = self.formats_at_end();
        if !open.is_empty() {
            return self.as_one_step(|d| {
                d.drop_unused_format();
                d.enter_plain()?;
                let caret = d.caret + open.len();
                let edit = Edit::new(d.caret..d.caret, open + &close);
                d.commit(vec![edit], Some(caret), false)
            });
        }
        self.enter_plain()
    }

    fn enter_plain(&mut self) -> Outcome {
        self.pass_marker();
        let root = LinkedNode::new(self.source.root());
        if in_code(&root, self.caret) {
            return Err(Refusal::Code);
        }

        // After a caption the text goes on under the figure.
        if let Some(end) = self.end_of_caption(&root) {
            let mut end = end;
            let rest = &self.text()[end..];
            if let Some(label) = after(&root, end + rest.len() - rest.trim_start_matches(' ').len())
                && label.kind() == SyntaxKind::Label
            {
                end = label.range().end;
            }
            return self.commit(vec![Edit::new(end..end, "\n\n")], Some(end + 2), false);
        }

        // At the end of a heading the label stays with it.
        let words_end =
            wrappers_at(&root, self.caret)
                .into_iter()
                .fold(self.caret, |end, w| match w.inner.end == end {
                    true => w.outer.end,
                    false => end,
                });
        if let Some(tail) = label_of_heading(&root, words_end).filter(|t| t.start == words_end) {
            let edit = Edit::new(tail.end..tail.end, "\n\n");
            return self.commit(vec![edit], Some(tail.end + 2), false);
        }

        // Leave the formatting we are at the edge of; split the one we are inside of.
        let mut pos = self.caret;
        let mut close = String::new();
        let mut open = String::new();
        // Where the formats that are split begin: they hide the item or the heading.
        let mut outside = None;
        let mut divided = pos;
        let slash = self.text()[..pos].ends_with('/') && !self.text()[..pos].ends_with("\\/");
        if slash && wrappers_at(&root, pos).iter().any(|w| w.inner.end > pos) {
            // With the sign that closes the bold it would start a comment.
            return self.as_one_step(|d| {
                d.commit(vec![Edit::new(pos - 1..pos, "\\/")], Some(pos + 1), false)?;
                d.enter()
            });
        }
        let slash = self.text()[pos..].starts_with('/');
        let bold =
            |w: &Wrapper| w.inner.start < pos && self.text()[w.outer.clone()].starts_with('*');
        if slash && wrappers_at(&root, pos).iter().any(bold) {
            // With the sign that opens it, it would end one.
            return self.as_one_step(|d| {
                d.commit(vec![Edit::new(pos..pos + 1, "\\/")], Some(pos), false)?;
                d.enter()
            });
        }
        for w in wrappers_at(&root, self.caret) {
            // The alignment goes on in the new paragraph, inside the same command.
            let in_block = || {
                after(&root, w.outer.start).is_some_and(|l| ancestor(&l, is_marked_block).is_some())
            };
            // So do the paragraphs of a box, that would be divided in two.
            let words = &self.text()[w.inner.clone()];
            let boxed = words.starts_with('\n')
                && !self.is_format(&w)
                && !self.text()[w.outer.start..].starts_with("#par(");
            if (boxed || self.text()[w.outer.start..].starts_with("#align(")) && !in_block() {
                break;
            }
            // Nor does that of justified lines stop, but it takes one paragraph only.
            let goes_on = self.text()[w.outer.start..].starts_with("#par(");
            if close.is_empty() && pos == w.inner.end && !goes_on {
                pos = w.outer.end;
            } else if close.is_empty() && pos == w.inner.start {
                pos = w.outer.start;
            } else {
                close.push_str(&self.text()[w.inner.end..w.outer.end]);
                open.insert_str(0, &self.text()[w.outer.start..w.inner.start]);
                divided = w.outer.start;
                outside = Some(&w)
                    .filter(|w| !self.text()[w.inner.clone()].contains("\n\n"))
                    .and_then(|w| after(&root, w.outer.start));
            }
        }

        let left = before_blank(&root, pos);
        let marker = left.as_ref().and_then(|l| marker_before(&root, l));
        let item = [marker, left, after(&root, pos), outside.clone()]
            .into_iter()
            .flatten()
            .find_map(|leaf| {
                block_around(&leaf, |k| is_marked_block(k) && k != SyntaxKind::Heading)
            });

        if let Some(item) = item
            && let Some(marker) = item.children().find(|c| is_marker(c.kind()))
        {
            let body_start = skip_markers(&root, marker.offset());
            // A term needs its colon: the rest of a description is a paragraph.
            if item.kind() == SyntaxKind::TermItem
                && item
                    .children()
                    .find(|c| c.kind() == SyntaxKind::Colon)
                    .is_some_and(|colon| colon.offset() < pos)
            {
                return self.split(pos, &format!("{close}\n\n{open}"));
            }
            let mut words = body_start.min(item.range().end)..item.range().end;
            let mut end = self.caret;
            // Also with a colour or the like that was turned on there.
            while let Some(w) = wrappers_at(&root, self.caret).into_iter().find(|w| {
                let lines = self.text()[w.outer.start..].starts_with("#par(");
                w.outer == words && (self.is_format(w) || lines)
            }) {
                end = end.max(w.outer.end);
                words = w.inner;
            }
            // The items inside an empty one stay, one level up when it leaves the list.
            let inner = body(&item)
                .and_then(|b| b.children().find(|c| ListKind::of(c.kind()).is_some()))
                .filter(|c| {
                    self.text()[body_start.min(c.offset())..c.offset()]
                        .trim()
                        .is_empty()
                });
            if let Some(inner) = inner {
                if self.is_inner_item(&root) {
                    return self.change_level(false);
                }
                let text = self.text();
                let line = |at: usize| text[..at].rfind('\n').map_or(0, |i| i + 1);
                let column = |at: usize| at - line(at);
                let first = line(inner.offset());
                let deep = column(inner.offset()).saturating_sub(column(marker.offset()));
                let mut edits = vec![Edit::new(marker.offset()..first, "\n\n")];
                let mut at = first;
                for part in text[first..item.range().end].split_inclusive('\n') {
                    let spaces = part.len() - part.trim_start_matches(' ').len();
                    edits.push(Edit::new(at..at + spaces.min(deep), ""));
                    at += part.len();
                }
                return self.commit(edits, Some(marker.offset() + 1), false);
            }
            if self.text()[words].trim().is_empty() {
                // Empty item: up one level, or the list ends here.
                let line = self.text()[..marker.offset()].trim_end_matches(' ').len();
                let line = match self.text()[..line].ends_with('\n') {
                    true => line,
                    false => marker.offset(),
                };
                let edit = Edit::new(line..body_start.max(end), "\n");
                let caret = line + 1;
                if self.change_level(false).is_ok() {
                    return Ok(());
                }
                return self.commit(vec![edit], Some(caret), false);
            }
            let line = self.text()[..marker.offset()]
                .rfind('\n')
                .map_or(0, |i| i + 1);
            let indent: String = self.text()[line..marker.offset()]
                .chars()
                .map(|c| if c.is_whitespace() { c } else { ' ' })
                .collect();
            let sign = match marker.leaf_text().strip_suffix('.').map(str::parse::<u64>) {
                Some(Ok(n)) => format!("{}.", n.saturating_add(1)),
                _ => marker.leaf_text().to_string(),
            };
            // Both halves of a term have a colon.
            let colon = match item.kind() {
                SyntaxKind::TermItem => ":",
                _ => "",
            };
            let lead = format!("{close}{colon}\n{indent}{sign} {open}");
            return self.split(pos, &lead);
        }

        // Typst has no empty paragraphs: a hard space alone keeps the line.
        // At the start of a heading it goes down, and the line left above is one too.
        let title = before(&root, pos)
            .and_then(|l| marker_before(&root, &l))
            .filter(|m| m.kind() == SyntaxKind::HeadingMarker);
        if let Some(marker) = title
            && close.is_empty()
        {
            let sign = &self.text()[marker.offset()..pos];
            let empty = ends_line(&root, pos);
            let next = if empty { "" } else { sign };
            let line = format!("{EMPTY_LINE}\n\n{next}");
            let caret = pos + line.len();
            return self.commit(vec![Edit::new(pos..pos, line)], Some(caret), false);
        }
        if starts_line(&root, pos) && close.is_empty() {
            let indent = match self.is_line_over(pos) {
                true => String::new(),
                false => self.block_indent(&root, pos),
            };
            if self.leave_quote().is_ok() {
                return Ok(());
            }
            let line = format!("{EMPTY_LINE}\n\n{indent}");
            let caret = pos + line.len();
            return self.commit(vec![Edit::new(pos..pos, line)], Some(caret), false);
        }
        // Both halves of a heading are one.
        let sign = [after(&root, pos), outside]
            .into_iter()
            .flatten()
            .find_map(|l| ancestor(&l, |k| k == SyntaxKind::Heading))
            .filter(|h| h.offset() < pos && !self.text()[pos..h.range().end].trim().is_empty())
            .map_or("", |h| {
                &self.text()[h.offset()..skip_markers(&root, h.offset())]
            });
        // Nothing is before a line that is still empty.
        let indent = match self.is_line_over(pos) && open.is_empty() {
            true => String::new(),
            false => self.block_indent(&root, divided),
        };
        self.split(pos, &format!("{close}\n\n{indent}{sign}{open}"))
    }

    /// The formats at the caret, if it is at the end of a paragraph: how they open and how
    /// they close. What follows a heading is normal text.
    fn formats_at_end(&self) -> (String, String) {
        let root = LinkedNode::new(self.source.root());
        let (mut open, mut close) = (String::new(), String::new());
        let mut end = self.caret;
        for w in wrappers_at(&root, self.caret) {
            if w.inner.end != end || !self.is_format(&w) {
                break;
            }
            open.insert_str(0, &self.text()[w.outer.start..w.inner.start]);
            close.push_str(&self.text()[w.inner.end..w.outer.end]);
            end = w.outer.end;
        }
        let rest = self.text()[end..].trim_start_matches(' ');
        let last = rest.is_empty() || rest.starts_with(']') || {
            let at = self.text().len() - rest.len();
            ends_line(&root, end) || ends_paragraph(&root, at)
        };
        match last && self.heading_level() == 0 {
            true => (open, close),
            false => Default::default(),
        }
    }

    fn split(&mut self, pos: usize, lead: &str) -> Outcome {
        // The label after the last words is theirs, not of the new paragraph.
        if let Some(end) = self.last_label(pos) {
            let edit = Edit::new(end..end, lead);
            return self.commit(vec![edit], Some(end + lead.len()), false);
        }
        // Spaces around the break would only be noise in the file.
        let rest = &self.text()[pos..];
        let spaces = rest.len() - rest.trim_start_matches(' ').len();
        let caret = pos + lead.len();
        let start = pos + spaces;
        // What would start a heading or a list on the new line was only a sign.
        let root = LinkedNode::new(self.source.root());
        let text = after(&root, start).filter(|l| l.kind() == SyntaxKind::Text);
        // What was in the middle of an address is not one any more.
        if let Some(link) = after(&root, start)
            .filter(|l| l.kind() == SyntaxKind::Link && l.offset() < start)
            .map(|l| l.range())
        {
            let rest = escape_all(&self.text()[start..link.end]);
            let edit = Edit::new(pos..link.end, format!("{lead}{rest}"));
            return self.commit(vec![edit], Some(caret), false);
        }
        let line = self.text()[start..].split('\n').next().unwrap_or_default();
        let sign = text
            .and_then(|_| sign_at_start(line))
            .map_or("", |end| &line[..end]);
        let last = sign.len().saturating_sub(1);
        let slash = if sign.is_empty() { "" } else { "\\" };
        let new = format!("{lead}{}{slash}{}", &sign[..last], &sign[last..]);
        let edit = Edit::new(pos..start + sign.len(), new);
        self.commit(vec![edit], Some(caret), false)
    }

    /// Where the label ends that is all there is after `pos` in its paragraph.
    fn last_label(&self, pos: usize) -> Option<usize> {
        let root = LinkedNode::new(self.source.root());
        let rest = &self.text()[pos..];
        let start = pos + rest.len() - rest.trim_start_matches(' ').len();
        let label = after(&root, start).filter(|l| {
            l.kind() == SyntaxKind::Label
                && l.offset() == start
                && l.parent_kind() == Some(SyntaxKind::Markup)
        })?;
        let end = label.range().end;
        let words = before(&root, start).is_some_and(|l| {
            !matches!(l.kind(), SyntaxKind::LeftBracket | SyntaxKind::Parbreak)
                && !is_marker(l.kind())
        });
        (words && self.text()[end..].starts_with(['\n', ']']) || words && end == self.text().len())
            .then_some(end)
    }

    /// Shift+Enter: line break inside the paragraph.
    pub fn line_break(&mut self) -> Outcome {
        if self.in_raw() == Some(true) {
            return self.enter();
        }
        if self.selection().is_some() {
            return self.as_one_step(|d| {
                d.delete_selection()?;
                d.line_break()
            });
        }
        let pos = self.caret;
        let root = LinkedNode::new(self.source.root());
        if in_code(&root, pos) {
            return Err(Refusal::Code);
        }
        // A title and an item end with their line: what follows stays on the same one.
        let one_line = self.heading_level() > 0
            || self.item_at(&root, pos).is_some()
            || before_blank(&root, pos)
                .is_some_and(|l| block_around(&l, |k| k == SyntaxKind::TermItem).is_some());
        let space = if self.text()[..pos].ends_with([' ', '\n', '[']) || pos == 0 {
            ""
        } else {
            " "
        };
        let glue = format!("{space}\\{}", if one_line { " " } else { "\n" });
        let caret = pos + glue.len();
        self.commit(vec![Edit::new(pos..pos, glue)], Some(caret), false)
    }

    /// Backspace.
    pub fn backspace(&mut self) -> Outcome {
        if self.selection().is_none()
            && let Some(outcome) = self.take_back_break().or_else(|| self.join_block_above())
        {
            return outcome;
        }
        self.backspace_one()
    }

    /// Right after Enter or Shift+Enter, Backspace gives back the words as they were, with
    /// the space that was between them.
    fn take_back_break(&mut self) -> Option<Outcome> {
        let last = self.undo.last()?;
        let place = last.before.0;
        let is_break = last.new.contains('\n') || last.new.starts_with([' ', '\\']);
        // The formats of the words are closed and opened again.
        let formats = last.new.split_once("\n\n").is_some_and(|(close, open)| {
            let close = close.trim_start_matches([']', '*', '_', ' ']);
            let open = open.trim_start_matches(' ');
            close.is_empty() && open.starts_with('#') && open.ends_with(['[', '*', '_'])
        });
        if last.after != (self.caret, self.caret)
            || last.before.1 != place
            || !last.old.trim().is_empty()
            || last.old.contains('\n')
            || !is_break
            || last.new.contains(char::is_alphanumeric) && !formats
            || last.new.trim().is_empty() && !last.new.contains('\n')
        {
            return None;
        }
        let end = last.start + last.new.len();
        let root = LinkedNode::new(self.source.root());
        let marker = before(&root, end).and_then(|l| match is_marker(l.kind()) {
            true => Some(l),
            false => marker_before(&root, &l),
        });
        // An item becomes a paragraph first.
        if marker.is_some_and(|m| m.kind() != SyntaxKind::HeadingMarker) {
            return None;
        }
        let edit = Edit::new(last.start..end, last.old.clone());
        Some(self.commit(vec![edit], Some(place), false))
    }

    fn backspace_one(&mut self) -> Outcome {
        if let Some(result) = self.raw_delete(false) {
            return result;
        }
        if self.selection().is_some() {
            return self.delete_selection();
        }
        if let Some(outcome) = self.drop_empty_line(false) {
            return outcome;
        }
        if let Some(outcome) = self.drop_empty_note() {
            return outcome;
        }
        let root = LinkedNode::new(self.source.root());
        // The colon of a term is not on the page: from the description to the term.
        if let Some(colon) = self.colon_beside(&root, false) {
            self.set_caret(colon, false);
            return Ok(());
        }
        let mut pos = self.caret;
        if in_code(&root, pos) {
            return Err(Refusal::Code);
        }
        loop {
            if let Some(w) = opened_at(&root, pos) {
                if w.inner.is_empty() {
                    // It cannot be seen: what is before it goes too.
                    return self.as_one_step(|d| {
                        d.commit(
                            vec![Edit::new(w.outer.clone(), "")],
                            Some(w.outer.start),
                            false,
                        )?;
                        let _ = d.backspace();
                        Ok(())
                    });
                }
                pos = w.outer.start;
                continue;
            }
            if let Some(w) = ending_at(&root, pos) {
                pos = w.inner.end;
                continue;
            }
            break;
        }
        let Some(leaf) = before(&root, pos) else {
            return Err(Refusal::Nothing);
        };
        let text = self.text();

        // At the start of a quote: it becomes normal text.
        if self
            .call_around("quote")
            .is_some_and(|(_, content)| text[content.start..pos].trim().is_empty())
        {
            return self.toggle_quote();
        }

        if is_textual(&leaf) {
            let start = match leaf.kind() {
                SyntaxKind::Text | SyntaxKind::Link => {
                    let head = &text[leaf.offset()..pos];
                    pos - head.graphemes(true).next_back().map_or(0, str::len)
                }
                _ => leaf.offset(),
            };
            return self.remove(start..pos);
        }

        if let Some(space) = self.space_around(&leaf)
            && space.end == pos
        {
            return self.remove(space);
        }

        // Start of a heading or item: it becomes a plain paragraph, or an item outside.
        let marker = if is_marker(leaf.kind()) {
            Some(leaf.clone())
        } else {
            marker_before(&root, &leaf)
        };
        if let Some(marker) = marker {
            // First goes the empty line above, if there is one.
            if let Some(line) = before(&root, marker.offset())
                .filter(|l| l.kind().is_trivia())
                .and_then(|l| empty_line(&root, l.offset()))
            {
                let line = line_start(&root, &line)..marker.offset();
                let caret = self.caret - line.len();
                return self.commit(vec![Edit::new(line, "")], Some(caret), false);
            }
            // One level up, as long as it is inside another item.
            if self.is_inner_item(&root) {
                return self.change_level(false);
            }
            let head = &text[..marker.offset()];
            let trimmed = head.trim_end_matches([' ', '\t']);
            let blank = trimmed.is_empty() || trimmed.ends_with("\n\n") || !trimmed.ends_with('\n');
            let glue = if blank { "" } else { "\n" };
            // The space before the sign was for the level of the item.
            let start = match blank {
                true => marker.offset(),
                false => trimmed.len(),
            };
            return self.commit(
                vec![Edit::new(start..pos, glue)],
                Some(start + glue.len()),
                false,
            );
        }

        if matches!(
            leaf.kind(),
            SyntaxKind::Space | SyntaxKind::Parbreak | SyntaxKind::Linebreak
        ) {
            let mut start = leaf.offset();
            let breaks = text[start..pos].contains('\n');
            if let Some(sign) = before(&root, start)
                && sign.kind() == SyntaxKind::Linebreak
                && !breaks
            {
                start = text[..sign.offset()].trim_end_matches(' ').len();
            }
            if breaks {
                // Joining with code would change its meaning.
                let previous = before(&root, start);
                if previous.as_ref().is_some_and(|p| is_comment(p.kind())) {
                    return self.join_past_comments(start, pos);
                }
                let joins_text = previous.as_ref().is_some_and(|p| {
                    is_textual(p)
                        || p.kind().is_trivia()
                        || ending_at(&root, start).is_some()
                        || is_marker(p.kind())
                        || p.kind() == SyntaxKind::Linebreak
                        || p.kind() == SyntaxKind::Label && label_of_heading(&root, start).is_some()
                        || ends_in_line(text, p)
                });
                if !joins_text {
                    return if previous.is_some() {
                        self.select_code(start)
                    } else {
                        Err(Refusal::Nothing)
                    };
                }
                if let Some(p) = previous
                    && p.kind() == SyntaxKind::Linebreak
                {
                    // The space before the sign was only for the sign.
                    start = text[..p.offset()].trim_end_matches(' ').len();
                }
                // An empty line goes away as a whole.
                if let Some(line) = empty_line(&root, start) {
                    start = line_start(&root, &line);
                } else if let Some(line) = empty_line(&root, pos) {
                    pos = line.end;
                }
            }
            return self.remove(start..pos);
        }
        self.select_code(pos)
    }

    /// Delete at the end of a paragraph over a quote takes in its first one. From the end of
    /// text in columns or across the page the caret goes to the paragraph that follows.
    fn join_block_below(&mut self) -> Option<Outcome> {
        let text = self.text();
        let origin = self.caret;
        for name in ["columns", "place"] {
            let Some((call, content)) = self.call_around(name) else {
                continue;
            };
            let place = name == "place" && !text[call.start..content.start].contains("scope");
            let below = text[call.end..].trim_start();
            let start = text.len() - below.len();
            if place || !self.ends_words(origin, content.end) || below.is_empty() {
                continue;
            }
            if text[call.end..start].contains('\n') {
                self.set_caret(start, false);
                return Some(Ok(()));
            }
        }
        let root = LinkedNode::new(self.source.root());
        let mut end = origin;
        while let Some(w) = closed_at(&root, end) {
            end = w.outer.end;
        }
        let start = end + text[end..].len() - text[end..].trim_start().len();
        if !text[end..start].contains("\n\n")
            || !text[start..].starts_with("#quote(")
            || empty_line(&root, origin).is_some()
        {
            return None;
        }
        let call = after(&root, start + 1).and_then(|l| ancestor_call(&l, start + 1))?;
        let content = body(&call)?;
        let found = blocks(text, &content, &(content.offset()..content.range().end));
        let first = found.first().filter(|b| !b.marked)?;
        if self.stands_alone(&root, first) {
            return None;
        }
        let words = text[first.start..first.end].to_owned();
        let edits = match found.get(1) {
            Some(next) => vec![
                Edit::new(origin..origin, words),
                Edit::new(first.start..next.start, ""),
            ],
            None => vec![
                Edit::new(origin..origin, words),
                Edit::new(end..call.range().end, ""),
            ],
        };
        Some(self.commit(edits, Some(origin), false))
    }

    /// Whether between `pos` and `end` there are only closed formats and a label.
    fn ends_words(&self, pos: usize, end: usize) -> bool {
        let root = LinkedNode::new(self.source.root());
        let mut last = pos;
        while let Some(w) = closed_at(&root, last).filter(|w| w.outer.end > last) {
            last = w.outer.end;
        }
        if let Some(tail) = label_to_pass(&root, last) {
            last = tail.end.max(last);
        }
        last <= end && self.text()[last..end].trim().is_empty()
    }

    /// After the formats that end at `pos`.
    fn past_formats(&self, root: &LinkedNode, mut pos: usize) -> usize {
        while let Some(w) = closed_at(root, pos).filter(|w| self.is_format(w)) {
            pos = w.outer.end;
        }
        pos
    }

    /// Delete with nothing to join: the caret goes to the words at `next`, or the table or
    /// the like that starts after `end` is selected. A second key deletes there.
    fn go_below(&mut self, end: usize, next: usize) -> Outcome {
        let below = self.text()[end..].trim_start();
        let start = self.text().len() - below.len();
        let root = LinkedNode::new(self.source.root());
        let alone = below.starts_with('#')
            && after(&root, start + 1)
                .and_then(|l| ancestor_call(&l, start + 1))
                .is_some_and(|c| is_block_call(&c) && !call_name_is(&c, "quote"));
        if alone {
            return self.select_code(start);
        }
        (self.caret, self.anchor) = (next, next);
        Ok(())
    }

    /// The paragraph under a quote joins it, as Delete does from its end. Text in columns
    /// or across the page is not selected as an object, where Backspace pressed again would
    /// take it away: the caret goes to its end.
    fn join_block_above(&mut self) -> Option<Outcome> {
        let root = LinkedNode::new(self.source.root());
        let mut start = self.caret;
        while let Some(w) = opened_at(&root, start) {
            // First goes a format with nothing in it.
            if w.inner.is_empty() {
                return None;
            }
            start = w.outer.start;
        }
        let end = self.text()[..start].trim_end().len();
        if !self.text()[end..start].contains('\n') {
            return None;
        }
        let bracket = before(&root, end).filter(|l| l.kind() == SyntaxKind::RightBracket)?;
        let call = bracket.parent()?.parent()?.parent().cloned()?;
        let name = call_name(&call).filter(|_| call.range().end == end)?;
        let content = body(&call)?.range();
        let words = self.text()[content.clone()].trim_end().len();
        let (origin, inside) = (self.caret, content.start + words);
        let paragraphs = name == "columns"
            || name == "place" && self.text()[call.offset()..inside].contains("scope");
        if name != "quote" && !paragraphs {
            return None;
        }
        self.set_caret(inside, false);
        if paragraphs {
            return Some(Ok(()));
        }
        let joined = self.delete_next();
        if joined.is_err() || self.selection().is_some() {
            (self.caret, self.anchor) = (origin, origin);
            return None;
        }
        if let Some(last) = self.undo.last_mut() {
            last.before = (origin, origin);
        }
        Some(Ok(()))
    }

    /// Joins the paragraph at `pos` to the one before the comments that end at `start`:
    /// they stay between the two, on lines of their own.
    fn join_past_comments(&mut self, start: usize, pos: usize) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let mut gaps: Vec<Range<usize>> = Vec::new();
        gaps.push(start..pos);
        let mut at = start;
        let previous = loop {
            let Some(leaf) = before(&root, at) else {
                return Err(Refusal::Nothing);
            };
            at = leaf.offset();
            match leaf.kind() {
                SyntaxKind::Space | SyntaxKind::Parbreak => gaps.push(leaf.range()),
                kind if is_comment(kind) => {}
                _ => break leaf,
            }
        };
        let end = previous.range().end;
        if !is_textual(&previous) && ending_at(&root, end).is_none() {
            return Err(Refusal::Nothing);
        }
        gaps.reverse();
        let edits: Vec<_> = gaps
            .into_iter()
            .filter(|gap| self.text()[gap.clone()].matches('\n').count() > 1)
            .map(|gap| Edit::new(gap, "\n"))
            .collect();
        if edits.is_empty() {
            // They are one paragraph already.
            self.set_caret(end, false);
            return Ok(());
        }
        let caret = shift(pos, &edits);
        self.commit(edits, Some(caret), false)
    }

    fn remove_page_break(&mut self, code: Range<usize>) -> Outcome {
        let text = self.text();
        let blank = |c: char| c.is_whitespace();
        let start = text[..code.start].trim_end_matches(blank).len();
        let end = text.len() - text[code.end..].trim_start_matches(blank).len();
        let gap = if start == 0 || end == text.len() {
            ""
        } else {
            "\n\n"
        };
        // The caret stays with the paragraph it was in.
        let caret = if self.caret >= code.end {
            start + gap.len()
        } else {
            start
        };
        self.commit(vec![Edit::new(start..end, gap)], Some(caret), false)
    }

    /// Selects the code that touches `pos`, so that a second key deletes it knowingly.
    /// Rules are not on the page: they cannot be seen, nor deleted by accident.
    fn select_code(&mut self, pos: usize) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let code = [before(&root, pos), after(&root, pos)]
            .into_iter()
            .flatten()
            .filter_map(|leaf| code_around(&leaf))
            .find(|c| c.start == pos || c.end == pos)
            .ok_or(Refusal::Code)?;
        // A page or column break is only a sign between two paragraphs.
        let sign = &self.text()[code.clone()];
        if sign.starts_with("#pagebreak(") || sign.starts_with("#colbreak(") {
            return self.remove_page_break(code);
        }
        let hash = usize::from(self.text()[code.start..].starts_with('#'));
        let rule = after(&root, code.start + hash)
            .is_some_and(|leaf| ancestor(&leaf, is_statement).is_some());
        if rule {
            return Err(Refusal::Code);
        }
        self.anchor = code.start;
        self.caret = code.end;
        Ok(())
    }

    /// Delete key.
    pub fn delete_forward(&mut self) -> Outcome {
        self.keeping_the_caret(Self::delete_next)
    }

    /// After Undo the caret is where the command was given, with nothing selected: what is
    /// typed next must not take the place of the words that came back.
    fn keeping_the_caret(&mut self, operation: impl FnOnce(&mut Self) -> Outcome) -> Outcome {
        if self.selection().is_some() {
            return operation(self);
        }
        let (origin, depth) = (self.caret, self.undo.len());
        operation(self)?;
        if self.undo.len() == depth + 1
            && let Some(last) = self.undo.last_mut()
        {
            last.before = (origin, origin);
        }
        Ok(())
    }

    fn delete_next(&mut self) -> Outcome {
        self.beside_raw();
        if let Some(result) = self.raw_delete(true) {
            return result;
        }
        if self.selection().is_some() {
            return self.delete_selection();
        }
        if let Some(outcome) = self.drop_empty_line(true) {
            return outcome;
        }
        if let Some(outcome) = self.drop_empty_note() {
            return outcome;
        }
        let colon = self.colon_beside(&LinkedNode::new(self.source.root()), true);
        if let Some(colon) = colon {
            self.set_caret(skip_spaces(self.text(), colon + 1), false);
            return Ok(());
        }
        if let Some(outcome) = self.join_block_below() {
            return outcome;
        }
        let origin = self.caret;
        // Right under a table or a figure the caret is seen before the words that follow.
        let below = words_below(&LinkedNode::new(self.source.root()), origin);
        if let Some(words) = below {
            (self.caret, self.anchor) = (words, words);
            return self.delete_next();
        }
        let mut next = self.neighbour(true);
        // The label of an empty line is not seen: it does not go away by accident.
        let root = LinkedNode::new(self.source.root());
        if let Some(line) = empty_line(&root, origin)
            && label_alone(&root, line.end)
        {
            let label = after(&root, skip_spaces(self.text(), line.end));
            let end = label.map_or(line.end, |l| l.range().end);
            let next = self.step_right(end);
            return match next > end {
                true => self.go_below(end, next),
                false => Err(Refusal::Nothing),
            };
        }
        // The space before the sign of a line break is part of the break.
        let sign = after(
            &LinkedNode::new(self.source.root()),
            skip_spaces(self.text(), origin),
        );
        if let Some(sign) = sign.filter(|l| l.kind() == SyntaxKind::Linebreak) {
            let end = sign.range().end;
            let rest = self.text()[end..].trim_start();
            next = next.max(self.text().len() - rest.len());
        }
        if next == origin {
            // A note that ends the document.
            self.select_code(origin).map_err(|_| Refusal::Nothing)?;
            // What is before the caret is for Backspace.
            if self.anchor < origin {
                (self.caret, self.anchor) = (origin, origin);
                return Err(Refusal::Nothing);
            }
            return Ok(());
        }
        // A hard space alone in a caption, a cell or a note is a letter like the others.
        let root = LinkedNode::new(self.source.root());
        if let Some(line) = empty_line(&root, origin)
            && line.start == origin
            && before(&root, origin).is_some_and(|l| l.kind() == SyntaxKind::LeftBracket)
            && after(&root, line.end).is_some_and(|l| l.kind() == SyntaxKind::RightBracket)
        {
            return self.remove(line);
        }
        // What is under a figure or a box does not come in its words.
        let boxes = ["block", "pad", "rect", "square", "circle", "ellipse"];
        let mut node = before(&LinkedNode::new(self.source.root()), origin);
        while let Some(n) = node {
            node = n.parent().cloned();
            if n.kind() != SyntaxKind::ContentBlock || n.range().end > next {
                continue;
            }
            let args = n
                .parent()
                .filter(|p| p.kind() == SyntaxKind::Named)
                .or(Some(&n));
            let call = args.and_then(|a| a.parent()?.parent());
            if let Some(call) = call.filter(|c| {
                is_block_call(c) && !call_name_is(c, "quote")
                    || boxes.iter().any(|name| call_name_is(c, name))
            }) {
                let end = call.range().end;
                if tables::at(&root, origin).is_some()
                    || !self.text()[end..next.max(end)].contains('\n')
                {
                    return Err(Refusal::Nothing);
                }
                return self.go_below(end, next);
            }
        }
        // The paragraph under a quote joins it.
        if let Some((quote, content)) = self.call_around("quote")
            && let words_end = self.past_formats(&LinkedNode::new(self.source.root()), origin)
            && words_end <= content.end
            && self.text()[words_end..content.end].trim().is_empty()
            && quote.end <= next
        {
            let root = LinkedNode::new(self.source.root());
            let below = after(&root, quote.start).and_then(|hash| {
                let markup = hash.parent()?;
                let rest = &self.text()[quote.end..markup.range().end];
                let start = quote.end + rest.len() - rest.trim_start().len();
                let below = blocks(self.text(), markup, &(start..start));
                below.into_iter().find(|b| b.start == start)
            });
            if let Some(below) = below.filter(|b| is_inline(&root, b, true)) {
                let words = self.text()[below.start..below.end].to_owned();
                let edits = vec![
                    Edit::new(words_end..content.end, words),
                    Edit::new(quote.end..below.end, ""),
                ];
                return self.commit(edits, Some(origin), false);
            }
        }
        let root = LinkedNode::new(self.source.root());
        // What is in another cell, or out of the table, does not come in this one.
        let cell = |pos| tables::at(&root, pos).map(|(_, cell)| cell);
        if cell(origin).is_some() && cell(origin) != cell(next) {
            return Err(Refusal::Nothing);
        }
        // An empty line below goes away as a whole.
        if self.text()[origin..next].contains('\n')
            && let Some(line) =
                empty_line(&root, next).filter(|_| empty_line(&root, origin).is_none())
        {
            return self.commit(vec![Edit::new(origin..line.end, "")], Some(origin), false);
        }
        // An empty paragraph: only the space it takes goes.
        let between = &self.text()[origin..next];
        let blank = origin + between.len() - between.trim_start().len();
        if self.text()[origin..blank].contains('\n')
            && (origin == 0
                || self.text()[..origin].ends_with("\n\n")
                || self.text()[..origin].trim_end().ends_with('[')
                    && before(&root, self.text()[..origin].trim_end().len())
                        .is_some_and(|l| l.kind() == SyntaxKind::LeftBracket))
        {
            return self.commit(vec![Edit::new(origin..blank, "")], Some(origin), false);
        }
        // Nothing joins a figure or a table.
        let label = |end: usize| after(&root, end).filter(|l| l.kind() == SyntaxKind::Label);
        let end = label(skip_spaces(self.text(), origin)).map_or(origin, |l| l.range().end);
        let below = next.max(self.step_right(end));
        if is_after_block(&root, origin)
            && end < below
            && self.text()[end..].trim_start_matches(' ').starts_with('\n')
        {
            return self.go_below(end, below);
        }
        // The words of a heading or of an item below come in this line without its sign.
        let mut first = next;
        while let Some(w) = opened_at(&root, first) {
            first = w.outer.start;
        }
        let sign = before(&root, first).and_then(|l| marker_before(&root, &l));
        if let Some(sign) = sign.filter(|sign| origin < sign.offset())
            && self.text()[origin..sign.offset()].contains('\n')
            && empty_line(&root, origin).is_none()
        {
            let from = wrappers_at(&root, origin)
                .into_iter()
                .filter(|w| w.inner.end == origin)
                .map(|w| w.outer.end)
                .max()
                .unwrap_or(origin);
            if self.text()[from..sign.offset()].trim().is_empty() {
                (self.anchor, self.caret) = (origin, next);
                let result = self.delete_selected(false);
                if result.is_err() {
                    (self.anchor, self.caret) = (origin, origin);
                }
                return result;
            }
        }
        // Stepping over code is fine, deleting it by accident is not.
        let mut leaf = after(&root, origin);
        while let Some(l) = leaf {
            if l.offset() >= next {
                break;
            }
            if let Some(w) = starting_at(&root, l.offset()) {
                leaf = after(&root, w.inner.start);
                continue;
            }
            let wrapping = l.kind() == SyntaxKind::Star
                || l.kind() == SyntaxKind::Underscore
                || starting_at(&root, l.offset()).is_some()
                || wrappers_at(&root, l.offset())
                    .iter()
                    .any(|w| w.inner.end == l.offset());
            if !is_textual(&l)
                && !l.kind().is_trivia()
                && !is_marker(l.kind())
                && l.kind() != SyntaxKind::Linebreak
                && !wrapping
                && label_of_heading(&root, l.offset()).is_none()
                && code_around(&l).is_some_and(|c| c.start >= origin)
            {
                if let Some(space) = self.space_around(&l) {
                    return self.remove(space);
                }
                return self.select_code(l.offset());
            }
            leaf = after(&root, l.range().end.max(l.offset() + 1));
        }
        let note = |pos| {
            self.call_around_place("footnote", pos)
                .map(|(code, _)| code)
        };
        let on = self.text()[origin..next].contains('\n') && note(origin) == note(next);
        let old = self.text().to_owned();
        self.caret = next;
        self.anchor = next;
        let mut result = self.backspace_one();
        // From the end of the words of a box, or before a comment, nothing can join them.
        let stuck = self.text() == old && (result.is_err() || self.caret <= origin)
            || self.selection().is_some_and(|s| s.start < origin);
        if stuck && on {
            (self.caret, self.anchor) = (next, next);
            return Ok(());
        }
        if stuck {
            result = Err(Refusal::Nothing);
        }
        if result.is_err() {
            self.caret = origin;
            self.anchor = origin;
        }
        result
    }

    /// The colon between a term and its description, if the caret is right next to it on
    /// one side and there are words on the other.
    fn colon_beside(&self, root: &LinkedNode, ahead: bool) -> Option<usize> {
        let mut pos = self.caret;
        if ahead {
            while let Some(w) = closed_at(root, pos).filter(|w| w.outer.end > pos) {
                pos = w.outer.end;
            }
            let colon = after(root, pos).filter(|l| l.offset() == pos && is_term_colon(l))?;
            let rest = self.text()[colon.range().end..].trim_start_matches(' ');
            return (!rest.is_empty() && !rest.starts_with('\n')).then_some(pos);
        }
        while let Some(w) = opened_at(root, pos).filter(|w| w.outer.start < pos) {
            pos = w.outer.start;
        }
        let head = self.text()[..pos].trim_end_matches(' ');
        before(root, head.len())
            .filter(|l| l.range().end == head.len() && is_term_colon(l))
            .map(|l| l.offset())
    }

    /// A note with nothing in it goes away as a whole, and the caret goes back to the text.
    fn drop_empty_note(&mut self) -> Option<Outcome> {
        let (note, content) = self.call_around("footnote")?;
        if !self.text()[content]
            .trim_matches(['~', ' ', '\n'])
            .is_empty()
        {
            return None;
        }
        let start = note.start - usize::from(self.text()[..note.start].ends_with('#'));
        Some(self.commit(vec![Edit::new(start..note.end, "")], Some(start), false))
    }

    /// Takes away the empty line that ends an aligned block, at the caret or before it:
    /// what comes next stays as it is, and does not come in the block.
    fn drop_empty_line(&mut self, forward: bool) -> Option<Outcome> {
        let root = LinkedNode::new(self.source.root());
        let text = self.text();
        let (call, content) = if forward {
            let around = |name| self.call_around(name);
            around("align").or_else(|| around("par"))?
        } else {
            // The caret is at the start of the words after it.
            let marker = before(&root, self.caret).and_then(|l| marker_before(&root, &l));
            let start = marker.map_or(self.caret, |m| m.offset());
            let end = text[..start].trim_end().len();
            if !text[end..start].contains("\n\n") {
                return None;
            }
            let call = before(&root, end)
                .and_then(|bracket| bracket.parent()?.parent()?.parent().cloned())
                .filter(|call| call.kind() == SyntaxKind::FuncCall && call.range().end == end)?;
            (code_around(&call)?, body(&call)?.range())
        };
        let open = &text[call.start..content.start];
        if !open.starts_with("#align(") && !open.starts_with("#par(") {
            return None;
        }
        let words = &text[content.clone()];
        let end = content.start + words.trim_end().len();
        let blank = words.trim().is_empty();
        if !blank && !text[end..content.end].contains("\n\n") {
            return None;
        }
        let next = call.end + text[call.end..].len() - text[call.end..].trim_start().len();
        let edit = if forward {
            let inside = blank || self.caret > end && text[end..self.caret].contains("\n\n");
            if !inside || next == text.len() || !text[call.end..next].contains("\n\n") {
                return None;
            }
            if blank {
                call.start..next
            } else {
                end..content.end
            }
        } else if blank {
            call.start..next
        } else {
            end..content.end
        };
        let edits = vec![Edit::new(edit, "")];
        let caret = match forward {
            true => shift(skip_markers(&root, next), &edits),
            false => shift(self.caret, &edits),
        };
        Some(self.commit(edits, Some(caret), false))
    }

    /// The horizontal space the leaf is part of: it is deleted like a character.
    fn space_around(&self, leaf: &LinkedNode) -> Option<Range<usize>> {
        code_around(leaf).filter(|code| self.text()[code.clone()].starts_with("#h("))
    }

    /// Tab in the text: a space as wide as the tab stops of word processors. With more
    /// paragraphs selected, it goes at the start of each. `back` takes it away.
    pub fn tab(&mut self, back: bool) -> Outcome {
        if let Some(result) = self.raw_tab(back) {
            return result;
        }
        let root = LinkedNode::new(self.source.root());
        let mut places = vec![self.caret];
        if let Some(range) = self.selection() {
            let found = blocks(self.text(), &self.enclosing_markup(&root), &range);
            if found.len() > 1 {
                places = found.iter().map(|b| b.body).collect();
            } else if !back {
                return self.as_one_step(|d| {
                    d.delete_selection()?;
                    d.tab(false)
                });
            }
        } else if !back && self.is_before_block() {
            return self.as_one_step(|d| {
                d.part_from_block()?;
                d.tab(false)
            });
        } else if !back
            && (empty_line(&root, self.caret).is_some() || is_after_block(&root, self.caret))
        {
            return self.as_one_step(|d| {
                d.start_paragraph()?;
                d.tab(false)
            });
        }
        if places.iter().any(|at| in_code(&root, *at)) {
            return Err(Refusal::Code);
        }
        let text = self.text();
        let several = places.len() > 1;
        let edits: Vec<_> = places
            .into_iter()
            .filter_map(|at| {
                if !back {
                    // What follows must not look like a part of the command.
                    let escape = &close_call(text, at)[1..];
                    return Some(Edit::new(at..at, format!("{TAB}{escape}")));
                }
                let start = if several || !text[..at].ends_with(TAB) {
                    at
                } else {
                    at - TAB.len()
                };
                text[start..]
                    .starts_with(TAB)
                    .then(|| Edit::new(start..start + TAB.len(), ""))
            })
            .collect();
        if several {
            return self.commit_blocks(edits);
        }
        let edit = edits.first().ok_or(Refusal::Nothing)?;
        let caret = edit.range.start + if back { 0 } else { TAB.len() };
        self.commit(edits, Some(caret), false)
    }

    /// Deletes a character. The format of the last one stays on for the next, until the
    /// caret leaves.
    fn remove(&mut self, range: Range<usize>) -> Outcome {
        let caret = range.start;
        self.commit(vec![Edit::new(range, "")], Some(caret), false)
    }

    /// Extends a deletion to the delimiters that would be left empty.
    fn with_delimiters(&self, mut range: Range<usize>) -> Range<usize> {
        let root = LinkedNode::new(self.source.root());
        while let Some(w) = wrappers_at(&root, range.start).into_iter().find(|w| {
            let link = self.text()[w.outer.clone()].starts_with("#link(");
            w.inner == range && (self.is_format(w) || link)
        }) {
            range = w.outer;
        }
        range
    }

    fn delete_selection(&mut self) -> Outcome {
        self.delete_selected(false)
    }

    /// Deletes the selection; with `keep`, what is typed next has the format it had.
    fn delete_selected(&mut self, keep: bool) -> Outcome {
        if let Some(outcome) = self.clear_cells() {
            return outcome;
        }
        if self.selection().is_some()
            && let Some(result) = self.raw_delete(false)
        {
            return result;
        }
        let Some(mut range) = self.selection() else {
            return Err(Refusal::Nothing);
        };
        // Only the empty line at the end of an aligned block.
        let bare = |c: char| c.is_whitespace() || "-+=".contains(c);
        let selected = self.text()[range.clone()].trim_start();
        if selected.starts_with("]\n\n") && selected[1..].chars().all(bare) {
            let selected = (self.caret, self.anchor);
            (self.caret, self.anchor) = (range.start, range.start);
            if let Some(outcome) = self.drop_empty_line(true) {
                return outcome;
            }
            (self.caret, self.anchor) = selected;
        }
        let root = LinkedNode::new(self.source.root());
        // With the rules in between, the sign of the first line would stay alone.
        let space = before(&root, range.start).and_then(|l| marker_before(&root, &l));
        if let Some(marker) = space
            && starts_line(&root, marker.offset())
            && self
                .after_rules(&root, &(marker.offset()..range.end))
                .is_some()
        {
            range.start = marker.offset();
        }
        if let Some((code, content)) = self.block_left(&root, &range) {
            let first = self.text()[content.start..range.start].trim().is_empty();
            if first {
                // Nothing is left in it.
                range.start = code.start;
            } else if let Some((edits, caret)) = self.out_of_block(&root, &range, code, content) {
                return self.commit(edits, Some(caret), false);
            }
        }
        if let Some((edits, caret)) = self.ending_in_block(&root, &range) {
            return self.commit(edits, Some(caret), false);
        }
        // The label goes away with all the words of its heading.
        if let Some(label) = label_of_heading(&root, range.end).filter(|l| l.start == range.end)
            && let Some(heading) = before(&root, range.start)
                .and_then(|l| marker_before(&root, &l))
                .filter(|m| m.kind() == SyntaxKind::HeadingMarker)
            && skip_markers(&root, heading.offset()) == range.start
        {
            range.end = label.end;
        }
        // If the heading stays, with the words that follow, its label stays too.
        let label = self.label_to_keep(&root, &range);
        // Words joined to an empty line take its place.
        if let Some(line) = empty_line(&root, range.end)
            && self.text()[range.clone()].contains('\n')
        {
            range.end = line.end;
        }
        let mut ranges = Vec::new();
        collect_deletions(&root, &range, &mut ranges);
        if ranges.is_empty() {
            return Err(Refusal::Code);
        }
        let one = ranges.len() == 1;
        let mut edits: Vec<_> = ranges
            .into_iter()
            .map(|r| match keep && one {
                true => Edit::new(r, ""),
                false => Edit::new(self.with_delimiters(r), ""),
            })
            .collect();
        // The commands that go away with all of their words can include what comes next.
        edits.dedup_by(|b, a| {
            let inside = b.range.start < a.range.end;
            if inside {
                a.range.end = a.range.end.max(b.range.end);
            }
            inside
        });
        // In the format that stays, not before it; and after the rules that stay, which
        // are for what is written next.
        let start = match keep && one {
            true => edits[0].range.start,
            false => self.after_rules(&root, &range).unwrap_or(range.start),
        };
        let caret = shift(start, &edits);
        if let Some((at, label)) = label {
            edits.push(Edit::new(at..at, format!(" {label}")));
        }
        self.commit(edits, Some(caret), false)?;
        // Words that stay in the format could draw the caret out of it, before them.
        if keep && one && self.text().is_char_boundary(caret) {
            (self.caret, self.anchor) = (caret, caret);
        }
        Ok(())
    }

    /// The quote, the columns or the title across the page that a selection starts in and
    /// goes out of, and its content.
    fn block_left(
        &self,
        root: &LinkedNode,
        range: &Range<usize>,
    ) -> Option<(Range<usize>, Range<usize>)> {
        let text = self.text();
        let names = ["quote", "columns", "place"];
        let mut found = names.iter().filter_map(|name| {
            let (code, content) = self.call_around_place(name, range.start)?;
            let across = text[code.start..content.start].contains("scope");
            (code.end < range.end && (*name != "place" || across)).then_some((code, content))
        });
        let (code, content) = found.next()?;
        // Not from a cell or a note in it.
        let around = content_around(root, &(range.start..range.start)).range();
        (content.start <= around.start + 1 && content.end <= around.end + 1)
            .then_some((code, content))
    }

    /// A selection that goes from a quote or the like to the text under it: the words left
    /// there join those before, or are a paragraph of their own if it was whole ones.
    fn out_of_block(
        &self,
        root: &LinkedNode,
        range: &Range<usize>,
        code: Range<usize>,
        content: Range<usize>,
    ) -> Option<(Vec<Edit>, usize)> {
        let text = self.text();
        // Not before the space that is the last thing selected in it.
        let close = content.start + text[content.clone()].trim_end().len();
        let close = close.max(range.start);
        let around = |pos: usize| content_around(root, &(pos..pos)).range();
        if around(code.start) != around(range.end) {
            return None;
        }
        let head = &text[content.start..range.start];
        if head.trim_end_matches([' ', '\t']).ends_with("\n\n") {
            let words = content.start + head.trim_end().len();
            let edits = vec![
                Edit::new(words..close, ""),
                Edit::new(code.end..range.end, "\n\n"),
            ];
            let caret = shift(range.end, &edits);
            return Some((edits, caret));
        }
        let parent = content_around(root, &(range.end..range.end));
        let found = blocks(text, &parent, &(range.end..range.end));
        let rest = found
            .first()
            .filter(|b| !b.marked && b.start <= range.end)?;
        if wrappers_at(root, range.start)
            .iter()
            .any(|w| self.is_format(w))
            || wrappers_at(root, range.end)
                .iter()
                .any(|w| self.is_format(w))
        {
            return None;
        }
        let words = text[range.end..rest.end].to_owned();
        let edits = vec![
            Edit::new(range.start..close, words),
            Edit::new(code.end..rest.end, ""),
        ];
        Some((edits, range.start))
    }

    /// A selection from the middle of a paragraph to the words of a quote, of columns or of
    /// a title across the page under it: what is left of the last paragraph joins the
    /// first, and the others stay where they are.
    fn ending_in_block(
        &self,
        root: &LinkedNode,
        range: &Range<usize>,
    ) -> Option<(Vec<Edit>, usize)> {
        let text = self.text();
        let names = ["quote", "columns", "place"];
        let (code, content) = names.iter().find_map(|name| {
            let (code, content) = self.call_around_place(name, range.end)?;
            let across = text[code.start..content.start].contains("scope");
            (range.start < code.start && (*name != "place" || across)).then_some((code, content))
        })?;
        let around = |pos: usize| content_around(root, &(pos..pos)).range();
        let start = code.start - usize::from(text[..code.start].ends_with('#'));
        let formats = |pos: usize| wrappers_at(root, pos).iter().any(|w| self.is_format(w));
        // Definitions are not on the page: they stay.
        let rule = root
            .children()
            .any(|c| is_statement(c.kind()) && range.start <= c.offset() && c.offset() < range.end);
        if rule
            || starts_line(root, range.start)
            || !text[range.start..start].contains('\n')
            || before(root, range.start)
                .is_some_and(|l| is_marker(l.kind()) || marker_before(root, &l).is_some())
            || formats(range.start)
            || formats(range.end)
        {
            return None;
        }
        // Where the paragraph of the first words ends, and what is under it.
        let (close, below) = if around(range.start) == around(start) {
            (start, start)
        } else {
            let (first, words) = self.block_left(root, range)?;
            if around(first.start) != around(start) {
                return None;
            }
            (words.end, first.end)
        };
        let parent = content_around(root, &(range.end..range.end));
        if parent.range().start < content.start - 1 || parent.range().end > content.end + 1 {
            return None;
        }
        let found = blocks(text, &parent, &(range.end..content.end));
        let rest = found
            .first()
            .filter(|b| b.start <= range.end && range.end <= b.end)?;
        let words = text[range.end..rest.end].to_owned();
        let caret = range.start;
        let edits = match found.get(1) {
            Some(next) if close == below => vec![
                Edit::new(range.start..start, words + "\n\n"),
                Edit::new(content.start..next.start, ""),
            ],
            Some(next) => vec![
                Edit::new(range.start..close, words),
                Edit::new(below..start, "\n\n"),
                Edit::new(content.start..next.start, ""),
            ],
            None if close == below => vec![Edit::new(range.start..code.end, words)],
            None => vec![
                Edit::new(range.start..close, words),
                Edit::new(below..code.end, ""),
            ],
        };
        Some((edits, caret))
    }

    /// The label of a heading that a deletion divides from the start of its words, and
    /// where it goes: at the end of the words that take the place of the others.
    fn label_to_keep(&self, root: &LinkedNode, range: &Range<usize>) -> Option<(usize, String)> {
        let heading = ancestor(&before(root, range.start)?, |k| k == SyntaxKind::Heading)?;
        if skip_markers(root, heading.offset()) >= range.start {
            return None;
        }
        let tail = label_of_heading(root, heading.range().end)?;
        if range.end <= tail.end || tail.start < range.start {
            return None;
        }
        // Only the words of a paragraph or of another heading join it.
        let markup = heading.parent()?.range();
        let next = blocks(self.text(), heading.parent()?, &(range.end..range.end));
        let end = next.first().filter(|b| b.level == 0 && !b.marked)?.end;
        let words = self.text().get(range.end..end)?;
        (end <= markup.end && !words.contains(['\n', '#']))
            .then(|| (end, self.text()[tail].trim_start().to_owned()))
    }

    /// Where the last of the rules in `range` ends, if whole paragraphs are selected.
    fn after_rules(&self, root: &LinkedNode, range: &Range<usize>) -> Option<usize> {
        if !starts_line(root, range.start) {
            return None;
        }
        let children: Vec<_> = root.children().collect();
        let last = children.iter().rposition(|c| {
            is_statement(c.kind()) && range.start <= c.offset() && c.range().end <= range.end
        })?;
        let next = children.get(last + 1)?;
        (next.kind().is_trivia() && next.range().end <= range.end).then(|| next.range().end)
    }

    // ------------------------------------------------------------- clipboard

    /// The selection as plain text and as Typst text, to paste it elsewhere.
    pub fn copy(&self) -> Option<Copied> {
        if let Some(copied) = self.copy_cells() {
            return Some(copied);
        }
        if let Some(copied) = self.raw_copy() {
            return Some(copied);
        }
        let mut range = self.selection()?;
        let root = LinkedNode::new(self.source.root());
        // With more paragraphs the first one keeps its style.
        if self.text()[range.clone()].contains('\n')
            && let Some(marker) =
                before(&root, range.start).and_then(|space| marker_before(&root, &space))
        {
            range.start = marker.offset();
        }
        let mut typst = String::new();
        collect_fragment(self.text(), &root, &range, &mut typst);
        let mut typst = with_paired_brackets(typst.trim_matches('\n'));
        // What would start a heading or a list alone was only a sign among the words.
        if after(&root, range.start).is_some_and(|l| l.kind() == SyntaxKind::Text)
            && let Some(sign) = sign_at_start(&typst)
        {
            typst.insert(sign - 1, '\\');
        }
        let source = Source::detached(typst.as_str());
        let mut plain = String::new();
        plain_text(&LinkedNode::new(source.root()), &mut plain);
        // The end of a paragraph, if selected, goes along with it. In the file a line
        // can end where the paragraph goes on: there it is a space.
        let ends = |at: usize| ends_paragraph(&root, at);
        for w in wrappers_at(&root, range.end) {
            if w.inner.start == range.end && range.start < w.outer.start {
                range.end = w.outer.start;
            }
        }
        for w in wrappers_at(&root, range.start) {
            if w.inner.end == range.start && w.outer.end < range.end {
                range.start = w.outer.end;
            }
        }
        let selected = &self.text()[range.clone()];
        if !typst.is_empty() && selected.starts_with('\n') {
            // The items of a list are one under the other.
            let next = selected.trim_start_matches([' ', '\t']);
            let close = !next[1..].trim_start_matches([' ', '\t']).starts_with('\n')
                && sign_at_start(typst.trim_start()).is_some();
            if ends(range.start) && close {
                typst.insert(0, '\n');
            } else if ends(range.start) {
                typst.insert_str(0, "\n\n");
            } else {
                typst.insert(0, ' ');
                plain.insert(0, ' ');
            }
        }
        if !typst.is_empty() && selected.ends_with('\n') {
            if ends(range.end - 1) {
                typst.push_str("\n\n");
            } else {
                typst.push(' ');
                plain.push(' ');
            }
        }
        (!typst.is_empty()).then_some(Copied { plain, typst })
    }

    /// Copies the selection and deletes it.
    pub fn cut(&mut self) -> Result<Copied, Refusal> {
        let copied = self.copy().ok_or(Refusal::Nothing)?;
        let (before, end) = (self.source.clone(), self.caret.max(self.anchor));
        self.delete_selection()?;
        self.last_cut = Some(LastCut {
            copied: copied.clone(),
            before,
            end,
            after: self.source.clone(),
            caret: self.caret,
        });
        Ok(copied)
    }

    /// Pastes what was just cut in the place it was cut from; false if it is not so.
    fn put_back(&mut self, copied: &Copied) -> bool {
        let here = |cut: &&LastCut| {
            (self.caret, self.anchor) == (cut.caret, cut.caret)
                && cut.copied == *copied
                && cut.after.text() == self.text()
        };
        let Some(cut) = self.last_cut.as_ref().filter(here).cloned() else {
            return false;
        };
        let selection = (self.caret, self.anchor);
        self.source = cut.before;
        self.caret = self.canonical(cut.end);
        self.anchor = self.caret;
        self.keep(cut.after.text(), selection, false);
        true
    }

    /// Pastes the cells of a spreadsheet as a table, in a figure as the other ones.
    fn paste_cells(&mut self, rows: &[Vec<&str>]) -> Outcome {
        let mut code = format!("#figure(table(\n  columns: {},\n", rows[0].len());
        for row in rows {
            let cells: Vec<_> = row
                .iter()
                .map(|cell| format!("[{}]", escape_all(cell.trim())))
                .collect();
            code += &format!("  {},\n", cells.join(", "));
        }
        code += "))";
        self.as_one_step(|d| {
            if d.selection().is_some() {
                d.delete_selection()?;
            }
            d.insert_block(&code)?;
            d.break_tables()
        })
    }

    /// Pastes the formatted text of another program, which also gives it as plain text.
    pub fn paste_html(&mut self, html: &str, plain: &str) -> Outcome {
        let typst = html::to_typst(html).map(|typst| {
            // They are not part of the paragraph where they come.
            let alone = |line: &str| {
                let signs = ["#figure(", "#quote(", "#line(", "```"];
                signs.iter().any(|sign| line.starts_with(sign))
            };
            let first = if alone(&typst) { "\n\n" } else { "" };
            let end = typst.rsplit("\n\n").next().unwrap_or_default();
            let closed = ["\n))", "\n```"].iter().any(|sign| typst.ends_with(sign));
            let last = if closed || alone(end) || whole_paragraphs(plain) {
                "\n\n"
            } else {
                ""
            };
            format!("{first}{typst}{last}")
        });
        if let Some(typst) = &typst
            && let Some(outcome) = self.paste_in_cells(typst)
        {
            return outcome;
        }
        match typst {
            Some(typst) => {
                self.paste(&Copied {
                    plain: plain.to_owned(),
                    typst,
                })?;
                self.leave_link();
                self.stay_at(self.caret);
                Ok(())
            }
            None => self.paste_plain(plain),
        }
    }

    /// Pastes text from another program: every line is a paragraph.
    pub fn paste_plain(&mut self, text: &str) -> Outcome {
        self.as_one_step(|d| {
            d.paste_lines(text)?;
            d.end_pasted(text)
        })
    }

    /// Whole paragraphs do not take in the last one the words that they were pasted before.
    fn end_pasted(&mut self, plain: &str) -> Outcome {
        if !whole_paragraphs(plain) || self.in_raw().is_some() {
            return Ok(());
        }
        let root = LinkedNode::new(self.source.root());
        let at = self.caret;
        if starts_line(&root, at) || ends_line(&root, at) || ends_paragraph(&root, at) {
            return Ok(());
        }
        self.enter()
    }

    fn paste_lines(&mut self, text: &str) -> Outcome {
        if let Some(result) = self.raw_insert(text, false) {
            return result;
        }
        if self.is_before_block() {
            return self.as_one_step(|d| {
                d.part_from_block()?;
                d.paste_plain(text)
            });
        }
        if let Some(outcome) = self.paste_rows(text) {
            return outcome;
        }
        if let Some(rows) = spreadsheet(text)
            && !self.in_table()
            && self.paste_cells(&rows).is_ok()
        {
            return Ok(());
        }
        // In a list every line is an item, as if Enter was pressed between them.
        let lines: Vec<_> = text
            .split(['\n', '\r', '\u{2029}'])
            .filter(|line| !line.trim().is_empty())
            .collect();
        if lines.len() > 1 && self.list_kind().is_some() {
            return self.as_one_step(|d| {
                for (i, line) in lines.iter().enumerate() {
                    if i > 0 {
                        d.enter()?;
                    }
                    d.paste_plain(list_item(line).map_or(line.trim(), |(_, words)| words))?;
                }
                Ok(())
            });
        }
        self.as_one_step(|d| {
            if d.selection().is_some() {
                d.delete_selection()?;
            }
            d.start_paragraph()?;
            let root = LinkedNode::new(d.source.root());
            let pos = d.caret;
            if in_code(&root, pos) {
                return Err(Refusal::Code);
            }
            // Paragraphs cannot be inside bold or italics: close and open them again.
            let mut close = String::new();
            let mut open = String::new();
            for w in wrappers_at(&root, pos) {
                close.push_str(&d.text()[w.inner.end..w.outer.end]);
                open.insert_str(0, &d.text()[w.outer.start..w.inner.start]);
            }
            let left = before(&root, pos);
            let head = &d.text()[..pos];
            let mut line = head[head.rfind(['\n', '[']).map_or(0, |i| i + 1)..].to_owned();
            let mut out = String::new();
            let mut first = true;
            // The lists of other programs are lists here too, on lines of their own.
            let mut signs: Vec<&str> = Vec::new();
            let lists = close.is_empty()
                && starts_line(&root, pos)
                && ends_line(&root, pos)
                && left
                    .as_ref()
                    .is_none_or(|l| marker_before(&root, l).is_none());
            for paragraph in text.split(['\n', '\r', '\u{2029}']) {
                if paragraph.trim().is_empty() && !(first && !text.contains('\n')) {
                    continue;
                }
                let item = list_item(paragraph).filter(|_| lists);
                if !first {
                    out.truncate(out.trim_end_matches(' ').len());
                    let together = item.is_some() && !signs.is_empty();
                    let end = if together { "\n" } else { "\n\n" };
                    out.push_str(&format!("{close}{end}{open}"));
                    line.clear();
                }
                let paragraph = match item {
                    Some((sign, words)) => {
                        // Another sign is a deeper level, until the first comes back.
                        let level = signs.iter().position(|s| *s == sign);
                        let level = level.unwrap_or(signs.len());
                        signs.truncate(level);
                        signs.push(sign);
                        out.push_str(&"  ".repeat(level));
                        out.push_str(if sign == "1" { "+ " } else { "- " });
                        words
                    }
                    None => {
                        signs.clear();
                        paragraph
                    }
                };
                for ch in paragraph.chars() {
                    let ch = if ch == '\t' { ' ' } else { ch };
                    if ch.is_control() || (ch == ' ' && (line.is_empty() || line.ends_with(' '))) {
                        continue;
                    }
                    let start = out.is_empty();
                    let piece = if start {
                        d.escaped(ch, pos, left.as_ref())
                    } else {
                        let word = line.rsplit(' ').next().unwrap_or("");
                        let link = word.starts_with("https://") || word.starts_with("http://");
                        escape(ch, &line, link, false)
                    };
                    line.push_str(&piece);
                    out.push_str(&piece);
                }
                first = false;
            }
            if out.is_empty() {
                return Err(Refusal::Nothing);
            }
            let caret = pos + out.len();
            d.commit(vec![Edit::new(pos..pos, out)], Some(caret), false)
        })
    }

    /// Pastes something copied from the editor, with its formatting.
    pub fn paste(&mut self, copied: &Copied) -> Outcome {
        if self.put_back(copied) {
            return Ok(());
        }
        if let Some(result) = self.raw_insert(&copied.plain, false) {
            return result;
        }
        if self.is_before_block() {
            return self.as_one_step(|d| {
                d.part_from_block()?;
                d.paste(copied)
            });
        }
        // Cells, and not a whole table that was cut to go inside of one.
        if copied.typst.starts_with("\n\n#")
            && !copied.typst.starts_with("\n\n#figure(")
            && let Some(outcome) = self.paste_in_cells(&copied.typst)
        {
            return outcome;
        }
        let alone = copied.typst.trim();
        let alone_calls = ["#pagebreak(", "#outline("];
        let is_call = alone_calls.iter().any(|call| alone.starts_with(call))
            && end_of_code(alone) == Some(alone.len());
        if is_call || is_figure(alone) {
            return self.as_one_step(|d| {
                if d.selection().is_some() {
                    d.delete_selection()?;
                }
                let code = d.without_known_labels(alone);
                d.insert_block(&code)
            });
        }
        let rich = self.as_one_step(|d| {
            if d.selection().is_some() {
                d.delete_selection()?;
            }
            let mut copied = Copied {
                typst: d.without_known_labels(&copied.typst),
                plain: String::new(),
            };
            // On an empty line what is pasted has its own style.
            if copied.typst.contains('\n') {
                d.drop_marker()?;
            }
            d.leave_alignment(&copied.typst);
            d.pass_comment();
            // Page breaks and lists of contents do not work inside other things.
            let inner = d
                .enclosing_markup(&LinkedNode::new(d.source.root()))
                .offset()
                > 0;
            if inner {
                copied.typst = without_page_breaks(&copied.typst);
            }
            // A heading or an item ends with its line.
            let line = copied.typst.split('\n').next().unwrap_or_default();
            let inside = match inner {
                true => &copied.typst,
                false if d.heading_level() > 0 || d.list_kind().is_some() => line,
                false => "",
            };
            if ["#pagebreak(", "#outline(", "#bibliography("]
                .iter()
                .any(|code| inside.contains(code))
            {
                return Err(Refusal::Invalid);
            }
            d.start_paragraph()?;
            let root = LinkedNode::new(d.source.root());
            let mut pos = d.caret;
            if in_code(&root, pos) {
                return Err(Refusal::Code);
            }
            if copied.typst.contains('\n') {
                // Paragraphs go outside of the formatting, if we are at its edge.
                for w in wrappers_at(&root, pos) {
                    // Not of the command of justified lines, which is divided.
                    if d.text()[w.outer.start..].starts_with("#par(") {
                        break;
                    }
                    if pos == w.inner.end {
                        pos = w.outer.end;
                    } else if pos == w.inner.start {
                        pos = w.outer.start;
                    }
                }
            }
            let mut text = copied.typst.clone();
            if starts_line(&root, pos) {
                text = text.trim_start_matches('\n').to_owned();
            }
            if ends_line(&root, pos) {
                text = text.trim_end_matches('\n').to_owned();
            }
            // A comment at the end must not hide what follows.
            let source = Source::detached(text.as_str());
            if before(&LinkedNode::new(source.root()), text.len())
                .is_some_and(|l| l.kind() == SyntaxKind::LineComment)
            {
                text.push('\n');
            }
            // Into a paragraph that already has the same alignment.
            let around = |name: &str| {
                let (call, content) = d.call_around(name).filter(|_| !text.contains('\n'))?;
                let open = &d.text()[call.start..content.start];
                text.strip_prefix(open)?.strip_suffix(']')
            };
            if let Some(words) = d
                .align_call()
                .and_then(|(call, content)| {
                    let open = &d.text()[call.start..content.start];
                    text.strip_prefix(open)?.strip_suffix(']')
                })
                .or_else(|| around("align"))
                .or_else(|| around("par"))
                .filter(|words| !words.contains("#align("))
            {
                text = words.to_owned();
            } else if let Some((call, content)) = d.align_call()
                && let Some(words) = without_calls(&text, &d.text()[call.start..content.start])
            {
                text = words;
            }
            let source = Source::detached(text.as_str());
            let fragment = LinkedNode::new(source.root());
            let within = |w: &Wrapper| w.inner.start < pos && pos < w.inner.end && d.is_format(w);
            // Paragraphs in the middle of a format divide it.
            let mut around = (String::new(), String::new());
            if text.contains('\n') {
                let formats: Vec<_> = wrappers_at(&root, pos).into_iter().collect();
                let inner = formats.iter().take_while(|w| within(w)).count();
                if formats[inner..].iter().any(within) {
                    return Err(Refusal::Invalid);
                }
                for w in &formats[..inner] {
                    around.0.push_str(&d.text()[w.inner.end..w.outer.end]);
                    around
                        .1
                        .insert_str(0, &d.text()[w.outer.start..w.inner.start]);
                }
                // A sign between two letters is not one.
                let wordy = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                let glued = around.0.contains(['*', '_'])
                    && (wordy(d.text()[..pos].chars().next_back()) && wordy(text.chars().next())
                        || wordy(d.text()[pos..].chars().next())
                            && wordy(text.chars().next_back()));
                if glued {
                    return Err(Refusal::Invalid);
                }
            }
            let head = &d.text()[..pos];
            // The command of justified lines is inside of an item.
            let lines = opened_at(&root, pos)
                .filter(|w| head[w.outer.start..].starts_with("#par("))
                .map_or(head, |w| &head[..w.outer.start]);
            let line_start = lines.trim_end_matches([' ', '\t']).ends_with(['\n', '['])
                || lines.trim().is_empty();
            // A title pasted inside a paragraph is only its words.
            if !line_start
                && let Some(block) = fragment.children().next()
                && is_marked_block(block.kind())
            {
                text = text.split_off(skip_markers(&fragment, block.offset()));
            } else if line_start && text.starts_with(' ') {
                text = text.trim_start().to_owned();
            }
            if !text.contains('\n')
                && let Some((edit, caret)) =
                    marks::paste(d.text(), &root, pos, &text, &|w| d.is_format(w))
            {
                return d.commit(vec![edit], Some(caret), false);
            }
            let mut text = keep_marks(
                &text,
                head.chars().next_back(),
                d.text()[pos..].chars().next(),
            );
            let letter = |c: char| c.is_alphabetic() || c == '_';
            if text.ends_with(").") || text.ends_with("].") {
                // The name of a field, for Typst.
                if d.text()[pos..].starts_with(letter) {
                    text.insert(text.len() - 1, '\\');
                }
            } else if text.ends_with([')', ']']) {
                // What follows must not look like a part of the code.
                text.push_str(&close_call(d.text(), pos)[1..]);
            }
            if !around.0.is_empty() {
                text = format!("{}{text}", around.0);
            }
            let caret = pos + text.len();
            text += &around.1;
            // A table and the words after it are not on the same line.
            let source = Source::detached(text.as_str());
            let closed = is_after_block(&LinkedNode::new(source.root()), text.len())
                && !ends_line(&root, pos);
            let apart = (opens_block(&root, pos) || closed) && !text.ends_with('\n');
            // Words with the colon of their term take the place of the one that is there.
            let description = after(&root, pos)
                .filter(|l| l.offset() == pos && is_term_colon(l) && text.contains(": "))
                .map(|colon| colon.range().end)
                .or(closed.then_some(pos))
                .map_or(pos, |end| skip_spaces(d.text(), end));
            let text = text + if apart { "\n\n" } else { "" };
            d.commit(vec![Edit::new(pos..description, text)], Some(caret), false)?;
            // Under a table that was pasted one writes in the paragraph that follows.
            let root = LinkedNode::new(d.source.root());
            let rest = &d.text()[d.caret..];
            let next = d.caret + rest.len() - rest.trim_start().len();
            if is_after_block(&root, d.caret)
                && rest.starts_with("\n\n")
                && after(&root, next).is_some_and(|l| is_textual(&l))
            {
                (d.caret, d.anchor) = (next, next);
            }
            Ok(())
        });
        // The sign and some words of a term, without its colon.
        if rich == Err(Refusal::Invalid) && !copied.typst.ends_with(':') {
            let last = copied.typst.rsplit('\n').next().unwrap_or_default();
            if last.trim_start().starts_with("/ ") && !last.contains(':') {
                let typst = format!("{}:", copied.typst);
                let plain = copied.plain.clone();
                return self.paste(&Copied { plain, typst });
            }
        }
        match rich {
            Err(Refusal::Invalid) => self.paste_plain(&copied.plain),
            other => other,
        }
    }

    /// Whole paragraphs pasted at the edge of an aligned one are not part of it.
    fn leave_alignment(&mut self, pasted: &str) {
        let Some((call, content)) = self.align_call() else {
            return;
        };
        // One with nothing in it, left by what was cut, has no use any more.
        if content.is_empty() {
            let alone = pasted.contains('\n') && self.text()[call.clone()].ends_with(']');
            if alone {
                _ = self.commit(vec![Edit::new(call.clone(), "")], Some(call.start), false);
            }
            return;
        }
        if pasted.ends_with("\n\n") && self.caret == content.start {
            self.caret = call.start;
        } else if pasted.starts_with("\n\n") && self.caret == content.end {
            self.caret = call.end;
        }
        self.anchor = self.caret;
    }

    /// Makes everything `operation` does a single undoable step; undoes it if it fails.
    fn as_one_step(&mut self, operation: impl FnOnce(&mut Self) -> Outcome) -> Outcome {
        let (undo, redo, saved) = (self.undo.clone(), self.redo.clone(), self.saved);
        let group = self.start_group();
        if let Err(refusal) = operation(self) {
            self.source = group.source;
            (self.caret, self.anchor) = group.selection;
            (self.undo, self.redo, self.saved) = (undo, redo, saved);
            self.lowest = group.lowest;
            return Err(refusal);
        }
        self.end_group(group);
        Ok(())
    }

    // --------------------------------------------- font, size, colour, alignment

    /// The font, size and colour given to the text at the caret.
    pub fn looks(&self) -> Looks {
        let root = LinkedNode::new(self.source.root());
        self.looks_at(&root, self.first_letter(&root))
    }

    /// The caret, or the end of the first selected letter.
    fn first_letter(&self, root: &LinkedNode) -> usize {
        let Some(range) = self.selected_ranges().into_iter().next() else {
            return self.caret;
        };
        let leaves = text_leaves(root, &range);
        let start = leaves.first().map_or(range.start, |l| l.start);
        start.max(range.start) + 1
    }

    fn looks_at(&self, root: &LinkedNode, pos: usize) -> Looks {
        let around = wrappers_at(root, pos);
        let mut calls = text_calls(root);
        calls.retain(|(w, _)| around.contains(w));
        // The innermost decides.
        calls.sort_by_key(|(w, _)| w.outer.len());
        let find = |name| {
            calls
                .iter()
                .find_map(|(_, args)| text_argument(args, name).map(|(_, value)| value))
        };
        Looks {
            font: find("font").and_then(|value| settings::string(&value)),
            size: find("size").and_then(|value| settings::length(&value, false)),
            color: find("fill").and_then(|value| settings::color(&value)),
        }
    }

    /// The size of the characters at the caret, in points, if it is known. The letters of
    /// a selection can have more than one: then there is none to say.
    pub fn size(&self) -> Option<f64> {
        let root = LinkedNode::new(self.source.root());
        if self.selection().is_none() {
            return self.size_at(&root, self.caret, self.heading_level());
        }
        let mut sizes = self
            .selected_ranges()
            .into_iter()
            .flat_map(|range| {
                let leaves = text_leaves(&root, &range);
                leaves
                    .into_iter()
                    .map(move |l| l.start.max(range.start) + 1)
            })
            .map(|pos| {
                let up = std::iter::successors(before(&root, pos), |n| n.parent().cloned());
                let heading = { up }.find(|n| n.kind() == SyntaxKind::Heading);
                let marker = heading.and_then(|h| h.children().next());
                self.size_at(&root, pos, marker.map_or(0, |m| m.range().len()))
            });
        let first = sizes.next()??;
        let same = |size: Option<f64>| size.is_some_and(|s| (s - first).abs() < 0.01);
        sizes.all(same).then_some(first)
    }

    fn size_at(&self, root: &LinkedNode, pos: usize, heading: usize) -> Option<f64> {
        // Typst makes the first two levels of headings bigger.
        let scale = match heading {
            1 => 1.4,
            2 => 1.2,
            _ => 1.0,
        };
        let document = || self.settings().size.map(|size| size * scale);
        self.looks_at(root, pos).size.or_else(document)
    }

    /// Gives a size to the selection, to the word or to what is typed next.
    pub fn set_size(&mut self, size: f64) -> Outcome {
        // The size of the document needs no command, but in a heading.
        let plain = self.heading_level() == 0
            && self
                .settings()
                .size
                .is_some_and(|s| (s - size).abs() < 0.01);
        self.set_look(&Look::Size((!plain).then_some(size)))
    }

    /// Gives a font, a size or a colour to the selection, to the word around the caret or,
    /// at the edge of a word, to what is typed next.
    pub fn set_look(&mut self, look: &Look) -> Outcome {
        if let Some(outcome) = self.on_cells(|_| false, |d| d.set_look(look)) {
            return outcome;
        }
        let Some(mut range) = self.selection().or_else(|| self.word_around()) else {
            return self.start_look(look);
        };
        if text_leaves(&LinkedNode::new(self.source.root()), &range).is_empty() {
            return Err(Refusal::Code);
        }
        let name = look.name();
        let before = self.text().to_owned();
        range = with_whole_addresses(&LinkedNode::new(self.source.root()), range);
        self.as_one_step(|d| {
            // Another value in the same command, if it is for these words only.
            let root = LinkedNode::new(d.source.root());
            let mut calls = text_calls(&root);
            calls.retain(|(w, args)| {
                text_argument(args, name).is_some() && !has_more(&root, &w.inner, &range)
            });
            if let (Some(code), [(w, args)]) = (look.code(), &calls[..])
                && !has_more(&root, &range, &w.inner)
                && let Some((pair, _)) = text_argument(args, name)
            {
                let edit = Edit::new(pair.range(), format!("{name}: {code}"));
                return match d.text()[pair.range()] == edit.text {
                    true => Err(Refusal::Nothing),
                    false => d.commit(vec![edit], None, false),
                };
            }
            // First without what was there.
            if look.code().is_none() {
                range = d.remove_looks(range.clone(), &[name])?;
            } else if !calls.is_empty() {
                let mut edits = Vec::new();
                for (w, args) in &calls {
                    let Some((pair, _)) = text_argument(args, name) else {
                        continue;
                    };
                    if arguments(args).count() == 1 {
                        edits.push(Edit::new(w.outer.start..w.inner.start, ""));
                        edits.push(Edit::new(w.inner.end..w.outer.end, ""));
                    } else {
                        edits.push(Edit::new(settings::without_comma(args, &pair), ""));
                    }
                }
                edits.sort_by_key(|e| (e.range.start, e.range.end));
                let steps = d.commit_steps(edits, None, false)?;
                range = moved(&range, &steps);
            }

            let root = LinkedNode::new(d.source.root());
            let code = match look.code() {
                Some(code) => code,
                None => {
                    // Text around it may still give another look.
                    let around = d.looks_at(&root, (range.start + 1).min(range.end));
                    let document = d.settings();
                    let given = match look {
                        Look::Font(_) => around.font.is_some(),
                        Look::Size(_) => around.size.is_some(),
                        Look::Color(_) => around.color.is_some(),
                    };
                    let default = match look {
                        Look::Font(_) => Look::Font(document.font),
                        Look::Size(_) => Look::Size(document.size),
                        Look::Color(_) => Look::Color(Some("#000000".into())),
                    };
                    match default.code() {
                        Some(code) if given => code,
                        _ if d.text() == before => return Err(Refusal::Nothing),
                        _ => return Ok(()),
                    }
                }
            };
            let mut edits = Vec::new();
            let wrap = Wrapping::look(vec![(name, code)]);
            wrap_runs(d.text(), &root, &wrap, &range, &mut edits);
            edits.sort_by_key(|e| (e.range.start, e.range.end));
            if edits.is_empty() {
                return Err(Refusal::Nothing);
            }
            d.commit(edits, None, false)
        })
    }

    fn start_look(&mut self, look: &Look) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        if in_code(&root, self.caret) {
            return Err(Refusal::Code);
        }
        let name = look.name();
        // Another choice before typing takes the place of the first.
        let empty = |w: &Wrapper| w.inner.is_empty() && w.inner.start == self.caret;
        let looks = text_calls(&root).into_iter().find(|(w, _)| empty(w));
        // It goes in the command of the others that were chosen.
        if let Some((w, args)) = &looks
            && look_arguments(args).iter().any(|arg| *arg != name)
        {
            let edit = match (text_argument(args, name), look.code()) {
                (Some((pair, _)), Some(code)) => Edit::new(pair.range(), format!("{name}: {code}")),
                (Some((pair, _)), None) => Edit::new(settings::without_comma(args, &pair), ""),
                (None, Some(code)) => {
                    let edits = with_arguments(args, &[(name, code)]);
                    let caret = shift(w.inner.start, &edits);
                    return self.commit(edits, Some(caret), false);
                }
                (None, None) => return Err(Refusal::Nothing),
            };
            let caret = shift(w.inner.start, std::slice::from_ref(&edit));
            return self.commit(vec![edit], Some(caret), false);
        }
        // In words that have another, or right after them: these end here.
        let around = wrappers_at(&root, self.caret);
        let given = text_calls(&root)
            .into_iter()
            .filter(|(w, args)| around.contains(w) && text_argument(args, name).is_some())
            .min_by_key(|(w, _)| w.outer.len());
        if let Some((w, args)) = given
            && !w.inner.is_empty()
            && (look.code().is_none() || text_leaves(&root, &(self.caret..w.inner.end)).is_empty())
            && !has_blocks(self.text(), &root, &w.inner)
        {
            let mut rest: Vec<_> = arguments(&args)
                .filter(|a| text_argument(&args, name).is_some_and(|(p, _)| p.range() != a.range()))
                .map(|a| self.text()[a.range()].to_owned())
                .collect();
            rest.extend(look.code().map(|code| format!("{name}: {code}")));
            let open = match rest.is_empty() {
                true => String::new(),
                false => format!("#text({})[", rest.join(", ")),
            };
            return self.end_formats(|other, _| *other == w, &open);
        }
        let old = wrappers_at(&root, self.caret).into_iter().find(|w| {
            let open = &self.text()[w.outer.start..w.inner.start];
            w.inner.is_empty()
                && open.starts_with(&format!("#text({name}: "))
                && !open.contains(',')
        });
        let place = old
            .as_ref()
            .map_or(self.caret..self.caret, |w| w.outer.clone());
        let Some(code) = look.code() else {
            let place = old.ok_or(Refusal::Nothing)?.outer;
            let caret = place.start;
            return self.commit(vec![Edit::new(place, "")], Some(caret), false);
        };
        let open = format!("#text({name}: {code})[");
        let caret = place.start + open.len();
        let close = close_call(self.text(), place.end);
        self.commit(vec![Edit::new(place, open + close)], Some(caret), false)
    }

    /// The call of `align` right around the paragraph of the caret.
    fn align_call(&self) -> Option<(Range<usize>, Range<usize>)> {
        let root = LinkedNode::new(self.source.root());
        let (call, content) = self.call_around("align")?;
        (content.is_empty() || self.enclosing_markup(&root).offset() == content.start)
            .then_some((call, content))
    }

    /// The alignment given to the paragraph of the caret.
    pub fn alignment(&self) -> Alignment {
        self.shared_alignment()
            .unwrap_or_else(|| self.document_alignment())
    }

    /// The same, or none if the selected paragraphs have more than one.
    pub fn shared_alignment(&self) -> Option<Alignment> {
        if let Some((table, cells)) = self.area() {
            return self.alignment_of_cells(&table, &cells);
        }
        let document = self.document_alignment();
        let root = LinkedNode::new(self.source.root());
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let own = |w: &Wrapper| across(&self.text()[w.outer.start..w.inner.start]);
        let or_around = |own: Option<Alignment>| match own.or_else(|| self.alignment_around()) {
            None | Some(Alignment::Left) => document,
            Some(other) => other,
        };
        let line = |on: bool| match on {
            true => Alignment::Justified,
            false => Alignment::Left,
        };
        let lines = justified_in(&root, &range);
        if let [only] = &lines[..]
            && only.wrapper.inner.start <= range.start
            && range.end <= only.wrapper.inner.end
        {
            return Some(line(only.on));
        }
        if let Some((call, content)) = self.align_call() {
            let (outer, inner) = (call, content);
            return Some(or_around(own(&Wrapper {
                outer,
                inner,
                style: None,
            })));
        }
        // More paragraphs, each with its own: only if they are the same.
        if self.selection().is_none() {
            return Some(or_around(None));
        }
        let mut found = blocks(self.text(), &self.enclosing_markup(&root), &range)
            .iter()
            .filter(|b| !self.stands_alone(&root, b))
            .map(|b| {
                lines
                    .iter()
                    .find(|j| {
                        // An item has it around its words.
                        let words = &self.text()[b.body..b.end];
                        let start = b.end - words.trim_start().len();
                        j.wrapper.outer == (start..b.end)
                    })
                    .map(|j| line(j.on))
                    .unwrap_or_else(|| or_around(aligned(&root, b).and_then(|w| own(&w))))
            })
            .collect::<Vec<_>>();
        found.dedup();
        match found[..] {
            [only] => Some(only),
            [] => Some(document),
            _ => None,
        }
    }

    /// The one of all the selected cells, each seen as if the caret were in it.
    fn alignment_of_cells(&self, table: &Table, cells: &[usize]) -> Option<Alignment> {
        // The toolbar asks at every move: of a very long table the first ones are enough.
        let mut all = cells
            .iter()
            .filter_map(|i| table.cells[*i].content.as_ref())
            .take(50)
            .map(|content| {
                let mut cell = Self::new("");
                cell.source = self.source.clone();
                (cell.caret, cell.anchor) = (content.start + 1, content.end - 1);
                cell.shared_alignment()
            });
        let first = all
            .next()
            .unwrap_or_else(|| Some(self.document_alignment()))?;
        all.all(|other| other == Some(first)).then_some(first)
    }

    /// The alignment that comes from what the paragraphs are in: another command, a figure,
    /// the columns of a table, a rule.
    fn alignment_around(&self) -> Option<Alignment> {
        let root = LinkedNode::new(self.source.root());
        let mut below = match self.align_call() {
            Some((call, _)) => after(&root, call.start)?.parent()?.clone(),
            None => self.enclosing_markup(&root),
        };
        let caret = self.selection().map_or(self.caret, |s| s.start);
        let mut place = self.align_call().map_or(caret, |(call, _)| call.start);
        loop {
            // The last of the rules before it.
            let rule = below
                .children()
                .take_while(|c| c.offset() < place)
                .filter(|c| c.kind() == SyntaxKind::SetRule)
                .filter(|c| c.children().any(|n| n.leaf_text() == "align"))
                .filter_map(|c| across(&self.text()[c.children().next_back()?.range()]))
                .last();
            let given = rule.or_else(|| match call_name(&below).as_deref() {
                _ if below.kind() != SyntaxKind::FuncCall => None,
                Some("align" | "place") => {
                    let args = below.children().next_back()?;
                    let mut codes = arguments(&args).map(|a| across(&self.text()[a.range()]));
                    codes.find_map(|a| a)
                }
                Some("figure") => Some(Alignment::Center),
                Some("table" | "grid") => across(&tables::read(&below)?.alignment(&below, caret)?),
                _ => {
                    let args = below.children().next_back()?;
                    let cell = below.children().next()?.kind() == SyntaxKind::FieldAccess;
                    let value = named_argument(&args, "align").filter(|_| cell)?;
                    across(&self.text()[value.range()])
                }
            });
            if given.is_some() {
                return given;
            }
            place = below.offset();
            below = below.parent()?.clone();
        }
    }

    /// The one of the paragraphs without a command.
    fn document_alignment(&self) -> Alignment {
        match self.settings().justify {
            Some(true) => Alignment::Justified,
            _ => Alignment::Left,
        }
    }

    /// Takes away the commands of justified lines from the chosen paragraphs.
    fn unjustify(&mut self) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let edits: Vec<_> = justified_in(&root, &range)
            .into_iter()
            .flat_map(|j| {
                let w = j.wrapper;
                [
                    Edit::new(w.outer.start..w.inner.start, ""),
                    Edit::new(w.inner.end..w.outer.end, ""),
                ]
            })
            .collect();
        if edits.is_empty() {
            return Ok(());
        }
        self.commit(edits, None, false)
    }

    /// Gives a command of its own to each of the chosen paragraphs: Typst does not take
    /// more of them in one. The items of a list have it inside, the titles do not have it.
    fn justify(&mut self, head: &str) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        if in_code(&root, self.caret) {
            return Err(Refusal::Code);
        }
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let markup = self.enclosing_markup(&root);
        if blocks(self.text(), &markup, &range).is_empty() {
            let caret = self.caret + head.len();
            let edit = Edit::new(self.caret..self.caret, format!("{head}]"));
            return self.commit(vec![edit], Some(caret), false);
        }
        let mut found = Vec::new();
        paragraphs(self.text(), &markup, &range, &mut found);
        let mut edits = Vec::new();
        for block in &found {
            let content = self.text()[block.start..block.end].trim_end();
            if !is_inline(&root, block, false) || content.is_empty() {
                continue;
            }
            edits.push(Edit::new(block.start..block.start, head));
            let end = block.start + content.len();
            edits.push(Edit::new(end..end, close_call(self.text(), end)));
        }
        if edits.is_empty() {
            return Err(Refusal::Title);
        }
        self.commit(edits, None, false)
    }

    /// Whether the block is a page break or a table of contents, which do not go in
    /// lists, quotes and the like.
    fn stands_alone(&self, root: &LinkedNode, block: &Block) -> bool {
        let range = block.start..block.end;
        if block.marked || !self.text()[range.clone()].contains('#') {
            return false;
        }
        let known = ["page", "pagebreak", "colbreak", "outline", "bibliography"];
        let mut names: Vec<String> = known.map(str::to_owned).into();
        // The functions of the document that have one of them inside.
        for binding in root.children() {
            if binding.kind() == SyntaxKind::LetBinding
                && names
                    .iter()
                    .any(|n| has_call(&binding, &binding.range(), n))
                && let Some(name) = binding
                    .children()
                    .find_map(|c| match c.kind() {
                        SyntaxKind::Ident => Some(c),
                        SyntaxKind::Closure => c.children().next(),
                        _ => None,
                    })
                    .filter(|c| c.kind() == SyntaxKind::Ident)
            {
                names.push(name.leaf_text().to_string());
            }
        }
        names.iter().any(|name| has_call(root, &range, name))
    }

    /// Aligns the selected paragraphs. Left is how they are without a command.
    pub fn set_alignment(&mut self, alignment: Alignment) -> Outcome {
        let done = |d: &Self| d.alignment() == alignment;
        if let Some(outcome) = self.on_cells(done, |d| d.apply_alignment(alignment)) {
            return outcome;
        }
        if self.across_around().is_none() {
            return self.on_paragraphs(|d| d.apply_alignment(alignment));
        }
        self.as_one_step(|d| {
            d.on_paragraphs(|d| d.apply_alignment(alignment))?;
            d.align_across(None)
        })
    }

    /// What is across the page is only as wide as its words: the alignment that all its
    /// paragraphs have must be in the command that puts them there, or it is not seen.
    /// `given` is the one of those without their own.
    fn align_across(&mut self, given: Option<Alignment>) -> Outcome {
        let Some((call, content)) = self.across_around() else {
            return Ok(());
        };
        let root = LinkedNode::new(self.source.root());
        let markup = after(&root, content.start)
            .map(|leaf| content_around(&root, &(leaf.offset()..leaf.offset())));
        let found = markup.map(|markup| blocks(self.text(), &markup, &content));
        let found: Vec<_> = found
            .unwrap_or_default()
            .iter()
            .map(|block| aligned(&root, block))
            .collect();
        let head_of = |own: &Wrapper| &self.text()[own.outer.start..own.inner.start];
        let mut each = found.iter().map(|own| {
            let down = own
                .as_ref()
                .map_or(Position::Top, |o| Position::of(head_of(o)));
            let own = own.as_ref().map_or(given, |own| across(head_of(own)));
            own.filter(|_| down == Position::Top)
        });
        let first = each.next().flatten();
        let Some(alignment) = first.filter(|_| each.all(|other| other == first)) else {
            return Ok(());
        };
        let head = &self.text()[call.start..content.start];
        let place = head.find('(').zip(head.find(','));
        let Some((open, comma)) = place.filter(|(open, comma)| open < comma) else {
            return Ok(());
        };
        let down = match Position::of(&head[open..comma]) {
            Position::Bottom => "bottom",
            Position::Middle => return Ok(()),
            Position::Top => "top",
        };
        let new = match alignment {
            Alignment::Center | Alignment::Right => format!("{down} + {}", alignment.code()),
            _ => down.to_owned(),
        };
        let mut edits = Vec::new();
        if new != head[open + 1..comma] {
            edits.push(Edit::new(call.start + open + 1..call.start + comma, new));
        }
        for own in found.iter().flatten() {
            edits.push(Edit::new(own.outer.start..own.inner.start, ""));
            edits.push(Edit::new(own.inner.end..own.outer.end, ""));
        }
        if edits.is_empty() {
            return Ok(());
        }
        self.commit_blocks(edits)
    }

    fn apply_alignment(&mut self, alignment: Alignment) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let document = self.document_alignment();
        let head = alignment
            .head(document)
            .filter(|head| head.starts_with("#par"));
        if head.is_none() && justified_in(&root, &range).is_empty() {
            return self.align(alignment);
        }
        // With more than one selected, all of them take it.
        if self.shared_alignment() == Some(alignment) {
            return Ok(());
        }
        self.as_one_step(|d| {
            d.unjustify()?;
            let plain = match alignment {
                Alignment::Justified => Alignment::Left,
                other => other,
            };
            match d.align(plain) {
                Err(Refusal::Nothing) => {}
                other => other?,
            }
            head.map_or(Ok(()), |head| d.justify(&head))
        })
    }

    fn align(&mut self, alignment: Alignment) -> Outcome {
        // In a document with justified lines, the left is a command of the paragraph.
        let alignment = match alignment {
            Alignment::Justified => Alignment::Left,
            other => other,
        };
        let around = self
            .alignment_around()
            .filter(|a| *a != Alignment::Left)
            .unwrap_or(Alignment::Left);
        let across = Some(alignment).filter(|a| *a != around);
        self.align_with(|head| align_open(across, Position::of(head)))
    }

    /// Where on its page the paragraph of the caret is.
    pub fn position(&self) -> Position {
        if let Some((call, content)) = self.align_call() {
            return Position::of(&self.text()[call.start..content.start]);
        }
        let root = LinkedNode::new(self.source.root());
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let mut found: Vec<_> = blocks(self.text(), &self.enclosing_markup(&root), &range)
            .iter()
            .map(|b| {
                aligned(&root, b).map_or(Position::Top, |w| {
                    Position::of(&self.text()[w.outer.start..w.inner.start])
                })
            })
            .collect();
        found.dedup();
        match found[..] {
            [only] => only,
            _ => Position::Top,
        }
    }

    /// Puts the selected paragraphs at the top, in the middle or at the bottom of what is
    /// left of the page. Those after them follow.
    pub fn set_position(&mut self, position: Position) -> Outcome {
        self.without_justified(true, |d| {
            let root = LinkedNode::new(d.source.root());
            let mut node = Some(d.enclosing_markup(&root));
            // In a table, a list or a box there is no page to divide.
            while let Some(n) = node {
                if is_marked_block(n.kind()) && n.kind() != SyntaxKind::Heading
                    || n.kind() == SyntaxKind::FuncCall && call_name(&n).as_deref() != Some("align")
                {
                    return Err(Refusal::NoPage);
                }
                node = n.parent().cloned();
            }
            d.align_with(|head| align_open(across(head), position))
        })
    }

    /// Changes the command around the selected paragraphs: `open` gives its start from
    /// the one that there is, or nothing if it is not needed.
    fn align_with(&mut self, open: impl Fn(&str) -> String) -> Outcome {
        if let Some((call, content)) = self.align_call() {
            let old = &self.text()[call.start..content.start];
            let new = open(old);
            if new == old {
                return Ok(());
            }
            if let Some(edits) = self.split_alignment(&new, &call, &content) {
                // The spaces at the end of the paragraph go away: the caret stays in it.
                if self.selection().is_none()
                    && let Some(gap) = edits
                        .iter()
                        .map(|e| &e.range)
                        .find(|r| r.start < self.caret && self.caret < r.end)
                {
                    self.caret = gap.start;
                    self.anchor = gap.start;
                }
                return self.commit_blocks(edits);
            }
            let edits = if new.is_empty() {
                vec![
                    Edit::new(call.start..content.start, ""),
                    Edit::new(content.end..call.end, ""),
                ]
            } else {
                vec![Edit::new(call.start..content.start, new)]
            };
            return self.commit_blocks(edits);
        }
        let root = LinkedNode::new(self.source.root());
        if in_code(&root, self.caret) {
            return Err(Refusal::Code);
        }
        let markup = self.enclosing_markup(&root);
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let found = blocks(self.text(), &markup, &range);
        if found.is_empty() {
            let open = open("");
            if open.is_empty() {
                return Err(Refusal::Nothing);
            }
            let caret = self.caret + open.len();
            let edit = Edit::new(self.caret..self.caret, format!("{open}]"));
            return self.commit(vec![edit], Some(caret), false);
        }
        let mut edits = Vec::new();
        let new = |block: &Block| {
            let old = aligned(&root, block);
            open(old.map_or("", |w| &self.text()[w.outer.start..w.inner.start]))
        };
        for group in found.chunk_by(|a, b| {
            // A definition inside the command would not be seen outside.
            !self.text()[a.end..b.start].contains('#')
                && !self.stands_alone(&root, a)
                && !self.stands_alone(&root, b)
                && new(a) == new(b)
        }) {
            let open = new(&group[0]);
            let left = open.is_empty();
            if self.stands_alone(&root, &group[0]) {
                continue;
            }
            // The commands they already have go away.
            for (i, block) in group.iter().enumerate() {
                let first = if i == 0 { &*open } else { "" };
                let last = i + 1 == group.len() && !left;
                let (start, end) = match aligned(&root, block) {
                    Some(w) => (w.outer.start..w.inner.start, w.inner.end..w.outer.end),
                    None => {
                        let rest = &self.text()[block.end..];
                        let spaces = rest.len() - rest.trim_start_matches(' ').len();
                        let end = block.end + spaces;
                        (block.start..block.start, end..end)
                    }
                };
                let close = if last {
                    close_call(self.text(), end.end)
                } else {
                    ""
                };
                edits.push(Edit::new(start, first));
                edits.push(Edit::new(end, close));
            }
        }
        edits.retain(|e| !(e.range.is_empty() && e.text.is_empty()));
        if edits.is_empty() {
            return Err(Refusal::Nothing);
        }
        self.commit(edits, None, false)
    }

    /// The edits that give an alignment to the selected paragraphs when others are in
    /// the same command, which stays around those.
    fn split_alignment(
        &self,
        open: &str,
        call: &Range<usize>,
        content: &Range<usize>,
    ) -> Option<Vec<Edit>> {
        if content.is_empty() {
            return None;
        }
        let text = self.text();
        let root = LinkedNode::new(self.source.root());
        let markup = self.enclosing_markup(&root);
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let chosen = blocks(text, &markup, &range);
        let start = chosen.first().map_or(self.caret, |b| b.start);
        let end = chosen.last().map_or(self.caret, |b| b.end);
        let all = blocks(text, &markup, content);
        let previous = all.iter().rfind(|b| b.end <= start && b.start < start);
        // A label alone is of the paragraph above, which it follows.
        let is_label =
            |b: &&Block| after(&root, b.start).is_some_and(|l| l.range() == (b.start..b.end));
        let end = all
            .iter()
            .filter(|b| b.start >= end)
            .take_while(|b| text[b.start..].starts_with('<') && is_label(b))
            .last()
            .map_or(end, |b| b.end);
        let next = all.iter().find(|b| b.start >= end && b.end > end);
        if previous.is_none() && next.is_none() {
            return None;
        }
        let head = &text[call.start..content.start];
        let close = if open.is_empty() { "" } else { "]" };
        Some(vec![
            match previous {
                Some(b) => Edit::new(b.end..start, format!("]\n\n{open}")),
                None => Edit::new(call.start..content.start, open),
            },
            match next {
                Some(b) => Edit::new(end..b.start, format!("{close}\n\n{head}")),
                None => Edit::new(content.end..call.end, close),
            },
        ])
    }

    // --------------------------------------------- notes, quotes, separate blocks

    /// The innermost call of `name` whose content contains the caret: all of it, and
    /// its content.
    fn call_around(&self, name: &str) -> Option<(Range<usize>, Range<usize>)> {
        self.call_around_place(name, self.caret)
    }

    fn call_around_place(&self, name: &str, pos: usize) -> Option<(Range<usize>, Range<usize>)> {
        let root = LinkedNode::new(self.source.root());
        for leaf in [before(&root, pos), after(&root, pos)]
            .into_iter()
            .flatten()
        {
            let mut node = Some(leaf);
            while let Some(call) = node {
                node = call.parent().cloned();
                if call.kind() == SyntaxKind::FuncCall
                    && call_name(&call).as_deref() == Some(name)
                    && let Some(content) = body(&call)
                    && let Some(code) = code_around(&call)
                    && content.offset() <= pos
                    && pos <= content.range().end
                {
                    return Some((code, content.range()));
                }
            }
        }
        None
    }

    /// Whether the caret is in a footnote.
    pub fn in_footnote(&self) -> bool {
        self.call_around("footnote").is_some()
    }

    /// Whether the caret is in a block quote.
    pub fn in_quote(&self) -> bool {
        self.call_around("quote").is_some()
    }

    /// Adds a footnote at the caret and moves into it; from a note, goes back to the
    /// text right after its number.
    pub fn footnote(&mut self) -> Outcome {
        if let Some((note, content)) = self.call_around("footnote") {
            if self.text()[content].trim().is_empty() {
                return self.commit(vec![Edit::new(note.clone(), "")], Some(note.start), false);
            }
            self.caret = note.end;
            self.anchor = note.end;
            return Ok(());
        }
        self.drop_unused_format();
        let root = LinkedNode::new(self.source.root());
        let pos = self.selection().map_or(self.caret, |s| s.end);
        if in_code(&root, pos) || self.in_header() {
            return Err(Refusal::Code);
        }
        // The note goes at the end of the selection, wherever the caret is.
        let across = |c: usize| {
            let mut end = self.clone();
            (end.caret, end.anchor) = (c, c);
            end.across_around().is_some()
        };
        if across(pos) || across(self.caret) {
            return Err(Refusal::NoNotes);
        }
        let new = format!("#footnote[{}", close_call(self.text(), pos));
        let caret = pos + "#footnote[".len();
        self.anchor = self.caret;
        self.commit(vec![Edit::new(pos..pos, new)], Some(caret), false)
    }

    /// Puts code that stands on its own, such as `#pagebreak()`, at the caret; the
    /// paragraph is split if needed. The caret goes after it.
    pub fn insert_block(&mut self, code: &str) -> Outcome {
        self.as_one_step(|d| {
            if d.selection().is_some() {
                let end = d.caret.max(d.anchor);
                d.set_caret(end, false);
            }
            d.drop_unused_format();
            // An item with nothing in it is not a list yet.
            if d.list_kind().is_some() {
                let root = LinkedNode::new(d.source.root());
                let item = d.item_at(&root, d.caret).map(|i| i.range());
                if let Some(item) = item
                    && d.text()[item.start..item.end.max(d.caret)].trim().len() == 1
                {
                    // Inside another item, what is inserted goes after that one.
                    let head = &d.text()[..item.start];
                    let line = head.trim_end_matches(' ');
                    let start = match line.len() < head.len() && line.ends_with('\n') {
                        true => line.trim_end().len(),
                        false => item.start,
                    };
                    let sign = Edit::new(start..item.end.max(d.caret), "");
                    d.commit(vec![sign], Some(start), false)?;
                }
            }
            if code.starts_with("#outline") || code.starts_with("#pagebreak") {
                if d.in_header() {
                    return Err(Refusal::Code);
                }
                d.leave_calls()?;
                if code.starts_with("#pagebreak") && d.in_columns() {
                    return Err(Refusal::Columns);
                }
            }
            // An empty line, also one with the style of a heading, is taken over.
            let root = LinkedNode::new(d.source.root());
            let line = match empty_line(&root, d.caret) {
                Some(line) => Some(line_start(&root, &line)..line.end),
                None => before(&root, d.caret)
                    .and_then(|l| marker_before(&root, &l))
                    .filter(|m| m.kind() == SyntaxKind::HeadingMarker)
                    .filter(|_| ends_line(&root, d.caret))
                    .map(|m| m.offset()..d.caret),
            };
            if let Some(line) = line {
                let at = line.start;
                d.commit(vec![Edit::new(line, "")], Some(at), false)?;
            }
            let block = |d: &Self| {
                let root = LinkedNode::new(d.source.root());
                let markup = d.enclosing_markup(&root);
                blocks(d.text(), &markup, &(d.caret..d.caret))
                    .into_iter()
                    .next()
            };
            if in_code(&LinkedNode::new(d.source.root()), d.caret) {
                return Err(Refusal::Code);
            }
            let is_first =
                |d: &Self, b: &Block| d.text()[b.start..d.caret].chars().all(|c| "*_".contains(c));
            if let Some(b) = block(d)
                && !b.marked
                && !is_first(d, &b)
                && !d.text()[d.caret.min(b.end)..b.end]
                    .chars()
                    .all(|c| "*_] ".contains(c))
            {
                d.enter()?;
            }
            // At the start of a heading, or of a list, it goes before it.
            let at_start = |d: &Self, b: &Block| {
                b.body <= d.caret && d.text()[b.body..d.caret].chars().all(|c| "*_".contains(c))
            };
            if let Some(b) = block(d)
                && b.marked
                && code.ends_with("break()")
                && d.text()[b.start..].starts_with('=')
                && b.body < d.caret
                && d.caret < b.end
                && !at_start(d, &b)
            {
                // The words after the caret are a heading of their own.
                d.enter()?;
            }
            if let Some(b) = block(d)
                && b.marked
                && at_start(d, &b)
                && (d.text()[b.start..].starts_with('=') || d.starts_list(b.start))
            {
                let new = format!("{}{code}\n\n", d.blank_page(code, b.start));
                let caret = d.caret + new.len();
                return d.commit(vec![Edit::new(b.start..b.start, new)], Some(caret), false);
            }
            let (pos, before, after) = match block(d) {
                Some(b) if !b.marked && is_first(d, &b) => (b.start, "", "\n\n"),
                Some(b) => (b.end, "\n\n", "\n\n"),
                None => (d.caret, "", "\n\n"),
            };
            let blank = d.blank_page(code, pos);
            let new = format!("{before}{blank}{code}{after}");
            let caret = pos + new.len();
            d.commit(vec![Edit::new(pos..pos, new)], Some(caret), false)
        })
    }

    /// The empty line for a page with nothing in it, so that one can write there.
    fn blank_page(&self, code: &str, start: usize) -> &'static str {
        if !code.starts_with("#pagebreak") {
            return "";
        }
        let root = LinkedNode::new(self.source.root());
        let nodes = root.children().take_while(|n| n.offset() < start);
        let last = nodes
            .filter(|n| {
                !(n.kind().is_trivia()
                    || is_statement(n.kind())
                    || matches!(n.kind(), SyntaxKind::Hash | SyntaxKind::Semicolon))
            })
            .last();
        match last {
            Some(n) if !call_name_is(&n, "pagebreak") => "",
            _ => "~\n\n",
        }
    }

    /// Whether the item that starts there is the first of a list that is in no other.
    fn starts_list(&self, start: usize) -> bool {
        let root = LinkedNode::new(self.source.root());
        let Some(item) = self.item_at(&root, start + 1) else {
            return false;
        };
        let mut before = item.prev_sibling();
        while let Some(node) = before.as_ref().filter(|n| n.kind() == SyntaxKind::Space) {
            before = node.prev_sibling();
        }
        item.offset() == start
            && before.is_none_or(|n| n.kind() != item.kind())
            && item
                .parent()
                .and_then(|p| p.parent_kind())
                .is_none_or(|k| !is_marked_block(k))
    }

    /// Whether the caret is in the settings of the page: its header or its footer.
    fn in_header(&self) -> bool {
        let mut node = before(&LinkedNode::new(self.source.root()), self.caret);
        while let Some(n) = node {
            if n.kind() == SyntaxKind::SetRule && self.caret < n.range().end {
                return true;
            }
            node = n.parent().cloned();
        }
        false
    }

    /// Whether the caret is in the text of a `#columns`.
    fn in_columns(&self) -> bool {
        let mut node = before(&LinkedNode::new(self.source.root()), self.caret);
        while let Some(n) = node {
            if call_name_is(&n, "columns") && self.caret < n.range().end {
                return true;
            }
            node = n.parent().cloned();
        }
        false
    }

    /// Moves to the end of the paragraph around the notes, tables and alignments the
    /// caret is in: a page break or a table of contents does not work there.
    fn leave_calls(&mut self) -> Outcome {
        const LEFT: [&str; 18] = [
            "block",
            "box",
            "pad",
            "place",
            "rect",
            "stack",
            "footnote",
            "align",
            "par",
            "quote",
            "figure",
            "table",
            "grid",
            "text",
            "strong",
            "emph",
            "link",
            "highlight",
        ];
        let root = LinkedNode::new(self.source.root());
        // The functions of the document that put the text in a block, not in pages.
        let own = |name: &str| {
            root.children()
                .filter(|n| n.kind() == SyntaxKind::LetBinding)
                .map(|n| &self.text()[n.range()])
                .filter(|code| {
                    let rest = code.trim_start_matches("let").trim_start();
                    rest.strip_prefix(name)
                        .is_some_and(|r| r.starts_with(['(', ' ', '=']))
                })
                .any(|code| {
                    !code.contains("page(")
                        && LEFT.iter().any(|call| code.contains(&format!("{call}(")))
                })
        };
        let mut outer = None;
        for leaf in [before(&root, self.caret), after(&root, self.caret)] {
            let mut node = leaf;
            while let Some(n) = node {
                let inside = n.offset() < self.caret && self.caret < n.range().end;
                if inside
                    && n.kind() == SyntaxKind::FuncCall
                    && call_name(&n).is_some_and(|name| LEFT.contains(&&*name) || own(&name))
                {
                    outer = Some(n.clone());
                }
                node = n.parent().cloned();
            }
        }
        let Some(outer) = outer else { return Ok(()) };
        // The words of a heading or of an item are one level deeper than the paragraph.
        let mut place = outer.parent().cloned().ok_or(Refusal::Code)?;
        while let Some(parent) = place.parent().cloned()
            && matches!(
                parent.kind(),
                SyntaxKind::Heading
                    | SyntaxKind::ListItem
                    | SyntaxKind::EnumItem
                    | SyntaxKind::TermItem
                    | SyntaxKind::Strong
                    | SyntaxKind::Emph
            )
        {
            place = parent.parent().cloned().ok_or(Refusal::Code)?;
        }
        let range = outer.range();
        let end = blocks(self.text(), &place, &(range.end..range.end))
            .first()
            .map_or(range.end, |b| b.end);
        self.caret = end;
        self.anchor = end;
        Ok(())
    }

    /// Makes a block quote of the selected paragraphs, or takes them out of it.
    pub fn toggle_quote(&mut self) -> Outcome {
        // A selection that stops where the next paragraph starts is of the ones before.
        if let Some(range) = self.selection()
            && self.caret == range.end
            && self.text()[range.clone()].ends_with('\n')
            && let words = self.text()[range.clone()].trim_end().len()
            && words > 0
        {
            self.set_caret(range.start + words, true);
        }
        // A cell that is all a quote is selected with its command.
        let whole = |d: &Self| {
            d.selection().is_some_and(|s| {
                let words = &d.text()[s];
                words.starts_with("#quote(") && end_of_code(words) == Some(words.len())
            })
        };
        let quoted = |d: &Self| d.in_quote() || whole(d);
        let outcome = self.on_cells(quoted, |d| {
            if whole(d)
                && let Some(range) = d.selection()
            {
                d.set_caret(range.end - 1, false);
            }
            d.apply_quote()
        });
        if let Some(outcome) = outcome {
            return outcome;
        }
        self.on_paragraphs(|d| d.apply_quote())
    }

    fn apply_quote(&mut self) -> Outcome {
        self.without_justified(true, Self::quote)
    }

    fn quote(&mut self) -> Outcome {
        if let Some((quote, content)) = self.call_around("quote") {
            let slice = &self.text()[content.clone()];
            let start = content.start + slice.len() - slice.trim_start().len();
            let end = content.end - (slice.len() - slice.trim_end().len());
            // Who said it stays, in a paragraph under the words.
            let root = LinkedNode::new(self.source.root());
            let author = after(&root, quote.start + 1)
                .and_then(|l| ancestor(&l, |k| k == SyntaxKind::FuncCall))
                .and_then(|call| call.children().next_back())
                .and_then(|args| named_argument(&args, "attribution"))
                .and_then(|value| match value.kind() {
                    SyntaxKind::ContentBlock => Some(self.text()[body(&value)?.range()].to_owned()),
                    SyntaxKind::Str => value
                        .get()
                        .cast::<typst::syntax::ast::Str>()
                        .map(|s| escape_all(&s.get())),
                    _ => None,
                })
                .filter(|author| !author.trim().is_empty())
                .map_or(String::new(), |author| format!("\n\n--- {}", author.trim()));
            let edits = vec![
                Edit::new(quote.start..start.min(end), ""),
                Edit::new(end.max(start.min(end))..quote.end, author),
            ];
            return self.commit_blocks(edits);
        }
        let root = LinkedNode::new(self.source.root());
        if in_code(&root, self.caret) {
            return Err(Refusal::Code);
        }
        let markup = self.enclosing_markup(&root);
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let open = "#quote(block: true)[";
        let found = blocks(self.text(), &markup, &range);
        let (Some(first), Some(last)) = (found.first(), found.last()) else {
            let edit = Edit::new(self.caret..self.caret, format!("{open}]"));
            return self.commit(vec![edit], Some(self.caret + open.len()), false);
        };
        // The rules of a page do not work inside something else.
        let rules = self.text()[first.start..last.end].contains("#set page");
        if rules || found.iter().any(|b| self.stands_alone(&root, b)) {
            return Err(Refusal::Code);
        }
        // An empty item at the end needs the space after its sign.
        let rest = &self.text()[last.end..];
        let end = last.end + rest.len() - rest.trim_start_matches(' ').len();
        let edits = vec![
            Edit::new(first.start..first.start, open),
            Edit::new(end..end, close_call(self.text(), end)),
        ];
        // The caret stays in the quote, also at the end of the paragraph.
        let caret = self.selection().is_none().then(|| self.caret + open.len());
        self.commit(edits, caret, false)
    }

    /// Enter on an empty paragraph: at the end of a quote, or of a text across the
    /// columns, it goes on after it.
    fn leave_quote(&mut self) -> Outcome {
        let quote = self.call_around("quote");
        let around = quote.or_else(|| self.across_around());
        let (quote, content) = around.ok_or(Refusal::Nothing)?;
        let text = self.text();
        // An alignment that ends with it ends too.
        let inner = ["align", "par"]
            .iter()
            .filter_map(|name| self.call_around(name))
            .find(|(call, _)| content.start <= call.start && call.end <= content.end);
        if let Some((call, words)) = inner
            && text[self.caret..words.end].trim().is_empty()
            && text[call.end..content.end].trim().is_empty()
        {
            let above = text[content.start..call.start]
                .trim_end_matches('#')
                .trim_end();
            let start = content.start + above.len();
            let edit = if !text[words.clone()].trim().is_empty() {
                words.start + text[words.clone()].trim_end().len()..words.end
            } else if above.is_empty() {
                return Err(Refusal::Nothing);
            } else {
                start..content.end
            };
            let edits = vec![Edit::new(edit, ""), Edit::new(quote.end..quote.end, "\n\n")];
            let caret = shift_after(quote.end, &edits);
            return self.commit(edits, Some(caret), false);
        }
        if !text[self.caret..content.end].trim().is_empty()
            || text[content.clone()].trim().is_empty()
        {
            return Err(Refusal::Nothing);
        }
        let end = content.start + text[content.clone()].trim_end().len();
        let edits = vec![
            Edit::new(end..content.end, ""),
            Edit::new(quote.end..quote.end, "\n\n"),
        ];
        let caret = shift_after(quote.end, &edits);
        self.commit(edits, Some(caret), false)
    }

    // -------------------------------------------------------------- columns

    /// The columns around the caret: how many, and the command with its content.
    fn columns_around(&self) -> Option<(usize, Range<usize>, Range<usize>)> {
        let (call, content) = self.call_around("columns")?;
        let source = Source::detached(&self.text()[call.start..call.end]);
        let root = LinkedNode::new(source.root());
        let args = after(&root, 1)?.parent()?.children().next_back()?;
        let count = args.children().find(|c| c.kind() == SyntaxKind::Int);
        let count = count.map_or(Some(2), |c| c.leaf_text().parse().ok())?;
        Some((count, call, content))
    }

    /// The text across the columns of the page the caret is in, and its content.
    fn across_around(&self) -> Option<(Range<usize>, Range<usize>)> {
        let (call, content) = self.call_around("place")?;
        let head: String = self.text()[call.start..content.start]
            .split_whitespace()
            .collect();
        head.contains("scope:\"parent\"").then_some((call, content))
    }

    /// How many columns the paragraph of the caret is in, without those of the page:
    /// `ACROSS` if it goes over them.
    pub fn columns(&self) -> usize {
        match (self.columns_around(), self.across_around()) {
            (Some((count, ..)), _) => count,
            (None, Some(_)) => ACROSS,
            (None, None) => 1,
        }
    }

    /// Puts the selected paragraphs in columns, in one again, or `ACROSS` those of the
    /// page, as the title of an article.
    pub fn set_columns(&mut self, count: usize) -> Outcome {
        self.without_justified(true, |d| {
            if count == ACROSS {
                return d.put_across();
            }
            if count == 1
                && d.columns_around().is_none()
                && let Some((call, content)) = d.across_around()
            {
                let slice = &d.text()[content.clone()];
                let start = content.start + slice.len() - slice.trim_start().len();
                let end = (content.start + slice.trim_end().len()).max(start);
                return d.commit_blocks(vec![
                    Edit::new(call.start..start, ""),
                    Edit::new(end..call.end, ""),
                ]);
            }
            d.apply_columns(count)
        })
    }

    fn put_across(&mut self) -> Outcome {
        // Typst only does it for what is directly on the page.
        const NOT_IN: [&str; 14] = [
            "block", "box", "pad", "place", "rect", "stack", "footnote", "quote", "figure",
            "table", "grid", "columns", "list", "enum",
        ];
        if self.columns() == ACROSS {
            return Ok(());
        }
        if self.columns_around().is_some() {
            return self.as_one_step(|d| {
                if !d.out_of_columns()? {
                    d.apply_columns(1)?;
                }
                d.put_across()
            });
        }
        if NOT_IN.iter().any(|name| self.call_around(name).is_some()) {
            return Err(Refusal::Code);
        }
        let given = self.shared_alignment();
        let given = given.filter(|a| matches!(a, Alignment::Center | Alignment::Right));
        let head = self
            .align_call()
            .map(|(call, content)| call.start..content.start);
        let around = head.is_some_and(|head| Position::of(&self.text()[head]) == Position::Top);
        self.as_one_step(|d| {
            if around && given.is_some() {
                d.align_with(|_| String::new())?;
            }
            d.wrap_blocks("#place(top, scope: \"parent\", float: true)[")?;
            let around = d.across_around();
            match around.is_some_and(|(_, content)| d.text()[content].contains("#footnote")) {
                true => Err(Refusal::NoNotes),
                false => d.align_across(given),
            }
        })
    }

    /// Puts the selected paragraphs before the columns they are in, which stay for the
    /// others. Without others it does nothing, and says so.
    fn out_of_columns(&mut self) -> Result<bool, Refusal> {
        let Some((_, call, content)) = self.columns_around() else {
            return Ok(false);
        };
        let root = LinkedNode::new(self.source.root());
        // Also from words that have a command of their own in the columns.
        let Some(leaf) = after(&root, content.start) else {
            return Ok(false);
        };
        let markup = content_around(&root, &(leaf.offset()..leaf.offset()));
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let chosen = blocks(self.text(), &markup, &range);
        let all = blocks(self.text(), &markup, &content);
        let (Some(first), Some(last)) = (chosen.first(), chosen.last()) else {
            return Ok(false);
        };
        let (start, end) = (first.start, last.end);
        let next = all.iter().find(|b| b.start >= end).map(|b| b.start);
        let previous = all.iter().rfind(|b| b.end <= start).map(|b| b.end);
        let gap = match (previous, next) {
            (_, Some(next)) => start..next,
            (Some(previous), None) => previous..end,
            (None, None) => return Ok(false),
        };
        let words = self.text()[start..end].to_owned();
        let moved = |pos: usize| call.start + pos.clamp(start, end) - start;
        let ends = (moved(self.caret), moved(self.anchor));
        let edits = vec![
            Edit::new(call.start..call.start, format!("{words}\n\n")),
            Edit::new(gap, ""),
        ];
        self.commit_at(edits, Some(ends), false)?;
        Ok(true)
    }

    fn apply_columns(&mut self, count: usize) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        if let Some((old, call, content)) = self.columns_around() {
            if old == count {
                return Ok(());
            }
            if count > 1 {
                let head = &self.text()[call.start..content.start];
                let new = match head.find(&format!("({old}")) {
                    Some(at) => {
                        let at = call.start + at + 1;
                        Edit::new(at..at + old.to_string().len(), count.to_string())
                    }
                    None => {
                        let at = call.start + "#columns".len();
                        let (range, new) = match head.contains('(') {
                            true => (at + 1..at + 1, format!("{count}, ")),
                            false => (at..at, format!("({count})")),
                        };
                        Edit::new(range, new)
                    }
                };
                return self.commit_blocks(vec![new]);
            }
            let slice = &self.text()[content.clone()];
            let start = content.start + slice.len() - slice.trim_start().len();
            let end = (content.start + slice.trim_end().len()).max(start);
            let mut edits = vec![Edit::new(call.start..start, "")];
            // Out of the columns, their breaks would start new pages.
            let within = after(&root, start)
                .map(|leaf| content_around(&root, &(leaf.offset()..leaf.offset())));
            let all = within.map(|markup| blocks(self.text(), &markup, &(start..end)));
            for block in all.iter().flatten() {
                if self.text()[block.start..block.end].starts_with("#colbreak(") {
                    let rest = &self.text()[block.end..end];
                    let next = end - rest.trim_start().len();
                    edits.push(Edit::new(block.start..next, ""));
                }
            }
            edits.push(Edit::new(end..call.end, ""));
            return self.commit_blocks(edits);
        }
        if count < 2 {
            return Err(Refusal::Nothing);
        }
        self.wrap_blocks(&format!("#columns({count})["))
    }

    /// Puts the selected paragraphs in a function, which starts with `open`.
    fn wrap_blocks(&mut self, open: &str) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        if in_code(&root, self.caret) {
            return Err(Refusal::Code);
        }
        let markup = self.enclosing_markup(&root);
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let found = blocks(self.text(), &markup, &range);
        let (Some(first), Some(last)) = (found.first(), found.last()) else {
            let caret = self.caret + open.len();
            let edit = Edit::new(self.caret..self.caret, format!("{open}]"));
            return self.commit(vec![edit], Some(caret), false);
        };
        // The rules of a page do not work inside something else.
        let rules = self.text()[first.start..last.end].contains("#set page");
        if rules || found.iter().any(|b| self.stands_alone(&root, b)) {
            return Err(Refusal::Code);
        }
        let rest = &self.text()[last.end..];
        let end = last.end + rest.len() - rest.trim_start_matches(' ').len();
        let caret = self.selection().is_none().then(|| self.caret + open.len());
        let edits = vec![
            Edit::new(first.start..first.start, open),
            Edit::new(end..end, close_call(self.text(), end)),
        ];
        self.commit(edits, caret, false)
    }

    /// Goes on in the next column.
    pub fn column_break(&mut self) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let mut markup = self.enclosing_markup(&root);
        // The words of a heading are in the paragraphs around it.
        while let Some(outer) = markup
            .parent()
            .filter(|p| p.kind() == SyntaxKind::Heading)
            .and_then(|p| p.parent())
        {
            markup = outer.clone();
        }
        let pages = markup.parent().is_none() && self.settings().columns.is_some_and(|c| c > 1);
        let inside = self
            .columns_around()
            .is_some_and(|(.., content)| content.start == markup.offset());
        if !pages && !inside {
            return Err(Refusal::NoColumns);
        }
        self.insert_block("#colbreak()")
    }

    // --------------------------------------------------------------- tables

    /// Adds a table and moves into its first cell. With a caption, even an empty one,
    /// the table is in a figure.
    pub fn insert_table(
        &mut self,
        rows: usize,
        columns: usize,
        header: bool,
        caption: Option<&str>,
    ) -> Outcome {
        let caption = caption.map(|caption| escape_all(caption.trim()));
        let code = new_table(rows.max(1), columns.max(1), header, caption.as_deref());
        self.as_one_step(|d| {
            d.insert_block(&code)?;
            let head = &d.text()[..d.caret];
            let start = head.rfind(&code).ok_or(Refusal::Code)?;
            d.caret = start + code.find('[').map_or(0, |i| i + 1);
            d.anchor = d.caret;
            // The place to write under it is there already, if something follows.
            let end = start + code.len();
            let rest = &d.text()[end..];
            let next = rest.trim_start_matches([' ', '\n']);
            let line = rest[..rest.len() - next.len()].rfind('\n').unwrap_or(0);
            let more = match next.is_empty() || next.starts_with(']') {
                true if rest.starts_with("\n\n\n\n") => 2,
                true => 0,
                // Also the blank line that an item had after its own.
                false => (line + 1).saturating_sub(2),
            };
            if more > 0 {
                let caret = Some(d.caret);
                let edit = Edit::new(end..end + more + 2, "\n\n");
                d.commit(vec![edit], caret, false)?;
            }
            if caption.is_some() {
                d.break_tables()?;
            }
            Ok(())
        })
    }

    /// Lets tables in figures go on to the next page.
    fn break_tables(&mut self) -> Outcome {
        let rule = settings::tables_across_pages(&LinkedNode::new(self.source.root()));
        let Some((range, new)) = rule else {
            return Ok(());
        };
        let edits = vec![Edit::new(range, new)];
        let caret = shift(self.caret, &edits);
        self.commit(edits, Some(caret), false)
    }

    /// The figure around `pos` or, without one, the table or image that could be in it.
    fn figure_at<'a>(&self, root: &LinkedNode<'a>, pos: usize) -> Option<LinkedNode<'a>> {
        let mut node = after(root, pos);
        while let Some(n) = node {
            if n.kind() == SyntaxKind::FuncCall {
                let name = call_name(&n).unwrap_or_default();
                let alone = n.parent_kind() == Some(SyntaxKind::Markup);
                if name == "figure" || (alone && matches!(&*name, "table" | "image" | "grid")) {
                    // It can be in the brackets of a figure: `#figure(..)[#image(..)]`.
                    let outer = n
                        .parent()
                        .and_then(|markup| markup.parent()?.parent()?.parent())
                        .filter(|call| alone && call_name_is(call, "figure"));
                    return Some(outer.cloned().unwrap_or(n));
                }
            }
            node = n.parent().cloned();
        }
        None
    }

    /// Moves to the caption of the table or image at the caret, or in `code` if given.
    /// If there is none it is added, together with the figure around if needed.
    pub fn caption(&mut self, code: Option<Range<usize>>) -> Outcome {
        let pos = code.map_or(self.caret, |code| code.start + 1);
        let root = LinkedNode::new(self.source.root());
        let figure = self.figure_at(&root, pos).ok_or(Refusal::Nothing)?;
        let start = figure.offset();
        let args = figure.children().next_back().ok_or(Refusal::Nothing)?;
        if call_name(&figure).as_deref() != Some("figure") {
            let table = call_name(&figure).as_deref() == Some("table");
            let end = figure.range().end;
            return self.as_one_step(|d| {
                let edits = vec![
                    Edit::new(start..start, "figure("),
                    Edit::new(end..end, ", caption: [])"),
                ];
                let caret = end + "figure(, caption: [".len();
                d.commit(edits, Some(caret), false)?;
                if table { d.break_tables() } else { Ok(()) }
            });
        }
        match named_argument(&args, "caption") {
            Some(caption) if caption.kind() == SyntaxKind::ContentBlock => {
                let end = caption.range().end - 1;
                self.set_caret(end, false);
                Ok(())
            }
            Some(_) => Err(Refusal::Code),
            None => {
                let edits: Vec<_> = added(&args, "caption: []");
                let last = edits.last().ok_or(Refusal::Code)?;
                let words = last.text.rfind(']').unwrap_or(0);
                let caret = shift(last.range.start, &edits[..edits.len() - 1]) + words;
                self.commit(edits, Some(caret), false)
            }
        }
    }

    /// Where the figure at the caret, or in `code`, goes on the page: `auto`, `top`,
    /// `bottom` or, in the text where it is written, `none`. Nothing if there is none.
    pub fn placement(&self, code: Option<Range<usize>>) -> Option<String> {
        let pos = code.map_or(self.caret, |code| code.start + 1);
        let root = LinkedNode::new(self.source.root());
        let figure = self.figure_at(&root, pos)?;
        let args = figure.children().next_back()?;
        let value = (call_name(&figure).as_deref() == Some("figure"))
            .then(|| named_argument(&args, "placement"))
            .flatten();
        Some(value.map_or("none".into(), |v| v.leaf_text().to_string()))
    }

    /// Changes where the figure goes on the page. A table or an image that is not in a
    /// figure is put in one.
    pub fn set_placement(&mut self, code: Option<Range<usize>>, place: &str) -> Outcome {
        let pos = code.map_or(self.caret, |code| code.start + 1);
        let root = LinkedNode::new(self.source.root());
        let figure = self.figure_at(&root, pos).ok_or(Refusal::Nothing)?;
        let args = figure.children().next_back().ok_or(Refusal::Nothing)?;
        let edits = if call_name(&figure).as_deref() != Some("figure") {
            if place == "none" {
                return Err(Refusal::Nothing);
            }
            let end = figure.range().end;
            vec![
                Edit::new(figure.offset()..figure.offset(), "figure("),
                Edit::new(end..end, format!(", placement: {place})")),
            ]
        } else {
            let old = settings::named(&args, "placement");
            match (old, place) {
                (None, "none") => return Err(Refusal::Nothing),
                (Some((pair, _)), "none") => {
                    vec![Edit::new(settings::without_comma(&args, &pair), "")]
                }
                (Some((_, value)), _) => vec![Edit::new(value.range(), place)],
                (None, _) => added(&args, &format!("placement: {place}")),
            }
        };
        self.commit_blocks(edits)
    }

    /// Takes a table or an image out of its figure, with the caption and the label.
    pub fn leave_figure(&mut self, code: Option<Range<usize>>) -> Outcome {
        let pos = code.map_or(self.caret, |code| code.start + 1);
        let root = LinkedNode::new(self.source.root());
        let figure = self.figure_at(&root, pos).ok_or(Refusal::Nothing)?;
        if call_name(&figure).as_deref() != Some("figure") {
            return Err(Refusal::Nothing);
        }
        let args = figure.children().next_back().ok_or(Refusal::Nothing)?;
        let mut content = None;
        for part in args.children() {
            match part.kind() {
                SyntaxKind::FuncCall if content.is_none() => content = Some(part.range()),
                SyntaxKind::Named
                    if part.children().next().is_some_and(|n| {
                        ["caption", "placement"].contains(&n.leaf_text().as_str())
                    }) => {}
                SyntaxKind::LeftParen | SyntaxKind::RightParen | SyntaxKind::Comma => {}
                kind if kind.is_trivia() => {}
                // Something else would be lost.
                _ => return Err(Refusal::Code),
            }
        }
        let content = content.ok_or(Refusal::Code)?;
        let mut end = figure.range().end;
        let label = after(&root, end).and_then(|l| match l.kind() {
            SyntaxKind::Space => after(&root, l.range().end),
            _ => Some(l),
        });
        if let Some(label) = label.filter(|l| l.kind() == SyntaxKind::Label) {
            end = label.range().end;
        }
        let edits = vec![
            Edit::new(figure.offset()..content.start, ""),
            Edit::new(content.end..end, ""),
        ];
        let caret = shift(self.caret.min(content.end), &edits);
        self.commit(edits, Some(caret), false)
    }

    /// The end of the figure, if the caret is at the end of its caption.
    fn end_of_caption(&self, root: &LinkedNode) -> Option<usize> {
        let block = before(root, self.caret)?;
        let mut node = Some(block);
        while let Some(n) = node {
            if n.kind() == SyntaxKind::ContentBlock && n.range().end == self.caret + 1 {
                let named = n.parent()?;
                let is_caption = named.kind() == SyntaxKind::Named
                    && named.children().next()?.leaf_text() == "caption";
                return is_caption.then(|| code_around(&n)).flatten().map(|c| c.end);
            }
            node = n.parent().cloned();
        }
        None
    }

    /// Makes a plain paragraph of a heading or an item with nothing in it.
    fn drop_marker(&mut self) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let markup = self.enclosing_markup(&root);
        let empty = blocks(self.text(), &markup, &(self.caret..self.caret))
            .into_iter()
            .find(|b| b.marked && self.text()[b.body..b.end.max(b.body)].trim().is_empty());
        match empty {
            Some(b) => self.commit(vec![Edit::new(b.start..b.body, "")], Some(b.start), false),
            None => Ok(()),
        }
    }

    /// Whether the caret is in a table that can be changed.
    pub fn in_table(&self) -> bool {
        tables::at(&LinkedNode::new(self.source.root()), self.caret).is_some()
    }

    /// Moves to the next cell or to the previous one; after the last one there is a
    /// new row.
    pub fn next_cell(&mut self, back: bool) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let (table, cell) = tables::at(&root, self.caret).ok_or(Refusal::Nothing)?;
        let target = if back {
            cell.checked_sub(1)
        } else {
            Some(cell + 1)
        };
        let mut target = target.ok_or(Refusal::Nothing)?;
        // An image or the like is not a place to write in.
        while let Some(cell) = table.cells.get(target) {
            if let Some(content) = &cell.content {
                self.set_caret(content.end - 1, false);
                return Ok(());
            }
            target = match back {
                true => target.checked_sub(1).ok_or(Refusal::Nothing)?,
                false => target + 1,
            };
        }
        self.change_table(TableChange::RowBelow)
    }

    /// Adds or deletes rows and columns around the caret.
    /// The first and the last cell of the selection, or twice that of the caret.
    fn selected_cells(&self, root: &LinkedNode) -> Option<(usize, usize)> {
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let (table, first) = tables::at(root, range.start)?;
        let (other, last) = tables::at(root, range.end)?;
        (table.range == other.range).then_some((first, last))
    }

    /// The columns of the selection, or that of the caret, with their table.
    fn selected_columns(&self, root: &LinkedNode) -> Option<(tables::Table, Range<usize>)> {
        let (first, last) = self.selected_cells(root)?;
        let (table, _) = tables::at(root, self.selection().map_or(self.caret, |s| s.start))?;
        let (a, b) = (&table.cells[first], &table.cells[last]);
        let columns = a.column.min(b.column)..a.after().max(b.after());
        Some((table, columns))
    }

    /// How wide the column of the caret is, as Typst writes it.
    pub fn column_width(&self) -> Option<String> {
        let root = LinkedNode::new(self.source.root());
        let (table, columns) = self.selected_columns(&root)?;
        Some(table.width(columns.start).to_owned())
    }

    /// Gives a width to the columns of the selection: `auto`, `1fr` or a length.
    pub fn set_column_width(&mut self, width: &str) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let (table, columns) = self.selected_columns(&root).ok_or(Refusal::Nothing)?;
        self.replace_in_table(table.set_width(&columns, width))
    }

    /// The lines of the table with the caret, if they are of a kind that is known.
    pub fn table_lines(&self) -> Option<Lines> {
        let root = LinkedNode::new(self.source.root());
        tables::at(&root, self.caret)?.0.lines(&root)
    }

    pub fn set_table_lines(&mut self, lines: Lines) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let (table, _) = tables::at(&root, self.caret).ok_or(Refusal::Nothing)?;
        let edits = table.set_lines(&root, lines).ok_or(Refusal::Code)?;
        self.replace_in_table(edits)
    }

    /// Whether the table with the caret has a header.
    pub fn has_table_header(&self) -> bool {
        let root = LinkedNode::new(self.source.root());
        tables::at(&root, self.caret).is_some_and(|(table, _)| table.has_header(&root))
    }

    /// Makes the first row of the table a header, repeated on every page, or takes it back.
    pub fn set_table_header(&mut self, on: bool) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let (table, _) = tables::at(&root, self.caret).ok_or(Refusal::Nothing)?;
        let edits = table.set_header(&root, on).ok_or(Refusal::Code)?;
        self.replace_in_table(edits)
    }

    /// The paragraph, the item or the block of code with a place.
    pub fn block_at(&self, pos: usize) -> Range<usize> {
        let root = LinkedNode::new(self.source.root());
        let pos = pos.min(self.text().len());
        // At the end of a paragraph, that one.
        let line_end = self.text()[pos..].starts_with('\n') || pos == self.text().len();
        let at = if line_end { pos.saturating_sub(1) } else { pos };
        let mut markup = markup_around(&root, at);
        // Words with a format are a part of their paragraph.
        let mut node = markup.clone();
        while let Some(parent) = node.parent().cloned() {
            if parent.kind() == SyntaxKind::Markup {
                markup = parent.clone();
            } else if is_marked_block(parent.kind())
                || parent.kind() == SyntaxKind::FuncCall
                    && wrapper(&parent).is_none_or(|w| w.style.is_none())
            {
                break;
            }
            node = parent;
        }
        let found = blocks(self.text(), &markup, &(pos..pos));
        if let Some(block) = found.first() {
            // The sign of a heading or of an item goes with its first words.
            let sign = markup
                .parent()
                .filter(|p| is_marked_block(p.kind()))
                .filter(|_| self.text()[markup.offset()..block.start].trim().is_empty());
            return sign.map_or(block.start, |p| p.offset())..block.end;
        }
        // In the code of a rule or of a function.
        let code = after(&root, pos).and_then(|leaf| code_around(&leaf));
        code.filter(|code| code.contains(&pos)).unwrap_or(pos..pos)
    }

    /// The colour behind the cell of the caret, as it is written.
    pub fn cell_color(&self) -> Option<String> {
        let root = LinkedNode::new(self.source.root());
        let start = self.selection().map_or(self.caret, |s| s.start);
        let (table, cell) = tables::at(&root, start)?;
        table.color(&root, cell)
    }

    /// Gives the colour `#rrggbb` to the selected cells or to that of the caret; none
    /// takes it away.
    pub fn set_cell_color(&mut self, color: Option<&str>) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let (first, last) = self.selected_cells(&root).ok_or(Refusal::Nothing)?;
        // The caret can be in a table inside one of the cells.
        let start = self.selection().map_or(self.caret, |s| s.start);
        let (table, _) = tables::at(&root, start).ok_or(Refusal::Nothing)?;
        let code = color.map(|c| format!("rgb(\"{c}\")"));
        let edits = table.set_color(&root, &table.inside(first, last), code.as_deref());
        self.replace_in_table(edits.ok_or(Refusal::Code)?)
    }

    /// Moves the border of a column by some points.
    pub fn carry_border(&mut self, border: &Border, by: f32) -> Outcome {
        let table = self.bordered_table(border).ok_or(Refusal::Nothing)?;
        self.replace_in_table(table.carry_border(&border.widths, border.column, border.limit(by)))
    }

    /// Makes the column at the left of a border as wide as its words.
    pub fn fit_column(&mut self, border: &Border) -> Outcome {
        let table = self.bordered_table(border).ok_or(Refusal::Nothing)?;
        self.replace_in_table(table.set_width(&(border.column..border.column + 1), "auto"))
    }

    /// The table of a border, if all its columns are known.
    fn bordered_table(&self, border: &Border) -> Option<tables::Table> {
        let root = LinkedNode::new(self.source.root());
        tables::exactly(&root, &border.table).filter(|t| t.columns == border.widths.len())
    }

    /// Whether the columns at the sides of a border can be changed.
    pub fn can_carry(&self, border: &Border) -> bool {
        self.bordered_table(border).is_some()
    }

    /// Aligns the columns of the selection.
    pub fn align_columns(&mut self, alignment: &str) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let (table, columns) = self.selected_columns(&root).ok_or(Refusal::Nothing)?;
        let edits = table.align(&root, &columns, alignment);
        self.replace_in_table(edits.map_err(|()| Refusal::Code)?)
    }

    fn replace_in_table(&mut self, edits: Vec<settings::Replacement>) -> Outcome {
        let changes = |(range, new): &(Range<usize>, String)| self.text()[range.clone()] != **new;
        let edits: Vec<_> = edits.into_iter().filter(changes).collect();
        if edits.is_empty() {
            return Err(Refusal::Nothing);
        }
        let edits: Vec<_> = edits
            .into_iter()
            .map(|(range, new)| Edit::new(range, new))
            .collect();
        let places = (shift(self.caret, &edits), shift(self.anchor, &edits));
        self.commit_at(edits, Some(places), false)
    }

    pub fn change_table(&mut self, change: TableChange) -> Outcome {
        let one = matches!(
            change,
            TableChange::Merge | TableChange::Split | TableChange::DeleteTable
        );
        let root = LinkedNode::new(self.source.root());
        if let Some((table, _)) = self.area().filter(|_| !one)
            && let Some((first, last)) = self.selected_cells(&root)
        {
            return self.change_lines(change, &table, first, last);
        }
        self.change_line(change)
    }

    /// As many rows or columns as those of the cells from one to another.
    fn change_lines(
        &mut self,
        change: TableChange,
        table: &tables::Table,
        first: usize,
        last: usize,
    ) -> Outcome {
        let (rows, columns) = table.area(first, last);
        let (rows, columns) = (rows.start..rows.end.min(table.rows), columns);
        let is_row = matches!(
            change,
            TableChange::RowAbove | TableChange::RowBelow | TableChange::DeleteRow
        );
        let lines = if is_row {
            rows.clone()
        } else {
            columns.clone()
        };
        let place = match change {
            TableChange::RowBelow => (rows.end - 1, columns.start),
            TableChange::ColumnAfter => (rows.start, columns.end - 1),
            _ => (rows.start, columns.start),
        };
        let cells = table.cells.iter().filter(|c| c.content.is_some());
        let line = |(row, column): (usize, usize)| if is_row { row } else { column };
        let mut near: Vec<_> = cells
            .filter(|c| match is_row {
                true => c.row == line(place),
                false => c.column == line(place),
            })
            .collect();
        near.sort_by_key(|c| (c.row.abs_diff(place.0), c.column.abs_diff(place.1)));
        let caret = near.first().and_then(|c| c.content.as_ref());
        let caret = caret.map(|c| c.end - 1).ok_or(Refusal::Merged)?;
        let delete = matches!(change, TableChange::DeleteRow | TableChange::DeleteColumn);
        let all = if is_row { table.rows } else { table.columns };
        if delete && lines.len() == all {
            return self.change_line(TableChange::DeleteTable);
        }
        self.as_one_step(|d| {
            d.set_caret(caret, false);
            for _ in lines {
                d.change_line(change)?;
            }
            Ok(())
        })
    }

    fn change_line(&mut self, change: TableChange) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let (mut table, mut cell) = tables::at(&root, self.caret).ok_or(Refusal::Nothing)?;
        if change == TableChange::Merge
            && let Some(range) = self.selection()
            && let Some((outer, first)) = tables::at(&root, range.start)
            && outer.range != table.range
        {
            // The caret can be in a table inside one of the cells.
            (table, cell) = (outer, first);
        }
        let edits = match change {
            TableChange::Merge => {
                let (first, last) = self.selected_cells(&root).ok_or(Refusal::Nothing)?;
                let edits = table.merge(&root, self.text(), first, last);
                Some(edits.map_err(|()| Refusal::Nothing)?)
            }
            TableChange::Split => {
                let edits = table.split(&root, self.text(), cell);
                Some(edits.map_err(|()| Refusal::Nothing)?)
            }
            _ => table
                .change(&root, self.text(), cell, change)
                .map_err(|()| Refusal::Merged)?,
        };
        let Some(edits) = edits else {
            // Nothing would be left: the table goes, with the figure around it if any.
            let call = after(&root, table.range.start).ok_or(Refusal::Nothing)?;
            let code = code_around(&call).ok_or(Refusal::Code)?;
            (self.anchor, self.caret) = (code.start, code.end);
            return self.delete_selection();
        };
        let edits: Vec<_> = edits
            .into_iter()
            .map(|(range, new)| Edit::new(range, new))
            .collect();
        let (mut row, mut column) = (table.cells[cell].row, table.cells[cell].column);
        if change == TableChange::Merge
            && let Some((first, last)) = self.selected_cells(&root)
        {
            let (first, last) = (&table.cells[first], &table.cells[last]);
            (row, column) = (first.row.min(last.row), first.column.min(last.column));
        }
        let below = table.cells[cell].below();
        let caret = shift(self.caret, &edits);
        self.commit(edits, Some(caret), false)?;

        // The caret goes to the new cell, or to the one that took the place of its own.
        let root = LinkedNode::new(self.source.root());
        let mut node = after(&root, table.range.start);
        let changed = loop {
            let Some(n) = node else { return Ok(()) };
            if let Some(table) = tables::read(&n) {
                break table;
            }
            node = n.parent().cloned();
        };
        let (row, column) = match change {
            TableChange::RowBelow if cell + 1 == table.cells.len() => (below, 0),
            TableChange::RowBelow => (below, column),
            TableChange::ColumnAfter => (row, table.cells[cell].after()),
            _ => (row, column),
        };
        let (row, column) = (row.min(changed.rows - 1), column.min(changed.columns - 1));
        let cell = changed.cells.iter().find(|c| c.covers(row, column));
        // One made by code cannot be written in: the nearest that can, or what follows.
        let near = || {
            let cells = changed.cells.iter().filter(|c| c.content.is_some());
            cells.min_by_key(|c| (c.row.abs_diff(row), c.column.abs_diff(column)))
        };
        let cell = cell.filter(|c| c.content.is_some()).or_else(near);
        self.caret = match cell.and_then(|c| c.content.as_ref()) {
            Some(content) => content.end - 1,
            None => {
                let (root, end) = (LinkedNode::new(self.source.root()), changed.range.end);
                words_below(&root, end).unwrap_or_else(|| self.step_right(end))
            }
        };
        self.anchor = self.caret;
        if let Some(last) = self.undo.last_mut() {
            last.after = (self.caret, self.anchor);
        }
        Ok(())
    }

    // --------------------------------------------------------------- images

    /// Adds an image in a block of its own; `width` is a percentage of the text's.
    pub fn insert_image(&mut self, path: &str, width: f64, caption: &str) -> Outcome {
        let path = path.replace('\\', "\\\\").replace('"', "\\\"");
        let caption = match caption.trim() {
            "" => String::new(),
            caption => format!(", caption: [{}]", escape_all(caption)),
        };
        let code = format!("#figure(image(\"{path}\", width: {width}%){caption})");
        self.insert_block(&code)
    }

    /// The call of `image` in a piece of code, if there is just one.
    fn image_call<'a>(&self, root: &LinkedNode<'a>, code: &Range<usize>) -> Option<LinkedNode<'a>> {
        let mut found = None;
        let mut stack = vec![root.clone()];
        while let Some(node) = stack.pop() {
            let range = node.range();
            if range.end <= code.start || code.end <= range.start {
                continue;
            }
            if node.kind() == SyntaxKind::FuncCall
                && code.start <= range.start
                && range.end <= code.end
                && call_name(&node).as_deref() == Some("image")
                && found.replace(node.clone()).is_some()
            {
                return None;
            }
            stack.extend(node.children());
        }
        found
    }

    /// The width of the image in a piece of code, as a percentage: `Some(None)` if it
    /// is not set, or is of another kind.
    pub fn image_width(&self, code: &Range<usize>) -> Option<Option<f64>> {
        let root = LinkedNode::new(self.source.root());
        let args = self.image_call(&root, code)?.children().next_back()?;
        let width = named_argument(&args, "width")
            .and_then(|value| value.leaf_text().strip_suffix('%')?.parse().ok());
        Some(width)
    }

    /// Changes the width of the image in a piece of code.
    pub fn set_image_width(&mut self, code: &Range<usize>, width: f64) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let args = self
            .image_call(&root, code)
            .and_then(|call| call.children().next_back())
            .ok_or(Refusal::Nothing)?;
        self.commit_blocks(match named_argument(&args, "width") {
            Some(value) => vec![Edit::new(value.range(), format!("{width}%"))],
            None => added(&args, &format!("width: {width}%")),
        })
    }

    /// How many words there are in the document, or in the selection. Code and
    /// formulas do not count.
    pub fn words(&self) -> usize {
        let range = self.selection().unwrap_or(0..self.text().len());
        let mut text = String::new();
        words_of(&LinkedNode::new(self.source.root()), &range, &mut text);
        text.split_whitespace()
            .filter(|word| word.contains(char::is_alphanumeric))
            .count()
    }

    // ---------------------------------------- references, citations, formulas

    /// The places of the document a reference can lead to.
    pub fn places(&self) -> Vec<Place> {
        references::places(&LinkedNode::new(self.source.root()), &|node| {
            let mut text = String::new();
            plain_text(node, &mut text);
            text
        })
    }

    /// Writes code at the caret, or after the selection, in the middle of the text.
    fn insert_inline(&mut self, code: &str) -> Outcome {
        if self.selection().is_none() && self.is_after_block_or_rule() {
            return self.as_one_step(|d| {
                d.start_paragraph()?;
                d.insert_inline(code)
            });
        }
        let pos = self.selection().map_or(self.caret, |s| s.end);
        if in_code(&LinkedNode::new(self.source.root()), pos) {
            return Err(Refusal::Code);
        }
        let last = code.len() - code.chars().next_back().map_or(0, char::len_utf8);
        let end = match code.starts_with('@') {
            true => "",
            false => close_call(self.text(), pos).trim_start_matches(']'),
        };
        let new = format!("{}{}{end}", &code[..last], &code[last..]);
        let after = pos + code.len();
        self.anchor = self.caret;
        self.commit(vec![Edit::new(pos..pos, new)], Some(after), false)?;
        // Outside of the code, whatever is typed next.
        self.stay_at(self.end_of(code, pos));
        Ok(())
    }

    /// Where `code`, just written at `pos`, ends: the sign of a format or an address
    /// before it can have become longer, and the label of a heading goes after it.
    fn end_of(&self, code: &str, pos: usize) -> usize {
        let text = self.text();
        let after = text[pos..].find(code).map(|at| pos + at);
        let near = after.filter(|at| at - pos < code.len() + "#strong[".len());
        let head = &text[..text.floor_char_boundary(pos + code.len())];
        let at = near.or_else(|| head.rfind(code)).or(after).unwrap_or(pos);
        (at + code.len()).min(text.len())
    }

    /// Puts the caret exactly at `pos` after a command, also when it is done again.
    fn stay_at(&mut self, pos: usize) {
        (self.caret, self.anchor) = (pos, pos);
        if let Some(last) = self.undo.last_mut() {
            last.after = (pos, pos);
        }
    }

    /// `@name` for the label `code`, if what follows `pos` would not become part of it.
    fn short_reference(&self, code: &str, pos: usize) -> Option<String> {
        let name = code.strip_prefix('<')?.strip_suffix('>')?;
        let next = &self.text()[pos..];
        let longer = next.starts_with(['-', '_'])
            || next
                .trim_start_matches(['.', ':', '-', '_'])
                .starts_with(|c: char| c.is_alphanumeric() || c == '[');
        (!longer).then(|| format!("@{name}"))
    }

    /// Refers to a place returned by [`Document::places`], giving it a label if it has
    /// none. Headings without numbers are referred to by their text.
    pub fn insert_reference(&mut self, place: &Place) -> Outcome {
        if !place.is_reachable() {
            return Err(Refusal::Code);
        }
        let root = LinkedNode::new(self.source.root());
        let pos = self.selection().map_or(self.caret, |s| s.end);
        if in_code(&root, pos) {
            return Err(Refusal::Code);
        }
        let numbered = references::numbered_headings(&root);
        let label = match &place.label {
            Some(label) => label.clone(),
            None => references::new_label(&root, place),
        };
        let code = references::label_code(&label);
        let link = if place.kind == PlaceKind::Heading && !numbered {
            format!("#link({code})[{}]", escape_all(&place.text))
        } else if let Some(short) = self.short_reference(&code, pos) {
            short
        } else {
            format!("#ref({code})")
        };
        self.as_one_step(|d| {
            d.set_caret(pos, false);
            d.caret = pos;
            d.anchor = pos;
            let length = d.text().len();
            d.insert_inline(&link)?;
            if place.label.is_none() {
                // At the end of a heading, what was added is a part of it.
                let heading = place.kind == PlaceKind::Heading;
                let end = if pos < place.end || heading && pos == place.end {
                    place.end + d.text().len() - length
                } else {
                    place.end
                };
                let edit = Edit::new(end..end, format!(" <{label}>"));
                let caret = if end <= pos {
                    d.caret + edit.text.len()
                } else {
                    d.caret
                };
                d.commit(vec![edit], Some(caret), false)?;
                d.leave_link();
            }
            Ok(())
        })
    }

    /// The path of the bibliography, as written in the document.
    pub fn bibliography(&self) -> Option<String> {
        references::bibliography(&LinkedNode::new(self.source.root())).map(|(path, _)| path)
    }

    /// Adds the bibliography at the end of the document.
    pub fn add_bibliography(&mut self, path: &str) -> Outcome {
        let path = path.replace('\\', "\\\\").replace('"', "\\\"");
        let text = self.text();
        // The space before the caret is about to be followed by something.
        let end = text.trim_end().len().max(self.caret).max(self.anchor);
        let lead = if end == 0 { "" } else { "\n\n" };
        let new = format!("{lead}#bibliography(\"{path}\")\n");
        let selection = (self.caret, self.anchor);
        let edit = Edit::new(end..text.len(), new);
        self.commit(vec![edit], Some(selection.0), false)?;
        (self.caret, self.anchor) = selection;
        Ok(())
    }

    /// Cites an entry of the bibliography.
    pub fn insert_citation(&mut self, key: &str) -> Outcome {
        let code = references::label_code(key);
        let pos = self.selection().map_or(self.caret, |s| s.end);
        // Typst does not know which one is meant if a place has the same name.
        let place = self.text().contains(&code);
        let short = self.short_reference(&code, pos).filter(|_| !place);
        self.insert_inline(&short.unwrap_or_else(|| format!("#cite({code})")))
    }

    /// Adds a line that imports a package, after the ones that are already there.
    pub fn add_import(&mut self, line: &str) -> Outcome {
        if self.text().lines().any(|known| known.trim() == line) {
            return Ok(());
        }
        let root = LinkedNode::new(self.source.root());
        let mut last = None;
        for node in root.children() {
            match node.kind() {
                SyntaxKind::ModuleImport => last = Some(node.range().end),
                SyntaxKind::Hash | SyntaxKind::Semicolon => {}
                kind if kind.is_trivia() => {}
                _ => break,
            }
        }
        // The rest of the line stays with the import before.
        let at = last.map(|end| {
            let rest = &self.text()[end..];
            end + rest.find('\n').unwrap_or(rest.len())
        });
        let edit = match at {
            Some(at) => Edit::new(at..at, format!("\n{line}")),
            None if self.text().starts_with("#") => Edit::new(0..0, format!("{line}\n")),
            None => Edit::new(0..0, format!("{line}\n\n")),
        };
        self.commit(vec![edit], None, false)
    }

    /// Adds a formula, in the line or on its own, and returns where it is.
    pub fn insert_formula(&mut self, alone: bool) -> Result<Range<usize>, Refusal> {
        if alone {
            let code = "$ x $";
            self.insert_block(code)?;
            // The caret is after it, more or less near.
            let head = &self.text()[..self.caret];
            let start = head.rfind(code).ok_or(Refusal::Code)?;
            Ok(start..start + code.len())
        } else {
            let code = "$x$";
            self.insert_inline(code)?;
            Ok(self.caret - code.len()..self.caret)
        }
    }

    // ---------------------------------------------------------------- links

    /// The link at the caret.
    pub fn link(&self) -> Option<Link> {
        let root = LinkedNode::new(self.source.root());
        let pos = self.caret;
        for leaf in [before(&root, pos), after(&root, pos)]
            .into_iter()
            .flatten()
        {
            if leaf.kind() == SyntaxKind::Link && !leaf.range().is_empty() {
                let address = leaf.leaf_text().to_string();
                return Some(Link {
                    address: Some(address),
                    range: leaf.range(),
                    target: leaf.range(),
                    content: None,
                });
            }
            let mut node = Some(leaf);
            while let Some(call) = node {
                node = call.parent().cloned();
                if call.kind() == SyntaxKind::FuncCall
                    && call_name(&call).as_deref() == Some("link")
                    && let Some(w) = wrapper(&call)
                    && w.outer.start < pos
                    && let Some(args) = call.children().next_back()
                    && let Some(target) = args
                        .children()
                        .find(|c| !c.kind().is_trivia() && c.kind() != SyntaxKind::LeftParen)
                {
                    return Some(Link {
                        address: target.cast::<ast::Str>().map(|s| s.get().to_string()),
                        range: w.outer,
                        target: target.range(),
                        content: Some(w.inner),
                    });
                }
            }
        }
        None
    }

    /// Makes a link of the selection, changes the address of the link at the caret,
    /// or adds a new link that shows `text`, also in place of the selection.
    pub fn set_link(&mut self, address: &str, text: &str) -> Outcome {
        let address = complete_address(address);
        if address.is_empty() {
            return Err(Refusal::Nothing);
        }
        // Not next to a table.
        if self.selection().is_none() && self.is_after_block_or_rule() {
            return self.as_one_step(|d| {
                d.start_paragraph()?;
                d.set_link(&address, text)
            });
        }
        let target = format!("\"{}\"", address.replace('\\', "\\\\").replace('"', "\\\""));
        // Other words in place of the selected ones; the same ones keep their format.
        let other = self.link().is_none()
            && self.selection().is_some()
            && !text.trim().is_empty()
            && self.copy().is_some_and(|c| c.plain != text);
        if other {
            return self.as_one_step(|d| {
                d.delete_selection()?;
                d.set_link(&address, text)
            });
        }
        if let Some(link) = self.link() {
            let edit = if link.content.is_some() {
                Edit::new(link.target, target)
            } else if address.starts_with("http") && !address.contains([' ', '[', ']', '(', ')']) {
                Edit::new(link.target, address)
            } else {
                let shown = escape_all(&self.text()[link.range.clone()]);
                Edit::new(link.range, format!("#link({target})[{shown}]"))
            };
            return self.commit_blocks(vec![edit]);
        }
        let root = LinkedNode::new(self.source.root());
        if in_code(&root, self.caret) || in_code(&root, self.anchor) {
            return Err(Refusal::Code);
        }
        if let Some(range) = self.selection() {
            let slice = &self.text()[range.clone()];
            let start = range.start + slice.len() - slice.trim_start().len();
            let end = range.end - (slice.len() - slice.trim_end().len());
            if start >= end || text_leaves(&root, &range).is_empty() {
                return Err(Refusal::Nothing);
            }
            if self.text()[start..end].contains("\n\n") {
                return Err(Refusal::Code);
            }
            // Partly in a format, or in more items or cells: a link in each of them.
            let place = |pos: usize| {
                after(&root, pos)
                    .and_then(|l| ancestor(&l, |k| k == SyntaxKind::Markup))
                    .map(|m| m.range())
            };
            if place(start) != place(end - 1) {
                // Of one link, if the formats that end in it can be divided.
                let whole = self.as_one_step(|d| {
                    let range = d.part_formats(start..end)?;
                    let root = LinkedNode::new(d.source.root());
                    let around = |pos| content_around(&root, &(pos..pos)).range();
                    if around(range.start) != around(range.end) {
                        return Err(Refusal::Code);
                    }
                    let edits = vec![
                        Edit::new(range.start..range.start, format!("#link({target})[")),
                        Edit::new(range.end..range.end, close_call(d.text(), range.end)),
                    ];
                    d.commit(edits, None, false)
                });
                if whole.is_ok() {
                    return whole;
                }
                let root = LinkedNode::new(self.source.root());
                let wrap = Wrapping {
                    style: None,
                    open: format!("#link({target})["),
                    look: Vec::new(),
                };
                let mut edits = Vec::new();
                wrap_runs(self.text(), &root, &wrap, &(start..end), &mut edits);
                edits.sort_by_key(|e| (e.range.start, e.range.end));
                return self.commit(edits, None, false);
            }
            let edits = vec![
                Edit::new(start..start, format!("#link({target})[")),
                Edit::new(end..end, close_call(self.text(), end)),
            ];
            return self.commit(edits, None, false);
        }
        let shown = escape_all(if text.trim().is_empty() {
            &address
        } else {
            text
        });
        let pos = self.caret;
        let end = close_call(self.text(), pos);
        let new = format!("#link({target})[{shown}{end}");
        let after = pos + new.len();
        self.commit(vec![Edit::new(pos..pos, new.clone())], Some(after), false)?;
        // Outside of the link: what is typed next is not part of it.
        let after = whole(&LinkedNode::new(self.source.root()), self.end_of(&new, pos));
        self.stay_at(after);
        Ok(())
    }

    /// Divides the formats that are only in part in a range, which stays selected: what is
    /// in it can then go in one place.
    fn part_formats(&mut self, range: Range<usize>) -> Result<Range<usize>, Refusal> {
        let root = LinkedNode::new(self.source.root());
        let text = self.text();
        let mut edits = Vec::new();
        for (edge, other) in [(range.start, range.end), (range.end, range.start)] {
            let (mut close, mut open) = (String::new(), String::new());
            for w in wrappers_at(&root, edge) {
                let across = w.inner.start < edge && edge < w.inner.end;
                if !across || w.outer.contains(&other) || !self.is_format(&w) {
                    continue;
                }
                close.push_str(&text[w.inner.end..w.outer.end]);
                open.insert_str(0, &text[w.outer.start..w.inner.start]);
            }
            if !close.is_empty() {
                // The part outside keeps its sign outside of the range.
                let kept = if edge == range.start { close.len() } else { 0 };
                edits.push((
                    Edit::new(edge..edge, close.clone() + &open),
                    kept,
                    close.len(),
                ));
            }
        }
        if edits.is_empty() {
            return Err(Refusal::Nothing);
        }
        let first = edits.iter().find(|(e, ..)| e.range.start == range.start);
        let grown = first.map_or(0, |(e, ..)| e.text.len());
        let start = range.start + first.map_or(0, |(_, kept, _)| *kept);
        let last = edits.iter().find(|(e, ..)| e.range.start == range.end);
        let end = range.end + grown + last.map_or(0, |(_, _, close)| *close);
        let edits = edits.into_iter().map(|(edit, ..)| edit).collect();
        self.commit_at(edits, Some((end, start)), false)?;
        (self.caret, self.anchor) = (end, start);
        Ok(start..end)
    }

    /// Whether there is a link at the caret or in the selection.
    pub fn has_link(&self) -> bool {
        self.link().is_some() || !self.selected_links().is_empty()
    }

    fn selected_links(&self) -> Vec<Wrapper> {
        let root = LinkedNode::new(self.source.root());
        let mut found = Vec::new();
        for range in self.selected_ranges() {
            let mut stack = vec![root.clone()];
            while let Some(node) = stack.pop() {
                if node.range().end <= range.start || range.end <= node.offset() {
                    continue;
                }
                if call_name_is(&node, "link") {
                    found.extend(wrapper(&node));
                }
                stack.extend(node.children());
            }
        }
        found
    }

    /// Leaves the text of the link at the caret, without the link.
    pub fn remove_link(&mut self) -> Outcome {
        let selected = self.selected_links();
        if !selected.is_empty() {
            let edits = selected.into_iter().flat_map(|w| {
                let (open, close) = (w.outer.start..w.inner.start, w.inner.end..w.outer.end);
                [Edit::new(open, ""), Edit::new(close, "")]
            });
            let mut edits: Vec<_> = edits.collect();
            edits.sort_by_key(|e| (e.range.start, e.range.end));
            return self.commit_blocks(edits);
        }
        let link = self.link().ok_or(Refusal::Nothing)?;
        let edits = match link.content {
            Some(content) => vec![
                Edit::new(link.range.start..content.start, ""),
                Edit::new(content.end..link.range.end, ""),
            ],
            None => {
                let colon = self.text()[link.range.clone()].find("://");
                let colon = link.range.start + colon.ok_or(Refusal::Nothing)?;
                vec![Edit::new(colon..colon + 3, "\\:\\/\\/")]
            }
        };
        self.commit_blocks(edits)
    }

    // ----------------------------------------------------------------- code

    /// The smallest piece of code around `pos`, with the `#` before it.
    pub fn code_at(&self, pos: usize) -> Option<Range<usize>> {
        let root = LinkedNode::new(self.source.root());
        [after(&root, pos), before(&root, pos)]
            .into_iter()
            .flatten()
            .filter_map(|leaf| code_around(&leaf))
            .find(|code| code.start <= pos && pos <= code.end)
            .or_else(|| self.code_outside(&(pos..pos)))
    }

    /// The code that contains the given range and more.
    pub fn code_outside(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let root = LinkedNode::new(self.source.root());
        let mut node = after(&root, range.start).or_else(|| before(&root, range.start))?;
        loop {
            // Going out one content block at a time.
            node = node.parent()?.clone();
            if node.kind() == SyntaxKind::ContentBlock
                && let Some(code) = code_around(&node)
                && code.start < range.start
                && range.end < code.end
            {
                return Some(code);
            }
        }
    }

    /// Writes code in place of a piece of the document, as it is. Returns the new
    /// range, or what is wrong with it.
    pub fn replace_code(
        &mut self,
        range: &Range<usize>,
        new: &str,
    ) -> Result<Range<usize>, String> {
        // Code that is not there any more.
        if self.text().get(range.clone()).is_none() {
            return Err(String::new());
        }
        let mut candidate = self.source.clone();
        candidate.edit(range.clone(), new);
        let (errors, _) = candidate.root().errors_and_warnings();
        if errors.len() > error_count(self.source.root()) {
            // The new ones cannot be told from the old: usually there are none.
            let error = errors.first().map(|e| e.message.to_string());
            return Err(error.unwrap_or_default());
        }
        let edit = Edit::new(range.clone(), new);
        let place = |pos: usize| {
            if range.contains(&pos) {
                range.start
            } else {
                shift(pos, std::slice::from_ref(&edit))
            }
        };
        let caret = place(self.caret);
        self.commit(vec![edit], Some(caret), false)
            .map_err(|_| String::new())?;
        Ok(range.start..range.start + new.len())
    }

    // ------------------------------------------------------ find and replace

    /// The places where the text looked for is.
    pub fn find(&self, query: &Query) -> Vec<Range<usize>> {
        search::find(&LinkedNode::new(self.source.root()), query)
    }

    /// Selects a range found by [`Document::find`].
    pub fn select(&mut self, range: &Range<usize>) {
        self.set_caret(range.start, false);
        self.anchor = self.canonical(range.start);
        self.caret = range.end;
        if self.raw().is_some() {
            // Not from before the backtick.
            self.anchor = range.start;
        }
    }

    /// Selects the next match after the selection, or the previous one, starting again
    /// from the other end of the document if needed. Returns its position and how many
    /// there are.
    pub fn find_next(&mut self, query: &Query, back: bool) -> Option<(usize, usize)> {
        let found = self.find(query);
        let start = self.caret.min(self.anchor);
        let current = self.current_match(&found);
        let index = match (back, current) {
            (false, Some(i)) => i + 1,
            (true, Some(i)) => i.checked_sub(1).unwrap_or(found.len()),
            (false, None) => found.partition_point(|r| r.start < start),
            (true, None) => found
                .partition_point(|r| r.start < start)
                .checked_sub(1)
                .unwrap_or(found.len()),
        };
        let index = match found.len().checked_sub(1)? {
            last if index > last && back => last,
            last if index > last => 0,
            _ => index,
        };
        self.select(&found[index]);
        Some((index, found.len()))
    }

    /// Which match is selected.
    pub fn current_match(&self, found: &[Range<usize>]) -> Option<usize> {
        let selection = self.selection()?;
        found.iter().position(|r| {
            r.end == selection.end && [r.start, self.canonical(r.start)].contains(&selection.start)
        })
    }

    /// Replaces the selected match; if none is selected it does nothing.
    pub fn replace(&mut self, query: &Query, new: &str) -> Outcome {
        let found = self.find(query);
        let index = self.current_match(&found).ok_or(Refusal::Nothing)?;
        self.as_one_step(|d| d.replace_range(&found[index], new))
    }

    /// Replaces every match in one step and returns how many were replaced: those the
    /// document would not survive are left as they are.
    pub fn replace_all(&mut self, query: &Query, new: &str) -> Result<usize, Refusal> {
        let mut found = self.find(query);
        let mut done = 0;
        self.as_one_step(|d| {
            done += d.replace_words(&mut found, new);
            // From the last, so that the others stay where they are.
            for range in found.iter().rev() {
                done += usize::from(d.replace_range(range, new).is_ok());
            }
            if done == 0 {
                Err(Refusal::Nothing)
            } else {
                Ok(())
            }
        })?;
        Ok(done)
    }

    /// Replaces in one go the words that are only text and stay such, leaving in `found`
    /// the others, where they are now: one by one, hundreds of them in a long document
    /// take minutes. Returns how many were replaced.
    fn replace_words(&mut self, found: &mut Vec<Range<usize>>, new: &str) -> usize {
        // The languages without spaces have other rules for the signs next to words.
        let is_letter = |c: char| c.is_alphanumeric() && c < '\u{2e80}';
        let is_plain = |words: &str| {
            words.starts_with(is_letter)
                && words.ends_with(is_letter)
                && words.chars().all(|c| is_letter(c) || c == ' ')
                && !words.contains("  ")
        };
        if !is_plain(new) || found.len() < 2 {
            return 0;
        }
        let root = LinkedNode::new(self.source.root());
        let mut leaves = Vec::new();
        text_places(&root, &mut leaves);
        let old = self.text();
        let is_word = |range: &Range<usize>| {
            let next = leaves.partition_point(|leaf| leaf.end <= range.start);
            leaves.get(next).is_some_and(|leaf| {
                leaf.start <= range.start && range.end <= leaf.end && is_plain(&old[range.clone()])
            })
        };
        let words: Vec<bool> = found.iter().map(is_word).collect();
        let mut text = String::with_capacity(old.len());
        let mut rest = Vec::new();
        let (mut done, mut caret) = (0, None);
        for (range, is_word) in found.iter().zip(&words) {
            text.push_str(&old[done..range.start]);
            let start = text.len();
            text.push_str(if *is_word { new } else { &old[range.clone()] });
            if *is_word {
                caret.get_or_insert(text.len());
            } else {
                rest.push(start..text.len());
            }
            done = range.end;
        }
        text.push_str(&old[done..]);
        let Some(caret) = caret else {
            return 0;
        };
        let mut candidate = self.source.clone();
        candidate.replace(&text);
        let same = |a: &LinkedNode, b: &LinkedNode| same_kinds(a.get(), b.get());
        if !same(&root, &LinkedNode::new(candidate.root())) {
            return 0;
        }
        let (old, selection) = (old.to_owned(), (self.caret, self.anchor));
        self.source = candidate;
        (self.caret, self.anchor) = (caret, caret);
        self.keep(&old, selection, false);
        *found = rest;
        words.iter().filter(|w| **w).count()
    }

    /// What is seen of a piece of text.
    pub fn plain(&self, range: &Range<usize>) -> String {
        let mut glyphs = Vec::new();
        search::collect(&LinkedNode::new(self.source.root()), true, &mut glyphs);
        glyphs
            .into_iter()
            .flatten()
            .filter(|(_, place)| range.start <= place.start && place.end <= range.end)
            .map(|(c, _)| c)
            .collect()
    }

    /// The words that are wrong for a dictionary.
    pub fn misspelled(&self, speller: &Speller) -> Vec<Range<usize>> {
        spelling::wrong_words(&LinkedNode::new(self.source.root()), speller)
    }

    /// Writes another word in place of one found by [`Document::misspelled`].
    pub fn correct(&mut self, range: &Range<usize>, word: &str) -> Outcome {
        self.as_one_step(|d| d.replace_range(range, word))
    }

    /// The code without the labels that the document already has: a copy of a table is
    /// another table, and references go on pointing to the first.
    fn without_known_labels(&self, code: &str) -> String {
        let known = labels(&LinkedNode::new(self.source.root()));
        let known: Vec<_> = known.into_iter().map(|r| &self.text()[r]).collect();
        let source = Source::detached(code);
        let mut code = code.to_owned();
        for label in labels(&LinkedNode::new(source.root())).into_iter().rev() {
            if known.contains(&&source.text()[label.clone()]) {
                let start = code[..label.start].trim_end_matches(' ').len();
                code.replace_range(start..label.end, "");
            }
        }
        code
    }

    /// Writes `new` in place of a visible text, with the format of its first letter.
    fn replace_range(&mut self, range: &Range<usize>, new: &str) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        if raw::raw_around(&root, range.start).is_some_and(|raw| range.end <= raw.inner.end) {
            (self.anchor, self.caret) = (range.start, range.end);
            let result = match new.is_empty() {
                true => self.raw_delete(false),
                false => self.raw_insert(new, false),
            };
            return result.unwrap_or(Err(Refusal::Code));
        }
        let leaves = text_leaves(&root, range);
        let first = leaves.first().ok_or(Refusal::Nothing)?;
        let written = range.start..range.end.min(first.end);
        let old = self.text()[written.clone()].to_owned();
        self.as_one_step(|d| {
            if written.end < range.end || new.is_empty() {
                // The rest first: it comes later in the text.
                let rest = if new.is_empty() {
                    range.start
                } else {
                    written.end
                };
                (d.anchor, d.caret) = (rest, range.end);
                d.delete_selection()?;
            }
            if new.is_empty() {
                return Ok(());
            }
            // The signs of the format before the word can have become longer.
            let written = if d.text().get(written.clone()) == Some(&*old) {
                written
            } else {
                let start = d.text()[..d.caret].rfind(&old).ok_or(Refusal::Code)?;
                start..start + old.len()
            };
            let root = LinkedNode::new(d.source.root());
            let left = before(&root, written.start);
            let mut out = String::new();
            for ch in new.chars().filter(|c| !c.is_control()) {
                if out.is_empty() {
                    out.push_str(&d.escaped(ch, written.start, left.as_ref()));
                } else {
                    let head = &d.text()[..written.start];
                    let line = &head[head.rfind(['\n', '[']).map_or(0, |i| i + 1)..];
                    out.push_str(&escape(ch, &format!("{line}{out}"), false, false));
                }
            }
            let caret = written.start + out.len();
            d.commit(vec![Edit::new(written, out)], Some(caret), false)
        })
    }

    // ---------------------------------------------------- document settings

    /// The settings of the whole document.
    pub fn settings(&self) -> Settings {
        settings::read(&LinkedNode::new(self.source.root()))
    }

    /// Changes a setting of the whole document.
    pub fn change_setting(&mut self, setting: &Setting) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let edits = settings::change(&root, setting)
            .into_iter()
            .filter(|(range, new)| self.text()[range.clone()] != *new)
            .map(|(range, new)| Edit::new(range, new))
            .collect();
        self.commit_blocks(edits)
    }

    /// Starts a group of changes that will be undone together.
    pub fn start_group(&mut self) -> Group {
        if let Some(last) = self.undo.last_mut() {
            last.typing = false;
        }
        let depth = self.undo.len();
        Group {
            source: self.source.clone(),
            selection: (self.caret, self.anchor),
            depth,
            lowest: std::mem::replace(&mut self.lowest, depth),
        }
    }

    /// Ends the group: everything done since its start becomes one step.
    pub fn end_group(&mut self, group: Group) {
        // Undoing went back before its start: what was there then is not what the changes
        // of now were made on, and they stay as they are.
        let went_back = self.lowest < group.depth;
        self.lowest = self.lowest.min(group.lowest);
        if went_back || self.undo.len() <= group.depth {
            return;
        }
        let saved_now = !self.is_modified();
        self.undo.truncate(group.depth);
        if self.saved.is_some_and(|saved| saved > group.depth) {
            self.saved = None;
        }
        self.join_group(group);
        if saved_now {
            self.saved = Some(self.undo.len());
        }
    }

    fn join_group(&mut self, group: Group) {
        let (start, before, after) = difference(group.source.text(), self.source.text());
        if before == after {
            return;
        }
        let change = Change {
            start,
            old: before.to_owned(),
            new: after.to_owned(),
            before: group.selection,
            after: (self.caret, self.anchor),
            typing: false,
        };
        self.undo.push(change);
    }

    // ------------------------------------------------------ paragraph styles

    /// The title level at the caret: 0 is normal text.
    pub fn heading_level(&self) -> usize {
        let root = LinkedNode::new(self.source.root());
        let markup = self.enclosing_markup(&root);
        let pos = self.selection().map_or(self.caret, |s| s.start);
        let found = blocks(self.text(), &markup, &(pos..pos));
        inside_of(self.text(), &root, found, &(pos..pos))
            .first()
            .map_or(0, |b| b.level)
    }

    /// The same, or none if the selected paragraphs have more than one.
    pub fn shared_level(&self) -> Option<usize> {
        let Some(range) = self.selection() else {
            return Some(self.heading_level());
        };
        let root = LinkedNode::new(self.source.root());
        let found = blocks(self.text(), &self.enclosing_markup(&root), &range);
        let mut levels: Vec<_> = inside_of(self.text(), &root, found, &range)
            .iter()
            .filter(|b| !is_spacing(&root, b))
            .map(|b| b.level)
            .collect();
        levels.dedup();
        match levels[..] {
            [] => Some(self.heading_level()),
            [level] => Some(level),
            _ => None,
        }
    }

    /// Turns the selected paragraphs into titles of a level, or into normal text (0).
    pub fn set_heading(&mut self, level: usize) -> Outcome {
        if self.in_header() {
            return Err(Refusal::Code);
        }
        let done = |d: &Self| d.heading_level() == level;
        if let Some(outcome) = self.on_cells(done, |d| d.apply_heading(level)) {
            return outcome;
        }
        self.on_paragraphs(|d| d.apply_heading(level))
    }

    fn apply_heading(&mut self, level: usize) -> Outcome {
        if level == 0 {
            return self.heading(level);
        }
        self.without_justified(false, |d| d.heading(level))
    }

    /// Titles, lists and quotes cannot be in a paragraph with justified lines: its command
    /// goes away before, and comes back inside of them if `kept`.
    fn without_justified(
        &mut self,
        kept: bool,
        command: impl FnOnce(&mut Self) -> Outcome,
    ) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let range = self.selection().unwrap_or(self.caret..self.caret);
        if justified_in(&root, &range).is_empty() {
            return command(self);
        }
        let alignment = self.alignment();
        let head = alignment
            .head(self.document_alignment())
            .filter(|head| kept && head.starts_with("#par"));
        self.as_one_step(|d| {
            d.unjustify()?;
            command(d)?;
            // An empty item stays without.
            match head.map(|head| d.justify(&head)) {
                Some(Err(Refusal::Title)) | None => Ok(()),
                Some(other) => other,
            }
        })
    }

    fn heading(&mut self, level: usize) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        if in_code(&root, self.caret) {
            return Err(Refusal::Code);
        }
        let markup = self.enclosing_markup(&root);
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let text = self.text();
        let sign = "=".repeat(level);
        let found = blocks(text, &markup, &range);
        if found.is_empty() {
            // An empty paragraph.
            if level == 0 {
                return Err(Refusal::Nothing);
            }
            let line = text[..self.caret].rfind('\n').map_or(0, |i| i + 1);
            if !text[line..self.caret].trim().is_empty() && !text[..self.caret].ends_with('[') {
                return Err(Refusal::Code);
            }
            let caret = self.caret + level + 1;
            let edit = Edit::new(self.caret..self.caret, format!("{sign} "));
            return self.commit(vec![edit], Some(caret), false);
        }
        let mut edits = Vec::new();
        let mut nested = false;
        let mut contents = false;
        let mut late = Vec::new();
        // The paragraphs in the command of an alignment, of columns and so on, not the
        // command.
        let found = inside_of(text, &root, found, &range);
        for block in &found {
            // A table or a figure is not a title, and a table of contents that is one
            // would list itself, without end.
            let range = block.start..block.end;
            let is_block = after(&root, block.start + 1).is_some_and(|l| {
                ancestor_call(&l, block.start + 1).is_some_and(|c| is_block_call(&c))
            });
            if level > 0
                && (is_block || is_spacing(&root, block) || has_call(&root, &range, "outline"))
            {
                contents = true;
                continue;
            }
            if block.level == level {
                continue;
            }
            // A hard space left at the end of a written line is of no use.
            let mut tail = block.end;
            while let Some(space) = before(&root, tail)
                .filter(|l| is_line_mark(l) || (l.kind() == SyntaxKind::Space && tail < block.end))
                .filter(|l| l.offset() > block.body && !text[..l.offset()].ends_with('\n'))
            {
                tail = space.offset();
            }
            if tail < block.end {
                late.push(Edit::new(tail..block.end, ""));
            }
            let prefix = if level == 0 {
                String::new()
            } else {
                format!("{sign} ")
            };
            if block.marked {
                let inner = after(&root, block.start)
                    .and_then(|l| ancestor(&l, |k| ListKind::of(k).is_some()))
                    .and_then(|item| ancestor(item.parent()?, |k| ListKind::of(k).is_some()));
                if block.level == 0
                    && (inner.is_some() || text[block.body..block.end].contains('\n'))
                {
                    nested = true;
                    continue;
                }
                // A line break is enough around a title, not around a paragraph; an item
                // that becomes a title gets more room.
                let apart = level == 0 || block.level == 0 && text[..block.start].ends_with('\n');
                let glued = |s: &str| {
                    s.ends_with('\n')
                        && !s.ends_with("\n\n")
                        && !s.trim().is_empty()
                        && !s.trim_end().ends_with('[')
                };
                let lead = if apart && glued(text[..block.start].trim_end_matches([' ', '\t'])) {
                    "\n"
                } else {
                    ""
                };
                edits.push(Edit::new(
                    block.start..block.body,
                    format!("{lead}{prefix}"),
                ));
                let tail = &text[block.end..];
                // The next one has its own line above.
                let next = block.end + tail.len() - tail.trim_start().len();
                if apart
                    && !found.iter().any(|b| b.marked && b.start == next)
                    && tail.starts_with('\n')
                    && !tail[1..].trim_start_matches([' ', '\t']).starts_with('\n')
                    && !tail.trim().is_empty()
                    && !tail.trim_start().starts_with(']')
                {
                    edits.push(Edit::new(block.end..block.end, "\n"));
                }
            } else {
                let lead = text[..block.start].trim_end_matches([' ', '\t']);
                if !(lead.is_empty() || lead.ends_with(['\n', '['])) {
                    return Err(Refusal::Code);
                }
                edits.push(Edit::new(block.start..block.start, prefix));
                // A title is a single line.
                let markup = markup_around(&root, block.start);
                one_line(text, &markup, &(block.start..block.end), &mut edits);
            }
        }
        if !late.is_empty() && !edits.is_empty() {
            edits.append(&mut late);
            edits.sort_by_key(|e| (e.range.start, e.range.end));
        }
        if edits.is_empty() {
            return Err(if nested {
                Refusal::List
            } else if contents {
                Refusal::Code
            } else {
                Refusal::Nothing
            });
        }
        self.commit_blocks(edits)
    }

    // ---------------------------------------------------------------- lists

    /// The kind of list the caret is in.
    pub fn list_kind(&self) -> Option<ListKind> {
        let root = LinkedNode::new(self.source.root());
        // Of what is selected, not of the line where the selection stops.
        let pos = self.selection().map_or(self.caret, |s| s.start);
        ListKind::of(self.item_at(&root, pos)?.kind())
    }

    /// The same, or none if only some of the selected paragraphs are in such a list.
    pub fn shared_list(&self) -> Option<ListKind> {
        let Some(range) = self.selection().filter(|_| self.area().is_none()) else {
            return self.list_kind();
        };
        let root = LinkedNode::new(self.source.root());
        let mut found = Vec::new();
        let markup = self.enclosing_markup(&root);
        units(self.text(), &markup, &range, false, &mut found);
        match found.split_first() {
            Some((first, others)) if others.iter().all(|u| u.kind == first.kind) => first.kind,
            Some(_) => None,
            None => self.list_kind(),
        }
    }

    /// The innermost list item around `pos`.
    fn item_at<'a>(&self, root: &LinkedNode<'a>, pos: usize) -> Option<LinkedNode<'a>> {
        let left = before_blank(root, pos);
        let marker = left.as_ref().and_then(|l| marker_before(root, l));
        [marker, left, after(root, pos)]
            .into_iter()
            .flatten()
            .find_map(|leaf| block_around(&leaf, |k| ListKind::of(k).is_some()))
    }

    /// Turns the selected paragraphs into a list, changes its kind or, if they already
    /// are such a list, turns them back into paragraphs.
    pub fn toggle_list(&mut self, kind: ListKind) -> Outcome {
        let done = |d: &Self| d.list_kind() == Some(kind);
        if let Some(outcome) = self.on_cells(done, |d| d.apply_list(kind)) {
            return outcome;
        }
        self.on_paragraphs(|d| d.apply_list(kind))
    }

    fn apply_list(&mut self, kind: ListKind) -> Outcome {
        self.without_justified(true, |d| d.list(kind))
    }

    fn list(&mut self, kind: ListKind) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        if in_code(&root, self.caret) {
            return Err(Refusal::Code);
        }
        let markup = self.enclosing_markup(&root);
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let text = self.text();
        let mut found = Vec::new();
        units(text, &markup, &range, false, &mut found);
        let some = !found.is_empty();
        found.retain(|u| {
            let block = Block {
                start: u.start,
                body: u.body,
                end: u.end,
                level: 0,
                marked: u.kind.is_some(),
            };
            let table = || {
                after(&root, u.start + 1)
                    .and_then(|l| ancestor_call(&l, u.start + 1))
                    .is_some_and(|c| is_block_call(&c))
            };
            !(self.stands_alone(&root, &block)
                || u.kind.is_none() && (table() || is_spacing(&root, &block)))
        });
        if found.is_empty() && some {
            return Err(Refusal::Code);
        }
        if found.is_empty() {
            let line = text[..self.caret].rfind('\n').map_or(0, |i| i + 1);
            if !text[line..self.caret].trim().is_empty() && !text[..self.caret].ends_with('[') {
                return Err(Refusal::Code);
            }
            let edit = Edit::new(self.caret..self.caret, format!("{} ", kind.sign()));
            return self.commit(vec![edit], Some(self.caret + 2), false);
        }
        let mut edits = Vec::new();
        if found.iter().all(|u| u.kind == Some(kind)) {
            for (i, unit) in found.iter().enumerate() {
                let line = text[..unit.start].rfind('\n').map_or(0, |i| i + 1);
                // Right after the bracket of a cell or of a command there is no line.
                let line = match text[line..unit.start].trim().is_empty() {
                    true => line,
                    false => unit.start,
                };
                let head = &text[..line];
                let lone = head.trim().is_empty()
                    || head.ends_with("\n\n")
                    || head.trim_end().ends_with('[')
                    || i > 0 && found[i - 1].end + 1 >= line;
                let lead = if lone { "" } else { "\n" };
                edits.push(Edit::new(line..unit.body, lead));
                let tail = text[unit.end..].strip_prefix('\n');
                if tail.is_some_and(|t| {
                    let next = t.trim_start_matches([' ', '\t']);
                    !next.is_empty() && !next.starts_with(['\n', ']'])
                }) {
                    edits.push(Edit::new(unit.end..unit.end, "\n"));
                }
            }
        } else {
            for (i, unit) in found.iter().enumerate() {
                if unit.kind == Some(kind) {
                    continue;
                }
                if unit.kind.is_none() {
                    let lead = text[..unit.start].trim_end_matches([' ', '\t']);
                    if !(lead.is_empty() || lead.ends_with(['\n', '['])) {
                        return Err(Refusal::Code);
                    }
                }
                let markup = markup_around(&root, unit.start);
                if i == 0
                    && let Some(gap) = gap_in_list(text, &markup, unit.start, kind, false)
                {
                    edits.push(Edit::new(gap, "\n"));
                }
                // Items one after the other, without the space of paragraphs.
                if let Some(previous) = i.checked_sub(1).map(|i| &found[i])
                    && let gap = &text[previous.end..unit.start]
                    && gap.trim().is_empty()
                    && gap.matches('\n').count() > 1
                {
                    // The spaces in front of the item stay.
                    let line = gap.trim_end_matches([' ', '\t']).len();
                    edits.push(Edit::new(previous.end..previous.end + line, "\n"));
                }
                edits.push(Edit::new(
                    unit.start..unit.body,
                    format!("{} ", kind.sign()),
                ));
                if unit.kind.is_none() {
                    let markup = markup_around(&root, unit.body);
                    one_line(text, &markup, &(unit.body..unit.end), &mut edits);
                }
                if i + 1 == found.len()
                    && let Some(gap) = gap_in_list(text, &markup, unit.end, kind, true)
                {
                    edits.push(Edit::new(gap, "\n"));
                }
            }
        }
        self.commit_blocks(edits)
    }

    /// Moves the selected items one level deeper or, with `deeper` false, back.
    pub fn change_level(&mut self, deeper: bool) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let text = self.text();
        let first = self.item_at(&root, range.start).ok_or(Refusal::Nothing)?;
        let column = |at: usize| at - text[..at].rfind('\n').map_or(0, |i| i + 1);
        // The items next to the first one that are selected too; what they contain
        // moves along.
        let siblings: Vec<_> = first
            .parent()
            .ok_or(Refusal::Nothing)?
            .children()
            .filter(|c| ListKind::of(c.kind()).is_some())
            .filter(|c| {
                c.offset() >= first.offset() && c.offset() < range.end.max(first.offset() + 1)
            })
            .collect();
        let from = column(first.offset());
        // The items it goes with: it takes their sign.
        let model;
        let to = if deeper {
            let previous = first.prev_sibling().ok_or(Refusal::Nothing)?;
            ListKind::of(previous.kind()).ok_or(Refusal::Nothing)?;
            let marker = previous.children().next().map_or(1, |m| m.len());
            model = body(&previous)
                .and_then(|b| b.children().rfind(|c| ListKind::of(c.kind()).is_some()));
            column(previous.offset()) + marker + 1
        } else {
            let mut parent = first.parent().cloned();
            loop {
                let node = parent.ok_or(Refusal::Nothing)?;
                if node.kind() == SyntaxKind::ContentBlock {
                    return Err(Refusal::Nothing);
                }
                if ListKind::of(node.kind()).is_some() {
                    let place = column(node.offset());
                    model = Some(node);
                    break place;
                }
                parent = node.parent().cloned();
            }
        };
        let sign = |item: &LinkedNode| item.children().next().map(|m| m.leaf_text().to_string());
        let mut model = model.as_ref().and_then(sign);
        let mut edits = Vec::new();
        for item in &siblings {
            let r = item.range();
            let start = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
            if !text[start..r.start].trim().is_empty() {
                return Err(Refusal::Code);
            }
            let mut line = start;
            for part in text[start..r.end].split_inclusive('\n') {
                let blank = part.trim().is_empty() && line != start;
                if deeper && to > from && !blank {
                    edits.push(Edit::new(line..line, " ".repeat(to - from)));
                } else if from > to && !blank {
                    let spaces = part.len() - part.trim_start_matches([' ', '\t']).len();
                    edits.push(Edit::new(line..line + spaces.min(from - to), ""));
                }
                if line == start
                    && let (Some(old), Some(new)) = (sign(item), model.as_mut())
                {
                    // Written numbers go on.
                    if let Some(Ok(n)) = new.strip_suffix('.').map(str::parse::<u64>) {
                        *new = format!("{}.", n + 1);
                    }
                    if old != *new {
                        edits.push(Edit::new(r.start..r.start + old.len(), new.clone()));
                    }
                }
                line += part.len();
            }
        }
        self.commit_blocks(edits)
    }

    /// Whether the item of the caret is inside another one, on a line of its own.
    fn is_inner_item(&self, root: &LinkedNode) -> bool {
        let Some(item) = self.item_at(root, self.caret) else {
            return false;
        };
        let line = self.text()[..item.offset()].rsplit('\n').next();
        let mut around = item.parent().cloned();
        while let Some(node) = around.filter(|n| n.kind() != SyntaxKind::ContentBlock) {
            if ListKind::of(node.kind()).is_some() {
                return line.is_some_and(|line| line.trim().is_empty());
            }
            around = node.parent().cloned();
        }
        false
    }

    /// Commits edits to whole blocks, keeping the selection on the same text.
    fn commit_blocks(&mut self, mut edits: Vec<Edit>) -> Outcome {
        edits.retain(|e| !(e.range.is_empty() && e.text.is_empty()));
        if edits.is_empty() {
            return Err(Refusal::Nothing);
        }
        // Blank lines added right after the caret do not push it.
        let place = |pos: usize| {
            let before = |e: &&Edit| !(e.range == (pos..pos) && e.text == "\n");
            shift(
                pos,
                &edits.iter().filter(before).cloned().collect::<Vec<_>>(),
            )
        };
        let ends = (place(self.caret), place(self.anchor));
        self.commit_at(edits, Some(ends), false)
    }

    /// Runs a command on each of the selected cells, if there are more than one. Those
    /// that are `done` are left as they are, unless all of them are.
    fn on_cells(
        &mut self,
        done: impl Fn(&Self) -> bool,
        operation: impl Fn(&mut Self) -> Outcome,
    ) -> Option<Outcome> {
        let range = self.selection()?;
        let (table, inside) = self.area()?;
        let root = LinkedNode::new(self.source.root());
        let (first, last) = self.selected_cells(&root)?;
        let written: Vec<_> = inside
            .iter()
            .filter_map(|i| table.cells[*i].content.as_ref())
            .map(|c| c.start + 1..c.end - 1)
            .filter(|c| !self.text()[c.clone()].trim().is_empty())
            .collect();
        let outcome = self.as_one_step(|d| {
            let select = |d: &mut Self, content: &Range<usize>| {
                let words = &d.text()[content.clone()];
                let start = content.start + words.len() - words.trim_start().len();
                let end = content.start + words.trim_end().len();
                d.set_caret(start, false);
                d.set_caret(end, true);
            };
            let mut ready = Vec::new();
            for content in &written {
                select(d, content);
                ready.push(done(d));
            }
            let all = ready.iter().all(|r| *r);
            let mut outcome = Err(Refusal::Nothing);
            // From the last: the places of the others stay the same.
            for (content, _) in written
                .iter()
                .zip(&ready)
                .rev()
                .filter(|(_, r)| all || !**r)
            {
                select(d, content);
                match operation(d) {
                    Ok(()) => outcome = Ok(()),
                    // A cell with only an image, for example.
                    Err(Refusal::Nothing | Refusal::Code) => {}
                    Err(refusal) => return Err(refusal),
                }
            }
            outcome?;
            let root = LinkedNode::new(d.source.root());
            let mut node = after(&root, table.range.start);
            while let Some(n) = node {
                if let Some(table) = tables::read(&n) {
                    let end = |i: usize| table.cells.get(i)?.content.clone();
                    if let (Some(first), Some(last)) = (end(first), end(last)) {
                        d.set_caret(first.start + 1, false);
                        d.set_caret(last.end - 1, true);
                    }
                    break;
                }
                node = n.parent().cloned();
            }
            Ok(())
        });
        if outcome.is_err() {
            (self.anchor, self.caret) = (range.start, range.end);
        }
        Some(outcome)
    }

    /// Runs a command on paragraphs after giving tables, figures and the like one of
    /// their own, if text was written right next to them.
    fn on_paragraphs(&mut self, operation: impl FnOnce(&mut Self) -> Outcome) -> Outcome {
        let edits = self.paragraphs_to_part();
        if edits.is_empty() {
            return operation(self);
        }
        self.as_one_step(|d| {
            let (caret, anchor) = (shift(d.caret, &edits), shift(d.anchor, &edits));
            d.commit_at(edits, Some((caret, anchor)), false)?;
            operation(d)
        })
    }

    fn paragraphs_to_part(&self) -> Vec<Edit> {
        let root = LinkedNode::new(self.source.root());
        let markup = self.enclosing_markup(&root);
        let range = self.selection().unwrap_or(self.caret..self.caret);
        let text = self.text();
        let mut edits: Vec<Edit> = Vec::new();
        for block in blocks(text, &markup, &range).iter().filter(|b| !b.marked) {
            let children = markup.children().filter(|c| is_block_call(c));
            for call in children.filter(|c| block.start < c.offset() && c.offset() < block.end) {
                let hash = call.offset() - 1;
                let mut end = call.range().end;
                // The label belongs to it.
                while let Some(next) = after(&root, end) {
                    let label = match next.kind() {
                        SyntaxKind::Space => after(&root, next.range().end),
                        _ => Some(next),
                    };
                    match label {
                        Some(l)
                            if matches!(l.kind(), SyntaxKind::Label | SyntaxKind::Semicolon) =>
                        {
                            end = l.range().end;
                        }
                        _ => break,
                    }
                }
                let left = block.start + text[block.start..hash].trim_end().len();
                if block.start < left && edits.last().is_none_or(|e| e.range.end <= left) {
                    edits.push(Edit::new(left..hash, "\n\n"));
                }
                if end < block.end {
                    let rest = &text[end..block.end];
                    let right = block.end - rest.trim_start().len();
                    if right < block.end {
                        edits.push(Edit::new(end..right, "\n\n"));
                    }
                }
            }
        }
        edits
    }

    /// The markup whose paragraphs contain the selection.
    fn enclosing_markup<'a>(&self, root: &LinkedNode<'a>) -> LinkedNode<'a> {
        content_around(root, &self.selection().unwrap_or(self.caret..self.caret))
    }

    // ------------------------------------------------------------ formatting

    /// Turns a style on or off for the selection, the word, or what comes next.
    pub fn toggle(&mut self, style: Style) -> Outcome {
        // Letters are above the line or below it, not both.
        let other = match style {
            Style::Superscript => Some(Style::Subscript),
            Style::Subscript => Some(Style::Superscript),
            _ => None,
        };
        let Some(other) = other.filter(|_| !self.has_style(style)) else {
            return self.toggle_style(style);
        };
        self.as_one_step(|d| {
            if d.area().is_some() || d.selection().is_none() {
                if d.has_style(other) {
                    d.toggle_style(other)?;
                }
            } else if let Some(range) = d.selection() {
                d.remove_style(other, range)?;
            }
            d.toggle_style(style)
        })
    }

    fn toggle_style(&mut self, style: Style) -> Outcome {
        if let Some(outcome) = self.on_cells(|d| d.has_style(style), |d| d.toggle_style(style)) {
            return outcome;
        }
        let root = LinkedNode::new(self.source.root());
        let pos = self.caret;
        let Some(range) = self.selection() else {
            let current = wrappers_at(&root, pos)
                .into_iter()
                .find(|w| w.style == Some(style));
            if let Some(w) = current {
                if w.inner.is_empty() {
                    let edit = Edit::new(w.outer.clone(), "");
                    return self.commit(vec![edit], Some(w.outer.start), false);
                }
                if pos == w.inner.end {
                    // Go on typing without the style: step outside of it.
                    self.caret = w.outer.end;
                    self.anchor = self.caret;
                    return Ok(());
                }
                if self.word_around().is_none() {
                    return self.part_style(style);
                }
            }
            // It was turned off here, and is wanted back.
            if let Some(left) = ending_at(&root, pos).filter(|w| w.style == Some(style))
                && let Some(right) = starting_at(&root, pos).filter(|w| w.style == Some(style))
            {
                let caret = left.inner.end;
                let edit = Edit::new(caret..right.inner.start, "");
                return self.commit(vec![edit], Some(caret), false);
            }
            // Right before words that have it, it is the same text.
            if let Some(right) =
                starting_at(&root, pos).filter(|w| w.style == Some(style) && !w.inner.is_empty())
            {
                (self.caret, self.anchor) = (right.inner.start, right.inner.start);
                return Ok(());
            }
            if let Some(word) = self.word_around() {
                return self.toggle_range(style, word);
            }
            if self.is_after_block_or_rule() {
                return self.as_one_step(|d| {
                    d.start_paragraph()?;
                    d.toggle(style)
                });
            }
            if in_code(&root, pos) {
                return Err(Refusal::Code);
            }
            let (open, close) = match style.mark() {
                Some(mark) => (mark.to_owned(), mark),
                None => (
                    format!("#{}[", style.function()),
                    close_call(self.text(), pos),
                ),
            };
            let caret = pos + open.len();
            let edit = Edit::new(pos..pos, open + close);
            return self.commit(vec![edit], Some(caret), false);
        };
        self.toggle_range(style, range)
    }

    /// Ends a style at the caret and starts it again right after, so that what is typed
    /// between the two is without it. The other formats go on.
    fn part_style(&mut self, style: Style) -> Outcome {
        self.end_formats(|w, _| w.style == Some(style), "")
    }

    /// The same for all the formats that `chosen` picks from their wrapper and the code
    /// that opens them; what is typed has the format that `begin` starts, if it is not empty.
    fn end_formats(&mut self, chosen: impl Fn(&Wrapper, &str) -> bool, begin: &str) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let pos = self.caret;
        if in_code(&root, pos) {
            return Err(Refusal::Code);
        }
        let text = self.text();
        let (mut close, mut open) = (String::new(), String::new());
        let (mut close_others, mut open_others) = (String::new(), String::new());
        let (mut end, mut found) = (pos, None);
        // At the start of the words that have them there is nothing to end: what is typed
        // goes before.
        let mut first = pos;
        while let Some(w) = opened_at(&root, first).filter(|w| !w.inner.is_empty()) {
            if !chosen(&w, &text[w.outer.start..w.inner.start]) {
                break;
            }
            first = w.outer.start;
        }
        if first < pos {
            (self.caret, self.anchor) = (first, first);
            if begin.is_empty() {
                return Ok(());
            }
            let edit = Edit::new(first..first, format!("{begin}]"));
            return self.commit(vec![edit], Some(first + begin.len()), false);
        }
        for w in wrappers_at(&root, pos) {
            let (before, after) = (w.outer.start..w.inner.start, w.inner.end..w.outer.end);
            // Nothing more to say after the caret: it is enough to go out.
            let last = w.inner.end == end;
            if last {
                end = w.outer.end;
            } else {
                close.push_str(&text[after.clone()]);
                open.insert_str(0, &text[before.clone()]);
            }
            if chosen(&w, &text[before.clone()]) {
                let start = end + close.len() + begin.len() + open_others.len();
                let ends = match begin.is_empty() {
                    true => "",
                    false if open.is_empty() => close_call(text, end),
                    false => "]",
                };
                let new = format!("{close}{begin}{open_others}{close_others}{ends}{open}");
                found = Some((end, start, new));
                continue;
            }
            close_others.push_str(&text[after]);
            open_others.insert_str(0, &text[before]);
        }
        let (end, start, new) = found.ok_or(Refusal::Nothing)?;
        if new.is_empty() {
            (self.caret, self.anchor) = (start, start);
            return Ok(());
        }
        self.commit(vec![Edit::new(end..end, new.clone())], Some(start), false)?;
        if self.text()[end..].starts_with(&new) {
            self.stay_at(start);
        }
        Ok(())
    }

    fn toggle_range(&mut self, style: Style, range: Range<usize>) -> Outcome {
        let range = with_whole_addresses(&LinkedNode::new(self.source.root()), range);
        let root = LinkedNode::new(self.source.root());
        let leaves = text_leaves(&root, &range);
        if leaves.is_empty() {
            return Err(Refusal::Code);
        }
        let on = leaves.iter().all(|r| {
            let middle = (r.start.max(range.start) + 1).min(r.end);
            styles_at(&root, middle).contains(&style)
        });
        if on {
            return self.as_one_step(|d| d.remove_style(style, range).map(drop));
        }
        let mut edits = Vec::new();
        wrap_runs(
            self.text(),
            &root,
            &Wrapping::style(style),
            &range,
            &mut edits,
        );
        if edits.is_empty() {
            return Err(Refusal::Nothing);
        }
        edits.sort_by_key(|e| (e.range.start, e.range.end));
        self.commit(edits, None, false)
    }

    /// Removes every character style from the selection, or from the word.
    pub fn clear_styles(&mut self) -> Outcome {
        if let Some(outcome) = self.on_cells(|_| false, Self::clear_styles) {
            return outcome;
        }
        let range = self.selection().or_else(|| self.word_around());
        if range.is_none() {
            // What is typed next is normal text.
            let before = self.caret;
            self.drop_unused_format();
            let looks = |w: &Wrapper, open: &str| w.style.is_some() || open.starts_with("#text(");
            return match self.end_formats(looks, "") {
                Err(Refusal::Nothing) if self.caret != before => Ok(()),
                other => other,
            };
        }
        let root = LinkedNode::new(self.source.root());
        let mut range = with_whole_addresses(&root, range.ok_or(Refusal::Nothing)?);
        let selected = self.selection().is_some();
        let before = self.text().to_owned();
        self.as_one_step(|d| {
            for style in Style::ALL {
                range = d.remove_style(style, range.clone())?;
            }
            range = d.remove_looks(range.clone(), &LOOKS)?;
            // What is around more than a paragraph stays, with another inside.
            let caret = d.caret.saturating_sub(range.start);
            let cleared = d.text().to_owned();
            (d.anchor, d.caret) = (range.start, range.end);
            for look in [Look::Font(None), Look::Size(None), Look::Color(None)] {
                let _ = d.set_look(&look);
            }
            if !selected {
                let start = match d.text() == cleared {
                    true => range.start,
                    false => d.anchor,
                };
                d.caret = d.canonical(start + caret);
                d.anchor = d.caret;
            }
            if d.text() == before {
                Err(Refusal::Nothing)
            } else {
                Ok(())
            }
        })
    }

    /// Takes these looks off `range`, giving them back to the words around it that had them,
    /// and returns where the range is afterwards.
    fn remove_looks(
        &mut self,
        range: Range<usize>,
        looks: &[&'static str],
    ) -> Result<Range<usize>, Refusal> {
        let root = LinkedNode::new(self.source.root());
        let mut edits = Vec::new();
        let mut rest = Vec::new();
        let mut calls = text_calls(&root);
        calls.sort_by_key(|(w, _)| (w.outer.start, std::cmp::Reverse(w.outer.end)));
        let around = wrappers_at(&root, range.start + 1);
        for (w, args) in calls {
            if w.inner.start < range.start && range.end < w.inner.end && !around.contains(&w) {
                continue;
            }
            let mut names = look_arguments(&args);
            names.retain(|name| looks.contains(name));
            if names.is_empty() || w.inner.start.max(range.start) >= w.inner.end.min(range.end) {
                continue;
            }
            let covered = range.start <= w.inner.start && w.inner.end <= range.end;
            if !covered && has_blocks(self.text(), &root, &w.inner) {
                continue;
            }
            let given: Vec<_> = names
                .iter()
                .filter_map(|name| Some((*name, text_argument(&args, name)?.1)))
                .map(|(name, value)| (name, self.text()[value.range()].to_owned()))
                .collect();
            if arguments(&args).count() == names.len() {
                edits.push(Edit::new(w.outer.start..w.inner.start, ""));
                edits.push(Edit::new(w.inner.end..w.outer.end, ""));
            } else {
                let others: Vec<_> = arguments(&args)
                    .filter(|a| {
                        let mut looks = names.iter().filter_map(|n| text_argument(&args, n));
                        !looks.any(|(pair, _)| pair.offset() == a.offset())
                    })
                    .map(|a| &self.text()[a.range()])
                    .collect();
                let open = format!("#text({})[", others.join(", "));
                edits.push(Edit::new(w.outer.start..w.inner.start, open));
            }
            rest.push((w.inner.start..range.start, given.clone()));
            rest.push((range.end..w.inner.end, given));
        }
        if edits.is_empty() {
            return Ok(range);
        }
        edits.sort_by_key(|e| (e.range.start, e.range.end));
        rest.retain(|(r, _)| r.start < r.end);
        let steps = self.commit_steps(edits, None, false)?;
        for (part, _) in &mut rest {
            *part = moved(part, &steps);
        }
        let mut range = moved(&range, &steps);
        for i in 0..rest.len() {
            let root = LinkedNode::new(self.source.root());
            let (part, given) = rest[i].clone();
            let mut edits = Vec::new();
            wrap_runs(
                self.text(),
                &root,
                &Wrapping::look(given),
                &part,
                &mut edits,
            );
            if edits.is_empty() {
                continue;
            }
            edits.sort_by_key(|e| (e.range.start, e.range.end));
            let steps = self.commit_steps(edits, None, false)?;
            range = moved(&range, &steps);
            for (part, _) in &mut rest[i + 1..] {
                *part = moved(part, &steps);
            }
        }
        Ok(range)
    }

    /// Removes a style from `range` and returns where the range is afterwards.
    ///
    /// The style is taken off everything it covers and then given back to what is
    /// outside of the range: splitting the delimiters in place would break the other
    /// styles nested in them.
    fn remove_style(&mut self, style: Style, range: Range<usize>) -> Result<Range<usize>, Refusal> {
        let root = LinkedNode::new(self.source.root());
        let mut edits = Vec::new();
        let mut rest = Vec::new();
        let around = wrappers_at(&root, range.start + 1);
        for w in styled_nodes(&root, style) {
            // From inside a note, what is around it does not count.
            if w.inner.start < range.start && range.end < w.inner.end && !around.contains(&w) {
                continue;
            }
            if w.inner.start.max(range.start) >= w.inner.end.min(range.end) {
                continue;
            }
            edits.push(Edit::new(w.outer.start..w.inner.start, ""));
            edits.push(Edit::new(w.inner.end..w.outer.end, ""));
            rest.push(w.inner.start..range.start);
            rest.push(range.end..w.inner.end);
        }
        if edits.is_empty() {
            return Ok(range);
        }
        edits.sort_by_key(|e| (e.range.start, e.range.end));
        rest.retain(|r| r.start < r.end);
        let steps = self.commit_steps(edits, None, false)?;
        let rest: Vec<_> = rest.iter().map(|r| moved(r, &steps)).collect();
        let range = moved(&range, &steps);

        let root = LinkedNode::new(self.source.root());
        let mut edits = Vec::new();
        for part in rest {
            wrap_runs(
                self.text(),
                &root,
                &Wrapping::style(style),
                &part,
                &mut edits,
            );
        }
        if edits.is_empty() {
            return Ok(range);
        }
        edits.sort_by_key(|e| (e.range.start, e.range.end));
        let steps = self.commit_steps(edits, None, false)?;
        Ok(moved(&range, &steps))
    }

    // --------------------------------------------------------------- history

    /// Applies edits (sorted, not overlapping) as one undoable step.
    ///
    /// Refuses, leaving everything untouched, if the result has syntax errors the
    /// document did not have before.
    fn commit(&mut self, edits: Vec<Edit>, caret: Option<usize>, typing: bool) -> Outcome {
        self.commit_at(edits, caret.map(|c| (c, c)), typing)
    }

    /// Like [`Self::commit`], with both ends of the selection.
    fn commit_at(
        &mut self,
        edits: Vec<Edit>,
        ends: Option<(usize, usize)>,
        typing: bool,
    ) -> Outcome {
        self.commit_steps(edits, ends, typing).map(drop)
    }

    /// Applies the edits and returns them with what was then put right around them, for
    /// the places that must follow: see [`moved`].
    fn commit_steps(
        &mut self,
        mut edits: Vec<Edit>,
        mut ends: Option<(usize, usize)>,
        typing: bool,
    ) -> Result<Vec<Vec<Edit>>, Refusal> {
        if !typing {
            ends = self.close_addresses(&mut edits, ends);
        }
        // Without the end of its line, a comment would hide what follows.
        for i in 0..edits.len() {
            let (range, new) = (edits[i].range.clone(), &edits[i].text);
            let root = LinkedNode::new(self.source.root());
            let last = range.start == self.text().len() && !new.is_empty();
            if !(last || self.text()[range.clone()].starts_with('\n'))
                || new.starts_with('\n')
                || new.is_empty() && self.text()[range.end..].starts_with('\n')
                || !before(&root, range.start).is_some_and(|l| {
                    l.kind() == SyntaxKind::LineComment
                        && l.range().end == range.start
                        && !edits[..i].iter().any(|e| l.offset() < e.range.end)
                })
            {
                continue;
            }
            let at = shift(range.start, &edits[..i]);
            let push = |c: usize| if c >= at { c + 1 } else { c };
            ends = ends.map(|(caret, anchor)| (push(caret), push(anchor)));
            edits[i].text.insert(0, '\n');
        }
        let old = self.text().to_owned();
        let selection = (self.caret, self.anchor);
        let (mut caret, mut anchor) = match ends {
            Some(ends) => ends,
            // Keep selecting the same text: new delimiters stay outside.
            None if self.caret > self.anchor => {
                (shift_end(self.caret, &edits), shift(self.anchor, &edits))
            }
            None => (shift(self.caret, &edits), shift_end(self.anchor, &edits)),
        };
        let selected = match ends {
            Some((caret, anchor)) => caret != anchor,
            None => selection.0 != selection.1,
        };
        if !selected {
            anchor = caret;
        }

        let mut candidate = self.source.clone();
        apply(&mut candidate, &edits);
        let mut changes = Changes::new(&edits);
        let repairs = self.repair(&mut candidate, &edits, &mut caret, &mut anchor);
        changes.fixed(repairs);
        if candidate.text() != old {
            for check in [
                swallowed,
                made_sign,
                part_code,
                grown_references,
                label_last,
                unpaired,
                single_paragraphs,
                lists::numbers,
            ] {
                let fixes = check(&self.source, &candidate, &changes);
                caret = shift(caret, &fixes);
                anchor = shift(anchor, &fixes);
                apply(&mut candidate, &fixes);
                changes.fixed(fixes);
            }
        }
        let joined = edits
            .iter()
            .find(|e| e.text.is_empty() && self.text()[e.range.clone()].contains('\n'));
        if let Some(edit) = joined.filter(|_| edits.iter().all(|e| e.text.is_empty())) {
            let place = changes.now(edit.range.start);
            let mut joins = join_aligned(&candidate, place);
            if joins.is_empty() {
                joins = join_formats(&candidate, place);
            }
            if joins.iter().any(|e| e.range != (caret..caret)) {
                caret = shift(caret, &joins);
                anchor = shift(anchor, &joins);
            }
            let previous = candidate.clone();
            apply(&mut candidate, &joins);
            let mut joined = Changes::new(&joins);
            for check in [part_code, grown_references, single_paragraphs] {
                let fixes = check(&previous, &candidate, &joined);
                caret = shift(caret, &fixes);
                anchor = shift(anchor, &fixes);
                apply(&mut candidate, &fixes);
                joined.fixed(fixes);
            }
            for fixes in std::iter::once(joins.clone()).chain(joined.later) {
                changes.fixed(fixes);
            }
        }

        // An address that has lost one of its brackets is only text.
        for _ in 0..2 {
            if error_count(candidate.root()) <= error_count(self.source.root()) {
                break;
            }
            let fixes = broken_addresses(&self.source, &candidate, &changes);
            for fix in fixes.iter().rev() {
                let inside = |pos: usize| match pos {
                    _ if pos <= fix.range.start => pos,
                    _ if pos >= fix.range.end => pos + fix.text.len() - fix.range.len(),
                    _ => {
                        let before = &candidate.text()[fix.range.start..pos];
                        fix.range.start + escape_all(before).len()
                    }
                };
                (caret, anchor) = (inside(caret), inside(anchor));
            }
            apply(&mut candidate, &fixes);
            changes.fixed(fixes);
        }

        if error_count(candidate.root()) > error_count(self.source.root()) {
            return Err(Refusal::Invalid);
        }

        self.source = candidate;
        self.caret = self.canonical(caret);
        self.anchor = if !selected || anchor == caret {
            self.caret
        } else {
            whole(&LinkedNode::new(self.source.root()), anchor)
        };

        let mut steps = changes.later;
        steps.insert(0, edits);
        self.keep(&old, selection, typing);
        Ok(steps)
    }

    /// Remembers the change from the text and the selection of before, to undo it.
    fn keep(&mut self, old: &str, selection: (usize, usize), typing: bool) {
        let (start, old_part, new_part) = difference(old, self.text());
        let change = Change {
            start,
            old: old_part.to_owned(),
            new: new_part.to_owned(),
            before: selection,
            after: (self.caret, self.anchor),
            typing,
        };
        self.redo.clear();
        if self.saved.is_some_and(|s| s > self.undo.len()) {
            self.saved = None;
        }
        self.record(change);
    }

    /// An address goes on until the next space: a command or a sign right after it would
    /// be a part of it, if the address is not written in a command too.
    fn close_addresses(
        &self,
        edits: &mut Vec<Edit>,
        mut ends: Option<(usize, usize)>,
    ) -> Option<(usize, usize)> {
        let root = LinkedNode::new(self.source.root());
        let mut found: Vec<(Range<usize>, usize)> = Vec::new();
        for (i, edit) in edits.iter().enumerate() {
            let at = edit.range.start;
            // The comma at its end is of the text, until something follows it.
            let link = before(&root, at)
                .map(|l| match l.prev_leaf() {
                    Some(p)
                        if p.range().end == l.offset()
                            && ends_address(&self.text()[l.offset()..at.min(l.range().end)]) =>
                    {
                        p
                    }
                    _ => l,
                })
                .filter(|l| {
                    l.kind() == SyntaxKind::Link && l.parent_kind() == Some(SyntaxKind::Markup)
                })
                .filter(|_| edit.text.starts_with(['*', '_', '#']) && edit.text != "#")
                // The start of an address is not one.
                .filter(|l| {
                    let head = &self.text()[l.range().start..l.range().end.min(at)];
                    head.split_once("://")
                        .is_some_and(|(_, host)| !host.is_empty())
                });
            if let Some(link) = link
                && !edits
                    .iter()
                    .any(|e| link.offset() < e.range.end && e.range.start < at)
                && !found.iter().any(|(l, _)| l.start == link.offset())
            {
                found.push((link.offset()..link.range().end.min(at), i));
            }
        }
        for (link, i) in found.into_iter().rev() {
            let (open, close) = ("#link(\"", "\")");
            let start = shift(link.start, &edits[..i]);
            let end = shift(link.end, &edits[..i]);
            let push = |c: usize| {
                let first = if c > start { open.len() } else { 0 };
                let last = if c > end { close.len() } else { 0 };
                c + first + last
            };
            ends = ends.map(|(caret, anchor)| (push(caret), push(anchor)));
            // In place of the letters at both ends: a selection stays around them.
            let (first, last) = (link.start + 1, link.end - 1);
            let before = format!("{open}{}", &self.text()[link.start..first]);
            let after = format!("{}{close}", &self.text()[last..link.end]);
            edits.insert(i, Edit::new(last..link.end, after));
            edits.insert(i, Edit::new(link.start..first, before));
        }
        ends
    }

    fn record(&mut self, mut change: Change) {
        // Letters deleted one after the other come back a word at a time, as they go away
        // when they are typed.
        let (caret, anchor) = change.before;
        let letter = change.new.is_empty()
            && caret == anchor
            && (caret == change.start || caret == change.start + change.old.len())
            && !change.old.contains(['\n', '#', '[', ']'])
            && change.old.graphemes(true).count() == 1;
        if letter {
            if self.saved != Some(self.undo.len())
                && let Some(last) = self.undo.last_mut()
                && last.typing
                && last.new.is_empty()
            {
                if change.start + change.old.len() == last.start
                    && last.after == change.before
                    && !(last.old.starts_with(' ') && change.old != " ")
                {
                    last.old.insert_str(0, &change.old);
                    (last.start, last.after) = (change.start, change.after);
                    return;
                }
                if change.start == last.start
                    && last.after == (change.start, change.start)
                    && !(last.old.ends_with(' ') && change.old != " ")
                {
                    last.old.push_str(&change.old);
                    last.after = change.after;
                    return;
                }
            }
            change.typing = true;
        }
        if change.typing
            && self.saved != Some(self.undo.len())
            && let Some(last) = self.undo.last_mut()
            && last.typing
            && !last.new.is_empty()
            && change.old.is_empty()
            && change.start == last.start + last.new.len()
            && change.before == last.after
            && !(last.new.ends_with(' ') && change.new != " ")
        {
            last.new.push_str(&change.new);
            last.after = change.after;
            return;
        }
        self.undo.push(change);
    }

    /// Bold and italic written with the name of their function, because there was a letter
    /// next to them, go back to their signs when the letter is not there any more.
    fn marks_back(&self, new: &Source, edits: &[Edit]) -> Vec<Edit> {
        let text = new.text();
        let root = LinkedNode::new(new.root());
        // Right before or right after what was just written, not in it.
        let near = |outer: &Range<usize>| {
            edits.iter().enumerate().any(|(i, edit)| {
                let start = shift(edit.range.start, &edits[..i]);
                start + edit.text.len() == outer.start || start == outer.end
            })
        };
        for style in [Style::Bold, Style::Italic] {
            let (Some(mark), name) = (style.mark(), format!("#{}[", style.function())) else {
                continue;
            };
            // Only what the editor wrote: that of others stays as it is.
            if !text.contains(&name) || !self.undo.iter().any(|c| c.new.contains(&name)) {
                continue;
            }
            for w in styled_nodes(&root, style) {
                let inside = &text[w.inner.clone()];
                let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                if !text[w.outer.start..].starts_with(&name)
                    || !near(&w.outer)
                    || inside.is_empty()
                    || inside.contains(mark)
                    || inside.contains(['\n', '#', '/'])
                    || inside.trim() != inside
                    || letter(text[..w.outer.start].chars().next_back())
                    || letter(text[w.outer.end..].chars().next())
                {
                    continue;
                }
                let edits = vec![
                    Edit::new(w.outer.start..w.inner.start, mark),
                    Edit::new(w.inner.end..w.outer.end, mark),
                ];
                let mut changed = new.clone();
                apply(&mut changed, &edits);
                let kind = match style {
                    Style::Bold => SyntaxKind::Star,
                    _ => SyntaxKind::Underscore,
                };
                let root = LinkedNode::new(changed.root());
                let at = |pos: usize| after(&root, pos).is_some_and(|l| l.kind() == kind);
                if at(w.outer.start)
                    && at(w.outer.start + 1 + inside.len())
                    && error_count(changed.root()) == error_count(new.root())
                {
                    return edits;
                }
            }
        }
        Vec::new()
    }

    /// Fixes what an edit broke next to it: `*` and `_` stop being delimiters when
    /// they end up inside a word, and line starts can turn text into a list.
    fn repair(
        &self,
        new: &mut Source,
        edits: &[Edit],
        caret: &mut usize,
        anchor: &mut usize,
    ) -> Vec<Edit> {
        let old_root = LinkedNode::new(self.source.root());
        let mut fixes: Vec<Edit> = Vec::new();
        {
            let root = LinkedNode::new(new.root());
            for style in [Style::Bold, Style::Italic] {
                // The `#` of a command is just before it.
                let near = |r: &Range<usize>| touches(edits, &(r.start.saturating_sub(1)..r.end));
                for w in styled_near(&old_root, style, &near) {
                    if self.text()[w.outer.start..].starts_with('#') {
                        continue;
                    }
                    let touched = edits
                        .iter()
                        .any(|e| e.range.start <= w.outer.end && w.outer.start <= e.range.end);
                    let gone = edits.iter().any(|e| {
                        e.range.start < w.inner.start && w.outer.start < e.range.end
                            || e.range.start < w.outer.end && w.inner.end < e.range.end
                    });
                    if !touched || gone {
                        continue;
                    }
                    let open = shift_after(w.outer.start, edits);
                    let close = shift_after(w.inner.end, edits);
                    let is_mark = |at: usize| {
                        after(&root, at).is_some_and(|l| {
                            matches!(l.kind(), SyntaxKind::Star | SyntaxKind::Underscore)
                        })
                    };
                    let Some(mark) = style.mark() else { continue };
                    if !new.text()[open..].starts_with(mark)
                        || !new.text()[close..].starts_with(mark)
                    {
                        continue;
                    }
                    if !is_mark(open) || !is_mark(close) {
                        let name = style.function();
                        fixes.push(Edit::new(open..open + 1, format!("#{name}[")));
                        // The block has lines of its own: what starts one is not a list.
                        let inside = &new.text()[open + 1..close];
                        let blank = inside.len() - inside.trim_start().len();
                        let source = Source::detached(inside);
                        if let Some(sign) = after(&LinkedNode::new(source.root()), blank)
                            .filter(|l| is_marker(l.kind()))
                        {
                            let at = open + sign.range().end;
                            fixes.push(Edit::new(at..at, "\\"));
                        }
                        fixes.push(Edit::new(
                            close..close + 1,
                            close_call(new.text(), close + 1),
                        ));
                    }
                }
            }
            // Slashes that were part of an address start a comment on their own.
            let mut known: Vec<_> = comments(&old_root)
                .into_iter()
                .map(|at| shift_after(at, edits))
                .collect();
            // Those that are pasted, if they end before what follows.
            for (i, edit) in edits
                .iter()
                .enumerate()
                .filter(|(_, e)| e.text.contains('\n') || !e.range.is_empty())
            {
                let start = shift(edit.range.start, &edits[..i]);
                let source = Source::detached(edit.text.as_str());
                let rest = &new.text()[start + edit.text.len()..];
                let ends = rest.is_empty() || rest.starts_with('\n');
                let whole = |at: &usize| ends || edit.text[*at..].contains('\n');
                let pasted = comments(&LinkedNode::new(source.root())).into_iter();
                known.extend(pasted.filter(whole).map(|at| start + at));
            }
            let first = edits.first().map_or(0, |e| e.range.start);
            for at in comments(&root) {
                // Only the first can be trusted: it hides what follows.
                if at + 2 >= first.min(at + 2) && !known.contains(&at) {
                    // In `/*` the star may be the end of a format.
                    let sign = at + usize::from(!new.text()[at..].starts_with("/*"));
                    fixes.push(Edit::new(sign..sign, "\\"));
                    break;
                }
            }
            // An address goes on up to the next space: it must not take in code.
            if error_count(new.root()) > error_count(self.source.root()) {
                let near = |r: &Range<usize>| {
                    edits.iter().any(|e| {
                        let at = shift_after(e.range.end, edits);
                        r.start <= at && at <= r.end
                    })
                };
                for link in links(&root).into_iter().filter(near) {
                    if let Some(i) = new.text()[link.clone()].find("//") {
                        let at = link.start + i + 1;
                        fixes.push(Edit::new(at..at, "\\"));
                    }
                }
            }
            // A full stop after a format must not ask for one of its fields.
            for edit in edits {
                let start = edit.range.start;
                for at in [start.wrapping_sub(1), edit.range.end] {
                    let stop = |l: &LinkedNode| l.offset() == at && l.kind() == SyntaxKind::Text;
                    if !self.text().get(at..).is_some_and(|t| t.starts_with('.'))
                        || !after(&old_root, at).is_some_and(|l| stop(&l))
                    {
                        continue;
                    }
                    let now = if at < start {
                        shift(at, edits)
                    } else {
                        shift_after(at, edits)
                    };
                    if after(&root, now).is_some_and(|l| l.kind() == SyntaxKind::Dot) {
                        fixes.push(Edit::new(now..now, "\\"));
                    }
                }
            }
            // Nor a parenthesis be taken for its arguments.
            for (i, edit) in edits.iter().enumerate() {
                let at = shift(edit.range.start, &edits[..i]);
                let code = before(&old_root, edit.range.start).is_some_and(|l| {
                    matches!(
                        l.kind(),
                        SyntaxKind::RightBracket | SyntaxKind::RightParen | SyntaxKind::Ident
                    ) && ends_code(&l)
                });
                let text = &new.text()[at..];
                if code
                    && text.starts_with('(')
                    && after(&root, at).is_some_and(|l| l.kind() == SyntaxKind::LeftParen)
                {
                    fixes.push(Edit::new(at..at, "\\"));
                }
            }
            // A line break needs a space after its sign.
            for (i, edit) in edits.iter().enumerate() {
                let at = shift(edit.range.start, &edits[..i]);
                if before(&old_root, edit.range.start)
                    .is_some_and(|l| l.kind() == SyntaxKind::Linebreak)
                    && new.text()[..at].ends_with('\\')
                    && !new.text()[at..].starts_with(char::is_whitespace)
                {
                    fixes.push(Edit::new(at..at, " "));
                }
            }
            // Text that a deletion or a new line moved to the start of a line.
            let moves = |e: &&Edit| e.text.is_empty() || e.text.ends_with('\n');
            for edit in edits.iter().filter(moves) {
                let at = shift_after(edit.range.end, edits);
                let was = after(&old_root, edit.range.end);
                if let Some(leaf) = after(&root, at)
                    && is_marker(leaf.kind())
                    && leaf.offset() <= at
                    && was.as_ref().is_some_and(is_textual)
                {
                    let sign = leaf.range().end - 1;
                    fixes.push(Edit::new(sign..sign, "\\"));
                }
            }
        }
        if fixes.is_empty() {
            fixes = self.marks_back(new, edits);
        }
        if fixes.is_empty() {
            return fixes;
        }
        fixes.sort_by_key(|e| e.range.start);
        fixes.dedup();
        *caret = shift_end(*caret, &fixes);
        *anchor = shift_end(*anchor, &fixes);
        apply(new, &fixes);
        fixes
    }

    /// Undoes the last change.
    pub fn undo(&mut self) -> bool {
        let Some(change) = self.undo.pop() else {
            return false;
        };
        self.lowest = self.lowest.min(self.undo.len());
        let end = change.start + change.new.len();
        self.source.edit(change.start..end, &change.old);
        (self.caret, self.anchor) = change.before;
        self.redo.push(change);
        true
    }

    /// Redoes the last undone change.
    pub fn redo(&mut self) -> bool {
        let Some(mut change) = self.redo.pop() else {
            return false;
        };
        let end = change.start + change.old.len();
        self.source.edit(change.start..end, &change.new);
        (self.caret, self.anchor) = change.after;
        change.typing = false;
        self.undo.push(change);
        true
    }
}

/// The state at the start of a group of changes.
pub struct Group {
    source: Source,
    selection: (usize, usize),
    depth: usize,
    /// The one of the group around it.
    lowest: usize,
}

/// Something copied from the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copied {
    /// For other programs.
    pub plain: String,
    /// With the formatting, for the editor.
    pub typst: String,
}

/// A paragraph, title or list item.
#[derive(Debug)]
struct Block {
    start: usize,
    /// Where the words start, after the marker.
    body: usize,
    end: usize,
    level: usize,
    marked: bool,
}

/// A link in the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Where it leads, unless it is computed or a place of the document.
    pub address: Option<String>,
    /// All of it.
    pub range: Range<usize>,
    target: Range<usize>,
    /// The text shown; none for an address written as it is.
    content: Option<Range<usize>>,
}

/// Adds what people leave out when they write an address.
fn complete_address(address: &str) -> String {
    let address = address.trim();
    let scheme = address
        .split([':', '/', '?', '#'])
        .next()
        .unwrap_or_default();
    if address.is_empty() || address[scheme.len()..].starts_with(':') || address.starts_with('#') {
        address.to_owned()
    } else if address.contains('@') && !address.contains('/') {
        format!("mailto:{address}")
    } else {
        format!("https://{address}")
    }
}

/// Where the sign that makes a heading or an item of the text ends, if there is one.
fn sign_at_start(text: &str) -> Option<usize> {
    let source = Source::detached(text);
    after(&LinkedNode::new(source.root()), 0)
        .filter(|l| l.offset() == 0 && is_marker(l.kind()))
        .map(|l| l.len())
}

/// The paragraphs without a command that each of them has; none if one does not have it.
fn without_calls(code: &str, open: &str) -> Option<String> {
    let source = Source::detached(code);
    let root = LinkedNode::new(source.root());
    let words: Option<Vec<_>> = blocks(code, &root, &(0..code.len()))
        .iter()
        .map(|b| {
            let block = code[b.start..b.end].trim_end();
            let whole = end_of_code(block) == Some(block.len());
            block
                .strip_prefix(open)?
                .strip_suffix(']')
                .filter(|_| whole)
        })
        .collect();
    words.filter(|w| w.len() > 1).map(|w| w.join("\n\n"))
}

/// The code without the page breaks and the lists of contents between its paragraphs.
fn without_page_breaks(code: &str) -> String {
    let source = Source::detached(code);
    let root = LinkedNode::new(source.root());
    let mut out = code.to_owned();
    for node in root.children().rev() {
        let alone = ["page", "pagebreak", "outline", "bibliography"]
            .iter()
            .any(|name| call_name_is(&node, name));
        if alone {
            let start = out[..node.offset() - 1].trim_end().len();
            let end = code_end(&node);
            let end = end + out[end..].len() - out[end..].trim_start().len();
            let gap = if start == 0 || end == out.len() {
                ""
            } else {
                "\n\n"
            };
            out.replace_range(start..end, gap);
        }
    }
    out
}

/// Text written so that Typst shows it as it is, inside square brackets.
pub(crate) fn escape_all(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().filter(|c| !c.is_control()).peekable();
    while let Some(ch) = chars.next() {
        // The number of a list has a space after it: 1.50 is only a number.
        let new = match (ch, chars.peek()) {
            ('.', Some(next)) if next.is_ascii_digit() => ".".to_owned(),
            _ => escape(ch, &out, false, false),
        };
        // Typst makes a link of a plain address: here there is one already.
        out.push_str(if ch == '/' && out.ends_with(['/', ':']) {
            "\\/"
        } else {
            &new
        });
    }
    out
}

/// The argument of `#text(..)` with this name, which size and colour can do without, and
/// its value.
fn text_argument<'a>(
    args: &LinkedNode<'a>,
    name: &str,
) -> Option<(LinkedNode<'a>, LinkedNode<'a>)> {
    settings::named(args, name).or_else(|| {
        let plain = args.children().find(|c| match name {
            "size" => c.kind() == SyntaxKind::Numeric,
            "fill" => matches!(
                c.kind(),
                SyntaxKind::Ident | SyntaxKind::FuncCall | SyntaxKind::FieldAccess
            ),
            _ => false,
        })?;
        Some((plain.clone(), plain))
    })
}

/// The arguments of a call, without its content.
fn arguments<'a>(args: &LinkedNode<'a>) -> impl Iterator<Item = LinkedNode<'a>> {
    args.children().filter(|c| {
        !c.kind().is_trivia()
            && !matches!(
                c.kind(),
                SyntaxKind::LeftParen
                    | SyntaxKind::RightParen
                    | SyntaxKind::Comma
                    | SyntaxKind::ContentBlock
            )
    })
}

/// Whether `range` has words that are not in the other one.
fn has_more(root: &LinkedNode, range: &Range<usize>, other: &Range<usize>) -> bool {
    [
        range.start..other.start.min(range.end),
        other.end.max(range.start)..range.end,
    ]
    .iter()
    .any(|part| part.start < part.end && !text_leaves(root, part).is_empty())
}

/// The looks that the arguments of a `#text(..)` give.
fn look_arguments(args: &LinkedNode) -> Vec<&'static str> {
    let mut found = LOOKS.to_vec();
    found.retain(|name| text_argument(args, name).is_some());
    found
}

/// Whether there is more than a paragraph in a range, or a table or the like.
fn has_blocks(text: &str, root: &LinkedNode, range: &Range<usize>) -> bool {
    let Some(markup) = markup_at(root, range.start) else {
        return true;
    };
    markup
        .children()
        .any(|c| is_marked_block(c.kind()) || is_block_call(&c))
        || text[range.clone()].contains("\n\n")
}

/// Adds looks to the arguments of `#text(..)`, in the order of [`LOOKS`], but not those
/// that are there already.
fn with_arguments(args: &LinkedNode, looks: &[(&'static str, String)]) -> Vec<Edit> {
    let new = looks
        .iter()
        .filter(|(name, _)| text_argument(args, name).is_none())
        .map(|(name, code)| (*name, format!("{name}: {code}")));
    let last = arguments(args).last();
    let Some(last) = last else {
        let new: Vec<_> = new.map(|(_, argument)| argument).collect();
        let (at, new) = match args.children().next() {
            Some(open) if open.kind() == SyntaxKind::LeftParen => {
                (open.range().end, new.join(", "))
            }
            _ => (args.offset(), format!("({})", new.join(", "))),
        };
        return vec![Edit::new(at..at, new)];
    };
    new.map(|(name, argument)| {
        let mut later = LOOKS.iter().skip_while(|n| **n != name).skip(1);
        match later.find_map(|name| text_argument(args, name)) {
            Some((next, _)) => Edit::new(next.offset()..next.offset(), format!("{argument}, ")),
            None => Edit::new(last.range().end..last.range().end, format!(", {argument}")),
        }
    })
    .collect()
}

/// The arguments of `#text(..)` that change how the words look.
const LOOKS: [&str; 5] = ["font", "size", "weight", "style", "fill"];

/// The value of a named argument.
fn named_argument<'a>(args: &LinkedNode<'a>, name: &str) -> Option<LinkedNode<'a>> {
    settings::named(args, name).map(|(_, value)| value)
}

/// A property of the characters that has a value; without one, it is the document's.
#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    Font(Option<String>),
    /// In points.
    Size(Option<f64>),
    /// As `#rrggbb`.
    Color(Option<String>),
}

impl Look {
    /// The argument of `text`.
    fn name(&self) -> &'static str {
        match self {
            Self::Font(_) => "font",
            Self::Size(_) => "size",
            Self::Color(_) => "fill",
        }
    }

    fn code(&self) -> Option<String> {
        match self {
            Self::Font(font) => font.as_deref().map(settings::quoted),
            Self::Size(size) => size.map(|size| format!("{}pt", settings::number(size))),
            Self::Color(color) => color.as_deref().map(settings::color_code),
        }
    }
}

/// The look of some text, where it differs from the document's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Looks {
    pub font: Option<String>,
    pub size: Option<f64>,
    pub color: Option<String>,
}

/// How paragraphs are aligned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    Left,
    Center,
    Right,
    Justified,
}

impl Alignment {
    /// The start of the command that gives it, if it needs one. Typst has justified lines
    /// in the paragraph, not in the alignment: when all the document has them, it is the
    /// left that needs a command.
    fn head(self, document: Self) -> Option<String> {
        match self {
            _ if self == document => None,
            Self::Left => Some("#par(justify: false)[".to_owned()),
            Self::Justified => Some("#par(justify: true)[".to_owned()),
            _ => Some(format!("#align({})[", self.code())),
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::Justified => "justify",
        }
    }
}

/// Where a paragraph is on what is left of its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Top,
    Middle,
    Bottom,
}

impl Position {
    /// The one in the head of a call.
    fn of(head: &str) -> Self {
        match head {
            _ if head.contains("horizon") => Self::Middle,
            _ if head.contains("bottom") => Self::Bottom,
            _ => Self::Top,
        }
    }
}

/// The alignment across the page in some code, if it says one.
fn across(code: &str) -> Option<Alignment> {
    let mut words = code.split(|c: char| !(c.is_alphanumeric() || "-_".contains(c)));
    words.find_map(|word| match word {
        "center" => Some(Alignment::Center),
        "right" | "end" => Some(Alignment::Right),
        "left" | "start" => Some(Alignment::Left),
        _ => None,
    })
}

/// The start of the command for an alignment, across and down the page; empty if there is
/// no need of one.
fn align_open(across: Option<Alignment>, down: Position) -> String {
    let across = across.map(Alignment::code);
    let down = match down {
        Position::Top => None,
        Position::Middle => Some("horizon"),
        Position::Bottom => Some("bottom"),
    };
    let parts: Vec<_> = across.into_iter().chain(down).collect();
    match parts[..] {
        [] => String::new(),
        _ => format!("#align({})[", parts.join(" + ")),
    }
}

/// A paragraph with a command that only says whether its lines are justified.
struct Justified {
    wrapper: Wrapper,
    on: bool,
}

fn justified(call: &LinkedNode) -> Option<Justified> {
    if call.kind() != SyntaxKind::FuncCall || call_name(call).as_deref() != Some("par") {
        return None;
    }
    let args = call.children().next_back()?;
    let mut named = args.children().filter(|c| c.kind() == SyntaxKind::Named);
    let only = named.next().filter(|_| named.next().is_none())?;
    let mut parts = only.children().filter(|c| !c.kind().is_trivia());
    let name = parts.next()?.leaf_text() == "justify";
    let on = parts.next_back()?.leaf_text() == "true";
    let wrapper = wrapper(call).filter(|_| name)?;
    Some(Justified { wrapper, on })
}

/// Whether the paragraph has only words, and code that can be among them: Typst leaves out
/// what cannot. With `with_lines` also other commands of justified lines.
fn is_inline(root: &LinkedNode, block: &Block, with_lines: bool) -> bool {
    const INLINE: [&str; 20] = [
        "strong",
        "emph",
        "underline",
        "strike",
        "overline",
        "highlight",
        "smallcaps",
        "sub",
        "super",
        "text",
        "box",
        "link",
        "footnote",
        "ref",
        "cite",
        "h",
        "image",
        "raw",
        "linebreak",
        "lorem",
    ];
    const BLOCKS: [&str; 25] = [
        "page",
        "align",
        "block",
        "par",
        "heading",
        "v",
        "columns",
        "colbreak",
        "pagebreak",
        "pad",
        "place",
        "stack",
        "layout",
        "list",
        "enum",
        "terms",
        "outline",
        "bibliography",
        "rect",
        "square",
        "circle",
        "ellipse",
        "polygon",
        "curve",
        "line",
    ];
    if block.marked {
        return false;
    }
    let markup = markup_around(root, block.start);
    let parts: Vec<_> = markup
        .children()
        .filter(|c| block.start <= c.offset() && c.range().end <= block.end)
        .filter(|c| c.kind() != SyntaxKind::Hash && !c.kind().is_trivia())
        .collect();
    let words = parts.iter().any(is_textual);
    // Typst leaves out of the page a box among words that are justified, and what is in a
    // link of more paragraphs.
    let divided = |call: &LinkedNode| {
        !call_name_is(call, "footnote")
            && body(call).is_some_and(|words| {
                words.children().any(|c| {
                    c.kind() == SyntaxKind::Parbreak
                        || is_marked_block(c.kind())
                        || is_block_call(&c)
                })
            })
    };
    let is_box = |name: &str| {
        root.children().any(|binding| {
            binding.kind() == SyntaxKind::LetBinding
                && binding.children().any(|c| {
                    let first = c.children().next();
                    c.kind() == SyntaxKind::Closure && first.is_some_and(|n| n.leaf_text() == name)
                })
                && BLOCKS
                    .iter()
                    .any(|b| has_call(&binding, &binding.range(), b))
        })
    };
    parts.iter().all(|c| match c.kind() {
        kind if is_statement(kind) || is_marked_block(kind) => false,
        // A function of the writer can be anything: among words it is one of them.
        SyntaxKind::FuncCall if divided(c) => false,
        SyntaxKind::FuncCall if !is_block_call(c) => call_name(c).is_none_or(|name| {
            INLINE.contains(&name.as_str())
                || with_lines && name == "par"
                || words && !BLOCKS.contains(&name.as_str()) && !is_box(&name)
        }),
        SyntaxKind::FuncCall => false,
        SyntaxKind::Raw => !raw::is_block(c),
        // On a line of its own, a formula would go away.
        SyntaxKind::Equation => !c
            .cast::<ast::Equation>()
            .is_some_and(|formula| formula.block()),
        _ => true,
    })
}

/// The command of justified lines takes one paragraph: when something else comes in, it is
/// divided, and only the words have it.
fn single_paragraphs(_: &Source, new: &Source, edits: &Changes) -> Vec<Edit> {
    let root = LinkedNode::new(new.root());
    let text = new.text();
    let (Some(first), Some(last)) = (edits.first(), edits.last()) else {
        return Vec::new();
    };
    let start = edits.at(first.range.start, 0);
    let end = edits.now(last.range.end).max(start);
    let mut fixes = Vec::new();
    let mut done = 0;
    let around = start.saturating_sub(1)..(end + 1).min(text.len());
    let touched = justified_in(&root, &around);
    for (i, lines) in touched.iter().enumerate() {
        let w = &lines.wrapper;
        let Some(markup) = markup_at(&root, w.inner.start).filter(|_| w.outer.start >= done) else {
            continue;
        };
        // Pasted next to other words, it is for them too.
        let pasted = edits.iter().any(|e| e.text.contains("#par(justify"));
        let around = after(&root, w.outer.start + 1)
            .filter(|_| pasted)
            .and_then(|l| ancestor(&l, |k| k == SyntaxKind::Markup))
            .and_then(|markup| blocks(text, &markup, &w.outer).into_iter().next())
            .filter(|b| is_inline(&root, b, true));
        if let Some(block) = around {
            let (start, words) = (block.start, text[block.start..block.end].trim_end());
            let end = start + words.len();
            if start < w.outer.start || w.outer.end < end {
                fixes.push(Edit::new(start..start, &text[w.outer.start..w.inner.start]));
                for j in touched.iter().map(|j| &j.wrapper) {
                    if start <= j.outer.start && j.outer.end <= end {
                        fixes.push(Edit::new(j.outer.start..j.inner.start, ""));
                        fixes.push(Edit::new(j.inner.end..j.outer.end, ""));
                    }
                }
                fixes.push(Edit::new(end..end, close_call(text, end)));
                done = end;
                continue;
            }
        }
        let found = blocks(text, &markup, &w.inner);
        let inside: Vec<_> = touched[i + 1..]
            .iter()
            .map(|j| &j.wrapper)
            .filter(|j| j.outer.end <= w.inner.end)
            .collect();
        if inside.is_empty() && found.len() < 2 && found.iter().all(|b| is_inline(&root, b, false))
        {
            continue;
        }
        done = w.outer.end;
        fixes.push(Edit::new(w.outer.start..w.inner.start, ""));
        let head = &text[w.outer.start..w.inner.start];
        for block in &found {
            let end = block.start + text[block.start..block.end].trim_end().len();
            // It has its own already.
            if inside.iter().any(|j| j.outer == (block.start..end)) {
                continue;
            }
            let words = |j: &&&Wrapper| block.start <= j.outer.start && j.outer.end <= end;
            let nested: Vec<_> = inside.iter().filter(words).collect();
            // An item that comes with justified words has all of its own so.
            let item = (block.marked && !nested.is_empty())
                .then(|| markup_around(&root, block.body))
                .and_then(|m| {
                    blocks(text, &m, &(block.body..block.body))
                        .into_iter()
                        .next()
                })
                .filter(|words| nested[0].outer.start == words.start);
            let block = item.as_ref().unwrap_or(block);
            let end = block.start + text[block.start..block.end].trim_end().len();
            let nested = nested.into_iter().filter(|j| j.outer.end <= end);
            if !is_inline(&root, block, true) {
                continue;
            }
            fixes.push(Edit::new(block.start..block.start, head));
            for j in nested {
                fixes.push(Edit::new(j.outer.start..j.inner.start, ""));
                fixes.push(Edit::new(j.inner.end..j.outer.end, ""));
            }
            let next = if end == w.inner.end { w.outer.end } else { end };
            fixes.push(Edit::new(end..end, close_call(text, next)));
        }
        fixes.push(Edit::new(w.inner.end..w.outer.end, ""));
    }
    fixes
}

/// The paragraphs that touch a range, also those in the items of the lists.
fn paragraphs(text: &str, markup: &LinkedNode, range: &Range<usize>, out: &mut Vec<Block>) {
    for block in blocks(text, markup, range) {
        if !block.marked {
            // Those of a quote, not the quote.
            let quote = node_after(markup, block.start + 1)
                .and_then(|l| ancestor_call(&l, block.start + 1))
                .filter(|call| call_name_is(call, "quote"))
                .and_then(|call| body(&call))
                .filter(|m| m.range().end + 1 == block.end);
            match quote {
                Some(words) => paragraphs(text, &words, range, out),
                None => out.push(block),
            }
            continue;
        }
        let item = markup
            .children()
            .find(|c| c.offset() == block.start && c.kind() != SyntaxKind::Heading);
        let words = item.and_then(|item| {
            let mut parts = item.children();
            parts.rfind(|c| c.kind() == SyntaxKind::Markup)
        });
        if let Some(words) = words {
            paragraphs(text, &words, range, out);
        }
    }
}

/// The commands of justified lines in a range or, if it is empty, around it.
fn justified_in(root: &LinkedNode, range: &Range<usize>) -> Vec<Justified> {
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(node) = stack.pop() {
        found.extend(justified(&node).filter(|j| {
            let inner = &j.wrapper.inner;
            if range.is_empty() || inner.is_empty() {
                j.wrapper.outer.start <= range.end && range.start <= j.wrapper.outer.end
            } else {
                inner.start < range.end && range.start < inner.end
            }
        }));
        stack.extend(
            node.children()
                .filter(|c| c.offset() <= range.end && range.start <= c.range().end),
        );
    }
    found.sort_by_key(|j| j.wrapper.outer.start);
    found
}

/// The calls of `text` in a node, with their arguments.
fn text_calls<'a>(root: &LinkedNode<'a>) -> Vec<(Wrapper, LinkedNode<'a>)> {
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(node) = stack.pop() {
        if node.kind() == SyntaxKind::FuncCall
            && call_name(&node).as_deref() == Some("text")
            && let Some(w) = wrapper(&node)
            && let Some(args) = node.children().next_back()
        {
            found.push((w, args));
        }
        stack.extend(node.children());
    }
    found
}

/// The lists that can be made from the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    Bulleted,
    Numbered,
}

impl ListKind {
    fn sign(self) -> char {
        match self {
            Self::Bulleted => '-',
            Self::Numbered => '+',
        }
    }

    fn of(kind: SyntaxKind) -> Option<Self> {
        match kind {
            SyntaxKind::ListItem => Some(Self::Bulleted),
            SyntaxKind::EnumItem => Some(Self::Numbered),
            _ => None,
        }
    }
}

/// A list item without the items nested in it, or a paragraph outside of lists.
#[derive(Debug)]
struct Unit {
    start: usize,
    body: usize,
    end: usize,
    kind: Option<ListKind>,
}

/// The empty lines between a paragraph that ends or starts at `pos` and the list next to
/// it: as one of its items, the paragraph is right under the others. Not if they have
/// empty lines too.
fn gap_in_list(
    text: &str,
    markup: &LinkedNode,
    pos: usize,
    kind: ListKind,
    below: bool,
) -> Option<Range<usize>> {
    let lines = |r: &Range<usize>| {
        let gap = text.get(r.clone()).filter(|t| t.trim().is_empty());
        gap.map_or(0, |t| t.matches('\n').count())
    };
    let is_item = |c: &LinkedNode| ListKind::of(c.kind()) == Some(kind);
    let next = |from: usize| {
        let mut words = markup.children().filter(|c| !c.kind().is_trivia());
        let found = match below {
            true => words.find(|c| c.offset() >= from),
            false => words.take_while(|c| c.offset() < from).last(),
        };
        found.filter(is_item).map(|c| c.range())
    };
    let gap = |from: usize, item: &Range<usize>| match below {
        true => from..item.start,
        false => item.end..from,
    };
    let item = next(pos)?;
    let first = gap(pos, &item);
    let far = if below { item.end } else { item.start };
    let loose = next(far).is_some_and(|other| lines(&gap(far, &other)) > 1);
    if lines(&first) < 2 || loose {
        return None;
    }
    // The spaces in front of the item stay.
    let end = first.start + text[first.clone()].rfind('\n')? + 1;
    Some(first.start..end)
}

/// The items and paragraphs that touch `range`, nested ones included.
fn units(
    text: &str,
    markup: &LinkedNode,
    range: &Range<usize>,
    in_item: bool,
    out: &mut Vec<Unit>,
) {
    for block in blocks(text, markup, range) {
        let node = markup
            .children()
            .find(|c| c.offset() == block.start && is_marked_block(c.kind()));
        let kind = node.as_ref().and_then(|n| ListKind::of(n.kind()));
        let Some(content) = node.as_ref().filter(|_| kind.is_some()).and_then(body) else {
            // The paragraphs in the command of an alignment, of columns or of a quote, not
            // the command.
            let before = out.len();
            if let Some((inside, words)) = (!in_item && !block.marked)
                .then(|| {
                    holder(
                        markup,
                        block.start..block.end,
                        &["align", "columns", "quote"],
                    )
                })
                .flatten()
            {
                let near = range.is_empty().then(|| nearest(text, words, range.start));
                units(text, &inside, near.as_ref().unwrap_or(range), false, out);
            }
            if !in_item && out.len() == before {
                let Block {
                    start, body, end, ..
                } = block;
                out.push(Unit {
                    start,
                    body,
                    end,
                    kind,
                });
            }
            continue;
        };
        let nested = content
            .children()
            .find(|c| ListKind::of(c.kind()).is_some());
        let limit = nested.map_or(block.end, |n| n.offset());
        // An empty item may have another one right after its marker.
        let start_of_text = block.body.min(limit);
        let end = start_of_text + text[start_of_text..limit].trim_end().len();
        let touched = if range.is_empty() {
            range.start <= end
        } else {
            block.start < range.end && range.start < end
        };
        if touched {
            out.push(Unit {
                start: block.start,
                body: start_of_text,
                end,
                kind,
            });
        }
        units(text, &content, range, true, out);
    }
}

/// The texts in a table, a figure or the like, in order, for the caret to stop in.
fn stops(text: &str, root: &LinkedNode, code: &Range<usize>) -> Vec<Range<usize>> {
    fn collect(text: &str, node: &LinkedNode, out: &mut Vec<Range<usize>>) {
        for child in node.children() {
            match child.kind() {
                SyntaxKind::ContentBlock if is_closed(&child) => {
                    let inner = &text[child.offset() + 1..child.range().end - 1];
                    let start = child.offset() + 1;
                    // The spaces around the words are of the code.
                    let end = start + inner.trim_end_matches([' ', '\n']).len();
                    out.push(start..end);
                }
                SyntaxKind::Args | SyntaxKind::Named | SyntaxKind::FuncCall => {
                    collect(text, &child, out);
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    let Some(call) = after(root, code.start + 1).and_then(|leaf| {
        let mut node = leaf;
        while node.parent_kind() != Some(SyntaxKind::Markup) {
            node = node.parent()?.clone();
        }
        Some(node)
    }) else {
        return out;
    };
    let known = ["quote", "figure", "table", "grid", "columns"];
    // They show nothing, or not here.
    let elsewhere = ["footnote", "hide", "metadata"];
    match call_name(&call).as_deref() {
        Some(name) if known.contains(&name) => collect(text, &call, &mut out),
        // The text that follows the arguments is the one that a command shows.
        Some(name) if !elsewhere.contains(&name) => {
            if let Some(args) = call.children().find(|c| c.kind() == SyntaxKind::Args) {
                let close = args
                    .children()
                    .rfind(|c| c.kind() == SyntaxKind::RightParen)
                    .map_or(args.offset(), |c| c.range().end);
                collect(text, &args, &mut out);
                out.retain(|r| r.start > close);
            }
        }
        _ => {}
    }
    out
}

/// Where one can write first in a text given to a command, which can start on a new line.
fn first_place(root: &LinkedNode, stop: &Range<usize>) -> usize {
    let start = after(root, stop.start)
        .filter(|l| l.kind().is_trivia() && l.range().end <= stop.end)
        .map_or(stop.start, |l| l.range().end);
    skip_markers(root, start)
}

/// Whether a table, a figure or the like starts at `pos`.
fn starts_block(root: &LinkedNode, pos: usize) -> bool {
    after(root, pos)
        .filter(|l| l.kind() == SyntaxKind::Hash && l.offset() == pos)
        .and_then(|_| after(root, pos + 1))
        .and_then(|l| ancestor_call(&l, pos + 1))
        .is_some_and(|c| is_block_call(&c))
}

/// The expression that starts at `start`, from its first leaf.
fn ancestor_call<'a>(leaf: &LinkedNode<'a>, start: usize) -> Option<LinkedNode<'a>> {
    let mut node = Some(leaf.clone());
    while let Some(n) = node.filter(|n| n.offset() == start) {
        if n.kind() == SyntaxKind::FuncCall {
            return Some(n);
        }
        node = n.parent().cloned();
    }
    None
}

/// Whether a function is called in `range`.
fn has_call(node: &LinkedNode, range: &Range<usize>, name: &str) -> bool {
    let r = node.range();
    r.start < range.end
        && range.start < r.end
        && ((node.kind() == SyntaxKind::FuncCall && call_name(node).as_deref() == Some(name))
            || node.children().any(|child| has_call(&child, range, name)))
}

fn is_line_mark(leaf: &LinkedNode) -> bool {
    leaf.kind() == SyntaxKind::Shorthand && leaf.leaf_text() == EMPTY_LINE
}

/// The mark of the empty line at `pos`: a hard space alone in its paragraph.
fn empty_line(root: &LinkedNode, pos: usize) -> Option<Range<usize>> {
    let mark = [before(root, pos), after(root, pos)]
        .into_iter()
        .flatten()
        .find(is_line_mark)?
        .range();
    let starts = starts_line(root, mark.start) || line_start(root, &mark) < mark.start;
    let labelled = || {
        let item = before(root, mark.start).is_some_and(|l| marker_before(root, &l).is_some());
        (starts || item) && label_alone(root, mark.end)
    };
    (starts && ends_line(root, mark.end) || labelled()).then_some(mark)
}

/// Whether from `pos` to the end of its line there is only the label of what was there.
fn label_alone(root: &LinkedNode, pos: usize) -> bool {
    let mut next = after(root, pos);
    if let Some(space) = next
        .as_ref()
        .filter(|l| l.kind() == SyntaxKind::Space && !l.leaf_text().contains('\n'))
    {
        next = after(root, space.range().end);
    }
    next.is_some_and(|l| {
        l.kind() == SyntaxKind::Label
            && l.parent_kind() == Some(SyntaxKind::Markup)
            && after(root, l.range().end).is_none_or(|end| {
                end.leaf_text().contains('\n') || end.kind() == SyntaxKind::RightBracket
            })
    })
}

/// Not between the sign of an escape and its character.
fn whole(root: &LinkedNode, pos: usize) -> usize {
    match after(root, pos) {
        Some(leaf) if matches!(leaf.kind(), SyntaxKind::Escape | SyntaxKind::Shorthand) => {
            leaf.offset()
        }
        _ => pos,
    }
}

/// Where the empty line with this mark starts: at its sign, if it is a heading.
fn line_start(root: &LinkedNode, mark: &Range<usize>) -> usize {
    before(root, mark.start)
        .and_then(|l| marker_before(root, &l))
        .filter(|m| m.kind() == SyntaxKind::HeadingMarker)
        .map_or(mark.start, |m| m.offset())
}

/// Whether some code is only a figure, with its label: it is not a word of a line.
fn is_figure(code: &str) -> bool {
    code.starts_with("#figure(")
        && end_of_code(code).is_some_and(|end| {
            let label = code[end..].trim();
            label.is_empty() || label.starts_with('<') && label.find('>') == Some(label.len() - 1)
        })
}

/// Whether a text of another program is of more paragraphs, with the end of the last one.
fn whole_paragraphs(plain: &str) -> bool {
    let lines = ['\n', '\r'];
    plain.ends_with(lines) && plain.trim().contains(lines)
}

/// Whether a paragraph would start at `pos`.
fn starts_line(root: &LinkedNode, pos: usize) -> bool {
    let Some(left) = before(root, pos) else {
        return true;
    };
    match left.kind() {
        // A space at the end of a line is one thing with the break after it: what
        // counts is whether the line ended before.
        SyntaxKind::Parbreak => {
            left.leaf_text()[..pos.min(left.range().end) - left.offset()].contains('\n')
        }
        SyntaxKind::LeftBracket => true,
        // Right under a rule, such as the ones of the document settings.
        // Or where the words of a command start on a line of their own.
        SyntaxKind::Space => {
            left.leaf_text().contains('\n')
                && before(root, left.offset()).is_none_or(|l| {
                    l.kind() == SyntaxKind::LeftBracket || ancestor(&l, is_statement).is_some()
                })
        }
        _ => false,
    }
}

/// Whether a paragraph would end at `pos`.
fn ends_line(root: &LinkedNode, pos: usize) -> bool {
    after(root, pos).is_none_or(|l| {
        matches!(l.kind(), SyntaxKind::Parbreak | SyntaxKind::RightBracket)
            || (l.kind() == SyntaxKind::Space && after(root, l.range().end).is_none())
    })
}

/// Whether the end of line at `at` also ends a paragraph, a title or an item.
fn ends_paragraph(root: &LinkedNode, at: usize) -> bool {
    after(root, at).is_some_and(|l| {
        let next_to =
            |l: Option<LinkedNode>| l.is_some_and(|l| ancestor(&l, is_marked_block).is_some());
        l.kind() == SyntaxKind::Parbreak
            || l.kind() == SyntaxKind::Space
                && (next_to(before(root, l.offset())) || next_to(after(root, l.range().end)))
    })
}

/// The innermost text with paragraphs of its own around `range`: the document, a note, a
/// cell.
fn content_around<'a>(root: &LinkedNode<'a>, range: &Range<usize>) -> LinkedNode<'a> {
    let left = before(root, range.end);
    let right = after(root, range.end);
    // With nothing in it there is no word to start from.
    if range.is_empty()
        && let Some(bracket) = left
            .as_ref()
            .filter(|l| l.kind() == SyntaxKind::LeftBracket)
        && right
            .as_ref()
            .is_some_and(|l| l.kind() == SyntaxKind::RightBracket)
        && let Some(markup) = bracket.parent().and_then(body_of_block)
        && !in_character_style(&markup)
    {
        return markup;
    }
    let mut node = left
        .filter(|l| l.kind() != SyntaxKind::LeftBracket)
        .or(right);
    while let Some(n) = node {
        if n.kind() == SyntaxKind::Markup
            && n.range().start <= range.start
            && range.end <= n.range().end
            && n.parent_kind() == Some(SyntaxKind::ContentBlock)
            && !in_character_style(&n)
        {
            return n;
        }
        node = n.parent().cloned();
    }
    root.clone()
}

fn is_comment(kind: SyntaxKind) -> bool {
    matches!(kind, SyntaxKind::LineComment | SyntaxKind::BlockComment)
}

/// What puts a paragraph on a single line. The lines inside of commands stay as they are,
/// and a comment must not hide what follows it.
fn one_line(text: &str, node: &LinkedNode, range: &Range<usize>, edits: &mut Vec<Edit>) {
    let mut comment = false;
    for child in node.children() {
        let r = child.range();
        if r.end <= range.start || r.start >= range.end {
            continue;
        }
        match child.kind() {
            SyntaxKind::Space if text[r.clone()].contains('\n') => {
                let from = r.start.max(range.start);
                let end = if comment { " */ " } else { " " };
                edits.push(Edit::new(from..r.end.min(range.end), end));
            }
            SyntaxKind::LineComment if r.end < range.end => {
                edits.push(Edit::new(r.start..r.start + 2, "/*"));
            }
            SyntaxKind::Markup | SyntaxKind::Strong | SyntaxKind::Emph => {
                one_line(text, &child, range, edits);
            }
            _ => {}
        }
        comment = child.kind() == SyntaxKind::LineComment;
    }
}

/// The blocks directly inside `markup` that touch `range`.
fn blocks(text: &str, markup: &LinkedNode, range: &Range<usize>) -> Vec<Block> {
    let mut all: Vec<Block> = Vec::new();
    let mut run: Option<Range<usize>> = None;
    let children: Vec<_> = markup.children().collect();
    let close = |run: &mut Option<Range<usize>>, all: &mut Vec<Block>| {
        let Some(r) = run.take() else { return };
        let slice = &text[r.clone()];
        let start = r.start + slice.len() - slice.trim_start().len();
        // What comes in front of the next line, indented or not, is not of this one.
        let words = slice.trim_end().len();
        let rest = &slice[words..];
        let end = r.start + words + rest.find('\n').unwrap_or(rest.trim_end_matches('\t').len());
        if start < end {
            all.push(Block {
                start,
                body: start,
                end,
                level: 0,
                marked: false,
            });
        }
    };
    let root = {
        let mut top = markup.clone();
        while let Some(parent) = top.parent().cloned() {
            top = parent;
        }
        top
    };
    for (i, child) in children.iter().enumerate() {
        let r = child.range();
        let after_hash = i > 0 && children[i - 1].kind() == SyntaxKind::Hash;
        if is_marked_block(child.kind()) {
            close(&mut run, &mut all);
            let marker = child.children().find(|c| is_marker(c.kind()));
            let level = match &marker {
                Some(m) if m.kind() == SyntaxKind::HeadingMarker => m.len(),
                _ => 0,
            };
            all.push(Block {
                start: r.start,
                body: marker.map_or(r.start, |m| m.range().end),
                end: r.end,
                level,
                marked: true,
            });
        } else if child.kind() == SyntaxKind::Label
            && child.prev_sibling().is_some_and(|h| {
                h.kind() == SyntaxKind::Heading && body(&h).is_some_and(|b| !b.is_empty())
            })
            && let Some(heading) = all.last_mut()
        {
            // It goes where the heading goes.
            heading.end = r.end;
            run = None;
        } else if child.kind() == SyntaxKind::Parbreak {
            close(&mut run, &mut all);
        } else if after_hash && is_statement(child.kind()) {
            run = None;
        } else {
            match &mut run {
                Some(run) => run.end = r.end,
                // The comments before the words are not part of the paragraph.
                None if is_comment(child.kind()) || child.kind() == SyntaxKind::Space => {}
                None => run = Some(r),
            }
        }
    }
    close(&mut run, &mut all);
    // Where the words start is looked for only near the range: it takes a walk from the
    // root, too much for each block of a long document.
    all.retain(|b| {
        let rest = &text[b.end..];
        let spaces = rest.len() - rest.trim_start_matches(' ').len();
        b.start <= range.end && range.start <= b.end + spaces + 1
    });
    for block in all.iter_mut().filter(|b| b.marked) {
        let marker_end = block.body;
        block.body = skip_markers(&root, block.start);
        // With no words, the space after the sign belongs to the end of the line.
        if marker_end == block.body && text[block.body..].starts_with(' ') {
            block.body += 1;
        }
        block.end = block.end.max(block.body);
    }
    all.retain(|b| {
        if range.is_empty() {
            // The spaces at the end of a heading or of an item are not in it for Typst.
            let rest = &text[b.end..];
            let spaces = rest.len() - rest.trim_start_matches(' ').len();
            b.start <= range.start && range.start <= b.end + spaces
        } else {
            b.start < range.end && range.start < b.end
        }
    });
    all
}

/// Whether a paragraph is only made of spaces: they have nothing to do with titles.
fn is_spacing(root: &LinkedNode, block: &Block) -> bool {
    let markup = markup_around(root, block.start);
    let mut children = markup
        .children()
        .filter(|c| block.start <= c.offset() && c.range().end <= block.end)
        .filter(|c| !matches!(c.kind(), SyntaxKind::Hash | SyntaxKind::Space))
        .peekable();
    children.peek().is_some()
        && children.all(|c| call_name(&c).is_some_and(|name| name == "v" || name == "h"))
}

/// The text whose direct part is at `pos`.
fn markup_around<'a>(root: &LinkedNode<'a>, pos: usize) -> LinkedNode<'a> {
    let mut found = root.clone();
    let mut node = root.clone();
    while let Some(child) = node
        .children()
        .find(|c| c.offset() <= pos && pos < c.range().end)
    {
        if child.kind() == SyntaxKind::Markup && child.offset() <= pos {
            found = child.clone();
        }
        if is_marked_block(child.kind()) && child.offset() == pos {
            break;
        }
        node = child;
    }
    found
}

/// Whether `text` is only signs that are not of the address before them at its end.
fn ends_address(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| "!,.:?'".contains(c))
}

/// The edits of a change, and what has been put right in the text since then.
struct Changes<'a> {
    edits: &'a [Edit],
    later: Vec<Vec<Edit>>,
}

impl<'a> Changes<'a> {
    fn new(edits: &'a [Edit]) -> Self {
        let later = Vec::new();
        Self { edits, later }
    }

    fn fixed(&mut self, mut fixes: Vec<Edit>) {
        if !fixes.is_empty() {
            fixes.sort_by_key(|f| f.range.start);
            self.later.push(fixes);
        }
    }

    /// Where a place of the old text is now, before what the edit number `i` puts there.
    fn at(&self, pos: usize, i: usize) -> usize {
        let start = shift(pos, &self.edits[..i]);
        self.later
            .iter()
            .fold(start, |pos, fixes| shift(pos, fixes))
    }

    /// Where the letter that was at a place is now.
    fn pushed(&self, pos: usize) -> usize {
        let later = self.later.iter().map(Vec::as_slice);
        std::iter::once(self.edits)
            .chain(later)
            .fold(pos, shift_after)
    }

    /// Where a place of the old text is now.
    fn now(&self, pos: usize) -> usize {
        self.at(pos, self.edits.len())
    }
}

impl std::ops::Deref for Changes<'_> {
    type Target = [Edit];

    fn deref(&self) -> &[Edit] {
        self.edits
    }
}

/// An address goes on until the next space: the command or the format that comes next to
/// one when what was in between goes away must not become a part of it.
fn swallowed(old: &Source, new: &Source, edits: &Changes) -> Vec<Edit> {
    let (old_root, root) = (LinkedNode::new(old.root()), LinkedNode::new(new.root()));
    let mut fixes = Vec::new();
    for (i, edit) in edits.iter().enumerate() {
        let end = edit.range.end;
        let sign = after(&old_root, end).is_some_and(|l| {
            l.offset() == end
                && matches!(
                    l.kind(),
                    SyntaxKind::Hash | SyntaxKind::Star | SyntaxKind::Underscore
                )
        });
        if !sign || !edit.text.is_empty() {
            continue;
        }
        let at = edits.at(edit.range.start, i);
        let Some(link) = after(&root, at)
            .filter(|l| matches!(l.kind(), SyntaxKind::Link | SyntaxKind::Error))
            .filter(|l| l.offset() < at && l.leaf_text().starts_with("http"))
            .map(|l| l.offset())
        else {
            continue;
        };
        let address = new.text()[link..at].trim_end_matches(['!', ',', '.', ':', '?', '\'']);
        let close = link + address.len();
        if address
            .split_once("://")
            .is_some_and(|(_, host)| !host.is_empty())
        {
            fixes.push(Edit::new(link..link, "#link(\""));
            fixes.push(Edit::new(close..close, "\")"));
        }
    }
    fixes
}

/// Whether the last sign of `head` is only a letter once `next` follows it: `1.5` at the
/// start of a line is not an item of a list, nor `_` a format in the middle of a name.
fn needless_escape(head: &str, next: char) -> bool {
    let mut before = head.chars().rev();
    let (sign, slash, previous) = (before.next(), before.next(), before.next());
    let letter = |c: char| c.is_alphanumeric() && c < '\u{2e80}';
    slash == Some('\\')
        && previous != Some('\\')
        && match sign {
            Some('*' | '_') => letter(next) && previous.is_some_and(letter),
            Some('.') => letter(next) && previous.is_some_and(|c| c.is_ascii_digit()),
            Some('=' | '+') => letter(next),
            // A dash.
            Some('-') => next == '-',
            _ => false,
        }
}

/// A number written before a full stop is not that of an item: the sign was there.
fn made_sign(old: &Source, new: &Source, edits: &Changes) -> Vec<Edit> {
    let old_root = LinkedNode::new(old.root());
    let root = LinkedNode::new(new.root());
    let mut fixes = Vec::new();
    for (i, edit) in edits.iter().enumerate() {
        let end = edits.at(edit.range.start, i) + edit.text.len();
        // Nor are a hyphen and a question mark that come together a hidden hyphen.
        if after(&root, end).is_some_and(|l| l.offset() < end && l.leaf_text() == "-?") {
            fixes.push(Edit::new(end..end, "\\"));
        }
        // Nor is a sign that was in the middle of a line, and now starts it or a command.
        let next = skip_spaces(new.text(), end);
        if let Some(sign) = after(&root, next).filter(|l| l.offset() == next)
            && is_marker(sign.kind())
            // Not one that this same change writes.
            && !edits[i + 1..]
                .iter()
                .any(|e| e.range.start <= edit.range.end + next - end)
            && after(&old_root, edit.range.end + next - end)
                .is_some_and(|l| l.kind() == SyntaxKind::Text)
        {
            let at = match sign.kind() {
                SyntaxKind::EnumMarker if sign.len() > 1 => sign.range().end - 1,
                _ => next,
            };
            fixes.push(Edit::new(at..at, "\\"));
        }
        // The sign that opens the bold and a slash would end a comment.
        let comment = |at: usize| {
            after(&root, at)
                .is_some_and(|l| matches!(l.kind(), SyntaxKind::Error | SyntaxKind::BlockComment))
        };
        let begin = end - edit.text.len();
        for at in [begin, end] {
            if new.text()[..at].ends_with('*')
                && new.text()[at..].starts_with('/')
                && comment(at - 1)
                && fixes.iter().all(|f: &Edit| f.range.start != at)
            {
                // A comment that was there already stays one.
                let kept = after(&old_root, edit.range.end)
                    .is_some_and(|l| is_comment(l.kind()) && l.offset() == edit.range.end);
                fixes.push(Edit::new(at..at, if kept { " " } else { "\\" }));
            }
        }
        // In the middle of a word they are letters: they stay so when the word is divided.
        let near = [
            (begin.checked_sub(1), edit.range.start.checked_sub(1)),
            (Some(end), Some(edit.range.end)),
        ];
        for (at, was) in near {
            let sign = at.and_then(|at| after(&root, at).filter(|l| l.offset() == at));
            let letter = was.and_then(|was| after(&old_root, was));
            if let (Some(sign), Some(letter)) = (sign, letter)
                // One that has no other to go with is an error.
                && sign.kind() != SyntaxKind::Text
                && matches!(sign.leaf_text().as_str(), "*" | "_")
                && letter.kind() == SyntaxKind::Text
                && was.and_then(|was| old.text().get(was..was + 1)) == Some(sign.leaf_text())
            {
                fixes.push(Edit::new(sign.offset()..sign.offset(), "\\"));
            }
        }
        // A sign that was a letter of the text stays one on a line left alone. A space is
        // how a list is started, but a term needs more.
        let start = end - edit.text.len();
        if let Some(sign) = before(&root, start)
            && is_marker(sign.kind())
            && sign.range().end == start
            && match edit.text.as_str() {
                "" => true,
                " " => is_broken_term(&sign) && !new.text()[start..].trim().is_empty(),
                text => text.starts_with(char::is_whitespace),
            }
            && before(&old_root, edit.range.start).is_some_and(|l| {
                matches!(l.kind(), SyntaxKind::Text | SyntaxKind::Shorthand)
                    && l.range().end >= edit.range.start
                    && old.text()[..edit.range.start].ends_with(sign.leaf_text().as_str())
            })
        {
            let at = match sign.kind() {
                SyntaxKind::EnumMarker if sign.len() > 1 => start - 1,
                _ => sign.offset(),
            };
            fixes.push(Edit::new(at..at, "\\"));
        }
        if !edit.text.is_empty()
            && let Some(sign) = after(&root, end)
            && is_marker(sign.kind())
            && sign.offset() < end
            && end < sign.range().end
        {
            fixes.push(Edit::new(end..end, "\\"));
        }
    }
    fixes.sort_by_key(|f| f.range.start);
    fixes.dedup();
    fixes
}

/// The range with the whole of the addresses that it starts or ends in: a format in the middle of an
/// address would be a part of it.
fn with_whole_addresses(root: &LinkedNode, mut range: Range<usize>) -> Range<usize> {
    let inside = |pos: usize| {
        after(root, pos)
            .filter(|l| l.kind() == SyntaxKind::Link && l.offset() < pos && pos < l.range().end)
    };
    if let Some(address) = inside(range.end) {
        range.end = address.range().end;
    }
    if let Some(address) = inside(range.start) {
        range.start = address.offset();
    }
    range
}

/// Whether it is the sign of a term that has no description.
fn is_broken_term(sign: &LinkedNode) -> bool {
    sign.kind() == SyntaxKind::TermMarker
        && sign
            .parent()
            .is_some_and(|item| error_count(item.get()) > 0)
}

/// What is written right after a command must not become part of it, as letters after the
/// name of a variable.
fn part_code(old: &Source, new: &Source, edits: &Changes) -> Vec<Edit> {
    let (old_root, root) = (LinkedNode::new(old.root()), LinkedNode::new(new.root()));
    let mut fixes = Vec::new();
    for (i, edit) in edits.iter().enumerate() {
        let at = edit.range.start;
        // `#emph[a].` and then a word: a field of the command.
        if old.text()[..at].ends_with('.')
            && before(&old_root, at - 1)
                .and_then(|l| syntax::code_around(&l))
                .is_some_and(|c| c.end == at - 1 && old.text()[c].starts_with('#'))
        {
            let end = edits.at(at, i);
            let word = |c: char| c.is_alphabetic() || c == '_';
            let head = &new.text()[..end];
            if head.ends_with('.') && !head.ends_with("\\.") && new.text()[end..].starts_with(word)
            {
                fixes.push(Edit::new(end - 1..end - 1, "\\"));
            }
            continue;
        }
        let Some(code) = before(&old_root, at)
            .and_then(|l| syntax::code_around(&l))
            .filter(|c| c.end == at && old.text()[c.clone()].starts_with('#'))
        else {
            continue;
        };
        let (start, end) = (edits.at(code.start, i), edits.at(at, i));
        let grown = after(&root, start + 1)
            .and_then(|l| syntax::code_around(&l))
            .is_some_and(|c| c.start == start && end < c.end);
        // The sign that was in the text stays a sign.
        if edit.text.is_empty()
            && new.text()[end..].starts_with(';')
            && after(&old_root, edit.range.end).is_some_and(|l| l.kind() == SyntaxKind::Text)
        {
            fixes.push(Edit::new(end..end, "\\"));
            continue;
        }
        // A command that is being changed is another matter, not so its words.
        let words = wrappers_at(&old_root, at - 1)
            .into_iter()
            .find(|w| w.outer == code)
            .map_or(at..at, |w| w.inner);
        let changed = edits.iter().any(|e| {
            code.start <= e.range.end
                && e.range.start < at
                && !(words.start <= e.range.start && e.range.end <= words.end)
        });
        // A sign that ends the expression is welcome.
        if grown && !changed && !new.text()[end..].starts_with(';') {
            fixes.push(Edit::new(end..end, ";"));
        }
    }
    fixes
}

/// A name such as `@fig` goes on with the letters after it: when some are written there
/// the reference becomes a command, which has an end.
fn grown_references(old: &Source, new: &Source, edits: &Changes) -> Vec<Edit> {
    let (old_root, root) = (LinkedNode::new(old.root()), LinkedNode::new(new.root()));
    let mut fixes = Vec::new();
    for (i, edit) in edits.iter().enumerate() {
        // The dot of `@fig.` is not of the name, but that of `@fig.b` is.
        let text = &old.text()[..edit.range.start];
        let at = text.trim_end_matches(['.', ':']).len();
        let Some(name) = before(&old_root, at).filter(|l| l.kind() == SyntaxKind::RefMarker) else {
            continue;
        };
        if name.range().end != at || edits[..i].iter().any(|e| name.offset() < e.range.end) {
            continue;
        }
        let (start, end) = (edits.at(name.offset(), i), edits.at(at, i));
        if after(&root, start)
            .is_some_and(|l| l.kind() == SyntaxKind::RefMarker && l.range().end > end)
        {
            let code = format!("#ref(<{}>)", &new.text()[start + 1..end]);
            fixes.push(Edit::new(start..end, code));
        }
    }
    fixes
}

/// The label of a heading is after all of its words, also of the ones just added.
fn label_last(old: &Source, new: &Source, edits: &Changes) -> Vec<Edit> {
    let root = LinkedNode::new(new.root());
    let mut fixes: Vec<Edit> = Vec::new();
    for (i, edit) in edits.iter().enumerate() {
        let at = edits.at(edit.range.start, i);
        // Also of a paragraph that has just become a heading.
        let sign = !old.text()[edit.range.clone()].contains('=')
            && edit.text.starts_with('=')
            && edit.text.ends_with("= ");
        let tail = match sign {
            true => after(&root, at)
                .and_then(|l| ancestor(&l, |k| k == SyntaxKind::Heading))
                .and_then(|h| label_of_heading(&root, h.range().end)),
            false => label_of_heading(&root, at).filter(|t| t.end == at),
        };
        let Some(tail) = tail else {
            continue;
        };
        // Up to the end of the command that the heading is in.
        let limit = after(&root, tail.start)
            .and_then(|l| l.parent().map(|p| p.range().end))
            .filter(|end| *end >= tail.end)
            .unwrap_or(new.text().len());
        let line = &new.text()[tail.end..limit];
        let rest = &line[..line.find('\n').unwrap_or(line.len())];
        if !rest.trim().is_empty() && !fixes.iter().any(|f| f.range == tail) {
            let end = tail.end + rest.trim_end().len();
            // A name such as `@fig` does not go on with the word that comes after it now.
            if let Some(name) = before(&root, tail.start)
                .filter(|l| l.kind() == SyntaxKind::RefMarker && l.range().end == tail.start)
                && rest.starts_with(|c: char| c.is_alphanumeric())
            {
                let code = format!("#ref(<{}>)", &name.leaf_text()[1..]);
                fixes.push(Edit::new(name.range(), code));
            }
            // Nor does the sign of a format end it before a letter.
            let broken = before(&root, tail.start)
                .is_some_and(|l| l.kind() == SyntaxKind::Linebreak && l.range().end == tail.start);
            let format = broken && !rest.starts_with(' ')
                || new.text()[..tail.start].ends_with(['*', '_'])
                    && rest.starts_with(|c: char| c.is_alphanumeric());
            fixes.push(Edit::new(tail.clone(), if format { " " } else { "" }));
            fixes.push(Edit::new(end..end, &new.text()[tail]));
        }
    }
    fixes
}

/// The label of the heading at `pos` with the space before, if `pos` is there.
fn label_of_heading(root: &LinkedNode, pos: usize) -> Option<Range<usize>> {
    let label = [before(root, pos), after(root, pos)]
        .into_iter()
        .flatten()
        .find_map(|leaf| match leaf.kind() {
            SyntaxKind::Label if leaf.parent_kind() == Some(SyntaxKind::Markup) => Some(leaf),
            SyntaxKind::Space => {
                after(root, leaf.range().end).filter(|l| l.kind() == SyntaxKind::Label)
            }
            _ => None,
        })?;
    // It is next to the heading, not in it.
    let heading = label
        .prev_sibling()
        .filter(|h| h.kind() == SyntaxKind::Heading && body(h).is_some_and(|b| !b.is_empty()))?;
    // A space more is one just typed, before the next word.
    let start = heading.range().end.max(label.offset() - 1);
    let tail = start..label.range().end;
    (tail.start <= pos && pos <= tail.end).then_some(tail)
}

/// The label at `pos` of a heading, or of the words that it ends, with the space before:
/// it is not on the page, and the arrows go past it.
fn label_to_pass(root: &LinkedNode, pos: usize) -> Option<Range<usize>> {
    if let Some(tail) = label_of_heading(root, pos) {
        return Some(tail);
    }
    let label = [before(root, pos), after(root, pos)]
        .into_iter()
        .flatten()
        .find_map(|leaf| match leaf.kind() {
            SyntaxKind::Label => Some(leaf),
            SyntaxKind::Space => after(root, leaf.range().end),
            _ => None,
        })
        .filter(|l| l.kind() == SyntaxKind::Label && l.parent_kind() == Some(SyntaxKind::Markup))?;
    let space = before(root, label.offset())
        .filter(|l| l.kind() == SyntaxKind::Space && !l.leaf_text().contains('\n'));
    let start = space.map_or(label.offset(), |l| l.offset());
    let words = before(root, start).is_some_and(|l| l.kind() == SyntaxKind::Text);
    let end = label.range().end;
    let last = after(root, end)
        .is_none_or(|l| l.kind() == SyntaxKind::RightBracket || l.leaf_text().starts_with('\n'));
    (words && start <= pos && pos <= end && last).then_some(start..end)
}

/// The addresses written in the text that an edit has left with a bracket too few or too
/// many, as signs.
fn broken_addresses(old: &Source, new: &Source, edits: &Changes) -> Vec<Edit> {
    let old_root = LinkedNode::new(old.root());
    let root = LinkedNode::new(new.root());
    let mut fixes: Vec<Edit> = Vec::new();
    for (i, edit) in edits.iter().enumerate() {
        let start = edits.at(edit.range.start, i);
        let line = new.text()[..start].rfind('\n').map_or(0, |at| at + 1);
        let end = start + edit.text.len();
        // What was not in the address before, such as a command after it, is not text.
        let known = before(&old_root, edit.range.start.max(1))
            .filter(|l| l.kind() == SyntaxKind::Link && l.range().end > edit.range.end)
            .map_or(end, |l| edits.now(l.range().end));
        let mut leaf = after(&root, line);
        while let Some(l) = leaf.filter(|l| l.offset() <= end) {
            let words = l.leaf_text();
            let address = words.starts_with("http://") || words.starts_with("https://");
            let near = l.range().end >= start || new.text()[l.range().end..start].trim().is_empty();
            if l.kind() == SyntaxKind::Error
                && near
                && (address || words == "]")
                && fixes.iter().all(|f| f.range.start != l.offset())
            {
                let range = l.offset()..l.range().end.min(known.max(l.offset() + 1));
                fixes.push(Edit::new(range.clone(), escape_all(&new.text()[range])));
            }
            leaf = after(&root, l.range().end.max(l.offset() + 1));
        }
    }
    fixes.sort_by_key(|f| f.range.start);
    fixes
}

/// Square brackets in the text go in pairs: the ones that lose the other, or that would
/// pair with the end of a command, are written as signs.
fn unpaired(old: &Source, new: &Source, edits: &Changes) -> Vec<Edit> {
    let touched =
        |range: &Range<usize>| touches(edits.edits, &(range.start..range.end.saturating_add(1)));
    // Usually there are none, and it does not have to look through the document again.
    let kept = std::cell::LazyCell::new(|| pairs(&LinkedNode::new(new.root()), &|_| true));
    let mut fixes = Vec::new();
    for (open, close) in pairs(&LinkedNode::new(old.root()), &touched) {
        if !touched(&(open..close)) {
            continue;
        }
        let place = |at: usize| {
            let gone = edits
                .iter()
                .any(|e| e.range.start <= at && at < e.range.end);
            (!gone).then(|| edits.now(at))
        };
        let (a, b) = (place(open), place(close));
        if let (Some(a), Some(b)) = (a, b)
            && kept.contains(&(a, b))
        {
            continue;
        }
        for (at, sign) in [(a, '['), (b, ']')] {
            if let Some(at) = at
                && new.text()[at..].starts_with(sign)
                && !new.text()[..at].ends_with('\\')
            {
                fixes.push(Edit::new(at..at + 1, format!("\\{sign}")));
            }
        }
    }
    fixes.sort_by_key(|e| e.range.start);
    fixes
}

/// The cells copied from a spreadsheet: lines with the same number of tabs.
fn spreadsheet(text: &str) -> Option<Vec<Vec<&str>>> {
    let rows: Vec<Vec<&str>> = text
        .trim_end_matches(['\n', '\r'])
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    let columns = rows.first()?.len();
    let list = |row: &Vec<&str>| list_item(&row.join("\t")).is_some() || row[0].trim().is_empty();
    (columns > 1
        && rows.iter().all(|row| row.len() == columns)
        && !(columns == 2 && rows.iter().all(list))
        // A line with a tab in it is only a line.
        && rows.len() > 1)
        .then_some(rows)
}

/// The sign and the words of a line that other programs write for an item of a list. All
/// numbers have the same sign.
fn list_item(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    let end = line.find(char::is_whitespace)?;
    let (sign, rest) = line.split_at(end);
    let number = sign
        .strip_suffix(['.', ')'])
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    let known = match rest.starts_with('\t') {
        true => number || ["o", "-", "–", "·", "*", "§"].contains(&sign),
        false => false,
    };
    let bullet = ["•", "◦", "▪", "‣", "●", "○", "■", "\u{f0b7}", "\u{f0a7}"].contains(&sign);
    let words = rest.trim_start();
    ((known || bullet) && !words.is_empty()).then_some((if number { "1" } else { sign }, words))
}

/// Part of a text can have only one bracket of a pair, which would be a mistake by itself:
/// it is written as a sign.
fn with_paired_brackets(part: &str) -> String {
    let source = Source::detached(part);
    if error_count(source.root()) == 0 {
        return part.to_owned();
    }
    let mut open = Vec::new();
    let mut alone = Vec::new();
    for child in LinkedNode::new(source.root()).children() {
        match child.leaf_text().as_str() {
            "[" => open.push(child.offset()),
            "]" if open.pop().is_none() => alone.push(child.offset()),
            _ => {}
        }
    }
    alone.extend(open);
    alone.sort_unstable();
    let mut text = part.to_owned();
    for at in alone.into_iter().rev() {
        text.insert(at, '\\');
    }
    text
}

/// The square brackets written in the text, each with the one that closes it.
fn pairs(root: &LinkedNode, near: &dyn Fn(&Range<usize>) -> bool) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(node) = stack.pop() {
        let mut open = Vec::new();
        for child in node.children() {
            if child.kind() == SyntaxKind::Text && child.len() == 1 {
                match child.leaf_text().as_str() {
                    "[" => open.push(child.offset()),
                    "]" => found.extend(open.pop().map(|start| (start, child.offset()))),
                    _ => {}
                }
            } else if child.children().len() > 0 && near(&child.range()) {
                stack.push(child);
            }
        }
    }
    found
}

/// When a deletion at `at` joined two paragraphs and one of them is aligned: the second
/// takes the alignment of the first.
fn join_aligned(source: &Source, at: usize) -> Vec<Edit> {
    let root = LinkedNode::new(source.root());
    let text = source.text();
    // A table or the like, or a rule, stays in a paragraph of its own.
    let mut out = at;
    while let Some(w) = closed_at(&root, out).filter(|w| w.outer.end > out) {
        out = w.outer.end;
    }
    let statement = after(&root, out)
        .filter(|l| l.kind() == SyntaxKind::Hash && l.offset() == out)
        .and_then(|_| after(&root, out + 1))
        .is_some_and(|l| l.parent_kind().is_some_and(is_statement) && l.offset() == out + 1);
    let block = statement || starts_block(&root, out);
    if block && !starts_line(&root, out) && !text[..out].ends_with('\n') {
        return vec![Edit::new(out..out, "\n\n")];
    }
    if is_after_block(&root, at) && !ends_line(&root, at) {
        return vec![Edit::new(at..at, "\n\n")];
    }
    let is_align = |w: &Wrapper| {
        ["#align(", "#par("]
            .iter()
            .any(|head| text[w.outer.start..].starts_with(head))
    };
    // The caret side of the deletion can be in or out of the brackets.
    let left = [ending_at(&root, at), closed_at(&root, at)]
        .into_iter()
        .flatten()
        .find(is_align);
    let from = left.as_ref().map_or(at, |w| w.outer.end);
    let right = starting_at(&root, from).filter(is_align);
    let mut edits = Vec::new();
    if left.is_none() && (right.is_none() || starts_line(&root, at)) {
        return edits;
    }
    if let Some(w) = &left {
        // Nor does what follows an aligned image go next to it.
        if is_after_block(&root, w.inner.end) && !ends_line(&root, w.outer.end) {
            return vec![Edit::new(w.outer.end..w.outer.end, "\n\n")];
        }
        if ends_line(&root, w.outer.end) || text[w.outer.end..].starts_with('\n') {
            return edits;
        }
        edits.push(Edit::new(w.inner.end..w.outer.end, ""));
        if right.is_none() {
            let rest = &text[w.outer.end..];
            let end = rest.find("\n\n").unwrap_or(rest.trim_end().len());
            // Not over the end of the text around.
            let limit = after(&root, w.outer.start)
                .and_then(|hash| Some(hash.parent()?.range().end))
                .unwrap_or(text.len());
            let end = (w.outer.end + end).min(limit);
            edits.push(Edit::new(end..end, "]"));
        }
    }
    if let Some(w) = &right {
        let head = &text[w.outer.start..w.inner.start];
        let same = left
            .as_ref()
            .is_some_and(|l| &text[l.outer.start..l.inner.start] == head);
        edits.push(Edit::new(w.outer.start..w.inner.start, ""));
        if !same {
            let close = if left.is_some() { "]" } else { "" };
            match text[w.inner.clone()].find("\n\n") {
                Some(i) => {
                    let i = w.inner.start + i;
                    edits.push(Edit::new(i..i + 2, format!("{close}\n\n{head}")));
                }
                None => edits.push(Edit::new(w.inner.end..w.outer.end, close)),
            }
        }
    }
    if edits.is_empty() {
        return edits;
    }
    // `*` and `_` do not work between letters: functions do.
    let inner = left.as_ref().map_or(at, |w| w.inner.end);
    let start = right.as_ref().map_or(from, |w| w.inner.start);
    let marks = [ending_at(&root, inner), starting_at(&root, start)];
    for w in marks.into_iter().flatten() {
        if let Some(style) = w.style.filter(|_| !text[w.outer.start..].starts_with('#')) {
            let open = format!("#{}[", style.function());
            edits.push(Edit::new(w.outer.start..w.inner.start, open));
            edits.push(Edit::new(w.inner.end..w.outer.end, "]"));
        }
    }
    edits.sort_by_key(|e| (e.range.start, e.range.end));
    edits
}

/// When a deletion at `at` put two texts with the same formats side by side: they become
/// one.
fn join_formats(source: &Source, at: usize) -> Vec<Edit> {
    let root = LinkedNode::new(source.root());
    let open = |w: &Wrapper| &source.text()[w.outer.start..w.inner.start];
    let is_format = |w: &Wrapper| w.style.is_some() || open(w).starts_with("#text(");
    let mut between = at..at;
    while let Some(left) = ending_at(&root, between.start).filter(is_format)
        && let Some(right) = starting_at(&root, between.end)
        && open(&left) == open(&right)
        && !left.inner.is_empty()
        && !right.inner.is_empty()
    {
        between = left.inner.end..right.inner.start;
    }
    match between.is_empty() {
        true => Vec::new(),
        false => vec![Edit::new(between, "")],
    }
}

/// Whether the leaf is the last of an expression that is in the text.
fn ends_code(leaf: &LinkedNode) -> bool {
    let end = leaf.range().end;
    let mut node = leaf.clone();
    while let Some(parent) = node.parent().cloned() {
        if parent.kind() == SyntaxKind::Markup {
            return node.kind() != SyntaxKind::Text;
        }
        if parent.range().end != end {
            return false;
        }
        node = parent;
    }
    false
}

/// The markup of the content block that opens right before `pos`.
fn markup_at<'a>(root: &LinkedNode<'a>, pos: usize) -> Option<LinkedNode<'a>> {
    let bracket = before(root, pos).filter(|l| l.kind() == SyntaxKind::LeftBracket)?;
    body_of_block(bracket.parent()?)
}

fn body_of_block<'a>(block: &LinkedNode<'a>) -> Option<LinkedNode<'a>> {
    block.children().find(|c| c.kind() == SyntaxKind::Markup)
}

/// The content of the call that is all there is in a range, if it has one of these names.
fn holder<'a>(
    root: &LinkedNode<'a>,
    range: Range<usize>,
    names: &[&str],
) -> Option<(LinkedNode<'a>, Range<usize>)> {
    let call = ancestor_call(&node_after(root, range.start + 1)?, range.start + 1)?;
    let named = call_name(&call).is_some_and(|name| names.contains(&name.as_str()));
    if !named || code_end(&call) != range.end {
        return None;
    }
    let block = call.children().next_back()?.children().next_back()?;
    let block = Some(block).filter(|b| b.kind() == SyntaxKind::ContentBlock && is_closed(b))?;
    let inner = block.offset() + 1..block.range().end - 1;
    Some((body_of_block(&block)?, inner))
}

/// The place in the words of a command that is next to `pos`.
fn nearest(text: &str, words: Range<usize>, pos: usize) -> Range<usize> {
    let inner = &text[words.clone()];
    let start = words.end - inner.trim_start().len();
    let end = words.start + inner.trim_end().len();
    let pos = pos.clamp(start.min(end), end);
    pos..pos
}

/// The paragraphs of some blocks, also of those that are in the command of an alignment, of
/// columns, of a quote or of a title across the page. Beside the command, with only the
/// caret, it is the paragraph next to it.
fn inside_of(text: &str, root: &LinkedNode, found: Vec<Block>, range: &Range<usize>) -> Vec<Block> {
    let names = ["align", "columns", "quote", "place"];
    let inside = |block: Block| {
        let inner = holder(root, block.start..block.end, &names)
            .map(|(markup, words)| {
                let words = if range.is_empty() {
                    nearest(text, words, range.start)
                } else {
                    words
                };
                blocks(text, &markup, &words)
            })
            .filter(|inner| !inner.is_empty());
        inner.map_or_else(|| vec![block], |inner| inside_of(text, root, inner, range))
    };
    found.into_iter().flat_map(inside).collect()
}

/// The alignment command the block consists of.
fn aligned(root: &LinkedNode, block: &Block) -> Option<Wrapper> {
    let call = after(root, block.start + 1)?.parent()?.clone();
    (call_name(&call).as_deref() == Some("align")).then_some(())?;
    wrapper(&call).filter(|w| w.outer == (block.start..block.end))
}

/// Whether the markup is the content of a character style, such as `#text(..)[..]`.
fn in_character_style(markup: &LinkedNode) -> bool {
    let call = markup
        .parent()
        .and_then(|block| block.parent())
        .and_then(|args| args.parent());
    call.is_some_and(|call| {
        wrapper(call).is_some()
            && !matches!(
                call_name(call).as_deref(),
                Some("align" | "par" | "block" | "box")
            )
    })
}

/// The `\\` before the open bracket in the address that ends `head`, if a closed one would
/// make it a part of the address.
fn bracket_in_address(head: &str) -> Option<usize> {
    let start = head.rfind("https://").max(head.rfind("http://"))?;
    let sign = start + head[start..].rfind("\\(")?;
    let address = format!("{}{})", &head[start..sign], &head[sign + 1..]);
    let source = Source::detached(address.as_str());
    let mut parts = source.root().children();
    let whole = parts.next()?.kind() == SyntaxKind::Link && parts.next().is_none();
    whole.then_some(sign)
}

/// Writes a character so that Typst shows it as it is. `line` is what precedes it.
fn escape(ch: char, line: &str, in_link: bool, after_code: bool) -> String {
    // Brackets in an address must be in pairs, and are written one at a time.
    if in_link && (ch.is_ascii_alphanumeric() || "!#$%&*+,-./:;=?@_~'".contains(ch)) {
        return ch.to_string();
    }
    if in_link && ch == '(' {
        return "\\(".to_owned();
    }
    let start = line.trim_start();
    let needed = match ch {
        '\\' | '*' | '_' | '#' | '$' | '`' | '<' | '@' | '~' | '[' | ']' => true,
        '=' => start.chars().all(|c| c == '='),
        // Together they are a hyphen that is not seen.
        '?' => line.ends_with('-'),
        '-' | '+' => start.is_empty(),
        '/' => {
            start.is_empty()
                || (line.ends_with('/') && !line.ends_with("https:/") && !line.ends_with("http:/"))
        }
        '.' if after_code => true,
        '.' => !start.is_empty() && start.chars().all(|c| c.is_ascii_digit()),
        '(' | ';' => after_code,
        _ => false,
    };
    if needed {
        format!("\\{ch}")
    } else if after_code
        && (ch.is_alphanumeric() || ch == '-')
        && line.ends_with(|c: char| c.is_alphanumeric())
    {
        format!(";{ch}")
    } else {
        ch.to_string()
    }
}

/// The Typst text of a selection, closing what is only partly selected.
fn collect_fragment(text: &str, node: &LinkedNode, range: &Range<usize>, out: &mut String) {
    let Some(markup) = body(node) else { return };
    let children: Vec<_> = markup.children().collect();
    let mut i = 0;
    while i < children.len() {
        let mut r = children[i].range();
        let mut target = &children[i];
        i += 1;
        if target.kind() == SyntaxKind::Hash
            && let Some(expr) = children.get(i)
        {
            i += 1;
            r.end = code_end(expr);
            target = expr;
            if r.end > expr.range().end {
                i += 1;
            }
        }
        if r.end <= range.start || r.start >= range.end || r.is_empty() {
            continue;
        }
        let covered = range.start <= r.start && r.end <= range.end;
        if covered && is_statement(target.kind()) {
            if children.get(i).is_some_and(|next| next.kind().is_trivia()) {
                i += 1;
            }
            continue;
        }
        if covered {
            out.push_str(&text[r]);
        } else if target.kind() == SyntaxKind::Link && r.start < range.start {
            // The rest of an address is only words, with signs that were not Typst's.
            out.push_str(&escape_all(&text[range.start..r.end.min(range.end)]));
        } else if is_textual(target) || target.kind().is_trivia() {
            out.push_str(&text[r.start.max(range.start)..r.end.min(range.end)]);
        } else if let Some(w) = wrapper(target) {
            let mut inner = String::new();
            collect_fragment(text, target, range, &mut inner);
            // What is all in a box does not take the box with it.
            let boxed = ["block", "box", "pad", "rect"]
                .iter()
                .any(|name| call_name_is(target, name));
            // Nor do some words of a paragraph take its alignment.
            let some = range.start > w.inner.start || range.end < w.inner.end;
            let aligned = ["align", "par"].iter().any(|n| call_name_is(target, n));
            let words = aligned && some && !text[range.clone()].contains("\n\n");
            if (boxed || words) && w.inner.start <= range.start && range.end <= w.inner.end {
                out.push_str(&inner);
                continue;
            }
            // Typst wants no spaces next to the delimiters.
            let words = inner.trim();
            if words.is_empty() {
                out.push_str(&inner);
            } else {
                let lead = inner.len() - inner.trim_start().len();
                out.push_str(&inner[..lead]);
                // A line break at the end would hide the sign that closes the format.
                let signs = words.len() - words.trim_end_matches('\\').len();
                let (own, end) = words.split_at(words.len() - signs % 2);
                if !own.trim().is_empty() {
                    out.push_str(&text[w.outer.start..w.inner.start]);
                    out.push_str(own.trim_end());
                    out.push_str(&text[w.inner.end..w.outer.end]);
                }
                if !end.is_empty() {
                    out.push_str(if own.trim().is_empty() { end } else { " \\" });
                }
                out.push_str(&inner[lead + words.len()..]);
            }
        } else if is_marked_block(target.kind()) {
            if range.start <= r.start
                && let Some(b) = body(target)
            {
                out.push_str(&text[r.start..b.offset().min(range.end)]);
            }
            let Some((colon, description)) = description(target) else {
                collect_fragment(text, target, range, out);
                continue;
            };
            collect_fragment(text, target, range, out);
            if range.start <= colon && colon < range.end {
                out.push_str(&text[colon..description.offset().min(range.end)]);
            }
            collect_fragment(text, &description, range, out);
        } else {
            for content in contents(target) {
                let mut inner = String::new();
                collect_fragment(text, &content, range, &mut inner);
                if !inner.is_empty() {
                    if !out.is_empty() {
                        out.push_str("\n\n");
                    }
                    out.push_str(&inner);
                }
            }
        }
    }
}

/// Collects the text in `range`, with spaces where words end.
fn words_of(node: &LinkedNode, range: &Range<usize>, out: &mut String) {
    if node.range().end <= range.start || range.end <= node.offset() {
        return;
    }
    match node.kind() {
        SyntaxKind::Text | SyntaxKind::Link | SyntaxKind::Escape | SyntaxKind::SmartQuote => {
            let from = range.start.max(node.offset()) - node.offset();
            let to = range.end.min(node.range().end) - node.offset();
            out.push_str(&node.leaf_text()[from..to]);
        }
        SyntaxKind::Shorthand => out.push_str(node.leaf_text()),
        SyntaxKind::Equation => out.push(' '),
        SyntaxKind::Space | SyntaxKind::Parbreak | SyntaxKind::Linebreak => out.push(' '),
        _ => {
            // Bold or coloured letters are in the same word as those around them.
            let apart = matches!(
                node.kind(),
                SyntaxKind::FuncCall
                    | SyntaxKind::ContentBlock
                    | SyntaxKind::Heading
                    | SyntaxKind::ListItem
                    | SyntaxKind::EnumItem
                    | SyntaxKind::TermItem
            ) && wrapper(node).is_none()
                && !(node.kind() == SyntaxKind::ContentBlock
                    && node
                        .parent()
                        .and_then(|args| args.parent())
                        .is_some_and(|call| wrapper(call).is_some()));
            if apart {
                out.push(' ');
            }
            for child in node.children() {
                words_of(&child, range, out);
            }
            if apart {
                out.push(' ');
            }
        }
    }
}

/// What a person sees of some Typst text; code is left as code.
fn plain_text(node: &LinkedNode, out: &mut String) {
    let Some(markup) = body(node) else { return };
    let mut hash = false;
    for child in markup.children() {
        let after_hash = std::mem::take(&mut hash);
        match child.kind() {
            SyntaxKind::Hash => hash = true,
            SyntaxKind::Text | SyntaxKind::Link | SyntaxKind::SmartQuote => {
                out.push_str(child.leaf_text());
            }
            SyntaxKind::Escape => match child.cast::<ast::Escape>() {
                Some(escape) => out.push(escape.get()),
                None => out.push_str(child.leaf_text()),
            },
            SyntaxKind::Shorthand => match child.cast::<ast::Shorthand>() {
                Some(shorthand) => out.push(shorthand.get()),
                None => out.push_str(child.leaf_text()),
            },
            SyntaxKind::Space => {
                let next = child
                    .next_sibling()
                    .is_some_and(|n| is_marked_block(n.kind()));
                let previous = child
                    .prev_sibling()
                    .is_some_and(|p| is_marked_block(p.kind()));
                let breaks = child.leaf_text().contains('\n');
                out.push(if breaks && (next || previous) {
                    '\n'
                } else {
                    ' '
                });
            }
            SyntaxKind::Parbreak => out.push_str("\n\n"),
            SyntaxKind::Linebreak => {
                out.truncate(out.trim_end_matches(' ').len());
                out.push('\n');
            }
            SyntaxKind::ListItem | SyntaxKind::EnumItem | SyntaxKind::TermItem => {
                if let Some(marker) = child.children().find(|c| is_marker(c.kind())) {
                    out.push_str(marker.leaf_text());
                    out.push(' ');
                }
                plain_text(&child, out);
                if let Some((_, description)) = description(&child) {
                    out.push_str(": ");
                    plain_text(&description, out);
                }
            }
            _ if wrapper(&child).is_some() || child.kind() == SyntaxKind::Heading => {
                plain_text(&child, out);
            }
            // What another program could not show is left out.
            _ if after_hash
                && matches!(
                    call_name(&child).as_deref(),
                    Some("pagebreak" | "colbreak" | "footnote" | "outline" | "bibliography" | "v")
                ) => {}
            _ if after_hash && call_name(&child).as_deref() == Some("h") => out.push(' '),
            kind if is_comment(kind) || kind == SyntaxKind::Semicolon => {}
            _ if after_hash && is_block_call(&child) => {
                // Cells side by side, as spreadsheets want them.
                let cells: Vec<_> = contents(&child)
                    .iter()
                    .map(|cell| {
                        let mut words = String::new();
                        plain_text(cell, &mut words);
                        words.replace('\n', " ")
                    })
                    .collect();
                let columns = tables::columns(&child).unwrap_or(1);
                let rows: Vec<_> = cells.chunks(columns).map(|row| row.join("\t")).collect();
                out.push_str(&rows.join("\n"));
            }
            _ => {
                if after_hash {
                    out.push('#');
                }
                out.push_str(&child.full_text());
            }
        }
    }
}

/// `*` and `_` do not work between letters: at the edges uses the functions instead.
fn keep_marks(text: &str, left: Option<char>, right: Option<char>) -> String {
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    let wordy = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let mut edits = Vec::new();
    for style in [Style::Bold, Style::Italic] {
        for w in styled_nodes(&root, style) {
            let first = w.outer.start == 0 && wordy(left);
            let last = w.outer.end == text.len() && wordy(right);
            if (first || last) && !text[w.outer.start..].starts_with('#') {
                let open = format!("#{}[", style.function());
                edits.push(Edit::new(w.outer.start..w.inner.start, open));
                edits.push(Edit::new(w.inner.end..w.outer.end, "]"));
            }
        }
    }
    edits.sort_by_key(|e| e.range.start);
    let mut source = source.clone();
    apply(&mut source, &edits);
    source.text().to_owned()
}

fn apply(source: &mut Source, edits: &[Edit]) {
    for edit in edits.iter().rev() {
        source.edit(edit.range.clone(), &edit.text);
    }
}

/// Where `pos` ends up after the edits; insertions exactly at `pos` go before it.
fn shift(pos: usize, edits: &[Edit]) -> usize {
    let mut delta = 0isize;
    for e in edits {
        if e.range.start >= pos && !(e.range.start == pos && e.range.is_empty()) {
            break;
        }
        if pos < e.range.end {
            return (e.range.start as isize + delta) as usize + e.text.len();
        }
        delta += e.text.len() as isize - e.range.len() as isize;
    }
    (pos as isize + delta) as usize
}

/// Like [`shift`], but insertions exactly at `pos` go after it.
fn shift_end(pos: usize, edits: &[Edit]) -> usize {
    let before: Vec<Edit> = edits
        .iter()
        .filter(|e| !(e.range.start == pos && e.range.is_empty()))
        .cloned()
        .collect();
    shift(pos, &before)
}

/// Where a range is after the steps of [`Document::commit_steps`].
fn moved(range: &Range<usize>, steps: &[Vec<Edit>]) -> Range<usize> {
    steps.iter().fold(range.clone(), |r, edits| {
        shift(r.start, edits)..shift_end(r.end, edits)
    })
}

/// Position of the character that was at `pos`: insertions at `pos` push it.
fn shift_after(pos: usize, edits: &[Edit]) -> usize {
    let delta: isize = edits
        .iter()
        .filter(|e| e.range.end <= pos)
        .map(|e| e.text.len() as isize - e.range.len() as isize)
        .sum();
    (pos as isize + delta) as usize
}

fn difference<'a>(old: &'a str, new: &'a str) -> (usize, &'a str, &'a str) {
    let mut start = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = old[start..]
        .bytes()
        .rev()
        .zip(new[start..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - end) || !new.is_char_boundary(new.len() - end) {
        end -= 1;
    }
    (
        start,
        &old[start..old.len() - end],
        &new[start..new.len() - end],
    )
}

fn error_count(root: &SyntaxNode) -> usize {
    if !root.diagnosis().errors {
        0
    } else {
        root.errors_and_warnings().0.len()
    }
}

fn ancestor<'a>(
    leaf: &LinkedNode<'a>,
    test: impl Fn(SyntaxKind) -> bool,
) -> Option<LinkedNode<'a>> {
    let mut node = Some(leaf.clone());
    while let Some(n) = node {
        if test(n.kind()) {
            return Some(n);
        }
        // Items outside of the content block we are in do not count.
        if n.kind() == SyntaxKind::ContentBlock {
            return None;
        }
        node = n.parent().cloned();
    }
    None
}

fn is_number(sign: &str) -> bool {
    sign.chars().all(|c| c.is_ascii_digit())
}

/// Where to write in the items of a list that have nothing in them: after the space that
/// follows the sign, without which it would not be one any more.
fn empty_items(text: &str, node: &LinkedNode, out: &mut Vec<usize>) {
    for child in node.children() {
        if ListKind::of(child.kind()).is_some()
            && body(&child).is_none_or(|b| b.range().is_empty())
            && let Some(marker) = child.children().find(|c| is_marker(c.kind()))
        {
            let end = marker.range().end;
            if text[end..].starts_with(' ') {
                out.push(end + 1);
            }
        } else {
            empty_items(text, &child, out);
        }
    }
}

/// The leaf before `pos`; at the end of a line, the one before the spaces just typed: for
/// Typst they are not part of the item or of the heading any more.
fn before_blank<'a>(root: &LinkedNode<'a>, pos: usize) -> Option<LinkedNode<'a>> {
    let left = before(root, pos)?;
    let blank = matches!(left.kind(), SyntaxKind::Space | SyntaxKind::Parbreak)
        && left.leaf_text()[..pos - left.offset()]
            .chars()
            .all(|c| c == ' ');
    match blank {
        true if marker_before(root, &left).is_none() => before(root, left.offset()),
        _ => Some(left),
    }
}

/// Like [`ancestor`], also when the leaf is in coloured words or in a link.
fn block_around<'a>(
    leaf: &LinkedNode<'a>,
    test: impl Fn(SyntaxKind) -> bool,
) -> Option<LinkedNode<'a>> {
    let mut node = Some(leaf.clone());
    while let Some(n) = node {
        if test(n.kind()) {
            return Some(n);
        }
        let call = n.parent().and_then(|args| args.parent());
        let format = |call: &LinkedNode| {
            wrapper(call).is_some_and(|w| w.style.is_some())
                || ["text", "link"].iter().any(|name| call_name_is(call, name))
        };
        if n.kind() == SyntaxKind::ContentBlock && !call.is_some_and(format) {
            return None;
        }
        node = n.parent().cloned();
    }
    None
}

/// From a marker (or right before it) to the start of the block's text.
fn skip_markers(root: &LinkedNode, mut pos: usize) -> usize {
    while let Some(leaf) = after(root, pos) {
        let after_marker = marker_before(root, &leaf).is_some();
        let blank = leaf.kind() == SyntaxKind::Space && !leaf.leaf_text().contains('\n');
        if is_marker(leaf.kind()) || (blank && after_marker) {
            pos = leaf.range().end;
        } else {
            break;
        }
    }
    pos
}

fn is_transparent(node: &LinkedNode) -> bool {
    matches!(node.kind(), SyntaxKind::Markup)
        || is_marked_block(node.kind())
        || wrapper(node).is_some()
}

/// Offset of the first editable text, also inside functions but not inside rules.
fn first_text(node: &LinkedNode) -> Option<usize> {
    for child in node.children() {
        if is_textual(&child) {
            return Some(child.offset());
        }
        if let Some(w) = wrapper(&child) {
            return first_text(&child).or(Some(w.inner.start));
        }
        if is_statement(child.kind()) {
            continue;
        }
        if child.kind() == SyntaxKind::Raw {
            if let Some(start) = raw::first_place(&child) {
                return Some(start);
            }
            continue;
        }
        if matches!(child.kind(), SyntaxKind::Equation | SyntaxKind::Ref)
            && !child
                .cast::<ast::Equation>()
                .is_some_and(|formula| formula.block())
        {
            return Some(child.offset());
        }
        if call_name_is(&child, "footnote") {
            // Before its number.
            return Some(child.offset() - 1);
        }
        let found = if is_transparent(&child) {
            first_text(&child)
        } else {
            contents(&child).iter().find_map(first_text)
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Whether one more slash would make an address of it.
fn line_before_address(head: &str) -> bool {
    head.ends_with("http:/") || head.ends_with("https:/")
}

/// Where the code a text starts with ends.
fn end_of_code(text: &str) -> Option<usize> {
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    code_around(&after(&root, 0)?).map(|code| code.end)
}

/// The first thing of the document that is not a rule.
fn first_shown<'a>(root: &LinkedNode<'a>) -> Option<LinkedNode<'a>> {
    root.children().find(|child| {
        let kind = child.kind();
        !(kind.is_trivia()
            || matches!(kind, SyntaxKind::Hash | SyntaxKind::Semicolon)
            || is_statement(kind))
    })
}

/// Whether a table or the like starts a line at `pos`.
fn opens_block(root: &LinkedNode, pos: usize) -> bool {
    after(root, pos).is_some_and(|l| l.kind() == SyntaxKind::Hash)
        && starts_line(root, pos)
        && after(root, pos + 1)
            .and_then(|l| ancestor_call(&l, pos + 1))
            .is_some_and(|c| is_block_call(&c))
}

/// Whether the leaf ends something that is in a line, like a letter: a note, a formula, a
/// reference, words of code. The paragraph below can join it.
fn ends_in_line(text: &str, leaf: &LinkedNode) -> bool {
    let end = leaf.range().end;
    let mut node = Some(leaf.clone());
    while let Some(n) = node.filter(|n| n.range().end == end) {
        let words = &text[n.range()];
        let found = match n.kind() {
            SyntaxKind::Raw => !words.contains('\n') && !words.starts_with("```"),
            SyntaxKind::Equation => {
                !words[1..].starts_with(char::is_whitespace)
                    || !words[..words.len() - 1].ends_with(char::is_whitespace)
            }
            SyntaxKind::Ref => true,
            SyntaxKind::FuncCall => ["footnote", "cite", "ref", "h"]
                .iter()
                .any(|name| call_name_is(&n, name)),
            SyntaxKind::FieldAccess => words.starts_with("sym.") || words.starts_with("emoji."),
            _ => false,
        };
        if found {
            return true;
        }
        node = n.parent().cloned();
    }
    false
}

fn call_name_is(node: &LinkedNode, name: &str) -> bool {
    node.kind() == SyntaxKind::FuncCall && call_name(node).as_deref() == Some(name)
}

/// The editable content inside a code expression, such as the cells of a table.
fn contents<'a>(code: &LinkedNode<'a>) -> Vec<LinkedNode<'a>> {
    let mut found = Vec::new();
    for child in code.children() {
        if child.kind() == SyntaxKind::Markup {
            found.push(child);
        } else {
            found.extend(contents(&child));
        }
    }
    found
}

/// The end of a function call; what follows must not look like more arguments.
fn close_call(text: &str, at: usize) -> &'static str {
    let mut rest = text[at..].chars();
    match rest.next() {
        Some('(' | '[' | ';') => "]\\",
        Some('.') if rest.next().is_some_and(|c| c.is_alphabetic() || c == '_') => "]\\",
        _ => "]",
    }
}

/// The edits that add an argument to a call.
fn added(args: &LinkedNode, argument: &str) -> Vec<Edit> {
    let edits = settings::added(args, argument).into_iter();
    edits.map(|(range, new)| Edit::new(range, new)).collect()
}

/// Where the comments start.
fn comments(root: &LinkedNode) -> Vec<usize> {
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(node) = stack.pop() {
        if matches!(
            node.kind(),
            SyntaxKind::LineComment | SyntaxKind::BlockComment
        ) {
            found.push(node.offset());
        }
        stack.extend(node.children().rev());
    }
    found
}

/// The code that `leaf` belongs to, with its label: the two go together.
fn code_around(leaf: &LinkedNode) -> Option<Range<usize>> {
    let code = syntax::code_around(leaf)?;
    let mut root = leaf.clone();
    while let Some(parent) = root.parent().cloned() {
        root = parent;
    }
    let labelled = |code: &Range<usize>| {
        if label_of_heading(&root, code.end).is_some() {
            return None;
        }
        let mut next = after(&root, code.end).filter(|l| l.offset() == code.end)?;
        if next.kind() == SyntaxKind::Space && !next.leaf_text().contains('\n') {
            next = after(&root, next.range().end)?;
        }
        (next.kind() == SyntaxKind::Label && next.parent_kind() == Some(SyntaxKind::Markup))
            .then(|| code.start..next.range().end)
    };
    if leaf.kind() != SyntaxKind::Label {
        return Some(labelled(&code).unwrap_or(code));
    }
    // From the label to what it is the label of.
    let mut previous = before(&root, code.start)?;
    if previous.kind() == SyntaxKind::Space && !previous.leaf_text().contains('\n') {
        previous = before(&root, previous.offset())?;
    }
    let owner = syntax::code_around(&previous).filter(|c| c.end == previous.range().end);
    Some(owner.and_then(|owner| labelled(&owner)).unwrap_or(code))
}

/// Where the labels are, in order.
fn labels(root: &LinkedNode) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(node) = stack.pop() {
        // In the arguments of a command it is a reference.
        if node.kind() == SyntaxKind::Label && node.parent_kind() == Some(SyntaxKind::Markup) {
            found.push(node.range());
        }
        stack.extend(node.children().rev());
    }
    found
}

/// The addresses written as they are.
fn links(root: &LinkedNode) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(node) = stack.pop() {
        if node.kind() == SyntaxKind::Link {
            found.push(node.range());
        }
        stack.extend(node.children());
    }
    found
}

/// All wrappers of a given style.
fn styled_nodes(root: &LinkedNode, style: Style) -> Vec<Wrapper> {
    styled_near(root, style, &|_| true)
}

/// Those in the places that are `near`: to look through a long document at every key is
/// felt.
fn styled_near(
    root: &LinkedNode,
    style: Style,
    near: &dyn Fn(&Range<usize>) -> bool,
) -> Vec<Wrapper> {
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(node) = stack.pop() {
        if Style::of(&node) == Some(style)
            && let Some(w) = wrapper(&node)
        {
            found.push(w);
        }
        let has_more = |c: &LinkedNode| c.children().len() > 0 && near(&c.range());
        stack.extend(node.children().filter(has_more));
    }
    found
}

/// Whether an edit is in a range or at its ends.
fn touches(edits: &[Edit], range: &Range<usize>) -> bool {
    edits
        .iter()
        .any(|e| e.range.start <= range.end && range.start <= e.range.end)
}

/// Ranges of the visible text leaves that intersect `range`.
fn text_leaves(root: &LinkedNode, range: &Range<usize>) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(node) = stack.pop() {
        let r = node.range();
        if r.end <= range.start || r.start >= range.end {
            continue;
        }
        if is_textual(&node) {
            found.push(r);
        } else if is_transparent(&node) {
            if node.kind() == SyntaxKind::TermItem {
                stack.extend(node.children().filter(|c| c.kind() == SyntaxKind::Markup));
            } else if let Some(b) = body(&node) {
                stack.extend(b.children());
            }
        } else if !(range.start <= r.start && r.end <= range.end) || has_words(&node) {
            stack.extend(contents(&node));
        }
    }
    found.sort_by_key(|r| r.start);
    found
}

/// Where the plain text of the document is, in order.
fn text_places(node: &LinkedNode, found: &mut Vec<Range<usize>>) {
    if node.kind() == SyntaxKind::Text {
        found.push(node.range());
    }
    for child in node.children() {
        text_places(&child, found);
    }
}

/// Whether two texts are made of the same things in the same order, whatever words they
/// have.
fn same_kinds(a: &SyntaxNode, b: &SyntaxNode) -> bool {
    a.kind() == b.kind()
        && a.children().len() == b.children().len()
        && a.children()
            .zip(b.children())
            .all(|(a, b)| same_kinds(a, b))
}

/// Whether a command that is selected as a whole has words in it that are selected too: a
/// table, a caption, a quote. A note stays as it is, as in word processors.
fn has_words(code: &LinkedNode) -> bool {
    match code.kind() {
        SyntaxKind::FuncCall => {
            !call_name(code).is_none_or(|n| ["footnote", "cite", "metadata"].contains(&n.as_str()))
        }
        kind => kind == SyntaxKind::ContentBlock,
    }
}

/// Whether some code is a sign or some words in the line, which take the format of what is
/// around them.
fn is_in_line(text: &str, code: &LinkedNode) -> bool {
    let words = &text[code.range()];
    match code.kind() {
        SyntaxKind::Ref => true,
        SyntaxKind::Equation => !words[1..].starts_with(char::is_whitespace),
        SyntaxKind::Raw => !words.contains('\n'),
        SyntaxKind::FieldAccess => ["sym.", "emoji."]
            .iter()
            .any(|name| words.starts_with(name)),
        SyntaxKind::FuncCall => call_name(code)
            .is_some_and(|n| ["footnote", "cite", "ref", "lorem", "link"].contains(&&*n)),
        _ => false,
    }
}

/// What `wrap_runs` puts around text.
struct Wrapping {
    /// The style, if it is one: text that has it already is not wrapped again.
    style: Option<Style>,
    /// The start of the function call.
    open: String,
    /// The arguments of a look: words that have another get them in the same command.
    look: Vec<(&'static str, String)>,
}

impl Wrapping {
    fn style(style: Style) -> Self {
        Self {
            style: Some(style),
            open: format!("#{}[", style.function()),
            look: Vec::new(),
        }
    }

    fn look(look: Vec<(&'static str, String)>) -> Self {
        let arguments: Vec<_> = look
            .iter()
            .map(|(n, code)| format!("{n}: {code}"))
            .collect();
        Self {
            style: None,
            open: format!("#text({})[", arguments.join(", ")),
            look,
        }
    }
}

/// Wraps the parts of `range` that can carry a character style.
fn wrap_runs(
    text: &str,
    node: &LinkedNode,
    wrap: &Wrapping,
    range: &Range<usize>,
    edits: &mut Vec<Edit>,
) {
    if node.kind() == SyntaxKind::TermItem {
        // The term and its description.
        for words in node.children().filter(|c| c.kind() == SyntaxKind::Markup) {
            wrap_runs(text, &words, wrap, range, edits);
        }
        return;
    }
    let Some(markup) = body(node) else { return };
    // What goes in the same command, and whether there are words in it.
    let mut run: Option<Range<usize>> = None;
    let mut words = false;
    let mut nested: Vec<Wrapper> = Vec::new();
    let flush = |run: &mut Option<Range<usize>>,
                 words: &mut bool,
                 nested: &mut Vec<Wrapper>,
                 edits: &mut Vec<Edit>| {
        let inner = std::mem::take(nested);
        let words = std::mem::take(words);
        let Some(r) = run.take().filter(|_| words) else {
            return;
        };
        let slice = &text[r.clone()];
        let start = r.start + (slice.len() - slice.trim_start().len());
        let end = r.end - (slice.len() - slice.trim_end().len());
        // All of it has the format already.
        if start >= end || inner.iter().any(|w| w.outer == (start..end)) {
            return;
        }
        // Only words with another look: this one goes with it.
        if !wrap.look.is_empty()
            && let Some(args) = look_call(markup.children(), &(start..end))
        {
            edits.extend(with_arguments(&args, &wrap.look));
            return;
        }
        let wordy = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let glued =
            |at: usize| wordy(text[..at].chars().next_back()) && wordy(text[at..].chars().next());
        let address = |at: usize| {
            let mut links = markup.children().filter(|c| c.kind() == SyntaxKind::Link);
            links.any(|l| l.range().end == at)
        };
        let reference = |at: usize| {
            let mut refs = markup.children().filter(|c| c.kind() == SyntaxKind::Ref);
            refs.any(|r| r.range().end == at)
        };
        for w in inner {
            edits.push(Edit::new(w.outer.start..w.inner.start, ""));
            edits.push(Edit::new(w.inner.end..w.outer.end, ""));
        }
        match wrap
            .style
            .and_then(Style::mark)
            .filter(|_| !glued(start) && !glued(end))
            // The sign would be a part of the address, or of a comment.
            .filter(|_| !address(end))
            // Or of the name of a reference.
            .filter(|mark| *mark != "_" || !reference(end))
            .filter(|_| !text[..start].ends_with('/') && !text[end..].starts_with('/'))
        {
            Some(mark) => {
                edits.push(Edit::new(start..start, mark));
                edits.push(Edit::new(end..end, mark));
            }
            None => {
                edits.push(Edit::new(start..start, wrap.open.clone()));
                edits.push(Edit::new(end..end, close_call(text, end)));
            }
        }
    };
    let mut hash = None;
    for child in markup.children() {
        let r = child.range();
        if child.kind() == SyntaxKind::Hash {
            hash = Some(r.start);
            continue;
        }
        let hash = hash.take();
        // It belongs to the expression before.
        if child.kind() == SyntaxKind::Semicolon {
            continue;
        }
        if r.end <= range.start || r.start >= range.end || r.is_empty() {
            continue;
        }
        let covered = range.start <= r.start && r.end <= range.end;
        let whole = hash.unwrap_or(r.start)..code_end(&child);
        let w = wrapper(&child);
        let mut piece = None;
        let blank = matches!(child.kind(), SyntaxKind::Space | SyntaxKind::Linebreak);
        if blank || call_name_is(&child, "h") {
            // Inside if other words follow: alone at the end, a line break would hide the
            // sign after it.
            continue;
        }
        if is_textual(&child) {
            words = true;
            // An escaped sign is one letter.
            piece = Some(match child.kind() {
                SyntaxKind::Text | SyntaxKind::Link => {
                    r.start.max(range.start)..r.end.min(range.end)
                }
                _ => r.clone(),
            });
        } else if let Some(w) = w {
            let within = range.start <= w.inner.start && w.inner.end <= range.end;
            let look = within && !wrap.look.is_empty() && call_name_is(&child, "text");
            // The words of one format only: the new one goes inside of it.
            let only = !covered && !has_more(&markup, &line_of(&markup, &child, range), &w.inner)
                || !wrap.look.is_empty()
                    && body(&child).is_some_and(|b| look_call(b.children(), &w.inner).is_some());
            let same = w.style.is_some() && w.style == wrap.style
                || w.style.is_none() && text[w.outer.start..w.inner.start] == wrap.open;
            let simple =
                child.kind() != SyntaxKind::FuncCall || !has_blocks(text, &child, &w.inner);
            if same && simple {
                // One command for these words and those that have it.
                // Signs inside of others would end them.
                words = true;
                piece = Some(w.outer.clone());
                let inside = wrap.style.map(|s| styled_nodes(&child, s));
                nested.extend(inside.into_iter().flatten().filter(|i| i.outer != w.outer));
                nested.push(w);
            } else if same {
                flush(&mut run, &mut words, &mut nested, edits);
            } else if look && simple {
                words = true;
                piece = Some(w.outer);
            } else if look {
                flush(&mut run, &mut words, &mut nested, edits);
                (run, words) = (Some(w.outer), true);
                flush(&mut run, &mut words, &mut nested, edits);
            } else if !only
                && within
                && simple
                && (w.style.is_some()
                    || is_in_line(text, &child)
                    || call_name_is(&child, "text")
                        && has_more(&markup, &line_of(&markup, &child, range), &w.inner))
                && !wrap.style.is_some_and(|s| contains_style(&child, s))
            {
                words = true;
                piece = Some(w.outer);
            } else {
                flush(&mut run, &mut words, &mut nested, edits);
                wrap_runs(text, &child, wrap, range, edits);
            }
        } else if covered && is_in_line(text, &child) {
            piece = Some(whole);
        } else {
            flush(&mut run, &mut words, &mut nested, edits);
            if hash.is_none() && is_transparent(&child) {
                wrap_runs(text, &child, wrap, range, edits);
            } else if !covered || has_words(&child) {
                for content in contents(&child) {
                    wrap_runs(text, &content, wrap, range, edits);
                }
            }
        }
        if let Some(piece) = piece {
            match &mut run {
                Some(run) => run.end = piece.end,
                None => run = Some(piece),
            }
        }
    }
    flush(&mut run, &mut words, &mut nested, edits);
}

/// The part of `range` that is in the paragraph of one of its words.
fn line_of(markup: &LinkedNode, child: &LinkedNode, range: &Range<usize>) -> Range<usize> {
    let breaks = markup.children().filter(|c| {
        matches!(c.kind(), SyntaxKind::Parbreak) || is_marked_block(c.kind()) || is_block_call(c)
    });
    let mut line = range.clone();
    for r in breaks.map(|c| c.range()) {
        if r.end <= child.offset() {
            line.start = line.start.max(r.end);
        } else if child.range().end <= r.start {
            line.end = line.end.min(r.start);
        }
    }
    line
}

/// The arguments of the `#text(..)` that is all there is in `range`.
fn look_call<'a>(
    mut children: impl Iterator<Item = LinkedNode<'a>>,
    range: &Range<usize>,
) -> Option<LinkedNode<'a>> {
    let call = children.find(|c| range.start < c.offset())?;
    let whole = call_name_is(&call, "text") && wrapper(&call)?.outer == *range;
    whole.then(|| call.children().next_back()).flatten()
}

/// Whether a table, a figure or a formula on a line of its own ends right before `pos`.
fn ends_alone(root: &LinkedNode, pos: usize) -> bool {
    let formula = || {
        let leaf = before(root, pos).filter(|l| l.range().end == pos)?;
        let formula = leaf.parent()?.cast::<ast::Equation>()?;
        (leaf.kind() == SyntaxKind::Dollar && formula.block()).then_some(())
    };
    // A line, a rectangle: something with no words in it.
    let drawing = || {
        let leaf = before(root, pos).filter(|l| l.range().end == pos)?;
        let code = syntax::code_around(&leaf).filter(|c| c.end == pos)?;
        let call = ancestor_call(&after(root, code.start + 1)?, code.start + 1)?;
        let alone = leaf.kind() == SyntaxKind::RightParen && starts_line(root, code.start);
        (alone && contents(&call).is_empty()).then_some(())
    };
    is_after_block(root, pos) || formula().is_some() || drawing().is_some()
}

/// The words under the table, the figure or the like that ends at `pos`.
fn words_below(root: &LinkedNode, pos: usize) -> Option<usize> {
    if !ends_alone(root, pos) {
        return None;
    }
    let mut space = after(root, pos)?;
    let label = match space.kind() {
        SyntaxKind::Space => after(root, space.range().end),
        _ => Some(space.clone()),
    };
    if let Some(label) = label.filter(|l| l.kind() == SyntaxKind::Label) {
        space = after(root, label.range().end)?;
    }
    if !matches!(space.kind(), SyntaxKind::Space | SyntaxKind::Parbreak) {
        return None;
    }
    let words = skip_markers(root, space.range().end);
    let textual = after(root, words).as_ref().is_some_and(is_textual);
    let empty = empty_line(root, words).is_some();
    (!empty && (textual || starting_at(root, words).is_some())).then_some(words)
}

fn contains_style(node: &LinkedNode, style: Style) -> bool {
    !styled_nodes(node, style).is_empty()
}

/// Where the colon of a term is, and what is written after it.
fn description<'a>(item: &LinkedNode<'a>) -> Option<(usize, LinkedNode<'a>)> {
    if item.kind() != SyntaxKind::TermItem {
        return None;
    }
    let colon = item.children().find(|c| c.kind() == SyntaxKind::Colon)?;
    let words = item.children().next_back()?;
    (words.kind() == SyntaxKind::Markup && words.offset() > colon.offset())
        .then(|| (colon.offset(), words))
}

/// The end of the spaces that start at a place.
fn skip_spaces(text: &str, pos: usize) -> usize {
    pos + text[pos..].len() - text[pos..].trim_start_matches(' ').len()
}

/// Whether it is the colon between a term and its description.
fn is_term_colon(leaf: &LinkedNode) -> bool {
    leaf.kind() == SyntaxKind::Colon && leaf.parent_kind() == Some(SyntaxKind::TermItem)
}

/// The leaf after `pos`, from any node of the document.
fn node_after<'a>(node: &LinkedNode<'a>, pos: usize) -> Option<LinkedNode<'a>> {
    let mut root = node.clone();
    while let Some(parent) = root.parent().cloned() {
        root = parent;
    }
    after(&root, pos)
}

/// What deleting `range` removes: text and whole objects, but not the delimiters of
/// something only partly selected, nor `#set`/`#let` rules caught in between.
fn collect_deletions(node: &LinkedNode, range: &Range<usize>, out: &mut Vec<Range<usize>>) {
    let push = |out: &mut Vec<Range<usize>>, r: Range<usize>| match out.last_mut() {
        Some(last) if last.end == r.start => last.end = r.end,
        _ => out.push(r),
    };
    let Some(markup) = body(node) else { return };
    let children: Vec<_> = markup.children().collect();
    let mut i = 0;
    while i < children.len() {
        let child = &children[i];
        i += 1;
        let mut r = child.range();
        let mut target = child;
        if child.kind() == SyntaxKind::Hash
            && let Some(expr) = children.get(i)
        {
            i += 1;
            r.end = expr.range().end;
            target = expr;
        }
        if r.end <= range.start || r.start >= range.end || r.is_empty() {
            continue;
        }
        let covered = range.start <= r.start && r.end <= range.end;
        if covered && is_statement(target.kind()) {
            // Keep the rule and the line break that ends it.
            if let Some(next) = children.get(i)
                && next.kind().is_trivia()
            {
                i += 1;
            }
            continue;
        }
        if covered {
            push(out, r);
        } else if is_textual(target) || target.kind().is_trivia() {
            push(out, r.start.max(range.start)..r.end.min(range.end));
        } else if is_transparent(target) {
            if is_marked_block(target.kind())
                && let Some(b) = body(target)
                && range.start <= r.start
            {
                push(out, r.start..b.offset().min(range.end));
            }
            collect_deletions(target, range, out);
            if let Some((colon, description)) = description(target) {
                // The words that take the place of these can have a colon of their own.
                let next = node_after(markup.parent().unwrap_or(&markup), range.end)
                    .and_then(|l| ancestor(&l, |k| k == SyntaxKind::TermItem))
                    .and_then(|item| self::description(&item));
                let replaced = r.end <= range.end && next.is_some_and(|(c, _)| range.end <= c);
                // Without the sign of the term, it would be a colon of the text.
                let joined = range.start <= r.start && colon < range.end;
                if range.start <= colon && (replaced || joined) {
                    push(out, colon..description.offset());
                }
                collect_deletions(&description, range, out);
            }
        } else {
            for content in contents(target) {
                collect_deletions(&content, range, out);
            }
        }
    }
}
