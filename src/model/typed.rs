//! Formulas, links and tables that start from the signs typed on the page.

use std::ops::Range;
use std::sync::LazyLock;

use typst::syntax::{LinkedNode, Source, SyntaxKind};
use typst::{Library, LibraryExt};

use super::raw::leaves;
use super::{Document, Edit, Outcome, Refusal, blocks, complete_address, error_count, escape_all};
use crate::syntax::is_textual;

/// The letters of a piece of text, each with its code: `\*` is one.
pub(super) type Signs = Vec<(char, Range<usize>)>;

impl Document {
    /// The letters of the paragraph before the caret, from the last thing that is not a
    /// word on.
    pub(super) fn signs_before(&self) -> Result<Signs, Refusal> {
        let end = self.caret;
        let root = LinkedNode::new(self.source.root());
        let markup = self.enclosing_markup(&root);
        let block = blocks(self.text(), &markup, &(end..end));
        let start = block.first().ok_or(Refusal::Nothing)?.body.min(end);
        let mut signs: Signs = Vec::new();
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
        Ok(signs)
    }

    /// `$x^2$`, or `$ x^2 $` when it is alone in its paragraph. A price is not a formula.
    pub(super) fn close_formula(&mut self) -> Outcome {
        let end = self.caret;
        let signs = self.signs_before()?;
        let close = signs.len().checked_sub(1).ok_or(Refusal::Nothing)?;
        let open = signs[..close].iter().rposition(|(c, _)| *c == '$');
        let open = open.ok_or(Refusal::Nothing)?;
        let code: String = signs[open + 1..close].iter().map(|(c, _)| c).collect();
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '$');
        let before = open.checked_sub(1).map(|i| signs[i].0);
        let next = self.text()[end..].chars().next();
        let start = signs[open].1.start;
        let alone = || {
            let root = LinkedNode::new(self.source.root());
            let block = blocks(self.text(), &self.enclosing_markup(&root), &(end..end));
            block
                .first()
                .is_some_and(|b| !b.marked && b.start == start && b.end == end)
        };
        let spaces = (code.starts_with(' '), code.ends_with(' '));
        let fits = spaces == (false, false) || spaces == (true, true) && alone();
        let formula = format!("${code}$");
        if code.trim().is_empty()
            || !fits
            || !edge(before)
            || !edge(next)
            || !self.is_formula(&formula)
        {
            return Err(Refusal::Nothing);
        }
        let caret = start + formula.len();
        self.commit(vec![Edit::new(start..end, formula)], Some(caret), false)
    }

    /// Whether Typst can read a formula: names such as `alpha` must exist.
    fn is_formula(&self, code: &str) -> bool {
        static LIBRARY: LazyLock<Library> = LazyLock::new(Library::default);
        let source = Source::detached(code);
        let root = LinkedNode::new(source.root());
        let known = |name: &str| {
            LIBRARY.math.scope().get(name).is_some()
                || self.text().contains(&format!("#let {name}"))
        };
        error_count(source.root()) == 0
            && leaves(&root, &(0..code.len())).iter().all(|leaf| {
                leaf.kind() != SyntaxKind::MathIdent || known(leaf.leaf_text().as_str())
            })
    }

    /// `[words](address)`.
    pub(super) fn close_link(&mut self) -> Outcome {
        let end = self.caret;
        let signs = self.signs_before()?;
        let text: Vec<char> = signs.iter().map(|(c, _)| *c).collect();
        let middle = text.windows(2).rposition(|w| w == [']', '(']);
        let middle = middle.ok_or(Refusal::Nothing)?;
        let open = text[..middle].iter().rposition(|c| *c == '[');
        let open = open.ok_or(Refusal::Nothing)?;
        let address: String = text[middle + 2..].iter().collect();
        // The last bracket is the one just typed.
        let address = address.strip_suffix(')').ok_or(Refusal::Nothing)?;
        let words = signs[open].1.end..signs[middle].1.start;
        // With the sign before it, it would be an image.
        let image = open > 0 && text[open - 1] == '!';
        let known = address.contains('.') || address.contains("://") || address.contains('@');
        if image || !known || address.contains([' ', '"', '\\']) || words.is_empty() {
            return Err(Refusal::Nothing);
        }
        let start = signs[open].1.start;
        let words = &self.text()[words];
        let link = format!("#link(\"{}\")[{words}]", complete_address(address));
        let caret = start + link.len();
        self.commit(vec![Edit::new(start..end, link)], Some(caret), false)?;
        // What follows is not of the link.
        (self.caret, self.anchor) = (caret, caret);
        Ok(())
    }

    /// Enter after `| a | b |`: a table with these words in its header.
    pub(super) fn start_table(&mut self) -> Option<Outcome> {
        if self.selection().is_some() || !self.text()[..self.caret].ends_with('|') {
            return None;
        }
        let root = LinkedNode::new(self.source.root());
        let block = blocks(
            self.text(),
            &self.enclosing_markup(&root),
            &(self.caret..self.caret),
        );
        let range = block.first().filter(|b| !b.marked && b.end == self.caret)?;
        let range = range.start..range.end;
        let signs = self.signs_before().ok()?;
        let text: String = signs.iter().map(|(c, _)| c).collect();
        // All the paragraph is made of words.
        if signs.first()?.1.start != range.start || self.in_table() {
            return None;
        }
        let row = text.strip_prefix('|')?.strip_suffix('|')?;
        let cells: Vec<_> = row.split('|').map(|c| escape_all(c.trim())).collect();
        if cells.len() < 2 || cells.iter().all(String::is_empty) {
            return None;
        }
        Some(self.as_one_step(|d| {
            let start = range.start;
            d.commit(vec![Edit::new(range, "")], Some(start), false)?;
            d.insert_table(2, cells.len(), true, Some(""))?;
            // The caret is in the first cell: the others follow.
            let mut from = d.caret;
            let mut edits = Vec::new();
            for words in &cells {
                edits.push(Edit::new(from..from, words.clone()));
                from += d.text()[from..].find('[').ok_or(Refusal::Code)? + 1;
            }
            let caret = from + cells.iter().map(String::len).sum::<usize>();
            d.commit(edits, Some(caret), false)
        }))
    }
}
