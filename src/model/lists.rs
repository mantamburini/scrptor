//! The numbers of the lists.

use std::ops::Range;

use typst::syntax::{LinkedNode, Source, SyntaxKind};

use super::{Changes, Document, Edit, Outcome, Refusal, shift};

impl Document {
    /// The items of the numbered list with the caret, at its level.
    fn numbered<'a>(&self, root: &LinkedNode<'a>) -> Option<Vec<LinkedNode<'a>>> {
        let mut node = self.item_at(root, self.caret)?;
        while node.kind() != SyntaxKind::EnumItem {
            node = node.parent()?.clone();
        }
        let all: Vec<_> = node.parent()?.children().collect();
        let here = all.iter().position(|n| n.offset() == node.offset())?;
        let same = |n: &&LinkedNode| n.kind() == SyntaxKind::EnumItem || n.kind().is_trivia();
        let before = all[..here].iter().rev().take_while(same).count();
        let after = all[here..].iter().take_while(same).count();
        let list = all[here - before..here + after].iter();
        Some(
            list.filter(|n| n.kind() == SyntaxKind::EnumItem)
                .cloned()
                .collect(),
        )
    }

    /// The number of the first item of the numbered list with the caret.
    pub fn list_start(&self) -> Option<usize> {
        let root = LinkedNode::new(self.source.root());
        let items = self.numbered(&root)?;
        let marker = items.first()?.children().next()?;
        let number = marker.leaf_text().trim_end_matches('.').parse();
        Some(number.unwrap_or(1))
    }

    /// Runs a command that changes the order of the items of the list with the caret: the
    /// numbers written in the file stay in order.
    pub(super) fn in_order(&mut self, operation: impl FnOnce(&mut Self) -> Outcome) -> Outcome {
        let written = |d: &Self| -> Option<Vec<(Range<usize>, Option<usize>)>> {
            let items = d.numbered(&LinkedNode::new(d.source.root()))?;
            let markers = items.iter().filter_map(|item| item.children().next());
            let number = |m: &LinkedNode| m.leaf_text().trim_end_matches('.').parse().ok();
            Some(markers.map(|m| (m.range(), number(&m))).collect())
        };
        let before = written(self).unwrap_or_default();
        let first = before.first().and_then(|(_, n)| *n);
        let mut others = (first.unwrap_or(1)..).zip(&before).skip(1);
        let all = before.len() > 1 && others.clone().all(|(i, (_, n))| *n == Some(i));
        if first.is_none() || !all && others.any(|(_, (_, n))| n.is_some()) {
            return operation(self);
        }
        self.as_one_step(|d| {
            operation(d)?;
            let edits: Vec<_> = (first.unwrap_or(1)..)
                .zip(written(d).unwrap_or_default())
                .map(|(i, (marker, _))| match all || Some(i) == first {
                    true => Edit::new(marker, format!("{i}.")),
                    false => Edit::new(marker, "+"),
                })
                .filter(|e| d.text()[e.range.clone()] != e.text)
                .collect();
            match edits.is_empty() {
                true => Ok(()),
                false => d.commit(edits, None, false),
            }
        })
    }

    /// Makes the list go from `start` on.
    pub fn set_list_start(&mut self, start: usize) -> Outcome {
        let root = LinkedNode::new(self.source.root());
        let items = self.numbered(&root).ok_or(Refusal::Nothing)?;
        let mut edits = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let marker = item.children().next().ok_or(Refusal::Nothing)?;
            // The others follow the first, unless they have a number of their own.
            let new = match (i, start, marker.leaf_text().as_str()) {
                (0, 1, _) => "+".to_owned(),
                (0, _, _) => format!("{start}."),
                (_, _, "+") => continue,
                _ => format!("{}.", start + i),
            };
            if marker.leaf_text() != &new {
                edits.push(Edit::new(marker.range(), new));
            }
        }
        if edits.is_empty() {
            return Err(Refusal::Nothing);
        }
        let caret = shift(self.caret, &edits);
        self.commit(edits, Some(caret), false)
    }
}

/// An item of a numbered list.
struct Item {
    marker: Range<usize>,
    /// The number written in the file; most have none.
    written: Option<usize>,
    /// The number on the page.
    shown: usize,
    /// How many items it is in.
    depth: usize,
    /// Which list it is of, and its place there.
    list: usize,
    place: usize,
}

/// The numbered items of a document, from the first.
fn items(root: &LinkedNode) -> Vec<Item> {
    fn walk(node: &LinkedNode, depth: usize, lists: &mut usize, out: &mut Vec<Item>) {
        let mut last: Option<(usize, usize, usize)> = None;
        for child in node.children() {
            let kind = child.kind();
            let is_item = matches!(
                kind,
                SyntaxKind::EnumItem | SyntaxKind::ListItem | SyntaxKind::TermItem
            );
            if kind == SyntaxKind::EnumItem
                && let Some(marker) = child.children().next()
            {
                let written = marker.leaf_text().trim_end_matches('.').parse().ok();
                let (list, place, before) = last.unwrap_or_else(|| {
                    *lists += 1;
                    (*lists, 0, 0)
                });
                let shown = written.unwrap_or(before + 1);
                last = Some((list, place + 1, shown));
                out.push(Item {
                    marker: marker.range(),
                    written,
                    shown,
                    depth,
                    list,
                    place,
                });
            } else if !kind.is_trivia() {
                last = None;
            }
            if child.children().len() > 0 {
                walk(&child, depth + usize::from(is_item), lists, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut 0, &mut out);
    out.sort_by_key(|item| item.marker.start);
    out
}

/// Whether a change can divide, join or renumber lists: not a letter among others.
fn can_divide(new: &Source, edits: &Changes) -> bool {
    edits.iter().enumerate().any(|(i, edit)| {
        let start = edits.at(edit.range.start, i);
        let text = new.text();
        let line = text[..start].rfind('\n').map_or(0, |at| at + 1);
        let end = start + edit.text.len();
        let Some(rest) = text.get(end..) else {
            return true;
        };
        let end = end + rest.find('\n').unwrap_or(rest.len());
        let others = text[line..start].trim().len() + text[start..end].trim().len();
        let first = text[line..start].trim().is_empty();
        edit.range.len() > 1
            || edit.text.len() > 4
            || edit.text.contains(['\n', '+', '.', '-'])
            || others <= edit.text.len()
            || first
    })
}

/// The numbers of the lists that a change has divided, joined or shortened: the second
/// half goes on from the first, as in word processors, and those written one by one stay
/// in order. A number that was out of order on purpose is left.
pub(super) fn numbers(old: &Source, new: &Source, edits: &Changes) -> Vec<Edit> {
    if !can_divide(new, edits) {
        return Vec::new();
    }
    let before = items(&LinkedNode::new(old.root()));
    let mut after = items(&LinkedNode::new(new.root()));
    if before.is_empty() || after.is_empty() {
        return Vec::new();
    }
    // Which one each was.
    let mut was: Vec<Option<usize>> = vec![None; after.len()];
    for (i, item) in before.iter().enumerate() {
        let at = item.marker.start;
        if edits
            .iter()
            .any(|e| e.range.start <= at && at < e.range.end)
        {
            continue;
        }
        let now = edits.pushed(at);
        if let Ok(j) = after.binary_search_by_key(&now, |item| item.marker.start) {
            was[j] = Some(i);
        }
    }
    let mut fixes = Vec::new();
    for j in 0..after.len() {
        let (place, depth) = (after[j].place, after[j].depth);
        let previous = (place > 0)
            .then(|| after[..j].iter().rfind(|p| p.list == after[j].list))
            .flatten()
            .map(|p| (p.shown, p.written.is_none()));
        let next = previous.map(|(shown, _)| shown + 1);
        let Some(o) = was[j].map(|i| &before[i]) else {
            after[j].shown = after[j].written.or(next).unwrap_or(1);
            continue;
        };
        let in_order = o.place == 0
            || o.written.is_none()
            || before
                .iter()
                .any(|p| p.list == o.list && p.place + 1 == o.place && p.shown + 1 == o.shown);
        let number = match previous {
            _ if !in_order => o.written,
            // It was the first of another list, or it is in its place.
            Some((_, true)) => None,
            Some((shown, false)) => o.written.map(|_| shown + 1),
            None if o.place == 0 => o.written,
            None => {
                let above = after[..j].iter().enumerate().rev();
                let above = above
                    .take_while(|(_, p)| p.depth >= depth)
                    .find(|(_, p)| p.depth == depth);
                let same = above.filter(|(k, _)| was[*k].is_some_and(|k| before[k].list == o.list));
                let outer = after[..j].iter().rev().any(|p| p.depth < depth);
                let first = before.iter().find(|p| p.list == o.list);
                let number = match same {
                    Some((_, p)) => p.shown + 1,
                    None if outer || depth != o.depth => 1,
                    None => first.map_or(1, |p| p.shown),
                };
                (number != 1 || o.written.is_some()).then_some(number)
            }
        };
        let sign = number.map_or("+".to_owned(), |n| format!("{n}."));
        after[j].shown = number.or(next).unwrap_or(1);
        after[j].written = number;
        if new.text()[after[j].marker.clone()] != sign {
            fixes.push(Edit::new(after[j].marker.clone(), sign));
        }
    }
    fixes
}
