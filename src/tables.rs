//! Simple tables: `#table` with a known number of columns and only content blocks as
//! cells, with or without `table.header`. All the others are left alone.

use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind};

use crate::settings::{Replacement, named, without_comma};
use crate::syntax::call_name;

/// A table that can be changed.
#[derive(Debug, Clone)]
pub(crate) struct Table {
    /// The call, without the `#`.
    pub range: Range<usize>,
    pub columns: usize,
    /// The content blocks, brackets included, row by row.
    pub cells: Vec<Range<usize>>,
    /// The value of `columns`: a number, or a list of widths.
    widths: Range<usize>,
    width_items: Vec<(Range<usize>, String)>,
    /// The call of `table.header` and how many cells it has.
    header: Option<(Range<usize>, usize)>,
}

/// What can be done to the rows and columns around the caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableChange {
    RowAbove,
    RowBelow,
    ColumnBefore,
    ColumnAfter,
    DeleteRow,
    DeleteColumn,
    DeleteTable,
}

/// The text of a new table. With a caption, even an empty one, it is in a figure; the
/// caption is Typst text.
pub fn new_table(rows: usize, columns: usize, header: bool, caption: Option<&str>) -> String {
    let line = vec!["[]"; columns].join(", ");
    // As wide as the text, all the same.
    let widths = vec!["1fr"; columns].join(", ");
    let one = if columns == 1 { "," } else { "" };
    let start = if caption.is_none() {
        "#table"
    } else {
        "#figure(table"
    };
    let mut out = format!("{start}(\n  columns: ({widths}{one}),\n");
    for row in 0..rows {
        out += &if row == 0 && header {
            format!("  table.header({line}),\n")
        } else {
            format!("  {line},\n")
        };
    }
    match caption {
        None => out + ")",
        Some("") => out + "))",
        Some(caption) => format!("{out}), caption: [{caption}])"),
    }
}

/// Reads a table; none if it is not a simple one.
pub(crate) fn read(call: &LinkedNode) -> Option<Table> {
    if call.kind() != SyntaxKind::FuncCall || call_name(call).as_deref() != Some("table") {
        return None;
    }
    let args = call.children().next_back()?;
    let (_, widths) = named(&args, "columns")?;
    let width_items: Vec<_> = match widths.kind() {
        SyntaxKind::Int => Vec::new(),
        SyntaxKind::Array => widths
            .children()
            .filter(|c| {
                !c.kind().is_trivia()
                    && !matches!(
                        c.kind(),
                        SyntaxKind::LeftParen | SyntaxKind::RightParen | SyntaxKind::Comma
                    )
            })
            .map(|c| (c.range(), text(&c)))
            .collect(),
        _ => return None,
    };
    let columns = match widths.kind() {
        SyntaxKind::Int => widths.leaf_text().parse().ok()?,
        _ => width_items.len(),
    };
    let mut cells = Vec::new();
    let mut header = None;
    for child in args.children() {
        match child.kind() {
            SyntaxKind::ContentBlock => cells.push(child.range()),
            SyntaxKind::FuncCall => {
                let name = child.children().next()?;
                let is_header = name.children().next_back()?.leaf_text() == "header"
                    && name.children().next()?.leaf_text() == "table";
                if !is_header || !cells.is_empty() {
                    return None;
                }
                for cell in child.children().next_back()?.children() {
                    match cell.kind() {
                        SyntaxKind::ContentBlock => cells.push(cell.range()),
                        kind if is_glue(kind) || kind == SyntaxKind::Named => {}
                        _ => return None,
                    }
                }
                header = Some((child.range(), cells.len()));
            }
            kind if is_glue(kind) || kind == SyntaxKind::Named => {}
            _ => return None,
        }
    }
    let whole = |n: usize| columns > 0 && n > 0 && n.is_multiple_of(columns);
    if !whole(cells.len()) || header.as_ref().is_some_and(|(_, n)| !whole(*n)) {
        return None;
    }
    Some(Table {
        range: call.range(),
        columns,
        cells,
        widths: widths.range(),
        width_items,
        header,
    })
}

/// How many columns has the table that `code` is or contains.
pub(crate) fn columns(code: &LinkedNode) -> Option<usize> {
    read(code)
        .map(|table| table.columns)
        .or_else(|| code.children().find_map(|child| columns(&child)))
}

fn is_glue(kind: SyntaxKind) -> bool {
    kind.is_trivia()
        || matches!(
            kind,
            SyntaxKind::LeftParen | SyntaxKind::RightParen | SyntaxKind::Comma
        )
}

/// The innermost table with `pos` in a cell, and the index of the cell.
pub(crate) fn at(root: &LinkedNode, pos: usize) -> Option<(Table, usize)> {
    let mut found = None;
    let mut node = root.clone();
    while let Some(child) = node
        .children()
        .find(|c| c.offset() < pos && pos < c.range().end)
    {
        if let Some(table) = read(&child)
            && let Some(cell) = table
                .cells
                .iter()
                .position(|c| c.start < pos && pos < c.end)
        {
            found = Some((table, cell));
        }
        node = child;
    }
    found
}

/// Where the text of the empty cells of all simple tables would be, in order.
pub(crate) fn empty_cells(root: &LinkedNode) -> Vec<usize> {
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(node) = stack.pop() {
        if let Some(table) = read(&node) {
            let empty = table.cells.iter().filter(|c| c.len() == 2);
            found.extend(empty.map(|c| c.start + 1));
        }
        if node.children().len() > 0 {
            stack.extend(node.children());
        }
    }
    found.sort_unstable();
    found
}

impl Table {
    /// The edits for a change around `cell`; none if the whole table has to go.
    pub fn change(
        &self,
        root: &LinkedNode,
        text: &str,
        cell: usize,
        change: TableChange,
    ) -> Option<Vec<Replacement>> {
        let (row, column) = (cell / self.columns, cell % self.columns);
        let rows = self.cells.len() / self.columns;
        let line = vec!["[]"; self.columns].join(", ");
        let first = &self.cells[row * self.columns];
        let last = &self.cells[(row + 1) * self.columns - 1];
        // The new row starts where the others do.
        let indent = |at: usize| {
            let line = &text[text[..at].rfind('\n').map_or(0, |i| i + 1)..at];
            let blank = line.len() - line.trim_start_matches([' ', '\t']).len();
            match blank {
                0 => "  ",
                _ => &line[..blank],
            }
        };
        Some(match change {
            TableChange::RowAbove => {
                let indent = indent(first.start);
                vec![(first.start..first.start, format!("{line},\n{indent}"))]
            }
            TableChange::RowBelow => {
                // After the header, not in it.
                let end = match &self.header {
                    Some((header, cells)) if (row + 1) * self.columns == *cells => header.end,
                    _ => last.end,
                };
                let indent = indent(match &self.header {
                    Some((header, _)) if header.end == end => header.start,
                    _ => first.start,
                });
                vec![(end..end, format!(",\n{indent}{line}"))]
            }
            TableChange::ColumnBefore | TableChange::ColumnAfter => {
                let before = change == TableChange::ColumnBefore;
                let mut edits = vec![match self.width_items.get(column) {
                    None => (self.widths.clone(), (self.columns + 1).to_string()),
                    Some((item, width)) if before => (item.start..item.start, format!("{width}, ")),
                    Some((item, width)) => (item.end..item.end, format!(", {width}")),
                }];
                edits.extend(self.column(column).map(|c| {
                    if before {
                        (c.start..c.start, "[], ".into())
                    } else {
                        (c.end..c.end, ", []".into())
                    }
                }));
                edits
            }
            TableChange::DeleteRow => {
                if rows == 1 {
                    return None;
                }
                let whole = match &self.header {
                    Some((header, cells)) if row == 0 && *cells == self.columns => header.clone(),
                    _ => first.start..last.end,
                };
                vec![(argument(root, whole), String::new())]
            }
            TableChange::DeleteColumn => {
                if self.columns == 1 {
                    return None;
                }
                let mut edits = vec![match self.width_items.get(column) {
                    None => (self.widths.clone(), (self.columns - 1).to_string()),
                    // Without a comma, one width would be a value in brackets.
                    Some(_) if self.columns == 2 => {
                        let (_, other) = &self.width_items[1 - column];
                        (self.widths.clone(), format!("({other},)"))
                    }
                    Some((item, _)) => (argument(root, item.clone()), String::new()),
                }];
                edits.extend(
                    self.column(column)
                        .map(|c| (argument(root, c.clone()), String::new())),
                );
                edits
            }
            TableChange::DeleteTable => return None,
        })
    }

    fn column(&self, column: usize) -> impl Iterator<Item = &Range<usize>> {
        self.cells.iter().skip(column).step_by(self.columns)
    }
}

/// Some arguments together with the comma and the space that follow.
fn argument(root: &LinkedNode, range: Range<usize>) -> Range<usize> {
    let mut node = root.clone();
    while let Some(child) = node
        .children()
        .find(|c| c.offset() <= range.start && range.end <= c.range().end)
        && child.range() != range
    {
        node = child;
    }
    let last = node.children().find(|c| c.range().end == range.end);
    let end = last.map_or(range.end, |last| without_comma(&node, &last).end);
    range.start..end
}

/// The code of a node.
fn text(node: &LinkedNode) -> String {
    if node.children().len() == 0 {
        node.leaf_text().to_string()
    } else {
        node.children().map(|c| text(&c)).collect()
    }
}
