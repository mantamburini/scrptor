//! The cells of a table selected together: a rectangle, as in the other programs.

use std::ops::Range;

use typst::syntax::{LinkedNode, Source, SyntaxKind};

use super::{Copied, Document, Edit, Outcome, Refusal, code_around, escape_all, plain_text, shift};
use crate::syntax::{after, call_name};
use crate::tables::{self, Table, TableChange};

/// What is pasted in a cell: its words, by row and column.
type Pasted = Vec<(usize, usize, String)>;

impl Document {
    /// The table and the cells of a selection that goes from a cell to another.
    pub(super) fn area(&self) -> Option<(Table, Vec<usize>)> {
        let range = self.selection()?;
        let root = LinkedNode::new(self.source.root());
        let (table, first) = tables::at(&root, range.start)?;
        let (other, last) = tables::at(&root, range.end)?;
        if table.range != other.range || first == last {
            return None;
        }
        let cells = table.inside(first, last);
        Some((table, cells))
    }

    /// A selection that goes in a table from outside, or out of it, has all of it.
    pub(super) fn with_whole_tables(&self, mut range: Range<usize>) -> Range<usize> {
        let text = self.text();
        if !text.contains("table(") && !text.contains("grid(") {
            return range;
        }
        let root = LinkedNode::new(self.source.root());
        let whole = |pos: usize, other: usize| {
            let (table, _) = tables::at(&root, pos)?;
            let apart = other <= table.range.start || table.range.end <= other;
            let call = after(&root, table.range.start).filter(|_| apart)?;
            code_around(&call)
        };
        while let Some(code) = whole(range.start, range.end) {
            range.start = code.start;
            // From a cell to the caption: the figure is one thing.
            range.end = range.end.max(code.end);
        }
        while let Some(code) = whole(range.end, range.start) {
            range.end = code.end;
            range.start = range.start.min(code.start);
        }
        range
    }

    /// What is selected, piece by piece: with more cells, all the words of each.
    pub fn selected_ranges(&self) -> Vec<Range<usize>> {
        let Some((table, cells)) = self.area() else {
            return self.selection().into_iter().collect();
        };
        let words = |i: usize| {
            table.cells[i]
                .content
                .as_ref()
                .map(|c| c.start + 1..c.end - 1)
        };
        cells.into_iter().filter_map(words).collect()
    }

    /// Copies the selected cells as a table, and for other programs with tabs in between.
    pub(super) fn copy_cells(&self) -> Option<Copied> {
        let (table, cells) = self.area()?;
        let root = LinkedNode::new(self.source.root());
        let call = after(&root, table.range.start).and_then(|l| l.parent().cloned())?;
        let name = call_name(&call).unwrap_or_else(|| "table".to_owned());
        let inside = || cells.iter().map(|i| &table.cells[*i]);
        let columns = inside().map(|c| c.after()).max()? - inside().map(|c| c.column).min()?;
        let mut typst = format!("\n\n#{name}(\n  columns: {columns},");
        let mut plain = String::new();
        let mut row = None;
        for cell in inside() {
            let same = row == Some(cell.row);
            typst += if same { " " } else { "\n  " };
            typst += &self.text()[cell.range.clone()];
            typst.push(',');
            if row.is_some() {
                plain.push(if same { '\t' } else { '\n' });
            }
            row = Some(cell.row);
            if let Some(content) = &cell.content {
                let source = Source::detached(&self.text()[content.start + 1..content.end - 1]);
                let mut words = String::new();
                plain_text(&LinkedNode::new(source.root()), &mut words);
                plain += &words.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
        typst += "\n)\n\n";
        Some(Copied { plain, typst })
    }

    /// Empties the selected cells, which stay where they are.
    pub(super) fn clear_cells(&mut self) -> Option<Outcome> {
        self.area()?;
        let all = self.selected_ranges();
        let edits: Vec<_> = all
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| Edit::new(r.clone(), ""))
            .collect();
        let caret = all.first()?.start;
        if edits.is_empty() {
            self.set_caret(caret, false);
            return Some(Ok(()));
        }
        Some(self.commit(edits, Some(caret), false))
    }

    /// Pastes a table, if there is only that, in the cells from that of the caret on.
    pub(super) fn paste_in_cells(&mut self, typst: &str) -> Option<Outcome> {
        if !self.in_table() {
            return None;
        }
        let code = typst.trim();
        let source = Source::detached(code);
        let root = LinkedNode::new(source.root());
        let table = only_table(&root)?;
        let words = |cell: &tables::Cell| {
            let content = cell.content.clone()?;
            let words = code[content.start + 1..content.end - 1].to_owned();
            Some((cell.row, cell.column, words))
        };
        let pasted: Option<Pasted> = table.cells.iter().map(words).collect();
        self.fill(pasted?)
    }

    /// The same for the lines of a spreadsheet.
    pub(super) fn paste_rows(&mut self, text: &str) -> Option<Outcome> {
        if !self.in_table() || !text.contains('\t') {
            return None;
        }
        let rows = text.trim_end_matches(['\n', '\r']).lines().enumerate();
        let pasted = rows.flat_map(|(row, line)| {
            let cells = line.split('\t').enumerate();
            cells.map(move |(column, words)| (row, column, escape_all(words.trim())))
        });
        self.fill(pasted.collect())
    }

    /// Writes in the cells from the first selected one on; rows and columns are added if
    /// they are not enough. None if merged cells are in the way.
    fn fill(&mut self, pasted: Pasted) -> Option<Outcome> {
        let here = |d: &Self| {
            let root = LinkedNode::new(d.source.root());
            tables::at(&root, d.caret)
        };
        let (row, column) = match self.area() {
            Some((table, cells)) => {
                let cells = || cells.iter().map(|i| &table.cells[*i]);
                (
                    cells().map(|c| c.row).min()?,
                    cells().map(|c| c.column).min()?,
                )
            }
            None => {
                let (table, cell) = here(self)?;
                (table.cells[cell].row, table.cells[cell].column)
            }
        };
        let rows = row + pasted.iter().map(|p| p.0).max()? + 1;
        let columns = column + pasted.iter().map(|p| p.1).max()? + 1;
        let outcome = self.as_one_step(|d| {
            d.anchor = d.caret;
            loop {
                let (table, _) = here(d).ok_or(Refusal::Merged)?;
                let change = match () {
                    () if table.rows < rows => TableChange::RowBelow,
                    () if table.columns < columns => TableChange::ColumnAfter,
                    () => break,
                };
                // Next to the last one.
                let mut last = table.cells.iter().filter_map(|c| {
                    let content = c.content.as_ref()?;
                    let place = match change {
                        TableChange::RowBelow => c.below() == table.rows,
                        _ => c.after() == table.columns,
                    };
                    place.then_some(content.end - 1)
                });
                d.caret = last.next_back().ok_or(Refusal::Merged)?;
                d.anchor = d.caret;
                d.change_table(change)?;
            }
            let (table, _) = here(d).ok_or(Refusal::Merged)?;
            let mut edits: Vec<Edit> = Vec::new();
            for (r, c, words) in &pasted {
                let cell = table.cells.iter().find(|x| x.covers(row + r, column + c));
                let content = cell
                    .and_then(|c| c.content.as_ref())
                    .ok_or(Refusal::Merged)?;
                let inside = content.start + 1..content.end - 1;
                if edits.iter().any(|e| e.range == inside) {
                    return Err(Refusal::Merged);
                }
                edits.push(Edit::new(inside, words.clone()));
            }
            let end = edits.last().map_or(d.caret, |e| e.range.end);
            edits.sort_by_key(|e| (e.range.start, e.range.end));
            let changed: Vec<_> = edits
                .into_iter()
                .filter(|e| d.text()[e.range.clone()] != e.text)
                .collect();
            let caret = shift(end, &changed);
            if changed.is_empty() {
                d.set_caret(end, false);
                return Ok(());
            }
            d.commit(changed, Some(caret), false)
        });
        (outcome != Err(Refusal::Merged)).then_some(outcome)
    }
}

/// The table a piece of code consists of, also in a figure.
fn only_table(root: &LinkedNode) -> Option<Table> {
    let mut parts = root.children().filter(|c| !c.kind().is_trivia());
    let (hash, call) = (parts.next()?, parts.next()?);
    if hash.kind() != SyntaxKind::Hash || parts.next().is_some() {
        return None;
    }
    if call_name(&call).as_deref() != Some("figure") {
        return tables::read(&call);
    }
    let args = call.children().next_back()?;
    let mut args = args.children().filter(|a| a.kind() == SyntaxKind::FuncCall);
    let table = tables::read(&args.next()?)?;
    args.next().is_none().then_some(table)
}
