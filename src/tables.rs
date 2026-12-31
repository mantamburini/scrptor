//! Tables and grids whose cells have a place that can be known from the text: with
//! headers, lines and merged cells, but without cells made by code or with a place of
//! their own. All the others are left alone.

mod look;
mod shape;

use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind};

use crate::settings::{Replacement, named, without_comma};
use crate::syntax::call_name;

pub use look::Lines;
use shape::node_at;

/// A table that can be changed.
#[derive(Debug, Clone)]
pub(crate) struct Table {
    /// The call, without the `#`.
    pub range: Range<usize>,
    pub columns: usize,
    pub rows: usize,
    /// In the order of the file, which is row by row.
    pub cells: Vec<Cell>,
    /// Where `columns` is, with its value; none if the table has a single column.
    widths: Option<Range<usize>>,
    width_items: Vec<(Range<usize>, String)>,
    /// The alignments, if there is one for each column.
    aligns: Range<usize>,
    align_items: Vec<(Range<usize>, String)>,
    /// The calls of the header and of the footer, and the cells they have.
    groups: Vec<(Range<usize>, Range<usize>)>,
    /// Where the arguments start, after the bracket.
    start: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct Cell {
    /// The whole argument: often only the content block.
    pub range: Range<usize>,
    /// The content block, brackets included, if it can be written in.
    pub content: Option<Range<usize>>,
    pub row: usize,
    pub column: usize,
    /// How many rows and columns it takes, and where the number is written.
    tall: Span,
    wide: Span,
}

#[derive(Debug, Clone)]
struct Span {
    size: usize,
    value: Option<Range<usize>>,
    /// What to take away when the cell is a normal one again.
    code: Range<usize>,
}

impl Cell {
    fn covers_row(&self, row: usize) -> bool {
        self.row <= row && row < self.row + self.tall.size
    }

    fn covers_column(&self, column: usize) -> bool {
        self.column <= column && column < self.column + self.wide.size
    }

    /// The row under it.
    pub fn below(&self) -> usize {
        self.row + self.tall.size
    }

    /// The column after it.
    pub fn after(&self) -> usize {
        self.column + self.wide.size
    }

    pub fn covers(&self, row: usize, column: usize) -> bool {
        self.covers_row(row) && self.covers_column(column)
    }
}

impl Span {
    fn resized(&self, size: usize) -> Replacement {
        match (&self.value, size) {
            (Some(_), 1) => (self.code.clone(), String::new()),
            (Some(value), _) => (value.clone(), size.to_string()),
            (None, _) => (self.code.clone(), String::new()),
        }
    }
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
    /// The cells of the selection become one.
    Merge,
    Split,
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

/// The values of a list, with their code.
fn items(list: &LinkedNode) -> Vec<(Range<usize>, String)> {
    let values = list.children().filter(|c| !is_glue(c.kind()));
    values.map(|c| (c.range(), text(&c))).collect()
}

/// The part of the table that is called: `header` for `table.header`.
fn part(call: &LinkedNode) -> Option<String> {
    let name = call.children().next()?;
    let table = name.children().next()?;
    (call.kind() == SyntaxKind::FuncCall
        && name.kind() == SyntaxKind::FieldAccess
        && matches!(table.leaf_text().as_str(), "table" | "grid"))
    .then(|| {
        name.children()
            .next_back()
            .map(|n| n.leaf_text().to_string())
    })?
}

/// A cell that has still to find its place.
fn read_cell(arg: &LinkedNode) -> Option<Cell> {
    let one = Span {
        size: 1,
        value: None,
        code: arg.offset()..arg.offset(),
    };
    let mut cell = Cell {
        range: arg.range(),
        content: (arg.kind() == SyntaxKind::ContentBlock).then(|| arg.range()),
        row: 0,
        column: 0,
        tall: one.clone(),
        wide: one,
    };
    if part(arg).as_deref() != Some("cell") {
        return Some(cell);
    }
    let args = arg.children().next_back()?;
    // The place is written in the file: it is not the one that comes next.
    if ["x", "y"].iter().any(|name| named(&args, name).is_some()) {
        return None;
    }
    let content = args
        .children()
        .find(|c| c.kind() == SyntaxKind::ContentBlock)
        .filter(crate::syntax::is_closed)?;
    cell.content = Some(content.range());
    let named_args = args.children().filter(|c| c.kind() == SyntaxKind::Named);
    let only = named_args.count() == 1 && content.range().end == args.range().end;
    for (name, span) in [("rowspan", &mut cell.tall), ("colspan", &mut cell.wide)] {
        if let Some((pair, value)) = named(&args, name) {
            span.size = value.leaf_text().parse().ok().filter(|n| *n > 0)?;
            span.value = Some(value.range());
            // Without anything else to say, the words in brackets are enough.
            span.code = match only {
                true => arg.offset()..content.offset(),
                false => without_comma(&args, &pair),
            };
        }
    }
    Some(cell)
}

/// Reads a table; none if the places of its cells cannot be known from the text.
pub(crate) fn read(call: &LinkedNode) -> Option<Table> {
    let name = call_name(call)?;
    if call.kind() != SyntaxKind::FuncCall || !matches!(name.as_str(), "table" | "grid") {
        return None;
    }
    let args = call.children().next_back()?;
    let widths = named(&args, "columns").map(|(_, value)| value);
    let (columns, width_items) = match &widths {
        None => (1, Vec::new()),
        Some(value) => match value.kind() {
            SyntaxKind::Int => (value.leaf_text().parse().ok()?, Vec::new()),
            SyntaxKind::Array => {
                let items = items(value);
                (items.len(), items)
            }
            _ => return None,
        },
    };
    let mut cells = Vec::new();
    let mut groups = Vec::new();
    for child in args.children() {
        let kind = child.kind();
        if is_glue(kind) || kind == SyntaxKind::Named {
            continue;
        }
        if kind == SyntaxKind::Spread {
            return None;
        }
        match part(&child).as_deref() {
            Some("hline" | "vline") => {}
            Some("header" | "footer") => {
                let first = cells.len();
                for cell in child.children().next_back()?.children() {
                    match part(&cell).as_deref() {
                        Some("hline" | "vline") => continue,
                        Some("cell") | None => {}
                        Some(_) => return None,
                    }
                    match cell.kind() {
                        kind if is_glue(kind) || kind == SyntaxKind::Named => {}
                        SyntaxKind::Spread => return None,
                        _ => cells.push(read_cell(&cell)?),
                    }
                }
                groups.push((child.range(), first..cells.len()));
            }
            Some("cell") | None => cells.push(read_cell(&child)?),
            Some(_) => return None,
        }
    }
    let rows = place(&mut cells, columns)?;
    // The rows of the header are only its own.
    let whole = |n: usize| {
        let first = cells.get(n).map_or(rows, |c| c.row);
        cells[..n].iter().all(|c| c.row + c.tall.size <= first)
            && cells.get(n).is_none_or(|c| c.column == 0)
    };
    if groups.iter().any(|(_, g)| !whole(g.start) || !whole(g.end)) {
        return None;
    }
    let (aligns, align_items) = named(&args, "align")
        .filter(|(_, value)| value.kind() == SyntaxKind::Array)
        .map(|(_, value)| (value.range(), items(&value)))
        .filter(|(_, items)| items.len() == columns)
        .unwrap_or_default();
    let open = args
        .children()
        .find(|c| c.kind() == SyntaxKind::LeftParen)?;
    Some(Table {
        range: call.range(),
        columns,
        rows,
        cells,
        widths: widths.map(|w| w.range()),
        width_items,
        aligns,
        align_items,
        groups,
        start: open.range().end,
    })
}

/// A cell for who only wants its words.
pub(crate) struct Words<'a> {
    pub content: Option<LinkedNode<'a>>,
    pub wide: usize,
    pub tall: usize,
}

/// The cells of a table, row by row.
pub(crate) fn cells<'a>(call: &LinkedNode<'a>) -> Option<Vec<Vec<Words<'a>>>> {
    let table = read(call)?;
    let mut rows: Vec<Vec<Words>> = Vec::new();
    rows.resize_with(table.rows, Vec::new);
    for cell in &table.cells {
        let mut node = call.clone();
        if let Some(content) = &cell.content {
            while node.range() != *content {
                node = node
                    .children()
                    .find(|c| c.offset() <= content.start && content.end <= c.range().end)?;
            }
        }
        rows[cell.row].push(Words {
            content: node.children().find(|c| c.kind() == SyntaxKind::Markup),
            wide: cell.wide.size,
            tall: cell.tall.size,
        });
    }
    Some(rows)
}

/// How many rows a cell can take: more are an error of the file.
const MOST_ROWS: usize = 100_000;

/// Gives the cells their places, as Typst does: each in the first one that is free. None
/// if some place stays empty; otherwise how many rows there are.
fn place(cells: &mut [Cell], columns: usize) -> Option<usize> {
    if columns == 0 || cells.is_empty() {
        return None;
    }
    let mut taken: Vec<bool> = Vec::new();
    let mut next = 0;
    for cell in cells {
        while taken.get(next) == Some(&true) {
            next += 1;
        }
        (cell.row, cell.column) = (next / columns, next % columns);
        if cell.wide.size > columns - cell.column || cell.tall.size > MOST_ROWS {
            return None;
        }
        let rows = cell.row + cell.tall.size;
        if taken.len() < rows * columns {
            taken.resize(rows * columns, false);
        }
        for row in cell.row..rows {
            for column in cell.column..cell.column + cell.wide.size {
                if std::mem::replace(&mut taken[row * columns + column], true) {
                    return None;
                }
            }
        }
    }
    taken.iter().all(|t| *t).then(|| taken.len() / columns)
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
            && let Some(cell) = table.cells.iter().position(|c| {
                c.content
                    .as_ref()
                    .is_some_and(|c| c.start < pos && pos < c.end)
            })
        {
            found = Some((table, cell));
        }
        node = child;
    }
    found
}

/// The table that is exactly at this place.
pub(crate) fn exactly(root: &LinkedNode, range: &Range<usize>) -> Option<Table> {
    read(&node_at(root, range)?)
}

/// Where the text of the empty cells of all the tables would be, in order.
pub(crate) fn empty_cells(root: &LinkedNode) -> Vec<usize> {
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(node) = stack.pop() {
        if let Some(table) = read(&node) {
            let blocks = table.cells.iter().filter_map(|c| c.content.as_ref());
            found.extend(blocks.filter(|c| c.len() == 2).map(|c| c.start + 1));
        }
        if node.children().len() > 0 {
            stack.extend(node.children());
        }
    }
    found.sort_unstable();
    found
}

impl Table {
    /// The edits for a change around `cell`: none if the whole table has to go, an error
    /// if merged cells are in the way.
    pub fn change(
        &self,
        root: &LinkedNode,
        text: &str,
        cell: usize,
        change: TableChange,
    ) -> Result<Option<Vec<Replacement>>, ()> {
        let here = &self.cells[cell];
        let mut edits = match change {
            TableChange::RowAbove => self.insert_row(text, here.row, true),
            TableChange::RowBelow => self.insert_row(text, here.row + here.tall.size, false),
            TableChange::ColumnBefore => self.insert_column(text, here.column, true)?,
            TableChange::ColumnAfter => {
                self.insert_column(text, here.column + here.wide.size, false)?
            }
            TableChange::DeleteRow if self.rows > 1 => self.delete_row(root, text, here.row)?,
            TableChange::DeleteColumn if self.columns > 1 => {
                self.delete_column(root, text, here.column)
            }
            _ => return Ok(None),
        };
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        Ok(Some(edits))
    }

    /// The header or the footer that `cell` is in.
    fn group(&self, cell: usize) -> Option<&Range<usize>> {
        let mut groups = self.groups.iter();
        groups
            .find(|(_, cells)| cells.contains(&cell))
            .map(|(range, _)| range)
    }

    /// A new row at `row`, next to the one above or to the one below.
    fn insert_row(&self, text: &str, row: usize, above: bool) -> Vec<Replacement> {
        // The new row starts where the others do.
        let indent = |at: usize| {
            let line = &text[text[..at].rfind('\n').map_or(0, |i| i + 1)..at];
            let blank = line.len() - line.trim_start_matches([' ', '\t']).len();
            match blank {
                0 => "  ",
                _ => &line[..blank],
            }
        };
        // The cells that go over the place of the new row are taller.
        let (over, mut free) = (|c: &&Cell| c.row < row && c.covers_row(row), self.columns);
        let mut edits = Vec::new();
        for cell in self.cells.iter().filter(over) {
            free -= cell.wide.size;
            edits.push(cell.tall.resized(cell.tall.size + 1));
        }
        if free == 0 {
            return edits;
        }
        let line = vec!["[]"; free].join(", ");
        let next = self.cells.iter().position(|c| c.row >= row);
        match next {
            Some(next) if above => {
                let at = self.cells[next].range.start;
                edits.push((at..at, format!("{line},\n{}", indent(at))));
            }
            _ => {
                let last = next.unwrap_or(self.cells.len()) - 1;
                // After the header, not in it.
                let row = self.cells[last].row;
                let first = self.cells.iter().find(|c| c.row == row);
                let (start, end) = match self.group(last) {
                    Some(group) => (group.start, group.end),
                    None => (
                        first.unwrap_or(&self.cells[last]).range.start,
                        self.cells[last].range.end,
                    ),
                };
                edits.push((end..end, format!(",\n{}{line}", indent(start))));
            }
        }
        edits
    }

    /// A new column at `column`, next to the one before or to the one after.
    fn insert_column(
        &self,
        text: &str,
        column: usize,
        before: bool,
    ) -> Result<Vec<Replacement>, ()> {
        let near = if before { column } else { column - 1 };
        let beside = |(item, code): &(Range<usize>, String)| match before {
            true => (item.start..item.start, format!("{code}, ")),
            false => (item.end..item.end, format!(", {code}")),
        };
        let mut edits = Vec::new();
        match (&self.widths, self.width_items.get(near)) {
            (_, Some(item)) => edits.push(beside(item)),
            (Some(widths), None) => {
                edits.push((widths.clone(), (self.columns + 1).to_string()));
            }
            (None, None) => {
                let rest = &text[self.start..];
                let blank = &rest[..rest.len() - rest.trim_start().len()];
                let end = if blank.is_empty() { " " } else { "" };
                let code = format!("{blank}columns: {},{end}", self.columns + 1);
                edits.push((self.start..self.start, code));
            }
        }
        edits.extend(self.align_items.get(near).map(beside));
        for cell in &self.cells {
            if cell.column < column && cell.covers_column(column) {
                edits.push(cell.wide.resized(cell.wide.size + 1));
            }
        }
        for row in 0..self.rows {
            let mut over = self.cells.iter().filter(|c| c.covers_row(row));
            if over.any(|c| c.column < column && c.covers_column(column)) {
                continue;
            }
            let own = || self.cells.iter().filter(|c| c.row == row);
            let left = own().rfind(|c| c.column < column);
            let right = own().find(|c| c.column >= column);
            let (left, right) = match before {
                true => (left.filter(|_| right.is_none()), right),
                false => (left, right),
            };
            edits.push(match (left, right) {
                (Some(cell), _) => (cell.range.end..cell.range.end, ", []".into()),
                (_, Some(cell)) => (cell.range.start..cell.range.start, "[], ".into()),
                _ => return Err(()),
            });
        }
        Ok(edits)
    }

    fn delete_row(
        &self,
        root: &LinkedNode,
        text: &str,
        row: usize,
    ) -> Result<Vec<Replacement>, ()> {
        let own: Vec<_> = (0..self.cells.len())
            .filter(|i| self.cells[*i].row == row)
            .collect();
        let mut edits = Vec::new();
        for cell in self
            .cells
            .iter()
            .filter(|c| c.row < row && c.covers_row(row))
        {
            edits.push(cell.tall.resized(cell.tall.size - 1));
        }
        // Those that go on in the row below are now there.
        let below: Vec<_> = self.cells.iter().filter(|c| c.row == row + 1).collect();
        let tall = own.iter().filter(|i| self.cells[**i].tall.size > 1);
        if below.is_empty() && tall.clone().next().is_some() {
            for i in &own {
                let tall = &self.cells[*i].tall;
                edits.push(tall.resized(tall.size - 1));
            }
            return Ok(edits);
        }
        for i in tall {
            let cell = &self.cells[*i];
            let words = cell.content.as_ref().ok_or(())?;
            let words = &text[words.start + 1..words.end - 1];
            let new = self.written(root, cell, (cell.wide.size, cell.tall.size - 1), words)?;
            let next = below.iter().find(|c| c.column > cell.column);
            let (at, new) = match (next, below.last()) {
                (Some(next), _) => (next.range.start, format!("{new}, ")),
                (None, Some(last)) => (last.range.end, format!(", {new}")),
                (None, None) => return Err(()),
            };
            edits.push((at..at, new));
        }
        if let (Some(first), Some(last)) = (own.first(), own.last()) {
            let all = self
                .groups
                .iter()
                .find(|(_, cells)| cells.start == *first && cells.end == last + 1);
            let whole = match all {
                Some((group, _)) => group.clone(),
                None => self.cells[*first].range.start..self.cells[*last].range.end,
            };
            edits.push((alone(root, text, &whole), String::new()));
        }
        Ok(edits)
    }

    fn delete_column(&self, root: &LinkedNode, text: &str, column: usize) -> Vec<Replacement> {
        let without = |list: &Range<usize>, items: &[(Range<usize>, String)]| {
            match items.len() {
                // Without a comma, one value would be a value in brackets.
                2 => (list.clone(), format!("({},)", items[1 - column].1)),
                _ => (argument(root, items[column].0.clone()), String::new()),
            }
        };
        let mut edits = Vec::new();
        if let Some(widths) = &self.widths {
            edits.push(match self.width_items.is_empty() {
                true => (widths.clone(), (self.columns - 1).to_string()),
                false => without(widths, &self.width_items),
            });
        }
        if !self.align_items.is_empty() {
            edits.push(without(&self.aligns, &self.align_items));
        }
        for cell in self.cells.iter().filter(|c| c.covers_column(column)) {
            edits.push(match cell.wide.size {
                1 => (alone(root, text, &cell.range), String::new()),
                size => cell.wide.resized(size - 1),
            });
        }
        edits
    }
}

/// An argument that goes away from the middle of its line, or with all of it.
fn alone(root: &LinkedNode, text: &str, range: &Range<usize>) -> Range<usize> {
    let end = argument(root, range.clone()).end;
    let before = text[..range.start].trim_end();
    let Some(comma) = text[range.end..end].find(',') else {
        // The last one: the comma before it goes.
        let start = before.strip_suffix(',').map_or(range.start, str::len);
        return start..range.end;
    };
    let comma = range.end + comma + 1;
    let rest = text[comma..].trim_start_matches([' ', '\t']);
    match rest.starts_with(['\n', ')', '/']) && !before.ends_with('(') {
        true => before.len()..comma,
        false => range.start..end,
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
