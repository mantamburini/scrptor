//! The numbers of the lists.

use typst::syntax::{LinkedNode, SyntaxKind};

use super::{Document, Edit, Outcome, Refusal, shift};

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
