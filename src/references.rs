//! What can be referred to: headings, figures and the entries of a bibliography.

use std::ops::Range;
use std::path::Path;

use typst::syntax::{LinkedNode, SyntaxKind, ast};

use crate::settings::named;
use crate::syntax::{body, call_name, code_around};

/// The kinds of places a reference can lead to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceKind {
    Heading,
    Figure,
    Table,
}

/// A place of the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub kind: PlaceKind,
    /// The heading or the caption; it can be empty.
    pub text: String,
    /// The label, if there is one already.
    pub label: Option<String>,
    /// The depth of a heading, from 1; 0 for the rest.
    pub level: usize,
    /// Where the text of a heading starts.
    pub start: usize,
    /// In the value of a `#let`, which can be shown more than once: a label written there
    /// would be too.
    pub(crate) repeated: bool,
    /// Where a label goes.
    pub(crate) end: usize,
}

/// An entry of a bibliography.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub title: String,
    /// Authors and year.
    pub about: String,
}

/// The headings and the figures of a document, in order. `shown` turns a piece of
/// document into what is seen of it.
pub(crate) fn places(root: &LinkedNode, shown: &dyn Fn(&LinkedNode) -> String) -> Vec<Place> {
    let mut found = Vec::new();
    collect(root, shown, &mut found);
    found.retain(|place| place.kind != PlaceKind::Heading || !is_blank(&place.text));
    found
}

/// Whether nothing is seen of it: also the hard space of an empty line.
fn is_blank(text: &str) -> bool {
    text.trim().trim_matches('~').is_empty()
}

fn collect(node: &LinkedNode, shown: &dyn Fn(&LinkedNode) -> String, out: &mut Vec<Place>) {
    let children: Vec<_> = node.children().collect();
    for (i, child) in children.iter().enumerate() {
        let place = match child.kind() {
            SyntaxKind::Heading => body(child).map(|text| (PlaceKind::Heading, shown(&text))),
            SyntaxKind::FuncCall if call_name(child).as_deref() == Some("figure") => {
                // Only where a label can follow it.
                let alone = code_around(child).is_some_and(|c| c.start + 1 == child.offset());
                let caption = child
                    .children()
                    .next_back()
                    .and_then(|args| named(&args, "caption"))
                    .and_then(|(_, value)| body(&value))
                    .map_or(String::new(), |text| shown(&text));
                let kind = if contains_table(child) {
                    PlaceKind::Table
                } else {
                    PlaceKind::Figure
                };
                alone.then_some((kind, caption))
            }
            _ => None,
        };
        if let Some((kind, text)) = place {
            let label = children[i + 1..]
                .iter()
                .find(|c| c.kind() != SyntaxKind::Space || c.leaf_text().contains('\n'))
                .filter(|c| c.kind() == SyntaxKind::Label)
                .and_then(|c| c.cast::<ast::Label>().map(|l| l.get().to_string()));
            let heading = child.cast::<ast::Heading>();
            let text_start = body(child).map_or(child.offset(), |text| text.offset());
            out.push(Place {
                level: heading.map_or(0, |h| h.depth().get()),
                start: text_start,
                kind,
                text: text.split_whitespace().collect::<Vec<_>>().join(" "),
                label,
                repeated: false,
                end: child.range().end,
            });
        }
        let first = out.len();
        collect(child, shown, out);
        if child.kind() == SyntaxKind::LetBinding {
            out[first..].iter_mut().for_each(|p| p.repeated = true);
        }
    }
}

impl Place {
    /// Whether a reference can lead to it.
    pub fn is_reachable(&self) -> bool {
        self.label.is_some() || !self.repeated
    }
}

fn contains_table(node: &LinkedNode) -> bool {
    node.kind() == SyntaxKind::FuncCall && call_name(node).as_deref() == Some("table")
        || node.children().any(|c| contains_table(&c))
}

/// Whether headings have a number: Typst cannot refer to those without.
pub(crate) fn numbered_headings(root: &LinkedNode) -> bool {
    root.children()
        .filter(|c| c.kind() == SyntaxKind::SetRule)
        .filter(|rule| {
            let mut names = rule.children().filter(|c| c.kind() == SyntaxKind::Ident);
            names.next().is_some_and(|n| n.leaf_text() == "heading")
        })
        .filter_map(|rule| rule.children().find(|c| c.kind() == SyntaxKind::Args))
        .filter_map(|args| named(&args, "numbering"))
        .next_back()
        .is_some_and(|(_, value)| value.kind() != SyntaxKind::None)
}

/// A new label made from a text, different from the ones in use.
pub(crate) fn new_label(root: &LinkedNode, place: &Place) -> String {
    let mut used = Vec::new();
    labels(root, &mut used);
    label_apart(place, &used)
}

/// The same, with the labels in use.
pub(crate) fn label_apart(place: &Place, used: &[String]) -> String {
    let base: String = place
        .text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(5)
        .collect::<Vec<_>>()
        .join("-");
    let base = match place.kind {
        PlaceKind::Heading => base,
        PlaceKind::Figure => format!("fig-{base}").trim_end_matches('-').to_owned(),
        PlaceKind::Table => format!("tab-{base}").trim_end_matches('-').to_owned(),
    };
    (1..)
        .map(|n| match n {
            1 => base.clone(),
            _ => format!("{base}-{n}"),
        })
        .find(|label| !label.is_empty() && !used.contains(label))
        .expect("there is always another number")
}

/// The labels in a text.
pub(crate) fn labels(node: &LinkedNode, out: &mut Vec<String>) {
    if let Some(label) = node.cast::<ast::Label>() {
        out.push(label.get().to_string());
    }
    for child in node.children() {
        labels(&child, out);
    }
}

/// A label written as code.
pub(crate) fn label_code(label: &str) -> String {
    let plain = !label.is_empty()
        && !label.ends_with(['.', ':'])
        && label
            .chars()
            .all(|c| c.is_alphanumeric() || "_-:.".contains(c));
    if plain {
        format!("<{label}>")
    } else {
        let escaped = label.replace('\\', "\\\\").replace('"', "\\\"");
        format!("label(\"{escaped}\")")
    }
}

/// The path of the first bibliography of the document, and the call.
pub(crate) fn bibliography(node: &LinkedNode) -> Option<(String, Range<usize>)> {
    bibliographies(node).into_iter().next()
}

/// The paths of all the bibliographies of the document, and their calls.
pub(crate) fn bibliographies(node: &LinkedNode) -> Vec<(String, Range<usize>)> {
    let mut found = Vec::new();
    collect_bibliographies(node, &mut found);
    found
}

fn collect_bibliographies(node: &LinkedNode, out: &mut Vec<(String, Range<usize>)>) {
    if node.kind() == SyntaxKind::FuncCall && call_name(node).as_deref() == Some("bibliography") {
        let items = node.children().next_back().into_iter();
        let items = items.flat_map(|args| args.children().collect::<Vec<_>>());
        let items = items.flat_map(|c| match c.kind() {
            SyntaxKind::Array => c.children().collect(),
            _ => vec![c],
        });
        let paths = items.filter_map(|c| c.cast::<ast::Str>().map(|s| s.get().to_string()));
        out.extend(paths.map(|path| (path, node.range())));
        return;
    }
    for child in node.children() {
        collect_bibliographies(&child, out);
    }
}

/// Reads a bibliography: BibLaTeX, or Hayagriva if the extension says so.
pub fn read_bibliography(path: &Path) -> Result<Vec<Entry>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let yaml = path.extension().is_some_and(|e| e == "yml" || e == "yaml");
    let library = if yaml {
        hayagriva::io::from_yaml_str(&text).map_err(|e| e.to_string())?
    } else {
        hayagriva::io::from_biblatex_str(&text).map_err(|errors| {
            let errors: Vec<_> = errors.iter().map(ToString::to_string).collect();
            errors.join("; ")
        })?
    };
    let mut entries: Vec<_> = library
        .iter()
        .map(|entry| {
            let authors: Vec<_> = entry
                .authors()
                .unwrap_or_default()
                .iter()
                .map(|person| person.name_first(true, false))
                .collect();
            let year = entry.date_any().map(|date| date.year.to_string());
            let about: Vec<_> = [authors.join("; "), year.unwrap_or_default()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect();
            Entry {
                key: entry.key().to_owned(),
                title: entry.title().map_or(String::new(), ToString::to_string),
                about: about.join(", "),
            }
        })
        .collect();
    entries.sort_by_key(|e| (e.about.to_lowercase(), e.title.to_lowercase()));
    Ok(entries)
}
