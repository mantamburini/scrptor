//! Merged cells, and the width and the alignment of the columns.

use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind};

use super::{Cell, Table, alone, items, text};
use crate::settings::{Replacement, named};
use crate::syntax::call_name;

impl Table {
    /// The call in the document.
    fn call<'a>(&self, root: &LinkedNode<'a>) -> Option<LinkedNode<'a>> {
        node_at(root, &self.range)
    }

    /// The cells from the row and the column of one to those of another, with all of those
    /// merged that are partly there: rows, columns.
    pub fn area(&self, first: usize, last: usize) -> (Range<usize>, Range<usize>) {
        let (a, b) = (&self.cells[first], &self.cells[last]);
        let mut rows = a.row.min(b.row)..a.below().max(b.below());
        let mut columns = a.column.min(b.column)..a.after().max(b.after());
        loop {
            let before = (rows.clone(), columns.clone());
            for cell in &self.cells {
                let apart = cell.row >= rows.end
                    || cell.below() <= rows.start
                    || cell.column >= columns.end
                    || cell.after() <= columns.start;
                if apart {
                    continue;
                }
                rows = rows.start.min(cell.row)..rows.end.max(cell.below());
                columns = columns.start.min(cell.column)..columns.end.max(cell.after());
            }
            if before == (rows.clone(), columns.clone()) {
                return before;
            }
        }
    }

    /// The cells of the rectangle between two.
    pub fn inside(&self, first: usize, last: usize) -> Vec<usize> {
        let (rows, columns) = self.area(first, last);
        (0..self.cells.len())
            .filter(|i| rows.contains(&self.cells[*i].row))
            .filter(|i| columns.contains(&self.cells[*i].column))
            .collect()
    }

    /// Makes one cell of those between two, with the words of all of them.
    pub fn merge(
        &self,
        root: &LinkedNode,
        code: &str,
        first: usize,
        last: usize,
    ) -> Result<Vec<Replacement>, ()> {
        let (rows, columns) = self.area(first, last);
        let inside = self.inside(first, last);
        let [first, others @ ..] = &inside[..] else {
            return Err(());
        };
        // The header is repeated on every page: its cells are only among themselves.
        let same = |i: &&usize| self.group(**i) == self.group(*first);
        if others.is_empty() || !others.iter().all(|i| same(&i)) {
            return Err(());
        }
        let mut words = Vec::new();
        for i in &inside {
            let content = self.cells[*i].content.as_ref().ok_or(())?;
            words.push(code[content.start + 1..content.end - 1].trim());
        }
        words.retain(|w| !w.is_empty() && *w != "~");
        let target = &self.cells[*first];
        let size = (columns.len(), rows.len());
        let mut edits = vec![(
            target.range.clone(),
            self.written(root, target, size, &words.join("\n\n"))?,
        )];
        // Those side by side go away together.
        let beside = |a: &usize, b: &usize| *b == a + 1 && self.cells[*a].row == self.cells[*b].row;
        for run in others.chunk_by(beside) {
            let (first, last) = (&self.cells[run[0]], &self.cells[run[run.len() - 1]]);
            let range = first.range.start..last.range.end;
            edits.push((alone(root, code, &range), String::new()));
        }
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        Ok(edits)
    }

    /// The code of a cell with another size and other words; what else it says stays.
    pub(super) fn written(
        &self,
        root: &LinkedNode,
        cell: &Cell,
        (wide, tall): (usize, usize),
        words: &str,
    ) -> Result<String, ()> {
        let node = node_at(root, &cell.range).ok_or(())?;
        let mut args: Vec<String> = match node.kind() {
            SyntaxKind::FuncCall => node
                .children()
                .next_back()
                .into_iter()
                .flat_map(|args| args.children().collect::<Vec<_>>())
                .filter(|a| a.kind() == SyntaxKind::Named)
                .filter(|a| {
                    let name = a.children().next();
                    name.is_some_and(|n| !["colspan", "rowspan"].contains(&n.leaf_text().as_str()))
                })
                .map(|a| text(&a))
                .collect(),
            _ => Vec::new(),
        };
        for (name, size) in [("colspan", wide), ("rowspan", tall)] {
            if size > 1 {
                args.push(format!("{name}: {size}"));
            }
        }
        if args.is_empty() {
            return Ok(format!("[{words}]"));
        }
        let table = self
            .call(root)
            .and_then(|call| call_name(&call))
            .ok_or(())?;
        Ok(format!("{table}.cell({})[{words}]", args.join(", ")))
    }

    /// Makes cells of one row and one column of a merged one: the first has the words.
    pub fn split(
        &self,
        root: &LinkedNode,
        code: &str,
        cell: usize,
    ) -> Result<Vec<Replacement>, ()> {
        let target = &self.cells[cell];
        let (wide, tall) = (target.wide.size, target.tall.size);
        let content = target.content.as_ref().ok_or(())?;
        if wide * tall == 1 {
            return Err(());
        }
        let words = &code[content.start + 1..content.end - 1];
        let mut own = self.written(root, target, (1, 1), words)?;
        own += &", []".repeat(wide - 1);
        let mut edits = Vec::new();
        for row in target.row + 1..target.below() {
            let new = vec!["[]"; wide].join(", ");
            let place = (row, target.column);
            // The cells are written row by row.
            let next = self
                .cells
                .iter()
                .find(|c| (c.row, c.column) > place && c.row == row);
            if let Some(next) = next {
                edits.push((next.range.start..next.range.start, format!("{new}, ")));
                continue;
            }
            let previous = self.cells.iter().rposition(|c| (c.row, c.column) < place);
            let previous = &self.cells[previous.ok_or(())?];
            let line = code[..target.range.start].rfind('\n').map_or(0, |i| i + 1);
            let line = &code[line..target.range.start];
            let blank = &line[..line.len() - line.trim_start().len()];
            let new = match previous.row == row {
                true => format!(", {new}"),
                false => format!(",\n{blank}{new}"),
            };
            if previous.range == target.range {
                own += &new;
            } else if let Some(edit) = edits
                .iter_mut()
                .find(|(r, _)| *r == (previous.range.end..previous.range.end))
            {
                let (_, text): &mut Replacement = edit;
                *text += &new;
            } else {
                edits.push((previous.range.end..previous.range.end, new));
            }
        }
        edits.push((target.range.clone(), own));
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        Ok(edits)
    }

    /// How wide a column is, as it is written.
    pub fn width(&self, column: usize) -> &str {
        self.width_items
            .get(column)
            .map_or("auto", |(_, code)| code)
    }

    /// Gives a width to some columns.
    pub fn set_width(&self, columns: &Range<usize>, width: &str) -> Vec<Replacement> {
        if !self.width_items.is_empty() {
            let items = self.width_items[columns.clone()].iter();
            return items
                .map(|(range, _)| (range.clone(), width.to_owned()))
                .collect();
        }
        let all: Vec<_> = (0..self.columns)
            .map(|i| if columns.contains(&i) { width } else { "auto" })
            .map(str::to_owned)
            .collect();
        self.write_widths(&all)
    }

    /// Moves by `by` points the border at the right of a column. `widths` are those of the
    /// columns on the page. The others stay as they are.
    pub fn carry_border(&self, widths: &[f32], column: usize, by: f32) -> Vec<Replacement> {
        let mut codes: Vec<String> = (0..self.columns)
            .map(|i| self.width(i).to_owned())
            .collect();
        let share = |code: &str| code.strip_suffix("fr").and_then(|n| n.parse::<f32>().ok());
        let length = |points: f32| format!("{}cm", short(points * 2.54 / 72.0, 10.0));
        let next = column + 1;
        let least = 14.0;
        let most = widths.get(next).map_or(f32::MAX, |w| w - least);
        let by = by.clamp((least - widths[column]).min(0.0), most.max(0.0));
        let left = widths[column] + by;
        match (share(&codes[column]), codes.get(next).map(|c| share(c))) {
            // They divide in another way the same part of the page.
            (Some(a), Some(Some(b))) => {
                let both = a + b;
                let new = both * left / (widths[column] + widths[next]).max(1.0);
                let new = (new * 100.0).round() / 100.0;
                codes[column] = format!("{}fr", short(new, 100.0));
                codes[next] = format!("{}fr", short(both - new, 100.0));
            }
            // The one that takes the space left does so by itself.
            (Some(_), Some(None)) => codes[next] = length(widths[next] - by),
            (None, Some(Some(_))) => codes[column] = length(left),
            (None, Some(None)) => {
                codes[column] = length(left);
                codes[next] = length(widths[next] - by);
            }
            // The edge of the table: nothing takes the space left any more.
            (_, None) => {
                for (code, width) in codes.iter_mut().zip(widths) {
                    if share(code).is_some() {
                        *code = length(*width);
                    }
                }
                codes[column] = length(left);
            }
        }
        self.write_widths(&codes)
    }

    fn write_widths(&self, codes: &[String]) -> Vec<Replacement> {
        if !self.width_items.is_empty() {
            let items = self.width_items.iter().zip(codes);
            return items
                .map(|((range, _), code)| (range.clone(), code.clone()))
                .collect();
        }
        let codes: Vec<_> = codes.iter().map(String::as_str).collect();
        vec![match &self.widths {
            Some(range) => (range.clone(), array(&codes)),
            None => (
                self.start..self.start,
                format!("columns: {}, ", array(&codes)),
            ),
        }]
    }

    /// The cells of the rows that are not in the header or in the footer, if none of them
    /// is merged or missing.
    pub fn plain_rows(&self) -> Option<Vec<Vec<usize>>> {
        let grouped = |i: &usize| self.groups.iter().any(|(_, cells)| cells.contains(i));
        let cells: Vec<_> = (0..self.cells.len()).filter(|i| !grouped(i)).collect();
        let rows: Vec<_> = cells.chunks(self.columns).map(<[usize]>::to_vec).collect();
        let whole = |row: &Vec<usize>| {
            let mut cells = row.iter().map(|i| &self.cells[*i]).enumerate();
            row.len() == self.columns
                && cells
                    .all(|(column, c)| c.column == column && c.tall.size == 1 && c.wide.size == 1)
        };
        rows.iter().all(whole).then_some(rows)
    }

    /// The code of the alignment that the table gives to the cell at a place.
    pub fn alignment(&self, call: &LinkedNode, pos: usize) -> Option<String> {
        let inside = |c: &Cell| {
            c.content
                .as_ref()
                .is_some_and(|c| c.start <= pos && pos <= c.end)
        };
        let column = self.cells.iter().find(|c| inside(c))?.column;
        let args = call.children().next_back()?;
        let (_, value) = named(&args, "align")?;
        match value.kind() {
            SyntaxKind::Array => {
                let all = items(&value);
                let i = column % all.len().max(1);
                all.get(i).map(|(_, code)| code.clone())
            }
            SyntaxKind::Ident | SyntaxKind::Binary => Some(text(&value)),
            _ => None,
        }
    }

    /// Gives an alignment to some columns; an error if a function decides it.
    pub fn align(
        &self,
        root: &LinkedNode,
        columns: &Range<usize>,
        alignment: &str,
    ) -> Result<Vec<Replacement>, ()> {
        if !self.align_items.is_empty() {
            let items = self.align_items[columns.clone()].iter();
            return Ok(items
                .map(|(range, _)| (range.clone(), alignment.to_owned()))
                .collect());
        }
        let args = self.call(root).and_then(|c| c.children().next_back());
        let old = named(&args.ok_or(())?, "align").map(|(_, value)| value);
        // Typst repeats a list that is shorter than the columns.
        let was: Vec<String> = match &old {
            None => vec!["auto".to_owned()],
            Some(value) => match value.kind() {
                SyntaxKind::Array => items(value).into_iter().map(|(_, code)| code).collect(),
                SyntaxKind::Ident | SyntaxKind::Binary | SyntaxKind::Auto => vec![text(value)],
                _ => return Err(()),
            },
        };
        let all: Vec<_> = (0..self.columns)
            .map(|i| match columns.contains(&i) {
                true => alignment,
                false => was.get(i % was.len().max(1)).map_or("auto", String::as_str),
            })
            .collect();
        let new = array(&all);
        Ok(vec![match (old, &self.widths) {
            (Some(value), _) => (value.range(), new),
            (None, Some(widths)) => (widths.end..widths.end, format!(", align: {new}")),
            (None, None) => (self.start..self.start, format!("align: {new}, ")),
        }])
    }
}

/// A number without useless digits.
fn short(number: f32, precision: f32) -> f32 {
    (number * precision).round() / precision
}

fn array(items: &[&str]) -> String {
    let one = if items.len() == 1 { "," } else { "" };
    format!("({}{one})", items.join(", "))
}

pub(super) fn node_at<'a>(root: &LinkedNode<'a>, range: &Range<usize>) -> Option<LinkedNode<'a>> {
    let mut node = root.clone();
    while node.range() != *range {
        node = node
            .children()
            .find(|c| c.offset() <= range.start && range.end <= c.range().end)?;
    }
    Some(node)
}
