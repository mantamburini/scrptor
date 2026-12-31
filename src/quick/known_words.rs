//! What a paragraph alone has to be told to look like in its document.

use std::fmt::Write;
use std::ops::Range;

use typst::foundations::{Content, NativeElement, Packed, Selector, StyleChain};
use typst::introspection::{Count, CounterUpdate, Introspector};
use typst::layout::{Frame, FrameItem};
use typst::math::EquationElem;
use typst::model::{FigureElem, FigureKind, FootnoteElem, HeadingElem};
use typst::syntax::{LinkedNode, Source, Span, SyntaxKind};

use super::{Base, for_each};
use crate::engine::Layout;
use crate::syntax::{call_name, is_textual_kind};

/// A reference or a citation: what selects it in a rule, and its code.
pub type Reference = (String, Range<usize>);

/// The references and the citations of a paragraph.
pub fn references(source: &Source, range: &Range<usize>) -> Vec<Reference> {
    let mut found = Vec::new();
    for_each(source, range, &mut |node| match node.kind() {
        SyntaxKind::Ref => {
            if let Some(marker) = node.children().find(|n| n.kind() == SyntaxKind::RefMarker) {
                let key = quoted(&marker.leaf_text()[1..]);
                found.push((format!("ref.where(target: label({key}))"), node.range()));
            }
        }
        SyntaxKind::FuncCall if call_name(node).is_some_and(|name| name == "cite") => {
            if let Some(key) = label_in(node) {
                let start = node.offset() - 1;
                let rule = format!("cite.where(key: label({}))", quoted(&key));
                found.push((rule, start..node.range().end));
            }
        }
        _ => {}
    });
    found
}

/// Rules that make a paragraph alone say what it says in the document: the numbers of
/// notes, headings and figures go on from those before, references and citations have the
/// words that are on the page. Nothing if they are not known.
pub fn known_words(
    base: &Base,
    source: &Source,
    range: &Range<usize>,
    links: &[Reference],
) -> Option<String> {
    let mut out = String::new();
    if !links.is_empty() {
        let codes = links.iter().map(|(_, code)| code.clone()).collect();
        let made = made(base, range, codes);
        let mut known: Vec<(String, String)> = Vec::new();
        for (rule, code) in links {
            let around = |(place, _): &&(Range<usize>, String)| {
                place.start <= code.start
                    && code.end <= place.end
                    && is_nothing(&base.text[place.start..code.start])
                    && is_nothing(&base.text[code.end..place.end])
            };
            let words = made.iter().find(around)?.1.trim();
            match known.iter().find(|(other, _)| other == rule) {
                // The same source with other words, such as those of a page.
                Some((_, other)) if other != words => return None,
                Some(_) => {}
                None => {
                    let _ = writeln!(out, "#show {rule}: link(\"#\", {})", quoted(words));
                    known.push((rule.clone(), words.to_owned()));
                }
            }
        }
    }
    counters(&base.layout, &numbered(source, range), range, &mut out);
    out.push('\n');
    Some(out)
}

/// What is not on the page: the end of a piece of code, for example.
fn is_nothing(code: &str) -> bool {
    code.chars()
        .all(|c| c.is_whitespace() || matches!(c, ';' | '*' | '_' | '#'))
}

/// A string of Typst.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The label a function is called with.
fn label_in(call: &LinkedNode) -> Option<String> {
    let args = call.children().next_back()?;
    let label = args.children().find(|n| n.kind() == SyntaxKind::Label)?;
    let label = label.leaf_text();
    Some(
        label
            .trim_start_matches('<')
            .trim_end_matches('>')
            .to_owned(),
    )
}

/// The words made by code on the pages, each with what is between the letters before
/// and after them in the text.
fn made(
    base: &Base,
    range: &Range<usize>,
    codes: Vec<Range<usize>>,
) -> Vec<(Range<usize>, String)> {
    let mut reader = Reader {
        layout: &base.layout,
        range,
        codes,
        last: None,
        at: None,
        words: String::new(),
        found: Vec::new(),
    };
    let pages = base.layout.document.pages();
    let numbers = base.images.iter().map(|(page, _)| *page);
    if let (Some(first), Some(last)) = (numbers.clone().min(), numbers.max()) {
        for page in pages.iter().take(last + 2).skip(first.saturating_sub(1)) {
            reader.read(&page.frame);
        }
    }
    reader.found
}

struct Reader<'a> {
    layout: &'a Layout,
    range: &'a Range<usize>,
    /// The references: what they are written with is not of the text.
    codes: Vec<Range<usize>>,
    /// The last node looked up, and its text if it is of the paragraph.
    last: Option<(Span, Option<Range<usize>>)>,
    /// Where the last letter of the paragraph ends.
    at: Option<usize>,
    /// What was made since.
    words: String,
    found: Vec<(Range<usize>, String)>,
}

impl Reader<'_> {
    fn read(&mut self, frame: &Frame) {
        for (_, item) in frame.items() {
            match item {
                FrameItem::Group(group) => self.read(&group.frame),
                FrameItem::Text(text) => {
                    for glyph in &text.glyphs {
                        match self.place(glyph.span.0) {
                            Some(node) => {
                                let start = (node.start + usize::from(glyph.span.1)).min(node.end);
                                let words = std::mem::take(&mut self.words);
                                let before = self.at.unwrap_or(self.range.start);
                                if !words.is_empty() && before <= start {
                                    self.found.push((before..start, words));
                                }
                                self.at = Some((start + glyph.range().len()).min(node.end));
                            }
                            None => self.words.push_str(&text.text[glyph.range()]),
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The text a letter comes from, if it is written in the paragraph.
    fn place(&mut self, span: Span) -> Option<Range<usize>> {
        if let Some((_, place)) = self.last.as_ref().filter(|(last, _)| *last == span) {
            return place.clone();
        }
        let place = self.layout.place_of(span, is_textual_kind);
        let inside =
            |all: &Range<usize>, p: &Range<usize>| all.start <= p.start && p.end <= all.end;
        let place = place.filter(|p| inside(self.range, p));
        let place = place.filter(|p| !self.codes.iter().any(|code| inside(code, p)));
        self.last = Some((span, place.clone()));
        place
    }
}

/// What can have a number in a paragraph: to look for it in a long document takes a while.
/// An empty name is code that can make anything.
fn numbered(source: &Source, range: &Range<usize>) -> Vec<&'static str> {
    let mut found = Vec::new();
    for_each(source, range, &mut |node| match node.kind() {
        SyntaxKind::Heading => found.push("heading"),
        SyntaxKind::Equation => found.push("equation"),
        SyntaxKind::FuncCall => found.push(match call_name(node).as_deref() {
            Some("footnote") => "footnote",
            Some("figure") => "figure",
            Some(
                "text" | "emph" | "strong" | "link" | "cite" | "ref" | "table" | "underline"
                | "strike" | "highlight" | "super" | "sub" | "quote" | "par" | "align",
            ) => return,
            _ => "",
        }),
        SyntaxKind::Ident if node.prev_sibling_kind() == Some(SyntaxKind::Hash) => found.push(""),
        _ => {}
    });
    found
}

/// Sets the counters of what is numbered in a paragraph as they are before it.
fn counters(layout: &Layout, numbered: &[&str], range: &Range<usize>, out: &mut String) {
    let is_there = |name| numbered.contains(&name) || numbered.contains(&"");
    let mut set = |name: &str, steps: Vec<CounterUpdate>| {
        let mut state: Vec<usize> = Vec::new();
        for step in steps {
            if let CounterUpdate::Step(level) = step {
                let level = level.get();
                state.resize(state.len().max(level), 0);
                state[level - 1] += 1;
                state.truncate(level);
            }
        }
        if !state.is_empty() {
            let state: Vec<_> = state.iter().map(|n| format!("{n},")).collect();
            let _ = writeln!(out, "#counter({name}).update(({}))", state.concat());
        }
    };
    if is_there("footnote")
        && let Some((before, _)) = before::<FootnoteElem>(layout, range)
    {
        set("footnote", steps(&before));
    }
    if is_there("heading")
        && let Some((before, _)) = before::<HeadingElem>(layout, range)
    {
        set("heading", steps(&before));
    }
    if is_there("equation")
        && let Some((before, _)) = before::<EquationElem>(layout, range)
    {
        set("math.equation", steps(&before));
    }
    if is_there("figure")
        && let Some((mut before, own)) = before::<FigureElem>(layout, range)
    {
        let kind =
            |figure: &Packed<FigureElem>| figure.kind.get_cloned(StyleChain::default()).custom();
        let own = kind(&own);
        before.retain(|figure| kind(figure) == own);
        let name = match own {
            Some(FigureKind::Elem(element)) => element.name().to_owned(),
            Some(FigureKind::Name(name)) => quoted(&name),
            None => return,
        };
        set(&format!("figure.where(kind: {name})"), steps(&before));
    }
}

fn steps<T: NativeElement>(elements: &[Packed<T>]) -> Vec<CounterUpdate>
where
    Packed<T>: Count,
{
    elements.iter().filter_map(Count::update).collect()
}

/// The elements of a kind before the first one in a paragraph, and that one.
fn before<T: NativeElement>(
    layout: &Layout,
    range: &Range<usize>,
) -> Option<(Vec<Packed<T>>, Packed<T>)> {
    let all = layout
        .document
        .introspector()
        .query(&Selector::Elem(T::ELEM, None));
    let inside = |element: &Content| {
        let place = layout.place_of(element.span(), |_| true);
        place.is_some_and(|p| range.start <= p.start && p.end <= range.end)
    };
    let first = all.iter().position(inside)?;
    let packed = |element: &Content| element.to_packed::<T>().cloned();
    let before = all[..first].iter().filter_map(packed).collect();
    Some((before, packed(&all[first])?))
}
