//! Commands on whole paragraphs, items and headings: move, duplicate, delete.

use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind};

use super::{
    Block, Document, Edit, ListKind, Outcome, Refusal, after, ancestor, blocks, call_name, wrapper,
};

/// The paragraphs chosen, among those around them.
pub(super) struct Chosen<'a> {
    pub markup: LinkedNode<'a>,
    pub all: Vec<Block>,
    /// First and last of the chosen ones in `all`.
    pub first: usize,
    pub last: usize,
}

impl Chosen<'_> {
    pub fn range(&self) -> Range<usize> {
        self.all[self.first].start..self.all[self.last].end
    }

    fn next(&self, down: bool) -> Option<&Block> {
        if down {
            self.all.get(self.last + 1)
        } else {
            self.first.checked_sub(1).map(|i| &self.all[i])
        }
    }
}

impl Document {
    /// Moves the chosen paragraphs over the one above or below. An item goes with those
    /// inside of it, a table or a quote is moved from the inside.
    pub fn move_block(&mut self, down: bool) -> Outcome {
        self.in_order(|d| d.move_chosen(down))
    }

    fn move_chosen(&mut self, down: bool) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        // An empty cell has nothing to move, but its table has.
        let mut chosen = self
            .chosen(&root)
            .or_else(|| self.outside(&self.enclosing_markup(&root), &(self.caret..self.caret)))
            .ok_or(Refusal::Nothing)?;
        while chosen.next(down).is_none() {
            if let Some(edit) = self.apart_from_aligned(&chosen, down) {
                return self.as_one_step(|d| {
                    d.commit(vec![edit], None, false)?;
                    d.move_chosen(down)
                });
            }
            // The items of a list stay in it.
            if in_item(&chosen.markup) {
                return Err(Refusal::Nothing);
            }
            chosen = self.around(&chosen).ok_or(Refusal::Nothing)?;
        }
        let other = chosen.next(down).ok_or(Refusal::Nothing)?;
        // Nor do they take the place of its words.
        if in_item(&chosen.markup) && !other.marked && chosen.all[chosen.first].marked {
            return Err(Refusal::Nothing);
        }
        let (range, other) = (chosen.range(), other.start..other.end);
        let (above, below) = if down {
            (range.clone(), other)
        } else {
            (other, range.clone())
        };

        // Below an item, a paragraph needs an empty line before it.
        let text = self.text();
        let item = |at: usize| {
            after(&root, at).is_some_and(|l| {
                ancestor(&l, |k| {
                    ListKind::of(k).is_some() || k == SyntaxKind::TermItem
                })
                .is_some_and(|item| item.offset() == at)
            })
        };
        // So does an item below a paragraph, unless they are the words of its own item.
        let own = in_item(&chosen.markup);
        let gap = |left: usize, right: usize, between: Range<usize>| {
            let close = text[between].matches('\n').count() == 1;
            if close && !(item(right) && (own || item(left))) {
                "\n"
            } else {
                ""
            }
        };
        let (i, j) = if down {
            (chosen.first, chosen.last + 1)
        } else {
            (chosen.first - 1, chosen.last)
        };
        let all = &chosen.all;
        let first_below = if down { j } else { chosen.first };
        let previous = i.checked_sub(1).map(|i| &all[i]);
        let lead = previous.map_or("", |p| {
            gap(p.start, all[first_below].start, p.end..above.start)
        });
        let next = all.get(j + 1);
        let last_above = if down { chosen.last } else { i };
        let tail = next.map_or("", |n| {
            gap(all[last_above].start, n.start, below.end..n.start)
        });

        // Items that were divided by the chosen paragraph are again as close as the others.
        let (over, under) = if down {
            (i.checked_sub(1), j)
        } else {
            (Some(i), j + 1)
        };
        let blank = |left: usize, right: usize| {
            let (Some(a), Some(b)) = (all.get(left), all.get(right)) else {
                return None;
            };
            let kind = |at| after(&root, at).map(|l| l.kind());
            let alike = item(a.start) && item(b.start) && kind(a.start) == kind(b.start);
            alike.then(|| text[a.end..b.start].starts_with("\n\n"))
        };
        let joined = over
            .filter(|over| !item(range.start) && blank(*over, under) == Some(true))
            .filter(|over| over.checked_sub(1).and_then(|o| blank(o, *over)) != Some(true))
            .filter(|_| blank(under, under + 1) != Some(true));
        let joined = joined.map(|over| {
            // The empty line next to the chosen paragraph, on the side it leaves.
            let at = if down { all[over].end } else { below.end };
            Edit::new(at..at + 1, "")
        });

        let new_above = format!("{lead}{}", &text[below.clone()]);
        let new_below = format!("{}{tail}", &text[above.clone()]);
        let middle = below.start - above.end;
        // Where the chosen text goes.
        let start = if down {
            above.start + new_above.len() + middle - joined.iter().len()
        } else {
            above.start + lead.len()
        };
        let moved = |pos: usize| start + pos.clamp(range.start, range.end) - range.start;
        let ends = (moved(self.caret), moved(self.anchor));
        let mut edits = vec![Edit::new(above, new_above), Edit::new(below, new_below)];
        edits.extend(joined);
        edits.sort_by_key(|edit| edit.range.start);
        self.commit_at(edits, Some(ends), false)
    }

    /// Writes the chosen paragraphs again, below them.
    pub fn duplicate_block(&mut self) -> Outcome {
        self.in_order(|d| d.copy_chosen())
    }

    fn copy_chosen(&mut self) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let mut chosen = self.chosen(&root).ok_or(Refusal::Nothing)?;
        // The command of a single paragraph is a part of it.
        while chosen.all.len() == 1 && is_paragraph_command(&chosen.markup) {
            chosen = self.around(&chosen).ok_or(Refusal::Nothing)?;
        }
        let range = chosen.range();
        let text = self.text();
        let copy = self.without_known_labels(&text[range.clone()]);
        let line = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
        let indent: String = text[line..range.start]
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        let item = after(&root, range.start).is_some_and(|l| {
            ancestor(&l, |k| {
                ListKind::of(k).is_some() || k == SyntaxKind::TermItem
            })
            .is_some_and(|item| item.offset() == range.start)
        });
        let gap = if item { "\n" } else { "\n\n" };
        let lead = format!("{gap}{indent}");
        let start = range.end + lead.len();
        // A label that is not in the copy is the last thing in the paragraph.
        let moved =
            |pos: usize| start + (pos.clamp(range.start, range.end) - range.start).min(copy.len());
        let ends = (moved(self.caret), moved(self.anchor));
        let edit = Edit::new(range.end..range.end, format!("{lead}{copy}"));
        self.commit_at(vec![edit], Some(ends), false)
    }

    /// Deletes the chosen paragraphs.
    pub fn delete_block(&mut self) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let mut chosen = self.chosen(&root).ok_or(Refusal::Nothing)?;
        while chosen.last + 1 - chosen.first == chosen.all.len()
            && is_paragraph_command(&chosen.markup)
        {
            chosen = self.around(&chosen).ok_or(Refusal::Nothing)?;
        }
        let range = chosen.range();
        // With the space up to the next one, or from the one before if it is the last.
        let breaks = |r: Range<usize>| self.text()[r].matches('\n').count();
        let (range, caret) = match (chosen.next(true), chosen.next(false)) {
            // The last item of a list, with the empty line that comes after it.
            (Some(next), Some(previous))
                if breaks(previous.end..range.start) < breaks(range.end..next.start) =>
            {
                (previous.end..range.end, previous.end)
            }
            (Some(next), _) => (range.start..next.start, range.start),
            (None, Some(previous)) => (previous.end..range.end, previous.end),
            _ => (range.clone(), range.start),
        };
        // The rules in between stay.
        let slice = &self.text()[range.clone()];
        if slice.contains("\n#set ") || slice.contains("\n#show ") || slice.contains("\n#let ") {
            let range = chosen.range();
            return self.commit(vec![Edit::new(range.clone(), "")], Some(range.start), false);
        }
        self.commit(vec![Edit::new(range, "")], Some(caret), false)
    }

    /// The paragraphs of the selection or of the caret; from the first line of an item,
    /// the item.
    pub(super) fn chosen<'a>(&self, root: &LinkedNode<'a>) -> Option<Chosen<'a>> {
        let range = self.selection().unwrap_or(self.caret..self.caret);
        // The innermost item that has all of it.
        let mut markup = self.enclosing_markup(root);
        while let Some(words) = markup
            .children()
            .filter(|c| ListKind::of(c.kind()).is_some() || c.kind() == SyntaxKind::TermItem)
            .filter_map(|item| item.children().rfind(|c| c.kind() == SyntaxKind::Markup))
            .find(|m| m.offset() <= range.start && range.end <= m.range().end)
        {
            markup = words;
        }
        let mut chosen = self.among(markup, &range)?;
        while chosen.first == 0
            && (in_item(&chosen.markup) || chosen.markup.parent_kind() == Some(SyntaxKind::Heading))
        {
            chosen = self.around(&chosen)?;
        }
        Some(chosen)
    }

    fn among<'a>(&self, markup: LinkedNode<'a>, range: &Range<usize>) -> Option<Chosen<'a>> {
        let mut all = blocks(self.text(), &markup, &markup.range());
        // Without the start of the line after them.
        for block in all.iter_mut().filter(|b| !b.marked) {
            block.end = block.start + self.text()[block.start..block.end].trim_end().len();
        }
        blocks(self.text(), &markup, range).first()?;
        let first = all
            .iter()
            .rposition(|b| b.start <= range.start)
            .unwrap_or(0);
        let last = all.iter().rposition(|b| b.start < range.end);
        let last = last.map_or(first, |last| last.max(first));
        Some(Chosen {
            markup,
            all,
            first,
            last,
        })
    }

    /// What contains the chosen paragraphs, as a paragraph among others.
    fn around<'a>(&self, chosen: &Chosen<'a>) -> Option<Chosen<'a>> {
        self.outside(&chosen.markup, &chosen.range())
    }

    /// The paragraphs at `range` in what contains `markup`.
    fn outside<'a>(&self, markup: &LinkedNode<'a>, range: &Range<usize>) -> Option<Chosen<'a>> {
        let mut node = markup.parent()?.clone();
        while node.kind() != SyntaxKind::Markup {
            node = node.parent()?.clone();
        }
        self.among(node, range)
    }

    /// The edit that gives a command of its own to the paragraphs at the edge of an
    /// aligned text, so that they can go out of it.
    fn apart_from_aligned(&self, chosen: &Chosen, down: bool) -> Option<Edit> {
        let call = call_of(&chosen.markup)?;
        let w = wrapper(&call).filter(|w| w.inner == chosen.markup.range())?;
        if call_name(&call).as_deref() != Some("align") {
            return None;
        }
        let head = &self.text()[w.outer.start..w.inner.start];
        let gap = if down {
            chosen.next(false)?.end..chosen.range().start
        } else {
            chosen.range().end..chosen.next(true)?.start
        };
        Some(Edit::new(gap, format!("]\n\n{head}")))
    }
}

/// Whether the markup is the content of a command that only gives a look to paragraphs.
fn is_paragraph_command(markup: &LinkedNode) -> bool {
    call_of(markup)
        .filter(|call| wrapper(call).is_some_and(|w| w.inner == markup.range()))
        .is_some_and(|call| matches!(call_name(&call).as_deref(), Some("align" | "par")))
}

/// The function that has the markup as its content.
fn call_of<'a>(markup: &LinkedNode<'a>) -> Option<LinkedNode<'a>> {
    let call = markup.parent()?.parent()?.parent()?;
    (call.kind() == SyntaxKind::FuncCall).then(|| call.clone())
}

fn in_item(markup: &LinkedNode) -> bool {
    markup
        .parent_kind()
        .is_some_and(|k| ListKind::of(k).is_some() || k == SyntaxKind::TermItem)
}
