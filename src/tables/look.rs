//! The lines of a table and the colours of its cells.

use typst::syntax::{LinkedNode, SyntaxKind};

use super::{Table, is_glue, node_at, part, text};
use crate::settings::{Replacement, named, without_comma};
use crate::syntax::call_name;

/// The lines of a table that are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lines {
    All,
    /// Only those between a row and the next.
    Rows,
    None,
}

impl Lines {
    fn code(self) -> &'static str {
        match self {
            Self::All => "1pt",
            Self::Rows => "(x: none)",
            Self::None => "none",
        }
    }
}

impl Table {
    /// Its arguments, and whether it is a `grid`, which has no lines unless asked.
    fn arguments<'a>(&self, root: &LinkedNode<'a>) -> Option<(LinkedNode<'a>, bool)> {
        let call = node_at(root, &self.range)?;
        let grid = call_name(&call)? == "grid";
        Some((call.children().next_back()?, grid))
    }

    /// Which lines there are; none if they are of another kind.
    pub fn lines(&self, root: &LinkedNode) -> Option<Lines> {
        let (args, grid) = self.arguments(root)?;
        let Some((_, value)) = named(&args, "stroke") else {
            return Some(if grid { Lines::None } else { Lines::All });
        };
        let code = text(&value);
        [Lines::All, Lines::Rows, Lines::None]
            .into_iter()
            .find(|l| l.code() == code)
    }

    pub fn set_lines(&self, root: &LinkedNode, lines: Lines) -> Option<Vec<Replacement>> {
        let (args, grid) = self.arguments(root)?;
        let usual = if grid { Lines::None } else { Lines::All };
        Some(match named(&args, "stroke") {
            Some((pair, _)) if lines == usual => {
                // With the comma before it, so that the lines of the code stay.
                let comma = args
                    .children()
                    .take_while(|c| c.offset() < pair.offset())
                    .filter(|c| c.kind() != SyntaxKind::Space)
                    .last()
                    .filter(|c| c.kind() == SyntaxKind::Comma);
                let range = match comma {
                    Some(comma) => comma.offset()..pair.range().end,
                    None => without_comma(&args, &pair),
                };
                vec![(range, String::new())]
            }
            Some((_, value)) => vec![(value.range(), lines.code().to_owned())],
            None if lines == usual => Vec::new(),
            None => {
                let code = format!("stroke: {}", lines.code());
                vec![match &self.widths {
                    Some(widths) => (widths.end..widths.end, format!(", {code}")),
                    None => (self.start..self.start, format!("{code}, ")),
                }]
            }
        })
    }

    /// The call of the header, if there is one.
    fn header<'a>(&self, root: &LinkedNode<'a>) -> Option<LinkedNode<'a>> {
        let (range, _) = self.groups.iter().find(|(_, cells)| cells.start == 0)?;
        node_at(root, range).filter(|call| part(call).as_deref() == Some("header"))
    }

    pub fn has_header(&self, root: &LinkedNode) -> bool {
        self.header(root).is_some()
    }

    /// Makes a header of the first row, or a row like the others of the header.
    pub fn set_header(&self, root: &LinkedNode, on: bool) -> Option<Vec<Replacement>> {
        let header = self.header(root);
        if header.is_some() == on {
            return Some(Vec::new());
        }
        let Some(header) = header else {
            // With the rows that its merged cells go over.
            let mut rows = 1;
            while let Some(cell) = self.cells.iter().find(|c| c.row < rows && c.below() > rows) {
                rows = cell.below();
            }
            let count = self.cells.iter().take_while(|c| c.row < rows).count();
            // They are in a footer.
            if self.groups.iter().any(|(_, cells)| cells.start < count) {
                return None;
            }
            let name = call_name(&node_at(root, &self.range)?)?;
            let start = self.cells.first()?.range.start;
            let end = self.cells[count - 1].range.end;
            return Some(vec![
                (start..start, format!("{name}.header(")),
                (end..end, ")".to_owned()),
            ]);
        };
        let args = header.children().next_back()?;
        let items: Vec<_> = args
            .children()
            .filter(|c| !is_glue(c.kind()) && c.kind() != SyntaxKind::Named)
            .map(|c| c.range())
            .collect();
        let (first, last) = (items.first()?.start, items.last()?.end);
        // Options such as `repeat` go away with it.
        let mut named = args.children().filter(|c| c.kind() == SyntaxKind::Named);
        if named.any(|c| first < c.offset() && c.offset() < last) {
            return None;
        }
        let mut edits = vec![(header.offset()..first, String::new())];
        // `header[a][b]` has no commas.
        for pair in items.windows(2).filter(|p| p[0].end == p[1].start) {
            edits.push((pair[0].end..pair[0].end, ", ".to_owned()));
        }
        edits.push((last..header.range().end, String::new()));
        Some(edits)
    }

    /// The code of the colour behind a cell.
    pub fn color(&self, root: &LinkedNode, cell: usize) -> Option<String> {
        let node = node_at(root, &self.cells[cell].range)?;
        let args = node.children().next_back()?;
        (node.kind() == SyntaxKind::FuncCall)
            .then(|| named(&args, "fill").map(|(_, value)| text(&value)))?
    }

    /// Gives a colour to some cells, or takes it away.
    pub fn set_color(
        &self,
        root: &LinkedNode,
        cells: &[usize],
        color: Option<&str>,
    ) -> Option<Vec<Replacement>> {
        let name = call_name(&node_at(root, &self.range)?)?;
        let mut edits = Vec::new();
        for cell in cells.iter().map(|i| &self.cells[*i]) {
            let node = node_at(root, &cell.range)?;
            let Some(content) = &cell.content else {
                continue;
            };
            let place = cell.range.start..cell.range.start;
            if node.kind() != SyntaxKind::FuncCall {
                if let Some(color) = color {
                    edits.push((place, format!("{name}.cell(fill: {color})")));
                }
                continue;
            }
            let args = node.children().next_back()?;
            match (named(&args, "fill"), color) {
                (Some((_, value)), Some(color)) => edits.push((value.range(), color.to_owned())),
                (Some((pair, _)), None) => {
                    let all = args.children();
                    let only = all.filter(|c| c.kind() == SyntaxKind::Named).count() == 1;
                    // Without anything else to say, the words in brackets are enough.
                    edits.push(match only && content.end == args.range().end {
                        true => (cell.range.start..content.start, String::new()),
                        false => (without_comma(&args, &pair), String::new()),
                    });
                }
                (None, Some(color)) => {
                    let first = args.children().next()?;
                    edits.push(match first.kind() {
                        SyntaxKind::LeftParen => {
                            let at = first.range().end;
                            (at..at, format!("fill: {color}, "))
                        }
                        _ => (args.offset()..args.offset(), format!("(fill: {color})")),
                    });
                }
                (None, None) => {}
            }
        }
        Some(edits)
    }
}
