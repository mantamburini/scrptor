//! Formatted text from and to other programs: the HTML of the clipboard.
//!
//! What browsers, Word and LibreOffice put there is read tag by tag, keeping what has a
//! meaning (headings, lists, tables, links, bold and the like) and not the looks.

use std::fmt::Write as _;

use typst::syntax::{LinkedNode, Source, SyntaxKind, ast};

use crate::model::escape_all;
use crate::settings::named;
use crate::syntax::{Style, body, call_name};
use crate::tables;

// ------------------------------------------------------------------ reading

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Open(String, Vec<(String, String)>),
    Close(String),
    Text(String),
    /// `<![if …]>` and `<![endif]>`, with which Word hides the signs of its lists.
    Condition(String),
    /// A note, with its text written in Typst.
    Note(String),
}

fn tokens(html: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            out.push(Token::Text(entities(rest)));
            break;
        };
        if at > 0 {
            out.push(Token::Text(entities(&rest[..at])));
            rest = &rest[at..];
        }
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |i| &comment[i + 3..]);
            continue;
        }
        if !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c)) {
            out.push(Token::Text("<".to_owned()));
            rest = &rest[1..];
            continue;
        }
        let end = tag_end(rest);
        let tag = rest[1..end].trim_end_matches('>');
        rest = &rest[end..];
        if let Some(condition) = tag.strip_prefix("![") {
            out.push(Token::Condition(condition.to_owned()));
        } else if let Some(name) = tag.strip_prefix('/') {
            out.push(Token::Close(name.trim().to_ascii_lowercase()));
        } else if !tag.starts_with(['!', '?']) {
            let (name, attributes) = attributes(tag);
            // Their content is not text.
            if matches!(name.as_str(), "style" | "script" | "title" | "svg") {
                let close = format!("</{name}");
                let lower = rest.to_ascii_lowercase();
                rest = lower.find(&close).map_or("", |i| &rest[i..]);
                rest = &rest[tag_end(rest)..];
                continue;
            }
            out.push(Token::Open(name, attributes));
        }
    }
    out
}

/// Which note a tag is the number of, in the text or before the words of the note; and
/// which one it holds. Word and LibreOffice write the notes under the text, with links.
fn note_of(name: &str, attributes: &[(String, String)]) -> (Option<String>, Option<String>) {
    let get = |key: &str| {
        let found = attributes.iter().find(|(k, _)| k == key);
        found.map_or("", |(_, value)| value.as_str())
    };
    let is_note = |id: &str| {
        let kind = id.trim_end_matches(|c: char| c.is_ascii_digit());
        kind != id && matches!(kind, "ftn" | "edn" | "sdfootnote" | "sdendnote")
    };
    let id = match name {
        "a" => {
            let to = get("href").trim_start_matches(['#', '_']);
            to.trim_end_matches("sym").to_owned()
        }
        "div" => get("id").to_owned(),
        _ => String::new(),
    };
    match (name, is_note(&id)) {
        ("a", true) => (Some(id), None),
        ("div", true) => (None, Some(id)),
        _ => (None, None),
    }
}

/// After the element that opens at `from`.
fn element_end(tokens: &[Token], from: usize) -> usize {
    let Some(Token::Open(name, _)) = tokens.get(from) else {
        return from + 1;
    };
    let mut depth = 0;
    for (i, token) in tokens.iter().enumerate().skip(from) {
        match token {
            Token::Open(n, _) if n == name => depth += 1,
            Token::Close(n) if n == name => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return i + 1;
        }
    }
    tokens.len()
}

/// Puts the notes that are under the text back in their places. The comments of Word go
/// away: they are not words of the document.
fn gather_notes(tokens: Vec<Token>) -> Vec<Token> {
    let mut notes: Vec<(String, String)> = Vec::new();
    let mut left = Vec::new();
    // Around the notes there is a line, which the page draws by itself.
    let mut list_end = 0;
    let mut i = 0;
    while i < tokens.len() {
        if let Token::Open(name, attributes) = &tokens[i] {
            let end = element_end(&tokens, i);
            let get = |key: &str| {
                let found = attributes.iter().find(|(k, _)| k == key);
                found.map_or("", |(_, value)| value.as_str())
            };
            let element = get("style").replace(' ', "");
            let comment = element.contains("mso-element:comment-list")
                || get("class").eq_ignore_ascii_case("msocomanchor");
            if comment {
                i = end;
                continue;
            }
            if ["footnote-list", "endnote-list"]
                .iter()
                .any(|list| element.contains(&format!("mso-element:{list}")))
            {
                list_end = end;
            }
            if let (_, Some(id)) = note_of(name, attributes) {
                let mut words = tokens[i + 1..end.max(i + 2) - 1].to_vec();
                // The number that goes back to the text.
                let number = words.iter().position(|t| match t {
                    Token::Open(name, attributes) => {
                        let to = attributes.iter().find(|(k, _)| k == "href");
                        name == "a" && to.is_some_and(|(_, to)| to.starts_with('#'))
                    }
                    _ => false,
                });
                if let Some(number) = number {
                    words.drain(number..element_end(&words, number));
                }
                let words = write_pieces(&read(words).pieces);
                notes.push((id, words.trim().to_owned()));
                i = end;
                continue;
            }
        }
        if i >= list_end {
            left.push(tokens[i].clone());
        }
        i += 1;
    }
    if notes.is_empty() {
        return left;
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < left.len() {
        if let Token::Open(name, attributes) = &left[i]
            && let (Some(id), _) = note_of(name, attributes)
            && let Some((_, words)) = notes.iter().find(|(note, _)| *note == id)
        {
            out.push(Token::Note(words.clone()));
            i = element_end(&left, i);
        } else {
            out.push(left[i].clone());
            i += 1;
        }
    }
    out
}

/// Where the tag that starts the text ends: a quoted `>` does not count.
fn tag_end(text: &str) -> usize {
    let mut quote = None;
    for (i, c) in text.char_indices() {
        match quote {
            Some(q) if q == c => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return i + 1,
            None => {}
        }
    }
    text.len()
}

fn attributes(tag: &str) -> (String, Vec<(String, String)>) {
    let tag = tag.trim_end_matches('/');
    let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
    let name = tag[..name_end].to_ascii_lowercase();
    let mut found = Vec::new();
    let mut rest = tag[name_end..].trim_start();
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or(rest.len());
        let key = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| "\"'".contains(*c));
            (value, rest) = match quote {
                Some(q) => after[1..].split_once(q).unwrap_or((&after[1..], "")),
                None => {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    after.split_at(end)
                }
            };
            rest = rest.trim_start();
        } else if end == 0 {
            break;
        }
        found.push((key, entities(value)));
    }
    (name, found)
}

/// The text with its `&…;` read.
fn entities(text: &str) -> String {
    const NAMES: [(&str, char); 26] = [
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("quot", '"'),
        ("apos", '\''),
        ("nbsp", '\u{a0}'),
        ("ndash", '–'),
        ("mdash", '—'),
        ("hellip", '…'),
        ("lsquo", '‘'),
        ("rsquo", '’'),
        ("ldquo", '“'),
        ("rdquo", '”'),
        ("laquo", '«'),
        ("raquo", '»'),
        ("middot", '·'),
        ("bull", '•'),
        ("deg", '°'),
        ("euro", '€'),
        ("copy", '©'),
        ("agrave", 'à'),
        ("egrave", 'è'),
        ("eacute", 'é'),
        ("igrave", 'ì'),
        ("ograve", 'ò'),
        ("ugrave", 'ù'),
    ];
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name = rest[1..].split_once(';').map_or("", |(name, _)| name);
        let number = name.strip_prefix('#').and_then(|n| {
            let code = match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => n.parse(),
            };
            char::from_u32(code.ok()?)
        });
        let named = NAMES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c);
        match number.or(named) {
            Some(c) => {
                out.push(c);
                rest = &rest[name.len() + 2..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Look {
    link: Option<String>,
    /// The words of a note, in Typst: the text is only a sign of its place.
    note: Option<String>,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    highlight: bool,
    above: bool,
    below: bool,
    code: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Span {
    text: String,
    look: Look,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Text,
    Heading(usize),
    Item {
        level: usize,
        numbered: bool,
    },
    /// With its language, if it is known.
    Code(String),
    Rule,
    /// A term, in so many spans, and its description.
    Term(usize),
}

#[derive(Debug, Clone)]
enum Piece {
    Paragraph {
        kind: Kind,
        quote: bool,
        spans: Vec<Span>,
    },
    Table {
        columns: usize,
        rows: Vec<Vec<TableCell>>,
        header: bool,
    },
}

#[derive(Debug, Clone)]
struct TableCell {
    words: Vec<Piece>,
    /// How many columns and rows it takes.
    wide: usize,
    tall: usize,
}

struct Open {
    name: String,
    look: Look,
}

/// A table being read, with what there was before.
struct Rows {
    before: Vec<Piece>,
    rows: Vec<Vec<TableCell>>,
    /// The columns and the rows of the cell being read.
    wide: usize,
    tall: usize,
    in_cell: bool,
    headings: usize,
}

#[derive(Default)]
struct Reader {
    pieces: Vec<Piece>,
    spans: Vec<Span>,
    look: Look,
    open: Vec<Open>,
    table: Option<Rows>,
    /// Tables inside of the cells: only their words are kept.
    inner: usize,
    /// The item whose first words are still to come.
    item: Option<(usize, bool)>,
    /// The signs of the lists of Word.
    sign: Option<String>,
    /// The element that has the sign, when no condition is around it.
    sign_in: Option<usize>,
    /// The language of the block of code being read.
    language: String,
}

const BLOCKS: [&str; 26] = [
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "ul",
    "ol",
    "li",
    "blockquote",
    "pre",
    "table",
    "tr",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "dl",
    "dt",
    "dd",
    "figure",
    "figcaption",
    "address",
];

impl Reader {
    fn inside(&self, name: &str) -> bool {
        self.open.iter().any(|o| o.name == name)
    }

    fn end_paragraph(&mut self) {
        let mut spans = std::mem::take(&mut self.spans);
        let code = self.inside("pre");
        if !code {
            spans = tidy(spans);
        }
        if spans.iter().all(|s| s.text.trim().is_empty()) {
            return;
        }
        let heading = self.open.iter().find_map(|o| {
            let level = o.name.strip_prefix('h')?.parse::<usize>().ok()?;
            Some(Kind::Heading(level))
        });
        let item = self.item.take();
        let kind = match (heading, item) {
            _ if code => Kind::Code(std::mem::take(&mut self.language)),
            (Some(heading), _) if self.table.is_none() => heading,
            (_, Some((level, numbered))) => Kind::Item { level, numbered },
            _ if self.inside("dt") => Kind::Term(spans.len()),
            _ => Kind::Text,
        };
        if kind == Kind::Text
            && self.inside("dd")
            && let Some(Piece::Paragraph {
                kind: Kind::Term(of_term),
                spans: words,
                ..
            }) = self.pieces.last_mut()
        {
            if words.len() > *of_term {
                let (text, look) = ("\n".to_owned(), Look::default());
                words.push(Span { text, look });
            }
            words.append(&mut spans);
            return;
        }
        // The other paragraphs of an item go on in it.
        if kind == Kind::Text
            && self.inside("li")
            && let Some(Piece::Paragraph {
                kind: Kind::Item { .. },
                spans: words,
                ..
            }) = self.pieces.last_mut()
        {
            words.push(Span {
                text: "\n".to_owned(),
                look: Look::default(),
            });
            words.append(&mut spans);
            return;
        }
        self.pieces.push(Piece::Paragraph {
            kind,
            quote: self.inside("blockquote"),
            spans,
        });
    }

    fn open(&mut self, name: &str, attributes: &[(String, String)]) {
        let get = |key: &str| {
            let found = attributes.iter().find(|(k, _)| k == key);
            found.map_or("", |(_, value)| value.as_str())
        };
        if BLOCKS.contains(&name) {
            self.end_paragraph();
        }
        let before = self.look.clone();
        match name {
            "br" => {
                self.text("\n", true);
                return;
            }
            "hr" => {
                self.end_paragraph();
                self.pieces.push(Piece::Paragraph {
                    kind: Kind::Rule,
                    quote: false,
                    spans: Vec::new(),
                });
                return;
            }
            "img" | "meta" | "link" | "input" | "col" | "wbr" | "base" | "source" | "area" => {
                return;
            }
            "b" | "strong" => self.look.bold = !self.open.iter().any(|o| is_title(&o.name)),
            "i" | "em" | "cite" | "dfn" | "var" => self.look.italic = true,
            "u" | "ins" => self.look.underline = true,
            "s" | "strike" | "del" => self.look.strike = true,
            "mark" => self.look.highlight = true,
            "sup" => self.look.above = true,
            "sub" => self.look.below = true,
            "code" | "kbd" | "samp" | "tt" => self.look.code = true,
            "a" => {
                let address = get("href");
                if address.starts_with("http") || address.starts_with("mailto:") {
                    self.look.link = Some(address.to_owned());
                }
            }
            "li" => {
                let mut lists = self
                    .open
                    .iter()
                    .filter(|o| matches!(o.name.as_str(), "ul" | "ol"));
                let level = lists.clone().count().max(1);
                let numbered = lists.next_back().is_some_and(|o| o.name == "ol");
                self.item = Some((level, numbered));
            }
            "table" if self.table.is_some() => self.inner += 1,
            "table" => {
                self.table = Some(Rows {
                    before: std::mem::take(&mut self.pieces),
                    rows: Vec::new(),
                    wide: 1,
                    tall: 1,
                    in_cell: false,
                    headings: 0,
                });
            }
            "tr" if self.inner == 0 => {
                self.end_cell();
                if let Some(table) = &mut self.table {
                    table.rows.push(Vec::new());
                }
            }
            "td" | "th" if self.inner == 0 => {
                self.end_cell();
                if let Some(table) = &mut self.table {
                    table.in_cell = true;
                    let size = |name| get(name).parse::<usize>().map_or(1, |n| n.clamp(1, 50));
                    (table.wide, table.tall) = (size("colspan"), size("rowspan"));
                    if name == "th" && table.rows.len() <= 1 {
                        table.headings += table.wide;
                    }
                }
            }
            "td" | "th" => self.end_paragraph(),
            _ => {}
        }
        if matches!(name, "pre" | "code") && (name == "pre" || self.inside("pre")) {
            let mut classes = get("class").split_whitespace();
            let language = classes.find_map(|c| {
                c.strip_prefix("language-")
                    .or_else(|| c.strip_prefix("lang-"))
            });
            let wordy = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+');
            match language {
                Some(language) if language.chars().all(wordy) => {
                    language.clone_into(&mut self.language);
                }
                _ if name == "pre" => self.language.clear(),
                _ => {}
            }
        }
        // Also without the condition around it.
        if self.sign.is_none() && get("style").replace(' ', "").contains("mso-list:Ignore") {
            self.sign = Some(String::new());
            self.sign_in = Some(self.open.len());
        }
        self.read_style(name, get("style"));
        self.open.push(Open {
            name: name.to_owned(),
            look: before,
        });
    }

    fn read_style(&mut self, name: &str, style: &str) {
        for rule in style.split(';') {
            let Some((key, value)) = rule.split_once(':') else {
                continue;
            };
            let value = value.trim().to_ascii_lowercase();
            // A title is already bold.
            let title = name.starts_with('h') || self.open.iter().any(|o| is_title(&o.name));
            match key.trim().to_ascii_lowercase().as_str() {
                "font-weight" if !title => {
                    self.look.bold = match value.parse::<u32>() {
                        Ok(weight) => weight >= 600,
                        Err(_) => value.starts_with("bold"),
                    };
                }
                "font-style" => self.look.italic = matches!(value.as_str(), "italic" | "oblique"),
                "text-decoration" | "text-decoration-line" => {
                    if self.look.link.is_none() && value.contains("underline") {
                        self.look.underline = true;
                    }
                    if value.contains("line-through") {
                        self.look.strike = true;
                    }
                }
                "vertical-align" => match value.as_str() {
                    "super" => self.look.above = true,
                    "sub" => self.look.below = true,
                    _ => {}
                },
                // The lists of Word are paragraphs.
                "mso-list" if value.contains("level") => {
                    let level = value.split("level").nth(1).unwrap_or_default();
                    let digits: String = level.chars().take_while(char::is_ascii_digit).collect();
                    let level = digits.parse::<usize>().unwrap_or(1);
                    self.item = Some((level.clamp(1, 9), false));
                }
                // The other colours are not kept: these are of the pen that marks words.
                "mso-highlight" => self.look.highlight = value != "none",
                "background" | "background-color" if name == "span" => {
                    self.look.highlight |= matches!(value.as_str(), "yellow" | "#ffff00");
                }
                _ => {}
            }
        }
    }

    fn close(&mut self, name: &str) {
        let Some(at) = self.open.iter().rposition(|o| o.name == name) else {
            return;
        };
        if BLOCKS.contains(&name) {
            self.end_paragraph();
        }
        match name {
            "table" if self.inner > 0 => self.inner -= 1,
            "table" => self.end_table(),
            "td" | "th" | "tr" if self.inner == 0 => self.end_cell(),
            "td" | "th" => self.end_paragraph(),
            // An item without words is not kept.
            "li" => self.item = None,
            _ => {}
        }
        if self.sign_in.is_some_and(|sign| at <= sign) {
            self.end_sign();
        }
        self.look = self.open[at].look.clone();
        self.open.truncate(at);
    }

    /// The sign of an item of Word says whether the list has numbers.
    fn end_sign(&mut self) {
        self.sign_in = None;
        if let (Some(sign), Some((_, numbered))) = (self.sign.take(), &mut self.item) {
            let sign = sign.trim();
            *numbered =
                sign.ends_with(['.', ')']) && sign.starts_with(|c: char| c.is_alphanumeric());
        }
    }

    fn end_cell(&mut self) {
        self.end_paragraph();
        let Some(table) = &mut self.table else { return };
        if !std::mem::take(&mut table.in_cell) {
            return;
        }
        let cell = std::mem::take(&mut self.pieces);
        if table.rows.is_empty() {
            table.rows.push(Vec::new());
        }
        if let Some(row) = table.rows.last_mut() {
            row.push(TableCell {
                words: cell,
                wide: table.wide,
                tall: table.tall,
            });
        }
    }

    fn end_table(&mut self) {
        self.end_cell();
        let Some(mut table) = self.table.take() else {
            return;
        };
        self.pieces = std::mem::take(&mut table.before);
        table.rows.retain(|row| !row.is_empty());
        let columns = fill_rows(&mut table.rows);
        match (table.rows.len(), columns) {
            (0, _) | (_, 0) => {}
            // It only keeps things in place.
            (1, 1) => {
                let cells = table.rows.into_iter().flatten();
                self.pieces.extend(cells.flat_map(|c| c.words));
            }
            _ => {
                let header = table.headings == columns
                    && table.rows.len() > 1
                    && table.rows[0].iter().all(|c| c.tall == 1);
                self.pieces.push(Piece::Table {
                    columns,
                    rows: table.rows,
                    header,
                });
            }
        }
    }

    fn note(&mut self, words: String) {
        let look = Look {
            note: Some(words),
            ..Look::default()
        };
        let text = "\u{fffc}".to_owned();
        self.spans.push(Span { text, look });
    }

    fn text(&mut self, text: &str, as_it_is: bool) {
        // Between the rows there are only spaces.
        if self.table.as_ref().is_some_and(|t| !t.in_cell) {
            return;
        }
        let text = if as_it_is || self.inside("pre") {
            text.to_owned()
        } else {
            // A line of the file is not one of the text.
            text.replace(['\n', '\r', '\t'], " ")
        };
        let look = self.look.clone();
        match self.spans.last_mut() {
            Some(last) if last.look == look => last.text.push_str(&text),
            _ => self.spans.push(Span { text, look }),
        }
    }
}

/// Gives empty cells to the rows that have too few, and takes the merged ones back inside
/// the table. How many columns there are.
fn fill_rows(rows: &mut [Vec<TableCell>]) -> usize {
    let count = rows.len();
    // How many more rows are taken in every column by the cells above.
    let mut above: Vec<usize> = Vec::new();
    let mut taken = Vec::new();
    for (i, row) in rows.iter_mut().enumerate() {
        let mut column = 0;
        let mut now = above.clone();
        for cell in row.iter_mut() {
            while above.get(column).is_some_and(|rows| *rows > 0) {
                column += 1;
            }
            // It stops at one that comes from above.
            let free = (column..column + cell.wide)
                .take_while(|c| above.get(*c).is_none_or(|rows| *rows == 0))
                .count();
            cell.wide = free;
            cell.tall = cell.tall.min(count - i);
            now.resize(now.len().max(column + free), 0);
            now[column..column + free].fill(cell.tall);
            column += free;
        }
        above = now.iter().map(|rows| rows.saturating_sub(1)).collect();
        taken.push(now.iter().filter(|rows| **rows > 0).count());
    }
    let columns = taken.iter().copied().max().unwrap_or(0);
    for (row, taken) in rows.iter_mut().zip(taken) {
        let empty = TableCell {
            words: Vec::new(),
            wide: 1,
            tall: 1,
        };
        row.extend(std::iter::repeat_n(empty, columns - taken));
    }
    columns
}

fn is_title(name: &str) -> bool {
    name.len() == 2 && name.starts_with('h') && name.as_bytes()[1].is_ascii_digit()
}

/// Single spaces, none at the edges and around the line breaks.
fn tidy(spans: Vec<Span>) -> Vec<Span> {
    let chars: Vec<(char, usize)> = spans
        .iter()
        .enumerate()
        .flat_map(|(i, s)| s.text.chars().map(move |c| (c, i)))
        .collect();
    let mut out: Vec<(char, usize)> = Vec::new();
    for (n, &(c, i)) in chars.iter().enumerate() {
        let blank = |c: char| c == ' ' || c == '\u{a0}' || c == '\n';
        if !blank(c) {
            out.push((c, i));
            continue;
        }
        let last = out.last().map(|(c, _)| *c);
        // One that joins two words is wanted.
        let joins = c == '\u{a0}'
            && last.is_some_and(|c| !blank(c))
            && chars.get(n + 1).is_some_and(|(c, _)| !blank(*c));
        match (c, last) {
            _ if joins => out.push((c, i)),
            (_, None) => {}
            ('\n', _) => {
                while out.last().is_some_and(|(c, _)| *c == ' ') {
                    out.pop();
                }
                if !out.is_empty() {
                    out.push(('\n', i));
                }
            }
            (_, Some(' ' | '\n')) => {}
            _ => out.push((' ', i)),
        }
    }
    while out.last().is_some_and(|(c, _)| matches!(c, ' ' | '\n')) {
        out.pop();
    }
    let mut result: Vec<Span> = Vec::new();
    for (c, i) in out {
        match result.last_mut() {
            Some(last) if last.look == spans[i].look => last.text.push(c),
            _ => result.push(Span {
                text: c.to_string(),
                look: spans[i].look.clone(),
            }),
        }
    }
    result
}

/// The Typst text of a piece of HTML; none if it has nothing that plain text does not.
pub fn to_typst(html: &str) -> Option<String> {
    let tokens = tokens(html);
    // From an editor of code: the plain text has its lines as they are.
    let of_code = |token: &Token| match token {
        Token::Open(name, attributes) if matches!(name.as_str(), "div" | "body") => {
            let style = attributes.iter().find(|(k, _)| k == "style");
            let style = style.map_or("", |(_, v)| v.as_str()).replace(' ', "");
            style.contains("monospace") && style.contains("white-space:pre")
        }
        _ => false,
    };
    if tokens.iter().any(of_code) {
        return None;
    }
    let reader = read(gather_notes(tokens));
    let plain = |piece: &Piece| match piece {
        Piece::Paragraph { kind, quote, spans } => {
            *kind == Kind::Text && !quote && spans.iter().all(|s| s.look == Look::default())
        }
        Piece::Table { .. } => false,
    };
    match &reader.pieces[..] {
        [] => None,
        [only] if plain(only) => None,
        pieces => Some(write_pieces(pieces)),
    }
}

fn read(tokens: Vec<Token>) -> Reader {
    let mut reader = Reader::default();
    for token in tokens {
        match token {
            Token::Condition(text) if text.starts_with("if !supportLists") => {
                reader.sign = Some(String::new());
            }
            Token::Condition(_) => reader.end_sign(),
            Token::Text(text) => match &mut reader.sign {
                Some(sign) => sign.push_str(&text),
                None => reader.text(&text, false),
            },
            Token::Open(name, attributes) => reader.open(&name, &attributes),
            Token::Close(name) => reader.close(&name),
            Token::Note(words) => reader.note(words),
        }
    }
    reader.end_paragraph();
    if reader.table.is_some() {
        reader.end_table();
    }
    reader
}

fn write_pieces(pieces: &[Piece]) -> String {
    let mut out = String::new();
    let quoted = |p: &Piece| matches!(p, Piece::Paragraph { quote: true, .. });
    let item = |p: &Piece| {
        matches!(
            p,
            Piece::Paragraph {
                kind: Kind::Item { .. } | Kind::Term(_),
                ..
            }
        )
    };
    let mut previous: Option<&Piece> = None;
    for group in pieces.chunk_by(|a, b| quoted(a) && quoted(b)) {
        if quoted(&group[0]) {
            let words: Vec<_> = group
                .iter()
                .cloned()
                .map(|piece| match piece {
                    Piece::Paragraph { kind, spans, .. } => Piece::Paragraph {
                        kind,
                        quote: false,
                        spans,
                    },
                    table => table,
                })
                .collect();
            if previous.is_some() {
                out.push_str("\n\n");
            }
            let _ = write!(out, "#quote(block: true)[{}]", write_pieces(&words));
            previous = group.last();
            continue;
        }
        for piece in group {
            if let Some(previous) = previous {
                out.push_str(if item(previous) && item(piece) {
                    "\n"
                } else {
                    "\n\n"
                });
            }
            write_piece(piece, &mut out);
            previous = Some(piece);
        }
    }
    out
}

fn write_piece(piece: &Piece, out: &mut String) {
    match piece {
        Piece::Paragraph { kind, spans, .. } => match kind {
            Kind::Text => out.push_str(&write_spans(spans, false)),
            Kind::Heading(level) => {
                let _ = write!(out, "{} {}", "=".repeat(*level), write_spans(spans, true));
            }
            Kind::Item { level, numbered } => {
                let indent = "  ".repeat(level - 1);
                let sign = if *numbered { '+' } else { '-' };
                let _ = write!(out, "{indent}{sign} {}", write_spans(spans, true));
            }
            Kind::Code(language) => {
                let text: String = spans.iter().map(|s| s.text.as_str()).collect();
                let text = text.trim_matches('\n');
                let mut fence = "```".to_owned();
                while text.contains(&fence) {
                    fence.push('`');
                }
                let _ = write!(out, "{fence}{language}\n{text}\n{fence}");
            }
            Kind::Rule => out.push_str("#line(length: 100%)"),
            Kind::Term(of_term) => {
                let (term, words) = spans.split_at(*of_term);
                let mut term = write_spans(term, true);
                // The first colon ends the term.
                if term.contains(':') {
                    term = format!("#[{term}]");
                }
                let _ = write!(out, "/ {term}: {}", write_spans(words, true));
            }
        },
        Piece::Table {
            columns,
            rows,
            header,
        } => {
            let one = if *columns == 1 { "," } else { "" };
            let columns = vec!["1fr"; *columns].join(", ");
            let _ = write!(out, "#figure(table(\n  columns: ({columns}{one}),\n");
            for (i, row) in rows.iter().enumerate() {
                if row.is_empty() {
                    continue;
                }
                let cells: Vec<_> = row.iter().map(write_cell).collect();
                let line = cells.join(", ");
                if i == 0 && *header {
                    let _ = writeln!(out, "  table.header({line}),");
                } else {
                    let _ = writeln!(out, "  {line},");
                }
            }
            out.push_str("))");
        }
    }
}

fn write_cell(cell: &TableCell) -> String {
    let words = write_pieces(&cell.words);
    let sizes = [("colspan", cell.wide), ("rowspan", cell.tall)];
    let sizes: Vec<_> = sizes
        .iter()
        .filter(|(_, size)| *size > 1)
        .map(|(name, size)| format!("{name}: {size}"))
        .collect();
    match sizes.is_empty() {
        true => format!("[{words}]"),
        false => format!("table.cell({})[{words}]", sizes.join(", ")),
    }
}

/// The formats, from the outermost, with their sign and their function.
type Format = (fn(&Look) -> bool, Option<&'static str>, &'static str);
const FORMATS: [Format; 7] = [
    (|l| l.bold, Some("*"), "strong"),
    (|l| l.italic, Some("_"), "emph"),
    (|l| l.underline, None, "underline"),
    (|l| l.strike, None, "strike"),
    (|l| l.highlight, None, "highlight"),
    (|l| l.above, None, "super"),
    (|l| l.below, None, "sub"),
];

/// The words with their formats. In a title or in an item they stay on one line.
fn write_spans(spans: &[Span], one_line: bool) -> String {
    let mut out = String::new();
    for run in spans.chunk_by(|a, b| a.look.link == b.look.link) {
        let edges = Edges {
            before: out.chars().next_back(),
            after: None,
        };
        let mut words = String::new();
        write_format(run, 0, one_line, &edges, &mut words);
        if let Some(address) = &run[0].look.link {
            let address = address.replace('\\', "\\\\").replace('"', "\\\"");
            words = format!("#link(\"{address}\")[{words}]");
        }
        push_code(&mut out, &words);
    }
    out
}

struct Edges {
    before: Option<char>,
    after: Option<char>,
}

fn write_format(spans: &[Span], depth: usize, one_line: bool, edges: &Edges, out: &mut String) {
    let Some((test, mark, name)) = FORMATS.get(depth) else {
        for span in spans {
            write_text(span, one_line, out);
        }
        return;
    };
    let runs: Vec<_> = spans
        .chunk_by(|a, b| test(&a.look) == test(&b.look))
        .collect();
    for (i, run) in runs.iter().enumerate() {
        let near = Edges {
            before: match i.checked_sub(1) {
                Some(i) => runs[i].last().and_then(|s| s.text.chars().next_back()),
                None => edges.before,
            },
            after: match runs.get(i + 1) {
                Some(run) => run[0].text.chars().next(),
                None => edges.after,
            },
        };
        let text: String = run.iter().map(|s| s.text.as_str()).collect();
        let mut words = String::new();
        write_format(run, depth + 1, one_line, &near, &mut words);
        if !test(&run[0].look) || text.trim().is_empty() {
            push_code(out, &words);
            continue;
        }
        // The spaces at the edges stay outside.
        let head = words.len() - words.trim_start_matches(' ').len();
        let tail = words.trim_end_matches(' ').len();
        out.push_str(&words[..head]);
        let content = &words[head..tail];
        let wordy = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let glued = head == 0 && wordy(near.before) || tail == words.len() && wordy(near.after);
        let slash = content.starts_with('/') || content.ends_with(['/', '\\']);
        match mark.filter(|_| !glued && !slash && !content.contains("\\\n")) {
            Some(mark) => {
                let _ = write!(out, "{mark}{content}{mark}");
            }
            None => {
                let _ = write!(out, "#{name}[{content}]");
            }
        }
        out.push_str(&words[tail..]);
    }
}

/// Adds text that must not become a part of the command before it.
fn push_code(out: &mut String, new: &str) {
    if out.ends_with([']', ')']) {
        let mut chars = new.chars();
        match chars.next() {
            Some('(' | ';') => out.push('\\'),
            Some('.') if chars.next().is_some_and(char::is_alphabetic) => out.push('\\'),
            _ => {}
        }
    }
    out.push_str(new);
}

fn write_text(span: &Span, one_line: bool, out: &mut String) {
    if let Some(note) = &span.look.note {
        let _ = write!(out, "#footnote[{note}]");
        return;
    }
    if span.look.code && !span.text.contains(['`', '\n']) && !span.text.trim().is_empty() {
        let _ = write!(out, "`{}`", span.text);
        return;
    }
    for (i, line) in span.text.split('\n').enumerate() {
        if i > 0 {
            out.push_str(if one_line { " \\ " } else { " \\\n" });
        }
        // The signs of the lists count only where a line starts.
        let escaped = if out.is_empty() || out.ends_with(['\n', '[']) {
            escape_all(line)
        } else {
            escape_all(&format!("x{line}"))[1..].to_owned()
        };
        push_code(out, &escaped.replace('\u{a0}', "~"));
    }
}

// ------------------------------------------------------------------ writing

/// The HTML of a piece of Typst text, for the other programs. Code that has no words is
/// left out.
pub fn from_typst(typst: &str) -> String {
    let source = Source::detached(typst);
    let mut out = String::new();
    write_blocks(&LinkedNode::new(source.root()), &mut out);
    notes_under(&out)
}

/// The signs around the words of a note, until it goes under the text.
const NOTE: [char; 2] = ['\u{fdd0}', '\u{fdd1}'];

/// Puts the notes under the text as Word writes them, and takes them for its own; the
/// other programs show their numbers as links.
fn notes_under(html: &str) -> String {
    let mut out = String::new();
    let mut under = String::new();
    let mut rest = html;
    let mut n = 0;
    while let Some((before, after)) = rest.split_once(NOTE[0]) {
        let (words, after) = after.split_once(NOTE[1]).unwrap_or((after, ""));
        n += 1;
        let number = |own: &str, other: &str| {
            format!(
                "<a style=\"mso-footnote-id:ftn{n}\" href=\"#{other}{n}\" name=\"{own}{n}\">\
                 <sup>{n}</sup></a>"
            )
        };
        let _ = write!(out, "{before}{}", number("_ftnref", "_ftn"));
        let _ = write!(
            under,
            "<div style=\"mso-element:footnote\" id=\"ftn{n}\"><p class=\"MsoFootnoteText\">{} {words}</p></div>",
            number("_ftn", "_ftnref")
        );
        rest = after;
    }
    out += rest;
    if n > 0 {
        let _ = write!(
            out,
            "<div style=\"mso-element:footnote-list\">{under}</div>"
        );
    }
    out
}

fn text(words: &str) -> String {
    words
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn write_blocks(markup: &LinkedNode, out: &mut String) {
    let mut inline = String::new();
    let end = |inline: &mut String, out: &mut String| {
        if !inline.trim().is_empty() {
            let _ = write!(out, "<p>{}</p>", inline.trim());
        }
        inline.clear();
    };
    let children: Vec<_> = markup.children().collect();
    let mut i = 0;
    while i < children.len() {
        let child = &children[i];
        i += 1;
        match child.kind() {
            SyntaxKind::Parbreak => end(&mut inline, out),
            SyntaxKind::Heading => {
                end(&mut inline, out);
                let level = child
                    .children()
                    .find(|c| c.kind() == SyntaxKind::HeadingMarker)
                    .map_or(1, |m| m.len().min(6));
                let mut words = String::new();
                body(child).inspect(|b| write_inline(b, &mut words));
                let _ = write!(out, "<h{level}>{words}</h{level}>");
            }
            SyntaxKind::ListItem | SyntaxKind::EnumItem => {
                end(&mut inline, out);
                let kind = child.kind();
                let name = if kind == SyntaxKind::ListItem {
                    "ul"
                } else {
                    "ol"
                };
                let _ = write!(out, "<{name}>");
                let mut next = Some(child);
                while let Some(item) = next {
                    if item.kind() == kind {
                        let mut words = String::new();
                        body(item).inspect(|b| write_blocks(b, &mut words));
                        // A single paragraph needs no tag.
                        let single = words
                            .strip_prefix("<p>")
                            .filter(|w| w.matches("<p>").count() == 0);
                        let words = single.map_or(words.clone(), |w| w.replacen("</p>", "", 1));
                        let _ = write!(out, "<li>{words}</li>");
                    }
                    next = children.get(i).filter(|n| {
                        n.kind() == kind
                            || n.kind().is_trivia()
                                && children.get(i + 1).is_some_and(|n| n.kind() == kind)
                    });
                    i += usize::from(next.is_some());
                }
                let _ = write!(out, "</{name}>");
            }
            SyntaxKind::TermItem => {
                end(&mut inline, out);
                let mut parts = child.children().filter(|c| c.kind() == SyntaxKind::Markup);
                let mut words = [String::new(), String::new()];
                for word in &mut words {
                    parts.next().inspect(|p| write_inline(p, word));
                }
                let _ = write!(out, "<p><b>{}</b> {}</p>", words[0], words[1]);
            }
            SyntaxKind::Raw if child.leaf_text().is_empty() && child.full_text().contains('\n') => {
                end(&mut inline, out);
                let _ = write!(out, "<pre>{}</pre>", text(&raw_words(child)));
            }
            SyntaxKind::FuncCall => {
                let name = call_name(child).unwrap_or_default();
                match name.as_str() {
                    "align" | "par" | "block" | "columns" | "place" | "pad" | "rect" => {
                        end(&mut inline, out);
                        let mut words = String::new();
                        body(child).inspect(|b| write_blocks(b, &mut words));
                        out.push_str(&aligned(child, &name, &words));
                    }
                    "quote" => {
                        end(&mut inline, out);
                        out.push_str("<blockquote>");
                        body(child).inspect(|b| write_blocks(b, out));
                        out.push_str("</blockquote>");
                    }
                    "figure" | "table" | "grid" => {
                        end(&mut inline, out);
                        write_table(child, out);
                    }
                    _ => write_call(child, &mut inline),
                }
            }
            _ => write_leaf(child, &mut inline),
        }
    }
    end(&mut inline, out);
}

/// The paragraphs of an `#align`, of a `#place` or of a justified `#par`, on their side.
fn aligned(call: &LinkedNode, name: &str, words: &str) -> String {
    let Some(args) = call.children().find(|c| c.kind() == SyntaxKind::Args) else {
        return words.to_owned();
    };
    let code: String = args
        .children()
        .take_while(|c| c.kind() != SyntaxKind::ContentBlock)
        .map(|c| c.full_text().to_string())
        .collect();
    let code = code.replace(' ', "");
    let sides = ["center", "right", "end", "left", "start"];
    let side = match name {
        "par" => code.contains("justify:true").then_some("justify"),
        "align" | "place" => sides.into_iter().find(|side| {
            let parts = |c: char| !c.is_ascii_alphabetic();
            code.split(',')
                .next()
                .is_some_and(|first| first.split(parts).any(|w| w == *side))
        }),
        _ => None,
    };
    let side = match side {
        None => return words.to_owned(),
        Some("end") => "right",
        Some("start") => "left",
        Some(side) => side,
    };
    // What has a side of its own keeps it.
    let mut out = words.to_owned();
    for tag in ["p", "h1", "h2", "h3", "h4", "h5", "h6"] {
        let new = format!("<{tag} style=\"text-align:{side}\">");
        out = out.replace(&format!("<{tag}>"), &new);
    }
    out
}

/// The size, the colour and the font of a `#text`, in CSS.
fn look_of(call: &LinkedNode) -> String {
    let Some(args) = call.children().find(|c| c.kind() == SyntaxKind::Args) else {
        return String::new();
    };
    let value = |name: &str, plain: fn(SyntaxKind) -> bool| {
        let value = named(&args, name).map(|(_, value)| value);
        let value = value.or_else(|| args.children().find(|c| plain(c.kind())))?;
        Some(value.full_text().to_string())
    };
    let mut rules = Vec::new();
    if let Some(size) = value("size", |k| k == SyntaxKind::Numeric)
        && size
            .strip_suffix("pt")
            .is_some_and(|n| n.parse::<f32>().is_ok())
    {
        rules.push(format!("font-size:{size}"));
    }
    let plain = |k| matches!(k, SyntaxKind::Ident | SyntaxKind::FuncCall);
    if let Some(colour) = value("fill", plain) {
        let written = colour
            .split('"')
            .nth(1)
            .filter(|_| colour.starts_with("rgb("));
        let known = COLOURS.iter().find(|(name, _)| *name == colour);
        if let Some(colour) = known.map(|(_, hex)| *hex).or(written) {
            rules.push(format!("color:{}", text(colour)));
        }
    }
    let family = value("font", |k| k == SyntaxKind::Str);
    if let Some(family) = family.as_ref().and_then(|f| f.split('"').nth(1)) {
        rules.push(format!("font-family:'{}'", text(family).replace('\'', "")));
    }
    rules.join(";")
}

/// The colours that Typst knows by name.
const COLOURS: [(&str, &str); 18] = [
    ("black", "#000000"),
    ("gray", "#aaaaaa"),
    ("silver", "#dddddd"),
    ("white", "#ffffff"),
    ("navy", "#001f3f"),
    ("blue", "#0074d9"),
    ("aqua", "#7fdbff"),
    ("teal", "#39cccc"),
    ("eastern", "#239dad"),
    ("purple", "#b10dc9"),
    ("fuchsia", "#f012be"),
    ("maroon", "#85144b"),
    ("red", "#ff4136"),
    ("orange", "#ff851b"),
    ("yellow", "#ffdc00"),
    ("olive", "#3d9970"),
    ("green", "#2ecc40"),
    ("lime", "#01ff70"),
];

fn write_inline(markup: &LinkedNode, out: &mut String) {
    for child in markup.children() {
        match child.kind() {
            SyntaxKind::FuncCall => write_call(&child, out),
            _ => write_leaf(&child, out),
        }
    }
}

fn write_leaf(node: &LinkedNode, out: &mut String) {
    match node.kind() {
        SyntaxKind::Text | SyntaxKind::SmartQuote => out.push_str(&text(node.leaf_text())),
        SyntaxKind::Space | SyntaxKind::Parbreak => out.push(' '),
        SyntaxKind::Linebreak => out.push_str("<br>"),
        SyntaxKind::Escape => {
            if let Some(escape) = node.cast::<ast::Escape>() {
                out.push_str(&text(&escape.get().to_string()));
            }
        }
        SyntaxKind::Shorthand => {
            if let Some(sign) = node.cast::<ast::Shorthand>() {
                out.push(sign.get());
            }
        }
        SyntaxKind::Link => {
            let address = text(node.leaf_text());
            let _ = write!(out, "<a href=\"{address}\">{address}</a>");
        }
        SyntaxKind::Strong | SyntaxKind::Emph => {
            let name = if node.kind() == SyntaxKind::Strong {
                "b"
            } else {
                "i"
            };
            write_tag(name, "", node, out);
        }
        SyntaxKind::Raw => {
            let _ = write!(out, "<code>{}</code>", text(&raw_words(node)));
        }
        SyntaxKind::Equation => {
            let code = node.full_text();
            let _ = write!(out, "<i>{}</i>", text(code.trim_matches('$').trim()));
        }
        SyntaxKind::Heading => {
            body(node).inspect(|b| write_inline(b, out));
        }
        _ => {}
    }
}

fn raw_words(raw: &LinkedNode) -> String {
    raw.cast::<ast::Raw>().map_or_else(String::new, |raw| {
        let lines: Vec<_> = raw.lines().map(|l| l.get().to_string()).collect();
        lines.join("\n")
    })
}

fn write_tag(name: &str, more: &str, node: &LinkedNode, out: &mut String) {
    let mut words = String::new();
    body(node).inspect(|b| write_inline(b, &mut words));
    let _ = write!(out, "<{name}{more}>{words}</{name}>");
}

fn write_call(call: &LinkedNode, out: &mut String) {
    let tag = match Style::of(call) {
        Some(Style::Bold) => "b",
        Some(Style::Italic) => "i",
        Some(Style::Underline) => "u",
        Some(Style::Strike) => "s",
        Some(Style::Highlight) => "mark",
        Some(Style::Superscript) => "sup",
        Some(Style::Subscript) => "sub",
        Some(Style::SmallCaps) | None => "",
    };
    if !tag.is_empty() {
        write_tag(tag, "", call, out);
        return;
    }
    match call_name(call).as_deref() {
        Some("link") => {
            let mut args = call
                .children()
                .next_back()
                .into_iter()
                .flat_map(|a| a.children().collect::<Vec<_>>());
            let address = args
                .find(|a| a.kind() == SyntaxKind::Str)
                .and_then(|a| a.cast::<ast::Str>().map(|s| s.get().to_string()));
            match address {
                Some(address) if body(call).is_some() => {
                    write_tag("a", &format!(" href=\"{}\"", text(&address)), call, out);
                }
                Some(address) => {
                    let address = text(&address);
                    let _ = write!(out, "<a href=\"{address}\">{address}</a>");
                }
                None => {
                    body(call).inspect(|b| write_inline(b, out));
                }
            }
        }
        Some("text") => {
            let look = look_of(call);
            if look.is_empty() {
                body(call).inspect(|b| write_inline(b, out));
            } else {
                write_tag("span", &format!(" style=\"{look}\""), call, out);
            }
        }
        Some("box" | "highlight" | "overline" | "smallcaps" | "align" | "par") => {
            body(call).inspect(|b| write_inline(b, out));
        }
        Some("h") => out.push(' '),
        Some("footnote") => {
            let mut words = String::new();
            body(call).inspect(|b| write_inline(b, &mut words));
            if !words.trim().is_empty() {
                let _ = write!(out, "{}{words}{}", NOTE[0], NOTE[1]);
            }
        }
        _ => {}
    }
}

/// The cells of the first table in the call, and the caption.
fn write_table(call: &LinkedNode, out: &mut String) {
    let mut stack = vec![call.clone()];
    while let Some(node) = stack.pop() {
        if let Some(rows) = tables::cells(&node) {
            out.push_str("<table>");
            for row in rows {
                out.push_str("<tr>");
                for cell in row {
                    let mut words = String::new();
                    let content = cell.content.as_ref();
                    content.inspect(|c| write_blocks(c, &mut words));
                    let single = words.matches("<p>").count() == 1;
                    if single {
                        words = words.replace("<p>", "").replace("</p>", "");
                    }
                    let mut more = String::new();
                    for (name, size) in [("colspan", cell.wide), ("rowspan", cell.tall)] {
                        if size > 1 {
                            let _ = write!(more, " {name}=\"{size}\"");
                        }
                    }
                    let _ = write!(out, "<td{more}>{words}</td>");
                }
                out.push_str("</tr>");
            }
            out.push_str("</table>");
            break;
        }
        let args: Vec<_> = node.children().collect();
        stack.extend(args.into_iter().rev());
    }
    let caption = call
        .children()
        .next_back()
        .and_then(|args| named(&args, "caption"))
        .and_then(|(_, value)| value.children().find(|c| c.kind() == SyntaxKind::Markup));
    if let Some(caption) = caption {
        let mut words = String::new();
        write_inline(&caption, &mut words);
        let _ = write!(out, "<p>{words}</p>");
    }
}
